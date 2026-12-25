//! What the active tool draws over the map, as path commands for the
//! window.

use std::fmt::Write;

use mapsloth_session::domain::geometry::Point;
use mapsloth_session::plugin_api::{Shape, Style, ToolView};

use crate::generated::OverlayPaths;

/// Path commands for `points` in screen coordinates.
fn line(view: &ToolView, points: &[Point], closed: bool, out: &mut String) {
    for (i, p) in points.iter().enumerate() {
        let q = view.to_screen(*p);
        let _ = write!(
            out,
            "{} {:.1} {:.1} ",
            if i == 0 { "M" } else { "L" },
            q.x,
            q.y
        );
    }
    if closed && points.len() > 2 {
        out.push_str("Z ");
    }
}

/// A circle of `r` screen pixels around screen point `c` (two arcs).
fn circle(c: Point, r: f64, out: &mut String) {
    let _ = write!(
        out,
        "M {:.1} {:.1} A {r:.1} {r:.1} 0 1 0 {:.1} {:.1} A {r:.1} {r:.1} 0 1 0 {:.1} {:.1} ",
        c.x - r,
        c.y,
        c.x + r,
        c.y,
        c.x - r,
        c.y
    );
}

/// The path commands collected for each look.
#[derive(Default)]
struct Paths {
    draft: String,
    next: String,
    dots: String,
    highlight: String,
    warning: String,
    notice: String,
    brush: String,
    brush_edge: String,
    selection: String,
    guides: String,
}

impl Paths {
    fn of(&mut self, style: Style) -> &mut String {
        match style {
            Style::Draft => &mut self.draft,
            Style::Next => &mut self.next,
            Style::Highlight => &mut self.highlight,
            Style::Warning => &mut self.warning,
            Style::Notice => &mut self.notice,
            Style::Brush => &mut self.brush,
            Style::BrushEdge => &mut self.brush_edge,
            Style::Selection => &mut self.selection,
        }
    }
}

impl From<Paths> for OverlayPaths {
    fn from(p: Paths) -> Self {
        Self {
            draft: p.draft.into(),
            next: p.next.into(),
            dots: p.dots.into(),
            highlight: p.highlight.into(),
            warning: p.warning.into(),
            notice: p.notice.into(),
            brush: p.brush.into(),
            brush_edge: p.brush_edge.into(),
            selection: p.selection.into(),
            guides: p.guides.into(),
        }
    }
}

/// What `shapes` draw on the screen, by look. Images, handles and labels
/// are shown by elements of their own.
pub fn overlay_paths(v: &ToolView, shapes: &[Shape]) -> OverlayPaths {
    let mut out = Paths::default();
    for shape in shapes {
        match shape {
            Shape::Line {
                points,
                closed,
                style,
            } => line(v, points, *closed, out.of(*style)),
            Shape::Dots { points, .. } => {
                for p in points {
                    circle(v.to_screen(*p), 4.0, &mut out.dots);
                }
            }
            Shape::Circle {
                center,
                radius,
                style,
            } => circle(v.to_screen(*center), radius * v.camera.zoom, out.of(*style)),
            Shape::Image { .. } | Shape::Handles { .. } | Shape::Label { .. } => {}
            Shape::Guide { vertical, at } => {
                let q = v.to_screen(Point::new(*at, *at));
                let (w, h) = (v.view_size.x, v.view_size.y);
                let _ = if *vertical {
                    write!(out.guides, "M {:.1} 0 L {:.1} {h:.1} ", q.x, q.x)
                } else {
                    write!(out.guides, "M 0 {:.1} L {w:.1} {:.1} ", q.y, q.y)
                };
            }
            Shape::Rect { rect, style } => line(
                v,
                &[
                    rect.min,
                    Point::new(rect.max.x, rect.min.y),
                    rect.max,
                    Point::new(rect.min.x, rect.max.y),
                ],
                true,
                out.of(*style),
            ),
        }
    }
    out.into()
}

#[cfg(test)]
mod tests {
    use mapsloth_session::app::{Camera, NoAssets, Selection, SnapSettings};
    use mapsloth_session::domain::{
        geometry::Rect,
        id::SceneId,
        scene::{Grid, Scene},
    };

    use super::*;

    /// A 200 × 100 px view, 10 px per cell, centred on (10, 5): world
    /// (x, y) is screen (10x, 10y).
    fn paths(shapes: &[Shape]) -> OverlayPaths {
        let scene = Scene::new(
            SceneId(1),
            "t",
            Grid::default(),
            Point::new(20.0, 10.0),
            vec![],
        );
        let selection = Selection::default();
        let view = ToolView {
            scene: &scene,
            selection: &selection,
            camera: Camera {
                center: Point::new(10.0, 5.0),
                zoom: 10.0,
            },
            view_size: Point::new(200.0, 100.0),
            snap: SnapSettings::default(),
            assets: &NoAssets,
            picked_asset: None,
            color: None,
            target_layer: None,
            finger: false,
            touch: false,
        };
        overlay_paths(&view, shapes)
    }

    #[test]
    fn lines_and_rects_become_screen_paths_on_their_style_layer() {
        let out = paths(&[
            Shape::Line {
                points: vec![Point::new(1.0, 1.0), Point::new(3.0, 1.0)],
                closed: true,
                style: Style::Draft,
            },
            Shape::Rect {
                rect: Rect {
                    min: Point::new(1.0, 2.0),
                    max: Point::new(2.0, 3.0),
                },
                style: Style::Warning,
            },
        ]);
        assert_eq!(
            out.draft, "M 10.0 10.0 L 30.0 10.0 ",
            "two points never close"
        );
        assert_eq!(
            out.warning,
            "M 10.0 20.0 L 20.0 20.0 L 20.0 30.0 L 10.0 30.0 Z "
        );
        let others = OverlayPaths {
            draft: Default::default(),
            warning: Default::default(),
            ..out
        };
        assert_eq!(others, OverlayPaths::default());
    }

    #[test]
    fn circles_scale_with_zoom_but_dots_do_not() {
        let out = paths(&[
            Shape::Circle {
                center: Point::new(5.0, 5.0),
                radius: 2.0,
                style: Style::Brush,
            },
            Shape::Dots {
                points: vec![Point::new(5.0, 5.0)],
                style: Style::Draft,
            },
        ]);
        assert_eq!(
            out.brush, "M 30.0 50.0 A 20.0 20.0 0 1 0 70.0 50.0 A 20.0 20.0 0 1 0 30.0 50.0 ",
            "2 cells at 10 px per cell"
        );
        assert_eq!(
            out.dots, "M 46.0 50.0 A 4.0 4.0 0 1 0 54.0 50.0 A 4.0 4.0 0 1 0 46.0 50.0 ",
            "dots are 4 px whatever the zoom, on their own layer"
        );
    }

    #[test]
    fn guides_span_the_whole_view() {
        let out = paths(&[
            Shape::Guide {
                vertical: true,
                at: 4.0,
            },
            Shape::Guide {
                vertical: false,
                at: 2.0,
            },
        ]);
        assert_eq!(out.guides, "M 40.0 0 L 40.0 100.0 M 0 20.0 L 200.0 20.0 ");
    }
}
