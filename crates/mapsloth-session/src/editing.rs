//! Selection, editing and the clipboard: undo and redo, deleting,
//! transforming and arranging what is selected, copy and paste, the
//! palette colour, the map's grid, size and darkness, and the view.

use mapsloth_application::{
    arrange::{self, Arrange},
    camera::Camera,
    document::Document,
    doors, fills, lights,
    map_size::{self, Side},
    notes, paths, portals, prefabs,
    selection::{self, Element, Selection, SelectionColor},
    walls,
};
use mapsloth_domain::{
    color::Color,
    command::{CommandError, ResizeMapCommand, SetDarknessCommand, SetGridCommand},
    geometry::Point,
    scene::{Grid, GridKind, Scene},
};
use mapsloth_plugin_api::{Handled, ToolKey};

use crate::{Context, Event, Pending, Session, ViewContext};

/// Darkness of the menu entries: daylight, dusk, night, pitch dark.
pub const DARKNESS: [f64; 4] = [0.0, 0.4, 0.7, 1.0];

/// The menu entry closest to `darkness`.
pub fn darkness_index(darkness: f64) -> usize {
    DARKNESS
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - darkness).abs().total_cmp(&(b.1 - darkness).abs()))
        .map_or(0, |(i, _)| i)
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// Copied objects (around the origin) and where their centre was.
pub(crate) type Clipboard = (Scene, Point);

/// Cells removed from the map that leave things outside it, waiting for
/// the user to agree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Shrink {
    size: Point,
    offset: Point,
    side: Side,
    cells: i32,
}

/// The palette's swatches, as both UIs show them (hex; picking one sends
/// `Intent::PickColor`, in the inspector `Intent::RecolorSelection`), and
/// after them the assets' own colours (`None`).
pub const PALETTE: [&str; 9] = [
    "#8a6a4b", "#5b3a24", "#9b2d2d", "#2f5d8a", "#3f6b3a", "#c9a646", "#6b4a8a", "#d8d2c4",
    "#3a3a3a",
];

impl Session {
    /// The selected objects and element.
    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// The selection, to change. Transitional (ADR-0098): for UI code
    /// whose behaviour hasn't moved into the session yet.
    pub fn selection_mut(&mut self) -> &mut Selection {
        &mut self.selection
    }

    /// The map and the selection, to change together. Transitional, like
    /// [`selection_mut`](Self::selection_mut).
    pub fn document_and_selection_mut(&mut self) -> (&mut Document, &mut Selection) {
        (&mut self.document, &mut self.selection)
    }

    /// The view; `None` until the first frame knows the view's size (then
    /// fitted).
    pub fn camera(&self) -> Option<Camera> {
        self.camera
    }

    /// The view, to change. Transitional, like
    /// [`selection_mut`](Self::selection_mut).
    pub fn camera_mut(&mut self) -> &mut Option<Camera> {
        &mut self.camera
    }

    /// The view, fitted to a view of `view_size` logical pixels if there is
    /// none yet.
    pub fn fitted_camera(&mut self, view_size: Point) -> &mut Camera {
        let scene_size = self.document.scene().size;
        self.camera.get_or_insert_with(|| {
            self.just_fitted = true;
            Camera::fit(scene_size, view_size)
        })
    }

    /// Where grid point `world` is in a view of `view_size` logical pixels
    /// (the view fitted first if there is none yet).
    pub fn world_to_screen(&mut self, world: Point, view_size: Point) -> Point {
        self.fitted_camera(view_size)
            .world_to_screen(world, view_size)
    }

    /// The palette colour new colourable objects get; `None` keeps assets'
    /// own colours.
    pub fn color(&self) -> Option<Color> {
        self.color
    }

    /// Takes over the palette colour from the settings file.
    pub fn restore_color(&mut self, color: Option<Color>) {
        self.color = color;
    }

    /// The selected objects' colour, for the inspector's Colour row.
    /// (The palette's swatches: [`PALETTE`](crate::PALETTE).)
    pub fn selection_color(&self, cx: &ViewContext) -> SelectionColor {
        selection::selection_color(self.document.scene(), &self.selection, cx.assets)
    }

