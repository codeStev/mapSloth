//! Scenarios of switching tools and routing input to them.

use std::sync::{Arc, Mutex};

use mapsloth_application::selection::{Element, SelectionColor};
use mapsloth_domain::{
    color::Color,
    door::DoorSound,
    geometry::Point,
    id::{DoorId, LightId, ObjectId},
    scene::ContentHash,
};
use mapsloth_plugin_api::{
    Drops, Handled, Modifiers, Panel, PanelEvent, PointerEvent, PointerKind, PointerPhase, Tool,
    ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::{Event, Intent, PointerInput, SELECT_TOOL, tests::Fixture};

type Log = Arc<Mutex<Vec<String>>>;

/// A tool that writes down what it gets.
struct Probe {
    id: &'static str,
    key: char,
    log: Log,
    /// Shows a panel with a number widget `n` (scale 2).
    panel: bool,
    /// Its panel edits selected lights (it inspects them).
    lights: bool,
    prefabs: bool,
    /// Works with assets picked in the library.
    takes_assets: bool,
    /// Its panel takes assets dropped from the library.
    drops: bool,
    /// Says what a palette colour does in it.
    colors: bool,
    /// Options it keeps in the settings file.
    kept: ToolSettings,
}

impl Probe {
    fn new(id: &'static str, key: char, log: &Log) -> Self {
        Self {
            id,
            key,
            log: Arc::clone(log),
            panel: false,
            lights: false,
            prefabs: false,
            takes_assets: false,
            drops: false,
            colors: false,
            kept: ToolSettings::new(),
        }
    }

    fn note(&self, what: impl std::fmt::Display) {
        self.log.lock().unwrap().push(format!("{}:{what}", self.id));
    }
}

impl Tool for Probe {
    fn id(&self) -> &str {
        self.id
    }
    fn name(&self) -> &str {
        self.id
    }
    fn shortcut(&self) -> Option<char> {
        Some(self.key)
    }
    fn hint(&self) -> &str {
        ""
    }
    fn inspects(&self, element: Element) -> bool {
        self.lights && matches!(element, Element::Light(_))
    }
    fn takes_prefabs(&self) -> bool {
        self.prefabs
    }
    fn keeps_objects(&self) -> bool {
        self.prefabs
    }
    fn activate(&mut self, _: &mut ToolContext) {
        self.note("activate");
    }
    fn deactivate(&mut self, _: &mut ToolContext) {
        self.note("deactivate");
    }
    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        self.note(format!("{:?} {:?}", event.phase, event.world));
        cx.say("pointed");
    }
    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        self.note(format!("{key:?}"));
        // The Wall tool cancels its draft.
        if key == ToolKey::Escape && self.panel {
            cx.say("Draft dropped");
            return Handled::Yes;
        }
        // The Select tool saves the selection as a stamp.
        if key == ToolKey::Delete {
            *cx.saved_prefab = Some("crate".into());
        }
        if key == ToolKey::Enter {
            *cx.preview_door = Some(DoorId(7));
            *cx.preview_sound = Some(DoorSound::SlidingWood);
            Handled::Yes
        } else {
            Handled::No
        }
    }
    fn panel(&self, _: &ToolView) -> Panel {
        let mut panel = Panel::default();
        if self.panel || self.lights {
            panel.widgets.push(Widget::Number {
                id: "n".into(),
                label: String::new(),
                min: 0.0,
                max: 10.0,
                limit: 50.0,
                value: 1.0,
                scale: 2.0,
                unit: String::new(),
            });
        }
        if self.drops {
            panel.widgets.push(Widget::Assets {
                id: "slots".into(),
                items: Vec::new(),
                empty: String::new(),
                removable: false,
                drops: Drops::Widget,
            });
        }
        panel
    }
    fn color_target(&self, _: &ToolView) -> Option<String> {
        self.colors.then(|| "A colour tints the wall".into())
    }
    fn asset_picked(&mut self, _: &mut ToolContext, _: &ContentHash) -> Handled {
        self.note("asset");
        if self.takes_assets {
            Handled::Yes
        } else {
            Handled::No
        }
    }
    fn settings(&self) -> ToolSettings {
        self.kept.clone()
    }
    fn restore(&mut self, settings: &ToolSettings) {
        self.kept = settings.clone();
    }
    fn asset_category(&self) -> &str {
        if self.takes_assets { "objects" } else { "" }
    }
    fn panel_event(&mut self, _: &mut ToolContext, event: &PanelEvent) {
        self.note(format!("{event:?}"));
    }
    fn color_picked(&mut self, _: &mut ToolContext, color: Option<Color>) -> Handled {
        self.note(format!("{color:?}"));
        Handled::No
    }
    fn prefab_picked(&mut self, _: &mut ToolContext, key: &str) {
        self.note(format!("prefab {key}"));
    }
}

