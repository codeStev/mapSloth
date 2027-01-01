//! The runtime: which mods are installed, and starting them.

use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::Duration,
};

use mapsloth_application::ports::{AssetError, AssetLibrary, IdGenerator};
use mapsloth_plugin_api::{Capability, ModError, ModInfo, ModParts, ModRuntime};
use wasmtime::{
    Config, Engine,
    component::{Component, Linker},
};

use crate::{
    file, host,
    live::{Log, Module, Shared, State, TICK},
    parts,
};

/// Opens the asset library again, for mods that may search it.
pub type OpenLibrary =
    Arc<dyn Fn() -> Result<Box<dyn AssetLibrary + Send>, AssetError> + Send + Sync>;

/// Makes a source of new ids for a mod's instance.
pub type NewIds = Arc<dyn Fn() -> Box<dyn IdGenerator> + Send + Sync>;

/// The interface's package, as components name it in their imports.
const PACKAGE: &str = "mapsloth:mods/";
/// The interface's version in `wit/mods.wit`: major, minor.
const INTERFACE: (u64, u64) = (1, 1);

/// Runs mods with Wasmtime (ADR-0134).
pub struct WasmModRuntime {
    folder: PathBuf,
    engine: Engine,
    open_library: OpenLibrary,
    new_ids: NewIds,
    logs: Mutex<BTreeMap<String, Log>>,
    /// The clock that stops slow mods runs ([`WasmModRuntime::run_clock`]).
    clock: Mutex<bool>,
    /// Held while a mod is copied into the folder: one at a time.
    installing: Mutex<()>,
}

impl WasmModRuntime {
    /// Mods kept in `folder`, compiled for this computer's processor.
    pub fn new(
        folder: PathBuf,
        open_library: OpenLibrary,
        new_ids: NewIds,
    ) -> Result<Self, String> {
        Self::with(folder, open_library, new_ids, Config::new())
    }

    /// Mods kept in `folder`, interpreted: slower, but needs no memory
    /// that code may be written to and run from, and no signal handlers
    /// beside the platform's own (Android).
    pub fn interpreting(
        folder: PathBuf,
        open_library: OpenLibrary,
        new_ids: NewIds,
    ) -> Result<Self, String> {
        let mut config = Config::new();
        config.signals_based_traps(false);
        config.target("pulley64").map_err(|e| e.to_string())?;
        Self::with(folder, open_library, new_ids, config)
    }

    fn with(
        folder: PathBuf,
        open_library: OpenLibrary,
        new_ids: NewIds,
        mut config: Config,
    ) -> Result<Self, String> {
        config.epoch_interruption(true);
        let engine = Engine::new(&config).map_err(|e| e.to_string())?;
        Ok(Self {
            folder,
            engine,
            open_library,
            new_ids,
            logs: Mutex::default(),
            clock: Mutex::default(),
            installing: Mutex::default(),
        })
    }

    /// Starts the clock with the first mod; without mods nothing wakes the
    /// device. It ticks as long as the engine is there.
    fn run_clock(&self) -> io::Result<()> {
        let mut runs = self.clock.lock().unwrap_or_else(PoisonError::into_inner);
        if *runs {
            return Ok(());
        }
        let weak = self.engine.weak();
        thread::Builder::new()
            .name("mod-clock".into())
            .spawn(move || {
                while let Some(engine) = weak.upgrade() {
                    engine.increment_epoch();
                    drop(engine);
                    thread::sleep(Duration::from_millis(TICK));
                }
            })?;
        *runs = true;
        Ok(())
    }

    fn path(&self, id: &str) -> Result<PathBuf, ModError> {
        if !file::valid_id(id) {
            return Err(ModError::Invalid(format!("{id:?} is no mod's id")));
        }
        Ok(self.folder.join(format!("{id}.{}", file::EXTENSION)))
    }

    fn log_of(&self, id: &str) -> Log {
        let mut logs = self.logs.lock().unwrap_or_else(PoisonError::into_inner);
        logs.entry(id.to_owned()).or_default().clone()
    }

