//! Mods (ADR-0134): installing them, switching them on and off, and what
//! the running ones add: tools, entries of the Mods menu, export formats
//! and map formats that open. A mod runs only with what the user allowed
//! it; what is allowed is kept in the settings, not in the mod's file.

use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use mapsloth_application::settings::Settings;
use mapsloth_plugin_api::{
    Capability, Exporter, Importer, MapCommand, ModError, ModInfo, ModParts,
};

use crate::{
    Context, Event, FileFilter, Pending, Session,
    activity::{Kind, Outcome, Task},
};

/// Settings key of the mods switched on, with what each may do:
/// `<id> <capability> …`, one mod per line.
const MODS: &str = "mods";

/// A mod as the mod manager lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ModRow {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its version and who made it.
    pub by: String,
    /// What it does.
    pub description: String,
    /// What it may do, in words.
    pub may: String,
    /// Switched on.
    pub on: bool,
    /// Why it doesn't run although it is switched on (empty: it does, or
    /// it is starting).
    pub problem: String,
    /// The last lines it logged.
    pub log: String,
}

/// An installed mod.
struct Installed {
    info: ModInfo,
    /// What the user allowed it; `None`: switched off.
    granted: Option<Vec<Capability>>,
    problem: String,
}

/// A mod the user is asked about.
pub(crate) struct ModRequest {
    path: PathBuf,
    /// What it wants to do.
    wants: Vec<Capability>,
    /// The files picked with it, still to be asked about.
    next: Vec<PathBuf>,
}

/// What a running mod adds, besides its tools (they are among the others).
struct Running {
    id: String,
    commands: Vec<Box<dyn MapCommand>>,
    exporters: Vec<Arc<dyn Exporter>>,
    importers: Vec<Arc<dyn Importer>>,
}

/// The installed mods.
#[derive(Default)]
pub(crate) struct Mods {
    list: Vec<Installed>,
    running: Vec<Running>,
    /// Counts up whenever the list or what runs changes.
    revision: u64,
    /// Counts up with each start, so that one overtaken by a later switch
    /// is dropped.
    start: u64,
    /// The starts awaited, by mod.
    starting: BTreeMap<String, u64>,
}

/// What `capabilities` allow, as lines of words.
fn words(capabilities: &[Capability]) -> Vec<String> {
    if capabilities.is_empty() {
        return vec!["Nothing with your map or library".into()];
    }
    capabilities.iter().map(|c| c.says().into()).collect()
}

/// The version and author of a mod in one line.
fn by(info: &ModInfo) -> String {
    if info.author.is_empty() {
        info.version.clone()
    } else {
        format!("{} by {}", info.version, info.author)
    }
}

impl Session {
    /// The installed mods, by name.
    pub fn mods(&self) -> Vec<ModRow> {
        let row = |m: &Installed| ModRow {
            id: m.info.id.clone(),
            name: m.info.name.clone(),
            by: by(&m.info),
            description: m.info.description.clone(),
            may: words(&m.info.capabilities).join(", "),
            on: m.granted.is_some(),
            problem: m.problem.clone(),
            log: self.ports.mods.log(&m.info.id).join("\n"),
        };
        self.mods.list.iter().map(row).collect()
    }

    /// Counts up whenever mods come, go or start: the tools, the commands
    /// and the export formats may have changed.
    pub fn mods_revision(&self) -> u64 {
        self.mods.revision
    }

    /// The running mods' entries of the Mods menu: command id (for
    /// [`Intent::RunCommand`](crate::Intent::RunCommand)) and title.
    pub(crate) fn mod_commands(&self) -> impl Iterator<Item = (&str, &str)> {
        let commands = self.mods.running.iter().flat_map(|r| &r.commands);
        commands.map(|c| (c.id(), c.title()))
    }

    /// Every export format: the built-in ones, then the mods'.
    pub(crate) fn exporters(&self) -> impl Iterator<Item = &Arc<dyn Exporter>> {
        let mods = self.mods.running.iter().flat_map(|r| &r.exporters);
        self.ports.exporters.iter().chain(mods)
    }

    /// Every map format of other tools that opens, the mods' last.
    pub(crate) fn importers(&self) -> impl Iterator<Item = &Arc<dyn Importer>> {
        let mods = self.mods.running.iter().flat_map(|r| &r.importers);
        self.ports.importers.iter().chain(mods)
    }

