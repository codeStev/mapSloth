//! Sending the map straight into a running VTT (ADR-0073): the send
//! dialog's targets are the connections set up in *VTT connections*
//! (ADR-0077), each a link with its relay and key. Listing worlds and
//! folders, checking the scene and baking and sending run as background
//! jobs.

mod connections;
mod places;

use std::{collections::BTreeMap, sync::Arc};

use mapsloth_application::{
    bake::{BakeError, LibraryLookup},
    secrets::{Kept, Secret, SecretStore},
};
use mapsloth_domain::{command::RenameMapCommand, scene::Scene};
use mapsloth_plugin_api::{
    Connection, Destination, LinkError, SceneOptions, SceneState, Sent, VttFolder, VttLink,
    VttStructure, VttTarget, World, bake_for, baked_share, baking,
};

pub use self::connections::{ConnForm, ConnView};
use self::places::{Place, Row};
use crate::{
    Event, Pending, Session,
    activity::{Kind, Outcome, Task},
    export::{left_out, map_name},
};

/// Setting keys of a connection (ADR-0077); its key lives in the secret
/// store. A connection's settings are kept under its id; `link` names its
/// kind (default: the id, as settings from before ADR-0077 have it).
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

/// A connection: its id (settings, key) and its link.
#[derive(Clone)]
pub(crate) struct Conn {
    id: String,
    link: Arc<dyn VttLink>,
}

/// What the send dialog shows (lists, choices and notes; the fields the
/// user types come with [`Event::FillSendFields`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct VttView {
    /// *Send to*: "File", then each connection.
    pub targets: Vec<String>,
    /// A request is running.
    pub busy: bool,
    /// What the dialog says (worlds found, what went wrong).
    pub note: String,
    /// The worlds the relay reaches, as listed.
    pub worlds: Vec<String>,
    /// The world picked.
    pub world: Option<usize>,
    /// The *Where* tree of the picked world.
    pub rows: Vec<VttRow>,
    /// The row picked.
    pub row: usize,
    /// What *Send* does with the picked row.
    pub plan: String,
    /// Why *Send* isn't possible now; empty when it is.
    pub blocked: String,
}

/// A row of the *Where* tree.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct VttRow {
    /// Its text.
    pub label: String,
    /// How deep it is indented.
    pub depth: i32,
    /// Whether it is a folder (or the top level) rather than a scene.
    pub folder: bool,
    /// "this map" for the scene the map was sent to.
    pub meta: String,
}

/// What the user fills in when sending.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SendForm {
    /// The scene's name (the map takes it).
    pub scene_name: String,
    /// Shown in the VTT's navigation.
    pub navigation: bool,
    /// Activated for the players.
    pub activate: bool,
    /// Starts at the map's view.
    pub start_view: bool,
    /// Pixels per grid cell.
    pub ppc: u32,
}

/// The send after the scene check.
pub(crate) struct Check {
    conn: Conn,
    connection: Connection,
    world: World,
    /// The scene (id) created or updated.
    scene: String,
    /// The folder (id) the scene goes into.
    place: Option<String>,
    /// *Update in Foundry*: no question for the map's own scene.
    quick: bool,
    ppc: u32,
    /// The send, shown while it runs.
    task: Task,
}

/// A send's title in the activities.
fn title(map: &str, to: &str) -> String {
    format!("Send to {to}: {}", map_name(map))
}

