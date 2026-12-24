//! The Path tool: draw a road or trail point by point or as a freehand
//! stroke with the texture in the tool's slot (ADR-0030, ADR-0068); clicks
//! and strokes from a path's end continue it, ending on one connects to it,
//! ending on the line's own start closes a loop; the selected
//! path's texture and width can be changed below the settings for new paths.

use mapsloth_application::{limits, paths, selection::Element, snap};
use mapsloth_domain::{
    command::CommandError,
    geometry::Point,
    id::{LayerId, PathId},
    path::Path,
    scene::ContentHash,
};
use mapsloth_plugin_api::{
    AssetItem, Click, Cursor, Drops, Handled, Modifiers, Panel, PanelEvent, PointerEvent,
    PointerPhase, Shape, Style, Tool, ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::{
    brush,
    layer_menu::{self, ChosenLayer},
    unit,
};

/// Widths of the former width menu, in grid cells (older settings).
const OLD_WIDTHS: [f64; 6] = [0.5, 1.0, 1.5, 2.0, 3.0, 4.0];
/// Range of the width slider, in grid cells.
const WIDTH: (f64, f64) = (0.25, 6.0);
/// The widest path that may be typed, in grid cells.
const WIDTH_LIMIT: f64 = limits::MAX_PATH_WIDTH;
/// How close (logical pixels) a click must be to the last point to finish,
/// or to an end of the selected path to continue it.
const REACH: f64 = 10.0;
/// A freehand stroke records the pointer every this many grid units.
const STROKE_SPACING: f64 = 0.05;

/// An end of a path: where it can be continued or connected to.
#[derive(Debug, Clone, Copy, PartialEq)]
struct End {
    path: PathId,
    /// Its first point (else its last).
    at_start: bool,
    point: Point,
}

/// Where a line being drawn ends on purpose.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Join {
    /// At a path's end: joined to that path.
    End(End),
    /// At the line's own first point: a loop.
    Own,
}

/// What paths must share to become one.
#[derive(Debug, Clone, PartialEq)]
struct Look {
    texture: ContentHash,
    width: f64,
    layer: Option<LayerId>,
}

impl Look {
    fn of(path: &Path) -> Self {
        Self {
            texture: path.texture.clone(),
            width: path.width,
            layer: path.layer,
        }
    }
}

/// Draws paths.
#[derive(Debug)]
pub struct PathTool {
    /// Points drawn so far (while continuing a path: from its end on).
    draft: Vec<Point>,
    /// The path end the draft continues.
    continued: Option<End>,
    /// The texture in the slot (the picked asset while empty).
    texture: Option<ContentHash>,
    /// Width of new paths in grid cells.
    width: f64,
    /// The layer new paths go on.
    layer: ChosenLayer,
    /// The width slider is moving the selected path (an open transaction).
    widening: bool,
    click: Option<Click>,
    /// Where the pointer went since the press (a freehand stroke once dragged).
    stroke: Vec<Point>,
    cursor: Option<Point>,
}

impl Default for PathTool {
    fn default() -> Self {
        Self {
            draft: Vec::new(),
            continued: None,
            texture: None,
            width: 1.5,
            layer: ChosenLayer::default(),
            widening: false,
            click: None,
            stroke: Vec::new(),
            cursor: None,
        }
    }
}

/// `world` snapped like polygon points (Ctrl: snapping on/off).
fn point(view: &ToolView, world: Point, modifiers: Modifiers) -> Point {
    snap::snap_point_on(view.scene.grid.kind, world, view.snap(modifiers).mode)
}

/// The ends of the level's open paths that can be edited.
fn ends(view: &ToolView) -> Vec<End> {
    let mut out = Vec::new();
    let open = view
        .scene
        .paths
        .iter()
        .filter(|p| !p.closed && view.scene.is_editable(p.layer));
    for p in open {
        if let (Some(&first), Some(&last)) = (p.points.first(), p.points.last())
            && p.points.len() >= 2
        {
            out.push(End {
                path: p.id,
                at_start: true,
                point: first,
            });
            out.push(End {
                path: p.id,
                at_start: false,
                point: last,
            });
        }
    }
    out
}

