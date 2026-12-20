//! Sending the map straight into a running VTT (ADR-0073): the export
//! dialog's *Send to* targets beside *File* are the connections set up in
//! *VTT connections* (ADR-0077), each a link with its relay and key.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use mapsloth_application::{
    bake::{self, BakeOptions, LibraryLookup},
    secrets::{Kept, MemorySecretStore, Secret, SecretStore},
};
use mapsloth_domain::{command::RenameMapCommand, scene::Scene};
use mapsloth_plugin_api::{
    Connection, Destination, LinkError, SceneOptions, SceneState, Sent, VttFolder, VttLink,
    VttStructure, VttTarget, World,
};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State, action, export, files::error_dialog, generated::VttRow, with_state,
};

mod connections;
mod places;

use places::{Place, Row};

/// Setting keys of a connection (ADR-0077); its key lives in a file of
/// its own. A connection's settings are kept under its id; `link` names
/// its kind (default: the id, as settings from before ADR-0077 have it).
const NAME: &str = "name";
const LINK: &str = "link";
const URL: &str = "url";
/// Set on the connection sent with last (where services send, ADR-0074).
const LAST: &str = "last";
/// `1`: opaque images go smaller, as JPEG (ADR-0079).
const SMALLER: &str = "smallerImages";
/// Send options (ADR-0080): `0` hides scenes from the navigation (shown
/// by default), `1` activates them, `1` starts them at the map's view.
const NAVIGATION: &str = "navigation";
const ACTIVATE: &str = "activate";
const START_VIEW: &str = "startView";
const WORLD: &str = "world";
const FOLDER: &str = "folder";

/// The links, the connections set up for them and the worlds last listed.
pub struct Vtt {
    links: Vec<Arc<dyn VttLink>>,
    /// The connections' API keys, by connection id (ADR-0078).
    secrets: Arc<dyn SecretStore>,
    /// Settings by connection id (name, link, relay URL, last world, …).
    options: BTreeMap<String, BTreeMap<String, String>>,
    /// The worlds of a connection (its id), as listed last.
    worlds: Vec<World>,
    worlds_of: Option<String>,
    /// The connection shown in *VTT connections*.
    editing: Option<String>,
    /// The scene folders and scenes of the picked world, as listed last,
    /// and the dialog's tree of them.
    structure: VttStructure,
    rows: Vec<Row>,
    /// The row picked in the dialog, kept when the tree is listed again
    /// (back from *Connections…*); `None` after a fresh open.
    picked: Option<Place>,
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
    /// The scene folders and scenes of a world (by its id).
    Structure(String, Result<VttStructure, LinkError>),
    /// A folder was created.
    Created(Result<VttFolder, LinkError>),
    /// *Check connection* of a connection (its id): its worlds, and
    /// whether door sounds can be fetched (ADR-0085).
    Probed(String, Result<Vec<World>, LinkError>, Result<(), String>),
}

/// A connection: its id (settings, key file) and its link.
#[derive(Clone)]
pub struct Conn {
    pub id: String,
    pub link: Arc<dyn VttLink>,
}

/// The send after the scene check.
struct Check {
    conn: Conn,
    connection: Connection,
    world: World,
    /// The scene (id) created or updated.
    scene: String,
    /// The folder (id) the scene goes into.
    place: Option<String>,
    /// *Update in Foundry*: no question for the map's own scene.
    quick: bool,
    state: Result<SceneState, LinkError>,
}

/// Puts `answer` into `inbox` and wakes the UI to take it.
fn answer(inbox: &Arc<Mutex<Vec<Answer>>>, weak: &slint::Weak<MainWindow>, answer: Answer) {
    if let Ok(mut answers) = inbox.lock() {
        answers.push(answer);
    }
    let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_vtt_answered());
}

impl Vtt {
    pub fn new(links: Vec<Arc<dyn VttLink>>, secrets: Option<Arc<dyn SecretStore>>) -> Self {
        Self {
            links,
            secrets: secrets.unwrap_or_else(|| Arc::new(MemorySecretStore::default())),
            options: BTreeMap::new(),
            worlds: Vec::new(),
            worlds_of: None,
            editing: None,
            structure: VttStructure::default(),
            rows: Vec::new(),
            picked: None,
            busy: false,
            inbox: Arc::default(),
        }
    }

