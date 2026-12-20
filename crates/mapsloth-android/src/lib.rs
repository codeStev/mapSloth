//! MapSloth's Android composition root (ADR-0100): wires the session from
//! the app's directories and hands it to the Compose UI through UniFFI
//! (ADR-0101). The UI sends intents and reads view state from its main
//! thread; the map is drawn from the GL thread of its `GLSurfaceView`. The
//! session sits behind one lock, so both may call at any time.

mod gl;

use std::{
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use mapsloth_adapter_file::SystemSecretStore;
use mapsloth_render::GlViewport;
use mapsloth_session::{
    Assets, Context, Event, FrameInputs, Intent, MapCard, Session, SessionPorts,
    app::{IdGenerator, ImageCache, Marks, SceneRepository, SnapSettings, Viewport},
    domain::{color::Color, geometry::Point},
    map_cards,
    plugin_api::Handled,
};
use mapsloth_wiring::{Wired, wire};

uniffi::setup_scaffolding!("mapsloth_android");

/// How close (logical pixels) other objects' edges attract.
const SNAP_REACH: f64 = 10.0;
/// Memory for decoded asset images.
const IMAGE_CACHE_BYTES: usize = 256 << 20;
/// The colour around the map (the theme's ground until themes come).
const BACKDROP: Color = Color::rgb(0x1c, 0x1d, 0x21);

/// Where the app keeps MapSloth's files.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Dirs {
    /// Stamps and autosave copies.
    pub data: String,
    /// Settings and connection keys.
    pub config: String,
    /// The asset library's index.
    pub assets: String,
}

/// What the Rust side tells the app from any thread.
#[uniffi::export(with_foreign)]
pub trait Listener: Send + Sync {
    /// The session has news: send `Intent.Poll` from the main thread.
    fn changed(&self);
    /// Decoded images are ready: draw the map again.
    fn images_ready(&self);
}

