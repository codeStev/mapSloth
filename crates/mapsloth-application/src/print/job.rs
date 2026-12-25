//! From the user's choices to a print job (ADR-0091): which levels go on
//! the front, the back or lie on the level below as overlays, whose roof
//! is an overlay, and the level copies the baker draws them from.

use mapsloth_domain::{
    id::LevelId,
    scene::{LayerKind, Scene},
};

use super::{
    bake::{PrintBaker, PrintLook, player_copy},
    layout::{Grouping, PrintJob, PrintLevel},
    overlay::{OverlayLevel, pieces, roof_copy, without_roof},
    paper::MM_PER_CELL,
};
use crate::ports::{AssetImages, AssetLookup};

/// Which map a level comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The open map.
    Open,
    /// Another map file, read for printing only.
    Other,
}

/// What happens to a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Role {
    /// Not printed.
    #[default]
    Off,
    /// On the front.
    Front,
    /// On the back (double-sided).
    Back,
    /// As an overlay on the level below it (same map).
    Overlay,
}

/// The user's choice for one level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelChoice {
    /// Its map.
    pub source: Source,
    /// The level.
    pub level: LevelId,
    /// What happens to it.
    pub role: Role,
    /// Its roof (Overhead layers) printed as an overlay on it.
    pub roof: bool,
}

/// A level copy the baker draws parts of.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedLevel {
    /// The key the job's map parts name it by.
    pub key: usize,
    /// The copy (player copy, without roof, or roof only).
    pub scene: Scene,
    /// An overlay (grid only where it has art).
    pub overlay: bool,
}

/// A print job and the level copies it needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Prepared {
    /// The job to lay out.
    pub job: PrintJob,
    /// What the baker needs, by key.
    pub levels: Vec<PreparedLevel>,
}

impl Prepared {
    /// A baker of the job's map parts that look as `look` says, with every
    /// level copy it needs.
    pub fn baker<'a>(
        &self,
        assets: &'a dyn AssetLookup,
        images: &'a dyn AssetImages,
        look: PrintLook,
    ) -> PrintBaker<'a> {
        let mut baker = PrintBaker::new(assets, images, look);
        for l in &self.levels {
            if l.overlay {
                baker.add_overlay(l.key, l.scene.clone());
            } else {
                baker.add_level(l.key, l.scene.clone());
            }
        }
        baker
    }
}

/// Whether level `level` of `scene` has a roof: anything on an Overhead
/// layer.
pub fn has_roof(scene: &Scene, level: LevelId) -> bool {
    let Some(view) = player_copy(scene, level) else {
        return false;
    };
    view.layers
        .iter()
        .filter(|l| l.kind == LayerKind::Overhead)
        .any(|l| {
            view.objects.iter().any(|o| o.layer == l.id)
                || view.fills.iter().any(|f| f.layer == l.id)
                || view.paths_on(Some(l.id)).next().is_some()
                || view.fluids_on(Some(l.id)).next().is_some()
        })
}

/// The level below `level` in `scene`, if any (the one an overlay of it
/// lies on).
pub fn level_below(scene: &Scene, level: LevelId) -> Option<LevelId> {
    let levels = scene.levels();
    let i = levels.iter().position(|l| l.id == level)?;
    i.checked_sub(1).map(|j| levels[j].id)
}

/// Turns `choices` into a job: posters of the front and back levels
/// (grouped as asked), overlays traced from their art (needs the assets).
pub fn prepare(
    open: &Scene,
    other: Option<(&Scene, &str)>,
    choices: &[LevelChoice],
    grouping: Grouping,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
) -> Prepared {
    let mut job = PrintJob {
        grouping,
        ..PrintJob::default()
    };
    let mut levels = Vec::new();
    // Which key each printed level got, and which level each overlay lies on.
    let mut keys = Vec::new();
    let mut bases = Vec::new();
    let mut next_key = 0;
    let mut key = || {
        next_key += 1;
        next_key - 1
    };
    let scene_of = |source: Source| match source {
        Source::Open => Some(open),
        Source::Other => other.map(|(s, _)| s),
    };
    let name_of = |source: Source, scene: &Scene, level: LevelId| {
        let name = scene
            .levels()
            .iter()
            .find(|l| l.id == level)
            .map(|l| l.name.clone())
            .unwrap_or_default();
        match (source, other) {
            (Source::Other, Some((_, map))) => format!("{name} ({map})"),
            _ => name,
        }
    };
    // Levels whose roof is an overlay are printed without it.
    let roofed =
        |c: &LevelChoice| c.roof && scene_of(c.source).is_some_and(|s| has_roof(s, c.level));
    for c in choices {
        let Some(scene) = scene_of(c.source) else {
            continue;
        };
        let name = name_of(c.source, scene, c.level);
        match c.role {
            Role::Off => {}
            Role::Front | Role::Back => {
                let Some(copy) = player_copy(scene, c.level) else {
                    continue;
                };
                let copy = if roofed(c) { without_roof(copy) } else { copy };
                let k = key();
                let level = PrintLevel {
                    key: k,
                    name: name.clone(),
                    width: copy.size.x,
                    height: copy.size.y,
                    cell: MM_PER_CELL,
                };
                keys.push((c.source, c.level, k));
                if c.role == Role::Front {
                    job.front.push(level);
                } else {
                    job.back.push(level);
                }
                levels.push(PreparedLevel {
                    key: k,
                    scene: copy,
                    overlay: false,
                });
            }
            Role::Overlay => {
                let Some(below) = level_below(scene, c.level) else {
                    continue;
                };
                let Some(copy) = player_copy(scene, c.level) else {
                    continue;
                };
                // Its roof, if an overlay of its own, isn't on it twice.
                let copy = if roofed(c) { without_roof(copy) } else { copy };
                let k = key();
                keys.push((c.source, c.level, k));
                bases.push((c.source, below));
                job.overlays.push(OverlayLevel {
                    key: k,
                    name: name.clone(),
                    over: name_of(c.source, scene, below),
                    base: None,
                    cell: MM_PER_CELL,
                    base_width: copy.size.x,
                    base_height: copy.size.y,
                    pieces: pieces(&copy, assets, images),
                });
                levels.push(PreparedLevel {
                    key: k,
                    scene: copy,
                    overlay: true,
                });
            }
        }
        if roofed(c) && c.role != Role::Off {
            let Some(roof) = roof_copy(scene, c.level) else {
                continue;
            };
            let k = key();
            bases.push((c.source, c.level));
            job.overlays.push(OverlayLevel {
                key: k,
                name: format!("{name} roof"),
                over: name.clone(),
                base: None,
                cell: MM_PER_CELL,
                base_width: roof.size.x,
                base_height: roof.size.y,
                pieces: pieces(&roof, assets, images),
            });
            levels.push(PreparedLevel {
                key: k,
                scene: roof,
                overlay: true,
            });
        }
    }
    for (overlay, (source, level)) in job.overlays.iter_mut().zip(bases) {
        overlay.base = keys
            .iter()
            .find(|(s, l, _)| *s == source && *l == level)
            .map(|(_, _, key)| *key);
    }
    Prepared { job, levels }
}

#[cfg(test)]
mod tests;
