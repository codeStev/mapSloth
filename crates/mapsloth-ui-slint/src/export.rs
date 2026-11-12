//! Exporting the map: pick a format and file, bake on a background thread
//! with its own library connection, write with the chosen exporter.

use std::sync::Arc;

use mapsloth_application::bake::{BakeOptions, LibraryLookup, bake_levels, bake_levels_split};
use mapsloth_plugin_api::export_path;
use rfd::FileDialog;
use slint::ComponentHandle;

use crate::{MainWindow, Shared, State, action, files::error_dialog};

/// Resolutions offered for exports, in pixels per grid cell (menu order).
pub const RESOLUTIONS: [u32; 6] = [50, 70, 100, 140, 200, 256];

fn export(ui: &MainWindow, s: &mut State) {
    if s.exporting {
        s.status = "An export is still running".into();
        return;
    }
    let exporters = s.services.exporters.clone();
    let mut dialog = FileDialog::new().set_file_name(s.document.title().trim_end_matches(" *"));
    for e in &exporters {
        dialog = dialog.add_filter(e.name(), &[e.extension()]);
    }
    let Some(mut path) = dialog.save_file() else {
        return;
    };
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase);
    let exporter = match extension
        .as_deref()
        .and_then(|ext| exporters.iter().find(|e| e.extension() == ext))
    {
        Some(e) => e.clone(),
        None => {
            // No (known) extension: the first format, like the dialog's default.
            let Some(e) = exporters.first().cloned() else {
                return;
            };
            path.set_extension(e.extension());
            e
        }
    };
    let ppc = usize::try_from(ui.get_export_resolution())
        .ok()
        .and_then(|i| RESOLUTIONS.get(i).copied())
        .unwrap_or(100);
    // Each export gets a folder of its own (with all its images).
    let path = export_path(&path);
    let scene = s.document.scene().clone();
    let open_library = s.services.open_library.clone();
    let images = Arc::clone(&s.services.images);
    let weak = ui.as_weak();
    s.exporting = true;
    s.status = format!("Exporting {} at {ppc} px per cell…", exporter.name());
    std::thread::spawn(move || {
        let result = (|| {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)
                    .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
            }
            let library = open_library().map_err(|e| e.to_string())?;
            let lookup = LibraryLookup::new(library.as_ref());
            let options = BakeOptions {
                pixels_per_cell: ppc,
            };
            let bake = if exporter.split_overhead() {
                bake_levels_split
            } else {
                bake_levels
            };
            let levels =
                bake(&scene, &lookup, images.as_ref(), options).map_err(|e| e.to_string())?;
            exporter
                .export(&scene, &levels, &path)
                .map_err(|e| e.to_string())?;
            let mut missing: Vec<_> = levels
                .iter()
                .flat_map(|l| l.baked.missing.clone())
                .collect();
            missing.sort();
            missing.dedup();
            let missing = missing.len();
            Ok::<_, String>(if missing == 0 {
                format!("Exported to {}", path.display())
            } else {
                format!(
                    "Exported to {} ({missing} missing asset{} left out)",
                    path.display(),
                    if missing == 1 { "" } else { "s" }
                )
            })
        })();
        let _ = weak.upgrade_in_event_loop(move |ui| match result {
            Ok(message) => ui.invoke_export_finished(message.into()),
            Err(e) => {
                error_dialog("Export failed", &e);
                ui.invoke_export_finished(format!("Export failed: {e}").into());
            }
        });
    });
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_export_map(action(ui, state, export));
    ui.on_export_finished(crate::with_state(
        ui,
        state,
        |_, s, message: slint::SharedString| {
            s.exporting = false;
            s.status = message.into();
        },
    ));
}