/// The links, the connections set up for them, the send dialog's choices
/// and the worlds and folders last listed.
pub(crate) struct Vtt {
    links: Vec<Arc<dyn VttLink>>,
    /// The connections' API keys, by connection id (ADR-0078).
    secrets: Arc<dyn SecretStore>,
    /// Settings by connection id (name, link, relay URL, last world, …).
    options: BTreeMap<String, BTreeMap<String, String>>,
    /// The worlds of a connection (its id), as listed last.
    worlds: Vec<World>,
    worlds_of: Option<String>,
    /// The send dialog's target (0: File), world and row.
    target: usize,
    world: Option<usize>,
    row: usize,
    /// The scene folders and scenes of the picked world, as listed last,
    /// and the tree of them.
    structure: VttStructure,
    rows: Vec<Row>,
    /// The row picked, kept when the tree is listed again; `None` after a
    /// fresh open.
    picked: Option<Place>,
    /// The scene name typed, for the plan line.
    scene_name: String,
    /// A request is running.
    busy: bool,
    note: String,
    /// The connection shown in *VTT connections*, its note and whether its
    /// check runs.
    editing: Option<String>,
    conn_note: String,
    conn_busy: bool,
    /// Counts up whenever what the dialogs show changes.
    revision: u64,
}

impl Vtt {
    pub(crate) fn new(links: Vec<Arc<dyn VttLink>>, secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            links,
            secrets,
            options: BTreeMap::new(),
            worlds: Vec::new(),
            worlds_of: None,
            target: 0,
            world: None,
            row: 0,
            structure: VttStructure::default(),
            rows: Vec::new(),
            picked: None,
            scene_name: String::new(),
            busy: false,
            note: String::new(),
            editing: None,
            conn_note: String::new(),
            conn_busy: false,
            revision: 0,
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

    /// The connection chosen as the send target (not *File*).
    fn chosen(&self) -> Option<Conn> {
        let i = self.target.checked_sub(1)?;
        self.connections().into_iter().nth(i)
    }

    /// The world picked in the dialog.
    fn selected_world(&self) -> Option<World> {
        self.world.and_then(|i| self.worlds.get(i)).cloned()
    }

    /// The row picked in the *Where* tree.
    fn selected_place(&self) -> Place {
        self.rows
            .get(self.row)
            .map_or(Place::Top, |r| r.place.clone())
    }

    /// The folder a new folder goes into: the picked one, or the picked
    /// scene's.
    fn parent_folder(&self) -> Option<VttFolder> {
        match self.selected_place() {
            Place::Top => None,
            Place::Folder(f) => Some(f),
            Place::Scene(scene) => {
                let id = scene.folder?;
                self.structure.folders.iter().find(|f| f.id == id).cloned()
            }
        }
    }

    /// [`Session::vtt_target`] with its connection.
    fn last_target(&self, scene: &Scene) -> Option<(Conn, VttTarget)> {
        let mut all = self.connections();
        all.sort_by_key(|c| self.option(&c.id, LAST) != "1");
        all.into_iter().find_map(|conn| {
            let world = self.option(&conn.id, WORLD);
            let connection = self.connection(&conn.id).ok()?;
            let own = conn.link.scene_id(scene);
            let sent = self.option(&conn.id, &sent_key(&world, &own));
            let target = VttTarget {
                link: Arc::clone(&conn.link),
                connection,
                world,
                scene: (!sent.is_empty()).then_some(sent),
                smaller_images: self.option(&conn.id, SMALLER) == "1",
                options: SceneOptions {
                    navigation: self.option(&conn.id, NAVIGATION) != "0",
                    activate: false,
                    start_view: None,
                },
            };
            (!target.world.is_empty()).then_some((conn, target))
        })
    }
}

/// The setting naming the scene a map (by its own scene id) was last
/// sent to in `world`.
fn sent_key(world: &str, own: &str) -> String {
    format!("scene.{world}.{own}")
}

/// `world` as the dialog lists it.
fn label(world: &World) -> String {
    let state = if world.online { "" } else { " – offline" };
    format!("{} (Foundry {}){state}", world.title, world.version)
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
    let missing = left_out(missing);
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    let images = match (sent.images, sent.unchanged) {
        (n, 0) => format!("{n} image{}", plural(n)),
        (0, _) => "images unchanged".to_string(),
        (n, u) => format!("{n} image{} uploaded, {u} unchanged", plural(n)),
    };
    format!("Sent to “{}”: {what}, {images}{missing}.", world.title)
}

impl Session {
    /// Counts up whenever what the VTT dialogs show changes.
    pub fn vtt_revision(&self) -> u64 {
        // An export starting or ending changes whether *Send* is possible.
        self.vtt.revision * 2 + u64::from(self.exporting())
    }

