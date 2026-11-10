//! Invertible scene mutations (ADR-0006).
//!
//! [`Command::apply`] returns the command that reverts it. Undo applies that
//! inverse, which in turn returns the redo command, so undo and redo need no
//! extra code per command.

use std::fmt;

use crate::{
    color::Appearance,
    geometry::Transform,
    id::{LayerId, ObjectId},
    scene::{PlacedObject, Scene},
};

/// An invertible mutation of the scene. Every change to a scene goes through
/// a `Command` so it can be undone, redone and journaled.
///
/// Implementors are named `*Command` (`docs/architecture/naming.adl`).
pub trait Command: fmt::Debug {
    /// Applies the change. On success returns the command that reverts it;
    /// on error the scene is unchanged.
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError>;

    /// Short user-facing description, e.g. for "Undo place object".
    fn label(&self) -> &'static str;
}

/// Why a command could not be applied. The scene is unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandError {
    /// The referenced layer doesn't exist.
    UnknownLayer(LayerId),
    /// The layer can't hold objects (e.g. a raster layer).
    LayerHoldsNoObjects(LayerId),
    /// The referenced object doesn't exist.
    UnknownObject(ObjectId),
    /// An object with this id already exists.
    DuplicateObject(ObjectId),
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownLayer(id) => write!(f, "layer {:032x} doesn't exist", id.0),
            Self::LayerHoldsNoObjects(id) => write!(f, "layer {:032x} can't hold objects", id.0),
            Self::UnknownObject(id) => write!(f, "object {:032x} doesn't exist", id.0),
            Self::DuplicateObject(id) => write!(f, "object {:032x} already exists", id.0),
        }
    }
}

impl std::error::Error for CommandError {}

/// Places an object, on top of the draw order or at a given position.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaceObjectCommand {
    /// The object to place (its id must be new).
    pub object: PlacedObject,
    /// Position in draw order; `None` = on top.
    pub at: Option<usize>,
}

impl PlaceObjectCommand {
    /// Places `object` on top of all others.
    pub fn on_top(object: PlacedObject) -> Self {
        Self { object, at: None }
    }
}

impl Command for PlaceObjectCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let layer = scene
            .layer(self.object.layer)
            .ok_or(CommandError::UnknownLayer(self.object.layer))?;
        if !layer.kind.holds_objects() {
            return Err(CommandError::LayerHoldsNoObjects(layer.id));
        }
        if scene.object(self.object.id).is_some() {
            return Err(CommandError::DuplicateObject(self.object.id));
        }
        let index = self
            .at
            .unwrap_or(scene.objects.len())
            .min(scene.objects.len());
        scene.objects.insert(index, self.object.clone());
        Ok(Box::new(RemoveObjectCommand { id: self.object.id }))
    }

    fn label(&self) -> &'static str {
        "place object"
    }
}

/// Removes an object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveObjectCommand {
    /// The object to remove.
    pub id: ObjectId,
}

impl Command for RemoveObjectCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let index = scene
            .object_index(self.id)
            .ok_or(CommandError::UnknownObject(self.id))?;
        let object = scene.objects.remove(index);
        Ok(Box::new(PlaceObjectCommand {
            object,
            at: Some(index),
        }))
    }

    fn label(&self) -> &'static str {
        "remove object"
    }
}

/// Several commands as one step: applied in order, undone in reverse. If
/// one fails, the ones already applied are reverted and the scene is unchanged.
#[derive(Debug)]
pub struct CompositeCommand {
    /// What undo/redo shows, e.g. "move objects".
    pub label: &'static str,
    /// The commands, applied first to last.
    pub commands: Vec<Box<dyn Command>>,
}

impl Command for CompositeCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let mut inverses: Vec<Box<dyn Command>> = Vec::with_capacity(self.commands.len());
        for command in &self.commands {
            match command.apply(scene) {
                Ok(inverse) => inverses.push(inverse),
                Err(e) => {
                    for inverse in inverses.iter().rev() {
                        inverse
                            .apply(scene)
                            .expect("reverting a just-applied command");
                    }
                    return Err(e);
                }
            }
        }
        inverses.reverse();
        Ok(Box::new(CompositeCommand {
            label: self.label,
            commands: inverses,
        }))
    }

    fn label(&self) -> &'static str {
        self.label
    }
}

/// Changes an object's tint or recolor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetAppearanceCommand {
    /// The object to change.
    pub id: ObjectId,
    /// Its new appearance.
    pub appearance: Appearance,
}

impl Command for SetAppearanceCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let object = scene
            .objects
            .iter_mut()
            .find(|o| o.id == self.id)
            .ok_or(CommandError::UnknownObject(self.id))?;
        let previous = std::mem::replace(&mut object.appearance, self.appearance);
        Ok(Box::new(SetAppearanceCommand {
            id: self.id,
            appearance: previous,
        }))
    }

    fn label(&self) -> &'static str {
        "recolor object"
    }
}

/// Moves, rotates, scales or mirrors an object.
#[derive(Debug, Clone, PartialEq)]
pub struct TransformObjectCommand {
    /// The object to change.
    pub id: ObjectId,
    /// Its new transform.
    pub transform: Transform,
}

