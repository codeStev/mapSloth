//! Use case: adding, finding and removing floor fills (Fill tool and Select tool).

use mapsloth_domain::{
    color::Color,
    command::{AddFillCommand, CommandError, RemoveFillCommand, SetFillCommand},
    fill::Fill,
    geometry::Point,
    id::{FillId, LayerId},
    scene::{ContentHash, Scene},
};

use crate::{editor::SceneEditor, layers, ports::IdGenerator};

/// How a new fill looks.
#[derive(Debug, Clone, PartialEq)]
pub struct FillLook {
    /// The repeated texture.
    pub texture: ContentHash,
    /// Its scale (1.0: its native size).
    pub scale: f64,
    /// How far it is turned, in degrees clockwise.
    pub rotation: f64,
    /// Colour for colorable textures.
    pub tint: Option<Color>,
}

/// Covers `polygon` with `texture` (repeated at `scale`, `tint`ed) on the
/// first Floor layer, on top of the existing fills. One undo step.
pub fn add_fill(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    texture: ContentHash,
    polygon: Vec<Point>,
    scale: f64,
    tint: Option<Color>,
) -> Result<FillId, CommandError> {
    let layer = layers::fill_layer(editor.scene()).ok_or(CommandError::UnknownLayer(LayerId(0)))?;
    let look = FillLook {
        texture,
        scale,
        rotation: 0.0,
        tint,
    };
    add_fill_on(editor, ids, layer, polygon, look)
}

/// Covers `polygon` on `layer` (any layer holds fills, ADR-0043).
pub fn add_fill_on(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    layer: LayerId,
    polygon: Vec<Point>,
    look: FillLook,
) -> Result<FillId, CommandError> {
    let id = FillId(ids.next_id());
    let fill = Fill {
        id,
        layer,
        polygon,
        texture: look.texture,
        scale: look.scale,
        rotation: look.rotation,
        shade: 0.0,
        tint: look.tint,
        opaque: Default::default(),
    };
    editor.execute(&AddFillCommand { fill, at: None })?;
    Ok(id)
}

/// The topmost fill containing world position `p`, on layers that are
/// neither hidden nor locked.
pub fn fill_at(scene: &Scene, p: Point) -> Option<FillId> {
    scene
        .editable_fills()
        .filter(|f| f.contains(p))
        .last()
        .map(|f| f.id)
}

/// Removes fill `id` (one undo step).
pub fn remove_fill(editor: &mut SceneEditor, id: FillId) -> Result<(), CommandError> {
    editor.execute(&RemoveFillCommand { id })
}

/// Changes fill `id` with `change` (outline, texture, scale, tint; its
/// layer stays). One undo step.
pub fn edit_fill(
    editor: &mut SceneEditor,
    id: FillId,
    change: impl FnOnce(&mut Fill),
) -> Result<(), CommandError> {
    let mut fill = editor
        .scene()
        .fill(id)
        .cloned()
        .ok_or(CommandError::UnknownFill(id))?;
    change(&mut fill);
    editor.execute(&SetFillCommand { fill })
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::scene::ContentHash;

    use super::*;
    use crate::{
        document::{Document, new_scene},
        ports::SequentialIdGenerator,
    };

    #[test]
    fn topmost_fill_wins_and_removal_is_undoable() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let texture = ContentHash::parse(&format!("sha256-{}", "d".repeat(64))).unwrap();
        let square = |s: f64| {
            vec![
                Point::new(0.0, 0.0),
                Point::new(s, 0.0),
                Point::new(s, s),
                Point::new(0.0, s),
            ]
        };
        let big = doc
            .add_fill(&mut ids, texture.clone(), square(10.0), 1.0, None)
            .unwrap();
        let small = doc
            .add_fill(&mut ids, texture, square(2.0), 1.0, None)
            .unwrap();
        assert_eq!(fill_at(doc.scene(), Point::new(1.0, 1.0)), Some(small));
        assert_eq!(fill_at(doc.scene(), Point::new(5.0, 5.0)), Some(big));
        assert_eq!(fill_at(doc.scene(), Point::new(11.0, 5.0)), None);

        remove_fill(doc.editor_mut(), small).unwrap();
        assert_eq!(fill_at(doc.scene(), Point::new(1.0, 1.0)), Some(big));
        doc.editor_mut().undo().unwrap();
        assert_eq!(fill_at(doc.scene(), Point::new(1.0, 1.0)), Some(small));
    }

    #[test]
    fn a_fill_is_edited_in_one_step() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let texture = ContentHash::parse(&format!("sha256-{}", "d".repeat(64))).unwrap();
        let square = vec![
            Point::new(0.0, 0.0),
            Point::new(2.0, 0.0),
            Point::new(2.0, 2.0),
            Point::new(0.0, 2.0),
        ];
        let id = doc.add_fill(&mut ids, texture, square, 1.0, None).unwrap();
        edit_fill(doc.editor_mut(), id, |f| f.scale = 0.5).unwrap();
        assert_eq!(doc.scene().fill(id).unwrap().scale, 0.5);
        doc.editor_mut().undo().unwrap();
        assert_eq!(doc.scene().fill(id).unwrap().scale, 1.0);
    }
}