    /// Why the map can't be sent now; empty when it can.
    fn send_blocked(&self) -> String {
        let vtt = &self.vtt;
        if self.exporting() {
            return "An export is still running.".into();
        }
        if vtt.busy {
            return "Waiting for the relay…".into();
        }
        match vtt.selected_world() {
            None if vtt.worlds.is_empty() => "No world to send to yet.".into(),
            None => "Pick a world to send to.".into(),
            Some(w) if !w.online => {
                format!("“{}” isn't open: open it as GM, then refresh.", w.title)
            }
            Some(_) => String::new(),
        }
    }

    fn vtt_changed(&mut self) {
        self.vtt.revision += 1;
    }

    /// What the send dialog shows.
    pub fn vtt_view(&self) -> VttView {
        let vtt = &self.vtt;
        let own = vtt
            .chosen()
            .zip(vtt.selected_world())
            .map(|(conn, w)| vtt.own_scene(&conn, &w.id, self.document.scene()))
            .unwrap_or_default();
        VttView {
            targets: self.vtt_targets(),
            busy: vtt.busy,
            note: vtt.note.clone(),
            worlds: vtt.worlds.iter().map(label).collect(),
            world: vtt.world,
            rows: vtt
                .rows
                .iter()
                .map(|r| VttRow {
                    label: r.label(),
                    depth: r.depth,
                    folder: !matches!(r.place, Place::Scene(_)),
                    meta: match &r.place {
                        Place::Scene(scene) if scene.id == own => "this map".into(),
                        _ => String::new(),
                    },
                })
                .collect(),
            row: vtt.row,
            plan: if vtt.selected_world().is_some() && vtt.chosen().is_some() {
                places::plan(
                    &vtt.structure,
                    &vtt.selected_place(),
                    &own,
                    vtt.scene_name.trim(),
                )
            } else {
                String::new()
            },
            blocked: self.send_blocked(),
        }
    }

    /// *Send to*: "File", then each connection by name.
    pub fn vtt_targets(&self) -> Vec<String> {
        std::iter::once("File".to_string())
            .chain(self.vtt.connections().iter().map(|c| self.vtt.name(c)))
            .collect()
    }

    /// The export format of send target `target` (0: File, none).
    pub fn vtt_exporter(&self, target: usize) -> Option<Arc<dyn VttLink>> {
        let i = target.checked_sub(1)?;
        self.vtt.connections().into_iter().nth(i).map(|c| c.link)
    }

    /// Where services send maps (ADR-0074): the connection sent with last
    /// (else the first with a world picked), its world and the scene the
    /// open map went to there.
    pub fn vtt_target(&self) -> Option<VttTarget> {
        self.vtt.last_target(self.document.scene()).map(|(_, t)| t)
    }

    /// Where door sounds come from (ADR-0086): the world picked last with
    /// the connection sent with last, else with the first one set up that
    /// has a world picked.
    pub fn vtt_sound_source(&self) -> Option<(Arc<dyn VttLink>, Connection, String)> {
        let vtt = &self.vtt;
        let mut all = vtt.connections();
        all.sort_by_key(|c| vtt.option(&c.id, LAST) != "1");
        all.into_iter().find_map(|c| {
            let world = vtt.option(&c.id, WORLD);
            let connection = vtt.connection(&c.id).ok()?;
            (!world.is_empty()).then(|| (Arc::clone(&c.link), connection, world))
        })
    }

    /// The connections' settings, for the settings file.
    pub fn vtt_settings(&self) -> BTreeMap<String, BTreeMap<String, String>> {
        self.vtt.options.clone()
    }

