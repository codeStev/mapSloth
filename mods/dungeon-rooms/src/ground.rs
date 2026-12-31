//! The ground a dungeon is built in: cells of rock, rooms and corridors, and
//! the ways corridors take through it.

use std::{cmp::Reverse, collections::BinaryHeap};

use dice::Dice;

/// A cell, by its column and row.
pub type Cell = (i32, i32);

/// The way to the cell above, right, below and left of a cell.
pub const SIDES: [Cell; 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

pub fn beside(cell: Cell, side: usize) -> Cell {
    (cell.0 + SIDES[side].0, cell.1 + SIDES[side].1)
}

pub fn opposite(side: usize) -> usize {
    (side + 2) % 4
}

#[derive(Clone, Copy, PartialEq)]
pub enum Ground {
    Rock,
    Corridor,
    Room(usize),
}

/// A place in a room's wall where a corridor may arrive.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Port {
    pub room: usize,
    /// Which wall, as in [`SIDES`].
    pub side: usize,
    /// The cell outside.
    pub cell: Cell,
}

/// The cells a room takes up.
#[derive(Clone, Copy)]
pub struct Block {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// This many cells from its corners there are no ports; they may be cut
    /// off or round.
    pub corner: Along,
}

/// How many cells at both ends of a wall: of those above and below, and of
/// those at the sides.
#[derive(Clone, Copy)]
pub struct Along {
    pub across: i32,
    pub down: i32,
}

impl Block {
    /// Whether less than `gap` cells of rock are between the two.
    pub fn is_near(&self, other: &Block, gap: i32) -> bool {
        self.x < other.x + other.width + gap
            && other.x < self.x + self.width + gap
            && self.y < other.y + other.height + gap
            && other.y < self.y + self.height + gap
    }

    /// The cells outside its walls where corridors may arrive.
    fn ports(self, room: usize) -> impl Iterator<Item = Port> {
        let across = self.corner.across..self.width - self.corner.across;
        let down = self.corner.down..self.height - self.corner.down;
        let port = move |side, cell| Port { room, side, cell };
        across
            .flat_map(move |i| {
                [
                    port(0, (self.x + i, self.y - 1)),
                    port(2, (self.x + i, self.y + self.height)),
                ]
            })
            .chain(down.flat_map(move |i| {
                [
                    port(1, (self.x + self.width, self.y + i)),
                    port(3, (self.x - 1, self.y + i)),
                ]
            }))
    }
}

pub struct Field {
    pub width: i32,
    pub height: i32,
    ground: Vec<Ground>,
    /// What digging a cell costs on top: makes corridors wind.
    hard: Vec<u32>,
    blocks: Vec<Block>,
}

impl Field {
    pub fn new(width: i32, height: i32, blocks: Vec<Block>) -> Self {
        let mut field = Self {
            width,
            height,
            ground: vec![Ground::Rock; (width * height) as usize],
            hard: vec![0; (width * height) as usize],
            blocks,
        };
        for (room, b) in field.blocks.clone().iter().enumerate() {
            for y in b.y..b.y + b.height {
                for x in b.x..b.x + b.width {
                    field.set((x, y), Ground::Room(room));
                }
            }
        }
        field
    }

    /// Makes some rock harder than other, so that corridors go around it.
    pub fn harden(&mut self, dice: &mut Dice) {
        for hard in &mut self.hard {
            *hard = dice.below(9);
        }
    }

    fn index(&self, (x, y): Cell) -> Option<usize> {
        let inside = x >= 0 && y >= 0 && x < self.width && y < self.height;
        inside.then(|| (y * self.width + x) as usize)
    }

    fn cell(&self, i: usize) -> Cell {
        (i as i32 % self.width, i as i32 / self.width)
    }

    pub fn at(&self, cell: Cell) -> Option<Ground> {
        self.index(cell).map(|i| self.ground[i])
    }

    pub fn set(&mut self, cell: Cell, ground: Ground) {
        if let Some(i) = self.index(cell) {
            self.ground[i] = ground;
        }
    }

