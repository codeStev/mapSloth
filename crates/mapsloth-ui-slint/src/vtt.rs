//! Sending the map straight into a running VTT (ADR-0073): the export
//! dialog's *Send to* targets beside *File*, their relay, key and world.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use mapsloth_application::bake::{self, BakeOptions, LibraryLookup};
use mapsloth_domain::command::RenameMapCommand;
use mapsloth_plugin_api::{Connection, LinkError, Sent, VttFolder, VttLink, VttTarget, World};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{MainWindow, Shared, State, action, export, files::error_dialog, with_state};

/// Setting keys of a link (ADR-0073); its key lives in a file of its own.
const URL: &str = "url";
const WORLD: &str = "world";
const FOLDER: &str = "folder";

/// The links, their settings and the worlds last listed.
pub struct Vtt {
    links: Vec<Arc<dyn VttLink>>,
    keys_dir: Option<PathBuf>,
    /// Options by link id (relay URL, last world's id).
    options: BTreeMap<String, BTreeMap<String, String>>,
    /// The worlds of the chosen link, as listed last.
    worlds: Vec<World>,
    /// The scene folders of the picked world, as listed last.
    folders: Vec<VttFolder>,
    /// A request is running.
    busy: bool,
    /// Answers of background requests, taken on the UI thread.
    inbox: Arc<Mutex<Vec<Answer>>>,
}

/// What a background request found.
enum Answer {
    /// The worlds the relay reaches.
    Listed(Result<Vec<World>, LinkError>),
    /// Whether the world has the scene, with what the send needs next.
    Checked(Box<Check>),
    /// The scene folders of a world (by its id).
    Folders(String, Result<Vec<VttFolder>, LinkError>),
    /// A folder was created.
    Created(Result<VttFolder, LinkError>),
}

/// The send after the scene check.
struct Check {
    link: Arc<dyn VttLink>,
    connection: Connection,
    world: World,
    /// The folder (id) the scene goes into.
    place: Option<String>,
    exists: Result<bool, LinkError>,
}

/// Puts `answer` into `inbox` and wakes the UI to take it.
fn answer(inbox: &Arc<Mutex<Vec<Answer>>>, weak: &slint::Weak<MainWindow>, answer: Answer) {
    if let Ok(mut answers) = inbox.lock() {
        answers.push(answer);
    }
    let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_vtt_answered());
}

impl Vtt {
    pub fn new(links: Vec<Arc<dyn VttLink>>, keys_dir: Option<PathBuf>) -> Self {
        Self {
            links,
            keys_dir,
            options: BTreeMap::new(),
            worlds: Vec::new(),
            folders: Vec::new(),
            busy: false,
            inbox: Arc::default(),
        }
    }

    fn key_file(&self, link: &dyn VttLink) -> Option<PathBuf> {
        Some(self.keys_dir.as_ref()?.join(format!("{}-key", link.id())))
    }

    fn option(&self, link: &dyn VttLink, key: &str) -> String {
        self.options
            .get(link.id())
            .and_then(|o| o.get(key))
            .cloned()
            .unwrap_or_default()
    }

    fn set_option(&mut self, link: &dyn VttLink, key: &str, value: String) {
        self.options
            .entry(link.id().to_string())
            .or_default()
            .insert(key.to_string(), value);
    }
}

/// The export dialog's *Send to* entries: the file, then each link.
pub fn targets(s: &State) -> Vec<SharedString> {
    std::iter::once("File".into())
        .chain(s.vtt.links.iter().map(|l| l.name().into()))
        .collect()
}

/// The link chosen as the export target, if one is (not *File*); its
/// format decides the export summary.
pub fn chosen(ui: &MainWindow, s: &State) -> Option<Arc<dyn VttLink>> {
    let i = usize::try_from(ui.get_export_target())
        .ok()?
        .checked_sub(1)?;
    s.vtt.links.get(i).cloned()
}