    /// Takes over the connections' settings from the settings file.
    pub fn restore_vtt_settings(&mut self, options: BTreeMap<String, BTreeMap<String, String>>) {
        self.vtt.options = options;
        self.vtt_changed();
    }

    /// The send dialog opened on `target`: the map's name to send under,
    /// the picked row forgotten.
    pub(crate) fn vtt_opened(&mut self, target: usize) {
        self.vtt.target = target;
        self.vtt.picked = None;
        self.vtt.scene_name = self.document.scene().name.clone();
        self.fill_send_fields();
        self.vtt_changed();
    }

    /// The dialog's fields for the chosen connection.
    fn fill_send_fields(&mut self) {
        let vtt = &self.vtt;
        let options = vtt.chosen().map(|c| {
            (
                vtt.option(&c.id, NAVIGATION) != "0",
                vtt.option(&c.id, ACTIVATE) == "1",
                vtt.option(&c.id, START_VIEW) == "1",
            )
        });
        let (navigation, activate, start_view) = options.unwrap_or((true, false, false));
        self.events.push_back(Event::FillSendFields {
            scene_name: vtt.scene_name.clone(),
            navigation,
            activate,
            start_view,
        });
    }

    /// The send target changed: its worlds are listed (or its folders, if
    /// the worlds are known).
    pub(crate) fn vtt_target_changed(&mut self, target: usize) {
        self.vtt.target = target;
        self.vtt_changed();
        let Some(conn) = self.vtt.chosen() else {
            return;
        };
        if self.vtt.worlds_of.as_deref() != Some(conn.id.as_str()) {
            self.vtt.worlds.clear();
            self.vtt.structure = VttStructure::default();
        }
        self.vtt.world = self.last_world(&conn);
        self.fill_send_fields();
        if self.vtt.worlds.is_empty() {
            self.vtt_refresh();
        } else {
            // The world changes while the dialog is closed: listed afresh.
            self.vtt.note.clear();
            self.load_folders();
        }
    }

    /// The world sent to last with `conn`, among those listed.
    fn last_world(&self, conn: &Conn) -> Option<usize> {
        let last = self.vtt.option(&conn.id, WORLD);
        self.vtt.worlds.iter().position(|w| w.id == last)
    }

    /// Lists the worlds the relay reaches, in the background.
    pub(crate) fn vtt_refresh(&mut self) {
        let Some(conn) = self.vtt.chosen() else {
            return;
        };
        if self.vtt.busy {
            return;
        }
        let connection = match self.vtt.connection(&conn.id) {
            Ok(c) => c,
            Err(e) => {
                self.vtt.note = e;
                self.vtt_changed();
                return;
            }
        };
        self.vtt.busy = true;
        self.vtt.note = "Asking the relay for its worlds…".into();
        self.vtt.worlds_of = Some(conn.id.clone());
        self.vtt_changed();
        self.spawn(move |report| {
            let result = conn.link.worlds(&connection);
            report.send(move |session| session.worlds_listed(&conn, result));
        });
    }

    fn worlds_listed(&mut self, conn: &Conn, result: Result<Vec<World>, LinkError>) {
        self.vtt.busy = false;
        match result {
            Ok(worlds) => {
                let online = worlds.iter().filter(|w| w.online).count();
                self.vtt.note = match (worlds.len(), online) {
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
                };
                self.vtt.worlds = worlds;
            }
            Err(e) => {
                self.vtt.worlds.clear();
                self.vtt.note = e.to_string();
            }
        }
        self.vtt.world = self.last_world(conn);
        self.vtt_changed();
        self.load_folders();
    }

    /// A world was picked: its folders are listed.
    pub(crate) fn vtt_world_picked(&mut self, world: Option<usize>) {
        self.vtt.world = world;
        self.load_folders();
    }

