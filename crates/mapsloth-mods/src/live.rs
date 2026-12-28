//! A mod that runs: its instance, and calls into it with the map at hand.
//!
//! While a call runs, the map's editor is lent to the mod's store
//! ([`Work`]) and taken back afterwards, whether it went well or not.

use std::{
    collections::VecDeque,
    mem,
    sync::{Arc, Mutex, PoisonError},
};

use mapsloth_application::{
    editor::SceneEditor,
    ports::{AssetLibrary, IdGenerator},
    selection::Selection,
};
use mapsloth_domain::{
    geometry::Point,
    id::{LayerId, SceneId},
    scene::{ContentHash, Grid, Scene},
};
use mapsloth_plugin_api::{ModError, ToolContext};
use wasmtime::{
    Engine, Store, StoreLimits, StoreLimitsBuilder, Trap,
    component::{Instance, InstancePre},
};

use crate::{
    host::Canvas,
    runtime::{NewIds, OpenLibrary},
};

/// How often the clock that stops slow mods ticks, in milliseconds.
pub const TICK: u64 = 100;
/// How long a tool may take for an event, in ticks.
pub const EVENT: u64 = 1_000 / TICK;
/// How long everything else may take, in ticks.
pub const TASK: u64 = 30_000 / TICK;

/// The most memory a mod may use.
const MEMORY: usize = 256 * 1024 * 1024;

/// The most lines kept of a mod's log.
const LOG_LINES: usize = 200;
/// The longest line kept, in characters.
const LOG_WIDTH: usize = 500;

/// A mod's log, shared by all of its instances.
#[derive(Clone, Default)]
pub struct Log(Arc<Mutex<VecDeque<String>>>);

impl Log {
    pub fn write(&self, line: &str) {
        let mut lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if lines.len() == LOG_LINES {
            lines.pop_front();
        }
        lines.push_back(line.chars().take(LOG_WIDTH).collect());
    }

    pub fn lines(&self) -> Vec<String> {
        let lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        lines.iter().cloned().collect()
    }
}

/// What a call works on.
pub struct Work {
    pub editor: SceneEditor,
    /// Another level the mod looks at: the map switched to it.
    pub elsewhere: Option<Scene>,
    pub selection: Selection,
    pub picked: Option<ContentHash>,
    pub target_layer: Option<LayerId>,
}

impl Work {
    pub fn on(editor: SceneEditor) -> Self {
        Self {
            editor,
            elsewhere: None,
            selection: Selection::default(),
            picked: None,
            target_layer: None,
        }
    }
}

/// What the host functions of a mod work with.
pub struct State {
    /// None between calls.
    pub work: Option<Work>,
    pub canvas: Canvas,
    pub log: Log,
    pub library: Option<Box<dyn AssetLibrary + Send>>,
    pub outside: Outside,
    limits: StoreLimits,
}

/// What mods get from outside the map.
pub struct Outside {
    pub ids: Box<dyn IdGenerator>,
    pub open_library: OpenLibrary,
}

/// A mod's compiled code, ready to be instantiated any number of times.
#[derive(Clone)]
pub struct Module {
    pub engine: Engine,
    pub pre: InstancePre<State>,
    pub open_library: OpenLibrary,
    pub new_ids: NewIds,
    pub log: Log,
}

/// An instance of a mod.
pub struct Live {
    pub store: Store<State>,
    pub instance: Instance,
}

impl Module {
    /// A fresh instance: nothing of earlier ones is left.
    pub fn instantiate(&self) -> Result<Live, ModError> {
        let limits = StoreLimitsBuilder::new()
            .memory_size(MEMORY)
            .instances(100)
            .memories(10)
            .tables(100)
            .build();
        let state = State {
            work: None,
            canvas: Canvas::default(),
            log: self.log.clone(),
            library: None,
            outside: Outside {
                ids: (self.new_ids)(),
                open_library: Arc::clone(&self.open_library),
            },
            limits,
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        store.set_epoch_deadline(EVENT);
        let instance = self
            .pre
            .instantiate(&mut store)
            .map_err(|e| self.failed(&e))?;
        Ok(Live { store, instance })
    }

    /// Why a call failed, also written to the log.
    pub fn failed(&self, e: &wasmtime::Error) -> ModError {
        let why = match e.downcast_ref::<Trap>() {
            Some(Trap::Interrupt) => "it took too long and was stopped".to_owned(),
            Some(trap) => format!("it crashed ({trap})"),
            None => e.root_cause().to_string(),
        };
        self.log.write(&format!("Failed: {why}"));
        ModError::Failed(why)
    }
}

/// An editor to leave in place of one that is lent out.
fn stand_in() -> SceneEditor {
    let size = Point::new(1.0, 1.0);
    SceneEditor::new(Scene::new(
        SceneId(0),
        "",
        Grid::default(),
        size,
        Vec::new(),
    ))
}

/// A mod's instance shared by its tools and commands; made anew after a
/// failure.
#[derive(Clone)]
pub struct Shared {
    pub module: Module,
    live: Arc<Mutex<Option<Live>>>,
}

impl Shared {
    pub fn new(module: Module) -> Self {
        Self {
            module,
            live: Arc::default(),
        }
    }

    /// Calls the mod with the map of `cx`, for `ticks` at most. After a
    /// failure the instance is dropped.
    pub fn call<R>(
        &self,
        cx: &mut ToolContext,
        ticks: u64,
        call: impl FnOnce(&mut Live) -> wasmtime::Result<R>,
    ) -> Result<R, ModError> {
        let mut slot = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        let mut live = match slot.take() {
            Some(live) => live,
            None => self.module.instantiate()?,
        };
        let work = Work {
            selection: cx.selection.clone(),
            picked: cx.picked_asset.cloned(),
            target_layer: cx.target_layer,
            ..Work::on(mem::replace(cx.editor, stand_in()))
        };
        live.store.data_mut().work = Some(work);
        live.store.set_epoch_deadline(ticks);
        let result = call(&mut live);
        if let Some(work) = live.store.data_mut().work.take() {
            *cx.editor = work.editor;
        }
        if let Some(said) = live.store.data_mut().canvas.said.take() {
            cx.say(said);
        }
        match result {
            Ok(r) => {
                *slot = Some(live);
                Ok(r)
            }
            Err(e) => Err(self.module.failed(&e)),
        }
    }
}