/// Where services send maps (ADR-0074): the first link with a world
/// picked in the dialog, a relay and a kept key.
pub fn target(s: &State) -> Option<VttTarget> {
    s.vtt.links.iter().find_map(|link| {
        let world = s.vtt.option(link.as_ref(), WORLD);
        let url = s.vtt.option(link.as_ref(), URL);
        let key = read_key(&s.vtt.key_file(link.as_ref())?)?;
        (!world.is_empty() && !url.is_empty()).then(|| VttTarget {
            link: Arc::clone(link),
            connection: Connection { url, key },
            world,
        })
    })
}

pub fn restore(
    ui: &MainWindow,
    s: &mut State,
    options: &BTreeMap<String, BTreeMap<String, String>>,
) {
    s.vtt.options = options.clone();
    show(ui, s);
}

pub fn settings(s: &State) -> BTreeMap<String, BTreeMap<String, String>> {
    s.vtt.options.clone()
}

/// The key kept for `link`, if any (trimmed; never shown).
fn read_key(file: &Path) -> Option<String> {
    let key = std::fs::read_to_string(file).ok()?.trim().to_string();
    (!key.is_empty()).then_some(key)
}

/// Keeps `key` in `file`, readable by its owner only.
fn write_key(file: &Path, key: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    std::io::Write::write_all(&mut f, key.as_bytes())
}