/// Why MapSloth couldn't start.
#[derive(Debug, uniffi::Error)]
pub enum StartError {
    /// A file or the asset library couldn't be opened.
    Files {
        /// What went wrong.
        reason: String,
    },
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Files { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for StartError {}

/// Why a folder couldn't be listed.
#[derive(Debug, uniffi::Error)]
pub enum FolderError {
    /// Reading it failed.
    Unreadable {
        /// What went wrong.
        reason: String,
    },
}

impl std::fmt::Display for FolderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for FolderError {}

/// What an intent did.
#[derive(Debug, uniffi::Record)]
pub struct Dispatched {
    /// Whether the session used it (else the UI does what it does
    /// otherwise, e.g. a key the tool didn't take).
    pub handled: bool,
    /// What the session asks for or tells, in order.
    pub events: Vec<Event>,
}

/// One frame of the map, in the GL surface's pixels.
#[derive(Debug, Clone, Copy, uniffi::Record)]
pub struct Frame {
    /// The surface's width in pixels.
    pub width_px: i32,
    /// The surface's height in pixels.
    pub height_px: i32,
    /// Pixels per logical (density-independent) pixel.
    pub density: f64,
}

/// Everything behind the lock.
struct State {
    session: Session,
    ids: Box<dyn IdGenerator>,
    assets: Assets,
    viewport: GlViewport,
    /// Whether the viewport has a GL context.
    gl_ready: bool,
    /// The map area in logical pixels.
    view_size: Point,
    /// A problem of the bridge itself, for the status line.
    trouble: Option<String>,
}

/// The open map and everything around it, for the Compose UI.
#[derive(uniffi::Object)]
pub struct MapSloth {
    state: Mutex<State>,
    /// Reads map folders without waiting for the session.
    repository: Arc<dyn SceneRepository>,
}

impl MapSloth {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[uniffi::export]
impl MapSloth {
    /// Wires MapSloth with its files in `dirs`; `listener` hears about news
    /// from background work.
    #[uniffi::constructor]
    pub fn new(dirs: Dirs, listener: Arc<dyn Listener>) -> Result<Arc<Self>, StartError> {
        let dirs = mapsloth_wiring::Dirs {
            data: dirs.data.into(),
            config: dirs.config.into(),
            assets: dirs.assets.into(),
        };
        let Wired {
            repository,
            mut ids,
            library,
            images,
            open_library,
            exporters,
            recovery,
            settings: _,
            importers,
            tools,
            prefabs,
            links,
            printer,
        } = wire(&dirs).map_err(|reason| StartError::Files { reason })?;
        let cache = ImageCache::new(Arc::clone(&images), 2, IMAGE_CACHE_BYTES);
        let woken = Arc::clone(&listener);
        cache.set_wake(move || woken.images_ready());
        let changed = Arc::clone(&listener);
        let maps = Arc::clone(&repository);
        let session = Session::with_new_map(
            SessionPorts {
                repository,
                recovery,
                importers,
                tools,
                prefabs,
                exporters,
                open_library,
                images,
                printer,
                links,
                secrets: Arc::new(SystemSecretStore::new(dirs.config.clone())),
                services: Vec::new(),
                changed: Arc::new(move || changed.changed()),
            },
            ids.as_mut(),
        );
        Ok(Arc::new(Self {
            state: Mutex::new(State {
                session,
                ids,
                assets: Assets::new(library, cache),
                viewport: GlViewport::default(),
                gl_ready: false,
                view_size: Point::new(1.0, 1.0),
                trouble: None,
            }),
            repository: maps,
        }))
    }

    /// Gives `intent` to the session; what it asks for comes back.
    pub fn send(&self, intent: Intent) -> Dispatched {
        let mut guard = self.state();
        let State {
            session,
            ids,
            assets,
            view_size,
            ..
        } = &mut *guard;
        let zoom = session.camera().unwrap_or_default().zoom;
        let library = assets.library.borrow();
        let mut cx = Context {
            ids: ids.as_mut(),
            library: library.as_ref(),
            assets: &*assets,
            view_size: *view_size,
            snap: SnapSettings {
                threshold: SNAP_REACH / zoom,
                ..SnapSettings::default()
            },
        };
        let handled = session.dispatch(intent, &mut cx) == Handled::Yes;
        drop(library);
        let mut events = Vec::new();
        while let Some(event) = session.next_event() {
            if matches!(event, Event::LibraryImported) {
                assets.forget_sizes();
            }
            events.push(event);
        }
        Dispatched { handled, events }
    }

    /// The maps in folder `dir`, last written first (any thread; reads
    /// every map, so not on the main thread).
    pub fn map_cards(&self, dir: String) -> Result<Vec<MapCard>, FolderError> {
        map_cards(self.repository.as_ref(), Path::new(&dir))
            .map_err(|reason| FolderError::Unreadable { reason })
    }

    /// The status line, if the session has a new one.
    pub fn take_status(&self) -> Option<String> {
        let mut state = self.state();
        state.trouble.take().or_else(|| state.session.take_status())
    }

    /// The map's title: its name, with `*` while it has unsaved changes.
    pub fn title(&self) -> String {
        self.state().session.document().title()
    }

    /// The map area is `width` × `height` logical pixels now.
    pub fn resize(&self, width: f64, height: f64) {
        self.state().view_size = Point::new(width.max(1.0), height.max(1.0));
    }

    /// Draws the map (GL thread, its context current); `true` if it should
    /// be drawn again soon.
    pub fn draw(&self, frame: Frame) -> bool {
        let mut guard = self.state();
        let state = &mut *guard;
        if !state.gl_ready {
            if let Err(e) = state.viewport.init(&gl::proc_address) {
                state.trouble = Some(format!("Could not set up the map renderer: {e}"));
                return false;
            }
            state.gl_ready = true;
        }
        let density = frame.density.max(0.1);
        let view_size = Point::new(
            f64::from(frame.width_px.max(1)) / density,
            f64::from(frame.height_px.max(1)) / density,
        );
        state.view_size = view_size;
        let inputs = FrameInputs {
            rect_px: [0, 0, frame.width_px, frame.height_px],
            view_size,
            light_preview: false,
            marks: Marks {
                walls: true,
                lights: true,
            },
            vision_from: None,
            levels_below: true,
            backdrop: BACKDROP,
        };
        state
            .session
            .draw(&mut state.viewport, inputs, &state.assets)
    }

    /// The GL context is gone (the surface was destroyed): the next frame
    /// sets the renderer up again.
    pub fn gl_lost(&self) {
        let mut state = self.state();
        if state.gl_ready {
            state.viewport.release();
            state.gl_ready = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use mapsloth_session::{Answer, PathRequest};

    use super::*;

    #[derive(Default)]
    struct Count {
        changed: AtomicUsize,
    }

    impl Listener for Count {
        fn changed(&self) {
            self.changed.fetch_add(1, Ordering::SeqCst);
        }
        fn images_ready(&self) {}
    }

    fn start(root: &std::path::Path) -> Arc<MapSloth> {
        let dir = |name: &str| root.join(name).to_string_lossy().into_owned();
        let dirs = Dirs {
            data: dir("data"),
            config: dir("config"),
            assets: dir("data/assets"),
        };
        MapSloth::new(dirs, Arc::new(Count::default())).unwrap()
    }

    #[test]
    fn a_new_map_is_saved_where_the_app_says() {
        let root = tempfile::tempdir().unwrap();
        let app = start(root.path());
        assert_eq!(app.title(), "Untitled map");
        let done = app.send(Intent::NewMap(Point::new(12.0, 8.0)));
        assert!(done.events.is_empty(), "nothing to ask: {:?}", done.events);
        let asked = app.send(Intent::SaveMapAs).events;
        let [Event::AskPath(PathRequest::Save { suggested, .. })] = asked.as_slice() else {
            panic!("asks where to save: {asked:?}");
        };
        assert!(suggested.ends_with(".slothmap"), "{suggested}");
        let path = root.path().join("hall.slothmap");
        app.send(Intent::Answer(Answer::Path(Some(path.clone()))));
        assert!(path.is_file());
        assert_eq!(app.title(), "hall");
        let cards = app
            .map_cards(root.path().to_string_lossy().into_owned())
            .unwrap();
        assert_eq!(cards.len(), 1);
        assert_eq!(
            (cards[0].name.as_str(), cards[0].meta.as_str()),
            ("Untitled map", "1 level")
        );
        assert!(app.take_status().is_some_and(|s| s.starts_with("Saved")));
        assert_eq!(app.take_status(), None);
    }

    #[test]
    fn unusable_directories_say_why() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("file");
        std::fs::write(&file, b"x").unwrap();
        let dirs = Dirs {
            data: root.path().to_string_lossy().into_owned(),
            config: root.path().to_string_lossy().into_owned(),
            assets: file.join("assets").to_string_lossy().into_owned(),
        };
        let Err(StartError::Files { reason }) = MapSloth::new(dirs, Arc::new(Count::default()))
        else {
            panic!("starts without a library");
        };
        assert!(reason.starts_with("asset library at"), "{reason}");
    }

    #[test]
    fn the_map_area_size_reaches_the_view() {
        // Drawing needs the device's GL (the tablet run checks it).
        let root = tempfile::tempdir().unwrap();
        let app = start(root.path());
        app.resize(400.0, 300.0);
        app.gl_lost();
        assert_eq!(app.state().view_size, Point::new(400.0, 300.0));
        app.resize(0.0, -5.0);
        assert_eq!(app.state().view_size, Point::new(1.0, 1.0), "never empty");
        assert!(app.send(Intent::FitView).handled);
    }
}
