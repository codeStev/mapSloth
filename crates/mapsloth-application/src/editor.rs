//! Use case: edit a scene through commands, with undo and redo (ADR-0006).

use mapsloth_domain::{
    command::{Command, CommandError, CompositeCommand, RenameMapCommand},
    scene::Scene,
};

/// One step of the undo or redo history.
#[derive(Debug)]
struct Step {
    label: &'static str,
    /// Applying this command moves one step through the history.
    command: Box<dyn Command>,
}

/// Holds the open scene and its undo/redo history. All edits go through
/// [`SceneEditor::execute`].
#[derive(Debug)]
pub struct SceneEditor {
    scene: Scene,
    undo: Vec<Step>,
    redo: Vec<Step>,
    revision: u64,
    /// Open transaction: undo-stack length at its start, and its label.
    transaction: Option<(usize, &'static str)>,
}

impl SceneEditor {
    /// Starts editing `scene` with an empty history.
    pub fn new(scene: Scene) -> Self {
        Self {
            scene,
            undo: Vec::new(),
            redo: Vec::new(),
            revision: 0,
            transaction: None,
        }
    }

    /// The current scene (read-only; change it with [`SceneEditor::execute`]).
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Increases with every change, including undo and redo. Lets views and
    /// autosave notice changes cheaply.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Applies `command`, records it for undo and clears the redo history.
    pub fn execute(&mut self, command: &dyn Command) -> Result<(), CommandError> {
        let inverse = command.apply(&mut self.scene)?;
        self.undo.push(Step {
            label: command.label(),
            command: inverse,
        });
        self.redo.clear();
        self.revision += 1;
        Ok(())
    }

    /// Names the map after its file. Not something the user did, so there is
    /// no undo step and no unsaved change.
    pub fn name_map(&mut self, name: String) {
        // Renaming can't fail.
        let _ = RenameMapCommand { name }.apply(&mut self.scene);
    }

    /// Starts grouping the following commands into one undo step (e.g. all
    /// moves of a drag). The scene changes live; does nothing if a
    /// transaction is already open.
    pub fn begin_transaction(&mut self, label: &'static str) {
        if self.transaction.is_none() {
            self.transaction = Some((self.undo.len(), label));
        }
    }

    /// Whether a transaction is open.
    pub fn in_transaction(&self) -> bool {
        self.transaction.is_some()
    }

    /// Folds everything since [`SceneEditor::begin_transaction`] into one undo step.
    pub fn commit_transaction(&mut self) {
        let Some((start, label)) = self.transaction.take() else {
            return;
        };
        if self.undo.len() <= start {
            return;
        }
        // Undoing the group applies the steps' inverses last to first.
        let commands = self
            .undo
            .split_off(start)
            .into_iter()
            .rev()
            .map(|s| s.command)
            .collect();
        self.undo.push(Step {
            label,
            command: Box::new(CompositeCommand { label, commands }),
        });
    }

    /// Reverts everything since [`SceneEditor::begin_transaction`] and drops
    /// it from the history (e.g. a drag cancelled with Esc).
    pub fn rollback_transaction(&mut self) -> Result<(), CommandError> {
        let Some((start, _)) = self.transaction.take() else {
            return Ok(());
        };
        while self.undo.len() > start {
            let step = self.undo.pop().expect("length checked");
            step.command.apply(&mut self.scene)?;
            self.revision += 1;
        }
        Ok(())
    }

    /// Reverts the last change. Returns `false` if there is nothing to undo.
    pub fn undo(&mut self) -> Result<bool, CommandError> {
        Self::step(
            &mut self.scene,
            &mut self.undo,
            &mut self.redo,
            &mut self.revision,
        )
    }

    /// Re-applies the last undone change. Returns `false` if there is nothing to redo.
    pub fn redo(&mut self) -> Result<bool, CommandError> {
        Self::step(
            &mut self.scene,
            &mut self.redo,
            &mut self.undo,
            &mut self.revision,
        )
    }

