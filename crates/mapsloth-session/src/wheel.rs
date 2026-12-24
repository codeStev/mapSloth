//! The tool wheel (ADR-0105): a radial menu around the pointer with the
//! six tools used last, undo and redo, the current tool in the middle.
//! While it is open it gets the pointer instead of the tool; both UIs draw
//! it from [`ToolWheel`].

use mapsloth_domain::geometry::Point;
use mapsloth_plugin_api::{Handled, PointerPhase};

use crate::{Context, PointerInput, Session};

/// The tools it offers besides the current one.
const TOOLS: usize = 6;
/// The disc's radius, in logical pixels.
const RADIUS: f64 = 130.0;
/// How far from the middle its entries are.
const RING: f64 = 90.0;
/// Closer to the middle than this picks nothing.
const MIDDLE: f64 = 36.0;
/// Farther away than this closes it.
const FAR: f64 = 200.0;
/// Where the tools are, the one used last first, in degrees clockwise
/// from the top: near the top first.
const TOOL_ANGLES: [f64; TOOLS] = [0.0, 45.0, 315.0, 90.0, 270.0, 180.0];
const UNDO_ANGLE: f64 = 225.0;
const REDO_ANGLE: f64 = 135.0;
const UNDO_ICON: &str = "M9 14L4 9l5-5M4 9h11a5 5 0 0 1 0 10h-3";
const REDO_ICON: &str = "M15 14l5-5-5-5M20 9H9a5 5 0 0 0 0 10h3";

/// An entry of the wheel.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct WheelEntry {
    /// The command it runs, as the registry names it
    /// ([`Command::id`](crate::Command::id)).
    pub command: String,
    /// What it is called.
    pub label: String,
    /// Its icon as SVG path data (empty: none).
    pub icon: String,
    /// Its middle, in logical pixels of the map area.
    pub at: Point,
    /// Whether it can run now.
    pub enabled: bool,
    /// The pointer is on it.
    pub chosen: bool,
}

/// The open wheel.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ToolWheel {
    /// Its middle, in logical pixels of the map area.
    pub middle: Point,
    /// Its disc's radius, in logical pixels.
    pub radius: f64,
    /// The current tool's name, shown in the middle.
    pub tool: String,
    /// Its icon as SVG path data (empty: none).
    pub tool_icon: String,
    /// What can be picked.
    pub entries: Vec<WheelEntry>,
}

/// The wheel's state.
#[derive(Default)]
pub(crate) struct Wheel {
    /// Its middle while it is open.
    middle: Option<Point>,
    pointer: Point,
    /// The press that closed it isn't over: the tool gets none of it.
    pressed: bool,
}

/// `middle`, moved so the disc fits into a map area of `size`.
fn fitted(middle: Point, size: Point) -> Point {
    let fit = |at: f64, side: f64| {
        if side < 2.0 * RADIUS {
            side / 2.0
        } else {
            at.clamp(RADIUS, side - RADIUS)
        }
    };
    Point::new(fit(middle.x, size.x), fit(middle.y, size.y))
}

