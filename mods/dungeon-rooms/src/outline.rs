//! Draws what was planned: walls with their doors, and floors.

use std::collections::{BTreeMap, BTreeSet};

use dice::Dice;

use crate::{
    ground::{Cell, Field, Ground, beside},
    plan::{Passage, Room, Style, ends_of},
};

pub type Pt = (f64, f64);

/// A wall and what is in it, by the middle of each opening.
pub struct Line {
    pub points: Vec<Pt>,
    pub doors: Vec<(Pt, Passage)>,
}

/// The outline of a corridor's `cells`: one, unless they touch themselves.
pub fn around(cells: &[Cell]) -> Vec<Vec<Pt>> {
    let own: BTreeSet<Cell> = cells.iter().copied().collect();
    let lines = trace(cells, |cell, side| !own.contains(&beside(cell, side)));
    lines.into_iter().map(open_ring).collect()
}

/// The walls along all corridors: where rock begins, and at the area's edge
/// but for the ways in. Rooms have walls of their own.
pub fn corridors(field: &Field, dug: &[Cell], ways_in: &[(Cell, usize)]) -> Vec<Line> {
    let lines = trace(dug, |cell, side| match field.at(beside(cell, side)) {
        Some(ground) => ground == Ground::Rock,
        None => !ways_in.contains(&(cell, side)),
    });
    let line = |points| Line {
        points,
        doors: Vec::new(),
    };
    lines.into_iter().map(line).collect()
}

/// Joins the sides of `cells` that are a `wall` to lines, clockwise around
/// the cells; closed ones end where they start.
fn trace(cells: &[Cell], wall: impl Fn(Cell, usize) -> bool) -> Vec<Vec<Pt>> {
    // Per corner the directions walls leave it in, a bit each: a wall above
    // a cell goes right, one on its right side down, and so on.
    let mut leaving: BTreeMap<Cell, u8> = BTreeMap::new();
    let mut arriving: BTreeMap<Cell, u32> = BTreeMap::new();
    for &(x, y) in cells {
        let corners = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
        for side in 0..4 {
            if wall((x, y), side) {
                *leaving.entry(corners[side]).or_default() |= 1 << side;
                *arriving.entry(corners[(side + 1) % 4]).or_default() += 1;
            }
        }
    }
    // Open lines first, from where nothing arrives; then the closed ones.
    let count = |at: &Cell| arriving.get(at).copied().unwrap_or(0);
    let (mut starts, closed): (Vec<Cell>, Vec<Cell>) = leaving
        .keys()
        .partition(|at| leaving[at].count_ones() > count(at));
    starts.extend(closed);
    let mut lines = Vec::new();
    for start in starts {
        while leaving.get(&start).is_some_and(|&sides| sides != 0) {
            lines.push(follow(start, &mut leaving));
        }
    }
    lines
}

/// One line from `start`, taken out of `leaving`. Where two lines meet it
/// turns right, staying with its cell.
fn follow(start: Cell, leaving: &mut BTreeMap<Cell, u8>) -> Vec<Pt> {
    let mut line: Vec<Cell> = vec![start];
    let mut at = start;
    let mut side = None;
    while let Some(sides) = leaving.get_mut(&at) {
        let order = [1, 0, 3].map(|turn| side.map_or(turn, |s: usize| (s + turn) % 4));
        let next = match side {
            None => (0..4).find(|s| *sides & (1 << s) != 0),
            Some(_) => order.into_iter().find(|s| *sides & (1 << s) != 0),
        };
        let Some(next) = next else { break };
        *sides &= !(1 << next);
        if side == Some(next) {
            line.pop();
        }
        // Along the top of a cell one goes right, and so on.
        at = beside(at, (next + 1) % 4);
        line.push(at);
        side = Some(next);
        if at == start {
            break;
        }
    }
    line.into_iter()
        .map(|(x, y)| (f64::from(x), f64::from(y)))
        .collect()
}

/// A closed line without the repeated end.
fn open_ring(mut line: Vec<Pt>) -> Vec<Pt> {
    line.pop();
    line
}

/// A point of a room's outline; from a fixed one on, to the next, there may
/// be an opening.
#[derive(Clone, Copy)]
struct Spot {
    at: Pt,
    fixed: bool,
    opening: Option<Passage>,
}

/// The floor and the walls of `room`.
pub fn room(room: &Room, dice: &mut Dice) -> (Vec<Pt>, Vec<Line>) {
    let mut spots = spots(room);
    if room.style == Style::Crumbled {
        spots = crumble(room, &spots, dice);
    }
    let floor = spots.iter().map(|s| s.at).collect();
    (floor, walls(&spots))
}

