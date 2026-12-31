//! Plans a dungeon: rooms with rock between them, joined by corridors.

use dice::Dice;

use crate::{
    furnish::{Rect, Space, Use},
    ground::{Along, Block, Cell, Field, Ground, Port, Search, beside},
    outline::{self, Line, Pt},
    theme::{Doors, Layout},
};

/// What to build. Lengths are in cells.
#[derive(Clone, Copy)]
pub struct Plan {
    pub width: i32,
    pub height: i32,
    /// How close the rooms are, 0 to 1.
    pub full: f64,
    /// The share of rooms that have fallen in, 0 to 1.
    pub crumbled: f64,
    pub secret_rooms: usize,
    pub ways_in: usize,
    pub layout: Layout,
}

/// The shortest side of a dungeon, in cells.
pub const SMALLEST: i32 = 10;

pub struct Dungeon {
    pub walls: Vec<Line>,
    pub floors: Vec<Vec<Pt>>,
    pub rooms: usize,
    /// To furnish.
    pub spaces: Vec<Space>,
    /// Where lamps hang in the corridors.
    pub lamps: Vec<Pt>,
}

/// How one gets through a room's wall.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Passage {
    /// Nothing in the way.
    Arch,
    Door,
    OpenDoor,
    LockedDoor,
    BrokenDoor,
    Portcullis,
    LockedPortcullis,
    SecretDoor,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Style {
    Square,
    CutCorners,
    Round,
    /// Fallen in: more cave than room.
    Crumbled,
    /// Square, with small niches along the walls.
    Niches,
    /// Cells on both sides of an aisle.
    Cells,
}

pub struct Room {
    pub block: Block,
    pub style: Style,
    pub doors: Vec<(Port, Passage)>,
}

/// Plans a dungeon; `None` if there is no room for one.
pub fn build(plan: &Plan, dice: &mut Dice) -> Option<Dungeon> {
    if plan.width.min(plan.height) < SMALLEST {
        return None;
    }
    let rooms = place_rooms(plan, dice);
    let mut field = Field::new(
        plan.width,
        plan.height,
        rooms.iter().map(|r| r.block).collect(),
    );
    if plan.layout.tunnels {
        field.harden(dice);
    }
    let mut works = Works {
        layout: plan.layout,
        field,
        rooms,
        dug: Vec::new(),
        joined: Vec::new(),
        secret: Vec::new(),
        corridors: Vec::new(),
        ways_in: Vec::new(),
    };
    works.join_rooms(dice);
    works.hide_rooms(plan.secret_rooms);
    works.dig_loops(dice);
    for _ in 0..plan.ways_in {
        works.dig_way_in(dice);
    }
    works.dig_dead_ends(dice);
    works.hang_doors(dice);
    Some(works.drawn(dice))
}