    /// Lists the picked world's scene folders in the background.
    fn load_folders(&mut self) {
        self.vtt.structure = VttStructure::default();
        self.show_folders();
        let Some(conn) = self.vtt.chosen() else {
            return;
        };
        let Some(world) = self.vtt.selected_world().filter(|w| w.online) else {
            return;
        };
        let Ok(connection) = self.vtt.connection(&conn.id) else {
            return;
        };
        self.spawn(move |report| {
            let result = conn.link.structure(&connection, &world);
            report.send(move |session| session.folders_listed(&world.id, result));
        });
    }

    /// The tree of the picked world; the map's scene, else the folder used
    /// last, is preselected.
    fn show_folders(&mut self) {
        let vtt = &mut self.vtt;
        vtt.rows = places::rows(&vtt.structure);
        let own = vtt
            .chosen()
            .zip(vtt.selected_world())
            .map(|(conn, w)| vtt.own_scene(&conn, &w.id, self.document.scene()))
            .unwrap_or_default();
        let last_folder = vtt
            .chosen()
            .map(|c| vtt.option(&c.id, FOLDER))
            .unwrap_or_default();
        let kept = vtt
            .picked
            .as_ref()
            .and_then(|p| places::position(&vtt.rows, p));
        vtt.row = kept.unwrap_or_else(|| places::preselect(&vtt.rows, &own, &last_folder));
        self.vtt_changed();
    }

    fn folders_listed(&mut self, world: &str, result: Result<VttStructure, LinkError>) {
        // An answer for a world no longer picked is dropped.
        if self.vtt.selected_world().is_none_or(|w| w.id != world) {
            return;
        }
        match result {
            Ok(structure) => self.vtt.structure = structure,
            Err(e) => self.vtt.note = format!("Could not list the folders: {e}"),
        }
        self.show_folders();
    }

    /// A row of the *Where* tree was picked.
    pub(crate) fn vtt_row_picked(&mut self, row: usize, scene_name: String) {
        self.vtt.row = row;
        self.vtt.picked = Some(self.vtt.selected_place());
        self.vtt.scene_name = scene_name;
        self.vtt_changed();
    }

    /// *Create*: a folder named `name`, inside the picked one (or at the
    /// top).
    pub(crate) fn vtt_create_folder(&mut self, name: &str) {
        let Some(conn) = self.vtt.chosen() else {
            return;
        };
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let Some(world) = self.vtt.selected_world().filter(|w| w.online) else {
            self.vtt.note = "Pick an open world first.".into();
            self.vtt_changed();
            return;
        };
        let connection = match self.vtt.connection(&conn.id) {
            Ok(c) => c,
            Err(e) => {
                self.vtt.note = e;
                self.vtt_changed();
                return;
            }
        };
        let parent = self.vtt.parent_folder();
        self.vtt.note = format!("Creating “{name}”…");
        self.vtt_changed();
        self.spawn(move |report| {
            let result = conn
                .link
                .create_folder(&connection, &world, &name, parent.as_ref());
            report.send(move |session| session.folder_created(&conn, result));
        });
    }

    fn folder_created(&mut self, conn: &Conn, result: Result<VttFolder, LinkError>) {
        match result {
            Ok(folder) => {
                self.vtt.note = format!("Folder “{}” created.", folder.label());
                self.events.push_back(Event::FolderCreated);
                // Picked next: the map's scene goes into it.
                self.vtt.set_option(&conn.id, FOLDER, folder.id.clone());
                self.vtt.structure.folders.push(folder.clone());
                self.vtt.structure.folders.sort();
                self.vtt.picked = Some(Place::Folder(folder));
                self.show_folders();
            }
            Err(e) => {
                self.vtt.note = format!("Could not create the folder: {e}");
                self.vtt_changed();
            }
        }
    }

