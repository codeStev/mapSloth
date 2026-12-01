//! Several commands as one undo step.

use super::*;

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
