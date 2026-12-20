//! Scenarios of switching tools and routing input to them.

use std::{cell::RefCell, rc::Rc};

use mapsloth_application::selection::Element;
use mapsloth_domain::{
    color::Color,
    door::DoorSound,
    geometry::Point,
    id::{DoorId, LightId},
};
use mapsloth_plugin_api::{
    Handled, Modifiers, Panel, PanelEvent, PointerEvent, PointerPhase, Tool, ToolContext, ToolKey,
    ToolView, Widget,
};

use crate::{Event, Intent, PointerInput, SELECT_TOOL, tests::Fixture};

type Log = Rc<RefCell<Vec<String>>>;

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
}

impl Probe {
    fn new(id: &'static str, key: char, log: &Log) -> Self {
        Self {
            id,
            key,
            log: Rc::clone(log),
            panel: false,
            lights: false,
            prefabs: false,
        }
    }

    fn note(&self, what: impl std::fmt::Display) {
        self.log.borrow_mut().push(format!("{}:{what}", self.id));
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
        panel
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
/// (4) taking prefabs; the Select tool active.
fn fixture() -> (Fixture, Log) {
    let log = Log::default();
    let mut wall = Probe::new("mapsloth.wall", '2', &log);
    wall.panel = true;
    let mut light = Probe::new("mapsloth.light", '3', &log);
    light.lights = true;
    let mut stamp = Probe::new("mapsloth.stamp", '4', &log);
    stamp.prefabs = true;
    let tools: Vec<Box<dyn Tool>> = vec![
        Box::new(Probe::new(SELECT_TOOL, '1', &log)),
        Box::new(wall),
        Box::new(light),
        Box::new(stamp),
    ];
    let mut f = Fixture::with_tools(tools);
    f.send(Intent::SelectTool(SELECT_TOOL.into()));
    log.borrow_mut().clear();
    (f, log)
}

fn taken(log: &Log) -> Vec<String> {
    std::mem::take(&mut *log.borrow_mut())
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
    assert_eq!(f.dispatch(Intent::LeaveTool).0, Handled::Yes);
    assert!(f.session.in_select());
    assert_eq!(f.dispatch(Intent::LeaveTool).0, Handled::No);
}

#[test]
fn switching_keeps_only_the_selection_the_new_tool_works_on() {
    let (mut f, _) = fixture();
    f.selection.select_element(Element::Light(LightId(3)));
    f.send(Intent::SelectTool("mapsloth.light".into()));
    assert_eq!(
        f.selection.light(),
        Some(LightId(3)),
        "the Light tool edits it"
    );
    f.send(Intent::SelectTool("mapsloth.wall".into()));
    assert_eq!(f.selection.element(), None);
}

#[test]
fn the_pointer_reaches_the_active_tool_in_grid_units() {
    let (mut f, log) = fixture();
    let input = PointerInput {
        phase: PointerPhase::Press,
        screen: Point::new(320.0, 240.0),
        shift: false,
        ctrl: false,
    };
    f.send(Intent::Pointer(input));
    let camera = f.camera.expect("the first event fits the view");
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
        vec![
            Event::PreviewDoor(DoorId(7)),
            Event::PreviewSound(DoorSound::SlidingWood)
        ]
    );
    assert_eq!(taken(&log).len(), 2);
}

#[test]
fn the_select_tool_shows_the_panel_of_the_tool_editing_the_selection() {
    let (mut f, log) = fixture();
    f.camera = Some(Default::default());
    f.selection.select_element(Element::Light(LightId(3)));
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
    }));
    assert_eq!(taken(&log)[0], "mapsloth.light:deactivate");
}

#[test]
fn typed_numbers_reach_the_tool_as_a_finished_slider_drag() {
    let (mut f, log) = fixture();
    f.camera = Some(Default::default());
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
fn colours_and_wheels_the_tool_does_not_take_go_back_to_the_ui() {
    let (mut f, _) = fixture();
    assert_eq!(f.dispatch(Intent::PickColor(None)).0, Handled::No);
    let wheel = Intent::ToolWheel {
        delta: 1.0,
        modifiers: Modifiers::default(),
    };
    assert_eq!(f.dispatch(wheel).0, Handled::No);
}

#[test]
fn another_map_drops_the_tools_drafts() {
    let (mut f, log) = fixture();
    f.send(Intent::NewMap(Point::new(5.0, 5.0)));
    f.send(Intent::ToolKey(ToolKey::Escape));
    let log = taken(&log);
    assert_eq!(
        log.iter().filter(|l| l.ends_with(":deactivate")).count(),
        4,
        "every tool: {log:?}"
    );
}