impl Session {
    /// The tool wheel, while it is open.
    pub fn tool_wheel(&self) -> Option<ToolWheel> {
        let middle = self.wheel.middle?;
        let tools = self.tools();
        let current = self.active_tool();
        let is_current = |id: &str| current.as_ref().is_some_and(|c| c.id == id);
        // Tools not used yet fill up the places left, in their order.
        let used = self.recent_tools();
        let rest = tools.iter().map(|t| t.id.as_str());
        let mut offered: Vec<&str> = Vec::new();
        for id in used.iter().map(String::as_str).chain(rest) {
            if !is_current(id) && !offered.contains(&id) && offered.len() < TOOLS {
                offered.push(id);
            }
        }
        let place = |angle: f64| {
            let (sin, cos) = angle.to_radians().sin_cos();
            Point::new(middle.x + RING * sin, middle.y - RING * cos)
        };
        let mut entries: Vec<WheelEntry> = offered
            .iter()
            .zip(TOOL_ANGLES)
            .filter_map(|(id, angle)| {
                let tool = tools.iter().find(|t| t.id == *id)?;
                Some(WheelEntry {
                    command: format!("tool:{id}"),
                    label: tool.name.clone(),
                    icon: tool.icon.clone(),
                    at: place(angle),
                    enabled: true,
                    chosen: false,
                })
            })
            .collect();
        let editor = self.document.editor();
        for (command, label, icon, angle, enabled) in [
            (
                "undo",
                "Undo",
                UNDO_ICON,
                UNDO_ANGLE,
                editor.undo_label().is_some(),
            ),
            (
                "redo",
                "Redo",
                REDO_ICON,
                REDO_ANGLE,
                editor.redo_label().is_some(),
            ),
        ] {
            entries.push(WheelEntry {
                command: command.into(),
                label: label.into(),
                icon: icon.into(),
                at: place(angle),
                enabled,
                chosen: false,
            });
        }
        // The entry in the pointer's direction: a flick is enough.
        let away = self.wheel.pointer.distance(middle);
        if (MIDDLE..=FAR).contains(&away) {
            let distance = |e: &WheelEntry| {
                let (dx, dy) = (
                    self.wheel.pointer.x - middle.x,
                    self.wheel.pointer.y - middle.y,
                );
                let on_ring = Point::new(middle.x + dx * RING / away, middle.y + dy * RING / away);
                on_ring.distance(e.at)
            };
            if let Some(e) = entries
                .iter_mut()
                .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            {
                e.chosen = e.enabled;
            }
        }
        Some(ToolWheel {
            middle,
            radius: RADIUS,
            tool: current.as_ref().map(|t| t.name.clone()).unwrap_or_default(),
            tool_icon: current.map(|t| t.icon).unwrap_or_default(),
            entries,
        })
    }

    /// Opens the wheel around `at`, or closes the open one.
    pub(crate) fn toggle_tool_wheel(&mut self, at: Point, cx: &mut Context) {
        if self.close_tool_wheel() == Handled::Yes {
            return;
        }
        self.settle(cx);
        let middle = fitted(at, cx.view_size);
        self.wheel = Wheel {
            middle: Some(middle),
            // Nothing is chosen before the pointer moves.
            pointer: middle,
            pressed: false,
        };
    }

    /// Closes the wheel without a change (`No`: it wasn't open).
    pub(crate) fn close_tool_wheel(&mut self) -> Handled {
        if self.wheel.middle.take().is_some() {
            Handled::Yes
        } else {
            Handled::No
        }
    }

    /// The pointer while the wheel is open: moves the choice, a press picks
    /// it. `No`: the wheel is closed, the tool gets the event.
    pub(crate) fn wheel_pointer(&mut self, input: &PointerInput, cx: &mut Context) -> Handled {
        if self.wheel.pressed {
            // A new press, or the pointer hovering again, is the tool's.
            match input.phase {
                PointerPhase::Drag => return Handled::Yes,
                PointerPhase::Release => {
                    self.wheel.pressed = false;
                    return Handled::Yes;
                }
                PointerPhase::Press | PointerPhase::Hover => self.wheel.pressed = false,
            }
        }
        let Some(middle) = self.wheel.middle else {
            return Handled::No;
        };
        self.wheel.pointer = input.screen;
        let away = input.screen.distance(middle) > FAR;
        if input.phase == PointerPhase::Press {
            let picked = self
                .tool_wheel()
                .and_then(|w| w.entries.into_iter().find(|e| e.chosen));
            self.close_tool_wheel();
            self.wheel.pressed = true;
            match picked.as_ref().map(|e| e.command.as_str()) {
                Some("undo") => self.history_step(false, cx),
                Some("redo") => self.history_step(true, cx),
                Some(command) => self.run_command(command, cx),
                None => {}
            }
        } else if away {
            self.close_tool_wheel();
        }
        Handled::Yes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_stays_on_the_map() {
        let size = Point::new(800.0, 600.0);
        assert_eq!(
            fitted(Point::new(5.0, 590.0), size),
            Point::new(RADIUS, 600.0 - RADIUS)
        );
        let inside = Point::new(400.0, 300.0);
        assert_eq!(fitted(inside, size), inside);
        assert_eq!(
            fitted(inside, Point::new(100.0, 90.0)),
            Point::new(50.0, 45.0),
            "too small a map: in its middle"
        );
    }
}