/// The outline clockwise from the top left, with the openings in it.
fn spots(room: &Room) -> Vec<Spot> {
    let b = room.block;
    let (left, top) = (f64::from(b.x), f64::from(b.y));
    let (right, bottom) = (left + f64::from(b.width), top + f64::from(b.height));
    let plain = |at| Spot {
        at,
        fixed: false,
        opening: None,
    };
    let mut spots = Vec::new();
    for side in 0..4 {
        // The corner before this side, seen from the room's middle.
        let (corner, x, y) = match side {
            0 => ((left, top), 1.0, 1.0),
            1 => ((right, top), -1.0, 1.0),
            2 => ((right, bottom), -1.0, -1.0),
            _ => ((left, bottom), 1.0, -1.0),
        };
        spots.extend(rounded(room, corner, (x, y), side).into_iter().map(plain));
        let mut doors: Vec<_> = (room.doors.iter())
            .filter(|(port, _)| port.side == side)
            .map(|&(port, passage)| (ends_of(port), passage))
            .collect();
        let along = |p: Pt| match side {
            0 => p.0,
            1 => p.1,
            2 => -p.0,
            _ => -p.1,
        };
        doors.sort_by(|a, b| along(a.0.0).total_cmp(&along(b.0.0)));
        for ((from, to), passage) in doors {
            let fixed = |at, opening| Spot {
                at,
                fixed: true,
                opening,
            };
            spots.push(fixed(from, Some(passage)));
            spots.push(fixed(to, None));
        }
    }
    let mut tidy: Vec<Spot> = Vec::new();
    for spot in spots {
        // A door may begin right at a corner or where another ends.
        match tidy.last_mut() {
            Some(last) if last.at == spot.at => {
                last.fixed |= spot.fixed;
                last.opening = last.opening.or(spot.opening);
            }
            _ => tidy.push(spot),
        }
    }
    if tidy.len() > 1 && tidy[0].at == tidy[tidy.len() - 1].at {
        let last = tidy.remove(tidy.len() - 1);
        tidy[0].fixed |= last.fixed;
    }
    tidy
}

/// The points of the corner before `side`: one, two, or an arc.
fn rounded(room: &Room, corner: Pt, (x, y): Pt, side: usize) -> Vec<Pt> {
    let b = room.block;
    let steps = match room.style {
        Style::Square => return vec![corner],
        Style::CutCorners => 1,
        Style::Round | Style::Crumbled => 5,
    };
    let r = f64::from(b.corner);
    let center = (corner.0 + x * r, corner.1 + y * r);
    let start = std::f64::consts::PI * (1.0 + side as f64 / 2.0);
    let across = side == 0 || side == 2;
    (0..=steps)
        .map(|i| {
            let turn = start + std::f64::consts::FRAC_PI_2 * f64::from(i) / f64::from(steps);
            // The ends lie exactly on the walls.
            match i {
                0 if across => (corner.0, center.1),
                0 => (center.0, corner.1),
                i if i == steps && across => (center.0, corner.1),
                i if i == steps => (corner.0, center.1),
                _ => (center.0 + r * turn.cos(), center.1 + r * turn.sin()),
            }
        })
        .collect()
}

/// Lets rock fall in: points along the walls move towards the middle, but
/// not at the openings.
fn crumble(room: &Room, spots: &[Spot], dice: &mut Dice) -> Vec<Spot> {
    let b = room.block;
    let center = (
        f64::from(b.x) + f64::from(b.width) / 2.0,
        f64::from(b.y) + f64::from(b.height) / 2.0,
    );
    let mut fine: Vec<Spot> = Vec::new();
    for (i, &spot) in spots.iter().enumerate() {
        fine.push(spot);
        let next = spots[(i + 1) % spots.len()].at;
        if spot.opening.is_some() {
            continue;
        }
        let parts = (distance(spot.at, next) / 0.8).ceil() as i32;
        for k in 1..parts {
            let t = f64::from(k) / f64::from(parts);
            let at = |a: f64, b: f64| a + (b - a) * t;
            fine.push(Spot {
                at: (at(spot.at.0, next.0), at(spot.at.1, next.1)),
                fixed: false,
                opening: None,
            });
        }
    }
    let fixed: Vec<Pt> = fine.iter().filter(|s| s.fixed).map(|s| s.at).collect();
    // Heaps a few points wide, with rough stones on them.
    let heaps: Vec<f64> = (0..fine.len() / 3 + 1).map(|_| dice.share()).collect();
    for (i, spot) in fine.iter_mut().enumerate().filter(|(_, s)| !s.fixed) {
        let (h, t) = (i / 3, (i % 3) as f64 / 3.0);
        let heap = heaps[h] * (1.0 - t) + heaps[(h + 1) % heaps.len()] * t;
        let near = fixed.iter().map(|&p| distance(p, spot.at));
        let near = (near.fold(2.0, f64::min) / 2.0).min(1.0);
        let depth = (0.3 * heap + 0.08 * dice.share()) * near;
        spot.at.0 += (center.0 - spot.at.0) * depth;
        spot.at.1 += (center.1 - spot.at.1) * depth;
    }
    fine
}

/// The outline as walls: one closed line, or the parts between arches.
fn walls(spots: &[Spot]) -> Vec<Line> {
    let n = spots.len();
    let arch = |s: &Spot| s.opening == Some(Passage::Arch);
    // From behind an arch, so that no part is torn in two.
    let first = spots.iter().position(arch).map_or(0, |i| i + 1);
    let mut walls = Vec::new();
    let mut line = Line {
        points: Vec::new(),
        doors: Vec::new(),
    };
    for i in first..first + n {
        let (spot, next) = (spots[i % n], spots[(i + 1) % n].at);
        line.points.push(spot.at);
        match spot.opening {
            Some(Passage::Arch) => {
                let points = std::mem::take(&mut line.points);
                let doors = std::mem::take(&mut line.doors);
                if points.len() > 1 {
                    walls.push(Line { points, doors });
                }
            }
            Some(passage) => {
                let middle = ((spot.at.0 + next.0) / 2.0, (spot.at.1 + next.1) / 2.0);
                line.doors.push((middle, passage));
            }
            None => {}
        }
    }
    if !line.points.is_empty() {
        line.points.push(spots[first % n].at);
        walls.push(line);
    }
    walls
}

fn distance(a: Pt, b: Pt) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
