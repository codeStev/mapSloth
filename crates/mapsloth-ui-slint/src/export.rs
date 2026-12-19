//! Exporting the map: pick a format and file, bake on a background thread
//! with its own library connection, write with the chosen exporter.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use mapsloth_application::{
    bake::{self, BakeOptions, LibraryLookup, export_levels},
    tiles, vtt_check,
};
use mapsloth_plugin_api::{Exporter, VttData, existing_export_files, export_path};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{MainWindow, Shared, State, action, files::error_dialog, vtt};

/// Resolutions offered for exports, in pixels per grid cell (menu order).
pub const RESOLUTIONS: [u32; 6] = [50, 70, 100, 140, 200, 256];

/// `n thing`/`n things`.
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Names joined as `A, B and C`.
fn joined(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// What [`summary_lines`] words.
struct Facts<'a> {
    /// The levels baked, bottom first, each with whether it gets a
    /// foreground image when the format splits them.
    levels: &'a [(String, bool)],
    /// The image size in pixels.
    pixels: (f64, f64),
    ppc: u32,
    split: bool,
    data: VttData,
    walls: usize,
    doors: usize,
    lights: usize,
    /// Lights shining in one direction only.
    directional: usize,
    stairs: usize,
    /// Objects on tile layers (ADR-0084), and of them on GM layers.
    tiles: usize,
    hidden_tiles: usize,
    missing: usize,
}

/// The export summary: what gets written and what reaches the VTT.
fn summary_lines(f: &Facts) -> Vec<String> {
    let mut lines = Vec::new();
    let names: Vec<String> = f.levels.iter().map(|(n, _)| n.clone()).collect();
    let files = if f.levels.len() == 1 {
        "One image".to_string()
    } else {
        format!(
            "{} images, one per level ({})",
            f.levels.len(),
            joined(&names)
        )
    };
    lines.push(format!(
        "{files}, {} × {} px ({} px per cell)",
        f.pixels.0, f.pixels.1, f.ppc
    ));
    if f.split {
        let fronts: Vec<String> = f
            .levels
            .iter()
            .filter(|(_, front)| *front)
            .map(|(n, _)| n.clone())
            .collect();
        if !fronts.is_empty() {
            lines.push(format!(
                "A foreground image (Overhead and GM layers, above tokens) for {}",
                joined(&fronts)
            ));
        }
    }
    let mut carried = Vec::new();
    let mut left = Vec::new();
    for (on, n, one, many) in [
        (f.data.walls, f.walls, "wall", "walls"),
        (f.data.doors, f.doors, "door or window", "doors and windows"),
        (f.data.lights, f.lights, "light", "lights"),
        (f.data.stairs, f.stairs, "stairs link", "stairs links"),
    ] {
        if n == 0 {
            continue;
        }
        if on {
            carried.push(count(n, one, many));
        } else {
            // Short in a list of what stays: "doors" for doors and windows.
            left.push(many.split(' ').next().unwrap_or(many).to_string());
        }
    }
    if !carried.is_empty() {
        lines.push(format!("Into the VTT: {}", joined(&carried)));
    }
    if f.data.lights && !f.data.light_directions && f.directional > 0 {
        lines.push(format!(
            "{} all around (the format has no light directions)",
            count(
                f.directional,
                "directional light shines",
                "directional lights shine"
            )
        ));
    }
    if f.tiles > 0 {
        let objects = count(f.tiles, "object", "objects");
        lines.push(if !f.data.tiles {
            format!("{objects} on tile layers baked into the image (the format has no tiles)")
        } else if f.hidden_tiles > 0 {
            format!(
                "{objects} as tiles of their own, {} hidden until revealed",
                f.hidden_tiles
            )
        } else {
            format!("{objects} as tiles of their own")
        });
    }
    if !left.is_empty() {
        lines.push(format!(
            "Not in this format: {} (they stay in MapSloth)",
            joined(&left)
        ));
    }
    if f.missing > 0 {
        lines.push(format!(
            "{} left out of the images (not in the library)",
            count(f.missing, "missing asset", "missing assets")
        ));
    }
    lines
}