/// The hall first, then rooms of all sizes wherever there is space.
fn place_rooms(plan: &Plan, dice: &mut Dice) -> Vec<Room> {
    let area = plan.width * plan.height;
    let wanted = f64::from(area) * (0.18 + 0.27 * plan.full);
    let short = plan.width.min(plan.height);
    let mut rooms: Vec<Room> = Vec::new();
    let mut taken = 0;
    for n in 0..(area / 2).min(2_500) {
        if f64::from(taken) >= wanted {
            break;
        }
        let (width, height) = if rooms.is_empty() {
            let long = (short * 2 / 5).clamp(4, 14);
            let other = (long * 2 / 3).max(4);
            turned(long, other, dice)
        } else {
            let most = (short / 3).clamp(3, 8);
            let side = |dice: &mut Dice| {
                // Two throws: middling rooms are more common than extremes.
                3 + (dice.below(most as u32 - 2) + dice.below(most as u32 - 1)) as i32 / 2
            };
            (side(dice), side(dice))
        };
        // A prison wants its cells, whatever else there is.
        let cells = match rooms.len() {
            0 => 0.0,
            1 if plan.layout.cell_blocks > 0.0 && n < 100 => 1.0,
            _ => plan.layout.cell_blocks,
        };
        let is_cells = short >= 12 && dice.chance(cells);
        let (width, height) = if is_cells {
            // Two cells deep on each side of the aisle, two wide each.
            let long = 6 + 2 * dice.below((short as u32 - 8) / 2).min(3) as i32;
            turned(long, CELL * 2 + 1, dice)
        } else {
            (width, height)
        };
        let x = 1 + dice.below((plan.width - width - 1) as u32) as i32;
        let y = 1 + dice.below((plan.height - height - 1) as u32) as i32;
        let style = if is_cells {
            Style::Cells
        } else {
            style_of(width, height, rooms.is_empty(), plan, dice)
        };
        let block = Block {
            x,
            y,
            width,
            height,
            corner: corner_of(style, width, height),
        };
        // One cell: a thick wall with a passage. Three: a corridor fits in.
        let gap = [1, 2, 3, 3][dice.below(4) as usize];
        if rooms.iter().any(|r| r.block.is_near(&block, gap)) {
            continue;
        }
        taken += width * height;
        rooms.push(Room {
            block,
            style,
            doors: Vec::new(),
        });
    }
    rooms
}

fn turned(a: i32, b: i32, dice: &mut Dice) -> (i32, i32) {
    if dice.chance(0.5) { (a, b) } else { (b, a) }
}

fn style_of(width: i32, height: i32, hall: bool, plan: &Plan, dice: &mut Dice) -> Style {
    let short = width.min(height);
    let layout = &plan.layout;
    let crumbled = plan.crumbled.max(layout.crumbled);
    let all = layout.crumbled >= 1.0;
    if all || !hall && short >= 4 && dice.chance(crumbled) {
        return Style::Crumbled;
    }
    match dice.share() {
        s if s < layout.cut_corners && short >= 5 => Style::CutCorners,
        s if s > 1.0 - layout.round && short >= 5 => Style::Round,
        _ if short >= 4 && dice.chance(layout.niches) => Style::Niches,
        _ => Style::Square,
    }
}

/// How many cells at the corners of a room are not for doors.
fn corner_of(style: Style, width: i32, height: i32) -> Along {
    let both = |n| Along { across: n, down: n };
    match style {
        // No doors right in a corner either.
        Style::Square | Style::CutCorners | Style::Niches => both(1),
        Style::Round | Style::Crumbled => both((width.min(height) - 1) / 2),
        // Only at the ends of the aisle.
        Style::Cells if width > height => Along {
            across: width,
            down: CELL,
        },
        Style::Cells => Along {
            across: CELL,
            down: height,
        },
    }
}

/// The width and depth of a prison cell.
pub const CELL: i32 = 2;

/// A dungeon being dug.
struct Works {
    layout: Layout,
    field: Field,
    rooms: Vec<Room>,
    /// The corridors' cells.
    dug: Vec<Cell>,
    /// Rooms a corridor joins directly.
    joined: Vec<(usize, usize)>,
    /// Rooms behind a secret door: no other corridor arrives there.
    secret: Vec<usize>,
    /// The same, each corridor by itself.
    corridors: Vec<Vec<Cell>>,
    ways_in: Vec<(Cell, usize)>,
}

impl Works {
    /// The walls beside `cell` if a corridor may arrive at each of them.
    fn ends(&self, cell: Cell) -> Option<Vec<Port>> {
        let ends: Vec<Port> = self.field.walls_at(cell).collect();
        let takes = |&p: &Port| self.field.takes(p) && !self.secret.contains(&p.room);
        ends.iter().all(takes).then_some(ends)
    }

