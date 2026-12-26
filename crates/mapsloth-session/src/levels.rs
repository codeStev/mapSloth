//! Levels and layers (ADR-0032, ADR-0043): switching, adding, removing,
//! renaming levels and setting their heights, moving the selection to
//! another level; showing, adding, removing, ordering and changing layers,
//! choosing the one new objects go on and moving the selection onto it.

use mapsloth_application::{layers, levels, ports::IdGenerator, tiles};
use mapsloth_domain::{
    command::SetLayerCommand,
    id::{LayerId, LevelId},
    scene::{DistanceUnit, Layer, LayerKind, Scene},
};

use crate::{Event, Pending, Session};

/// Layer roles in the order the layer menu lists them.
pub const LAYER_KINDS: [LayerKind; 4] = [
    LayerKind::Raster,
    LayerKind::Objects,
    LayerKind::Overhead,
    LayerKind::Gm,
];

/// What the roles in [`LAYER_KINDS`] are called, in the same order.
pub const LAYER_KIND_NAMES: [&str; LAYER_KINDS.len()] =
    ["Floor", "Objects", "Overhead (above tokens)", "GM only"];

/// A row of the layer list (top layer first).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct LayerRow {
    /// The layer.
    pub id: LayerId,
    /// Its name.
    pub name: String,
    /// What it is for, in plain words ("floors and terrain"; empty for
    /// object layers).
    pub role: String,
    /// What it holds: "12 objects", "4 objects · 1 floor".
    pub count: String,
    /// Whether it shows.
    pub visible: bool,
    /// Whether what is on it can't be picked or changed.
    pub locked: bool,
    /// Whether new objects go on it.
    pub target: bool,
    /// How it goes to Foundry: "tiles", "hidden tiles" or "" (baked).
    pub tiles: String,
}

/// A row of the level list (top level first).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct LevelRow {
    /// Its index among the levels (bottom first).
    pub index: usize,
    /// Its name.
    pub name: String,
    /// Where its floor is: "+10 ft".
    pub meta: String,
    /// Whether it is the level shown.
    pub current: bool,
}

/// The layer new objects go on, as its settings show it.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TargetLayer {
    /// Its id.
    pub id: LayerId,
    /// Its name.
    pub name: String,
    /// Whether it is locked: nothing new can go on it.
    pub locked: bool,
    /// Its role's index in [`LAYER_KINDS`].
    pub kind: usize,
    /// How opaque it is (0–1).
    pub opacity: f64,
    /// Whether its objects go to Foundry as tiles.
    pub tiles: bool,
    /// Whether its objects can go as tiles (not for Overhead layers).
    pub tiles_possible: bool,
    /// What becomes of its objects in Foundry, in a sentence.
    pub tiles_note: String,
}

/// The current level's fields.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct LevelFields {
    /// Its name.
    pub name: String,
    /// Where its floor is, without needless decimals.
    pub elevation: String,
    /// How high it is.
    pub height: String,
    /// The grid's unit: "ft".
    pub unit: String,
}

/// The grid's unit as shown after lengths: "ft", "m".
pub fn unit_label(unit: &DistanceUnit) -> String {
    match unit {
        DistanceUnit::Feet => "ft".to_string(),
        DistanceUnit::Meters => "m".to_string(),
        DistanceUnit::Other(u) => u.clone(),
    }
}

/// `v` without needless decimals ("10", "-12.5").
fn number(v: f64) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    format!("{rounded}")
}

