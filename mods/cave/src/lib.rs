//! Example mod: a tool that digs a cave into the area dragged over.

wit_bindgen::generate!({
    path: "../../crates/mapsloth-mods/wit",
    inline: "
        package example:cave;
        world cave {
            import mapsloth:mods/map-read@1.0.0;
            import mapsloth:mods/map-edit@1.0.0;
            import mapsloth:mods/canvas@1.0.0;
            export mapsloth:mods/tools@1.0.0;
        }
    ",
    generate_all,
});

mod dice;
mod shape;

use std::cell::RefCell;

use dice::Dice;
use exports::mapsloth::mods::tools::{Change, Event, Guest, Key, Phase, Tool};
use mapsloth::mods::{
    canvas::{self, Button, Line, Look, Number, Shape, Slot, Widget},
    map_edit, map_read,
    types::{Blocking, NewFloor, NewWall, Point, Stops},
};
use shape::{Plan, SMALLEST};

struct CaveTool;

export!(CaveTool);

/// What the tool remembers between events.
struct State {
    /// In percent, like `rough`.
    open: f64,
    rough: f64,
    ways_out: f64,
    floor: Option<String>,
    wall: Option<String>,
    /// Where the drag began.
    from: Option<Point>,
    /// The last cave's area and everything dug there, for *Dig again*.
    last: Option<(Area, Vec<String>)>,
    /// Caves dug, so that each is another one: mods have no clock.
    count: u64,
}

thread_local! {
    static STATE: RefCell<State> = const {
        RefCell::new(State {
            open: 50.0,
            rough: 50.0,
            ways_out: 1.0,
            floor: None,
            wall: None,
            from: None,
            last: None,
            count: 0,
        })
    };
}

#[derive(Clone, Copy, PartialEq)]
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Area {
    /// Between two corners, as far as it is on the map.
    fn between(a: Point, b: Point) -> Self {
        let size = map_read::info().size;
        let (x, right) = (a.x.min(b.x).max(0.0), a.x.max(b.x).min(size.x));
        let (y, bottom) = (a.y.min(b.y).max(0.0), a.y.max(b.y).min(size.y));
        Self {
            x,
            y,
            width: (right - x).max(0.0),
            height: (bottom - y).max(0.0),
        }
    }

    fn outline(self) -> Vec<Point> {
        let (right, bottom) = (self.x + self.width, self.y + self.height);
        [
            (self.x, self.y),
            (right, self.y),
            (right, bottom),
            (self.x, bottom),
        ]
        .map(|(x, y)| Point { x, y })
        .to_vec()
    }
}

impl Guest for CaveTool {
    fn list_tools() -> Vec<Tool> {
        vec![Tool {
            id: "cave".into(),
            name: "Cave".into(),
            hint: "Drag over the area to dig a cave into; Esc cancels".into(),
            touch_hint: "Drag over the area to dig a cave into".into(),
            icon: "M3 20L5 10L9 5L14 4L19 8L21 20L15 20L14 14L12 12L10 14L9 20Z".into(),
        }]
    }

    fn handle(_tool: String, event: Event) -> bool {
        STATE.with_borrow_mut(|state| handle(state, event))
    }
}

fn handle(state: &mut State, event: Event) -> bool {
    match event {
        Event::Start => {}
        Event::Stop => state.from = None,
        Event::Pointer(p) => match (p.phase, state.from) {
            (Phase::Press, _) => state.from = Some(p.snapped),
            (Phase::Drag, Some(from)) => {
                canvas::draw(&[Shape::Line(Line {
                    points: Area::between(from, p.snapped).outline(),
                    closed: true,
                    look: Look::Draft,
                })]);
                return true;
            }
            (Phase::Release, Some(from)) => {
                state.from = None;
                canvas::draw(&[]);
                dig(state, Area::between(from, p.snapped), Vec::new());
            }
            _ => return false,
        },
        Event::Key(Key::Cancel) if state.from.is_some() => {
            state.from = None;
            canvas::draw(&[]);
        }
        Event::Key(_) => return false,
        Event::Panel((id, change)) => match (id.as_str(), change) {
            ("open", Change::Number(n)) => state.open = n,
            ("rough", Change::Number(n)) => state.rough = n,
            ("ways-out", Change::Number(n)) => state.ways_out = n.round(),
            ("floor", Change::Asset(asset)) => state.floor = asset,
            ("wall", Change::Asset(asset)) => state.wall = asset,
            ("whole", Change::Pressed) => {
                let size = map_read::info().size;
                let whole = Area::between(Point { x: 0.0, y: 0.0 }, size);
                // Pressed once more, it is another cave, not one on top.
                let dug = state.last.take_if(|(area, _)| *area == whole);
                dig(state, whole, dug.map(|(_, dug)| dug).unwrap_or_default());
            }
            ("again", Change::Pressed) => {
                if let Some((area, dug)) = state.last.take() {
                    dig(state, area, dug);
                }
            }
            _ => return false,
        },
        Event::AssetPicked(asset) => state.floor = Some(asset),
    }
    canvas::show_panel(&panel(state));
    true
}