    /// "3 objects selected".
    pub fn selection_status(&self) -> String {
        match self.selection.ids().len() {
            0 => "Nothing selected".into(),
            1 => "1 object selected".into(),
            n => format!("{n} objects selected"),
        }
    }

    /// Another map is open: what was selected or shown belongs to the old one.
    pub(crate) fn forget_view(&mut self) {
        self.selection = Default::default();
        self.camera = None;
        self.drag = None;
        self.guides.clear();
        self.link_choice = None;
    }

    pub(crate) fn history_step(&mut self, redo: bool, cx: &mut Context) {
        self.settle(cx);
        let editor = self.document.editor_mut();
        let label = if redo {
            editor.redo_label()
        } else {
            editor.undo_label()
        };
        let result = if redo { editor.redo() } else { editor.undo() };
        let verb = if redo { "redo" } else { "undo" };
        let status = match (result, label) {
            (Ok(true), Some(label)) => {
                format!("{} {label}", if redo { "Redid" } else { "Undid" })
            }
            (Ok(_), _) => format!("Nothing to {verb}"),
            (Err(e), _) => format!("Could not {verb}: {e}"),
        };
        self.set_status(status);
        self.retain_existing();
    }

    /// After undo, redo or a change to a layer, the selected objects or
    /// element may be gone, hidden or locked.
    pub(crate) fn retain_existing(&mut self) {
        let scene = self.document.scene();
        self.selection.retain_editable(scene);
        let exists = match self.selection.element() {
            None => true,
            Some(Element::Wall(id)) => scene.wall(id).is_some(),
            Some(Element::Door(id)) => scene.door(id).is_some(),
            Some(Element::Light(id)) => scene.light(id).is_some(),
            Some(Element::Note(id)) => scene.note(id).is_some(),
            Some(Element::Path(id)) => scene.path(id).is_some_and(|p| scene.is_editable(p.layer)),
            Some(Element::Fill(id)) => scene
                .fill(id)
                .is_some_and(|f| scene.is_editable(Some(f.layer))),
            Some(Element::Portal(id)) => scene.portal(id).is_some(),
        };
        if !exists {
            self.selection.clear_element();
        }
    }

    /// Esc: the active tool first (cancelling its draft), then an open
    /// edit, then leaving the tool, then the selection. `Yes` if the active
    /// tool used it.
    pub(crate) fn cancel(&mut self, cx: &mut Context) -> Handled {
        if self.tool_key(ToolKey::Escape, cx) == Handled::Yes {
            // The rule for every tool: a second Esc leaves it.
            if !self.in_select() {
                let name = self.active_tool().map(|t| t.name).unwrap_or_default();
                let leaves = if self.touch() {
                    format!("Cancel again leaves the {name} tool")
                } else {
                    format!("Esc again leaves the {name} tool")
                };
                let status = match self.status.take() {
                    Some(said) => format!("{said} – {leaves}"),
                    None => leaves,
                };
                self.set_status(status);
            }
            return Handled::Yes;
        }
        if self.document.editor().in_transaction() {
            let status = match self.document.editor_mut().rollback_transaction() {
                Ok(()) => "Cancelled".into(),
                Err(e) => format!("Could not cancel: {e}"),
            };
            self.set_status(status);
            self.drag_cancelled();
        } else if let Some(name) = self.active_tool().map(|t| t.name)
            && self.leave_tool(cx) == Handled::Yes
        {
            self.set_status(format!("Left the {name} tool – Select tool"));
        } else {
            self.selection = Default::default();
            self.set_status(self.selection_status());
        }
        Handled::No
    }

    pub(crate) fn select_all(&mut self) {
        let all = selection::all_editable(self.document.scene());
        self.selection.set(all);
        self.set_status(self.selection_status());
    }