    /// Whether `cell` is at the area's edge, where only ways in are dug.
    pub fn is_edge(&self, (x, y): Cell) -> bool {
        x == 0 || y == 0 || x == self.width - 1 || y == self.height - 1
    }

    pub fn is_corridor(&self, cell: Cell) -> bool {
        self.at(cell) == Some(Ground::Corridor)
    }

    /// Whether a corridor is beside `cell`.
    pub fn by_corridor(&self, cell: Cell) -> bool {
        (0..4).any(|side| self.is_corridor(beside(cell, side)))
    }

    /// The rooms beside `cell`, with the wall that faces it.
    pub fn walls_at(&self, cell: Cell) -> impl Iterator<Item = Port> {
        (0..4).filter_map(move |side| match self.at(beside(cell, side)) {
            Some(Ground::Room(room)) => Some(Port {
                room,
                side: opposite(side),
                cell,
            }),
            _ => None,
        })
    }

    /// Whether the wall runs straight there.
    pub fn takes(&self, port: Port) -> bool {
        let b = self.blocks[port.room];
        let (at, long, corner) = match port.side {
            0 | 2 => (port.cell.0 - b.x, b.width, b.corner.across),
            _ => (port.cell.1 - b.y, b.height, b.corner.down),
        };
        at >= corner && at < long - corner
    }

    pub fn ports(&self, room: usize) -> impl Iterator<Item = Port> {
        self.blocks[room]
            .ports(room)
            .filter(|p| self.at(p.cell) == Some(Ground::Rock) && !self.is_edge(p.cell))
    }
}

const NONE: usize = usize::MAX;

/// Looks for the cheapest way to dig: corners cost extra, so that corridors
/// run straight. More starts may be added while it goes on.
pub struct Search {
    cost: Vec<u32>,
    before: Vec<usize>,
    /// The door a way starts at, if it starts at a room.
    start: Vec<Option<Port>>,
    next: BinaryHeap<Reverse<(u32, usize)>>,
}

impl Search {
    pub fn new(field: &Field) -> Self {
        let n = field.ground.len();
        Self {
            cost: vec![u32::MAX; n],
            before: vec![NONE; n],
            start: vec![None; n],
            next: BinaryHeap::new(),
        }
    }

    pub fn start(&mut self, field: &Field, cell: Cell, port: Option<Port>, cost: u32) {
        let Some(i) = field.index(cell) else { return };
        if cost < self.cost[i] {
            self.cost[i] = cost;
            self.before[i] = NONE;
            self.start[i] = port;
            self.next.push(Reverse((cost, i)));
        }
    }

    /// The nearest cell for which `found` holds, going through rock that
    /// `free` allows, no farther than `most`.
    pub fn run<T>(
        &mut self,
        field: &Field,
        most: u32,
        free: impl Fn(Cell) -> bool,
        mut found: impl FnMut(Cell) -> Option<T>,
    ) -> Option<(Cell, T)> {
        while let Some(Reverse((cost, i))) = self.next.pop() {
            if cost > self.cost[i] {
                continue;
            }
            if cost > most {
                return None;
            }
            let cell = field.cell(i);
            if let Some(what) = found(cell) {
                return Some((cell, what));
            }
            let from = self.before[i];
            for side in 0..4 {
                let to = beside(cell, side);
                let Some(n) = field.index(to) else { continue };
                if field.ground[n] != Ground::Rock || field.is_edge(to) || !free(to) {
                    continue;
                }
                let turns = from != NONE && beside(field.cell(from), side) != cell;
                let cost = cost + field.hard[n] + if turns { 6 } else { 2 };
                if cost < self.cost[n] {
                    self.cost[n] = cost;
                    self.before[n] = i;
                    self.next.push(Reverse((cost, n)));
                }
            }
        }
        None
    }

    /// The way found to `to`, from its end to its start.
    pub fn way(&self, field: &Field, to: Cell) -> (Vec<Cell>, Option<Port>) {
        let mut way = Vec::new();
        let mut i = field.index(to).unwrap_or(NONE);
        let mut start = None;
        while i != NONE {
            way.push(field.cell(i));
            start = self.start[i];
            i = self.before[i];
        }
        (way, start)
    }
}
