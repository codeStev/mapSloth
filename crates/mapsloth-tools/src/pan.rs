//! The Pan tool: drag to move the view.

use mapsloth_domain::geometry::Point;
use mapsloth_plugin_api::{Cursor, PointerEvent, PointerPhase, Tool, ToolContext};

/// Moves the view with the left button (every tool pans with the right
/// and middle buttons).
#[derive(Debug, Default)]
pub struct PanTool {
    /// Screen point of the last drag step.
    last: Option<Point>,
}

impl Tool for PanTool {
    fn id(&self) -> &str {
        "mapsloth.pan"
    }

    fn name(&self) -> &str {
        "Pan"
    }

    fn shortcut(&self) -> Option<char> {
        Some('2')
    }

    fn group(&self) -> &str {
        "view"
    }

    fn icon(&self) -> &str {
        "M12 3v18M3 12h18M12 3l-3 3M12 3l3 3M12 21l-3-3M12 21l3-3M3 12l3-3M3 12l3 3M21 12l-3-3M21 12l-3 3"
    }

    fn hint(&self) -> &str {
        "Drag to move the view. Right or middle drag pans in every tool, scrolling zooms, F fits the map."
    }

    fn touch_hint(&self) -> &str {
        "Drag to move the view. Two fingers pan and pinch-zoom in every tool, Fit shows the whole map."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Grab
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        match event.phase {
            PointerPhase::Press => self.last = Some(event.screen),
            PointerPhase::Drag => {
                if let Some(last) = self.last.replace(event.screen) {
                    cx.camera
                        .pan_by(event.screen.x - last.x, event.screen.y - last.y);
                }
            }
            PointerPhase::Release => self.last = None,
            PointerPhase::Hover => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Harness;

    #[test]
    fn dragging_moves_the_view_with_the_pointer() {
        let mut h = Harness::new();
        let mut tool = PanTool::default();
        let before = h
            .camera
            .screen_to_world(Point::new(10.0, 10.0), h.view_size);
        h.press(&mut tool, Point::new(10.0, 10.0));
        h.drag(&mut tool, Point::new(42.0, 10.0));
        h.release(&mut tool, Point::new(42.0, 10.0));
        // The point that was under (10, 10) is now under (42, 10).
        let after = h
            .camera
            .screen_to_world(Point::new(42.0, 10.0), h.view_size);
        assert!((after.x - before.x).abs() < 1e-9 && (after.y - before.y).abs() < 1e-9);
    }
}