/// Removes the key kept in `file`; none kept is fine.
fn forget_key(file: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// *Forget*: removes the chosen link's kept key and the worlds it listed.
fn forget(ui: &MainWindow, s: &mut State) {
    let Some(link) = chosen(ui, s) else {
        return;
    };
    let Some(file) = s.vtt.key_file(link.as_ref()) else {
        return;
    };
    let note = match forget_key(&file) {
        Ok(()) => {
            s.vtt.worlds.clear();
            "The API key was removed. Enter one to send again.".to_string()
        }
        Err(e) => format!("Could not remove the API key: {e}"),
    };
    show(ui, s);
    ui.set_vtt_note(note.into());
}

/// `world` as the dialog lists it.
fn label(world: &World) -> String {
    let state = if world.online { "" } else { " – offline" };
    format!("{} (Foundry {}){state}", world.title, world.version)
}

/// The dialog's link fields from the state.
fn show(ui: &MainWindow, s: &State) {
    let link = chosen(ui, s).or_else(|| s.vtt.links.first().cloned());
    let Some(link) = link else {
        return;
    };
    ui.set_vtt_url(s.vtt.option(link.as_ref(), URL).into());
    ui.set_vtt_has_key(
        s.vtt
            .key_file(link.as_ref())
            .and_then(|f| read_key(&f))
            .is_some(),
    );
    show_worlds(ui, s, link.as_ref());
    ui.set_vtt_busy(s.vtt.busy);
}

fn show_worlds(ui: &MainWindow, s: &State, link: &dyn VttLink) {
    let labels: Vec<SharedString> = s.vtt.worlds.iter().map(|w| label(w).into()).collect();
    ui.set_vtt_worlds(ModelRc::new(VecModel::from(labels)));
    let last = s.vtt.option(link, WORLD);
    let index = s
        .vtt
        .worlds
        .iter()
        .position(|w| w.id == last)
        .map_or(-1, |i| i32::try_from(i).unwrap_or(-1));
    ui.set_vtt_world(index);
    show_folders(ui, s, link);
}

/// The folder list: *No folder* first, then the picked world's folders;
/// the one used last is preselected.
fn show_folders(ui: &MainWindow, s: &State, link: &dyn VttLink) {
    let labels: Vec<SharedString> = std::iter::once("No folder (a sent scene stays put)".into())
        .chain(s.vtt.folders.iter().map(|f| f.label().into()))
        .collect();
    ui.set_vtt_folders(ModelRc::new(VecModel::from(labels)));
    let last = s.vtt.option(link, FOLDER);
    let index = s
        .vtt
        .folders
        .iter()
        .position(|f| f.id == last)
        .map_or(0, |i| i32::try_from(i + 1).unwrap_or(0));
    ui.set_vtt_folder(index);
}

/// The world picked in the dialog (not remembered: only a send does that).
fn selected_world(ui: &MainWindow, s: &State) -> Option<World> {
    usize::try_from(ui.get_vtt_world())
        .ok()
        .and_then(|i| s.vtt.worlds.get(i))
        .cloned()
}

/// The folder picked in the dialog, if any.
fn selected_folder(ui: &MainWindow, s: &State) -> Option<VttFolder> {
    usize::try_from(ui.get_vtt_folder())
        .ok()?
        .checked_sub(1)
        .and_then(|i| s.vtt.folders.get(i))
        .cloned()
}

/// Lists the picked world's scene folders in the background.
fn load_folders(ui: &MainWindow, s: &mut State) {
    let Some(link) = chosen(ui, s) else {
        return;
    };
    s.vtt.folders.clear();
    show_folders(ui, s, link.as_ref());
    let Some(world) = selected_world(ui, s).filter(|w| w.online) else {
        return;
    };
    let Ok(connection) = take_fields(ui, s, link.as_ref()) else {
        return;
    };
    let (weak, inbox) = (ui.as_weak(), s.vtt.inbox.clone());
    std::thread::spawn(move || {
        let result = link.folders(&connection, &world);
        answer(&inbox, &weak, Answer::Folders(world.id, result));
    });
}

fn folders_listed(
    ui: &MainWindow,
    s: &mut State,
    world: &str,
    result: Result<Vec<VttFolder>, LinkError>,
) {
    // An answer for a world no longer picked is dropped.
    if selected_world(ui, s).is_none_or(|w| w.id != world) {
        return;
    }
    match result {
        Ok(folders) => s.vtt.folders = folders,
        Err(e) => ui.set_vtt_note(format!("Could not list the folders: {e}").into()),
    }
    if let Some(link) = chosen(ui, s) {
        show_folders(ui, s, link.as_ref());
    }
}

/// *Create*: a folder named as typed, inside the picked one (or at the top).
fn create_folder(ui: &MainWindow, s: &mut State) {
    let Some(link) = chosen(ui, s) else {
        return;
    };
    let name = ui.get_vtt_new_folder().trim().to_string();
    if name.is_empty() {
        return;
    }
    let Some(world) = selected_world(ui, s).filter(|w| w.online) else {
        ui.set_vtt_note("Pick an open world first.".into());
        return;
    };
    let connection = match take_fields(ui, s, link.as_ref()) {
        Ok(c) => c,
        Err(e) => {
            ui.set_vtt_note(e.into());
            return;
        }
    };
    let parent = selected_folder(ui, s);
    ui.set_vtt_note(format!("Creating “{name}”…").into());
    let (weak, inbox) = (ui.as_weak(), s.vtt.inbox.clone());
    std::thread::spawn(move || {
        let result = link.create_folder(&connection, &world, &name, parent.as_ref());
        answer(&inbox, &weak, Answer::Created(result));
    });
}

fn folder_created(ui: &MainWindow, s: &mut State, result: Result<VttFolder, LinkError>) {
    let Some(link) = chosen(ui, s) else {
        return;
    };
    match result {
        Ok(folder) => {
            ui.set_vtt_note(format!("Folder “{}” created.", folder.label()).into());
            ui.set_vtt_new_folder(SharedString::new());
            ui.set_vtt_adding_folder(false);
            s.vtt.set_option(link.as_ref(), FOLDER, folder.id.clone());
            s.vtt.folders.push(folder);
            s.vtt.folders.sort();
            show_folders(ui, s, link.as_ref());
        }
        Err(e) => ui.set_vtt_note(format!("Could not create the folder: {e}").into()),
    }
}

/// Takes the URL and a newly entered key from the dialog: the URL into
/// the settings, the key into its file (the field is cleared).
fn take_fields(ui: &MainWindow, s: &mut State, link: &dyn VttLink) -> Result<Connection, String> {
    let url = ui.get_vtt_url().trim().trim_end_matches('/').to_string();
    s.vtt.set_option(link, URL, url.clone());
    let typed = ui.get_vtt_key().trim().to_string();
    let file = s
        .vtt
        .key_file(link)
        .ok_or("there is no folder for the API key")?;
    if !typed.is_empty() {
        write_key(&file, &typed).map_err(|e| format!("could not keep the API key: {e}"))?;
        ui.set_vtt_key(SharedString::new());
        ui.set_vtt_has_key(true);
    }
    if url.is_empty() {
        return Err("enter the relay's address".into());
    }
    let key = read_key(&file).ok_or("enter the relay's API key")?;
    Ok(Connection { url, key })
}

/// Lists the worlds the relay reaches, in the background.
fn refresh(ui: &MainWindow, s: &mut State) {
    let Some(link) = chosen(ui, s) else {
        return;
    };
    if s.vtt.busy {
        return;
    }
    let connection = match take_fields(ui, s, link.as_ref()) {
        Ok(c) => c,
        Err(e) => {
            ui.set_vtt_note(e.into());
            return;
        }
    };
    s.vtt.busy = true;
    ui.set_vtt_busy(true);
    ui.set_vtt_note("Asking the relay for its worlds…".into());
    let (weak, inbox) = (ui.as_weak(), s.vtt.inbox.clone());
    std::thread::spawn(move || {
        let result = link.worlds(&connection);
        answer(&inbox, &weak, Answer::Listed(result));
    });
}

fn listed(ui: &MainWindow, s: &mut State, result: &Result<Vec<World>, LinkError>) {
    s.vtt.busy = false;
    ui.set_vtt_busy(false);
    match result {
        Ok(worlds) => {
            s.vtt.worlds = worlds.clone();
            let online = worlds.iter().filter(|w| w.online).count();
            ui.set_vtt_note(
                match (worlds.len(), online) {
                    (0, _) => {
                        "The relay reaches no world yet: open one with the REST API module as GM."
                            .to_string()
                    }
                    (n, 0) => format!(
                        "{n} world{} known, none open: open one as GM.",
                        if n == 1 { "" } else { "s" }
                    ),
                    (n, o) => format!(
                        "{n} world{}, {o} open. Pick the one to send to.",
                        if n == 1 { "" } else { "s" }
                    ),
                }
                .into(),
            );
        }
        Err(e) => {
            s.vtt.worlds.clear();
            ui.set_vtt_note(e.to_string().into());
        }
    }
    if let Some(link) = chosen(ui, s) {
        show_worlds(ui, s, link.as_ref());
    }
    load_folders(ui, s);
}

/// The world picked in the dialog, remembered for next time.
fn picked_world(ui: &MainWindow, s: &mut State, link: &dyn VttLink) -> Option<World> {
    let world = usize::try_from(ui.get_vtt_world())
        .ok()
        .and_then(|i| s.vtt.worlds.get(i))
        .cloned()?;
    s.vtt.set_option(link, WORLD, world.id.clone());
    Some(world)
}

/// Sends the map: checks whether the world has its scene already (in the
/// background), asks before updating it, then bakes and sends.
fn send(ui: &MainWindow, s: &mut State) {
    let Some(link) = chosen(ui, s) else {
        return;
    };
    if s.exporting || s.vtt.busy {
        s.status = "An export is still running".into();
        return;
    }
    let connection = match take_fields(ui, s, link.as_ref()) {
        Ok(c) => c,
        Err(e) => {
            ui.set_vtt_note(e.into());
            return;
        }
    };
    let Some(world) = picked_world(ui, s, link.as_ref()) else {
        ui.set_vtt_note("Pick a world first (↻ lists them).".into());
        return;
    };
    if !world.online {
        ui.set_vtt_note(format!("“{}” isn't open: open it as GM, then send.", world.title).into());
        return;
    }
    let place = selected_folder(ui, s).map(|f| f.id);
    s.vtt
        .set_option(link.as_ref(), FOLDER, place.clone().unwrap_or_default());
    rename(ui, s);
    ui.invoke_close_export();
    s.exporting = true;
    s.status = format!("Checking “{}”…", world.title);
    let scene = s.document.scene().clone();
    let (weak, inbox) = (ui.as_weak(), s.vtt.inbox.clone());
    std::thread::spawn(move || {
        let exists = link.has_scene(&connection, &world, &scene);
        let check = Check {
            link,
            connection,
            world,
            place,
            exists,
        };
        answer(&inbox, &weak, Answer::Checked(Box::new(check)));
    });
}

/// The name typed in the dialog becomes the map's name (one undo step,
/// saved with the map), so the next send and the file export keep it.
fn rename(ui: &MainWindow, s: &mut State) {
    let name = ui.get_vtt_scene_name().trim().to_string();
    if name.is_empty() || name == s.document.scene().name {
        return;
    }
    if let Err(e) = s.document.editor_mut().execute(&RenameMapCommand { name }) {
        s.status = format!("Could not rename the map: {e}");
    }
}

/// Takes the answers of background requests.
fn answered(ui: &MainWindow, s: &mut State) {
    let answers = s
        .vtt
        .inbox
        .lock()
        .map(|mut a| std::mem::take(&mut *a))
        .unwrap_or_default();
    for a in answers {
        match a {
            Answer::Listed(result) => listed(ui, s, &result),
            Answer::Checked(check) => checked(ui, s, *check),
            Answer::Folders(world, result) => folders_listed(ui, s, &world, result),
            Answer::Created(result) => folder_created(ui, s, result),
        }
    }
}

fn checked(ui: &MainWindow, s: &mut State, check: Check) {
    let Check {
        link,
        connection,
        world,
        place,
        exists,
    } = check;
    let exists = match exists {
        Ok(e) => e,
        Err(e) => return failed(s, &e.to_string()),
    };
    let name = s.document.scene().name.clone();
    if exists && !confirm_update(&name, &world.title) {
        s.exporting = false;
        s.status = "Not sent".into();
        return;
    }
    let ppc = export::resolution(ui);
    let folder = s.document.title().trim_end_matches(" *").to_string();
    let scene = s.document.scene().clone();
    let open_library = s.services.open_library.clone();
    let images = Arc::clone(&s.services.images);
    s.status = format!("Baking for {} at {ppc} px per cell…", link.name());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let progress_ui = weak.clone();
        let mut progress = move |step: &str| {
            let step = step.to_string();
            let _ =
                progress_ui.upgrade_in_event_loop(move |ui| ui.invoke_vtt_progress(step.into()));
        };
        let result = (|| {
            let library = open_library().map_err(|e| e.to_string())?;
            let lookup = LibraryLookup::new(library.as_ref());
            let exporter = link.exporter();
            let (levels, doors) = bake::for_export(
                &scene,
                &lookup,
                images.as_ref(),
                BakeOptions {
                    pixels_per_cell: ppc,
                },
                exporter.split_overhead(),
                exporter.animates_doors(),
            )
            .map_err(|e| e.to_string())?;
            let missing = {
                let mut m: Vec<_> = levels
                    .iter()
                    .flat_map(|l| l.baked.missing.clone())
                    .collect();
                m.sort();
                m.dedup();
                m.len()
            };
            let sent = link
                .send(
                    &connection,
                    &world,
                    &scene,
                    &levels,
                    &doors,
                    &folder,
                    place.as_deref(),
                    &mut progress,
                )
                .map_err(|e| e.to_string())?;
            Ok::<_, String>(message(&world, &sent, missing))
        })();
        let _ = weak.upgrade_in_event_loop(move |ui| match result {
            Ok(message) => ui.invoke_export_finished(message.into()),
            Err(e) => {
                error_dialog("Sending failed", &e);
                ui.invoke_export_finished(format!("Sending failed: {e}").into());
            }
        });
    });
}