/// Select (1), Wall (2) with a panel, Light (3) inspecting lights, Stamp
/// (4) taking prefabs, Place (5) taking assets, Scatter (6) taking drops;
/// the Select tool active.
fn fixture() -> (Fixture, Log) {
    let log = Log::default();
    let mut wall = Probe::new("mapsloth.wall", '2', &log);
    wall.panel = true;
    wall.colors = true;
    wall.kept = ToolSettings::from([("thickness".to_string(), "2".to_string())]);
    let mut place = Probe::new("mapsloth.place", '5', &log);
    place.takes_assets = true;
    let mut scatter = Probe::new("mapsloth.scatter", '6', &log);
    scatter.drops = true;
    let mut light = Probe::new("mapsloth.light", '3', &log);
    light.lights = true;
    let mut stamp = Probe::new("mapsloth.stamp", '4', &log);
    stamp.prefabs = true;
    let tools: Vec<Box<dyn Tool>> = vec![
        Box::new(Probe::new(SELECT_TOOL, '1', &log)),
        Box::new(wall),
        Box::new(light),
        Box::new(stamp),
        Box::new(place),
        Box::new(scatter),
    ];
    let mut f = Fixture::with_tools(tools);
    f.send(Intent::SelectTool(SELECT_TOOL.into()));
    log.lock().unwrap().clear();
    (f, log)
}

fn taken(log: &Log) -> Vec<String> {
    std::mem::take(&mut *log.lock().unwrap())
}

#[test]
fn switching_deactivates_the_old_tool_and_activates_the_new_one() {
    let (mut f, log) = fixture();
    assert_eq!(f.session.active_tool().unwrap().id, SELECT_TOOL);
    let (handled, _) = f.dispatch(Intent::ToolShortcut('2'));
    assert_eq!(handled, Handled::Yes);
    assert_eq!(
        taken(&log),
        ["mapsloth.select:deactivate", "mapsloth.wall:activate"]
    );
    let (again, _) = f.dispatch(Intent::SelectTool("mapsloth.wall".into()));
    assert_eq!(again, Handled::No, "already active");
    assert_eq!(f.dispatch(Intent::ToolShortcut('9')).0, Handled::No);
    assert_eq!(
        f.dispatch(Intent::SelectTool(SELECT_TOOL.into())).0,
        Handled::Yes
    );
    assert!(f.session.in_select());
}

#[test]
fn switching_keeps_only_the_selection_the_new_tool_works_on() {
    let (mut f, _) = fixture();
    f.session
        .selection_mut()
        .select_element(Element::Light(LightId(3)));
    f.send(Intent::SelectTool("mapsloth.light".into()));
    assert_eq!(
        f.session.selection_mut().light(),
        Some(LightId(3)),
        "the Light tool edits it"
    );
    f.send(Intent::SelectTool("mapsloth.wall".into()));
    assert_eq!(f.session.selection_mut().element(), None);
}

#[test]
fn the_pointer_reaches_the_active_tool_in_grid_units() {
    let (mut f, log) = fixture();
    let input = PointerInput {
        phase: PointerPhase::Press,
        screen: Point::new(320.0, 240.0),
        shift: false,
        ctrl: false,
        pressure: None,
        kind: PointerKind::Mouse,
    };
    f.send(Intent::Pointer(input));
    let camera = f.session.camera().expect("the first event fits the view");
    let world = camera.screen_to_world(input.screen, Point::new(640.0, 480.0));
    assert_eq!(
        taken(&log),
        [format!("mapsloth.select:Press {world:?}")],
        "the map's middle"
    );
    assert_eq!(f.session.take_status().as_deref(), Some("pointed"));
}