    /// Compiles `code` and links it to what `granted` allows.
    fn compile(&self, id: &str, code: &[u8], granted: &[Capability]) -> Result<Module, ModError> {
        let invalid = |e: wasmtime::Error| ModError::Invalid(e.root_cause().to_string());
        // Only binary components: nothing else is read by the compiler.
        let component = Component::from_binary(&self.engine, code).map_err(invalid)?;
        let mut newer = false;
        for (name, _) in component.component_type().imports(&self.engine) {
            check_import(name, granted)?;
            newer |= version(name).is_some_and(|v| v > INTERFACE);
        }
        // A newer mod still runs if it only uses what is here.
        let unfit = |e: wasmtime::Error| {
            if newer {
                ModError::Invalid("it needs a newer version of MapSloth".into())
            } else {
                invalid(e)
            }
        };
        let mut linker: Linker<State> = Linker::new(&self.engine);
        host::link(&mut linker, granted).map_err(invalid)?;
        Ok(Module {
            engine: self.engine.clone(),
            pre: linker.instantiate_pre(&component).map_err(unfit)?,
            open_library: Arc::clone(&self.open_library),
            new_ids: Arc::clone(&self.new_ids),
            log: self.log_of(id),
        })
    }
}

/// The major and minor version an import's name ends with.
fn version(import: &str) -> Option<(u64, u64)> {
    let mut parts = import.split_once('@')?.1.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// Whether a mod that is `granted` this may import `name`, e.g.
/// `mapsloth:mods/map-read@1.0.0`.
fn check_import(name: &str, granted: &[Capability]) -> Result<(), ModError> {
    let interface = name
        .strip_prefix(PACKAGE)
        .map(|rest| rest.split_once('@').map_or(rest, |(i, _)| i));
    let needs = match interface {
        Some("types" | "log" | "canvas") => return Ok(()),
        Some("map-read") => Capability::ReadMap,
        Some("map-edit") => Capability::EditMap,
        Some("assets") => Capability::ReadAssets,
        _ => {
            return Err(ModError::Invalid(format!(
                "it uses {name}, which mods don't get"
            )));
        }
    };
    if granted.contains(&needs) {
        Ok(())
    } else {
        Err(ModError::Invalid(format!(
            "it uses {:?} without asking for it",
            needs.key()
        )))
    }
}

impl ModRuntime for WasmModRuntime {
    fn folder(&self) -> &Path {
        &self.folder
    }

    fn installed(&self) -> Vec<ModInfo> {
        // There from the start, so that it can be found; installing makes
        // it too, and tells if that fails.
        let _ = fs::create_dir_all(&self.folder);
        let Ok(entries) = fs::read_dir(&self.folder) else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        let mut mods: Vec<ModInfo> = entries
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                let info = file::info(&path).ok()?;
                let place = self.path(&info.id).ok()?;
                // One the user put there gets the name `install` gives,
                // unless that mod is installed already.
                if place != path && (place.exists() || fs::rename(&path, &place).is_err()) {
                    return None;
                }
                seen.insert(info.id.clone()).then_some(info)
            })
            .collect();
        mods.sort_by_key(|m| (m.name.to_lowercase(), m.id.clone()));
        mods
    }

    fn inspect(&self, path: &Path) -> Result<ModInfo, ModError> {
        file::info(path)
    }

    fn install(&self, path: &Path) -> Result<ModInfo, ModError> {
        let (info, code) = file::read(path)?;
        // Compiled once, so that a broken mod isn't installed.
        self.compile(&info.id, &code, &info.capabilities)?;
        let io = |e: io::Error| ModError::Io(e.to_string());
        let _one = self
            .installing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        fs::create_dir_all(&self.folder).map_err(io)?;
        let to = self.path(&info.id)?;
        let partial = to.with_extension("partial");
        fs::copy(path, &partial).map_err(io)?;
        fs::rename(&partial, &to).map_err(io)?;
        Ok(info)
    }

    fn remove(&self, id: &str) -> Result<(), ModError> {
        fs::remove_file(self.path(id)?).map_err(|e| ModError::Io(e.to_string()))
    }

    fn start(&self, id: &str, granted: &[Capability]) -> Result<ModParts, ModError> {
        let (info, code) = file::read(&self.path(id)?)?;
        if let Some(more) = info.capabilities.iter().find(|c| !granted.contains(c)) {
            return Err(ModError::Invalid(format!(
                "it wants {:?}, which you haven't allowed",
                more.key()
            )));
        }
        self.run_clock().map_err(|e| ModError::Io(e.to_string()))?;
        let module = self.compile(id, &code, &info.capabilities)?;
        parts::of(&info, &Shared::new(module))
    }

    fn log(&self, id: &str) -> Vec<String> {
        self.log_of(id).lines()
    }
}