    /// Runs an edit of the selected objects and reports how it went.
    fn edit_selection(
        &mut self,
        done: &str,
        f: impl FnOnce(&mut Self) -> Result<(), CommandError>,
    ) {
        if self.selection.is_empty() {
            self.set_status("Nothing selected".into());
            return;
        }
        let status = match f(self) {
            Ok(()) => format!("{done} – {}", self.selection_status()),
            Err(e) => format!("Could not edit the selection: {e}"),
        };
        self.set_status(status);
    }

    /// Deletes the selected objects, else the selected element; the active
    /// tool first (e.g. taking back the Break tool's last point).
    pub(crate) fn delete(&mut self, cx: &mut Context) {
        if self.tool_key(ToolKey::Delete, cx) == Handled::Yes {
            return;
        }
        if self.selection.is_empty()
            && let Some(element) = self.selection.element()
        {
            self.selection.clear_element();
            let editor = self.document.editor_mut();
            let (what, result) = match element {
                Element::Portal(id) => ("portal", portals::remove_portal(editor, id)),
                Element::Path(id) => ("path", paths::remove_path(editor, id)),
                Element::Note(id) => ("note", notes::remove_note(editor, id)),
                Element::Light(id) => ("light", lights::remove_light(editor, id)),
                Element::Door(id) => ("door", doors::remove_door(editor, id)),
                Element::Wall(id) => ("wall", walls::remove_wall(editor, id)),
                Element::Fill(id) => ("fill", fills::remove_fill(editor, id)),
            };
            self.set_status(match result {
                Ok(()) => {
                    let mut what = what.to_string();
                    what[..1].make_ascii_uppercase();
                    format!("{what} deleted")
                }
                Err(e) => format!("Could not delete the {what}: {e}"),
            });
            return;
        }
        let n = self.selection.ids().len();
        self.edit_selection(&format!("Deleted {n} object{}", plural(n)), |s| {
            selection::delete_selection(s.document.editor_mut(), &mut s.selection)
        });
    }

    pub(crate) fn rotate(&mut self, degrees: f64) {
        self.edit_selection(&format!("Rotated by {degrees}°"), |s| {
            selection::rotate_selection(s.document.editor_mut(), &s.selection, degrees)
        });
    }

    pub(crate) fn scale(&mut self, factor: f64) {
        let done = if factor > 1.0 {
            "Scaled up"
        } else {
            "Scaled down"
        };
        self.edit_selection(done, |s| {
            selection::scale_selection(s.document.editor_mut(), &s.selection, factor)
        });
    }

    pub(crate) fn nudge(&mut self, by: Point) {
        self.edit_selection("Moved", |s| {
            selection::move_selection(s.document.editor_mut(), &s.selection, by)
        });
    }

    pub(crate) fn arrange(&mut self, how: Arrange, cx: &Context) {
        if self.selection.is_empty() {
            self.set_status("Select objects to move them back or forward".into());
            return;
        }
        let ids = self.selection.ids().to_vec();
        let result = arrange::arrange(self.document.editor_mut(), cx.assets, &ids, how);
        self.set_status(match (result, how) {
            (Ok(0), Arrange::Backward | Arrange::Forward) => {
                "Nothing overlapping to move past".into()
            }
            (Ok(0), _) => "Already there".into(),
            (Ok(_), Arrange::Backward) => "Moved one step back".into(),
            (Ok(_), Arrange::Forward) => "Moved one step forward".into(),
            (Ok(_), Arrange::ToBack) => "Moved to the back (above floors and terrain)".into(),
            (Ok(_), Arrange::ToFront) => "Moved to the front".into(),
            (Err(e), _) => format!("Could not reorder: {e}"),
        });
    }

    pub(crate) fn copy(&mut self, cut: bool, cx: &mut Context) {
        if self.selection.is_empty() {
            self.set_status("Select objects to copy them".into());
            return;
        }
        let scene = self.document.scene();
        let center = selection::center(scene, &self.selection);
        let n = self.selection.ids().len();
        self.clipboard = prefabs::capture(scene, &self.selection, &[], "clipboard", cx.ids)
            .map(|copy| (copy, center));
        if cut {
            self.edit_selection(&format!("Cut {n} object{}", plural(n)), |s| {
                selection::delete_selection(s.document.editor_mut(), &mut s.selection)
            });
        } else {
            let paste = if self.touch() {
                "Duplicate pastes a copy"
            } else {
                "Ctrl+V pastes at the cursor"
            };
            self.set_status(format!("Copied {n} object{} – {paste}", plural(n)));
        }
    }