    /// The connections set up, in settings order.
    fn connections(&self) -> Vec<Conn> {
        self.options
            .iter()
            .filter_map(|(id, options)| {
                let kind = options.get(LINK).unwrap_or(id);
                let link = self.links.iter().find(|l| l.id() == kind)?;
                Some(Conn {
                    id: id.clone(),
                    link: Arc::clone(link),
                })
            })
            .collect()
    }

    fn conn(&self, id: &str) -> Option<Conn> {
        self.connections().into_iter().find(|c| c.id == id)
    }

    /// A connection's name as listed (default: its link's).
    fn name(&self, conn: &Conn) -> String {
        let name = self.option(&conn.id, NAME);
        if name.trim().is_empty() {
            conn.link.name().to_string()
        } else {
            name
        }
    }

    /// A connection's API key (kept under the connection's id).
    fn key(&self, id: &str) -> Option<Secret> {
        self.secrets.get(id).ok().flatten()
    }

    /// Where a connection's key is kept, if one is.
    fn kept(&self, id: &str) -> Option<Kept> {
        self.key(id).map(|k| k.kept)
    }

    fn set_key(&self, id: &str, key: &str) -> Result<Kept, String> {
        self.secrets.set(id, key).map_err(|e| e.to_string())
    }

    /// Removes a connection's key wherever it is kept.
    fn delete_key(&self, id: &str) -> Result<(), String> {
        self.secrets.delete(id).map_err(|e| e.to_string())
    }

    /// A connection's relay and key, or what is missing.
    fn connection(&self, id: &str) -> Result<Connection, String> {
        let url = self.option(id, URL);
        if url.is_empty() {
            return Err("this connection has no relay address: set it in VTT connections".into());
        }
        let key = self
            .key(id)
            .ok_or("this connection has no API key: set it in VTT connections")?;
        Ok(Connection {
            url,
            key: key.value,
        })
    }

    fn option(&self, id: &str, key: &str) -> String {
        self.options
            .get(id)
            .and_then(|o| o.get(key))
            .cloned()
            .unwrap_or_default()
    }

    /// The scene `scene` was last sent to in `world` (else its own id).
    fn own_scene(&self, conn: &Conn, world: &str, scene: &Scene) -> String {
        let id = conn.link.scene_id(scene);
        let sent = self.option(&conn.id, &sent_key(world, &id));
        if sent.is_empty() { id } else { sent }
    }

    fn set_option(&mut self, id: &str, key: &str, value: String) {
        self.options
            .entry(id.to_string())
            .or_default()
            .insert(key.to_string(), value);
    }

    /// Marks `id` as the connection sent with last.
    fn sent_with(&mut self, id: &str) {
        for (conn, options) in &mut self.options {
            if conn == id {
                options.insert(LAST.into(), "1".into());
            } else {
                options.remove(LAST);
            }
        }
    }
}

/// How a connection shows sent scenes; the start view is the map view's.
fn scene_options(s: &State, id: &str) -> SceneOptions {
    let start_view = (s.vtt.option(id, START_VIEW) == "1")
        .then_some(s.session.camera().as_ref())
        .flatten()
        .map(|c| (c.center, c.zoom));
    SceneOptions {
        navigation: s.vtt.option(id, NAVIGATION) != "0",
        activate: s.vtt.option(id, ACTIVATE) == "1",
        start_view,
    }
}

/// The export dialog's send options of connection `id`.
fn show_options(ui: &MainWindow, s: &State, id: &str) {
    ui.set_vtt_navigation(s.vtt.option(id, NAVIGATION) != "0");
    ui.set_vtt_activate(s.vtt.option(id, ACTIVATE) == "1");
    ui.set_vtt_start_view(s.vtt.option(id, START_VIEW) == "1");
}

/// Keeps the dialog's send options with connection `id`.
fn take_options(ui: &MainWindow, s: &mut State, id: &str) {
    let flag = |on: bool| if on { "1" } else { "0" }.to_string();
    s.vtt
        .set_option(id, NAVIGATION, flag(ui.get_vtt_navigation()));
    s.vtt.set_option(id, ACTIVATE, flag(ui.get_vtt_activate()));
    s.vtt
        .set_option(id, START_VIEW, flag(ui.get_vtt_start_view()));
}