    /// Joins every room to the nearest corridor or room already joined.
    /// Rooms out of reach are given up.
    fn join_rooms(&mut self, dice: &mut Dice) {
        let mut reached = vec![false; self.rooms.len()];
        let mut search = Search::new(&self.field);
        self.join(0, &mut reached, &mut search, dice);
        loop {
            let found = search.run(
                &self.field,
                u32::MAX,
                |cell| match self.ends(cell) {
                    Some(ends) => ends.iter().all(|p| !reached[p.room]),
                    None => false,
                },
                |cell| {
                    let ends = self.ends(cell)?;
                    ends.into_iter().find(|p| !reached[p.room])
                },
            );
            let Some((cell, to)) = found else { break };
            for cell in self.dig(&search, cell, to) {
                search.start(&self.field, cell, None, 0);
            }
            self.join(to.room, &mut reached, &mut search, dice);
        }
        // A room nobody reached is rock again; its number stays.
        for (room, _) in self.rooms.iter().zip(reached).filter(|(_, r)| !r) {
            let b = room.block;
            for y in b.y..b.y + b.height {
                for x in b.x..b.x + b.width {
                    self.field.set((x, y), Ground::Rock);
                }
            }
        }
    }

    /// Lets corridors start at `room`.
    fn join(&self, room: usize, reached: &mut [bool], search: &mut Search, dice: &mut Dice) {
        reached[room] = true;
        for port in self.field.ports(room) {
            // A cell between two rooms needs a door to each.
            if self.ends(port.cell).is_some() {
                search.start(&self.field, port.cell, Some(port), 3 + dice.below(5));
            }
        }
    }

    /// Digs the way found to `cell`, where it arrives `to` a room; returns
    /// its cells.
    fn dig(&mut self, search: &Search, cell: Cell, to: Port) -> Vec<Cell> {
        let (way, from) = search.way(&self.field, cell);
        let (new, met) = self.dig_until_corridor(way);
        self.rooms[to.room].doors.push((to, Passage::Door));
        if let Some(from) = from.filter(|_| !met) {
            // Two doors right behind each other are one too many.
            let passage = if new.len() < 3 {
                Passage::Arch
            } else {
                Passage::Door
            };
            self.rooms[from.room].doors.push((from, passage));
            self.joined.push((from.room, to.room));
        }
        new
    }

    /// Digs along `way` as far as the first corridor it meets; tells
    /// whether it met one.
    fn dig_until_corridor(&mut self, way: Vec<Cell>) -> (Vec<Cell>, bool) {
        let mut new = Vec::new();
        let mut met = false;
        for cell in way {
            if self.field.is_corridor(cell) {
                met = true;
                break;
            }
            new.push(cell);
            if self.field.by_corridor(cell) {
                met = true;
                break;
            }
        }
        self.dig_cells(&new);
        (new, met)
    }

    fn dig_cells(&mut self, cells: &[Cell]) {
        for &cell in cells {
            self.field.set(cell, Ground::Corridor);
        }
        self.dug.extend(cells);
        self.corridors.push(cells.to_vec());
    }

    /// Picks the smallest rooms at the end of a way, best those that haven't
    /// fallen in.
    fn hide_rooms(&mut self, how_many: usize) {
        let mut ends: Vec<usize> = (1..self.rooms.len())
            .filter(|&r| self.rooms[r].doors.len() == 1)
            .collect();
        ends.sort_by_key(|&r| {
            let Room { block, style, .. } = self.rooms[r];
            (style == Style::Crumbled, block.width * block.height)
        });
        ends.truncate(how_many);
        self.secret = ends;
    }