    /// Pastes at `at` (the cursor over the map, in the map area's logical
    /// pixels), else a cell off where the copy came from.
    pub(crate) fn paste(&mut self, at: Option<Point>, cx: &mut Context) {
        let Some((copy, from)) = self.clipboard.clone() else {
            self.set_status(if self.touch() {
                "Nothing to paste – select objects and Duplicate them".into()
            } else {
                "Nothing to paste – copy objects with Ctrl+C".into()
            });
            return;
        };
        let at = match at {
            Some(screen) => self
                .fitted_camera(cx.view_size)
                .screen_to_world(screen, cx.view_size),
            None => Point::new(from.x + 1.0, from.y + 1.0),
        };
        let Ok(layer) = self.document.object_layer() else {
            self.set_status("The map has no layer for objects".into());
            return;
        };
        match prefabs::stamp(self.document.editor_mut(), layer, cx.ids, &copy, at, 0.0) {
            Ok(placed) => {
                let n = placed.len();
                self.selection.clear_element();
                self.selection.set(placed);
                self.set_status(format!("Pasted {n} object{}", plural(n)));
            }
            Err(e) => self.set_status(format!("Could not paste: {e}")),
        }
    }

    /// A palette colour: for the active tool if it takes it, else for the
    /// selected light, else for new objects and the selected ones.
    pub(crate) fn pick_color(&mut self, color: Option<Color>, cx: &mut Context) {
        if self.color_picked(color, cx) == Handled::Yes {
            return;
        }
        if let (Some(id), Some(color)) = (self.selection.light(), color) {
            let result = lights::edit_light(self.document.editor_mut(), id, |l| l.color = color);
            self.set_status(match result {
                Ok(()) => format!("Light color {}", color.to_hex()),
                Err(e) => format!("Could not recolor the light: {e}"),
            });
            return;
        }
        self.color = color;
        let name = color.map_or("original colors".to_string(), Color::to_hex);
        if self.selection.is_empty() {
            self.set_status(format!("New colorable objects get {name}"));
            return;
        }
        let result = selection::recolor_selection(
            self.document.editor_mut(),
            &self.selection,
            cx.assets,
            color,
        );
        self.set_status(match result {
            Ok(0) => "No colorable object selected".into(),
            Ok(1) => format!("Recolored 1 object to {name}"),
            Ok(n) => format!("Recolored {n} objects to {name}"),
            Err(e) => format!("Could not recolor: {e}"),
        });
    }

    /// Recolours the selected objects only (the inspector's Colour row).
    pub(crate) fn recolor_selection(&mut self, color: Option<Color>, cx: &Context) {
        let name = color.map_or("their own colours".to_string(), Color::to_hex);
        let result = selection::recolor_selection(
            self.document.editor_mut(),
            &self.selection,
            cx.assets,
            color,
        );
        self.set_status(match result {
            Ok(0) => "Nothing to recolour".into(),
            Ok(1) => format!("Recoloured 1 object to {name}"),
            Ok(n) => format!("Recoloured {n} objects to {name}"),
            Err(e) => format!("Could not recolour: {e}"),
        });
    }

    /// Switches the selected light on or off, else opens or closes the
    /// selected door.
    pub(crate) fn toggle_selected(&mut self) {
        let editor = self.document.editor_mut();
        let status = if let Some(id) = self.selection.light() {
            match lights::edit_light(editor, id, |l| l.on = !l.on) {
                Ok(()) => "Light switched".into(),
                Err(e) => format!("Could not switch the light: {e}"),
            }
        } else if let Some(id) = self.selection.door() {
            match doors::edit_door(editor, id, |d| d.state = d.state.toggled()) {
                Ok(()) => "Door opened/closed".into(),
                Err(e) => format!("Could not change the door: {e}"),
            }
        } else {
            return;
        };
        self.set_status(status);
    }