/// The setting naming the scene a map (by its own scene id) was last
/// sent to in `world`.
fn sent_key(world: &str, own: &str) -> String {
    format!("scene.{world}.{own}")
}

/// The export dialog's *Send to* entries: the file, then each connection.
pub fn targets(s: &State) -> Vec<SharedString> {
    std::iter::once("File".into())
        .chain(s.vtt.connections().iter().map(|c| s.vtt.name(c).into()))
        .collect()
}

/// The connection chosen as the export target, if one is (not *File*);
/// its link's format decides the export summary.
pub fn chosen(ui: &MainWindow, s: &State) -> Option<Conn> {
    let i = usize::try_from(ui.get_export_target())
        .ok()?
        .checked_sub(1)?;
    s.vtt.connections().into_iter().nth(i)
}

/// Where services send maps (ADR-0074): the connection sent with last
/// (else the first with a world picked), its world and the scene the open
/// map went to there.
pub fn target(s: &State) -> Option<VttTarget> {
    last_target(s).map(|(_, t)| t)
}

/// Where door sounds come from (ADR-0086): the world picked last with the
/// connection sent with last, else with the first one set up that has a
/// world picked.
pub fn sound_source(s: &State) -> Option<(Arc<dyn VttLink>, Connection, String)> {
    let mut all = s.vtt.connections();
    all.sort_by_key(|c| s.vtt.option(&c.id, LAST) != "1");
    all.into_iter().find_map(|c| {
        let world = s.vtt.option(&c.id, WORLD);
        let connection = s.vtt.connection(&c.id).ok()?;
        (!world.is_empty()).then(|| (Arc::clone(&c.link), connection, world))
    })
}

/// [`target`] with its connection.
fn last_target(s: &State) -> Option<(Conn, VttTarget)> {
    let mut all = s.vtt.connections();
    all.sort_by_key(|c| s.vtt.option(&c.id, LAST) != "1");
    all.into_iter().find_map(|conn| {
        let world = s.vtt.option(&conn.id, WORLD);
        let connection = s.vtt.connection(&conn.id).ok()?;
        let own = conn.link.scene_id(s.session.document().scene());
        let sent = s.vtt.option(&conn.id, &sent_key(&world, &own));
        let target = VttTarget {
            link: Arc::clone(&conn.link),
            connection,
            world,
            scene: (!sent.is_empty()).then_some(sent),
            smaller_images: s.vtt.option(&conn.id, SMALLER) == "1",
            options: SceneOptions {
                navigation: s.vtt.option(&conn.id, NAVIGATION) != "0",
                activate: false,
                start_view: None,
            },
        };
        (!target.world.is_empty()).then_some((conn, target))
    })
}

pub fn restore(
    ui: &MainWindow,
    s: &mut State,
    options: &BTreeMap<String, BTreeMap<String, String>>,
) {
    s.vtt.options = options.clone();
    ui.set_export_targets(ModelRc::new(VecModel::from(targets(s))));
    show(ui, s);
}

pub fn settings(s: &State) -> BTreeMap<String, BTreeMap<String, String>> {
    s.vtt.options.clone()
}

/// `world` as the dialog lists it.
fn label(world: &World) -> String {
    let state = if world.online { "" } else { " – offline" };
    format!("{} (Foundry {}){state}", world.title, world.version)
}

/// The export dialog's connection part from the state.
fn show(ui: &MainWindow, s: &mut State) {
    ui.set_vtt_busy(s.vtt.busy);
    let Some(conn) = chosen(ui, s) else {
        return;
    };
    if s.vtt.worlds_of.as_deref() != Some(conn.id.as_str()) {
        s.vtt.worlds.clear();
        s.vtt.structure = VttStructure::default();
    }
    show_options(ui, s, &conn.id);
    show_worlds(ui, s, &conn);
}

