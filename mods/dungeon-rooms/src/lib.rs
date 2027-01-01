//! Example mod: a tool that builds a dungeon into the area dragged over, and
//! a command that fills the whole map with one.

wit_bindgen::generate!({
    path: "../../crates/mapsloth-mods/wit",
    inline: "
        package example:dungeon-rooms;
        world dungeon-rooms {
            import mapsloth:mods/map-read@1.1.0;
            import mapsloth:mods/map-edit@1.1.0;
            import mapsloth:mods/assets@1.1.0;
            import mapsloth:mods/canvas@1.1.0;
            export mapsloth:mods/commands@1.1.0;
            export mapsloth:mods/tools@1.1.0;
        }
    ",
    generate_all,
});

mod furnish;
mod ground;
mod outline;
mod plan;
mod shelf;
mod theme;

use std::cell::RefCell;

use dice::Dice;
use exports::mapsloth::mods::{
    commands::{self, Command},
    tools::{self, Change, Event, Key, Phase, Tool},
};
use furnish::{Furnished, Furnisher, Rect, Space, Thing, Use};
use mapsloth::mods::{
    canvas::{self, Button, Line, Look, Menu, Number, Shape, Slot, Widget},
    map_edit, map_read,
    types::{
        Blocking, Color, DoorKind, DoorState, LiquidKind, NewDoor, NewFloor, NewLight, NewLiquid,
        NewNote, NewObject, NewWall, Point, Stops,
    },
};
use outline::Line as WallLine;
use plan::{Dungeon, Passage, Plan, SMALLEST};
use shelf::Shelf;
use theme::{NOTHING, Purpose, Rgb, THEMES, Theme};

struct DungeonRooms;

export!(DungeonRooms);

/// What the tool remembers between events.
struct State {
    settings: Settings,
    /// What the library has for the theme, once looked up.
    shelf: Option<Shelf>,
    floor: Option<String>,
    wall: Option<String>,
    /// Where the drag began.
    from: Option<Point>,
    /// The last dungeon's area and everything built there, for *Build
    /// again*.
    last: Option<(Area, Vec<String>)>,
    /// Dungeons built, so that each is another one: mods have no clock.
    count: u64,
}

/// As in the panel.
struct Settings {
    /// Which of [`THEMES`].
    theme: usize,
    /// In percent, like `crumbled`.
    full: f64,
    crumbled: f64,
    secret: f64,
    ways_in: f64,
    /// In percent.
    furniture: f64,
    /// A note for the GM in each room.
    notes: bool,
}

impl Settings {
    const USUAL: Self = Self {
        theme: 0,
        full: 50.0,
        crumbled: 20.0,
        secret: 1.0,
        ways_in: 1.0,
        furniture: 50.0,
        notes: true,
    };

    fn theme(&self) -> &'static Theme {
        &THEMES[self.theme]
    }

    fn plan(&self, area: Area) -> Plan {
        Plan {
            width: area.width as i32,
            height: area.height as i32,
            full: self.full / 100.0,
            crumbled: self.crumbled / 100.0,
            secret_rooms: self.secret as usize,
            ways_in: self.ways_in as usize,
            layout: self.theme().layout,
        }
    }
}