/// The export summary for `exporter` at `ppc` pixels per cell, and how
/// many things the checklist says need a look.
pub(crate) fn summary(s: &State, exporter: &dyn Exporter, ppc: u32) -> (Vec<String>, usize) {
    let scene = s.session.document().scene();
    let levels: Vec<(String, bool)> = export_levels(scene, exporter.takes_tiles())
        .into_iter()
        .map(|(l, front)| (l.name, front))
        .collect();
    let report = {
        let library = s.assets.library.borrow();
        vtt_check::check(scene, &|h| library.asset(h).ok().flatten().is_some())
    };
    let tiled = tiles::tiled(scene);
    let lines = summary_lines(&Facts {
        levels: &levels,
        pixels: (
            (scene.size.x * f64::from(ppc)).round(),
            (scene.size.y * f64::from(ppc)).round(),
        ),
        ppc,
        split: exporter.split_overhead(),
        data: exporter.vtt_data(),
        walls: scene.walls.len(),
        doors: scene.doors.len(),
        lights: report.lights,
        directional: scene
            .lights
            .iter()
            .filter(|l| l.on && l.directional())
            .count(),
        stairs: report.stairs.len(),
        tiles: tiled.len(),
        hidden_tiles: tiled.iter().filter(|(_, l, _)| tiles::hidden(l)).count(),
        missing: report.missing.len(),
    });
    (lines, report.issues())
}

/// The export dialog's state: formats, the summary for the chosen one.
fn show_summary(ui: &MainWindow, s: &State) {
    let exporters = &s.services.exporters;
    let names: Vec<SharedString> = exporters.iter().map(|e| e.name().into()).collect();
    ui.set_export_formats(ModelRc::new(VecModel::from(names)));
    let index = usize::try_from(ui.get_export_format())
        .ok()
        .filter(|i| *i < exporters.len())
        .unwrap_or(0);
    ui.set_export_targets(ModelRc::new(VecModel::from(vtt::targets(s))));
    let link = vtt::chosen(ui, s);
    let exporter: &dyn Exporter = match (&link, exporters.get(index)) {
        (Some(conn), _) => conn.link.exporter(),
        (None, Some(e)) => e.as_ref(),
        (None, None) => return,
    };
    let ppc = resolution(ui);
    let (lines, issues) = summary(s, exporter, ppc);
    let lines: Vec<SharedString> = lines.into_iter().map(Into::into).collect();
    ui.set_export_summary(ModelRc::new(VecModel::from(lines)));
    ui.set_export_issues(i32::try_from(issues).unwrap_or(i32::MAX));
}

/// The export resolution set in the dialog or the Map menu.
pub(crate) fn resolution(ui: &MainWindow) -> u32 {
    usize::try_from(ui.get_export_resolution())
        .ok()
        .and_then(|i| RESOLUTIONS.get(i).copied())
        .unwrap_or(100)
}

fn export(ui: &MainWindow, s: &mut State) {
    if s.exporting {
        s.status = "An export is still running".into();
        return;
    }
    // The format chosen in the dialog comes first (the file dialog's default).
    let mut exporters = s.services.exporters.clone();
    if exporters.is_empty() {
        return;
    }
    let chosen = usize::try_from(ui.get_export_format())
        .ok()
        .filter(|i| *i < exporters.len())
        .unwrap_or(0);
    exporters[..=chosen].rotate_right(1);
    let mut dialog =
        FileDialog::new().set_file_name(s.session.document().title().trim_end_matches(" *"));
    for e in &exporters {
        dialog = dialog.add_filter(e.name(), &[e.extension()]);
    }
    let Some(mut path) = dialog.save_file() else {
        return;
    };
    // The file dialog has asked about replacing the file picked.
    let picked = path.clone();
    let picked_existed = picked.exists();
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
    let ppc = resolution(ui);
    // Each export gets a folder of its own (with all its images).
    let path = export_path(&path);
    let scene = s.session.document().scene().clone();
    // Ask once before any file the export writes is replaced, unless the
    // file dialog already asked about this export's own file (exporting
    // again over an earlier export).
    let existing = existing_export_files(exporter.as_ref(), &scene, &path);
    let asked = picked_existed && picked == path;
    if !existing.is_empty() && !asked && !confirm_replace(&path, &existing) {
        s.status = "Export cancelled".into();
        return;
    }
    // The map it was made from goes along (ADR-0096), saved here: the
    // repository stays on this thread.
    if let Some(copy) = exporter.map_copy(&path) {
        let saved = copy
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                s.services
                    .repository
                    .save(&scene, &copy)
                    .map_err(|e| e.to_string())
            });
        if let Err(e) = saved {
            let e = format!("could not save the map to {}: {e}", copy.display());
            error_dialog("Export failed", &e);
            s.status = format!("Export failed: {e}");
            return;
        }
    }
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
            let (levels, art) = bake::for_export(
                &scene,
                &lookup,
                images.as_ref(),
                options,
                exporter.split_overhead(),
                exporter.drawn_by_vtt(),
            )
            .map_err(|e| e.to_string())?;
            exporter
                .export_separate(&scene, &levels, &art, &path)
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