fn show_worlds(ui: &MainWindow, s: &mut State, conn: &Conn) {
    let labels: Vec<SharedString> = s.vtt.worlds.iter().map(|w| label(w).into()).collect();
    ui.set_vtt_worlds(ModelRc::new(VecModel::from(labels)));
    let last = s.vtt.option(&conn.id, WORLD);
    let index = s
        .vtt
        .worlds
        .iter()
        .position(|w| w.id == last)
        .map_or(-1, |i| i32::try_from(i).unwrap_or(-1));
    ui.set_vtt_world(index);
    show_folders(ui, s, conn);
}

/// The *Where* tree of the picked world; the map's scene, else the folder
/// used last, is preselected.
fn show_folders(ui: &MainWindow, s: &mut State, conn: &Conn) {
    s.vtt.rows = places::rows(&s.vtt.structure);
    let own = selected_world(ui, s)
        .map(|w| s.vtt.own_scene(conn, &w.id, s.session.document().scene()))
        .unwrap_or_default();
    let rows: Vec<VttRow> = s
        .vtt
        .rows
        .iter()
        .map(|r| VttRow {
            label: r.label().into(),
            depth: r.depth,
            folder: !matches!(r.place, Place::Scene(_)),
            meta: match &r.place {
                Place::Scene(scene) if scene.id == own => "this map".into(),
                _ => SharedString::new(),
            },
        })
        .collect();
    ui.set_vtt_rows(ModelRc::new(VecModel::from(rows)));
    let kept = s
        .vtt
        .picked
        .as_ref()
        .and_then(|p| places::position(&s.vtt.rows, p));
    let index = kept
        .unwrap_or_else(|| places::preselect(&s.vtt.rows, &own, &s.vtt.option(&conn.id, FOLDER)));
    ui.set_vtt_row(i32::try_from(index).unwrap_or(0));
    show_plan(ui, s);
}

/// The line under the tree: what *Send* does with the picked row.
fn show_plan(ui: &MainWindow, s: &State) {
    let (Some(conn), Some(world)) = (chosen(ui, s), selected_world(ui, s)) else {
        ui.set_vtt_plan(SharedString::new());
        return;
    };
    let own = s
        .vtt
        .own_scene(&conn, &world.id, s.session.document().scene());
    let place = selected_place(ui, s);
    let name = ui.get_vtt_scene_name();
    ui.set_vtt_plan(places::plan(&s.vtt.structure, &place, &own, name.trim()).into());
}

/// The world picked in the dialog (not remembered: only a send does that).
fn selected_world(ui: &MainWindow, s: &State) -> Option<World> {
    usize::try_from(ui.get_vtt_world())
        .ok()
        .and_then(|i| s.vtt.worlds.get(i))
        .cloned()
}

/// The row picked in the *Where* tree.
fn selected_place(ui: &MainWindow, s: &State) -> Place {
    usize::try_from(ui.get_vtt_row())
        .ok()
        .and_then(|i| s.vtt.rows.get(i))
        .map_or(Place::Top, |r| r.place.clone())
}

/// The folder a new folder goes into: the picked one, or the picked
/// scene's.
fn parent_folder(ui: &MainWindow, s: &State) -> Option<VttFolder> {
    match selected_place(ui, s) {
        Place::Top => None,
        Place::Folder(f) => Some(f),
        Place::Scene(scene) => {
            let id = scene.folder?;
            s.vtt.structure.folders.iter().find(|f| f.id == id).cloned()
        }
    }
}

/// Lists the picked world's scene folders in the background.
fn load_folders(ui: &MainWindow, s: &mut State) {
    let Some(conn) = chosen(ui, s) else {
        return;
    };
    s.vtt.structure = VttStructure::default();
    show_folders(ui, s, &conn);
    let Some(world) = selected_world(ui, s).filter(|w| w.online) else {
        return;
    };
    let Ok(connection) = s.vtt.connection(&conn.id) else {
        return;
    };
    let (weak, inbox) = (ui.as_weak(), s.vtt.inbox.clone());
    std::thread::spawn(move || {
        let result = conn.link.structure(&connection, &world);
        answer(&inbox, &weak, Answer::Structure(world.id, result));
    });
}

fn folders_listed(
    ui: &MainWindow,
    s: &mut State,
    world: &str,
    result: Result<VttStructure, LinkError>,
) {
    // An answer for a world no longer picked is dropped.
    if selected_world(ui, s).is_none_or(|w| w.id != world) {
        return;
    }
    match result {
        Ok(structure) => s.vtt.structure = structure,
        Err(e) => ui.set_vtt_note(format!("Could not list the folders: {e}").into()),
    }
    if let Some(conn) = chosen(ui, s) {
        show_folders(ui, s, &conn);
    }
}