/// The path end nearest to `screen` within reach, if any (the selected
/// path's first when ends lie on top of each other).
fn end_near(view: &ToolView, screen: Point, skip: Option<End>) -> Option<End> {
    let selected = view.selection.path();
    ends(view)
        .into_iter()
        .filter(|e| skip.is_none_or(|s| (s.path, s.at_start) != (e.path, e.at_start)))
        .map(|e| (e, view.to_screen(e.point).distance(screen)))
        .filter(|&(_, d)| d <= view.pixels(REACH))
        .min_by(|a, b| {
            let rank = |(e, d): &(End, f64)| (Some(e.path) != selected, (d * 1e3).round() as i64);
            rank(a).cmp(&rank(b))
        })
        .map(|(e, _)| e)
}

/// `points` with the end `at_start` last (reversed if it is the first).
fn ending_at(points: &[Point], at_start: bool) -> Vec<Point> {
    let mut out = points.to_vec();
    if at_start {
        out.reverse();
    }
    out
}

impl PathTool {
    /// Starts continuing a path if `screen` is at one of its ends (nothing
    /// drawn yet); returns that end.
    fn start_continuing(&mut self, cx: &mut ToolContext, screen: Point) -> Option<Point> {
        if !self.draft.is_empty() {
            return None;
        }
        let end = end_near(&cx.view(), screen, None)?;
        cx.selection.set_path(Some(end.path));
        self.continued = Some(end);
        self.draft = vec![end.point];
        Some(end.point)
    }

    /// Where a point at `screen` would join the line being drawn: a path's
    /// end (not the one it continues), or its own first point for a loop.
    fn join_at(&self, view: &ToolView, screen: Point) -> Option<Join> {
        let first = *self.draft.first()?;
        let own = match self.continued {
            None => {
                self.draft.len() >= 3
                    && view.to_screen(first).distance(screen) <= view.pixels(REACH)
            }
            Some(_) => false,
        };
        if own {
            return Some(Join::Own);
        }
        end_near(view, screen, self.continued).map(Join::End)
    }

    /// The look of the line being drawn: the continued path's, else the
    /// one for new paths.
    fn look_of(&self, cx: &ToolContext, continued: Option<End>) -> Option<Look> {
        match continued {
            Some(end) => cx.editor.scene().path(end.path).map(|p| Look {
                texture: p.texture.clone(),
                width: p.width,
                layer: p.layer,
            }),
            None => self
                .texture
                .clone()
                .or_else(|| cx.picked_asset.cloned())
                .map(|texture| Look {
                    texture,
                    width: self.width,
                    layer: self.layer.of(cx.editor.scene()),
                }),
        }
    }

    /// Ends the line being drawn: a new path, or added to the path it
    /// continues; `join` connects it to a path's end (one path if both look
    /// the same, else they only meet there) or closes it into a loop. One
    /// undo step.
    fn finish_at(&mut self, cx: &mut ToolContext, join: Option<Join>) {
        let draft = std::mem::take(&mut self.draft);
        let continued = self.continued.take();
        let Some(look) = self.look_of(cx, continued) else {
            cx.say(if continued.is_some() {
                "The path being continued is gone"
            } else {
                cx.view().says(
                    "Put a texture into the Path tool's slot first (click or drop an asset)",
                    "Put a texture into the Path tool's slot first (tap an asset in the Library)",
                )
            });
            return;
        };
        let scene = cx.editor.scene();
        // In drawing order: the continued path up to its end, then the draft.
        let mut points = match continued.and_then(|e| scene.path(e.path).map(|p| (e, p))) {
            Some((e, p)) => {
                let mut all = ending_at(&p.points, e.at_start);
                all.extend(draft.iter().skip(1));
                all
            }
            None => draft.clone(),
        };
        let mut closed = false;
        let mut merged = None;
        match join {
            Some(Join::Own) => closed = true,
            Some(Join::End(end)) if continued.is_some_and(|c| c.path == end.path) => {
                // The continued path's other end: a loop (the end point is
                // its first point already).
                points.pop();
                closed = true;
            }
            Some(Join::End(end)) => {
                if let Some(p) = scene.path(end.path)
                    && look == Look::of(p)
                {
                    // Then the other path from that end on.
                    let mut rest = ending_at(&p.points, end.at_start);
                    rest.reverse();
                    points.extend(rest.into_iter().skip(1));
                    merged = Some(end.path);
                }
            }
            None => {}
        }
        let added = draft.len().saturating_sub(usize::from(continued.is_some()));
        if continued.is_some() && added == 0 && !closed && merged.is_none() {
            cx.say("Nothing added to the path");
            return;
        }
        if points.len() < 2 {
            cx.say("A path needs at least two points");
            return;
        }
        // A path continued from its first point keeps its direction.
        if continued.is_some_and(|c| c.at_start) {
            points.reverse();
        }
        cx.editor.begin_transaction("draw path");
        let result = (|| {
            let id = match continued {
                Some(c) => {
                    paths::edit_path(cx.editor, c.path, |p| {
                        p.points = points;
                        p.closed = closed;
                    })?;
                    c.path
                }
                None => {
                    let id = paths::add_path(
                        cx.editor,
                        cx.ids,
                        points,
                        look.width,
                        look.texture,
                        look.layer,
                    )?;
                    if closed {
                        paths::edit_path(cx.editor, id, |p| p.closed = true)?;
                    }
                    id
                }
            };
            if let Some(other) = merged {
                paths::remove_path(cx.editor, other)?;
            }
            Ok::<_, CommandError>(id)
        })();
        let message = match result {
            Ok(id) => {
                cx.editor.commit_transaction();
                cx.selection.set_path(Some(id));
                match (closed, merged, join, continued) {
                    (true, ..) => "Path closed into a loop",
                    (_, Some(_), ..) => "Paths joined into one",
                    (_, None, Some(Join::End(_)), _) => {
                        "Path ends at the other path (a different texture, width or layer: they stay two paths)"
                    }
                    (.., Some(_)) => "Path continued",
                    _ => "Path added",
                }
                .to_string()
            }
            Err(e) => {
                let _ = cx.editor.rollback_transaction();
                format!("Could not draw the path: {e}")
            }
        };
        cx.say(message);
    }