    /// Sends the map: checks whether the world has its scene already (in
    /// the background), asks before updating it, then bakes and sends.
    pub(crate) fn vtt_send(&mut self, form: SendForm) {
        let Some(conn) = self.vtt.chosen() else {
            return;
        };
        if self.exporting() || self.vtt.busy {
            self.set_status("An export is still running".into());
            return;
        }
        let connection = match self.vtt.connection(&conn.id) {
            Ok(c) => c,
            Err(e) => {
                self.vtt.note = e;
                self.vtt_changed();
                return;
            }
        };
        let Some(world) = self.vtt.selected_world() else {
            self.vtt.note = "Pick a world first (↻ lists them).".into();
            self.vtt_changed();
            return;
        };
        self.vtt.set_option(&conn.id, WORLD, world.id.clone());
        if !world.online {
            self.vtt.note = format!("“{}” isn't open: open it as GM, then send.", world.title);
            self.vtt_changed();
            return;
        }
        self.rename_map(&form.scene_name);
        let flag = |on: bool| if on { "1" } else { "0" }.to_string();
        self.vtt
            .set_option(&conn.id, NAVIGATION, flag(form.navigation));
        self.vtt.set_option(&conn.id, ACTIVATE, flag(form.activate));
        self.vtt
            .set_option(&conn.id, START_VIEW, flag(form.start_view));
        let own = self.vtt.own_scene(&conn, &world.id, self.document.scene());
        let target = self.vtt.selected_place();
        if let Place::Folder(f) = &target {
            self.vtt.set_option(&conn.id, FOLDER, f.id.clone());
        }
        let (scene, place) = places::aim(&target, &own);
        self.events.push_back(Event::CloseSendDialog);
        let title = title(&self.document.scene().name, conn.link.name());
        let what = format!("Checking “{}”…", world.title);
        let task = self.begin(Kind::Export, title, what);
        let check = Check {
            conn,
            connection,
            world,
            scene,
            place,
            quick: false,
            ppc: form.ppc,
            task,
        };
        self.check_scene(check);
    }

    /// Asks the VTT whether it has the scene, in the background.
    fn check_scene(&self, check: Check) {
        self.spawn(move |report| {
            let state = check
                .conn
                .link
                .scene_state(&check.connection, &check.world, &check.scene);
            report.send(move |session| session.scene_checked(check, state));
        });
    }

