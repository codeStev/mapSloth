//! Exporting the map (ADR-0027): the export summary, picking a format and
//! a file, asking before files are replaced, then baking and writing on a
//! background job with its own library connection.

use std::path::{Path, PathBuf};

use mapsloth_application::{
    bake::{self, BakeOptions, LibraryLookup, export_levels},
    ports::AssetLibrary,
    tiles, vtt_check,
};
use mapsloth_domain::scene::Scene;
use mapsloth_plugin_api::{
    Exporter, ImageFormat, VttData, existing_export_files, export_path, exporter_for,
};
use std::sync::Arc;

use crate::{Event, FileFilter, PathRequest, Pending, Session};

/// Resolutions offered for exports, in pixels per grid cell (menu order).
pub const RESOLUTIONS: [u32; 6] = [50, 70, 100, 140, 200, 256];

/// An export waiting for the user: the formats offered (the chosen one
/// first) and the resolution; then the exporter and where it writes.
#[derive(Clone)]
pub(crate) struct PendingExport {
    exporters: Vec<Arc<dyn Exporter>>,
    ppc: u32,
    /// Picked: the exporter and the export's own path.
    target: Option<(Arc<dyn Exporter>, PathBuf)>,
}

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

impl Session {
    /// The export formats, by name (menu order).
    pub fn export_formats(&self) -> Vec<String> {
        self.ports
            .exporters
            .iter()
            .map(|e| e.name().to_string())
            .collect()
    }

    /// The formats an export can write its images in, by name (menu order).
    pub fn export_images(&self) -> Vec<String> {
        ImageFormat::ALL.map(|f| f.label().to_string()).to_vec()
    }

    /// Whether an export is running.
    pub fn exporting(&self) -> bool {
        self.exporting
    }

    /// The export summary for format `format` at `ppc` pixels per cell,
    /// and how many things the checklist says need a look.
    pub fn export_summary(
        &self,
        format: usize,
        ppc: u32,
        library: &dyn AssetLibrary,
    ) -> Option<(Vec<String>, usize)> {
        let exporter = self.ports.exporters.get(format)?;
        Some(self.summary_for(exporter.as_ref(), ppc, library))
    }

    /// The export summary for `exporter`.
    pub fn summary_for(
        &self,
        exporter: &dyn Exporter,
        ppc: u32,
        library: &dyn AssetLibrary,
    ) -> (Vec<String>, usize) {
        let scene = self.document.scene();
        let levels: Vec<(String, bool)> = export_levels(scene, exporter.takes_tiles())
            .into_iter()
            .map(|(l, front)| (l.name, front))
            .collect();
        let report = vtt_check::check(scene, &|h| library.asset(h).ok().flatten().is_some());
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

    /// Exports in format `format`, with images in the `images`th format, at
    /// `ppc` pixels per cell: asks for the
    /// file first (the formats offered, the chosen one first).
    pub(crate) fn export(&mut self, format: usize, images: usize, ppc: u32) {
        if self.exporting {
            self.set_status("An export is still running".into());
            return;
        }
        let images = ImageFormat::ALL.get(images).copied().unwrap_or_default();
        let mut exporters: Vec<Arc<dyn Exporter>> = self
            .ports
            .exporters
            .iter()
            .map(|e| e.with_images(images).unwrap_or_else(|| Arc::clone(e)))
            .collect();
        if exporters.is_empty() {
            return;
        }
        let chosen = format.min(exporters.len() - 1);
        exporters[..=chosen].rotate_right(1);
        let request = PathRequest::Export {
            suggested: self.document.title().trim_end_matches(" *").to_string(),
            filters: exporters
                .iter()
                .map(|e| FileFilter {
                    name: e.name().into(),
                    extensions: vec![e.extension().into()],
                })
                .collect(),
        };
        let pending = PendingExport {
            exporters,
            ppc,
            target: None,
        };
        self.ask(Event::AskPath(request), Pending::ExportPath(pending));
    }

    /// The file was picked: the format follows its extension (else the
    /// first one's is added); asks before replacing files the export would
    /// write, unless the file picker already asked about this export's own
    /// file.
    pub(crate) fn export_path_picked(&mut self, mut pending: PendingExport, mut path: PathBuf) {
        let picked = path.clone();
        let picked_existed = picked.exists();
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_lowercase);
        let known = extension
            .as_deref()
            .and_then(|ext| exporter_for(&pending.exporters, ext));
        let exporter = match known {
            Some(e) => e,
            None => {
                let Some(e) = pending.exporters.first().cloned() else {
                    return;
                };
                path.set_extension(e.extension());
                e
            }
        };
        // Each export gets a folder of its own (with all its images).
        let path = export_path(&path);
        let existing = existing_export_files(exporter.as_ref(), self.document.scene(), &path);
        let asked = picked_existed && picked == path;
        pending.target = Some((exporter, path.clone()));
        if existing.is_empty() || asked {
            self.start_export(pending);
            return;
        }
        let folder = path.parent().unwrap_or(&path).to_path_buf();
        let files = existing
            .iter()
            .map(|f| f.strip_prefix(&folder).unwrap_or(f).display().to_string())
            .collect();
        self.ask(
            Event::AskReplaceFiles { folder, files },
            Pending::ExportReplace(pending),
        );
    }

    pub(crate) fn export_replace_answered(&mut self, pending: PendingExport, replace: bool) {
        if replace {
            self.start_export(pending);
        } else {
            self.set_status("Export cancelled".into());
        }
    }

    /// Saves the map copy the export takes along (ADR-0096), then bakes
    /// and writes on a job.
    fn start_export(&mut self, pending: PendingExport) {
        let Some((exporter, path)) = pending.target else {
            return;
        };
        let scene = self.document.scene().clone();
        if let Some(copy) = exporter.map_copy(&path)
            && let Err(e) = self.save_copy(&scene, &copy)
        {
            let e = format!("could not save the map to {}: {e}", copy.display());
            self.fail("Export failed", e.clone());
            self.set_status(format!("Export failed: {e}"));
            return;
        }
        let ppc = pending.ppc;
        let open_library = Arc::clone(&self.ports.open_library);
        let images = Arc::clone(&self.ports.images);
        self.exporting = true;
        self.set_status(format!(
            "Exporting {} at {ppc} px per cell…",
            exporter.name()
        ));
        self.spawn(move |report| {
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
                let files = existing_export_files(exporter.as_ref(), &scene, &path);
                let message = if missing == 0 {
                    format!("Exported to {}", path.display())
                } else {
                    format!(
                        "Exported to {} ({missing} missing asset{} left out)",
                        path.display(),
                        if missing == 1 { "" } else { "s" }
                    )
                };
                Ok::<_, String>((message, files))
            })();
            report.send(move |session| {
                session.exporting = false;
                match result {
                    Ok((message, files)) => {
                        session.set_status(message);
                        session.events.push_back(Event::Exported { files });
                    }
                    Err(e) => {
                        session.fail("Export failed", e.clone());
                        session.set_status(format!("Export failed: {e}"));
                    }
                }
            });
        });
    }

    /// Saves `scene` to `copy` through the repository, creating its folder.
    fn save_copy(&self, scene: &Scene, copy: &Path) -> Result<(), String> {
        if let Some(dir) = copy.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        self.ports
            .repository
            .save(scene, copy)
            .map_err(|e| e.to_string())
    }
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