    pub(crate) fn resize_light(&mut self, factor: f64) {
        let Some(id) = self.selection.light() else {
            return;
        };
        let status = match lights::scale_light(self.document.editor_mut(), id, factor) {
            Ok(()) => self
                .document
                .scene()
                .light(id)
                .map(|l| format!("Light radius {:.1} / {:.1} cells", l.bright, l.dim))
                .unwrap_or_default(),
            Err(e) => format!("Could not resize the light: {e}"),
        };
        self.set_status(status);
    }

    pub(crate) fn set_grid_kind(&mut self, kind: GridKind) {
        let grid = &self.document.scene().grid;
        if grid.kind == kind {
            return;
        }
        let grid = Grid {
            kind,
            ..grid.clone()
        };
        let result = self.document.editor_mut().execute(&SetGridCommand { grid });
        self.set_status(match result {
            Ok(()) => "Grid changed".into(),
            Err(e) => format!("Could not change the grid: {e}"),
        });
    }

    pub(crate) fn set_darkness(&mut self, darkness: f64) {
        if self.document.scene().darkness == darkness {
            return;
        }
        let result = self
            .document
            .editor_mut()
            .execute(&SetDarknessCommand { darkness });
        self.set_status(match result {
            Ok(()) => "Darkness changed (used by Foundry and Universal VTT exports)".into(),
            Err(e) => format!("Could not change the darkness: {e}"),
        });
    }

    /// Adds (`cells` > 0) or removes cells at `side`; asks first if what is
    /// on the map would end up outside it.
    pub(crate) fn resize_map(&mut self, side: Side, cells: i32) {
        let scene = self.document.scene();
        let (size, offset) = map_size::change(scene.size, side, f64::from(cells));
        let shrink = Shrink {
            size,
            offset,
            side,
            cells,
        };
        if cells < 0 {
            let outside = map_size::outside(scene, size, offset);
            if !outside.is_empty() {
                let lost = outside.describe();
                self.ask(Event::AskShrinkMap { lost }, Pending::ShrinkMap(shrink));
                return;
            }
        }
        self.apply_resize(shrink);
    }

    pub(crate) fn shrink_answered(&mut self, shrink: Shrink, agreed: bool) {
        if agreed {
            self.apply_resize(shrink);
        } else {
            self.set_status("The map keeps its size".into());
        }
    }

    fn apply_resize(&mut self, shrink: Shrink) {
        let Shrink {
            size,
            offset,
            side,
            cells,
        } = shrink;
        let result = self
            .document
            .editor_mut()
            .execute(&ResizeMapCommand::shifted(size, offset));
        let status = match result {
            Ok(()) => {
                // The view moves with the content, so what was on screen stays.
                if let Some(camera) = self.camera.as_mut() {
                    camera.center =
                        Point::new(camera.center.x + offset.x, camera.center.y + offset.y);
                }
                let what = if cells > 0 { "Added" } else { "Removed" };
                let n = cells.unsigned_abs();
                let unit = match (side, n) {
                    (Side::Left | Side::Right, 1) => "column",
                    (Side::Left | Side::Right, _) => "columns",
                    (_, 1) => "row",
                    _ => "rows",
                };
                format!(
                    "{what} {n} {unit}; the map is {} × {} cells",
                    size.x, size.y
                )
            }
            Err(e) => format!("Could not change the map's size: {e}"),
        };
        self.set_status(status);
    }

    /// Pans the view by `(dx, dy)` logical pixels.
    pub(crate) fn pan(&mut self, by: Point, cx: &Context) {
        self.fitted_camera(cx.view_size).pan_by(by.x, by.y);
    }

    /// Zooms the view by `factor`, keeping `at` (logical pixels) in place.
    pub(crate) fn zoom(&mut self, at: Point, factor: f64, cx: &Context) {
        let size = cx.view_size;
        self.fitted_camera(size).zoom_at(at, size, factor);
    }
}