    /// Lists the installed mods and starts those switched on in `settings`.
    pub(crate) fn restore_mods(&mut self, settings: &Settings) {
        let on = settings.layout.get(MODS).map_or("", String::as_str);
        let granted: BTreeMap<&str, Vec<Capability>> = on
            .lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                Some((
                    words.next()?,
                    words.filter_map(Capability::from_key).collect(),
                ))
            })
            .collect();
        let installed = self.ports.mods.installed().into_iter();
        self.mods.list = installed
            .map(|info| Installed {
                granted: granted.get(info.id.as_str()).cloned(),
                info,
                problem: String::new(),
            })
            .collect();
        self.mods.revision += 1;
        let on: Vec<String> = self
            .mods
            .list
            .iter()
            .filter(|m| m.granted.is_some())
            .map(|m| m.info.id.clone())
            .collect();
        for id in on {
            self.start_mod(&id, None);
        }
    }

    /// Writes which mods are on into `settings`.
    pub(crate) fn store_mods(&self, settings: &mut Settings) {
        let lines: Vec<String> = self
            .mods
            .list
            .iter()
            .filter_map(|m| {
                let mut line = m.info.id.clone();
                for capability in m.granted.as_ref()? {
                    line.push(' ');
                    line.push_str(capability.key());
                }
                Some(line)
            })
            .collect();
        settings.layout.insert(MODS.into(), lines.join("\n"));
    }

    /// The folder the installed mods are kept in.
    pub fn mods_folder(&self) -> String {
        self.ports.mods.folder().display().to_string()
    }

    /// Asks for mods' files.
    pub(crate) fn install_mod(&mut self) {
        let filter = FileFilter {
            name: "MapSloth mods".into(),
            extensions: vec!["slothmod".into()],
        };
        self.ask(Event::AskMods { filter }, Pending::ModPaths);
    }

    /// Mods' files were picked: asks for the first whether it may do what
    /// it wants; the others follow. Files that are no mods are told.
    pub(crate) fn mods_picked(&mut self, paths: Vec<PathBuf>) {
        let mut paths = paths.into_iter();
        while let Some(path) = paths.next() {
            let info = match self.ports.mods.inspect(&path) {
                Ok(info) => info,
                Err(e) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    self.fail(&format!("Could not install {name}"), e.to_string());
                    continue;
                }
            };
            let replaces = self.mods.list.iter().find(|m| m.info.id == info.id);
            let event = Event::AskInstallMod {
                name: info.name.clone(),
                by: by(&info),
                description: info.description.clone(),
                may: words(&info.capabilities),
                replaces: replaces.map(|m| by(&m.info)),
            };
            let request = ModRequest {
                path,
                wants: info.capabilities,
                next: paths.collect(),
            };
            return self.ask(event, Pending::InstallMod(request));
        }
    }

    /// Installs the mod `request` is about, allowed what it wants, and
    /// starts it; then asks for the next one.
    pub(crate) fn install_mod_answered(
        &mut self,
        request: ModRequest,
        install: bool,
        cx: &mut Context,
    ) {
        let ModRequest { path, wants, next } = request;
        if install {
            self.copy_mod(path, wants, cx);
        }
        self.mods_picked(next);
    }

    /// Copies the mod at `path` to the installed ones in the background.
    fn copy_mod(&mut self, path: PathBuf, granted: Vec<Capability>, cx: &mut Context) {
        let file = path.file_stem().map(|n| n.to_string_lossy().into_owned());
        let title = format!("Mod: {}", file.unwrap_or_default());
        let task = self.begin(Kind::Other, title, "Installing it…".into());
        self.unstoppable(&task);
        let runtime = Arc::clone(&self.ports.mods);
        // Tools of the version running now go before the new ones come.
        self.settle(cx);
        self.spawn(move |report| {
            // It is read again: the file must still want what was allowed.
            let result = runtime.inspect(&path).and_then(|info| {
                if info.capabilities.iter().all(|c| granted.contains(c)) {
                    runtime.install(&path)
                } else {
                    Err(ModError::Invalid("its file changed meanwhile".into()))
                }
            });
            report.send_with_context(move |session, cx| {
                session.mod_installed(result, granted, task, cx);
            });
        });
    }

    fn mod_installed(
        &mut self,
        result: Result<ModInfo, ModError>,
        granted: Vec<Capability>,
        task: Task,
        cx: &mut Context,
    ) {
        let info = match result {
            Ok(info) => info,
            Err(e) => {
                // The dialog of the mods is in front of the activities.
                self.fail("Could not install the mod", e.to_string());
                return self.end(task, Outcome::Failed(e.to_string()));
            }
        };
        self.stop_mod(&info.id, cx);
        let id = info.id.clone();
        let list = &mut self.mods.list;
        list.retain(|m| m.info.id != id);
        list.push(Installed {
            info,
            granted: Some(granted),
            problem: String::new(),
        });
        list.sort_by_key(|m| (m.info.name.to_lowercase(), m.info.id.clone()));
        self.mods.revision += 1;
        self.start_mod(&id, Some(task));
    }

    /// Switches mod `id` on, allowing it what its row says, or off.
    pub(crate) fn switch_mod(&mut self, id: &str, on: bool, cx: &mut Context) {
        let Some(m) = self.mods.list.iter_mut().find(|m| m.info.id == id) else {
            return;
        };
        if m.granted.is_some() == on {
            return;
        }
        m.granted = on.then(|| m.info.capabilities.clone());
        m.problem.clear();
        self.mods.revision += 1;
        if on {
            self.start_mod(id, None);
        } else {
            self.stop_mod(id, cx);
        }
    }

    /// Stops mod `id` and deletes it.
    /// Asks before removing mod `id`: its file goes, and what it was
    /// allowed is forgotten.
    pub(crate) fn ask_to_remove_mod(&mut self, id: String) {
        if let Some(m) = self.mods.list.iter().find(|m| m.info.id == id) {
            let name = m.info.name.clone();
            self.ask(Event::AskRemoveMod { name }, Pending::RemoveMod(id));
        }
    }

    pub(crate) fn remove_mod(&mut self, id: &str, cx: &mut Context) {
        let Some(i) = self.mods.list.iter().position(|m| m.info.id == id) else {
            return;
        };
        self.stop_mod(id, cx);
        if let Err(e) = self.ports.mods.remove(id) {
            return self.fail("Could not remove the mod", e.to_string());
        }
        let removed = self.mods.list.remove(i);
        self.mods.revision += 1;
        self.set_status(format!("Removed {}", removed.info.name));
    }

    /// Starts mod `id` in the background: compiling it takes a moment.
    /// `task` is its installation, over once it runs.
    fn start_mod(&mut self, id: &str, task: Option<Task>) {
        let list = &self.mods.list;
        let Some(granted) = list
            .iter()
            .find(|m| m.info.id == id)
            .and_then(|m| m.granted.clone())
        else {
            return;
        };
        self.mods.start += 1;
        let start = self.mods.start;
        self.mods.starting.insert(id.to_owned(), start);
        let (runtime, id) = (Arc::clone(&self.ports.mods), id.to_owned());
        self.spawn(move |report| {
            let result = runtime.start(&id, &granted);
            report.send(move |session| session.mod_started(&id, start, result, task));
        });
    }

    fn mod_started(
        &mut self,
        id: &str,
        start: u64,
        result: Result<ModParts, ModError>,
        task: Option<Task>,
    ) {
        if self.mods.starting.get(id) != Some(&start) {
            // Switched off, removed or installed again meanwhile.
            if let Some(task) = task {
                self.forget(task);
            }
            return;
        }
        self.mods.starting.remove(id);
        self.mods.revision += 1;
        match result {
            Ok(parts) => {
                self.add_tools(parts.tools);
                self.mods.running.push(Running {
                    id: id.to_owned(),
                    commands: parts.commands,
                    exporters: parts.exporters,
                    importers: parts.importers,
                });
                if let Some(task) = task {
                    let name = self.mods.list.iter().find(|m| m.info.id == id);
                    let name = name.map_or(id, |m| &m.info.name);
                    let done = Outcome::Done(format!("Installed {name}"), Vec::new());
                    self.end(task, done);
                }
            }
            Err(e) => {
                if let Some(m) = self.mods.list.iter_mut().find(|m| m.info.id == id) {
                    m.problem = e.to_string();
                    let status = format!("{} doesn't run: {e}", m.info.name);
                    match task {
                        Some(task) => self.end(task, Outcome::Failed(status)),
                        None => self.set_status(status),
                    }
                }
            }
        }
    }

    /// Takes away what mod `id` added.
    fn stop_mod(&mut self, id: &str, cx: &mut Context) {
        self.mods.starting.remove(id);
        self.remove_tools(&format!("mod:{id}:"), cx);
        self.mods.running.retain(|r| r.id != id);
        self.mods.revision += 1;
    }

    /// Runs entry `id` of the Mods menu.
    pub(crate) fn run_mod_command(&mut self, id: &str, cx: &mut Context) {
        self.settle(cx);
        // Taken out while it runs: it gets the rest of the session's state.
        let found = self.mods.running.iter_mut().find_map(|r| {
            let i = r.commands.iter().position(|c| c.id() == id)?;
            Some((r.id.clone(), i, r.commands.remove(i)))
        });
        let Some((owner, i, mut command)) = found else {
            return;
        };
        let result = self.with_tool_context(cx, |tcx| command.run(tcx));
        match result {
            Ok(said) if said.is_empty() => {}
            Ok(said) => self.set_status(said),
            Err(e) => self.fail(command.title(), e.to_string()),
        }
        if let Some(r) = self.mods.running.iter_mut().find(|r| r.id == owner) {
            r.commands.insert(i, command);
        }
        // It may have logged something.
        self.mods.revision += 1;
    }
}