/// *Create*: a folder named as typed, inside the picked one (or at the top).
fn create_folder(ui: &MainWindow, s: &mut State) {
    let Some(conn) = chosen(ui, s) else {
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
    let connection = match s.vtt.connection(&conn.id) {
        Ok(c) => c,
        Err(e) => {
            ui.set_vtt_note(e.into());
            return;
        }
    };
    let parent = parent_folder(ui, s);
    ui.set_vtt_note(format!("Creating “{name}”…").into());
    let (weak, inbox) = (ui.as_weak(), s.vtt.inbox.clone());
    std::thread::spawn(move || {
        let result = conn
            .link
            .create_folder(&connection, &world, &name, parent.as_ref());
        answer(&inbox, &weak, Answer::Created(result));
    });
}

fn folder_created(ui: &MainWindow, s: &mut State, result: Result<VttFolder, LinkError>) {
    let Some(conn) = chosen(ui, s) else {
        return;
    };
    match result {
        Ok(folder) => {
            ui.set_vtt_note(format!("Folder “{}” created.", folder.label()).into());
            ui.set_vtt_new_folder(SharedString::new());
            ui.set_vtt_adding_folder(false);
            // Picked next: the map's scene goes into it.
            s.vtt.set_option(&conn.id, FOLDER, folder.id.clone());
            s.vtt.structure.folders.push(folder.clone());
            s.vtt.structure.folders.sort();
            s.vtt.rows = places::rows(&s.vtt.structure);
            show_folders(ui, s, &conn);
            if let Some(i) = s
                .vtt
                .rows
                .iter()
                .position(|r| r.place == Place::Folder(folder.clone()))
            {
                ui.set_vtt_row(i32::try_from(i).unwrap_or(0));
                s.vtt.picked = Some(Place::Folder(folder.clone()));
                show_plan(ui, s);
            }
        }
        Err(e) => ui.set_vtt_note(format!("Could not create the folder: {e}").into()),
    }
}

/// Lists the worlds the relay reaches, in the background.
fn refresh(ui: &MainWindow, s: &mut State) {
    let Some(conn) = chosen(ui, s) else {
        return;
    };
    if s.vtt.busy {
        return;
    }
    let connection = match s.vtt.connection(&conn.id) {
        Ok(c) => c,
        Err(e) => {
            ui.set_vtt_note(e.into());
            return;
        }
    };
    s.vtt.busy = true;
    ui.set_vtt_busy(true);
    ui.set_vtt_note("Asking the relay for its worlds…".into());
    s.vtt.worlds_of = Some(conn.id.clone());
    let (weak, inbox) = (ui.as_weak(), s.vtt.inbox.clone());
    std::thread::spawn(move || {
        let result = conn.link.worlds(&connection);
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
    if let Some(conn) = chosen(ui, s) {
        show_worlds(ui, s, &conn);
    }
    load_folders(ui, s);
}

/// The world picked in the dialog, remembered for next time.
fn picked_world(ui: &MainWindow, s: &mut State, conn: &Conn) -> Option<World> {
    let world = usize::try_from(ui.get_vtt_world())
        .ok()
        .and_then(|i| s.vtt.worlds.get(i))
        .cloned()?;
    s.vtt.set_option(&conn.id, WORLD, world.id.clone());
    Some(world)
}

/// Sends the map: checks whether the world has its scene already (in the
/// background), asks before updating it, then bakes and sends.
fn send(ui: &MainWindow, s: &mut State) {
    let Some(conn) = chosen(ui, s) else {
        return;
    };
    if s.exporting || s.session.exporting() || s.vtt.busy {
        s.status = "An export is still running".into();
        return;
    }
    let connection = match s.vtt.connection(&conn.id) {
        Ok(c) => c,
        Err(e) => {
            ui.set_vtt_note(e.into());
            return;
        }
    };
    let Some(world) = picked_world(ui, s, &conn) else {
        ui.set_vtt_note("Pick a world first (↻ lists them).".into());
        return;
    };
    if !world.online {
        ui.set_vtt_note(format!("“{}” isn't open: open it as GM, then send.", world.title).into());
        return;
    }
    rename(ui, s);
    take_options(ui, s, &conn.id);
    let own = s
        .vtt
        .own_scene(&conn, &world.id, s.session.document().scene());
    let target = selected_place(ui, s);
    if let Place::Folder(f) = &target {
        s.vtt.set_option(&conn.id, FOLDER, f.id.clone());
    }
    let (scene_id, place) = places::aim(&target, &own);
    ui.invoke_close_export();
    s.exporting = true;
    s.status = format!("Checking “{}”…", world.title);
    let (weak, inbox) = (ui.as_weak(), s.vtt.inbox.clone());
    std::thread::spawn(move || {
        let state = conn.link.scene_state(&connection, &world, &scene_id);
        let check = Check {
            conn,
            connection,
            world,
            scene: scene_id,
            place,
            quick: false,
            state,
        };
        answer(&inbox, &weak, Answer::Checked(Box::new(check)));
    });
}

/// *Update in Foundry*: sends the map again where it went last (the world
/// picked last, the scene it was sent to), without the dialog; asks only
/// before replacing a scene MapSloth didn't send. Without a world picked
/// yet, it opens the dialog.
fn quick_send(ui: &MainWindow, s: &mut State) {
    // The connection sent with last, like services (ADR-0074).
    let found = last_target(s);
    let Some((
        conn,
        VttTarget {
            link,
            connection,
            world,
            scene,
            smaller_images: _,
            options: _,
        },
    )) = found
    else {
        // Later: their handlers borrow the state this one holds.
        let none = s.vtt.connections().is_empty();
        let _ = ui.as_weak().upgrade_in_event_loop(move |ui| {
            if none {
                ui.invoke_ui_command("vtt-connections".into());
            } else {
                ui.invoke_open_send(1);
            }
        });
        return;
    };
    if s.exporting || s.session.exporting() || s.vtt.busy {
        s.status = "An export is still running".into();
        return;
    }
    let scene = scene.unwrap_or_else(|| link.scene_id(s.session.document().scene()));
    s.exporting = true;
    s.status = format!("Updating in {}…", link.name());
    let (weak, inbox) = (ui.as_weak(), s.vtt.inbox.clone());
    std::thread::spawn(move || {
        let found = link.worlds(&connection).and_then(|worlds| {
            worlds.into_iter().find(|w| w.id == world).ok_or_else(|| {
                LinkError::Remote("the world sent to last isn't known to the relay any more".into())
            })
        });
        let (world, state) = match found {
            Ok(w) if !w.online => {
                let e = LinkError::Remote(format!("“{}” isn't open: open it as GM", w.title));
                (w, Err(e))
            }
            Ok(w) => {
                let state = link.scene_state(&connection, &w, &scene);
                (w, state)
            }
            Err(e) => (
                World {
                    id: world,
                    world: String::new(),
                    title: String::new(),
                    version: String::new(),
                    system: String::new(),
                    online: false,
                },
                Err(e),
            ),
        };
        let check = Check {
            conn,
            connection,
            world,
            scene,
            place: None,
            quick: true,
            state,
        };
        answer(&inbox, &weak, Answer::Checked(Box::new(check)));
    });
}

/// The name typed in the dialog becomes the map's name (one undo step,
/// saved with the map), so the next send and the file export keep it.
fn rename(ui: &MainWindow, s: &mut State) {
    let name = ui.get_vtt_scene_name().trim().to_string();
    if name.is_empty() || name == s.session.document().scene().name {
        return;
    }
    if let Err(e) = s
        .session
        .document_mut()
        .editor_mut()
        .execute(&RenameMapCommand { name })
    {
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
            Answer::Structure(world, result) => folders_listed(ui, s, &world, result),
            Answer::Created(result) => folder_created(ui, s, result),
            Answer::Probed(id, result, sounds) => {
                connections::probed(ui, s, &id, &result, &sounds);
            }
        }
    }
}

fn checked(ui: &MainWindow, s: &mut State, check: Check) {
    let Check {
        conn,
        connection,
        world,
        scene: scene_id,
        place,
        quick,
        state,
    } = check;
    let state = match state {
        Ok(state) => state,
        Err(e) => return failed(s, &e.to_string()),
    };
    let go = match state {
        SceneState::Missing => true,
        SceneState::Sent if quick => true,
        SceneState::Sent => confirm_update(&s.session.document().scene().name, &world.title),
        SceneState::Other => confirm_replace(&world.title),
    };
    if !go {
        s.exporting = false;
        s.status = "Not sent".into();
        return;
    }
    // The map is updated there from now on (also by *Update in Foundry*).
    let smaller_images = s.vtt.option(&conn.id, SMALLER) == "1";
    let options = scene_options(s, &conn.id);
    let link = conn.link;
    let own = link.scene_id(s.session.document().scene());
    s.vtt
        .set_option(&conn.id, &sent_key(&world.id, &own), scene_id.clone());
    s.vtt.set_option(&conn.id, WORLD, world.id.clone());
    s.vtt.sent_with(&conn.id);
    let ppc = export::resolution(ui);
    let folder = s
        .session
        .document()
        .title()
        .trim_end_matches(" *")
        .to_string();
    let scene = s.session.document().scene().clone();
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
            let (levels, art) = bake::for_export(
                &scene,
                &lookup,
                images.as_ref(),
                BakeOptions {
                    pixels_per_cell: ppc,
                },
                exporter.split_overhead(),
                exporter.drawn_by_vtt(),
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
                    &Destination {
                        world: &world,
                        scene: &scene_id,
                        folder: place.as_deref(),
                        files: &folder,
                        smaller_images,
                        options,
                    },
                    &scene,
                    &levels,
                    &art,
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
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    let images = match (sent.images, sent.unchanged) {
        (n, 0) => format!("{n} image{}", plural(n)),
        (0, _) => "images unchanged".to_string(),
        (n, u) => format!("{n} image{} uploaded, {u} unchanged", plural(n)),
    };
    format!("Sent to “{}”: {what}, {images}{missing}.", world.title)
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

/// Asks before updating a scene MapSloth didn't send in `world`.
fn confirm_replace(world: &str) -> bool {
    MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title("Replace that scene's walls and lights?")
        .set_description(format!(
            "MapSloth didn't send the scene picked in “{world}”. Updating it with this map \
             replaces all its walls, doors, lights, regions and levels (and their images); \
             tokens, notes, tiles and drawings stay.\n\nUpdate it?"
        ))
        .set_buttons(MessageButtons::YesNo)
        .show()
        == MessageDialogResult::Yes
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.set_export_targets(ModelRc::new(VecModel::from(targets(&state.borrow()))));
    ui.on_vtt_refresh(action(ui, state, refresh));
    ui.on_vtt_send(action(ui, state, send));
    connections::connect(ui, state);
    ui.on_vtt_world_picked(action(ui, state, load_folders));
    ui.on_vtt_row_picked(action(ui, state, |ui, s| {
        s.vtt.picked = Some(selected_place(ui, s));
        show_plan(ui, s);
    }));
    ui.on_vtt_quick_send(action(ui, state, quick_send));
    ui.on_vtt_create_folder(action(ui, state, create_folder));
    ui.on_vtt_opened(action(ui, state, |ui, s| {
        s.vtt.picked = None;
        ui.set_vtt_scene_name(s.session.document().scene().name.clone().into());
    }));
    ui.on_vtt_target_changed(action(ui, state, |ui, s| {
        show(ui, s);
        if chosen(ui, s).is_none() {
            return;
        }
        if s.vtt.worlds.is_empty() {
            refresh(ui, s);
        } else {
            // The world changes while the dialog is closed: listed afresh.
            ui.set_vtt_note(SharedString::new());
            load_folders(ui, s);
        }
    }));
    ui.on_vtt_answered(action(ui, state, answered));
    ui.on_vtt_progress(with_state(ui, state, |_, s, step: SharedString| {
        s.status = step.into();
    }));
}

#[cfg(test)]
mod tests {
    use mapsloth_application::bake::{LevelBake, SeparateArt};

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
            unchanged: 0,
            removed: 0,
        };
        assert_eq!(
            message(&world(true), &new, 0),
            "Sent to “Dev”: scene created, 2 images."
        );
        let again = Sent {
            created: false,
            images: 1,
            unchanged: 3,
            removed: 3,
        };
        assert_eq!(
            message(&world(true), &again, 1),
            "Sent to “Dev”: scene updated, 3 changed or removed, 1 image uploaded, 3 unchanged (1 missing asset left out)."
        );
        let same = Sent {
            created: false,
            images: 0,
            unchanged: 4,
            removed: 0,
        };
        assert_eq!(
            message(&world(true), &same, 0),
            "Sent to “Dev”: scene updated, images unchanged."
        );
    }

    struct FakeVttLink;

    impl VttLink for FakeVttLink {
        fn id(&self) -> &str {
            "foundry"
        }
        fn name(&self) -> &str {
            "Foundry VTT"
        }
        fn exporter(&self) -> &dyn mapsloth_plugin_api::Exporter {
            unimplemented!()
        }
        fn worlds(&self, _: &Connection) -> Result<Vec<World>, LinkError> {
            Ok(Vec::new())
        }
        fn scene_id(&self, _: &Scene) -> String {
            String::new()
        }
        fn scene_state(&self, _: &Connection, _: &World, _: &str) -> Result<SceneState, LinkError> {
            Ok(SceneState::Missing)
        }
        fn structure(&self, _: &Connection, _: &World) -> Result<VttStructure, LinkError> {
            Ok(VttStructure::default())
        }
        fn create_folder(
            &self,
            _: &Connection,
            _: &World,
            _: &str,
            _: Option<&VttFolder>,
        ) -> Result<VttFolder, LinkError> {
            unimplemented!()
        }
        fn send(
            &self,
            _: &Connection,
            _: &Destination<'_>,
            _: &Scene,
            _: &[LevelBake],
            _: &SeparateArt,
            _: &mut dyn FnMut(&str),
        ) -> Result<Sent, LinkError> {
            unimplemented!()
        }
    }

    #[test]
    fn settings_from_before_named_connections_become_the_first_one() {
        let secrets = Arc::new(MemorySecretStore::default());
        secrets.set("foundry", "secret").unwrap();
        let mut vtt = Vtt::new(vec![Arc::new(FakeVttLink)], Some(secrets.clone()));
        // As ADR-0073 kept them: under the link's id, no name or kind.
        vtt.set_option("foundry", URL, "http://relay:3010".into());
        vtt.set_option("foundry", WORLD, "fvtt_1".into());
        let all = vtt.connections();
        assert_eq!(all.len(), 1);
        assert_eq!(vtt.name(&all[0]), "Foundry VTT");
        let connection = vtt.connection("foundry").unwrap();
        assert_eq!(connection.url, "http://relay:3010");
        assert_eq!(connection.key, "secret", "the same key");
        // A second one: its own key file, named apart.
        vtt.set_option("foundry-2", LINK, "foundry".into());
        vtt.set_option("foundry-2", NAME, "Friend's server".into());
        let all = vtt.connections();
        assert_eq!(vtt.name(&all[1]), "Friend's server");
        assert!(
            vtt.connection("foundry-2")
                .unwrap_err()
                .contains("relay address")
        );
        vtt.set_option("foundry-2", URL, "http://friend:3010".into());
        assert!(vtt.connection("foundry-2").unwrap_err().contains("API key"));
        // Sent with last: where services send.
        vtt.sent_with("foundry-2");
        assert_eq!(vtt.option("foundry-2", LAST), "1");
        vtt.sent_with("foundry");
        assert_eq!(vtt.option("foundry-2", LAST), "");
    }

    #[test]
    fn removing_a_connection_removes_its_key() {
        let secrets = Arc::new(MemorySecretStore::default());
        let mut vtt = Vtt::new(vec![Arc::new(FakeVttLink)], Some(secrets.clone()));
        vtt.set_option("foundry", URL, "http://relay".into());
        vtt.set_key("foundry", "secret").unwrap();
        assert_eq!(vtt.kept("foundry"), Some(Kept::PasswordStore));
        connections::remove_connection(&mut vtt, "foundry").unwrap();
        assert!(vtt.connections().is_empty());
        assert_eq!(secrets.get("foundry").unwrap(), None, "the key went too");
    }
}
