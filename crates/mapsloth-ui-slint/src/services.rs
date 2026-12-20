//! Hosts service plugins (ADR-0038): starts the enabled ones, runs their
//! calls on the main thread between frames, and lets the user switch them
//! on and off in the status bar.

use std::{
    cell::OnceCell,
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};

use mapsloth_domain::geometry::Point;
use mapsloth_plugin_api::{
    DocumentError, DocumentState, Documents, Host, HostContext, HostJob, MapJob, Service,
    ToolSettings, VttTarget,
};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, VecModel};

use crate::{
    MainWindow, Shared, State, files, generated::ServiceRow, hosted, refresh, vtt, with_state,
};

/// Settings key under which a service's on/off state is kept.
const ENABLED: &str = "enabled";

thread_local! {
    /// The app state, for jobs arriving from service threads.
    static STATE: OnceCell<Shared> = const { OnceCell::new() };
}

/// A service and whether it runs.
pub struct Hosted {
    service: Box<dyn Service>,
    running: bool,
    /// Switched on (kept in the settings).
    enabled: bool,
}

/// Hosts `services`.
pub fn hosted(services: Vec<Box<dyn Service>>) -> Vec<Hosted> {
    services
        .into_iter()
        .map(|service| Hosted {
            service,
            running: false,
            enabled: false,
        })
        .collect()
}

/// Runs `job` with the open map or its file.
fn run_job(ui: &MainWindow, s: &mut State, job: HostJob) {
    match job {
        HostJob::Map(job) => with_context(s, job),
        HostJob::Document(job) => job(&mut AppDocuments(ui, s)),
    }
}

fn with_context(s: &mut State, job: MapJob) {
    let target_layer = s.session.document().object_layer().ok();
    let State {
        session,
        services,
        assets,
        status,
        ..
    } = s;
    let color = session.color();
    let (document, selection) = session.document_and_selection_mut();
    let library = assets.library.borrow();
    let mut cx = HostContext {
        editor: document.editor_mut(),
        selection,
        ids: services.ids.as_mut(),
        library: library.as_ref(),
        assets: assets.as_ref(),
        images: services.images.as_ref(),
        target_layer,
        color,
        status,
    };
    job(&mut cx);
}

/// The open map's file actions. Dropping unsaved changes keeps their
/// autosave copy, so a service's mistake can still be recovered.
struct AppDocuments<'a>(&'a MainWindow, &'a mut State);

impl Documents for AppDocuments<'_> {
    fn state(&self) -> DocumentState {
        let document = self.1.session.document();
        DocumentState {
            path: document.path().map(Path::to_path_buf),
            title: document.title().trim_end_matches(" *").to_string(),
            dirty: document.is_dirty(),
        }
    }

    fn save(&mut self, path: Option<&Path>) -> Result<PathBuf, DocumentError> {
        files::save_to(self.1, path)
    }

    fn open(&mut self, path: &Path) -> Result<String, DocumentError> {
        files::open_file(self.0, self.1, path)
    }

    fn new_map(&mut self, size: Point) {
        files::new_document(self.0, self.1, size);
    }

    fn vtt_target(&self) -> Option<VttTarget> {
        vtt::target(self.1)
    }
}

/// How long a job waits before it tries again while the app state is in use.
const BUSY_RETRY: Duration = Duration::from_millis(50);

/// A host whose jobs run on the UI thread, then refresh the window.
fn host(ui: &MainWindow) -> Host {
    let weak = ui.as_weak();
    Host::new(move |job| {
        weak.upgrade_in_event_loop(move |ui| deliver(ui.as_weak(), job))
            .is_ok()
    })
}

/// Runs `job` now, or a little later while a callback holds the state (a
/// native dialog runs a nested event loop, for instance). The caller just
/// waits longer; the job is dropped only if the window is gone.
fn deliver(weak: slint::Weak<MainWindow>, job: HostJob) {
    let Some(ui) = weak.upgrade() else { return };
    STATE.with(|state| {
        let Some(state) = state.get() else { return };
        // Never inside another callback: those borrow the state.
        let Ok(mut s) = state.try_borrow_mut() else {
            Timer::single_shot(BUSY_RETRY, move || deliver(weak, job));
            return;
        };
        // An edit the user has open (a drag, typing in a panel) is
        // finished first: the job's own undo step must not swallow it, and
        // a failing job must not roll it back.
        hosted::settle(&ui, &mut s);
        run_job(&ui, &mut s, job);
        refresh(&ui, &s);
    });
}

fn show(ui: &MainWindow, s: &State) {
    let rows: Vec<ServiceRow> = s
        .service_list
        .iter()
        .map(|h| ServiceRow {
            id: h.service.id().into(),
            name: h.service.name().into(),
            on: h.running,
        })
        .collect();
    ui.set_service_rows(ModelRc::new(VecModel::from(rows)));
}

fn start(ui: &MainWindow, s: &mut State, index: usize) {
    let host = host(ui);
    let hosted = &mut s.service_list[index];
    match hosted.service.start(host) {
        Ok(message) => {
            hosted.running = true;
            s.status = message;
        }
        Err(e) => s.status = format!("{} could not start: {e}", hosted.service.name()),
    }
}

/// Takes over the services' options and starts the enabled ones.
pub fn restore(ui: &MainWindow, s: &mut State, settings: &BTreeMap<String, ToolSettings>) {
    for i in 0..s.service_list.len() {
        let hosted = &mut s.service_list[i];
        if let Some(options) = settings.get(hosted.service.id()) {
            hosted.service.restore(options);
            hosted.enabled = options.get(ENABLED).is_some_and(|v| v == "true");
        }
        if hosted.enabled && !hosted.running {
            start(ui, s, i);
        }
    }
    show(ui, s);
}

/// The services' options for the settings file.
pub fn settings(s: &State) -> BTreeMap<String, ToolSettings> {
    s.service_list
        .iter()
        .map(|h| {
            let mut options = h.service.settings();
            options.insert(ENABLED.into(), h.enabled.to_string());
            (h.service.id().to_string(), options)
        })
        .collect()
}

/// Stops every running service (the app is closing).
pub fn stop_all(s: &mut State) {
    for hosted in &mut s.service_list {
        if hosted.running {
            hosted.service.stop();
            hosted.running = false;
        }
    }
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    STATE.with(|s| {
        let _ = s.set(state.clone());
    });
    ui.on_service_toggled(with_state(ui, state, |ui, s, id: SharedString| {
        let Some(i) = s
            .service_list
            .iter()
            .position(|h| h.service.id() == id.as_str())
        else {
            return;
        };
        if s.service_list[i].running {
            let hosted = &mut s.service_list[i];
            hosted.service.stop();
            hosted.running = false;
            hosted.enabled = false;
            s.status = format!("{} stopped", hosted.service.name());
        } else {
            s.service_list[i].enabled = true;
            start(ui, s, i);
        }
        show(ui, s);
    }));
    show(ui, &state.borrow());
}
