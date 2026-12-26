//! Exporting the map: the session asks for the file, bakes and writes on
//! a background job (ADR-0098); this shows the export dialog's summary and
//! sends the intent.

pub use mapsloth_session::RESOLUTIONS;
use mapsloth_session::plugin_api::Exporter;
use mapsloth_session::{Intent, PackageView};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{MainWindow, Shared, State, action, generated::ExportState, intents::send};

/// The export summary for `exporter` at `ppc` pixels per cell, and how
/// many things the checklist says need a look.
pub(crate) fn summary(s: &State, exporter: &dyn Exporter, ppc: u32) -> (Vec<String>, usize) {
    let library = s.assets.library.borrow();
    s.session.summary_for(exporter, ppc, library.as_ref())
}

fn names(lines: Vec<String>) -> ModelRc<SharedString> {
    let lines: Vec<SharedString> = lines.into_iter().map(Into::into).collect();
    ModelRc::new(VecModel::from(lines))
}

/// The export dialog's state: formats, the summary for the chosen one.
fn show_summary(ui: &MainWindow, s: &State) {
    let export_state = ui.global::<ExportState>();
    let formats = s.session.export_formats();
    let count = formats.len();
    export_state.set_formats(names(formats));
    export_state.set_images(names(s.session.export_images()));
    let index = usize::try_from(export_state.get_format())
        .ok()
        .filter(|i| *i < count)
        .unwrap_or(0);
    let ppc = resolution(ui);
    let target = usize::try_from(export_state.get_target()).unwrap_or(0);
    let package = s.session.package_view(ppc);
    let named = |f: fn(&PackageView) -> &str| package.as_ref().map(f).unwrap_or_default().into();
    export_state.set_collection(named(|p| &p.collection));
    export_state.set_collection_format(named(|p| &p.format));
    if package.is_none() {
        export_state.set_all_maps(false);
    }
    if let Some(package) = package.filter(|_| target == 0 && export_state.get_all_maps()) {
        export_state.set_summary(names(package.summary));
        // The checklist is about the open map only.
        export_state.set_issues(0);
        return;
    }
    let (lines, issues) = match s.session.vtt_exporter(target) {
        Some(link) => summary(s, link.exporter(), ppc),
        None => {
            let library = s.assets.library.borrow();
            let Some(found) = s.session.export_summary(index, ppc, library.as_ref()) else {
                return;
            };
            found
        }
    };
    export_state.set_summary(names(lines));
    export_state.set_issues(i32::try_from(issues).unwrap_or(i32::MAX));
}

/// The export resolution set in the dialog or the Map menu.
pub(crate) fn resolution(ui: &MainWindow) -> u32 {
    usize::try_from(ui.global::<ExportState>().get_resolution())
        .ok()
        .and_then(|i| RESOLUTIONS.get(i).copied())
        .unwrap_or(100)
}

/// The image format picked, an index of `Session::export_images`.
pub fn image_format(ui: &MainWindow) -> usize {
    usize::try_from(ui.global::<ExportState>().get_image()).unwrap_or(0)
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.global::<ExportState>()
        .on_run(action(ui, state, |ui, s| {
            let format = usize::try_from(ui.global::<ExportState>().get_format()).unwrap_or(0);
            let images = image_format(ui);
            let ppc = resolution(ui);
            let intent = if ui.global::<ExportState>().get_all_maps() {
                Intent::PackageCollection { images, ppc }
            } else {
                Intent::Export {
                    format,
                    images,
                    ppc,
                }
            };
            send(ui, s, intent);
        }));
    ui.global::<ExportState>()
        .on_opened(action(ui, state, |ui, s| show_summary(ui, s)));
}