    /// Turns the points drawn so far into a path, or adds them to the path
    /// being continued.
    fn finish(&mut self, cx: &mut ToolContext) {
        self.finish_at(cx, None);
    }

    /// A click: adds a point; the last point again finishes; on a path's end
    /// it connects there (or, nothing drawn yet, continues that path); on
    /// the line's own first point it closes a loop.
    fn click(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        if self.start_continuing(cx, event.screen).is_some() {
            cx.say(cx.view().says("Continuing the path – click points or draw on; click the last point again or press Enter to finish, or end on a path's end to connect; Esc cancels", "Continuing the path – tap points or draw on; tap the last point again or Done to finish, or end on a path's end to connect; Cancel stops"));
            return;
        }
        if let Some(&last) = self.draft.last()
            && (self.draft.len() >= 2 || self.continued.is_some())
        {
            let view = cx.view();
            if view.to_screen(last).distance(event.screen) <= view.pixels(REACH) {
                self.finish(cx);
                return;
            }
        }
        if let Some(join) = self.join_at(&cx.view(), event.screen) {
            if let Join::End(end) = join {
                self.draft.push(end.point);
            }
            self.finish_at(cx, Some(join));
            return;
        }
        self.draft
            .push(point(&cx.view(), event.world, event.modifiers));
        let n = self.draft.len();
        cx.say(if cx.touch {
            format!("{n} points – tap the last point again or Done to finish, or end on a path's end to connect; Undo point takes a point back, Cancel stops")
        } else {
            format!("{n} points – click the last point again or press Enter to finish, or end on a path's end to connect; Backspace takes a point back, Esc cancels")
        });
    }

    /// A freehand stroke ended: its shape in a few points becomes the path
    /// (or is added to the path it started on), or continues the points
    /// clicked so far; ending on a path's end connects there.
    fn stroke_done(&mut self, cx: &mut ToolContext) {
        let mut stroke = std::mem::take(&mut self.stroke);
        if let Some(first) = stroke.first_mut()
            && let Some(end) = self.start_continuing(cx, cx.view().to_screen(*first))
        {
            *first = end;
            self.draft.clear();
        }
        let mut points = paths::simplify(&stroke, paths::STROKE_TOLERANCE);
        let fresh = self.draft.is_empty();
        if let (Some(last), Some(first)) = (self.draft.last(), points.first())
            && last.distance(*first) < STROKE_SPACING
        {
            points.remove(0);
        }
        self.draft.extend(points);
        let join = self
            .draft
            .last()
            .map(|&p| cx.view().to_screen(p))
            .and_then(|q| self.join_at(&cx.view(), q));
        if let Some(join) = join {
            if let (Join::End(end), Some(last)) = (join, self.draft.last_mut()) {
                *last = end.point;
            }
            self.finish_at(cx, Some(join));
            return;
        }
        if fresh {
            self.finish(cx);
            return;
        }
        let n = self.draft.len();
        cx.say(if cx.touch {
            format!("{n} points – go on tapping or drawing; tap the last point again or Done to finish")
        } else {
            format!("{n} points – go on clicking or drawing; click the last point again or press Enter to finish")
        });
    }

