//! What the map shows of the session besides the art and the tool's
//! overlay (ADR-0098): the selected element's outline, a selected door's
//! end handles, the snap guides of a drag and Wall check's findings, as
//! overlay shapes both UIs draw alike (`Session::screen_overlay`).

use mapsloth_application::snap::Guide;
use mapsloth_domain::geometry::Point;
use mapsloth_plugin_api::{Shape, Style};

use crate::Session;

/// Points along a circle's arc from angle `a` to `b` (radians), for
/// outlines drawn as lines.
fn arc(center: Point, radius: f64, a: f64, b: f64) -> Vec<Point> {
    let steps = (((b - a).abs() / std::f64::consts::TAU) * 64.0)
        .ceil()
        .max(8.0) as usize;
    (0..=steps)
        .map(|i| {
            let t = a + (b - a) * i as f64 / steps as f64;
            Point::new(center.x + radius * t.cos(), center.y + radius * t.sin())
        })
        .collect()
}

/// A note's marker on the map: its key in a circle.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NoteMark {
    /// Where the note is, in grid units.
    pub at: Point,
    /// Its key ("1", "A").
    pub key: String,
    /// Whether it is selected.
    pub selected: bool,
}

impl Session {
    /// The markers of the current level's notes: with `editor_marks`, else
    /// while the Note tool works on them.
    pub fn note_marks(&self, editor_marks: bool) -> Vec<NoteMark> {
        let noting = self.active_tool().is_some_and(|t| t.id == "mapsloth.note");
        if !editor_marks && !noting {
            return Vec::new();
        }
        self.document
            .scene()
            .level_notes()
            .map(|n| NoteMark {
                at: n.position,
                key: n.key.clone(),
                selected: self.selection.note() == Some(n.id),
            })
            .collect()
    }

    /// The marks on the map in grid units, drawn under the tool's overlay;
    /// Wall check's findings when `wall_check` is on.
    pub fn map_marks(&self, wall_check: bool) -> Vec<Shape> {
        let mut out = Vec::new();
        let scene = self.document.scene();
        let selection = &self.selection;
        let line = |points: Vec<Point>, closed: bool| Shape::Line {
            points,
            closed,
            style: Style::Highlight,
        };
        if let Some(path) = selection.path().and_then(|id| scene.path(id)) {
            out.push(line(path.points.clone(), path.closed));
        } else if let Some(light) = selection.light().and_then(|id| scene.light(id)) {
            let (c, r) = (light.position, light.dim);
            if light.directional() {
                let half = light.angle.to_radians() / 2.0;
                let heading = light.heading();
                let mut points = vec![c];
                points.extend(arc(c, r, heading - half, heading + half));
                out.push(line(points, true));
            } else {
                out.push(Shape::Circle {
                    center: c,
                    radius: r,
                    style: Style::Highlight,
                });
            }
        } else if let Some(door) = selection.door().and_then(|id| scene.door(id))
            && let Some((a, b)) = scene.wall(door.wall).and_then(|w| door.endpoints(w))
        {
            out.push(line(vec![a, b], false));
            // Its ends are handles for resizing.
            out.push(Shape::Dots {
                points: vec![a, b],
                style: Style::Draft,
            });
        } else if let Some(wall) = selection.wall().and_then(|id| scene.wall(id)) {
            out.push(line(wall.points.clone(), false));
        } else if let Some(fill) = selection.fill().and_then(|id| scene.fill(id)) {
            out.push(line(fill.polygon.clone(), true));
        }
        for guide in self.guides() {
            out.push(match *guide {
                Guide::Vertical(x) => Shape::Guide {
                    vertical: true,
                    at: x,
                },
                Guide::Horizontal(y) => Shape::Guide {
                    vertical: false,
                    at: y,
                },
            });
        }
        if wall_check {
            let issues = self.wall_issues();
            for (a, b) in issues.overlaps {
                out.push(Shape::Line {
                    points: vec![a, b],
                    closed: false,
                    style: Style::Warning,
                });
            }
            for door in issues.narrow {
                out.push(Shape::Line {
                    points: vec![door.from, door.to],
                    closed: false,
                    style: Style::Notice,
                });
                out.push(Shape::Label {
                    at: door.mid,
                    text: door.label,
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arc_runs_from_its_start_to_its_end() {
        let points = arc(Point::new(0.0, 0.0), 2.0, 0.0, std::f64::consts::FRAC_PI_2);
        assert!(points.first().unwrap().distance(Point::new(2.0, 0.0)) < 1e-9);
        assert!(points.last().unwrap().distance(Point::new(0.0, 2.0)) < 1e-9);
    }
}