    /// A few more corridors between rooms, so that there is more than one
    /// way through.
    fn dig_loops(&mut self, dice: &mut Dice) {
        let rooms: Vec<usize> = (0..self.rooms.len())
            .filter(|&r| !self.rooms[r].doors.is_empty() && !self.secret.contains(&r))
            .collect();
        for _ in 0..rooms.len().div_ceil(3) {
            let from = rooms[dice.below(rooms.len() as u32) as usize];
            // Only through untouched rock: along a corridor it would be the
            // way there is already.
            let clear = |cell: Cell| !self.field.is_corridor(cell) && !self.field.by_corridor(cell);
            let mut search = Search::new(&self.field);
            for port in self.field.ports(from) {
                if clear(port.cell) && self.ends(port.cell).is_some() {
                    search.start(&self.field, port.cell, Some(port), dice.below(4));
                }
            }
            let other = |cell: Cell| {
                let ends = self.ends(cell)?;
                ends.into_iter().find(|p| {
                    let pair = (p.room, from);
                    p.room != from
                        && !self.joined.contains(&pair)
                        && !self.joined.contains(&(from, p.room))
                })
            };
            let free = |cell: Cell| {
                clear(cell) && (self.field.walls_at(cell).next().is_none() || other(cell).is_some())
            };
            if let Some((cell, to)) = search.run(&self.field, 44, free, other) {
                self.dig(&search, cell, to);
            }
        }
    }

    /// A corridor from the area's edge.
    fn dig_way_in(&mut self, dice: &mut Dice) {
        let (w, h) = (self.field.width, self.field.height);
        for _ in 0..20 {
            let side = dice.below(4) as usize;
            let along = |long: i32, dice: &mut Dice| 1 + dice.below(long as u32 - 2) as i32;
            let cell = match side {
                0 => (along(w, dice), 0),
                1 => (w - 1, along(h, dice)),
                2 => (along(w, dice), h - 1),
                _ => (0, along(h, dice)),
            };
            let near = |&((x, y), _): &(Cell, usize)| (x - cell.0).abs() + (y - cell.1).abs() < 6;
            let rock = self.field.at(cell) == Some(Ground::Rock);
            if !rock || self.ways_in.iter().any(near) || self.ends(cell).is_none() {
                continue;
            }
            let mut search = Search::new(&self.field);
            search.start(&self.field, cell, None, 0);
            // At a corridor or at a room's wall.
            let there = |cell: Cell| {
                if self.field.by_corridor(cell) {
                    return Some(None);
                }
                self.ends(cell)?.first().map(|&p| Some(p))
            };
            let free = |cell: Cell| self.ends(cell).is_some();
            let found = search.run(&self.field, u32::MAX, free, there);
            let Some((end, port)) = found else { continue };
            let (way, _) = search.way(&self.field, end);
            self.dig_cells(&way);
            if let Some(port) = port {
                self.rooms[port.room].doors.push((port, Passage::Door));
            }
            self.ways_in.push((cell, side));
            return;
        }
    }

    /// Short corridors that lead nowhere.
    fn dig_dead_ends(&mut self, dice: &mut Dice) {
        if self.dug.is_empty() {
            return;
        }
        for _ in 0..self.rooms.len() / 2 {
            let start = self.dug[dice.below(self.dug.len() as u32) as usize];
            let mut side = dice.below(4) as usize;
            let long = 2 + dice.below(5) as usize;
            let turn = 2 + dice.below(4) as usize;
            let mut cells: Vec<Cell> = Vec::new();
            let mut last = start;
            while cells.len() < long {
                if cells.len() == turn {
                    side = (side + if dice.chance(0.5) { 1 } else { 3 }) % 4;
                }
                let cell = beside(last, side);
                let lone = (0..4)
                    .map(|s| beside(cell, s))
                    .all(|n| n == last || matches!(self.field.at(n), Some(Ground::Rock)));
                let rock = self.field.at(cell) == Some(Ground::Rock);
                if !rock || !lone || self.field.is_edge(cell) {
                    break;
                }
                cells.push(cell);
                last = cell;
            }
            if cells.len() >= 2 {
                self.dig_cells(&cells);
            }
        }
    }

    /// Decides what is in each opening. Only rooms at the end of a way may
    /// be locked: nothing else gets cut off by them.
    fn hang_doors(&mut self, dice: &mut Dice) {
        for (n, room) in self.rooms.iter_mut().enumerate() {
            let last = room.doors.len() == 1;
            for (_, passage) in &mut room.doors {
                if *passage == Passage::Door {
                    *passage = passage_of(room.style, n == 0, last, &self.layout.doors, dice);
                }
            }
        }
        for &r in &self.secret {
            self.rooms[r].doors[0].1 = Passage::SecretDoor;
        }
    }

