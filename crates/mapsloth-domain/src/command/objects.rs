//! Placing, removing and changing objects.

use super::*;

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
        // Any layer holds objects (ADR-0043).
        scene
            .layer(self.object.layer)
            .ok_or(CommandError::UnknownLayer(self.object.layer))?;
        check_unlocked(scene, self.object.layer)?;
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
        check_unlocked(scene, scene.objects[index].layer)?;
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
        let index = scene
            .object_index(self.id)
            .ok_or(CommandError::UnknownObject(self.id))?;
        check_unlocked(scene, scene.objects[index].layer)?;
        let object = &mut scene.objects[index];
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
        let index = scene
            .object_index(self.id)
            .ok_or(CommandError::UnknownObject(self.id))?;
        check_unlocked(scene, scene.objects[index].layer)?;
        let object = &mut scene.objects[index];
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