thread_local! {
    static STATE: RefCell<State> = const {
        RefCell::new(State {
            settings: Settings::USUAL,
            shelf: None,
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
    fn whole_map() -> Self {
        Self::between(Point { x: 0.0, y: 0.0 }, map_read::info().size)
    }

    /// The whole cells between two corners, as far as they are on the map.
    fn between(a: Point, b: Point) -> Self {
        let size = map_read::info().size;
        let (x, right) = (
            a.x.min(b.x).max(0.0).round(),
            a.x.max(b.x).min(size.x).floor(),
        );
        let (y, bottom) = (
            a.y.min(b.y).max(0.0).round(),
            a.y.max(b.y).min(size.y).floor(),
        );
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

impl commands::Guest for DungeonRooms {
    fn list_commands() -> Vec<Command> {
        vec![Command {
            id: "make-rooms".into(),
            title: "Make dungeon rooms".into(),
        }]
    }

    fn run(_command: String) -> Result<String, String> {
        let whole = Area::whole_map();
        // The walls already there make the difference: running it again
        // after an undo gives the same rooms.
        let dice = &mut Dice::new(map_read::walls().len() as u64);
        let dungeon = plan::build(&Settings::USUAL.plan(whole), dice).ok_or_else(too_small)?;
        let rooms = dungeon.rooms;
        build(dungeon, whole, None, None, &[], Vec::new())?;
        Ok(format!("Made {}", count_of(rooms)))
    }
}

impl tools::Guest for DungeonRooms {
    fn list_tools() -> Vec<Tool> {
        vec![Tool {
            id: "dungeon".into(),
            name: "Dungeon".into(),
            hint: "Drag over the area to build a dungeon in; Esc cancels".into(),
            touch_hint: "Drag over the area to build a dungeon in".into(),
            icon: "M3 3H11V6H16V3H21V11H18V16H21V21H12V16H16V11H16V8H11V11H8V15H9V21H3V15H6V11H3Z"
                .into(),
        }]
    }

    fn handle(_tool: String, event: Event) -> bool {
        STATE.with_borrow_mut(|state| handle(state, event))
    }
}

fn handle(state: &mut State, event: Event) -> bool {
    match event {
        // The library may have changed.
        Event::Start => state.shelf = None,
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
                replace(state, Area::between(from, p.snapped), Vec::new());
            }
            _ => return false,
        },
        Event::Key(Key::Cancel) if state.from.is_some() => {
            state.from = None;
            canvas::draw(&[]);
        }
        Event::Key(_) => return false,
        Event::Panel((id, change)) => match (id.as_str(), change) {
            ("theme", Change::Picked(n)) => {
                state.settings.theme = (n as usize).min(THEMES.len() - 1);
                state.shelf = None;
            }
            ("furniture", Change::Number(n)) => state.settings.furniture = n,
            ("notes", Change::Picked(n)) => state.settings.notes = n == 0,
            ("full", Change::Number(n)) => state.settings.full = n,
            ("crumbled", Change::Number(n)) => state.settings.crumbled = n,
            ("secret", Change::Number(n)) => state.settings.secret = n.round(),
            ("ways-in", Change::Number(n)) => state.settings.ways_in = n.round(),
            ("floor", Change::Asset(asset)) => state.floor = asset,
            ("wall", Change::Asset(asset)) => state.wall = asset,
            ("whole", Change::Pressed) => {
                let whole = Area::whole_map();
                // Pressed once more, it is another dungeon, not one on top.
                let built = state.last.take_if(|(area, _)| *area == whole);
                replace(
                    state,
                    whole,
                    built.map(|(_, built)| built).unwrap_or_default(),
                );
            }
            ("again", Change::Pressed) => {
                if let Some((area, built)) = state.last.take() {
                    replace(state, area, built);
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
    let themed = state.settings.theme > 0;
    let mut panel = vec![
        Widget::Caption("Theme".into()),
        Widget::Menu(Menu {
            id: "theme".into(),
            options: THEMES.iter().map(|t| t.name.into()).collect(),
            selected: state.settings.theme as u32,
        }),
    ];
    if themed {
        panel.push(number(
            "furniture",
            "Furniture (%)",
            100.0,
            state.settings.furniture,
        ));
        let hint = "Furniture and textures come from your library, found by their names.";
        panel.push(Widget::Hint(hint.into()));
        panel.push(Widget::Caption("Notes for the GM".into()));
        panel.push(Widget::Menu(Menu {
            id: "notes".into(),
            options: vec!["What each room is for".into(), "None".into()],
            selected: u32::from(!state.settings.notes),
        }));
    }
    panel.push(number("full", "How full (%)", 100.0, state.settings.full));
    // Where all rooms are caves anyway, it changes nothing.
    if state.settings.theme().layout.crumbled < 1.0 {
        panel.push(number(
            "crumbled",
            "Fallen-in rooms (%)",
            100.0,
            state.settings.crumbled,
        ));
    }
    panel.extend([
        number("secret", "Secret rooms", 5.0, state.settings.secret),
        number("ways-in", "Ways in", 4.0, state.settings.ways_in),
        slot("floor", "Floor texture", &state.floor),
        slot("wall", "Wall texture", &state.wall),
        button("whole", "Build on the whole map", true),
        button("again", "Build again", state.last.is_some()),
        Widget::Hint(
            "Build again replaces the last dungeon with another one, with the settings above."
                .into(),
        ),
    ]);
    panel
}

/// Builds a dungeon into `area` in place of what was `built` there before.
fn replace(state: &mut State, area: Area, mut built: Vec<String>) {
    state.count += 1;
    // The place counts too: the first dungeons of two maps differ.
    let place = (area.x * 7.0 + area.y * 131.0 + area.width * 1009.0 + area.height * 9176.0) as u64;
    let dice = &mut Dice::new((place << 20) + state.count);
    let Some(dungeon) = plan::build(&state.settings.plan(area), dice) else {
        canvas::say(&too_small());
        return;
    };
    // Some may be gone already, undone or removed by hand.
    for id in &built {
        let _ = map_edit::remove(id);
    }
    let rooms = count_of(dungeon.rooms);
    let theme = state.settings.theme();
    let themed = state.settings.theme > 0;
    let shelf = themed.then(|| &*state.shelf.get_or_insert_with(|| Shelf::of(theme)));
    let purposes = purposes_of(&dungeon.spaces, theme, dice);
    let furnished = shelf.map_or(Vec::new(), |shelf| {
        furnish_all(
            &dungeon,
            &purposes,
            theme,
            shelf,
            state.settings.furniture / 100.0,
            dice,
        )
    });
    let notes = if state.settings.notes {
        notes_for(&dungeon.spaces, &purposes, dice)
    } else {
        Vec::new()
    };
    let floor = state
        .floor
        .as_ref()
        .or(shelf.and_then(|s| s.floor.as_ref()));
    let wall = state.wall.as_ref().or(shelf.and_then(|s| s.wall.as_ref()));
    match build(dungeon, area, floor, wall, &furnished, notes) {
        Ok(new) => {
            let missing = match shelf {
                Some(shelf) if state.settings.furniture > 0.0 => &shelf.missing[..],
                _ => &[],
            };
            canvas::say(&match missing {
                [] => format!("Built {rooms}; Build again makes another dungeon here"),
                missing => format!(
                    "Built {rooms}; your library has nothing for: {}",
                    listed(missing)
                ),
            });
            // The old ones stay known: an undo brings them back.
            built.extend(new);
        }
        Err(e) => canvas::say(&format!("Could not build the dungeon: {e}")),
    }
    state.last = Some((area, built));
}

fn too_small() -> String {
    format!("Too small for a dungeon: it needs at least {SMALLEST} × {SMALLEST} cells")
}

fn count_of(rooms: usize) -> String {
    match rooms {
        1 => "1 room".into(),
        n => format!("{n} rooms"),
    }
}

/// Puts `dungeon` on the map; returns its walls and floors. Doors go with
/// their walls.
fn build(
    dungeon: Dungeon,
    area: Area,
    floor: Option<&String>,
    wall: Option<&String>,
    furnished: &[Furnished],
    notes: Vec<Note>,
) -> Result<Vec<String>, String> {
    let on_map = |(x, y): outline::Pt| Point {
        x: area.x + x,
        y: area.y + y,
    };
    let mut new = Vec::new();
    if let Some(texture) = floor {
        for outline in dungeon.floors {
            new.push(map_edit::add_floor(&NewFloor {
                outline: outline.into_iter().map(on_map).collect(),
                texture: texture.clone(),
                scale: 1.0,
            })?);
        }
    }
    for WallLine { points, doors } in dungeon.walls {
        let id = map_edit::add_wall(&NewWall {
            points: points.into_iter().map(on_map).collect(),
            blocks: Blocking {
                movement: Stops::Everything,
                sight: Stops::Everything,
                light: Stops::Everything,
                sound: Stops::Everything,
            },
            texture: wall.cloned(),
            thickness: None,
            shadow: false,
        })?;
        for (at, passage) in doors {
            add_door(&id, on_map(at), passage)?;
        }
        new.push(id);
    }
    for shore in furnished.iter().flat_map(|f| &f.pools) {
        new.push(map_edit::add_liquid(&NewLiquid {
            kind: LiquidKind::Water,
            outline: shore.iter().copied().map(on_map).collect(),
            islands: Vec::new(),
            depth: None,
            layer: None,
        })?);
    }
    for thing in furnished.iter().flat_map(|f| &f.things) {
        new.push(add_thing(thing, on_map(thing.at))?);
    }
    for (at, lamp) in furnished.iter().flat_map(|f| &f.lights) {
        new.push(map_edit::add_light(NewLight {
            at: on_map(*at),
            bright: lamp.bright,
            dim: lamp.dim,
            color: opaque(lamp.color),
        })?);
    }
    // MapSloth numbers them in this order.
    for Note { at, title, text } in notes {
        new.push(map_edit::add_note(&NewNote {
            at: on_map(at),
            title: title.into(),
            text: text.into(),
        })?);
    }
    Ok(new)
}

fn add_thing(thing: &Thing, at: Point) -> Result<String, String> {
    map_edit::add_object(&NewObject {
        asset: thing.item.asset.clone(),
        at,
        scale: thing.item.scale,
        rotation: thing.rotation,
        mirrored: false,
        color: thing.item.colorable.then(|| opaque(thing.color)),
        layer: None,
    })
}

fn opaque((r, g, b): Rgb) -> Color {
    Color { r, g, b, a: 255 }
}

/// The first few of `names`, and how many more there are.
fn listed(names: &[&str]) -> String {
    let few = names.len().min(6);
    let more = match names.len() - few {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    format!("{}{more}", names[..few].join(", "))
}

/// Decides what each of `spaces` is for.
fn purposes_of(spaces: &[Space], theme: &'static Theme, dice: &mut Dice) -> Vec<&'static Purpose> {
    // In turn, so that a small dungeon has one of each.
    let count = theme.rooms.len().max(1);
    let mut next = dice.below(count as u32) as usize;
    let fits = |purpose: &Purpose, space: &Space| {
        purpose.pool == 0.0 || space.pool(purpose.pool).is_some()
    };
    // A pool goes into the first room that has the space for it.
    let mut waiting = theme.rooms.iter().find(|p| p.pool > 0.0);
    let purpose = |space: &Space| match space.use_as {
        Use::Hall => &theme.hall,
        Use::Secret => &theme.secret,
        Use::Cell => &theme.cell,
        Use::Aisle => &theme.cells,
        Use::Room => {
            if let Some(purpose) = waiting.take_if(|p| fits(p, space)) {
                return purpose;
            }
            let mut in_turn = theme.rooms.iter().cycle().skip(next + 1).take(count);
            let found = in_turn.position(|p| fits(p, space)).unwrap_or(0);
            next = (next + 1 + found) % count;
            theme.rooms.get(next).unwrap_or(&NOTHING)
        }
    };
    spaces.iter().map(purpose).collect()
}

/// Furnishes and lights all rooms and corridors.
fn furnish_all(
    dungeon: &Dungeon,
    purposes: &[&Purpose],
    theme: &'static Theme,
    shelf: &Shelf,
    amount: f64,
    dice: &mut Dice,
) -> Vec<Furnished> {
    let furnisher = Furnisher {
        amount,
        find: |piece: &theme::Piece| shelf.items(piece),
        lamp: theme.lamp.as_ref().map(|lamp| (lamp, &shelf.lamps[..])),
    };
    let rooms = dungeon.spaces.iter().zip(purposes);
    let mut all: Vec<Furnished> = rooms
        .map(|(space, purpose)| furnisher.furnish(space, purpose, dice))
        .collect();
    all.push(furnisher.hang_lamps(&dungeon.lamps, dice));
    all
}

/// A note for the GM.
struct Note {
    at: outline::Pt,
    title: &'static str,
    text: &'static str,
}

/// What each room is for, from the top left to the bottom right.
fn notes_for(spaces: &[Space], purposes: &[&'static Purpose], dice: &mut Dice) -> Vec<Note> {
    let rooms = spaces.iter().zip(purposes);
    let mut rooms: Vec<_> = rooms
        .filter(|(_, purpose)| !purpose.notes.is_empty())
        .map(|(space, purpose)| (Rect::of(&space.floor).middle(), *purpose))
        .collect();
    // Row by row, each a few cells high.
    let row = |at: outline::Pt| (at.1 / 8.0).floor();
    rooms.sort_by(|(a, _), (b, _)| row(*a).total_cmp(&row(*b)).then(a.0.total_cmp(&b.0)));
    let first = dice.below(6) as usize;
    let mut notes: Vec<Note> = Vec::new();
    for (
        at,
        Purpose {
            name, notes: texts, ..
        },
    ) in rooms
    {
        // Rooms of the same kind say different things, as long as there are some.
        let same = notes.iter().filter(|n| n.title == *name).count();
        let text = texts[(first + same) % texts.len()];
        notes.push(Note {
            at,
            title: name,
            text,
        });
    }
    notes
}

fn add_door(wall: &str, at: Point, passage: Passage) -> Result<(), String> {
    let (kind, state) = match passage {
        Passage::Arch => return Ok(()),
        Passage::Door => (DoorKind::Door, DoorState::Closed),
        Passage::OpenDoor => (DoorKind::Door, DoorState::Open),
        Passage::LockedDoor => (DoorKind::Door, DoorState::Locked),
        Passage::BrokenDoor => (DoorKind::Door, DoorState::Broken),
        Passage::Portcullis => (DoorKind::Portcullis, DoorState::Closed),
        Passage::LockedPortcullis => (DoorKind::Portcullis, DoorState::Locked),
        Passage::SecretDoor => (DoorKind::Secret, DoorState::Closed),
    };
    let door = map_edit::add_door(&NewDoor {
        wall: wall.into(),
        at,
        width: 1.0,
        kind,
    })?;
    map_edit::set_door_state(&door, state)
}