    /// Label of the change [`SceneEditor::undo`] would revert.
    pub fn undo_label(&self) -> Option<&'static str> {
        self.undo.last().map(|s| s.label)
    }

    /// Label of the change [`SceneEditor::redo`] would re-apply.
    pub fn redo_label(&self) -> Option<&'static str> {
        self.redo.last().map(|s| s.label)
    }

    fn step(
        scene: &mut Scene,
        from: &mut Vec<Step>,
        to: &mut Vec<Step>,
        revision: &mut u64,
    ) -> Result<bool, CommandError> {
        let Some(step) = from.pop() else {
            return Ok(false);
        };
        match step.command.apply(scene) {
            Ok(inverse) => {
                to.push(Step {
                    label: step.label,
                    command: inverse,
                });
                *revision += 1;
                Ok(true)
            }
            Err(e) => {
                // Can only happen if the history and scene got out of sync; keep the step.
                from.push(step);
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{
        command::{PlaceObjectCommand, RemoveObjectCommand, TransformObjectCommand},
        geometry::{Point, Transform},
        id::{LayerId, ObjectId, SceneId},
        scene::{ContentHash, Grid, Layer, LayerKind, PlacedObject},
    };
    use proptest::prelude::*;

    use super::*;

    const OBJECTS: LayerId = LayerId(2);

    fn scene() -> Scene {
        Scene::new(
            SceneId(1),
            "test",
            Grid::default(),
            Point::new(40.0, 30.0),
            vec![
                Layer::new(LayerId(1), "Floor", LayerKind::Raster),
                Layer::new(OBJECTS, "Objects", LayerKind::Objects),
            ],
        )
    }

    fn object(id: u128, x: f64, y: f64) -> PlacedObject {
        PlacedObject {
            id: ObjectId(id),
            layer: OBJECTS,
            asset: ContentHash::parse(&format!("sha256-{:064x}", id)).unwrap(),
            transform: Transform::at(Point::new(x, y)),
            appearance: Default::default(),
            clip: None,
            opaque: Default::default(),
        }
    }

    #[test]
    fn undo_redo_walks_the_history() {
        let mut editor = SceneEditor::new(scene());
        let empty = editor.scene().clone();
        editor
            .execute(&PlaceObjectCommand::on_top(object(1, 1.0, 1.0)))
            .unwrap();
        let placed = editor.scene().clone();
        assert_eq!(editor.undo_label(), Some("place object"));

        assert!(editor.undo().unwrap());
        assert_eq!(editor.scene(), &empty);
        assert_eq!(editor.redo_label(), Some("place object"));
        assert!(editor.redo().unwrap());
        assert_eq!(editor.scene(), &placed);
        assert_eq!(editor.revision(), 3);
    }

    #[test]
    fn nothing_to_undo_or_redo() {
        let mut editor = SceneEditor::new(scene());
        assert!(!editor.undo().unwrap());
        assert!(!editor.redo().unwrap());
        assert_eq!(editor.revision(), 0);
    }

    #[test]
    fn new_edit_clears_redo() {
        let mut editor = SceneEditor::new(scene());
        editor
            .execute(&PlaceObjectCommand::on_top(object(1, 1.0, 1.0)))
            .unwrap();
        editor.undo().unwrap();
        editor
            .execute(&PlaceObjectCommand::on_top(object(2, 2.0, 2.0)))
            .unwrap();
        assert_eq!(editor.redo_label(), None);
    }

    #[test]
    fn transaction_is_one_undo_step() {
        let mut editor = SceneEditor::new(scene());
        editor
            .execute(&PlaceObjectCommand::on_top(object(1, 1.0, 1.0)))
            .unwrap();
        let before = editor.scene().clone();
        editor.begin_transaction("move object");
        for x in 2..6 {
            let t = Transform::at(Point::new(x as f64, 1.0));
            editor
                .execute(&TransformObjectCommand {
                    id: ObjectId(1),
                    transform: t,
                })
                .unwrap();
        }
        editor.commit_transaction();
        let after = editor.scene().clone();
        assert_eq!(editor.undo_label(), Some("move object"));

        assert!(editor.undo().unwrap());
        assert_eq!(editor.scene(), &before, "one undo reverts the whole drag");
        assert!(editor.redo().unwrap());
        assert_eq!(editor.scene(), &after);
    }

    #[test]
    fn rollback_reverts_and_forgets_the_transaction() {
        let mut editor = SceneEditor::new(scene());
        editor
            .execute(&PlaceObjectCommand::on_top(object(1, 1.0, 1.0)))
            .unwrap();
        let before = editor.scene().clone();
        editor.begin_transaction("move object");
        let t = Transform::at(Point::new(9.0, 9.0));
        editor
            .execute(&TransformObjectCommand {
                id: ObjectId(1),
                transform: t,
            })
            .unwrap();
        editor.rollback_transaction().unwrap();
        assert_eq!(editor.scene(), &before);
        assert_eq!(editor.undo_label(), Some("place object"));
        assert!(!editor.in_transaction());
    }

    #[test]
    fn failed_command_changes_nothing() {
        let mut editor = SceneEditor::new(scene());
        let err = editor
            .execute(&RemoveObjectCommand { id: ObjectId(9) })
            .unwrap_err();
        assert_eq!(err, CommandError::UnknownObject(ObjectId(9)));
        assert_eq!(editor.revision(), 0);
        assert_eq!(editor.undo_label(), None);
    }

    /// An edit chosen by proptest; object references pick among existing objects.
    #[derive(Debug, Clone)]
    enum Op {
        Place {
            x: f64,
            y: f64,
        },
        Remove {
            pick: usize,
        },
        Move {
            pick: usize,
            x: f64,
            y: f64,
            rotation: f64,
        },
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            (0.0..40.0, 0.0..30.0).prop_map(|(x, y)| Op::Place { x, y }),
            any::<usize>().prop_map(|pick| Op::Remove { pick }),
            (any::<usize>(), 0.0..40.0, 0.0..30.0, 0.0..360.0).prop_map(
                |(pick, x, y, rotation)| Op::Move {
                    pick,
                    x,
                    y,
                    rotation
                }
            ),
        ]
    }

    proptest! {
        /// ADR-0006: any sequence of edits, fully undone, restores the start;
        /// fully redone, reproduces the end.
        #[test]
        fn undo_all_restores_start_and_redo_all_restores_end(ops in prop::collection::vec(op(), 0..60)) {
            let mut editor = SceneEditor::new(scene());
            let start = editor.scene().clone();
            let mut next_id = 1;
            let mut applied = 0;
            for op in ops {
                let existing: Vec<ObjectId> = editor.scene().objects.iter().map(|o| o.id).collect();
                let pick = |i: usize| existing.get(i % existing.len().max(1)).copied();
                let result = match op {
                    Op::Place { x, y } => {
                        next_id += 1;
                        editor.execute(&PlaceObjectCommand::on_top(object(next_id, x, y)))
                    }
                    Op::Remove { pick: i } => match pick(i) {
                        Some(id) => editor.execute(&RemoveObjectCommand { id }),
                        None => continue,
                    },
                    Op::Move { pick: i, x, y, rotation } => match pick(i) {
                        Some(id) => {
                            let mut t = Transform::at(Point::new(x, y));
                            t.rotation = rotation;
                            editor.execute(&TransformObjectCommand { id, transform: t })
                        }
                        None => continue,
                    },
                };
                prop_assert!(result.is_ok(), "{result:?}");
                applied += 1;
            }
            let end = editor.scene().clone();

            for _ in 0..applied {
                prop_assert!(editor.undo().unwrap());
            }
            prop_assert!(!editor.undo().unwrap());
            prop_assert_eq!(editor.scene(), &start);

            for _ in 0..applied {
                prop_assert!(editor.redo().unwrap());
            }
            prop_assert_eq!(editor.scene(), &end);
        }
    }
}
