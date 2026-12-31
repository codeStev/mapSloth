//! The shape of a cave: caverns grown on a fine grid from random rock,
//! joined by passages, then outlined as ragged walls.

use crate::dice::Dice;

pub type Pt = (f64, f64);

/// What to dig. Lengths are in grid cells.
#[derive(Clone, Copy)]
pub struct Plan {
    pub width: f64,
    pub height: f64,
    /// How much of the area is open, 0 (narrow) to 1 (wide).
    pub open: f64,
    /// How ragged the walls are, 0 to 1.
    pub rough: f64,
    /// Openings at the area's edge.
    pub ways_out: u32,
}

/// A cave, from the area's top left corner.
pub struct Cave {
    /// The rock faces; closed ones end where they start.
    pub walls: Vec<Vec<Pt>>,
    /// The floor's outline. Pillars are cut out of it: the outline goes to
    /// each and back the same way.
    pub floor: Vec<Pt>,
}

/// The shortest side of a cave, in cells.
pub const SMALLEST: f64 = 6.0;

/// Above this many squares the grid gets coarser, so that large caves are
/// done within a tool's second.
const MOST_SQUARES: f64 = 30_000.0;

/// Digs a cave; `None` if the area is too small.
pub fn dig(plan: &Plan, dice: &mut Dice) -> Option<Cave> {
    if plan.width < SMALLEST || plan.height < SMALLEST {
        return None;
    }
    let fine = plan.width * plan.height * 4.0 <= MOST_SQUARES;
    // Passages are `brush` squares wide: more than a cell, so that a cell
    // is left once the walls are ragged.
    let (step, brush) = if fine { (0.5, 3) } else { (1.0, 2) };
    let mut grid = Grid::new(
        (plan.width / step) as usize,
        (plan.height / step) as usize,
        brush,
    );
    grid.grow(plan.open, dice);
    grid.widen();
    // Small areas now and then turn out as hardly anything but rock.
    if grid.floor.iter().filter(|&&f| f).count() < grid.floor.len() / 6 {
        grid.hollow_out_the_middle();
    }
    grid.join_caverns(dice);
    for _ in 0..plan.ways_out {
        grid.open_a_way_out(dice);
    }
    grid.drop_splinters();
    grid.part_corners();
    let scale = (plan.width / grid.w as f64, plan.height / grid.h as f64);
    Some(outline(&grid, scale, plan.rough, dice))
}

/// Squares of rock (`false`) and floor (`true`).
struct Grid {
    w: usize,
    h: usize,
    floor: Vec<bool>,
    brush: usize,
}