    fn set_texture(&mut self, cx: &mut ToolContext, asset: ContentHash) {
        self.texture = Some(asset);
        cx.say(cx.view().says(
            "New paths use this texture – click points or draw on the map",
            "New paths use this texture – tap points or draw on the map",
        ));
    }

    fn set_selected_texture(cx: &mut ToolContext, asset: ContentHash) {
        let Some(id) = cx.selection.path() else {
            return;
        };
        let result = paths::edit_path(cx.editor, id, |p| p.texture = asset);
        cx.say(match result {
            Ok(()) => "The selected path uses this texture".to_string(),
            Err(e) => format!("Could not change the path: {e}"),
        });
    }

    /// The selected path's width moved (one undo step per drag).
    fn set_selected_width(&mut self, cx: &mut ToolContext, value: f64) {
        let Some(id) = cx.selection.path() else {
            return;
        };
        if !self.widening {
            cx.editor.begin_transaction("change path width");
            self.widening = true;
        }
        let width = value.clamp(WIDTH.0, WIDTH_LIMIT);
        if let Err(e) = paths::edit_path(cx.editor, id, |p| p.width = width) {
            cx.say(format!("Could not change the path: {e}"));
        }
    }

    fn finish_width(&mut self, cx: &mut ToolContext) {
        if std::mem::take(&mut self.widening) {
            cx.editor.commit_transaction();
        }
    }
}

/// The width widget for `width` cells.
fn width_widget(view: &ToolView, id: &str, width: f64) -> Widget {
    Widget::Number {
        id: id.into(),
        label: "Width".into(),
        min: WIDTH.0,
        max: WIDTH.1,
        limit: WIDTH_LIMIT,
        value: width,
        scale: view.scene.grid.cell_size,
        unit: format!("{} · {width:.2} cells", unit(view.scene)),
    }
}

/// The texture slot widget showing `texture`.
fn texture_slot(id: &str, texture: Option<ContentHash>, touch: bool) -> Widget {
    Widget::Assets {
        id: id.into(),
        items: vec![AssetItem {
            asset: texture,
            caption: "Texture".into(),
            empty: if touch {
                "Empty – tap a texture in the Library".into()
            } else {
                "Empty – drop or click a texture".into()
            },
            selected: false,
            color: None,
            adds: false,
        }],
        empty: String::new(),
        removable: false,
        drops: Drops::Items,
    }
}

impl Tool for PathTool {
    fn drafting(&self) -> bool {
        !self.draft.is_empty()
    }

    fn id(&self) -> &str {
        "mapsloth.path"
    }

    fn name(&self) -> &str {
        "Path"
    }

    fn shortcut(&self) -> Option<char> {
        Some('0')
    }

    fn group(&self) -> &str {
        "ground"
    }

    fn asset_category(&self) -> &str {
        "paths"
    }

    fn icon(&self) -> &str {
        "M4 21c2-6 6-6 8-9s2-6 8-9"
    }

