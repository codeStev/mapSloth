//! The Door tool: click a wall to put a door (or window) into it, click a
//! door to select it (O or the panel opens and closes it), drag a selected
//! door's ends to resize it.

use mapsloth_application::{
    bake,
    doors::{self, DoorLook},
    selection::Element,
    snap::SnapMode,
    walls::{self},
};
use mapsloth_domain::{
    door::{Door, DoorAnimation, DoorKind, DoorSound, DoorState, Hinge, OpenStyle, SwingSide},
    geometry::Point,
    id::DoorId,
    scene::{ContentHash, GridKind, Scene},
};
use mapsloth_plugin_api::{
    AssetItem, Click, Cursor, Drops, Handled, Panel, PanelEvent, PointerEvent, PointerPhase, Tool,
    ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::unit;

/// How close (logical pixels) a press must be to a wall, door or door end.
pub const WALL_REACH: f64 = 8.0;

/// Door kinds in menu order, with their names.
const KINDS: [(DoorKind, &str); 5] = [
    (DoorKind::Door, "Door"),
    (DoorKind::Window, "Window"),
    (DoorKind::Secret, "Secret door"),
    (DoorKind::Portcullis, "Portcullis"),
    (DoorKind::Gate, "Gate"),
];

/// How a door's image opens, in menu order (Foundry's animation types,
/// ADR-0066).
const OPENS: [(OpenStyle, &str); 5] = [
    (OpenStyle::Swing, "Swings open"),
    (OpenStyle::Slide, "Slides open"),
    (OpenStyle::Ascend, "Rises"),
    (OpenStyle::Descend, "Sinks"),
    (OpenStyle::Swivel, "Swivels"),
];

/// The door image slot `id` showing `art`.
fn image_slot(id: &str, art: Option<ContentHash>) -> Widget {
    Widget::Assets {
        id: id.into(),
        items: vec![AssetItem {
            asset: art,
            caption: "Image".into(),
            empty: "None – drawn as a gap".into(),
            ..AssetItem::default()
        }],
        empty: String::new(),
        removable: false,
        drops: Drops::Items,
    }
}

/// The image's controls (`prefix`: `` for new doors, `sel-` for the
/// selected one): slot, buttons, and how it opens if there is one.
fn image_widgets(prefix: &str, look: &DoorLook, picked: bool) -> Vec<Widget> {
    let mut out = vec![
        image_slot(&format!("{prefix}image"), look.art.clone()),
        Widget::Button {
            id: format!("{prefix}use"),
            label: "Use picked asset".into(),
            enabled: picked,
        },
    ];
    if look.art.is_some() {
        out.extend([
            Widget::Button {
                id: format!("{prefix}none"),
                label: "No image".into(),
                enabled: true,
            },
            Widget::Menu {
                id: format!("{prefix}opens"),
                options: OPENS.iter().map(|o| o.1.to_string()).collect(),
                selected: OPENS
                    .iter()
                    .position(|o| o.0 == look.animation.style)
                    .unwrap_or_default(),
            },
            Widget::Choice {
                id: format!("{prefix}leaves"),
                label: String::new(),
                options: vec!["Single door".into(), "Double door".into()],
                selected: usize::from(look.animation.double),
            },
        ]);
    }
    out
}

/// The sound menu (`id`): the VTT's default first, then every sound
/// (ADR-0081), then one from the file MapSloth doesn't know (`kept`,
/// ADR-0089); and a button playing it (`<id>-play`, ADR-0085).
fn sound_widgets(id: &str, sound: Option<DoorSound>, kept: Option<&str>) -> [Widget; 2] {
    let known = sound
        .and_then(|s| DoorSound::ALL.iter().position(|a| *a == s))
        .map(|i| i + 1);
    [
        Widget::Menu {
            id: id.into(),
            options: std::iter::once("Sound: the VTT's default".to_string())
                .chain(
                    DoorSound::ALL
                        .iter()
                        .map(|s| format!("Sound: {}", s.label())),
                )
                .chain(kept.map(|k| format!("Sound: {k} (from the file)")))
                .collect(),
            selected: known.unwrap_or(if kept.is_some() { KEPT_SOUND } else { 0 }),
        },
        Widget::Button {
            id: format!("{id}-play"),
            label: "▶ Play the sound".into(),
            enabled: sound.is_some(),
        },
    ]
}

/// The sound menu's entry for a sound from the file MapSloth doesn't know.
const KEPT_SOUND: usize = DoorSound::ALL.len() + 1;

/// The sound at menu entry `index` (0: none).
fn sound_at(index: usize) -> Option<DoorSound> {
    index
        .checked_sub(1)
        .and_then(|i| DoorSound::ALL.get(i).copied())
}

/// Buttons turning a door's opening round (ADR-0069): a single swinging
/// door's hinge end and side, a double one's side, the end a single
/// sliding door slides to.
fn direction_buttons(a: &DoorAnimation) -> Vec<Widget> {
    let button = |id: &str, label: &str| Widget::Button {
        id: id.into(),
        label: label.into(),
        enabled: true,
    };
    match (a.style, a.double) {
        (OpenStyle::Swing, false) => vec![
            button("sel-hinge", "Hinge at the other end"),
            button("sel-side", "Swing to the other side"),
        ],
        (OpenStyle::Swing, true) => vec![button("sel-side", "Swing to the other side")],
        (OpenStyle::Slide, false) => vec![button("sel-hinge", "Slide to the other end")],
        _ => Vec::new(),
    }
}

/// What the pointer is doing between press and release.
#[derive(Debug)]
enum Gesture {
    /// A press away from the selected door's ends: a click adds or toggles a door.
    Click(Click),
    /// Dragging end 0 or 1 of a door along its wall (inside a "resize
    /// door" transaction).
    End { door: DoorId, end: usize },
}

/// Puts doors into walls, opens and closes them, resizes them.
#[derive(Debug, Default)]
pub struct DoorTool {
    gesture: Option<Gesture>,
    /// Kind of new doors (index into [`KINDS`]).
    kind: usize,
    /// How new doors look: their image and how it opens.
    look: DoorLook,
}

/// The two ends of door `id` in grid units.
pub(crate) fn ends(scene: &Scene, id: DoorId) -> Option<[Point; 2]> {
    let door = scene.door(id)?;
    let (a, b) = door.endpoints(scene.wall(door.wall)?)?;
    Some([a, b])
}

/// The end of the selected door under screen point `p`.
pub(crate) fn end_under(view: &ToolView, p: Point) -> Option<(DoorId, usize)> {
    let id = view.selection.door()?;
    ends(view.scene, id)?
        .iter()
        .position(|e| {
            let q = view.to_screen(*e);
            q.distance(p) <= view.pixels(WALL_REACH)
        })
        .map(|end| (id, end))
}

/// "Door 5 ft wide (1.00 cells)" for door `id`.
pub(crate) fn width_status(scene: &Scene, id: DoorId) -> String {
    let Some([a, b]) = ends(scene, id) else {
        return String::new();
    };
    let cells = b.distance(a);
    let length = (cells * scene.grid.cell_size * 10.0).round() / 10.0;
    format!("Door {length} {} wide ({cells:.2} cells)", unit(scene))
}

impl DoorTool {
    /// A click: selects the door there (like the Light and Note tools
    /// select theirs), else puts a door into the wall there. With grid
    /// snapping on a square grid the center goes to the middle of a cell
    /// edge, so a one-cell door fills it exactly.
    fn click(&self, cx: &mut ToolContext, event: &PointerEvent) {
        let world = event.world;
        let reach = cx.view().reach(WALL_REACH);
        if let Some(id) = doors::door_at(cx.scene(), world, reach) {
            cx.selection.clear();
            cx.selection.set_door(Some(id));
            cx.say(cx.view().says(
            "Door selected – O opens or closes it, drag its end dots to resize, Delete removes it",
            "Door selected – its panel opens or closes it, drag its end dots to resize, Delete removes it",
        ));
            return;
        }
        let square = cx.scene().grid.kind == GridKind::Square;
        let mode = if square {
            cx.view().snap(event.modifiers).mode
        } else {
            SnapMode::Off
        };
        let center = match mode {
            SnapMode::Off => world,
            SnapMode::Cells => Point::new(world.x.floor() + 0.5, world.y.floor() + 0.5),
            SnapMode::HalfCells | SnapMode::Centers => {
                Point::new((world.x * 2.0).round() / 2.0, (world.y * 2.0).round() / 2.0)
            }
        };
        // The snapped center may sit half a cell off the wall; reach that far.
        let reach = reach + if mode == SnapMode::Off { 0.0 } else { 0.75 };
        let kind = KINDS.get(self.kind).map_or_else(Default::default, |k| k.0);
        // A door with an image is as wide as the image.
        let width = self
            .look
            .art
            .as_ref()
            .map_or(doors::DOOR_WIDTH, |a| cx.assets.base_size(a).x.max(0.25));
        let placed = doors::place_door(
            cx.editor,
            cx.ids,
            center,
            reach,
            width,
            kind,
            self.look.clone(),
        );
        let message = match placed {
            Ok(Some(id)) => {
                cx.selection.clear();
                cx.selection.set_door(Some(id));
                cx.view()
                    .says(
                        "Door added – O opens or closes it",
                        "Door added – its panel opens or closes it",
                    )
                    .to_string()
            }
            Ok(None) => cx
                .view()
                .says(
                    "Click on a wall to put a door into it",
                    "Tap a wall to put a door into it",
                )
                .to_string(),
            Err(e) => format!("Could not add the door: {e}"),
        };
        cx.say(message);
    }

    /// Plays the selected door's opening and closing in the map view, as
    /// Foundry animates it (ADR-0069); its state stays.
    fn preview(cx: &mut ToolContext) {
        let Some(door) = cx
            .selection
            .door()
            .and_then(|id| cx.editor.scene().door(id))
        else {
            return;
        };
        if !bake::animated(door) {
            return;
        }
        *cx.preview_door = Some(door.id);
    }

    /// Changes the selected door's look (one undo step).
    fn edit_selected(cx: &mut ToolContext, f: impl FnOnce(&mut DoorLook)) {
        let Some(id) = cx.selection.door() else {
            return;
        };
        let result = doors::edit_door(cx.editor, id, |d| {
            let mut look = DoorLook {
                art: d.art.clone(),
                animation: d.animation,
                sound: d.sound,
            };
            f(&mut look);
            d.art = look.art;
            d.animation = look.animation;
            if d.sound != look.sound {
                d.set_sound(look.sound);
            }
        });
        cx.say(match result {
            Ok(()) => "Door changed".to_string(),
            Err(e) => format!("Could not change the door: {e}"),
        });
    }

    /// Repairs the selected broken door or breach (ADR-0070): closed again.
    fn repair(cx: &mut ToolContext) {
        let Some(id) = cx.selection.door() else {
            return;
        };
        let result = doors::edit_door(cx.editor, id, |d| d.state = DoorState::Closed);
        cx.say(match result {
            Ok(()) => "Repaired – closed again".to_string(),
            Err(e) => format!("Could not repair it: {e}"),
        });
    }

    /// Opens or closes the selected door.
    fn toggle(cx: &mut ToolContext) {
        let Some(id) = cx.selection.door() else {
            return;
        };
        if cx
            .scene()
            .door(id)
            .is_some_and(|d| d.state == DoorState::Broken)
        {
            cx.say("It is broken: it stays open until repaired (Repair it)");
            return;
        }
        let result = doors::edit_door(cx.editor, id, |d| d.state = d.state.toggled());
        let message = match result {
            Ok(()) => match cx.scene().door(id).map(|d| d.state) {
                Some(DoorState::Open) => "Door opened".to_string(),
                _ => "Door closed".to_string(),
            },
            Err(e) => format!("Could not change the door: {e}"),
        };
        cx.say(message);
    }
}

impl Tool for DoorTool {
    fn id(&self) -> &str {
        "mapsloth.door"
    }

    fn name(&self) -> &str {
        "Door"
    }

    fn shortcut(&self) -> Option<char> {
        Some('d')
    }

    fn group(&self) -> &str {
        "structure"
    }

    fn icon(&self) -> &str {
        "M6 21V3h12v18M3 21h18M14 11v2"
    }

    fn hint(&self) -> &str {
        "Click a wall to add a door, snapped to the cell edge (Ctrl: where you click). Click a door to select it; O opens or closes it, drag its end dots to resize it (Ctrl: snapping on/off)."
    }
    fn touch_hint(&self) -> &str {
        "Tap a wall to add a door, snapped to the cell edge. Tap a door to select it; its panel opens or closes it, drag its end dots to resize it."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn inspects(&self, element: Element) -> bool {
        matches!(element, Element::Door(_))
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        if let Some(Gesture::End { .. }) = self.gesture.take() {
            cx.editor.commit_transaction();
        }
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        if key != ToolKey::Escape || !matches!(self.gesture, Some(Gesture::End { .. })) {
            return Handled::No;
        }
        self.gesture = None;
        let message = match cx.editor.rollback_transaction() {
            Ok(()) => "Cancelled".to_string(),
            Err(e) => format!("Could not cancel: {e}"),
        };
        cx.say(message);
        Handled::Yes
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        match event.phase {
            PointerPhase::Press => {
                self.gesture = Some(match end_under(&cx.view(), event.screen) {
                    Some((door, end)) => {
                        cx.editor.begin_transaction("resize door");
                        Gesture::End { door, end }
                    }
                    None => Gesture::Click(Click::press(event.screen)),
                });
            }
            PointerPhase::Drag => match &mut self.gesture {
                Some(Gesture::Click(click)) => {
                    click.moved(event.screen);
                }
                Some(Gesture::End { door, end }) => {
                    let (door, end) = (*door, *end);
                    let view = cx.view();
                    let mode = view.snap(event.modifiers).mode;
                    let reach = view.reach(WALL_REACH);
                    let to =
                        walls::snap_wall_point(view.scene, event.world, reach, mode, &[]).point();
                    if let Err(e) = doors::move_door_end(cx.editor, door, end, to) {
                        cx.say(format!("Could not resize the door: {e}"));
                    }
                }
                None => {}
            },
            PointerPhase::Release => match self.gesture.take() {
                Some(Gesture::Click(click)) if !click.dragged() => self.click(cx, event),
                Some(Gesture::End { door, .. }) => {
                    cx.editor.commit_transaction();
                    let message = width_status(cx.scene(), door);
                    cx.say(message);
                }
                _ => {}
            },
            PointerPhase::Hover => {}
        }
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let kinds = || KINDS.iter().map(|k| k.1.to_string()).collect();
        let picked = view.picked_asset.is_some();
        let mut widgets = vec![
            Widget::Caption("New doors".into()),
            Widget::Menu {
                id: "kind".into(),
                options: kinds(),
                selected: self.kind,
            },
        ];
        widgets.extend(image_widgets("", &self.look, picked));
        widgets.extend(sound_widgets("sound", self.look.sound, None));
        widgets.push(Widget::Hint(
            view.says("Click a door image in the library (category \"portals\") or drop one here; it fills the gap. In Foundry the door opens with it, elsewhere it is drawn closed.", "Tap a door image in the Library (category \"portals\"); it fills the gap. In Foundry the door opens with it, elsewhere it is drawn closed.")
                .into(),
        ));
        let mut panel = Panel::new(widgets);
        if let Some(door) = view.selection.door().and_then(|id| view.scene.door(id)) {
            panel.select([
                Widget::Caption("Selected door".into()),
                Widget::Menu {
                    id: "sel-kind".into(),
                    options: kinds(),
                    selected: KINDS
                        .iter()
                        .position(|k| k.0 == door.kind)
                        .unwrap_or_default(),
                },
                if door.state == DoorState::Broken {
                    Widget::Button {
                        id: "repair".into(),
                        label: "Broken – repair it".into(),
                        enabled: true,
                    }
                } else {
                    Widget::Button {
                        id: "toggle".into(),
                        label: match (door.state == DoorState::Open, view.touch) {
                            (true, false) => "Close it (O)",
                            (true, true) => "Close it",
                            (false, false) => "Open it (O)",
                            (false, true) => "Open it",
                        }
                        .into(),
                        enabled: true,
                    }
                },
            ]);
            let look = DoorLook {
                art: door.art.clone(),
                animation: door.animation,
                sound: door.sound,
            };
            panel.widgets.extend(image_widgets("sel-", &look, picked));
            if door.kind != DoorKind::Window {
                panel.widgets.extend(sound_widgets(
                    "sel-sound",
                    door.sound,
                    door.opaque.unknown(Door::SOUND),
                ));
            }
            if look.art.is_some() {
                if door.kind != DoorKind::Window {
                    panel.widgets.extend(direction_buttons(&door.animation));
                }
                panel.widgets.push(Widget::Button {
                    id: "sel-preview".into(),
                    label: "Preview opening".into(),
                    enabled: door.kind != DoorKind::Window,
                });
            }
        }
        panel
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Menu { id, index } if id == "kind" && *index < KINDS.len() => {
                self.kind = *index;
            }
            PanelEvent::Menu { id, index } if id == "sel-kind" => {
                let (Some(&(kind, _)), Some(door)) = (KINDS.get(*index), cx.selection.door())
                else {
                    return;
                };
                let result = doors::edit_door(cx.editor, door, |d| d.kind = kind);
                cx.say(match result {
                    Ok(()) => "Door changed".to_string(),
                    Err(e) => format!("Could not change the door: {e}"),
                });
            }
            PanelEvent::Button { id } if id == "toggle" => Self::toggle(cx),
            PanelEvent::Button { id } if id == "repair" => Self::repair(cx),
            // New doors' look.
            PanelEvent::Drop { id, asset, .. } if id == "image" => {
                self.look.art = Some(asset.clone());
            }
            PanelEvent::Button { id } if id == "use" => {
                self.look.art = cx.picked_asset.cloned();
            }
            PanelEvent::Button { id } if id == "none" => self.look.art = None,
            PanelEvent::Menu { id, index } if id == "opens" => {
                if let Some(o) = OPENS.get(*index) {
                    self.look.animation.style = o.0;
                }
            }
            PanelEvent::Menu { id, index } if id == "leaves" => {
                self.look.animation.double = *index == 1;
            }
            PanelEvent::Menu { id, index } if id == "sound" => {
                self.look.sound = sound_at(*index);
            }
            PanelEvent::Button { id } if id == "sound-play" => {
                *cx.preview_sound = self.look.sound;
            }
            PanelEvent::Button { id } if id == "sel-sound-play" => {
                let sound = cx
                    .selection
                    .door()
                    .and_then(|d| cx.scene().door(d))
                    .and_then(|d| d.sound);
                *cx.preview_sound = sound;
            }
            // Picking any other entry replaces a sound from the file
            // MapSloth doesn't know (ADR-0089); picking that one keeps it.
            PanelEvent::Menu { id, index } if id == "sel-sound" && *index != KEPT_SOUND => {
                let sound = sound_at(*index);
                if let Some(id) = cx.selection.door() {
                    let result = doors::edit_door(cx.editor, id, |d| d.set_sound(sound));
                    cx.say(match result {
                        Ok(()) => "Door changed".to_string(),
                        Err(e) => format!("Could not change the door: {e}"),
                    });
                }
            }
            // The selected door's look.
            PanelEvent::Drop { id, asset, .. } if id == "sel-image" => {
                let art = Some(asset.clone());
                Self::edit_selected(cx, |l| l.art = art);
            }
            PanelEvent::Button { id } if id == "sel-use" => {
                let art = cx.picked_asset.cloned();
                Self::edit_selected(cx, |l| l.art = art);
            }
            PanelEvent::Button { id } if id == "sel-none" => {
                Self::edit_selected(cx, |l| l.art = None);
            }
            PanelEvent::Menu { id, index } if id == "sel-opens" => {
                if let Some(&(style, _)) = OPENS.get(*index) {
                    Self::edit_selected(cx, |l| l.animation.style = style);
                    Self::preview(cx);
                }
            }
            PanelEvent::Menu { id, index } if id == "sel-leaves" => {
                let double = *index == 1;
                Self::edit_selected(cx, |l| l.animation.double = double);
                Self::preview(cx);
            }
            PanelEvent::Button { id } if id == "sel-preview" => Self::preview(cx),
            PanelEvent::Button { id } if id == "sel-hinge" => {
                Self::edit_selected(cx, |l| {
                    l.animation.hinge = match l.animation.hinge {
                        Hinge::Start => Hinge::End,
                        Hinge::End => Hinge::Start,
                    };
                });
                Self::preview(cx);
            }
            PanelEvent::Button { id } if id == "sel-side" => {
                Self::edit_selected(cx, |l| {
                    l.animation.side = match l.animation.side {
                        SwingSide::Right => SwingSide::Left,
                        SwingSide::Left => SwingSide::Right,
                    };
                });
                Self::preview(cx);
            }
            _ => {}
        }
    }

    fn asset_category(&self) -> &str {
        "portals"
    }

    // Like the Wall tool: a clicked asset is the image of new doors.
    fn asset_picked(&mut self, cx: &mut ToolContext, asset: &ContentHash) -> Handled {
        self.look.art = Some(asset.clone());
        cx.say(cx.view().says(
            "New doors get this image – click a wall to put one in",
            "New doors get this image – tap a wall to put one in",
        ));
        Handled::Yes
    }

    fn settings(&self) -> ToolSettings {
        let mut s: ToolSettings = [
            ("kind".to_string(), self.kind.to_string()),
            ("double".to_string(), self.look.animation.double.to_string()),
            (
                "opens".to_string(),
                OPENS
                    .iter()
                    .position(|o| o.0 == self.look.animation.style)
                    .unwrap_or_default()
                    .to_string(),
            ),
        ]
        .into();
        if let Some(art) = &self.look.art {
            s.insert("image".into(), art.as_str().into());
        }
        if let Some(sound) = self.look.sound {
            s.insert("sound".into(), sound.key().into());
        }
        s
    }

    fn restore(&mut self, settings: &ToolSettings) {
        if let Some(kind) = settings
            .get("kind")
            .and_then(|k| k.parse::<usize>().ok())
            .filter(|k| *k < KINDS.len())
        {
            self.kind = kind;
        }
        self.look = DoorLook {
            art: settings.get("image").and_then(|a| ContentHash::parse(a)),
            animation: DoorAnimation {
                style: settings
                    .get("opens")
                    .and_then(|o| o.parse::<usize>().ok())
                    .and_then(|i| OPENS.get(i))
                    .map_or_else(Default::default, |o| o.0),
                double: settings.get("double").is_some_and(|d| d == "true"),
                ..DoorAnimation::default()
            },
            sound: settings.get("sound").and_then(|s| DoorSound::from_key(s)),
        };
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{door::DoorKind, opaque::Opaque};

    use super::*;
    use crate::testing::Harness;

    fn only_door(h: &Harness) -> DoorId {
        let mut doors = h.scene().level_doors();
        let d = doors.next().expect("a door");
        assert!(doors.next().is_none(), "only one door");
        d.id
    }

    #[test]
    fn a_click_on_a_wall_puts_a_door_of_the_chosen_kind_into_it() {
        let mut h = Harness::new();
        h.wall(&[(2.0, 5.0), (10.0, 5.0)]);
        let mut tool = DoorTool::default();
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "kind".into(),
                index: 1,
            },
        );
        h.click(&mut tool, 4.3, 5.1);
        let id = only_door(&h);
        let door = h.scene().door(id).unwrap();
        assert_eq!(door.kind, DoorKind::Window);
        let [a, b] = ends(h.scene(), id).unwrap();
        assert_eq!(
            (a, b),
            (Point::new(4.0, 5.0), Point::new(5.0, 5.0)),
            "one cell edge"
        );
        assert_eq!(h.selection.door(), Some(id));
    }

    /// A sound from the file MapSloth doesn't know shows last in the menu
    /// and stays until another is picked, even the VTT's default (ADR-0089).
    #[test]
    fn a_sound_from_the_file_shows_until_another_is_picked() {
        let mut h = Harness::new();
        h.wall(&[(2.0, 5.0), (10.0, 5.0)]);
        let mut tool = DoorTool::default();
        h.click(&mut tool, 4.3, 5.1);
        let id = only_door(&h);
        doors::edit_door(&mut h.editor, id, |d| {
            d.opaque = Opaque::new("{}").with_unknown(Door::SOUND, "dragonGate");
        })
        .unwrap();
        h.selection.set_door(Some(id));
        let menu = |h: &Harness, tool: &DoorTool| {
            h.panel(tool)
                .widgets
                .into_iter()
                .find_map(|w| match w {
                    Widget::Menu {
                        id,
                        options,
                        selected,
                    } if id == "sel-sound" => Some((options, selected)),
                    _ => None,
                })
                .expect("the selected door's sound menu")
        };
        let (options, selected) = menu(&h, &tool);
        assert_eq!(options[selected], "Sound: dragonGate (from the file)");
        let pick = |h: &mut Harness, tool: &mut DoorTool, index| {
            h.panel_event(
                tool,
                PanelEvent::Menu {
                    id: "sel-sound".into(),
                    index,
                },
            );
        };
        pick(&mut h, &mut tool, selected);
        let door = |h: &Harness| h.scene().door(id).unwrap().clone();
        assert_eq!(door(&h).opaque.unknown(Door::SOUND), Some("dragonGate"));
        pick(&mut h, &mut tool, 0);
        assert_eq!(door(&h).sound, None);
        assert_eq!(door(&h).opaque.unknown(Door::SOUND), None, "replaced");
        assert_eq!(menu(&h, &tool).1, 0);
        h.editor.undo().unwrap();
        assert_eq!(
            door(&h).opaque.unknown(Door::SOUND),
            Some("dragonGate"),
            "undone"
        );
    }

    #[test]
    fn new_doors_get_the_chosen_sound_and_the_selected_one_its_own() {
        let mut h = Harness::new();
        h.wall(&[(2.0, 5.0), (10.0, 5.0)]);
        let mut tool = DoorTool::default();
        let index = |s: DoorSound| DoorSound::ALL.iter().position(|a| *a == s).unwrap() + 1;
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "sound".into(),
                index: index(DoorSound::WoodCreaky),
            },
        );
        h.click(&mut tool, 4.3, 5.1);
        let id = only_door(&h);
        assert_eq!(
            h.scene().door(id).unwrap().sound,
            Some(DoorSound::WoodCreaky)
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "sel-sound".into(),
                index: index(DoorSound::Metal),
            },
        );
        assert_eq!(h.scene().door(id).unwrap().sound, Some(DoorSound::Metal));
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "sel-sound-play".into(),
            },
        );
        assert_eq!(h.preview_sound, Some(DoorSound::Metal), "the host plays it");
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "sel-sound".into(),
                index: 0,
            },
        );
        assert_eq!(h.scene().door(id).unwrap().sound, None, "the VTT's default");
        // Kept for next time.
        let mut again = DoorTool::default();
        again.restore(&tool.settings());
        assert_eq!(again.look.sound, Some(DoorSound::WoodCreaky));
    }

    #[test]
    fn a_door_image_comes_from_the_library_and_opens_as_chosen() {
        let image = ContentHash::parse(&format!("sha256-{}", "d".repeat(64))).unwrap();
        let mut h = Harness::new();
        h.wall(&[(2.0, 5.0), (10.0, 5.0)]);
        let mut tool = DoorTool::default();
        assert_eq!(tool.asset_category(), "portals");
        tool.asset_picked(&mut h.cx(), &image);
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "opens".into(),
                index: 1,
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "leaves".into(),
                index: 1,
            },
        );
        h.click(&mut tool, 4.3, 5.1);
        let id = only_door(&h);
        let door = h.scene().door(id).unwrap().clone();
        assert_eq!(door.art, Some(image.clone()));
        assert_eq!(
            door.animation,
            DoorAnimation {
                style: OpenStyle::Slide,
                double: true,
                ..DoorAnimation::default()
            }
        );
        // The selected door changes on its own; new doors keep theirs.
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "sel-opens".into(),
                index: 4,
            },
        );
        assert_eq!(h.preview_door, Some(id), "a new way of opening plays");
        h.preview_door = None;
        assert!(
            h.panel(&tool).widgets.iter().any(
                |w| matches!(w, Widget::Button { id, enabled: true, .. } if id == "sel-preview")
            )
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "sel-preview".into(),
            },
        );
        assert_eq!(h.preview_door, Some(id), "previewed on request");
        // Swivel has no direction to set; a single swinging door has two.
        let has = |h: &Harness, tool: &DoorTool, button: &str| {
            h.panel(tool)
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::Button { id, .. } if id == button))
        };
        assert!(!has(&h, &tool, "sel-hinge"));
        for (id, index) in [("sel-opens", 0), ("sel-leaves", 0)] {
            h.panel_event(
                &mut tool,
                PanelEvent::Menu {
                    id: id.into(),
                    index,
                },
            );
        }
        h.preview_door = None;
        assert!(has(&h, &tool, "sel-hinge") && has(&h, &tool, "sel-side"));
        for id in ["sel-hinge", "sel-side"] {
            h.panel_event(&mut tool, PanelEvent::Button { id: id.into() });
        }
        let a = h.scene().door(id).unwrap().animation;
        assert_eq!((a.hinge, a.side), (Hinge::End, SwingSide::Left));
        assert_eq!(h.preview_door, Some(id), "the new way plays");
        assert_eq!(
            h.scene().door(id).unwrap().state,
            DoorState::Closed,
            "its state stays"
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "sel-none".into(),
            },
        );
        let door = h.scene().door(id).unwrap();
        assert_eq!(
            (door.art.clone(), door.animation.style),
            (None, OpenStyle::Swing)
        );
        assert_eq!(tool.look.art, Some(image));
        // Kept for the next start.
        let mut restored = DoorTool::default();
        restored.restore(&tool.settings());
        assert_eq!(restored.look, tool.look);
    }

    #[test]
    fn clicking_a_door_selects_it_and_the_panel_opens_and_closes_it() {
        let mut h = Harness::new();
        h.wall(&[(2.0, 5.0), (10.0, 5.0)]);
        let mut tool = DoorTool::default();
        h.click(&mut tool, 4.5, 5.0);
        let id = only_door(&h);
        h.selection.clear_element();
        let steps = h.editor.undo_label().map(str::to_string);
        h.click(&mut tool, 4.5, 5.0);
        assert_eq!(h.selection.door(), Some(id));
        assert_eq!(h.scene().door(id).unwrap().state, DoorState::Closed);
        assert_eq!(h.editor.undo_label().map(str::to_string), steps, "no edit");
        let toggle = PanelEvent::Button {
            id: "toggle".into(),
        };
        h.panel_event(&mut tool, toggle.clone());
        assert_eq!(h.scene().door(id).unwrap().state, DoorState::Open);
        h.panel_event(&mut tool, toggle.clone());
        assert_eq!(h.scene().door(id).unwrap().state, DoorState::Closed);
        // Broken, it stays open until repaired (ADR-0070).
        doors::break_door(&mut h.editor, id).unwrap();
        h.panel_event(&mut tool, toggle);
        assert_eq!(h.scene().door(id).unwrap().state, DoorState::Broken);
        assert!(
            h.panel(&tool)
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::Button { id, .. } if id == "repair"))
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "repair".into(),
            },
        );
        assert_eq!(h.scene().door(id).unwrap().state, DoorState::Closed);
    }

    #[test]
    fn the_menus_set_new_doors_and_the_selected_one_apart() {
        let mut h = Harness::new();
        h.wall(&[(2.0, 5.0), (10.0, 5.0)]);
        let mut tool = DoorTool::default();
        h.click(&mut tool, 4.5, 5.0);
        let id = only_door(&h);
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "sel-kind".into(),
                index: 2,
            },
        );
        assert_eq!(h.scene().door(id).unwrap().kind, DoorKind::Secret);
        assert_eq!(tool.kind, 0, "new doors unchanged");
    }

    #[test]
    fn dragging_a_selected_doors_end_resizes_it_in_one_undo_step() {
        let mut h = Harness::new();
        h.wall(&[(2.0, 5.0), (10.0, 5.0)]);
        let mut tool = DoorTool::default();
        h.click(&mut tool, 4.5, 5.0);
        let id = only_door(&h);
        h.drag_from(&mut tool, (5.0, 5.0), (7.0, 5.0));
        assert_eq!(ends(h.scene(), id).unwrap()[1], Point::new(7.0, 5.0));
        assert!(h.status.starts_with("Door 15 ft wide"), "{}", h.status);
        assert!(h.editor.undo().unwrap());
        assert_eq!(ends(h.scene(), id).unwrap()[1], Point::new(5.0, 5.0));
    }

    #[test]
    fn the_new_door_kind_is_kept_between_sessions() {
        let mut tool = DoorTool {
            kind: 3,
            ..DoorTool::default()
        };
        let mut restored = DoorTool::default();
        restored.restore(&tool.settings());
        assert_eq!(restored.kind, 3);
        tool.restore(&[("kind".to_string(), "99".to_string())].into());
        assert_eq!(tool.kind, 3, "out of range is ignored");
    }
}