    /// *Update in Foundry*: sends the map again where it went last (the
    /// world picked last, the scene it was sent to), without the dialog;
    /// asks only before replacing a scene MapSloth didn't send. Without a
    /// world picked yet, the UI opens the dialog.
    pub(crate) fn vtt_quick_send(&mut self, ppc: u32) {
        let Some((conn, target)) = self.vtt.last_target(self.document.scene()) else {
            self.events.push_back(if self.vtt.connections().is_empty() {
                Event::OpenVttConnections
            } else {
                Event::OpenSendDialog(1)
            });
            return;
        };
        if self.exporting() || self.vtt.busy {
            self.set_status("An export is still running".into());
            return;
        }
        let VttTarget {
            link,
            connection,
            world,
            scene,
            ..
        } = target;
        let scene = scene.unwrap_or_else(|| link.scene_id(self.document.scene()));
        let title = title(&self.document.scene().name, link.name());
        let what = format!("Looking for the scene in {}…", link.name());
        let task = self.begin(Kind::Export, title, what);
        let of = self.document.scene().id;
        self.retry_with(task.id(), move |session| {
            if session.same_map(of) {
                session.vtt_quick_send(ppc);
            }
        });
        self.spawn(move |report| {
            let found = link.worlds(&connection).and_then(|worlds| {
                worlds.into_iter().find(|w| w.id == world).ok_or_else(|| {
                    LinkError::Remote(
                        "the world sent to last isn't known to the relay any more".into(),
                    )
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
                ppc,
                task,
            };
            report.send(move |session| session.scene_checked(check, state));
        });
    }

    /// The name typed in the dialog becomes the map's name (one undo step,
    /// saved with the map), so the next send and the file export keep it.
    fn rename_map(&mut self, name: &str) {
        let name = name.trim().to_string();
        if name.is_empty() || name == self.document.scene().name {
            return;
        }
        if let Err(e) = self
            .document
            .editor_mut()
            .execute(&RenameMapCommand { name })
        {
            self.set_status(format!("Could not rename the map: {e}"));
        }
    }

    /// The scene check came back: asks before updating a scene, then
    /// bakes and sends.
    fn scene_checked(&mut self, check: Check, state: Result<SceneState, LinkError>) {
        let state = match state {
            Ok(state) => state,
            Err(e) => return self.end(check.task, Outcome::Failed(e.to_string())),
        };
        match state {
            SceneState::Missing => self.bake_and_send(check),
            SceneState::Sent if check.quick => self.bake_and_send(check),
            SceneState::Sent => {
                let event = Event::AskUpdateScene {
                    name: self.document.scene().name.clone(),
                    world: check.world.title.clone(),
                };
                self.ask(event, Pending::SendScene(Box::new(check)));
            }
            SceneState::Other => {
                let event = Event::AskReplaceScene {
                    world: check.world.title.clone(),
                };
                self.ask(event, Pending::SendScene(Box::new(check)));
            }
        }
    }

    pub(crate) fn send_scene_answered(&mut self, check: Check, send: bool) {
        if send {
            self.bake_and_send(check);
        } else {
            self.forget(check.task);
            self.set_status("Not sent".into());
        }
    }

    fn bake_and_send(&mut self, check: Check) {
        let Check {
            conn,
            connection,
            world,
            scene: scene_id,
            place,
            ppc,
            task,
            ..
        } = check;
        // The map is updated there from now on (also by *Update in Foundry*).
        let smaller_images = self.vtt.option(&conn.id, SMALLER) == "1";
        let start_view = (self.vtt.option(&conn.id, START_VIEW) == "1")
            .then_some(self.camera)
            .flatten()
            .map(|c| (c.center, c.zoom));
        let options = SceneOptions {
            navigation: self.vtt.option(&conn.id, NAVIGATION) != "0",
            activate: self.vtt.option(&conn.id, ACTIVATE) == "1",
            start_view,
        };
        let link = conn.link;
        let own = link.scene_id(self.document.scene());
        self.vtt
            .set_option(&conn.id, &sent_key(&world.id, &own), scene_id.clone());
        self.vtt.set_option(&conn.id, WORLD, world.id.clone());
        self.vtt.sent_with(&conn.id);
        let folder = self.document.title().trim_end_matches(" *").to_string();
        let scene = self.document.scene().clone();
        let open_library = Arc::clone(&self.ports.open_library);
        let images = Arc::clone(&self.ports.images);
        // Once sent, *Update in Foundry* sends it there again.
        let of = scene.id;
        self.retry_with(task.id(), move |session| {
            if session.same_map(of) {
                session.vtt_quick_send(ppc);
            }
        });
        self.spawn(move |_| {
            let mut progress = |step: &str, share: Option<f32>| task.tell(step, share);
            let result = (|| {
                let library = open_library().map_err(|e| LinkError::Encode(e.to_string()))?;
                let lookup = LibraryLookup::new(library.as_ref());
                let mut baking =
                    |done, count| progress(&baking(done, count), Some(baked_share(done, count)));
                let baked = bake_for(
                    link.exporter(),
                    &scene,
                    &lookup,
                    images.as_ref(),
                    ppc,
                    &mut baking,
                )
                .map_err(|e| match e {
                    BakeError::Cancelled => LinkError::Cancelled,
                    e => LinkError::Encode(e.to_string()),
                })?;
                let sent = link.send(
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
                    &baked.levels,
                    &baked.art,
                    &mut progress,
                )?;
                Ok(message(&world, &sent, baked.missing.len()))
            })();
            let outcome = match result {
                Ok(message) => Outcome::Done(message, Vec::new()),
                Err(LinkError::Cancelled) => {
                    Outcome::Stopped("Stopped, the scene in the VTT stayed as it was".into())
                }
                Err(e) => Outcome::Failed(e.to_string()),
            };
            task.end(outcome, |_, _| {});
        });
    }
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
}