    fn hint(&self) -> &str {
        "Click points of a road with the texture in the slot, or drag to draw it freehand; click the last point again or press Enter to finish, Backspace takes a point back, Esc cancels (Ctrl: snapping on/off for clicked points). Path ends are dots: click or drag from one to continue that path, end on one to connect (same texture, width and layer: one path), end on the line's own start for a loop. In the Select tool, drag a selected path's points."
    }
    fn touch_hint(&self) -> &str {
        "Tap points of a road with the texture in the slot, or drag to draw it freehand; tap the last point again or Done to finish, Undo point takes a point back, Cancel stops. Path ends are dots: tap or drag from one to continue that path, end on one to connect (same texture, width and layer: one path), end on the line's own start for a loop. In the Select tool, drag a selected path's points."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn inspects(&self, element: Element) -> bool {
        matches!(element, Element::Path(_))
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        self.finish_width(cx);
        self.draft.clear();
        self.continued = None;
        self.click = None;
        self.stroke.clear();
        self.cursor = None;
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        match key {
            ToolKey::Enter if !self.draft.is_empty() => {
                self.finish(cx);
                Handled::Yes
            }
            ToolKey::Escape if !self.draft.is_empty() => {
                self.draft.clear();
                self.continued = None;
                cx.say("Path cancelled");
                Handled::Yes
            }
            ToolKey::Delete if !self.draft.is_empty() => {
                self.draft.pop();
                if self.draft.is_empty() {
                    self.continued = None;
                }
                cx.say(match self.draft.len() {
                    0 => "Path cancelled".to_string(),
                    n => format!("Took a point back – {n} left"),
                });
                Handled::Yes
            }
            _ => Handled::No,
        }
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        self.cursor = Some(event.world);
        match event.phase {
            PointerPhase::Press => {
                self.click = Some(Click::press(event.screen));
                self.stroke = vec![event.world];
            }
            PointerPhase::Drag => {
                if let Some(click) = &mut self.click {
                    click.moved(event.screen);
                    if self
                        .stroke
                        .last()
                        .is_none_or(|p| p.distance(event.world) >= STROKE_SPACING)
                    {
                        self.stroke.push(event.world);
                    }
                }
            }
            PointerPhase::Release => match self.click.take() {
                Some(click) if click.dragged() => {
                    self.stroke.push(event.world);
                    self.stroke_done(cx);
                }
                Some(_) => {
                    self.stroke.clear();
                    self.click(cx, event);
                }
                None => {}
            },
            PointerPhase::Hover => {}
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        // Path ends: where clicks and strokes continue or connect paths.
        let points: Vec<Point> = ends(view).iter().map(|e| e.point).collect();
        let mut shapes = Vec::new();
        if !points.is_empty() {
            shapes.push(Shape::Dots {
                points,
                style: Style::Highlight,
            });
        }
        if self.click.as_ref().is_some_and(Click::dragged) {
            let mut line = self.draft.clone();
            line.extend(&self.stroke);
            shapes.push(Shape::Line {
                points: line,
                closed: false,
                style: Style::Draft,
            });
            return shapes;
        }
        if self.draft.is_empty() {
            return shapes;
        }
        shapes.extend([
            Shape::Line {
                points: self.draft.clone(),
                closed: false,
                style: Style::Draft,
            },
            Shape::Dots {
                points: self.draft.clone(),
                style: Style::Draft,
            },
        ]);
        if let (Some(last), Some(cursor)) = (self.draft.last(), self.cursor) {
            // To the point a click would connect to, else the snapped one.
            let next = match self.join_at(view, view.to_screen(cursor)) {
                Some(Join::End(end)) => end.point,
                Some(Join::Own) => self.draft[0],
                None => point(view, cursor, Modifiers::default()),
            };
            shapes.push(Shape::Line {
                points: vec![*last, next],
                closed: false,
                style: Style::Next,
            });
        }
        shapes
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let widgets = vec![
            Widget::Caption("New paths".into()),
            texture_slot("texture", self.texture.clone(), view.touch),
            Widget::Hint(
                view.says(
                    "Click an asset while the Path tool is on, or drop one here.",
                    "Tap an asset in the Library while the Path tool is on.",
                )
                .into(),
            ),
            Widget::Button {
                id: "use".into(),
                label: "Use picked asset".into(),
                enabled: view.picked_asset.is_some(),
            },
            width_widget(view, "width", self.width),
            Widget::Hint("Layer:".into()),
            layer_menu::menu("layer", view.scene, self.layer.of(view.scene)),
        ];
        let mut panel = Panel::new(widgets);
        if let Some(path) = view.selection.path().and_then(|id| view.scene.path(id)) {
            panel.select([
                Widget::Caption("Selected path".into()),
                texture_slot("sel-texture", Some(path.texture.clone()), view.touch),
                Widget::Button {
                    id: "sel-use".into(),
                    label: "Use picked asset".into(),
                    enabled: view.picked_asset.is_some(),
                },
                width_widget(view, "sel-width", path.width),
                Widget::Hint("Its layer:".into()),
                layer_menu::menu("sel-layer", view.scene, path.layer),
            ]);
        }
        panel
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Drop { id, asset, .. } if id == "texture" => {
                self.set_texture(cx, asset.clone());
            }
            PanelEvent::Drop { id, asset, .. } if id == "sel-texture" => {
                Self::set_selected_texture(cx, asset.clone());
            }
            PanelEvent::Button { id } if id == "use" || id == "sel-use" => {
                match cx.picked_asset.cloned() {
                    Some(asset) if id == "use" => self.set_texture(cx, asset),
                    Some(asset) => Self::set_selected_texture(cx, asset),
                    None => cx.say("Pick an asset in the library first"),
                }
            }
            PanelEvent::Slider { id, value } if id == "width" => {
                self.width = value.clamp(WIDTH.0, WIDTH_LIMIT);
            }
            PanelEvent::Slider { id, value } if id == "sel-width" => {
                self.set_selected_width(cx, *value);
            }
            PanelEvent::Menu { id, index } if id == "layer" => {
                let layer = layer_menu::picked(cx.scene(), *index);
                self.layer.choose(cx.scene(), layer);
                cx.say("New paths go there");
            }
            PanelEvent::Menu { id, index } if id == "sel-layer" => {
                let layer = layer_menu::picked(cx.scene(), *index);
                let Some(path) = cx.selection.path() else {
                    return;
                };
                let result = paths::edit_path(cx.editor, path, |p| p.layer = layer);
                cx.say(match result {
                    Ok(()) => "Moved the path there".to_string(),
                    Err(e) => format!("Could not move the path: {e}"),
                });
            }
            PanelEvent::SliderDone { id } if id == "sel-width" => self.finish_width(cx),
            _ => {}
        }
    }

    fn asset_picked(&mut self, cx: &mut ToolContext, asset: &ContentHash) -> Handled {
        self.set_texture(cx, asset.clone());
        Handled::Yes
    }

    fn settings(&self) -> ToolSettings {
        [("width-value".to_string(), self.width.to_string())].into()
    }

    fn restore(&mut self, settings: &ToolSettings) {
        let value = settings
            .get("width-value")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .or_else(|| brush::option(&OLD_WIDTHS, settings, "width").map(|i| OLD_WIDTHS[i]));
        if let Some(v) = value {
            self.width = v.clamp(WIDTH.0, WIDTH_LIMIT);
        }
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::command::SetLayerCommand;

    use super::*;
    use crate::testing::Harness;

    fn road() -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", "e".repeat(64))).unwrap()
    }

    #[test]
    fn clicked_points_become_a_path_with_the_slots_texture() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        h.panel_event(
            &mut tool,
            PanelEvent::Drop {
                id: "texture".into(),
                index: Some(0),
                asset: road(),
            },
        );
        h.click(&mut tool, 2.0, 2.0);
        h.click(&mut tool, 9.0, 2.0);
        h.click(&mut tool, 9.0, 2.0);
        let path = h.scene().paths.first().expect("a path");
        assert_eq!(path.texture, road());
        assert_eq!(path.points.len(), 2);
        assert_eq!(path.width, 1.5);
        assert_eq!(h.selection.path(), Some(path.id));
    }