const SIDES: [(isize, isize); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

impl Grid {
    fn new(w: usize, h: usize, brush: usize) -> Self {
        Self {
            w,
            h,
            floor: vec![false; w * h],
            brush,
        }
    }

    fn at(&self, x: isize, y: isize) -> bool {
        x >= 0
            && y >= 0
            && (x as usize) < self.w
            && (y as usize) < self.h
            && self.floor[y as usize * self.w + x as usize]
    }

    /// The squares beside square `i`, within the grid.
    fn beside(&self, i: usize) -> impl Iterator<Item = usize> + use<> {
        let (x, y, w, h) = (i % self.w, i / self.w, self.w, self.h);
        SIDES.into_iter().filter_map(move |(dx, dy)| {
            let (x, y) = (x.checked_add_signed(dx)?, y.checked_add_signed(dy)?);
            (x < w && y < h).then_some(y * w + x)
        })
    }

    /// Random rock, smoothed until caverns are left: a square becomes what
    /// most squares around it are. The edge stays rock.
    fn grow(&mut self, open: f64, dice: &mut Dice) {
        let share = 0.49 + 0.085 * open;
        // Large patches of more and of less rock make caverns of different
        // sizes instead of an even sponge.
        let patch = 6 * self.brush;
        let (pw, ph) = (self.w / patch + 2, self.h / patch + 2);
        let patches: Vec<f64> = (0..pw * ph).map(|_| dice.share() - 0.5).collect();
        for y in 1..self.h - 1 {
            for x in 1..self.w - 1 {
                let (px, py) = (x as f64 / patch as f64, y as f64 / patch as f64);
                let (i, j) = (px as usize, py as usize);
                let (u, v) = (px.fract(), py.fract());
                let p = |i: usize, j: usize| patches[j * pw + i];
                let bias = (p(i, j) * (1.0 - u) + p(i + 1, j) * u) * (1.0 - v)
                    + (p(i, j + 1) * (1.0 - u) + p(i + 1, j + 1) * u) * v;
                self.floor[y * self.w + x] = dice.share() < share + 0.22 * bias;
            }
        }
        // Sums of three squares beside each other are shared by three rows.
        let mut sums = vec![0_u8; self.w * self.h];
        for _ in 0..5 {
            for (sum, three) in sums[1..].iter_mut().zip(self.floor.windows(3)) {
                *sum = three[0] as u8 + three[1] as u8 + three[2] as u8;
            }
            for y in 1..self.h - 1 {
                let row = y * self.w;
                for i in row + 1..row + self.w - 1 {
                    self.floor[i] = sums[i - self.w] + sums[i] + sums[i + self.w] >= 5;
                }
            }
        }
    }

    /// Keeps only floor the brush fits into: nothing is narrower.
    fn widen(&mut self) {
        let old = std::mem::replace(&mut self.floor, vec![false; self.w * self.h]);
        let b = self.brush;
        for y in 1..self.h - b {
            for x in 1..self.w - b {
                let fits = (0..b).all(|j| {
                    let i = (y + j) * self.w + x;
                    old[i..i + b].iter().all(|&f| f)
                });
                if fits {
                    self.stamp(x, y);
                }
            }
        }
    }

    fn stamp(&mut self, x: usize, y: usize) {
        for j in y..(y + self.brush).min(self.h) {
            let row = j * self.w;
            self.floor[row + x..row + (x + self.brush).min(self.w)].fill(true);
        }
    }

    /// Digs around square `i`, leaving the edge.
    fn dig_at(&mut self, i: usize) {
        let half = self.brush / 2;
        let clamp = |v: usize, end: usize| v.saturating_sub(half).clamp(1, end - 1 - self.brush);
        let (x, y) = (clamp(i % self.w, self.w), clamp(i / self.w, self.h));
        self.stamp(x, y);
    }

    fn hollow_out_the_middle(&mut self) {
        let (cx, cy) = (self.w / 2, self.h / 2);
        for y in cy / 2..=cy + cy / 2 {
            for x in cx / 2..=cx + cx / 2 {
                self.dig_at(y * self.w + x);
            }
        }
    }

    /// The connected parts of rock or floor.
    fn parts(&self, floor: bool) -> Vec<Vec<usize>> {
        let mut seen = vec![false; self.floor.len()];
        let mut parts = Vec::new();
        for start in 0..self.floor.len() {
            if seen[start] || self.floor[start] != floor {
                continue;
            }
            seen[start] = true;
            let mut part = vec![start];
            let mut next = 0;
            while let Some(&i) = part.get(next) {
                next += 1;
                for n in self.beside(i) {
                    if self.floor[n] == floor && !seen[n] {
                        seen[n] = true;
                        part.push(n);
                    }
                }
            }
            parts.push(part);
        }
        parts
    }

    /// Fills in caverns that are hardly more than a niche and joins the
    /// others by passages, the nearest ones first.
    fn join_caverns(&mut self, dice: &mut Dice) {
        let mut parts = self.parts(true);
        parts.sort_by_key(|p| std::cmp::Reverse(p.len()));
        let niche = 3 * self.brush * self.brush;
        for part in parts.iter().skip(1).filter(|p| p.len() < niche) {
            for &i in part {
                self.floor[i] = false;
            }
        }
        let mut n = 0;
        parts.retain(|p| {
            n += 1;
            n == 1 || p.len() >= niche
        });
        // All caverns spread into the rock at the same pace; where two that
        // aren't joined yet meet is the shortest way between them.
        let mut joined: Vec<usize> = (0..parts.len()).collect();
        let mut left = parts.len().saturating_sub(1);
        const NONE: usize = usize::MAX;
        // Which cavern came here, and from which of its squares.
        let mut came = vec![(NONE, 0); self.floor.len()];
        for (n, part) in parts.iter().enumerate() {
            for &i in part {
                came[i] = (n, i);
            }
        }
        let mut queue = parts.concat();
        let mut next = 0;
        while left > 0
            && let Some(&i) = queue.get(next)
        {
            next += 1;
            let (own, from) = came[i];
            for n in self.beside(i) {
                let (other, to) = came[n];
                if other == NONE {
                    came[n] = (own, from);
                    queue.push(n);
                } else if joined[other] != joined[own] {
                    let (gone, kept) = (joined[other], joined[own]);
                    for group in joined.iter_mut().filter(|g| **g == gone) {
                        *group = kept;
                    }
                    left -= 1;
                    self.dig_passage(from, to, dice);
                }
            }
        }
    }

    /// The square of floor outside `own` nearest to `start`.
    fn nearest_floor(&self, start: usize, own: &[bool]) -> Option<usize> {
        let mut seen = vec![false; self.floor.len()];
        seen[start] = true;
        let mut queue = vec![start];
        let mut next = 0;
        while let Some(&i) = queue.get(next) {
            next += 1;
            if self.floor[i] && !own[i] {
                return Some(i);
            }
            for n in self.beside(i) {
                if !seen[n] {
                    seen[n] = true;
                    queue.push(n);
                }
            }
        }
        None
    }

    /// Digs from one square to another, straying a little on the way.
    fn dig_passage(&mut self, from: usize, to: usize, dice: &mut Dice) {
        let (mut x, mut y) = ((from % self.w) as isize, (from / self.w) as isize);
        let (tx, ty) = ((to % self.w) as isize, (to / self.w) as isize);
        let mut stray = 4 * (x.abs_diff(tx) + y.abs_diff(ty));
        loop {
            self.dig_at(y as usize * self.w + x as usize);
            let (dx, dy) = (tx - x, ty - y);
            if (dx, dy) == (0, 0) {
                return;
            }
            if stray > 0 && dice.share() < 0.3 {
                stray -= 1;
                let (sx, sy) = SIDES[dice.below(4) as usize];
                x = (x + sx).clamp(1, self.w as isize - 2);
                y = (y + sy).clamp(1, self.h as isize - 2);
            } else if dice.below((dx.abs() + dy.abs()) as u32) < dx.unsigned_abs() as u32 {
                x += dx.signum();
            } else {
                y += dy.signum();
            }
        }
    }

    /// Breaks through the edge at a random place and joins it to the cave.
    fn open_a_way_out(&mut self, dice: &mut Dice) {
        let b = self.brush;
        let across = dice.below((self.w + self.h) as u32) < self.w as u32;
        let far = dice.below(2) == 1;
        let long = if across { self.w } else { self.h };
        let along = b + dice.below((long - 3 * b) as u32) as usize;
        let deep = if across { self.h } else { self.w };
        for k in 0..=b {
            let k = if far { deep - 1 - k } else { k };
            for j in along..along + b {
                let i = if across {
                    k * self.w + j
                } else {
                    j * self.w + k
                };
                self.floor[i] = true;
            }
        }
        let inside = if far { deep - 1 - b } else { b };
        let middle = along + b / 2;
        let start = if across {
            inside * self.w + middle
        } else {
            middle * self.w + inside
        };
        // The way out itself is floor too: look for floor it doesn't reach.
        let mut own = vec![false; self.floor.len()];
        own[start] = true;
        let mut open = vec![start];
        let mut size = 0;
        while let Some(i) = open.pop() {
            size += 1;
            if size > b * (b + 1) {
                return;
            }
            for n in self.beside(i) {
                if self.floor[n] && !own[n] {
                    own[n] = true;
                    open.push(n);
                }
            }
        }
        if let Some(to) = self.nearest_floor(start, &own) {
            self.dig_passage(start, to, dice);
        }
    }

    /// Removes pillars too thin to notice.
    fn drop_splinters(&mut self) {
        for part in self.parts(false) {
            if part.len() < 2 * self.brush {
                for i in part {
                    self.floor[i] = true;
                }
            }
        }
    }

    /// Opens squares that touch another of their kind only at a corner, so
    /// that the outlines never cross.
    fn part_corners(&mut self) {
        loop {
            let mut found = false;
            for i in 0..(self.h - 1) * self.w {
                if i % self.w == self.w - 1 {
                    continue;
                }
                let (a, b, c, d) = (i, i + 1, i + self.w, i + self.w + 1);
                let f = &self.floor;
                if f[a] == f[d] && f[b] == f[c] && f[a] != f[b] {
                    found = true;
                    for i in [a, b, c, d] {
                        self.floor[i] = true;
                    }
                }
            }
            if !found {
                return;
            }
        }
    }
}

/// A point of an outline.
#[derive(Clone, Copy)]
struct Spot {
    at: Pt,
    /// On the way to the next point the area ends, not the floor: no wall.
    open: bool,
    /// Stays where it is: an end of a way out.
    fixed: bool,
}

/// The outlines of the floor as walls and as one polygon.
fn outline(grid: &Grid, scale: (f64, f64), rough: f64, dice: &mut Dice) -> Cave {
    let mut loops: Vec<Vec<Spot>> = traced(grid)
        .into_iter()
        .map(|spots| ragged(spots, rough, dice))
        .collect();
    for spot in loops.iter_mut().flatten() {
        spot.at = (spot.at.0 * scale.0, spot.at.1 * scale.1);
    }
    let walls = loops.iter().flat_map(|spots| faces(spots)).collect();
    let mut rings: Vec<Vec<Pt>> = loops
        .into_iter()
        .map(|spots| spots.into_iter().map(|s| s.at).collect())
        .collect();
    // The rim is the largest; the others are pillars.
    rings.sort_by(|a, b| area(b).abs().total_cmp(&area(a).abs()));
    let mut rings = rings.into_iter();
    let rim = rings.next().unwrap_or_default();
    Cave {
        walls,
        floor: with_holes(rim, rings.collect()),
    }
}

/// Goes around the floor with the rock on the left: the middle of each
/// square's side that is rock, and both ends of each way out.
fn traced(grid: &Grid) -> Vec<Vec<Spot>> {
    let (w, h) = (grid.w as isize, grid.h as isize);
    // The side that starts at each corner of the squares, as a direction.
    let stride = grid.w + 1;
    let mut sides: Vec<Option<(isize, isize)>> = vec![None; stride * (grid.h + 1)];
    let corner = |x: isize, y: isize| y as usize * stride + x as usize;
    for y in 0..h {
        for x in 0..w {
            if !grid.at(x, y) {
                continue;
            }
            if !grid.at(x, y - 1) {
                sides[corner(x, y)] = Some((1, 0));
            }
            if !grid.at(x + 1, y) {
                sides[corner(x + 1, y)] = Some((0, 1));
            }
            if !grid.at(x, y + 1) {
                sides[corner(x + 1, y + 1)] = Some((-1, 0));
            }
            if !grid.at(x - 1, y) {
                sides[corner(x, y + 1)] = Some((0, -1));
            }
        }
    }
    // On the area's edge, where nothing but the area ends.
    let edge = |x: isize, y: isize, d: (isize, isize)| match d {
        (_, 0) => y == 0 || y == h,
        _ => x == 0 || x == w,
    };
    let mut loops = Vec::new();
    for start in 0..sides.len() {
        let mut spots: Vec<Spot> = Vec::new();
        let (mut x, mut y) = ((start % stride) as isize, (start / stride) as isize);
        let end_of_way_out = |x: isize, y: isize, open: bool| Spot {
            at: (x as f64, y as f64),
            open,
            fixed: true,
        };
        let mut first = None;
        let mut before = None;
        while let Some(d) = sides[corner(x, y)].take() {
            let open = edge(x, y, d);
            first = first.or(Some(open));
            if before.is_some_and(|b| b != open) {
                spots.push(end_of_way_out(x, y, open));
            }
            before = Some(open);
            if !open {
                spots.push(Spot {
                    at: (x as f64 + d.0 as f64 / 2.0, y as f64 + d.1 as f64 / 2.0),
                    open,
                    fixed: false,
                });
            }
            (x, y) = (x + d.0, y + d.1);
        }
        if let Some(open) = first.filter(|_| first != before) {
            spots.push(end_of_way_out(x, y, open));
        }
        if !spots.is_empty() {
            loops.push(spots);
        }
    }
    loops
}

/// Rounds the squares off, makes the line ragged and leaves out points
/// that hardly bend it.
fn ragged(mut spots: Vec<Spot>, rough: f64, dice: &mut Dice) -> Vec<Spot> {
    let n = spots.len();
    for _ in 0..3 {
        let old = spots.clone();
        for i in 0..n {
            if !old[i].fixed {
                let (a, b, c) = (old[(i + n - 1) % n].at, old[i].at, old[(i + 1) % n].at);
                spots[i].at = ((a.0 + 2.0 * b.0 + c.0) / 4.0, (a.1 + 2.0 * b.1 + c.1) / 4.0);
            }
        }
    }
    for spot in spots.iter_mut().filter(|s| !s.fixed) {
        let mut stray = || (dice.share() - 0.5) * 0.5 * rough;
        spot.at = (spot.at.0 + stray(), spot.at.1 + stray());
    }
    // From a point that stays, so that the ends of ways out are kept.
    let first = spots.iter().position(|s| s.fixed).unwrap_or(0);
    spots.rotate_left(first);
    let mut kept: Vec<usize> = (0..n).filter(|&i| i == 0 || spots[i].fixed).collect();
    if kept.len() == 1 {
        // The farthest point halves a closed line.
        let far = |i: &usize| distance(spots[*i].at, spots[0].at);
        kept.extend((1..n).max_by(|a, b| far(a).total_cmp(&far(b))));
    }
    kept.push(n);
    let mut out = Vec::new();
    for pair in kept.windows(2) {
        simplify(&spots, pair[0], pair[1], &mut out);
    }
    out
}

/// How far the simplified line may be off, in squares.
const OFF: f64 = 0.28;

/// Keeps the points from `a` up to but without `b` that matter
/// (Douglas–Peucker); `spots.len()` is the first point again.
fn simplify(spots: &[Spot], a: usize, b: usize, out: &mut Vec<Spot>) {
    let at = |i: usize| spots[i % spots.len()].at;
    let far = (a + 1..b)
        .map(|i| (i, off_line(at(i), at(a), at(b))))
        .max_by(|x, y| x.1.total_cmp(&y.1));
    match far {
        Some((i, off)) if off > OFF * OFF => {
            simplify(spots, a, i, out);
            simplify(spots, i, b, out);
        }
        _ => out.push(spots[a]),
    }
}

/// The rock faces of an outline: all of it, or the parts between ways out.
fn faces(spots: &[Spot]) -> Vec<Vec<Pt>> {
    let n = spots.len();
    let Some(open) = spots.iter().position(|s| s.open) else {
        return vec![spots.iter().chain(&spots[..1]).map(|s| s.at).collect()];
    };
    let mut faces = Vec::new();
    let mut face: Vec<Pt> = Vec::new();
    for i in (open + 1..=open + n).map(|i| i % n) {
        face.push(spots[i].at);
        if spots[i].open {
            if face.len() > 1 {
                faces.push(std::mem::take(&mut face));
            }
            face.clear();
        }
    }
    faces
}

/// One outline of `rim` without `holes`: each is joined at its nearest
/// point, going there and back.
fn with_holes(mut rim: Vec<Pt>, mut holes: Vec<Vec<Pt>>) -> Vec<Pt> {
    // From the left, each hole sees the rim or one joined before.
    let left = |hole: &Vec<Pt>| hole.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    holes.sort_by(|a, b| left(a).total_cmp(&left(b)));
    // Where a hole is joined already, another one would tangle the two.
    let mut taken = vec![false; rim.len()];
    for hole in holes {
        let Some(from) = (0..hole.len()).min_by(|&a, &b| hole[a].0.total_cmp(&hole[b].0)) else {
            continue;
        };
        let p = hole[from];
        let mut near: Vec<(f64, usize)> = (0..rim.len())
            .filter(|&i| rim[i].0 <= p.0 && !taken[i])
            .map(|i| (distance(rim[i], p), i))
            .collect();
        near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, to)) = near.into_iter().find(|&(_, i)| free(&rim, rim[i], p)) else {
            continue;
        };
        let way = (0..=hole.len()).map(|k| hole[(from + k) % hole.len()]);
        let way: Vec<Pt> = way.chain([rim[to]]).collect();
        // Both ends of the way there and back.
        let mut ends = vec![false; way.len()];
        (ends[0], ends[hole.len()], ends[hole.len() + 1]) = (true, true, true);
        taken[to] = true;
        taken.splice(to + 1..to + 1, ends);
        rim.splice(to + 1..to + 1, way);
    }
    rim
}

/// Whether nothing of `rim` crosses the way from `a` to `b`.
fn free(rim: &[Pt], a: Pt, b: Pt) -> bool {
    let side = |a: Pt, b: Pt, p: Pt| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
    (0..rim.len()).all(|i| {
        let (c, d) = (rim[i], rim[(i + 1) % rim.len()]);
        c == a
            || d == a
            || side(a, b, c) * side(a, b, d) > 0.0
            || side(c, d, a) * side(c, d, b) > 0.0
    })
}

fn area(ring: &[Pt]) -> f64 {
    let next = ring.iter().cycle().skip(1);
    ring.iter()
        .zip(next)
        .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
        .sum::<f64>()
        / 2.0
}

/// The distance, squared: enough to compare, and quick.
fn distance(a: Pt, b: Pt) -> f64 {
    let (dx, dy) = (a.0 - b.0, a.1 - b.1);
    dx * dx + dy * dy
}

/// How far `p` is from the line between `a` and `b`, squared.
fn off_line(p: Pt, a: Pt, b: Pt) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = dx * dx + dy * dy;
    if long == 0.0 {
        return distance(p, a);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / long).clamp(0.0, 1.0);
    distance(p, (a.0 + t * dx, a.1 + t * dy))
}
