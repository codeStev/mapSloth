//! The Note tool: numbered markers on the map with a title, read-aloud
//! text and GM notes. Typing in the panel is one undo step per note until
//! something else happens.

use mapsloth_application::{notes, selection::Element};
use mapsloth_domain::id::NoteId;
use mapsloth_plugin_api::{
    Click, Cursor, Handled, ListRow, Panel, PanelEvent, PointerEvent, PointerPhase, Tool,
    ToolContext, ToolKey, ToolView, Widget,
};

use crate::{cancel, half_cell_point};

/// How close (logical pixels) a press must be to a note marker to hit it.
pub const NOTE_REACH: f64 = 14.0;

/// What the pointer is doing between press and release.
#[derive(Debug)]
enum Gesture {
    /// A press on empty space: adds a note on release unless dragged.
    Place(Click),
    /// A press on a note: selects it; moves it once dragged (inside a
    /// "move note" transaction).
    Grab { id: NoteId, click: Click },
}

/// Places, moves and edits keyed notes.
#[derive(Debug, Default)]
pub struct NoteTool {
    gesture: Option<Gesture>,
    /// Typing in the panel (an open "edit note" transaction).
    typing: bool,
}

impl NoteTool {
    /// Ends a run of typing (one undo step).
    fn finish_typing(&mut self, cx: &mut ToolContext) {
        if std::mem::take(&mut self.typing) {
            cx.editor.commit_transaction();
        }
    }

    fn select(cx: &mut ToolContext, id: NoteId) {
        cx.selection.clear();
        cx.selection.set_note(Some(id));
    }

    fn edit(&mut self, cx: &mut ToolContext, field: &str, text: &str) {
        let Some(id) = cx.selection.note() else {
            return;
        };
        if !self.typing || !cx.editor.in_transaction() {
            cx.editor.begin_transaction("edit note");
            self.typing = true;
        }
        let text = text.to_string();
        let result = notes::edit_note(cx.editor, id, |n| match field {
            "key" => n.key = text,
            "title" => n.title = text,
            "read-aloud" => n.read_aloud = text,
            _ => n.gm_notes = text,
        });
        if let Err(e) = result {
            cx.say(format!("Could not edit the note: {e}"));
        }
    }
}

impl Tool for NoteTool {
    fn id(&self) -> &str {
        "mapsloth.note"
    }

    fn name(&self) -> &str {
        "Note"
    }

    fn shortcut(&self) -> Option<char> {
        Some('n')
    }

    fn group(&self) -> &str {
        "notes"
    }

    fn icon(&self) -> &str {
        "M5 3h10l4 4v14H5zM9 11h6M9 15h6"
    }

