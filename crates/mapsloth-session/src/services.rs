//! Hosting service plugins (ADR-0038, ADR-0041): starting the enabled
//! ones, running their calls on the UI's thread through the session, and
//! switching them on and off.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use mapsloth_domain::geometry::Point;
use mapsloth_plugin_api::{
    DocumentError, DocumentState, Documents, Host, HostContext, HostJob, Service, ToolSettings,
    VttTarget,
};

use crate::{Context, Session};

/// Settings key under which a service's on/off state is kept.
const ENABLED: &str = "enabled";

/// A service and whether it runs.
pub(crate) struct Hosted {
    service: Box<dyn Service>,
    running: bool,
    /// Switched on (kept in the settings).
    enabled: bool,
}

impl Hosted {
    pub(crate) fn new(service: Box<dyn Service>) -> Self {
        Self {
            service,
            running: false,
            enabled: false,
        }
    }
}

/// A service as the status bar lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceRow {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Whether it runs.
    pub on: bool,
}

/// The open map's file actions for a service. Dropping unsaved changes
/// keeps their autosave copy, so a service's mistake can still be
/// recovered.
struct SessionDocuments<'a, 'b>(&'a mut Session, &'a mut Context<'b>);

impl Documents for SessionDocuments<'_, '_> {
    fn state(&self) -> DocumentState {
        let document = &self.0.document;
        DocumentState {
            path: document.path().map(Path::to_path_buf),
            title: document.title().trim_end_matches(" *").to_string(),
            dirty: document.is_dirty(),
        }
    }

    fn save(&mut self, path: Option<&Path>) -> Result<PathBuf, DocumentError> {
        self.0.save_to(path)
    }

    fn open(&mut self, path: &Path) -> Result<String, DocumentError> {
        self.0.open(path, self.1)
    }

    fn new_map(&mut self, size: Point) {
        self.0.new_map(size, self.1);
    }

    fn vtt_target(&self) -> Option<VttTarget> {
        self.0.vtt_target()
    }
}

impl Session {
    /// The services, as the status bar lists them.
    pub fn service_rows(&self) -> Vec<ServiceRow> {
        self.services
            .iter()
            .map(|h| ServiceRow {
                id: h.service.id().into(),
                name: h.service.name().into(),
                on: h.running,
            })
            .collect()
    }

    /// The services' options for the settings file.
    pub fn service_settings(&self) -> BTreeMap<String, ToolSettings> {
        self.services
            .iter()
            .map(|h| {
                let mut options = h.service.settings();
                options.insert(ENABLED.into(), h.enabled.to_string());
                (h.service.id().to_string(), options)
            })
            .collect()
    }

    /// Takes over the services' options and starts the enabled ones.
    pub fn restore_services(&mut self, settings: &BTreeMap<String, ToolSettings>) {
        for i in 0..self.services.len() {
            let hosted = &mut self.services[i];
            if let Some(options) = settings.get(hosted.service.id()) {
                hosted.service.restore(options);
                hosted.enabled = options.get(ENABLED).is_some_and(|v| v == "true");
            }
            if hosted.enabled && !hosted.running {
                self.start_service(i);
            }
        }
    }

    /// Stops every running service (the app is closing).
    pub fn stop_services(&mut self) {
        for hosted in &mut self.services {
            if hosted.running {
                hosted.service.stop();
                hosted.running = false;
            }
        }
    }

    /// A host whose jobs run in the session on the UI's thread.
    fn host(&self) -> Host {
        let reporter = self.reporter();
        Host::new(move |job| {
            reporter.send_with_context(move |session, cx| session.run_host_job(job, cx))
        })
    }

    fn start_service(&mut self, index: usize) {
        let host = self.host();
        let hosted = &mut self.services[index];
        let status = match hosted.service.start(host) {
            Ok(message) => {
                hosted.running = true;
                message
            }
            Err(e) => format!("{} could not start: {e}", hosted.service.name()),
        };
        self.set_status(status);
    }

    /// Switches service `id` on or off.
    pub(crate) fn toggle_service(&mut self, id: &str) {
        let Some(i) = self.services.iter().position(|h| h.service.id() == id) else {
            return;
        };
        if self.services[i].running {
            let hosted = &mut self.services[i];
            hosted.service.stop();
            hosted.running = false;
            hosted.enabled = false;
            let status = format!("{} stopped", hosted.service.name());
            self.set_status(status);
        } else {
            self.services[i].enabled = true;
            self.start_service(i);
        }
    }

    /// Runs a service's `job` with the open map or its file. An edit the
    /// user has open (a drag, typing in a panel) is finished first: the
    /// job's own undo step must not swallow it, and a failing job must not
    /// roll it back.
    fn run_host_job(&mut self, job: HostJob, cx: &mut Context) {
        self.settle(cx);
        match job {
            HostJob::Map(job) => {
                let target_layer = self.document.object_layer().ok();
                let mut status = String::new();
                let mut hcx = HostContext {
                    editor: self.document.editor_mut(),
                    selection: &mut self.selection,
                    ids: cx.ids,
                    library: cx.library,
                    assets: cx.assets,
                    images: self.ports.images.as_ref(),
                    target_layer,
                    color: self.color,
                    status: &mut status,
                };
                job(&mut hcx);
                if !status.is_empty() {
                    self.set_status(status);
                }
            }
            HostJob::Document(job) => job(&mut SessionDocuments(self, cx)),
        }
    }
}