impl Command for TransformObjectCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let object = scene
            .objects
            .iter_mut()
            .find(|o| o.id == self.id)
            .ok_or(CommandError::UnknownObject(self.id))?;
        let previous = std::mem::replace(&mut object.transform, self.transform);
        Ok(Box::new(TransformObjectCommand {
            id: self.id,
            transform: previous,
        }))
    }

    fn label(&self) -> &'static str {
        "transform object"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        color::Color,
        geometry::Point,
        id::SceneId,
        scene::{ContentHash, Grid, Layer, LayerKind},
    };

    const FLOOR: LayerId = LayerId(1);
    const OBJECTS: LayerId = LayerId(2);

    fn scene() -> Scene {
        Scene::new(
            SceneId(1),
            "test",
            Grid::default(),
            Point::new(30.0, 20.0),
            vec![
                Layer::new(FLOOR, "Floor", LayerKind::Raster),
                Layer::new(OBJECTS, "Objects", LayerKind::Objects),
            ],
        )
    }

    fn object(id: u128) -> PlacedObject {
        PlacedObject {
            id: ObjectId(id),
            layer: OBJECTS,
            asset: ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap(),
            transform: Transform::at(Point::new(id as f64, 1.0)),
            appearance: Default::default(),
            opaque: Default::default(),
        }
    }

    #[test]
    fn place_then_inverse_restores_scene() {
        let mut s = scene();
        let before = s.clone();
        let inverse = PlaceObjectCommand::on_top(object(7)).apply(&mut s).unwrap();
        assert_eq!(s.objects, [object(7)]);
        inverse.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn remove_and_undo_keeps_draw_order() {
        let mut s = scene();
        for id in 1..=3 {
            PlaceObjectCommand::on_top(object(id))
                .apply(&mut s)
                .unwrap();
        }
        let before = s.clone();
        let inverse = RemoveObjectCommand { id: ObjectId(2) }
            .apply(&mut s)
            .unwrap();
        assert_eq!(s.objects.iter().map(|o| o.id.0).collect::<Vec<_>>(), [1, 3]);
        inverse.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn transform_inverse_restores_previous_transform() {
        let mut s = scene();
        PlaceObjectCommand::on_top(object(1)).apply(&mut s).unwrap();
        let before = s.clone();
        let mut moved = Transform::at(Point::new(9.5, 4.0));
        moved.rotation = 90.0;
        let inverse = TransformObjectCommand {
            id: ObjectId(1),
            transform: moved,
        }
        .apply(&mut s)
        .unwrap();
        assert_eq!(s.objects[0].transform, moved);
        inverse.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn invalid_commands_leave_the_scene_unchanged() {
        let mut s = scene();
        PlaceObjectCommand::on_top(object(1)).apply(&mut s).unwrap();
        let before = s.clone();
        let on_raster = PlacedObject {
            layer: FLOOR,
            ..object(2)
        };
        let unknown_layer = PlacedObject {
            layer: LayerId(99),
            ..object(3)
        };
        let cases: Vec<(Box<dyn Command>, CommandError)> = vec![
            (
                Box::new(PlaceObjectCommand::on_top(object(1))),
                CommandError::DuplicateObject(ObjectId(1)),
            ),
            (
                Box::new(PlaceObjectCommand::on_top(on_raster)),
                CommandError::LayerHoldsNoObjects(FLOOR),
            ),
            (
                Box::new(PlaceObjectCommand::on_top(unknown_layer)),
                CommandError::UnknownLayer(LayerId(99)),
            ),
            (
                Box::new(RemoveObjectCommand { id: ObjectId(42) }),
                CommandError::UnknownObject(ObjectId(42)),
            ),
        ];
        for (command, expected) in cases {
            assert_eq!(command.apply(&mut s).unwrap_err(), expected, "{command:?}");
            assert_eq!(s, before);
        }
    }

    #[test]
    fn composite_is_one_step_and_all_or_nothing() {
        let mut s = scene();
        PlaceObjectCommand::on_top(object(1)).apply(&mut s).unwrap();
        PlaceObjectCommand::on_top(object(2)).apply(&mut s).unwrap();
        let before = s.clone();

        let both = CompositeCommand {
            label: "remove objects",
            commands: vec![
                Box::new(RemoveObjectCommand { id: ObjectId(2) }),
                Box::new(RemoveObjectCommand { id: ObjectId(1) }),
            ],
        };
        let inverse = both.apply(&mut s).unwrap();
        assert!(s.objects.is_empty());
        assert_eq!(inverse.label(), "remove objects");
        inverse.apply(&mut s).unwrap();
        assert_eq!(
            s, before,
            "undo restores both, in their original draw order"
        );

        let failing = CompositeCommand {
            label: "x",
            commands: vec![
                Box::new(RemoveObjectCommand { id: ObjectId(1) }),
                Box::new(RemoveObjectCommand { id: ObjectId(9) }),
            ],
        };
        assert_eq!(
            failing.apply(&mut s).unwrap_err(),
            CommandError::UnknownObject(ObjectId(9))
        );
        assert_eq!(
            s, before,
            "a failing part reverts the parts already applied"
        );
    }

    #[test]
    fn appearance_change_is_undoable() {
        let mut s = scene();
        PlaceObjectCommand::on_top(object(1)).apply(&mut s).unwrap();
        let before = s.clone();
        let green = Appearance {
            tint: None,
            mask_color: Some(Color::rgb(0x3a, 0x5f, 0x2b)),
        };
        let inverse = SetAppearanceCommand {
            id: ObjectId(1),
            appearance: green,
        }
        .apply(&mut s)
        .unwrap();
        assert_eq!(s.objects[0].appearance, green);
        inverse.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn content_hash_validation() {
        assert!(ContentHash::parse(&format!("sha256-{}", "0f".repeat(32))).is_some());
        assert!(ContentHash::parse("sha256-xyz").is_none());
        assert!(ContentHash::parse(&format!("md5-{}", "0".repeat(64))).is_none());
        assert!(ContentHash::parse(&format!("sha256-{}", "A".repeat(64))).is_none());
    }
}