fn panel(state: &State) -> Vec<Widget> {
    let number = |id: &str, label: &str, max: f64, value: f64| {
        Widget::Number(Number {
            id: id.into(),
            label: label.into(),
            min: 0.0,
            max,
            value,
            unit: String::new(),
        })
    };
    let slot = |id: &str, label: &str, asset: &Option<String>| {
        Widget::Slot(Slot {
            id: id.into(),
            label: label.into(),
            asset: asset.clone(),
        })
    };
    let button = |id: &str, label: &str, enabled: bool| {
        Widget::Button(Button {
            id: id.into(),
            label: label.into(),
            enabled,
        })
    };
    vec![
        number("open", "Open space (%)", 100.0, state.open),
        number("rough", "Ragged walls (%)", 100.0, state.rough),
        number("ways-out", "Ways out", 6.0, state.ways_out),
        slot("floor", "Floor texture", &state.floor),
        slot("wall", "Wall texture", &state.wall),
        button("whole", "Dig the whole map", true),
        button("again", "Dig again", state.last.is_some()),
        Widget::Hint(
            "Dig again replaces the last cave with another one, with the settings above.".into(),
        ),
    ]
}

/// Digs a cave into `area` in place of what was `dug` there before.
fn dig(state: &mut State, area: Area, mut dug: Vec<String>) {
    state.count += 1;
    // The place counts too: the first caves of two maps differ.
    let place = (area.x * 7.0 + area.y * 131.0 + area.width * 1009.0 + area.height * 9176.0) as u64;
    let plan = Plan {
        width: area.width,
        height: area.height,
        open: state.open / 100.0,
        rough: state.rough / 100.0,
        ways_out: state.ways_out as u32,
    };
    let Some(cave) = shape::dig(&plan, &mut Dice::new((place << 20) + state.count)) else {
        canvas::say(&format!(
            "Too small for a cave: drag over at least {SMALLEST} × {SMALLEST} cells"
        ));
        return;
    };
    // Some may be gone already, undone or removed by hand.
    for id in &dug {
        let _ = map_edit::remove(id);
    }
    let on_map = |points: Vec<shape::Pt>| -> Vec<Point> {
        let place = |(x, y)| Point {
            x: area.x + x,
            y: area.y + y,
        };
        points.into_iter().map(place).collect()
    };
    let built = || -> Result<Vec<String>, String> {
        let mut new = Vec::new();
        if let Some(texture) = state.floor.clone() {
            let outline = on_map(cave.floor);
            new.push(map_edit::add_floor(&NewFloor {
                outline,
                texture,
                scale: 1.0,
            })?);
        }
        for face in cave.walls {
            new.push(map_edit::add_wall(&NewWall {
                points: on_map(face),
                blocks: Blocking {
                    movement: Stops::Everything,
                    sight: Stops::Everything,
                    light: Stops::Everything,
                    sound: Stops::Everything,
                },
                texture: state.wall.clone(),
                thickness: None,
                shadow: false,
            })?);
        }
        Ok(new)
    };
    match built() {
        Ok(new) => {
            canvas::say("Cave dug; Dig again makes another one here");
            // The old ones stay known: an undo brings them back.
            dug.extend(new);
        }
        Err(e) => canvas::say(&format!("Could not dig the cave: {e}")),
    }
    state.last = Some((area, dug));
}