/// What the status bar says after a send.
fn message(world: &World, sent: &Sent, missing: usize) -> String {
    let what = if sent.created {
        "scene created".to_string()
    } else if sent.removed > 0 {
        format!("scene updated, {} changed or removed", sent.removed)
    } else {
        "scene updated".to_string()
    };
    let missing = match missing {
        0 => String::new(),
        1 => " (1 missing asset left out)".into(),
        n => format!(" ({n} missing assets left out)"),
    };
    let refresh = if sent.created {
        ""
    } else {
        " Changed images may need a reload in Foundry."
    };
    format!(
        "Sent to “{}”: {what}, {} image{}{missing}.{refresh}",
        world.title,
        sent.images,
        if sent.images == 1 { "" } else { "s" }
    )
}

fn failed(s: &mut State, e: &str) {
    s.exporting = false;
    error_dialog("Sending failed", e);
    s.status = format!("Sending failed: {e}");
}

/// Asks before updating scene `name` in `world`.
fn confirm_update(name: &str, world: &str) -> bool {
    MessageDialog::new()
        .set_level(MessageLevel::Info)
        .set_title("Update the scene?")
        .set_description(format!(
            "“{world}” has the scene “{name}” from an earlier send. Update it?\n\n\
             MapSloth replaces its own walls, doors, lights, regions and images; \
             tokens, notes and what you added in Foundry stay."
        ))
        .set_buttons(MessageButtons::YesNo)
        .show()
        == MessageDialogResult::Yes
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.set_export_targets(ModelRc::new(VecModel::from(targets(&state.borrow()))));
    ui.on_vtt_refresh(action(ui, state, refresh));
    ui.on_vtt_send(action(ui, state, send));
    ui.on_vtt_forget_key(action(ui, state, forget));
    ui.on_vtt_world_picked(action(ui, state, load_folders));
    ui.on_vtt_create_folder(action(ui, state, create_folder));
    ui.on_vtt_opened(action(ui, state, |ui, s| {
        ui.set_vtt_scene_name(s.document.scene().name.clone().into());
    }));
    ui.on_vtt_target_changed(action(ui, state, |ui, s| {
        show(ui, s);
        if chosen(ui, s).is_some()
            && s.vtt.worlds.is_empty()
            && ui.get_vtt_has_key()
            && !ui.get_vtt_url().is_empty()
        {
            refresh(ui, s);
        }
    }));
    ui.on_vtt_answered(action(ui, state, answered));
    ui.on_vtt_progress(with_state(ui, state, |_, s, step: SharedString| {
        s.status = step.into();
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(online: bool) -> World {
        World {
            id: "fvtt_1".into(),
            world: "dev".into(),
            title: "Dev".into(),
            version: "14.367".into(),
            system: "D&D".into(),
            online,
        }
    }

    #[test]
    fn worlds_are_listed_with_their_version_and_whether_they_are_open() {
        assert_eq!(label(&world(true)), "Dev (Foundry 14.367)");
        assert_eq!(label(&world(false)), "Dev (Foundry 14.367) – offline");
    }

    #[test]
    fn the_status_says_what_was_sent() {
        let new = Sent {
            created: true,
            images: 2,
            removed: 0,
        };
        assert_eq!(
            message(&world(true), &new, 0),
            "Sent to “Dev”: scene created, 2 images."
        );
        let again = Sent {
            created: false,
            images: 1,
            removed: 3,
        };
        assert_eq!(
            message(&world(true), &again, 1),
            "Sent to “Dev”: scene updated, 3 changed or removed, 1 image (1 missing asset left out). Changed images may need a reload in Foundry."
        );
    }

    #[test]
    fn keys_are_kept_for_their_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cfg/foundry-key");
        write_key(&file, "secret").unwrap();
        assert_eq!(read_key(&file).as_deref(), Some("secret"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        forget_key(&file).unwrap();
        assert_eq!(read_key(&file), None);
        forget_key(&file).unwrap();
    }
}