/// Asks whether to replace `existing` files of the export to `path`.
fn confirm_replace(path: &Path, existing: &[PathBuf]) -> bool {
    let folder = path.parent().unwrap_or(path);
    let names: Vec<String> = existing
        .iter()
        .map(|f| f.strip_prefix(folder).unwrap_or(f).display().to_string())
        .collect();
    let answer = MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title("Replace files?")
        .set_description(format!(
            "The export would replace {} in {}:\n\n{}",
            if names.len() == 1 {
                "this file".to_string()
            } else {
                format!("these {} files", names.len())
            },
            folder.display(),
            names.join("\n")
        ))
        .set_buttons(MessageButtons::YesNo)
        .show();
    answer == MessageDialogResult::Yes
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_export_map(action(ui, state, export));
    ui.on_export_opened(action(ui, state, |ui, s| show_summary(ui, s)));
    ui.on_export_finished(crate::with_state(
        ui,
        state,
        |_, s, message: slint::SharedString| {
            s.exporting = false;
            s.status = message.into();
        },
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(levels: &[(String, bool)], split: bool, data: VttData) -> Facts<'_> {
        Facts {
            levels,
            pixels: (4000.0, 3000.0),
            ppc: 100,
            split,
            data,
            walls: 12,
            doors: 1,
            lights: 0,
            directional: 0,
            stairs: 2,
            tiles: 0,
            hidden_tiles: 0,
            missing: 3,
        }
    }

    #[test]
    fn the_summary_says_where_tile_layers_go() {
        let levels = [("Ground floor".to_string(), false)];
        let tiles = VttData {
            tiles: true,
            ..VttData::default()
        };
        let mut f = facts(&levels, false, tiles);
        (f.tiles, f.hidden_tiles) = (5, 2);
        assert!(
            summary_lines(&f)
                .contains(&"5 objects as tiles of their own, 2 hidden until revealed".into())
        );
        f.hidden_tiles = 0;
        assert!(summary_lines(&f).contains(&"5 objects as tiles of their own".into()));
        f.data = VttData::default();
        assert!(summary_lines(&f).contains(
            &"5 objects on tile layers baked into the image (the format has no tiles)".into()
        ));
        f.tiles = 0;
        assert!(!summary_lines(&f).iter().any(|l| l.contains("tile")));
    }

    #[test]
    fn the_summary_says_what_each_format_takes_along() {
        let levels = [
            ("Cellar".to_string(), false),
            ("Ground floor".to_string(), true),
        ];
        let foundry = VttData {
            walls: true,
            doors: true,
            lights: true,
            light_directions: true,
            stairs: true,
            tiles: false,
        };
        assert_eq!(
            summary_lines(&facts(&levels, true, foundry)),
            [
                "2 images, one per level (Cellar and Ground floor), 4000 × 3000 px (100 px per cell)",
                "A foreground image (Overhead and GM layers, above tokens) for Ground floor",
                "Into the VTT: 12 walls, 1 door or window and 2 stairs links",
                "3 missing assets left out of the images (not in the library)",
            ]
        );
        let uvtt = VttData {
            stairs: false,
            tiles: false,
            ..foundry
        };
        let lines = summary_lines(&facts(&levels[..1], false, uvtt));
        assert_eq!(lines[0], "One image, 4000 × 3000 px (100 px per cell)");
        assert_eq!(
            lines[1..3],
            [
                "Into the VTT: 12 walls and 1 door or window",
                "Not in this format: stairs (they stay in MapSloth)"
            ]
        );
        let png = summary_lines(&facts(&levels[..1], false, VttData::default()));
        assert_eq!(
            png[1],
            "Not in this format: walls, doors and stairs (they stay in MapSloth)"
        );
    }

    #[test]
    fn the_summary_says_when_light_directions_are_lost() {
        let levels = [("Cellar".to_string(), false)];
        let mut f = facts(&levels, false, VttData::default());
        f.lights = 3;
        f.directional = 2;
        f.data = VttData {
            walls: true,
            doors: true,
            lights: true,
            light_directions: false,
            stairs: false,
            tiles: false,
        };
        assert!(
            summary_lines(&f).contains(
                &"2 directional lights shine all around (the format has no light directions)"
                    .to_string()
            )
        );
        f.data.light_directions = true;
        assert!(!summary_lines(&f).iter().any(|l| l.contains("all around")));
    }
}
