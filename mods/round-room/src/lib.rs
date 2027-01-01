//! Example mod: a tool that draws a round wall.

wit_bindgen::generate!({
    path: "../../crates/mapsloth-mods/wit",
    inline: "
        package example:round-room;
        world round-room {
            import mapsloth:mods/map-edit@1.1.0;
            import mapsloth:mods/canvas@1.1.0;
            export mapsloth:mods/tools@1.1.0;
        }
    ",
    generate_all,
});

use std::{cell::RefCell, f64::consts::TAU};

use exports::mapsloth::mods::tools::{Change, Event, Guest, Key, Phase, Tool};
use mapsloth::mods::{
    canvas::{self, Circle, Look, Number, Shape, Slot, Widget},
    map_edit,
    types::{Blocking, NewWall, Point, Stops},
};

struct RoundRoom;

export!(RoundRoom);

/// What the tool remembers between events.
struct State {
    corners: f64,
    /// The last room's, which a click draws again.
    radius: f64,
    texture: Option<String>,
    middle: Option<Point>,
}

thread_local! {
    static STATE: RefCell<State> = const {
        RefCell::new(State { corners: 24.0, radius: 3.0, texture: None, middle: None })
    };
}

impl Guest for RoundRoom {
    fn list_tools() -> Vec<Tool> {
        vec![Tool {
            id: "round-room".into(),
            name: "Round room".into(),
            hint: "Drag from the middle of the room outwards; a click draws one of the radius set"
                .into(),
            touch_hint:
                "Drag from the middle of the room outwards; a tap draws one of the radius set"
                    .into(),
            icon: "M4 12a8 8 0 1 0 16 0a8 8 0 1 0 -16 0M12 12L18 6".into(),
        }]
    }

    fn handle(_tool: String, event: Event) -> bool {
        STATE.with_borrow_mut(|state| handle(state, event))
    }
}

fn handle(state: &mut State, event: Event) -> bool {
    match event {
        Event::Start => {}
        Event::Stop => state.middle = None,
        Event::Pointer(p) => match (p.phase, state.middle) {
            (Phase::Press, _) => state.middle = Some(p.snapped),
            (Phase::Drag, Some(center)) => {
                let radius = distance(center, p.snapped);
                canvas::draw(&[Shape::Circle(Circle {
                    center,
                    radius,
                    look: Look::Draft,
                })]);
                return true;
            }
            (Phase::Release, Some(middle)) => {
                state.middle = None;
                canvas::draw(&[]);
                let radius = distance(middle, p.snapped);
                if radius >= 0.5 {
                    state.radius = radius;
                }
                build(state, middle);
            }
            _ => return false,
        },
        Event::Key(Key::Cancel) if state.middle.is_some() => {
            state.middle = None;
            canvas::draw(&[]);
        }
        Event::Key(_) => return false,
        Event::Panel((id, change)) => match (id.as_str(), change) {
            ("corners", Change::Number(n)) => state.corners = n.round(),
            ("radius", Change::Number(n)) => state.radius = n,
            ("texture", Change::Asset(asset)) => state.texture = asset,
            _ => return false,
        },
        Event::AssetPicked(asset) => state.texture = Some(asset),
    }
    canvas::show_panel(&panel(state));
    true
}

fn panel(state: &State) -> Vec<Widget> {
    vec![
        Widget::Number(Number {
            id: "corners".into(),
            label: "Corners".into(),
            min: 3.0,
            max: 64.0,
            value: state.corners,
            unit: String::new(),
        }),
        Widget::Number(Number {
            id: "radius".into(),
            label: "Radius".into(),
            min: 0.5,
            max: 50.0,
            value: state.radius,
            unit: String::new(),
        }),
        Widget::Slot(Slot {
            id: "texture".into(),
            label: "Wall texture".into(),
            asset: state.texture.clone(),
        }),
    ]
}

fn distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn build(state: &State, middle: Point) {
    let radius = state.radius;
    let corners = state.corners as u32;
    let corner = |i: u32| {
        let angle = TAU * f64::from(i % corners) / f64::from(corners);
        Point {
            x: middle.x + radius * angle.cos(),
            y: middle.y + radius * angle.sin(),
        }
    };
    let wall = NewWall {
        points: (0..=corners).map(corner).collect(),
        blocks: Blocking {
            movement: Stops::Everything,
            sight: Stops::Everything,
            light: Stops::Everything,
            sound: Stops::Everything,
        },
        texture: state.texture.clone(),
        thickness: None,
        shadow: false,
    };
    match map_edit::add_wall(&wall) {
        Ok(_) => canvas::say("Round room drawn"),
        Err(e) => canvas::say(&format!("Could not draw the room: {e}")),
    }
}
