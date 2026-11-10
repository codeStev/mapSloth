//! Use case: finding and removing floor fills (Fill tool and Select tool).

use mapsloth_domain::{
    command::{CommandError, RemoveFillCommand},
    geometry::Point,
    id::FillId,
    scene::Scene,
};

use crate::editor::SceneEditor;

/// The topmost visible fill containing world position `p`.
pub fn fill_at(scene: &Scene, p: Point) -> Option<FillId> {
    scene
        .visible_fills()
        .filter(|f| f.contains(p))
        .last()
        .map(|f| f.id)
}

/// Removes fill `id` (one undo step).
pub fn remove_fill(editor: &mut SceneEditor, id: FillId) -> Result<(), CommandError> {
    editor.execute(&RemoveFillCommand { id })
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
}
