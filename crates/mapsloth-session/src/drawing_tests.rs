//! What a frame hands to the renderer.

use std::ffi::{CStr, c_void};

use mapsloth_application::ports::{Marks, NoAssets, Viewport, ViewportError, ViewportFrame};
use mapsloth_domain::{color::Color, geometry::Point};

use crate::{FrameInputs, tests::Fixture};

/// Notes where the vision preview looks from.
#[derive(Default)]
struct Seen(Option<Point>);

impl Viewport for Seen {
    fn init(&mut self, _: &dyn Fn(&CStr) -> *const c_void) -> Result<(), ViewportError> {
        Ok(())
    }

    fn render(&mut self, frame: &ViewportFrame) -> bool {
        self.0 = frame.vision_from;
        false
    }

    fn release(&mut self) {}
}

#[test]
fn the_vision_preview_looks_from_where_the_ui_says() {
    let mut f = Fixture::new();
    let mut seen = Seen::default();
    let at = Point::new(7.0, 3.5);
    let inputs = FrameInputs {
        rect_px: [0, 0, 800, 600],
        view_size: Point::new(800.0, 600.0),
        light_preview: false,
        marks: Marks {
            walls: true,
            lights: true,
        },
        vision_from: Some(at),
        levels_below: false,
        backdrop: Color::rgb(0, 0, 0),
    };
    f.session.draw(&mut seen, inputs, &NoAssets);
    assert_eq!(seen.0, Some(at), "grid units, as they are");
}