#[test]
fn keys_the_tool_uses_can_preview_doors_and_sounds() {
    let (mut f, log) = fixture();
    assert_eq!(f.dispatch(Intent::ToolKey(ToolKey::Escape)).0, Handled::No);
    let (handled, events) = f.dispatch(Intent::ToolKey(ToolKey::Enter));
    assert_eq!(handled, Handled::Yes);
    assert_eq!(
        events,
        vec![Event::PreviewSound(DoorSound::SlidingWood)],
        "the door preview plays in the map view itself"
    );
    assert_eq!(taken(&log).len(), 2);
}

#[test]
fn the_select_tool_shows_the_panel_of_the_tool_editing_the_selection() {
    let (mut f, log) = fixture();
    *f.session.camera_mut() = Some(Default::default());
    f.session
        .selection_mut()
        .select_element(Element::Light(LightId(3)));
    let (handled, _) = f.dispatch(Intent::Panel(PanelEvent::Button { id: "b".into() }));
    assert_eq!(handled, Handled::Yes);
    assert_eq!(
        taken(&log),
        [r#"mapsloth.light:Button { id: "b" }"#],
        "the Light tool's panel shows"
    );
    // A press in the Select tool lets the Light tool finish its typing.
    f.send(Intent::Pointer(PointerInput {
        phase: PointerPhase::Press,
        screen: Point::new(0.0, 0.0),
        shift: false,
        ctrl: false,
        pressure: None,
        kind: PointerKind::Mouse,
    }));
    assert_eq!(taken(&log)[0], "mapsloth.light:deactivate");
}

#[test]
fn typed_numbers_reach_the_tool_as_a_finished_slider_drag() {
    let (mut f, log) = fixture();
    *f.session.camera_mut() = Some(Default::default());
    f.send(Intent::SelectTool("mapsloth.wall".into()));
    taken(&log);
    let typed = Intent::PanelNumber {
        id: "n".into(),
        text: "7".into(),
    };
    assert_eq!(f.dispatch(typed).0, Handled::Yes);
    assert_eq!(
        taken(&log),
        [
            r#"mapsloth.wall:Slider { id: "n", value: 3.5 }"#,
            r#"mapsloth.wall:SliderDone { id: "n" }"#
        ],
        "the shown value divided by the scale"
    );
    let wrong = Intent::PanelNumber {
        id: "n".into(),
        text: "seven".into(),
    };
    assert_eq!(f.dispatch(wrong).0, Handled::No);
    assert_eq!(f.session.take_status().as_deref(), Some("Enter a number"));
    assert!(taken(&log).is_empty());
}

#[test]
fn a_picked_stamp_switches_to_the_tool_that_stamps() {
    let (mut f, log) = fixture();
    assert_eq!(
        f.dispatch(Intent::PickPrefab("cart".into())).0,
        Handled::Yes
    );
    assert_eq!(f.session.active_tool().unwrap().id, "mapsloth.stamp");
    assert_eq!(taken(&log).last().unwrap(), "mapsloth.stamp:prefab cart");
}

#[test]
fn colours_and_wheels_the_tool_does_not_take_go_elsewhere() {
    let (mut f, log) = fixture();
    let red = Color::from_hex("#ff0000");
    f.send(Intent::PickColor(red));
    assert_eq!(
        taken(&log),
        ["mapsloth.select:Some(Color { r: 255, g: 0, b: 0, a: 255 })"]
    );
    assert_eq!(f.session.color(), red, "for new objects");
    let marked = f.look(|session, view| session.palette_color(view));
    assert_eq!(marked, SelectionColor::One(red), "marked in the palette");
    let wheel = Intent::ToolWheel {
        delta: 1.0,
        modifiers: Modifiers::default(),
    };
    assert_eq!(f.dispatch(wheel).0, Handled::No, "the UI zooms");
}

#[test]
fn another_map_drops_the_tools_drafts() {
    let (mut f, log) = fixture();
    f.send(Intent::NewMap(Point::new(5.0, 5.0)));
    f.send(Intent::ToolKey(ToolKey::Escape));
    let log = taken(&log);
    assert_eq!(
        log.iter().filter(|l| l.ends_with(":deactivate")).count(),
        6,
        "every tool: {log:?}"
    );
}

#[test]
fn undo_lets_the_tools_finish_an_open_edit_first() {
    let (mut f, log) = fixture();
    *f.session.camera_mut() = Some(Default::default());
    f.session
        .selection_mut()
        .select_element(Element::Light(LightId(3)));
    f.send(Intent::Undo);
    assert!(taken(&log).is_empty(), "nothing open: drafts stay");
    // (Undo dropped the light from the selection: it isn't on the map.)
    f.session
        .selection_mut()
        .select_element(Element::Light(LightId(3)));
    f.session
        .document_mut()
        .editor_mut()
        .begin_transaction("typing");
    f.send(Intent::Undo);
    assert_eq!(
        taken(&log),
        ["mapsloth.select:deactivate", "mapsloth.light:deactivate"],
        "the active tool and the one editing the selection"
    );
}

#[test]
fn a_picked_asset_stays_with_a_tool_that_uses_it_or_takes_drops() {
    let (mut f, log) = fixture();
    *f.session.camera_mut() = Some(Default::default());
    let asset = ContentHash::parse(&format!("sha256-{}", "b".repeat(64))).unwrap();
    let pick = |f: &mut Fixture| f.dispatch(Intent::PickAsset(asset.clone())).0;
    assert_eq!(pick(&mut f), Handled::No, "the UI switches to placing it");
    f.send(Intent::SelectTool("mapsloth.place".into()));
    assert_eq!(pick(&mut f), Handled::Yes);
    f.send(Intent::SelectTool("mapsloth.scatter".into()));
    taken(&log);
    assert_eq!(pick(&mut f), Handled::Yes, "to be dragged onto its panel");
    assert_eq!(taken(&log), ["mapsloth.scatter:asset"]);
}

#[test]
fn the_palette_line_says_what_a_colour_does_now() {
    let (mut f, _) = fixture();
    *f.session.camera_mut() = Some(Default::default());
    let hint = |f: &Fixture| f.look(|session, view| session.palette_hint(view));
    assert_eq!(hint(&f), "A colour is for new objects");
    f.session.selection_mut().set([ObjectId(1)]);
    assert_eq!(
        hint(&f),
        "A colour recolours the selected object and new ones"
    );
    f.session.selection_mut().set([ObjectId(1), ObjectId(2)]);
    assert_eq!(
        hint(&f),
        "A colour recolours the 2 selected objects and new ones"
    );
    f.session
        .selection_mut()
        .select_element(Element::Light(LightId(3)));
    assert_eq!(hint(&f), "A colour recolours the selected light");
    f.send(Intent::SelectTool("mapsloth.wall".into()));
    assert_eq!(hint(&f), "A colour tints the wall", "the tool's own");
}

#[test]
fn tool_options_go_to_the_settings_file_and_come_back() {
    let (mut f, _) = fixture();
    let saved = f.session.tool_settings();
    assert_eq!(
        saved.keys().collect::<Vec<_>>(),
        ["mapsloth.wall"],
        "only tools with options"
    );
    let mut changed = saved.clone();
    changed
        .get_mut("mapsloth.wall")
        .unwrap()
        .insert("thickness".into(), "5".into());
    f.session.restore_tool_settings(&changed);
    assert_eq!(f.session.tool_settings(), changed);
}

#[test]
fn a_stamp_picked_in_the_stamp_tool_stays_there() {
    let (mut f, log) = fixture();
    f.send(Intent::PickPrefab("cart".into()));
    taken(&log);
    f.send(Intent::PickPrefab("barrel".into()));
    assert_eq!(
        taken(&log),
        ["mapsloth.stamp:prefab barrel"],
        "not switched to again"
    );
}

/// The tabs the library was asked to show: whether it is the Stamps tab.
fn tabs(events: &[Event]) -> Vec<bool> {
    let shown = |e: &Event| match e {
        Event::ShowStamps(shown) => Some(*shown),
        _ => None,
    };
    events.iter().filter_map(shown).collect()
}

#[test]
fn the_library_shows_the_tab_the_tool_picks_from() {
    let (mut f, _) = fixture();
    let mut chosen = |id: &str| tabs(&f.send(Intent::SelectTool(id.into())));
    assert_eq!(chosen("mapsloth.stamp"), [true]);
    assert_eq!(chosen(SELECT_TOOL), [], "it picks nothing: the tab stays");
    assert_eq!(chosen("mapsloth.place"), [false]);
}

#[test]
fn a_stamp_just_saved_is_picked_when_the_stamp_tool_comes_up() {
    let picks = |select: Option<ObjectId>| {
        let (mut f, log) = fixture();
        f.send(Intent::ToolKey(ToolKey::Delete));
        taken(&log);
        if let Some(id) = select {
            f.session.selection_mut().set([id]);
        }
        f.send(Intent::SelectTool("mapsloth.stamp".into()));
        let picked = taken(&log).contains(&"mapsloth.stamp:prefab crate".to_string());
        f.send(Intent::SelectTool(SELECT_TOOL.into()));
        taken(&log);
        f.send(Intent::SelectTool("mapsloth.stamp".into()));
        let again = taken(&log).contains(&"mapsloth.stamp:prefab crate".to_string());
        (picked, again)
    };
    assert_eq!(picks(None), (true, false), "once");
    assert_eq!(
        picks(Some(ObjectId(9))),
        (false, false),
        "something else is selected: that is what gets saved next"
    );
}

#[test]
fn without_an_active_tool_input_goes_back_to_the_ui() {
    let mut f = Fixture::new();
    let pointer = PointerInput {
        phase: PointerPhase::Press,
        screen: Point::new(1.0, 1.0),
        shift: false,
        ctrl: false,
        pressure: None,
        kind: PointerKind::Mouse,
    };
    for intent in [
        Intent::Pointer(pointer),
        Intent::ToolKey(ToolKey::Enter),
        Intent::OpenPrefabTool,
        Intent::PickPrefab("cart".into()),
        Intent::Panel(PanelEvent::Button { id: "b".into() }),
    ] {
        assert_eq!(f.dispatch(intent.clone()).0, Handled::No, "{intent:?}");
    }
    f.send(Intent::Cancel);
    assert_eq!(f.session.take_status().as_deref(), Some("Nothing selected"));
}

#[test]
fn esc_a_tool_uses_tells_how_to_leave_it() {
    let (mut f, _) = fixture();
    f.send(Intent::SelectTool("mapsloth.wall".into()));
    assert_eq!(
        f.dispatch(Intent::Cancel).0,
        Handled::Yes,
        "the draft first"
    );
    assert_eq!(
        f.session.take_status().as_deref(),
        Some("Draft dropped – Esc again leaves the mapsloth.wall tool")
    );
    assert_eq!(f.session.active_tool().unwrap().id, "mapsloth.wall");
}

fn at(phase: PointerPhase, x: f64, y: f64) -> Intent {
    Intent::Pointer(PointerInput {
        phase,
        screen: Point::new(x, y),
        shift: false,
        ctrl: false,
        pressure: None,
        kind: PointerKind::Mouse,
    })
}

/// The wheel's commands, in order.
#[test]
fn what_was_touched_stays_in_view_beside_a_panel_that_opens() {
    let (mut f, _log) = fixture();
    let shown = |f: &Fixture, world: Point| {
        let camera = f.session.camera.expect("the map was drawn");
        (world.x - camera.center.x) * camera.zoom
    };
    // The map is 640 wide; a panel of 200 opens at its right while pressed.
    f.send(at(PointerPhase::Hover, 600.0, 200.0));
    f.send(at(PointerPhase::Press, 600.0, 200.0));
    let touched = f.session.tools.touched.unwrap();
    f.session.map_area_moved(0.0, 640.0, 0.0, 440.0);
    assert!(
        shown(&f, touched) + 220.0 > 440.0,
        "nothing moves under the finger"
    );
    f.session.tools.pressed = false;
    f.session.uncover(440.0);
    assert!(
        (shown(&f, touched) + 220.0 - 376.0).abs() < 1e-6,
        "beside it"
    );
    // What still shows stays where it is.
    f.session.map_area_moved(0.0, 440.0, 0.0, 420.0);
    f.session.tools.touched = Some(Point::new(touched.x - 5.0, touched.y));
    let before = shown(&f, touched) + 210.0;
    f.session.map_area_moved(0.0, 420.0, 0.0, 410.0);
    assert!((shown(&f, touched) + 205.0 - before).abs() < 1e-6);
}

fn offered(f: &Fixture) -> Vec<String> {
    let wheel = f.session.tool_wheel().expect("the wheel is open");
    wheel.entries.into_iter().map(|e| e.command).collect()
}

fn open_wheel(f: &mut Fixture) {
    f.send(Intent::ToggleToolWheel(Point::new(320.0, 240.0)));
}

#[test]
fn the_wheel_offers_the_tools_used_last_first() {
    let (mut f, _) = fixture();
    f.send(Intent::SelectTool("mapsloth.scatter".into()));
    f.send(Intent::SelectTool("mapsloth.wall".into()));
    open_wheel(&mut f);
    assert_eq!(
        offered(&f),
        [
            "tool:mapsloth.scatter",
            "tool:mapsloth.select",
            "tool:mapsloth.light",
            "tool:mapsloth.stamp",
            "tool:mapsloth.place",
            "undo",
            "redo"
        ],
        "used tools, then the others in their order, not the current one"
    );
    let wheel = f.session.tool_wheel().unwrap();
    assert_eq!(wheel.tool, "mapsloth.wall");
    assert!(wheel.entries.iter().all(|e| !e.chosen));
}

#[test]
fn a_press_on_the_wheel_picks_and_the_tool_gets_none_of_it() {
    let (mut f, log) = fixture();
    f.send(Intent::SelectTool("mapsloth.wall".into()));
    open_wheel(&mut f);
    taken(&log);
    // Up from the middle: the tool used last.
    f.send(at(PointerPhase::Hover, 320.0, 180.0));
    let wheel = f.session.tool_wheel().unwrap();
    assert!(wheel.entries[0].chosen);
    f.send(at(PointerPhase::Press, 320.0, 180.0));
    f.send(at(PointerPhase::Drag, 325.0, 180.0));
    f.send(at(PointerPhase::Release, 325.0, 180.0));
    assert_eq!(f.session.active_tool().unwrap().id, SELECT_TOOL);
    assert_eq!(f.session.tool_wheel(), None);
    assert_eq!(
        taken(&log),
        ["mapsloth.wall:deactivate", "mapsloth.select:activate"]
    );
    f.send(at(PointerPhase::Press, 320.0, 180.0));
    assert_eq!(taken(&log).len(), 1, "the next press is the tool's");
}

#[test]
fn the_wheel_closes_without_a_change() {
    let (mut f, log) = fixture();
    let far = at(PointerPhase::Hover, 320.0, 460.0);
    let middle = at(PointerPhase::Press, 322.0, 240.0);
    // Undo, with nothing to undo.
    let nothing = at(PointerPhase::Press, 256.0, 304.0);
    let again = Intent::ToggleToolWheel(Point::new(1.0, 1.0));
    for closing in [far, middle, nothing, again, Intent::Cancel] {
        open_wheel(&mut f);
        f.send(closing.clone());
        assert_eq!(f.session.tool_wheel(), None, "{closing:?}");
        f.send(at(PointerPhase::Release, 322.0, 240.0));
        taken(&log);
        assert_eq!(f.session.active_tool().unwrap().id, SELECT_TOOL);
    }
    open_wheel(&mut f);
    f.send(Intent::Cancel);
    assert_eq!(taken(&log), Vec::<String>::new(), "Esc closes only it");
}

#[test]
fn work_in_the_background_leaves_the_wheel_open() {
    let (mut f, _) = fixture();
    open_wheel(&mut f);
    for own in [
        Intent::Check { force: false },
        Intent::AutosaveTick,
        Intent::Poll,
    ] {
        f.send(own);
    }
    assert!(f.session.tool_wheel().is_some());
    f.send(Intent::Pan(Point::new(5.0, 0.0)));
    assert_eq!(f.session.tool_wheel(), None, "moving the map closes it");
}