/// What layer `id` holds, e.g. "12 objects", "4 objects · 1 floor · 2 paths".
fn count(scene: &Scene, id: LayerId) -> String {
    let part = |n: usize, one: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    };
    [
        part(
            scene.objects.iter().filter(|o| o.layer == id).count(),
            "object",
            "objects",
        ),
        part(
            scene.fills.iter().filter(|f| f.layer == id).count(),
            "floor",
            "floors",
        ),
        part(scene.paths_on(Some(id)).count(), "path", "paths"),
        part(scene.fluids_on(Some(id)).count(), "liquid", "liquids"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

impl Session {
    /// Counts up whenever the level or layer lists may show something
    /// else (also when an edit was refused, so typed values are shown
    /// again).
    pub fn levels_revision(&self) -> u64 {
        self.levels_revision
    }

    /// The layer list, top layer first.
    pub fn layer_rows(&self) -> Vec<LayerRow> {
        let scene = self.document.scene();
        let target = self.document.object_layer().ok();
        scene
            .layers
            .iter()
            .rev()
            .map(|l| LayerRow {
                id: l.id,
                name: l.name.clone(),
                role: match l.kind {
                    LayerKind::Raster => "floors and terrain",
                    LayerKind::Vector => "shapes",
                    LayerKind::Objects => "",
                    LayerKind::Overhead => "above tokens",
                    LayerKind::Gm => "only the GM sees it",
                }
                .into(),
                count: count(scene, l.id),
                visible: l.visible,
                locked: l.locked,
                target: Some(l.id) == target,
                tiles: if tiles::hidden(l) {
                    "hidden tiles"
                } else if tiles::sends_tiles(l) {
                    "tiles"
                } else {
                    ""
                }
                .into(),
            })
            .collect()
    }

    /// The layer new objects go on, for its settings.
    pub fn target_layer(&self) -> Option<TargetLayer> {
        let id = self.document.object_layer().ok()?;
        let layer = self.document.scene().layer(id)?;
        Some(TargetLayer {
            id,
            name: layer.name.clone(),
            locked: layer.locked,
            kind: LAYER_KINDS
                .iter()
                .position(|k| *k == layer.kind)
                .unwrap_or(0),
            opacity: layer.opacity,
            tiles: layer.tiles && layer.kind != LayerKind::Overhead,
            tiles_possible: layer.kind != LayerKind::Overhead,
            tiles_note: if layer.kind == LayerKind::Overhead {
                "Overhead layers stay in the image (above tokens)."
            } else if !layer.tiles {
                "Its objects are baked into the image."
            } else if tiles::hidden(layer) {
                "Its objects become hidden tiles: reveal them in play."
            } else {
                "Its objects become tiles of their own: move or hide them in play."
            }
            .into(),
        })
    }

    /// Whether the layer new objects go on can be removed (the last one and
    /// a locked one can't).
    pub fn can_remove_layer(&self) -> bool {
        let scene = self.document.scene();
        let target = self.document.object_layer().ok();
        let locked = target
            .and_then(|id| scene.layer(id))
            .is_some_and(|l| l.locked);
        scene.layers.len() > 1 && !locked
    }

    /// The level list, top level first.
    pub fn level_rows(&self) -> Vec<LevelRow> {
        let scene = self.document.scene();
        let unit = unit_label(&scene.grid.unit);
        scene
            .levels()
            .iter()
            .enumerate()
            .rev()
            .map(|(index, l)| LevelRow {
                index,
                name: l.name.clone(),
                meta: format!(
                    "{}{} {unit}",
                    if l.elevation > 0.0 { "+" } else { "" },
                    number(l.elevation)
                ),
                current: index == scene.level_index,
            })
            .collect()
    }

    /// The current level's fields.
    pub fn level_fields(&self) -> LevelFields {
        let scene = self.document.scene();
        LevelFields {
            name: scene.level.name.clone(),
            elevation: number(scene.level.elevation),
            height: number(scene.level.height),
            unit: unit_label(&scene.grid.unit),
        }
    }

    /// The layer new objects go on and its name.
    fn target(&self) -> Option<(LayerId, String)> {
        let id = self.document.object_layer().ok()?;
        let name = self.document.scene().layer(id)?.name.clone();
        Some((id, name))
    }

    fn level_id(&self, index: usize) -> Option<LevelId> {
        self.document.scene().levels().get(index).map(|l| l.id)
    }

    pub(crate) fn switch_level(&mut self, index: usize) {
        let Some(id) = self.level_id(index) else {
            return;
        };
        // What was selected lives on the old level.
        self.selection = Default::default();
        let status = match levels::switch_level(self.document.editor_mut(), id) {
            Ok(()) => format!("Level: {}", self.document.scene().level.name),
            Err(e) => format!("Could not switch the level: {e}"),
        };
        self.set_status(status);
    }

    pub(crate) fn add_level(&mut self, below: bool, ids: &mut dyn IdGenerator) {
        let name = format!("Level {}", self.document.scene().levels().len() + 1);
        self.selection = Default::default();
        let editor = self.document.editor_mut();
        let result = if below {
            levels::add_level_below(editor, ids, &name)
        } else {
            levels::add_level(editor, ids, &name)
        };
        self.set_status(match (result, below) {
            (Ok(_), false) => {
                format!("Added {name} above – walls and lights stay on their own levels")
            }
            (Ok(_), true) => {
                format!("Added {name} below – set its floor and height under the name")
            }
            (Err(e), _) => format!("Could not add a level: {e}"),
        });
    }

    pub(crate) fn remove_level(&mut self) {
        let level = &self.document.scene().level;
        let (id, name) = (level.id, level.name.clone());
        self.selection = Default::default();
        let status = match levels::remove_level(self.document.editor_mut(), id) {
            Ok(()) => format!("Removed {name}"),
            Err(e) => format!("Could not remove the level: {e}"),
        };
        self.set_status(status);
    }

    pub(crate) fn rename_level(&mut self, name: &str) {
        let id = self.document.scene().level.id;
        if let Err(e) = levels::rename_level(self.document.editor_mut(), id, name.trim()) {
            self.set_status(format!("Could not rename the level: {e}"));
        }
    }

    /// Typed floor and height of the current level (a decimal comma works
    /// too).
    pub(crate) fn set_level_heights(&mut self, elevation: &str, height: &str) {
        let parse = |t: &str| t.trim().replace(',', ".").parse::<f64>().ok();
        let (Some(elevation), Some(height)) = (parse(elevation), parse(height)) else {
            self.set_status("Type numbers for the floor and the height".into());
            return;
        };
        let id = self.document.scene().level.id;
        let result = levels::set_level_heights(self.document.editor_mut(), id, elevation, height);
        self.set_status(match result {
            Ok(()) => format!("Floor at {elevation}, {height} high"),
            Err(e) => format!("Could not change the level: {e}"),
        });
    }

    pub(crate) fn move_selection_to_level(&mut self, index: usize, ids: &mut dyn IdGenerator) {
        let Some(level) = self
            .document
            .scene()
            .levels()
            .get(index)
            .map(|l| (*l).clone())
        else {
            return;
        };
        let selection = &self.selection;
        let what = levels::Moving {
            objects: selection.ids().to_vec(),
            fills: selection.fill().into_iter().collect(),
            paths: selection.path().into_iter().collect(),
            walls: selection.wall().into_iter().collect(),
            lights: selection.light().into_iter().collect(),
        };
        if what == levels::Moving::default() {
            self.set_status("Select objects, a floor, path, wall or light first".into());
            return;
        }
        if level.id == self.document.scene().level.id {
            self.set_status(format!("Already on {}", level.name));
            return;
        }
        let status = match levels::move_to_level(self.document.editor_mut(), ids, &what, level.id) {
            Ok(n) => {
                // What was selected is on the other level now.
                self.selection = Default::default();
                format!("Moved {n} to {}", level.name)
            }
            Err(e) => format!("Could not move to the level: {e}"),
        };
        self.set_status(status);
    }

    /// Asks before removing the current level's painted terrain.
    pub(crate) fn remove_terrain(&mut self) {
        let level = self.document.scene().level.name.clone();
        if self.document.scene().terrain.is_none() {
            self.set_status(format!("{level} has no terrain"));
            return;
        }
        self.ask(Event::AskRemoveTerrain { level }, Pending::RemoveTerrain);
    }

    pub(crate) fn remove_terrain_answered(&mut self, agreed: bool) {
        if !agreed {
            return;
        }
        let level = self.document.scene().level.clone();
        let status = match levels::remove_terrain(self.document.editor_mut(), level.id) {
            Ok(true) => format!(
                "Removed the terrain of {} – it is transparent now",
                level.name
            ),
            Ok(false) => format!("{} has no terrain", level.name),
            Err(e) => format!("Could not remove the terrain: {e}"),
        };
        self.set_status(status);
    }

    pub(crate) fn toggle_layer_visible(&mut self, id: LayerId) {
        let Some(mut layer) = self.document.scene().layer(id).cloned() else {
            return;
        };
        layer.visible = !layer.visible;
        let (name, shown) = (layer.name.clone(), layer.visible);
        let result = self
            .document
            .editor_mut()
            .execute(&SetLayerCommand { layer });
        self.set_status(match result {
            Ok(()) => format!("{name} {}", if shown { "shown" } else { "hidden" }),
            Err(e) => format!("Could not change the layer: {e}"),
        });
        self.retain_existing();
    }

    pub(crate) fn toggle_layer_locked(&mut self, id: LayerId) {
        let Some(layer) = self.document.scene().layer(id) else {
            return;
        };
        let (name, locked) = (layer.name.clone(), !layer.locked);
        let result = layers::edit_layer(self.document.editor_mut(), id, |l| l.locked = locked);
        self.set_status(match result {
            Ok(()) if locked => format!("{name} locked: what is on it stays as it is"),
            Ok(()) => format!("{name} unlocked"),
            Err(e) => format!("Could not change the layer: {e}"),
        });
        self.retain_existing();
    }

    pub(crate) fn add_layer(&mut self, ids: &mut dyn IdGenerator) {
        let above = self.target().map(|(id, _)| id);
        let name = format!("Layer {}", self.document.scene().layers.len() + 1);
        let result = layers::add_layer(
            self.document.editor_mut(),
            ids,
            &name,
            LayerKind::Objects,
            above,
        );
        let status = match result {
            Ok(id) => {
                self.document.set_target_layer(id);
                format!("Added {name} – new objects go on it; rename it below")
            }
            Err(e) => format!("Could not add a layer: {e}"),
        };
        self.set_status(status);
    }

    pub(crate) fn remove_layer(&mut self) {
        let Some((id, name)) = self.target() else {
            return;
        };
        let status = match layers::remove_layer(self.document.editor_mut(), id) {
            Ok(to) => {
                let into = self.document.scene().layer(to).map(|l| l.name.clone());
                self.document.set_target_layer(to);
                format!(
                    "Removed {name}; its content is on {}",
                    into.unwrap_or_default()
                )
            }
            Err(e) => format!("Could not remove the layer: {e}"),
        };
        self.set_status(status);
    }

    pub(crate) fn move_layer(&mut self, steps: i32) {
        let Some((id, name)) = self.target() else {
            return;
        };
        let status = match layers::move_layer(self.document.editor_mut(), id, steps) {
            Ok(true) if steps > 0 => format!("{name} moved up"),
            Ok(true) => format!("{name} moved down"),
            Ok(false) => format!(
                "{name} is already at the {}",
                if steps > 0 { "top" } else { "bottom" }
            ),
            Err(e) => format!("Could not move the layer: {e}"),
        };
        self.set_status(status);
    }

    /// Changes the target layer with `change`; reports a failure. It stays
    /// the target even when it is no longer an Objects layer (until then it
    /// may only be the target as the first of those).
    fn edit_target_layer(&mut self, change: impl FnOnce(&mut Layer)) {
        let Some((id, _)) = self.target() else {
            return;
        };
        self.document.set_target_layer(id);
        if let Err(e) = layers::edit_layer(self.document.editor_mut(), id, change) {
            self.set_status(format!("Could not change the layer: {e}"));
        }
    }

    pub(crate) fn rename_layer(&mut self, name: &str) {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let Some((id, _)) = self.target() else {
            return;
        };
        if let Err(e) = layers::edit_layer(self.document.editor_mut(), id, |l| l.name = name) {
            self.set_status(format!("Could not rename the layer: {e}"));
        }
    }

    pub(crate) fn set_layer_kind(&mut self, kind: LayerKind) {
        self.edit_target_layer(|l| l.kind = kind);
    }

    pub(crate) fn set_layer_opacity(&mut self, opacity: f64) {
        self.edit_target_layer(|l| l.opacity = opacity);
    }

    pub(crate) fn set_layer_tiles(&mut self, on: bool) {
        let Some((id, name)) = self.target() else {
            return;
        };
        let status = match layers::edit_layer(self.document.editor_mut(), id, |l| l.tiles = on) {
            Ok(()) if on => format!("{name}: its objects go to Foundry as tiles"),
            Ok(()) => format!("{name}: its objects are baked into the image"),
            Err(e) => format!("Could not change the layer: {e}"),
        };
        self.set_status(status);
    }

    pub(crate) fn move_selection_to_layer(&mut self) {
        let Some((id, name)) = self.target() else {
            return;
        };
        let objects = self.selection.ids().to_vec();
        let fills: Vec<_> = self.selection.fill().into_iter().collect();
        let paths: Vec<_> = self.selection.path().into_iter().collect();
        if objects.is_empty() && fills.is_empty() && paths.is_empty() {
            self.set_status("Select objects, a floor or a path first".into());
            return;
        }
        let status =
            match layers::move_to_layer(self.document.editor_mut(), &objects, &fills, &paths, id) {
                Ok(0) => format!("Already on {name}"),
                Ok(n) => format!("Moved {n} to {name}"),
                Err(e) => format!("Could not move to the layer: {e}"),
            };
        self.set_status(status);
    }

    pub(crate) fn target_layer_picked(&mut self, id: LayerId) {
        self.document.set_target_layer(id);
        if let Some(l) = self.document.scene().layer(id) {
            let status = format!("New objects go on {}", l.name);
            self.set_status(status);
        }
    }
}