    fn hint(&self) -> &str {
        "Click to add a numbered note (snapped to half cells, Ctrl: snapping on/off); drag notes to move them. Edit them in the tool panel; its list selects a note and shows it."
    }
    fn touch_hint(&self) -> &str {
        "Tap to add a numbered note (snapped to half cells, the Snap switch turns snapping on or off); drag notes to move them. Edit them in the tool panel; its list selects a note and shows it."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn inspects(&self, element: Element) -> bool {
        matches!(element, Element::Note(_))
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        if let Some(Gesture::Grab { click, .. }) = self.gesture.take()
            && click.dragged()
        {
            cx.editor.commit_transaction();
        }
        self.finish_typing(cx);
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        let dragging =
            matches!(&self.gesture, Some(Gesture::Grab { click, .. }) if click.dragged());
        if key != ToolKey::Escape {
            return Handled::No;
        }
        if !dragging {
            // What was typed stays (Ctrl+Z takes it back).
            self.finish_typing(cx);
            return Handled::No;
        }
        self.gesture = None;
        cancel(cx)
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        match event.phase {
            PointerPhase::Press => {
                self.finish_typing(cx);
                let reach = cx.view().reach(NOTE_REACH);
                let click = Click::press(event.screen);
                self.gesture = Some(match notes::note_at(cx.scene(), event.world, reach) {
                    Some(id) => {
                        Self::select(cx, id);
                        cx.say(cx.view().says(
                            "Note selected – edit it in the panel, drag it, Delete removes",
                            "Note selected – edit it in the panel, drag it, Delete removes it",
                        ));
                        Gesture::Grab { id, click }
                    }
                    None => Gesture::Place(click),
                });
            }
            PointerPhase::Drag => match &mut self.gesture {
                Some(Gesture::Place(click)) => {
                    click.moved(event.screen);
                }
                Some(Gesture::Grab { id, click }) => {
                    let was_dragged = click.dragged();
                    if !click.moved(event.screen) {
                        return;
                    }
                    if !was_dragged {
                        cx.editor.begin_transaction("move note");
                    }
                    let (id, to) = (
                        *id,
                        half_cell_point(&cx.view(), event.world, event.modifiers),
                    );
                    if cx.scene().note(id).is_some_and(|n| n.position != to)
                        && let Err(e) = notes::edit_note(cx.editor, id, |n| n.position = to)
                    {
                        cx.say(format!("Could not move the note: {e}"));
                    }
                }
                None => {}
            },
            PointerPhase::Release => match self.gesture.take() {
                Some(Gesture::Place(click)) if !click.dragged() => {
                    let at = half_cell_point(&cx.view(), event.world, event.modifiers);
                    let message = match notes::place_note(cx.editor, cx.ids, at) {
                        Ok(id) => {
                            Self::select(cx, id);
                            "Note added – fill in its title and texts in the panel".to_string()
                        }
                        Err(e) => format!("Could not add the note: {e}"),
                    };
                    cx.say(message);
                }
                Some(Gesture::Grab { click, .. }) if click.dragged() => {
                    cx.editor.commit_transaction();
                    cx.say("Note moved");
                }
                _ => {}
            },
            PointerPhase::Hover => {}
        }
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let scene = view.scene;
        let selected = view.selection.note();
        let rows = scene
            .level_notes()
            .map(|n| ListRow {
                key: n.key.clone(),
                label: if n.title.trim().is_empty() {
                    "Untitled".into()
                } else {
                    n.title.clone()
                },
                selected: selected == Some(n.id),
            })
            .collect();
        let mut widgets = vec![
            Widget::Caption("Notes on this level".into()),
            Widget::List {
                id: "notes".into(),
                rows,
                empty: "No notes on this level yet.".into(),
            },
        ];
        if let Some(note) = selected.and_then(|id| scene.note(id)) {
            let field = |id: &str, label: &str, value: &str, multiline: bool| Widget::TextField {
                id: id.into(),
                label: label.into(),
                value: value.into(),
                placeholder: if multiline {
                    String::new()
                } else {
                    label.into()
                },
                multiline,
            };
            widgets.extend([
                Widget::Caption("Selected note".into()),
                field("key", "Key", &note.key, false),
                field("title", "Title", &note.title, false),
                field("read-aloud", "Read aloud", &note.read_aloud, true),
                field("gm-notes", "GM notes", &note.gm_notes, true),
            ]);
        }
        Panel::new(widgets)
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Text { id, text } => self.edit(cx, id, text),
            PanelEvent::TextDone { .. } => self.finish_typing(cx),
            PanelEvent::ListPick { id, index } if id == "notes" => {
                self.finish_typing(cx);
                let picked = cx
                    .scene()
                    .level_notes()
                    .nth(*index)
                    .map(|n| (n.id, n.position));
                if let Some((id, at)) = picked {
                    Self::select(cx, id);
                    cx.camera.center = at;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::geometry::Point;

    use super::*;
    use crate::testing::Harness;

    fn text(id: &str, text: &str) -> PanelEvent {
        PanelEvent::Text {
            id: id.into(),
            text: text.into(),
        }
    }

    #[test]
    fn typing_into_a_note_is_one_undo_step() {
        let mut h = Harness::new();
        let mut tool = NoteTool::default();
        h.click(&mut tool, 2.0, 2.0);
        let id = h.selection.note().unwrap();
        for t in ["T", "Tr", "Trap"] {
            h.panel_event(&mut tool, text("title", t));
        }
        h.panel_event(
            &mut tool,
            PanelEvent::TextDone {
                id: "title".into(),
                text: "Trap".into(),
            },
        );
        assert_eq!(h.scene().note(id).unwrap().title, "Trap");
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().note(id).unwrap().title, "");
    }

    #[test]
    fn escape_keeps_what_was_typed() {
        let mut h = Harness::new();
        let mut tool = NoteTool::default();
        h.click(&mut tool, 2.0, 2.0);
        let id = h.selection.note().unwrap();
        h.panel_event(&mut tool, text("read-aloud", "You hear a click"));
        tool.key(&mut h.cx(), ToolKey::Escape);
        assert_eq!(h.scene().note(id).unwrap().read_aloud, "You hear a click");
        assert!(h.editor.undo().unwrap(), "one undo step");
        assert_eq!(h.scene().note(id).unwrap().read_aloud, "");
    }

    #[test]
    fn picking_a_note_in_the_list_selects_and_shows_it() {
        let mut h = Harness::new();
        let mut tool = NoteTool::default();
        h.click(&mut tool, 2.0, 2.0);
        h.click(&mut tool, 12.0, 15.0);
        h.panel_event(
            &mut tool,
            PanelEvent::ListPick {
                id: "notes".into(),
                index: 0,
            },
        );
        let id = h.selection.note().unwrap();
        assert_eq!(h.scene().note(id).unwrap().position, Point::new(2.0, 2.0));
        assert_eq!(h.camera.center, Point::new(2.0, 2.0));
        let Widget::List { rows, .. } = &h.panel(&tool).widgets[1] else {
            panic!("the note list");
        };
        assert_eq!(rows.iter().filter(|r| r.selected).count(), 1);
        assert_eq!(rows[0].label, "Untitled", "not an empty row");
    }

    #[test]
    fn pressing_on_a_note_selects_it_instead_of_adding_one() {
        let mut h = Harness::new();
        let mut tool = NoteTool::default();
        h.click(&mut tool, 2.0, 2.0);
        h.selection.set_note(None);
        h.click(&mut tool, 2.1, 2.0);
        assert_eq!(h.scene().level_notes().count(), 1);
        assert!(h.selection.note().is_some());
    }
}