    fn drawn(self, dice: &mut Dice) -> Dungeon {
        let mut rooms: Vec<usize> = (0..self.rooms.len())
            .filter(|&r| !self.rooms[r].doors.is_empty())
            .collect();
        if rooms.is_empty() {
            // A dungeon of one room needs no door to be one.
            rooms.push(0);
        }
        let rough = self.layout.tunnels.then_some(&mut *dice);
        let (walls, floors) = outline::corridors(
            &self.field,
            &self.dug,
            &self.corridors,
            &self.ways_in,
            rough,
        );
        let mut dungeon = Dungeon {
            walls,
            floors,
            rooms: rooms.len(),
            spaces: Vec::new(),
            lamps: self.lamps(),
        };
        for r in rooms {
            let room = &self.rooms[r];
            let (floor, walls) = outline::room(room, &self.field, dice);
            dungeon.walls.extend(walls);
            let use_as = match r {
                0 => Use::Hall,
                _ if self.secret.contains(&r) => Use::Secret,
                _ => Use::Room,
            };
            if room.style == Style::Cells {
                let (walls, spaces) = outline::cells(room, dice);
                dungeon.walls.extend(walls);
                dungeon.spaces.extend(spaces);
            } else {
                dungeon.spaces.push(Space {
                    floor: floor.clone(),
                    use_as,
                    ways: room.doors.iter().map(|&(port, _)| way_to(port)).collect(),
                });
            }
            dungeon.floors.push(floor);
        }
        dungeon
    }

    /// Lamps along the corridors, not in front of doors.
    fn lamps(&self) -> Vec<Pt> {
        let every = self.layout.corridor_lamps;
        if every == 0 {
            return Vec::new();
        }
        let free = |cell: &&Cell| self.field.walls_at(**cell).next().is_none();
        let cells = self.dug.iter().filter(free).skip(every / 2).step_by(every);
        cells
            .map(|&(x, y)| (f64::from(x) + 0.5, f64::from(y) + 0.5))
            .collect()
    }
}

fn passage_of(style: Style, hall: bool, last: bool, doors: &Doors, dice: &mut Dice) -> Passage {
    let pick = dice.share();
    let portcullis = doors.arch + doors.portcullis;
    match style {
        Style::Crumbled if pick < doors.arch.max(0.75) => Passage::Arch,
        Style::Crumbled => Passage::BrokenDoor,
        _ if hall && pick < doors.portcullis.max(0.3) => Passage::Portcullis,
        _ if last && pick < doors.locked => Passage::LockedDoor,
        _ if pick < doors.arch => Passage::Arch,
        _ if pick < portcullis => Passage::Portcullis,
        _ if pick < portcullis + doors.open => Passage::OpenDoor,
        _ => Passage::Door,
    }
}

/// The floor right behind `port`, inside the room.
fn way_to(port: Port) -> Rect {
    let (a, b) = ends_of(port);
    let deep = 1.1;
    let inner = match port.side {
        0 => (a.0, a.1 + deep),
        1 => (a.0 - deep, a.1),
        2 => (a.0, a.1 - deep),
        _ => (a.0 + deep, a.1),
    };
    Rect::of(&[a, b, inner])
}

/// Where `port` is on the wall it goes through: both ends, clockwise around
/// the room.
pub fn ends_of(port: Port) -> (Pt, Pt) {
    let (x, y) = (f64::from(port.cell.0), f64::from(port.cell.1));
    match port.side {
        0 => ((x, y + 1.0), (x + 1.0, y + 1.0)),
        1 => ((x, y), (x, y + 1.0)),
        2 => ((x + 1.0, y), (x, y)),
        _ => ((x + 1.0, y + 1.0), (x + 1.0, y)),
    }
}