    #[test]
    fn a_freehand_stroke_becomes_a_path_through_few_points() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        tool.asset_picked(&mut h.cx(), &road());
        // Right along y = 3, then down: an L drawn by hand.
        let mut trail: Vec<(f64, f64)> = (0..=40).map(|i| (2.0 + i as f64 * 0.2, 3.0)).collect();
        trail.extend((1..=20).map(|i| (10.0, 3.0 + i as f64 * 0.2)));
        let start = h.at(trail[0].0, trail[0].1);
        h.press(&mut tool, start);
        for &(x, y) in &trail[1..] {
            let p = h.at(x, y);
            h.drag(&mut tool, p);
        }
        assert!(
            matches!(tool.overlay(&h.view()).as_slice(), [Shape::Line { points, .. }] if points.len() > 20),
            "the stroke shows while drawing"
        );
        let end = h.at(10.0, 7.0);
        h.release(&mut tool, end);
        let path = h.scene().paths.first().expect("a path");
        assert!(path.points.len() <= 4, "{:?}", path.points);
        assert_eq!(path.points[0], Point::new(2.0, 3.0));
        assert_eq!(path.points.last(), Some(&Point::new(10.0, 7.0)));
        assert!(h.editor.undo().unwrap());
        assert!(h.scene().paths.is_empty(), "one undo step");
    }

    #[test]
    fn a_stroke_continues_clicked_points() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        tool.asset_picked(&mut h.cx(), &road());
        h.click(&mut tool, 2.0, 2.0);
        h.drag_from(&mut tool, (6.0, 2.0), (6.0, 8.0));
        assert!(h.scene().paths.is_empty(), "still drawing");
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Enter), Handled::Yes);
        assert_eq!(
            h.scene().paths[0].points,
            [
                Point::new(2.0, 2.0),
                Point::new(6.0, 2.0),
                Point::new(6.0, 8.0)
            ]
        );
    }

    /// A path from (2, 2) to (6, 2), selected.
    fn short_road(h: &mut Harness, tool: &mut PathTool) -> PathId {
        tool.asset_picked(&mut h.cx(), &road());
        for (x, y) in [(2.0, 2.0), (6.0, 2.0), (6.0, 2.0)] {
            h.click(tool, x, y);
        }
        h.selection.path().expect("selected")
    }

    #[test]
    fn clicks_from_an_end_of_the_selected_path_continue_it() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        let id = short_road(&mut h, &mut tool);
        assert!(
            matches!(h.overlay(&tool).as_slice(), [Shape::Dots { points, .. }] if points.len() == 2),
            "its ends are shown"
        );
        for (x, y) in [(6.0, 2.0), (9.0, 2.0), (9.0, 5.0), (9.0, 5.0)] {
            h.click(&mut tool, x, y);
        }
        assert_eq!(h.scene().paths.len(), 1, "no new path");
        assert_eq!(
            h.scene().path(id).unwrap().points,
            [(2.0, 2.0), (6.0, 2.0), (9.0, 2.0), (9.0, 5.0)].map(|(x, y)| Point::new(x, y))
        );
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().path(id).unwrap().points.len(), 2, "one undo step");
    }

    #[test]
    fn a_stroke_from_the_first_point_continues_the_path_backwards() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        let id = short_road(&mut h, &mut tool);
        h.drag_from(&mut tool, (2.0, 2.0), (2.0, 7.0));
        assert_eq!(h.scene().paths.len(), 1, "no new path");
        assert_eq!(
            h.scene().path(id).unwrap().points,
            [(2.0, 7.0), (2.0, 2.0), (6.0, 2.0)].map(|(x, y)| Point::new(x, y))
        );
    }

    #[test]
    fn clicks_away_from_the_ends_start_a_new_path() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        short_road(&mut h, &mut tool);
        for (x, y) in [(4.0, 4.0), (4.0, 8.0), (4.0, 8.0)] {
            h.click(&mut tool, x, y);
        }
        assert_eq!(h.scene().paths.len(), 2);
    }

    fn pts(list: &[(f64, f64)]) -> Vec<Point> {
        list.iter().map(|&(x, y)| Point::new(x, y)).collect()
    }

    #[test]
    fn a_path_drawn_onto_another_ones_end_joins_it_into_one() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        let first = short_road(&mut h, &mut tool);
        h.selection.set_path(None);
        // A new path from (6, 8) up to the first one's start.
        for (x, y) in [(6.0, 8.0), (2.0, 8.0), (2.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        let [path] = h.scene().paths.as_slice() else {
            panic!("one path: {:?}", h.scene().paths);
        };
        assert_eq!(
            path.points,
            pts(&[(6.0, 8.0), (2.0, 8.0), (2.0, 2.0), (6.0, 2.0)])
        );
        assert_ne!(path.id, first);
        assert_eq!(h.selection.path(), Some(path.id));
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().paths.len(), 1, "one undo step");
        assert_eq!(h.scene().paths[0].id, first);
    }

    #[test]
    fn paths_that_look_different_only_meet() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        let first = short_road(&mut h, &mut tool);
        h.selection.set_path(None);
        tool.width = 3.0;
        for (x, y) in [(6.0, 8.0), (6.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        assert_eq!(h.scene().paths.len(), 2);
        assert_eq!(h.scene().path(first).unwrap().points.len(), 2, "unchanged");
        let new = h.selection.path().unwrap();
        assert_eq!(
            h.scene().path(new).unwrap().points,
            pts(&[(6.0, 8.0), (6.0, 2.0)])
        );
    }

    #[test]
    fn paths_go_on_the_chosen_layer_and_join_only_there() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        let ground = short_road(&mut h, &mut tool);
        assert_eq!(h.scene().path(ground).unwrap().layer, None);
        h.selection.set_path(None);
        // The menu: the ground, then the layers, top (Objects) first.
        let menu = |id: &str, index| PanelEvent::Menu {
            id: id.into(),
            index,
        };
        h.panel_event(&mut tool, menu("layer", 1));
        for (x, y) in [(6.0, 8.0), (6.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        assert_eq!(h.scene().paths.len(), 2, "another layer: not joined");
        let upper = h.selection.path().unwrap();
        assert_eq!(h.scene().path(upper).unwrap().layer, Some(LayerId(1)));
        h.panel_event(&mut tool, menu("sel-layer", 0));
        assert_eq!(h.scene().path(upper).unwrap().layer, None, "moved down");
        assert!(h.editor.undo().unwrap());
        // On a locked layer its ends can't be continued.
        assert_eq!(ends(&h.cx().view()).len(), 4);
        let mut layer = h.scene().layer(LayerId(1)).unwrap().clone();
        layer.locked = true;
        h.editor.execute(&SetLayerCommand { layer }).unwrap();
        assert_eq!(ends(&h.cx().view()).len(), 2);
        assert_eq!(
            paths::path_at(h.scene(), Point::new(6.0, 6.0), 0.0),
            None,
            "nor picked"
        );
    }

    #[test]
    fn continuing_a_path_to_its_other_end_closes_it() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        let id = short_road(&mut h, &mut tool);
        h.selection.set_path(None);
        // From its last point round to its first; it needn't be selected.
        for (x, y) in [(6.0, 2.0), (6.0, 6.0), (2.0, 6.0), (2.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        let path = h.scene().path(id).unwrap();
        assert!(path.closed);
        assert_eq!(
            path.points,
            pts(&[(2.0, 2.0), (6.0, 2.0), (6.0, 6.0), (2.0, 6.0)])
        );
        assert!(
            h.overlay(&tool).is_empty(),
            "a loop has no ends to connect to"
        );
    }

    #[test]
    fn a_new_path_ending_on_its_own_start_is_a_loop() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        tool.asset_picked(&mut h.cx(), &road());
        for (x, y) in [(2.0, 2.0), (8.0, 2.0), (8.0, 8.0), (2.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        let path = &h.scene().paths[0];
        assert!(path.closed);
        assert_eq!(path.points.len(), 3);
    }

    #[test]
    fn a_stroke_ending_at_a_path_end_connects_exactly() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        short_road(&mut h, &mut tool);
        h.selection.set_path(None);
        // Ends a little off (6.05, 2.05): within reach of (6, 2).
        h.drag_from(&mut tool, (6.0, 9.0), (6.05, 2.05));
        let [path] = h.scene().paths.as_slice() else {
            panic!("joined: {:?}", h.scene().paths);
        };
        assert_eq!(path.points, pts(&[(6.0, 9.0), (6.0, 2.0), (2.0, 2.0)]));
    }

    #[test]
    fn a_picked_asset_goes_into_the_slot() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        assert_eq!(tool.asset_picked(&mut h.cx(), &road()), Handled::Yes);
        h.click(&mut tool, 2.0, 2.0);
        h.click(&mut tool, 5.0, 5.0);
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Enter), Handled::Yes);
        assert_eq!(h.scene().paths[0].texture, road());
    }

    #[test]
    fn the_selected_paths_width_and_texture_change_apart_from_new_paths() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        tool.asset_picked(&mut h.cx(), &road());
        for (x, y) in [(2.0, 2.0), (9.0, 2.0), (9.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        let id = h.selection.path().unwrap();
        for value in [2.0, 3.0] {
            h.panel_event(
                &mut tool,
                PanelEvent::Slider {
                    id: "sel-width".into(),
                    value,
                },
            );
        }
        h.panel_event(
            &mut tool,
            PanelEvent::SliderDone {
                id: "sel-width".into(),
            },
        );
        assert_eq!(h.scene().path(id).unwrap().width, 3.0);
        assert_eq!(tool.width, 1.5, "new paths unchanged");
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().path(id).unwrap().width, 1.5, "one undo step");
    }

    #[test]
    fn the_width_is_kept_and_the_old_menu_index_still_works() {
        let tool = PathTool {
            width: 2.5,
            ..PathTool::default()
        };
        let mut again = PathTool::default();
        again.restore(&tool.settings());
        assert_eq!(again.width, 2.5);
        again.restore(&[("width".to_string(), "4".to_string())].into());
        assert_eq!(again.width, 3.0);
    }
}
