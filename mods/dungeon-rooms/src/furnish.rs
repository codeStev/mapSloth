//! Puts furniture and lamps into rooms: inside the walls, clear of the
//! doors, and nothing on top of another.

use dice::Dice;

use crate::{
    outline::Pt,
    theme::{Lamp, Piece, Place, Purpose, Rgb},
};

/// A room to furnish, or a part of one.
pub struct Space {
    pub floor: Vec<Pt>,
    pub use_as: Use,
    /// In front of the doors, kept clear.
    pub ways: Vec<Rect>,
}

impl Space {
    /// Where a pool fits into the middle that takes `share` of the space's
    /// length and width, or somewhat less.
    pub fn pool(&self, share: f64) -> Option<Rect> {
        let b = Rect::of(&self.floor);
        let pool = |step: u32| {
            let share = share * (1.0 - 0.1 * f64::from(step));
            let size = ((b.right - b.left) * share, (b.bottom - b.top) * share);
            (size.0.min(size.1) >= SMALLEST_POOL).then(|| Rect::around(b.middle(), size))
        };
        (0..6).map_while(pool).find(|pool| {
            let all = pool.with_shore();
            all.is_in(&self.floor) && !self.ways.iter().any(|w| w.overlaps(&all))
        })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Use {
    Hall,
    Room,
    Secret,
    Cell,
    /// Between cells: only lamps.
    Aisle,
}

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Rect {
    fn around(at: Pt, (width, height): Pt) -> Self {
        Self {
            left: at.0 - width / 2.0,
            top: at.1 - height / 2.0,
            right: at.0 + width / 2.0,
            bottom: at.1 + height / 2.0,
        }
    }

    pub fn of(points: &[Pt]) -> Self {
        let none = Self {
            left: f64::INFINITY,
            top: f64::INFINITY,
            right: f64::NEG_INFINITY,
            bottom: f64::NEG_INFINITY,
        };
        points.iter().fold(none, |r, p| Self {
            left: r.left.min(p.0),
            top: r.top.min(p.1),
            right: r.right.max(p.0),
            bottom: r.bottom.max(p.1),
        })
    }

    fn with_shore(&self) -> Self {
        Self {
            left: self.left - SHORE,
            top: self.top - SHORE,
            right: self.right + SHORE,
            bottom: self.bottom + SHORE,
        }
    }

    /// Its outline, `cut` cells of each side missing at the corners.
    fn with_cut_corners(&self, cut: f64) -> Vec<Pt> {
        let Self {
            left,
            top,
            right,
            bottom,
        } = *self;
        vec![
            (left + cut, top),
            (right - cut, top),
            (right, top + cut),
            (right, bottom - cut),
            (right - cut, bottom),
            (left + cut, bottom),
            (left, bottom - cut),
            (left, top + cut),
        ]
    }

    pub fn middle(&self) -> Pt {
        (
            (self.left + self.right) / 2.0,
            (self.top + self.bottom) / 2.0,
        )
    }

    /// Whether all of it is on `floor`.
    fn is_in(&self, floor: &[Pt]) -> bool {
        let (x, y) = self.middle();
        let corners = [
            (self.left, self.top),
            (self.right, self.top),
            (self.right, self.bottom),
            (self.left, self.bottom),
        ];
        let middles = [
            (x, self.top),
            (self.right, y),
            (x, self.bottom),
            (self.left, y),
        ];
        let mut points = corners.into_iter().chain(middles);
        // No corner of the walls may stick into it either.
        let clear = !floor
            .iter()
            .any(|p| p.0 > self.left && p.0 < self.right && p.1 > self.top && p.1 < self.bottom);
        clear && points.all(|p| contains(floor, p))
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }
}

/// An asset found for a piece or a lamp.
#[derive(Clone)]
pub struct Item {
    pub asset: String,
    /// In cells, as large as it will be drawn.
    pub size: Pt,
    pub scale: f64,
    pub colorable: bool,
}

/// An object to place.
pub struct Thing {
    pub item: Item,
    pub at: Pt,
    pub rotation: f64,
    pub color: Rgb,
}

pub struct Furnisher<'a, Find> {
    /// How much is put into rooms, 0 (nothing) to 1.
    pub amount: f64,
    /// What the library has for a piece.
    pub find: Find,
    /// The theme's lamp, and what the library has for it.
    pub lamp: Option<(&'static Lamp, &'a [Item])>,
}

/// What came into a room.
#[derive(Default)]
pub struct Furnished {
    pub things: Vec<Thing>,
    pub lights: Vec<(Pt, &'static Lamp)>,
    /// The shores of pools.
    pub pools: Vec<Vec<Pt>>,
}

impl<'a, Find: Fn(&Piece) -> &'a [Item]> Furnisher<'a, Find> {
    pub fn furnish(&self, space: &Space, purpose: &Purpose, dice: &mut Dice) -> Furnished {
        let mut room = Filling {
            space,
            bounds: Rect::of(&space.floor),
            taken: space.ways.clone(),
            out: Furnished::default(),
        };
        if let Some(pool) = space.pool(purpose.pool) {
            room.taken.push(pool.with_shore());
            room.out.pools.push(pool.with_cut_corners(0.3));
        }
        let pieces = if self.amount > 0.0 {
            purpose.pieces
        } else {
            &[]
        };
        for piece in pieces {
            let items = (self.find)(piece);
            if items.is_empty() {
                continue;
            }
            // One kind per room looks like someone put it there.
            let item = &items[dice.below(items.len() as u32) as usize];
            let several = |n: u32| (f64::from(n) * 2.0 * self.amount).round().max(1.0) as u32;
            let place = match piece.place {
                Place::Wall(n) if n > 1 => Place::Wall(several(n)),
                Place::Around(n) => Place::Around(several(n)),
                place => place,
            };
            room.put(item, place, piece.color, dice);
        }
        self.light(&mut room, dice);
        room.out
    }

    fn light(&self, room: &mut Filling, dice: &mut Dice) {
        let Some((lamp, looks)) = self.lamp else {
            return;
        };
        let b = room.bounds;
        let large = (b.right - b.left) * (b.bottom - b.top);
        let count = match room.space.use_as {
            Use::Hall => 2 + (large / 40.0) as u32,
            Use::Aisle => 1 + (large / 8.0) as u32,
            Use::Room => 1 + u32::from(large > 30.0),
            Use::Secret | Use::Cell => 0,
        };
        let look = look_of(looks, dice);
        let before = room.out.things.len();
        // Lamps keep away from each other, so that no spot gets too bright.
        let taken = room.taken.clone();
        for _ in 0..count {
            let all = room.out.things.len();
            room.put(&look, Place::Wall(1), lamp.color, dice);
            if let Some(new) = room.out.things.get(all) {
                let apart = 2.0 * (2.0 * lamp.bright + 0.5);
                room.taken.push(Rect::around(new.at, (apart, apart)));
            }
        }
        room.taken = taken;
        let lit = room.out.things[before..].iter().map(|t| (t.at, lamp));
        room.out.lights.extend(lit);
        if looks.is_empty() {
            room.out.things.truncate(before);
        }
    }

    /// Lamps at the places given.
    pub fn hang_lamps(&self, places: &[Pt], dice: &mut Dice) -> Furnished {
        let mut out = Furnished::default();
        let Some((lamp, looks)) = self.lamp else {
            return out;
        };
        let item = look_of(looks, dice);
        for &at in places {
            out.lights.push((at, lamp));
            if !looks.is_empty() {
                out.things.push(Thing {
                    item: item.clone(),
                    at,
                    rotation: 0.0,
                    color: lamp.color,
                });
            }
        }
        out
    }
}

/// One of `looks`; without any there still is a light somewhere.
fn look_of(looks: &[Item], dice: &mut Dice) -> Item {
    let one = looks.get(dice.below(looks.len() as u32) as usize);
    one.cloned().unwrap_or(Item {
        asset: String::new(),
        size: (0.4, 0.4),
        scale: 1.0,
        colorable: false,
    })
}

/// A room while it is filled.
struct Filling<'a> {
    space: &'a Space,
    bounds: Rect,
    taken: Vec<Rect>,
    out: Furnished,
}

/// A smaller pool isn't worth it, in cells.
const SMALLEST_POOL: f64 = 1.2;

/// Free ground around a pool.
const SHORE: f64 = 0.3;

/// Free space around everything.
const GAP: f64 = 0.08;

impl Filling<'_> {
    fn put(&mut self, item: &Item, place: Place, color: Rgb, dice: &mut Dice) {
        let b = self.bounds;
        match place {
            Place::Middle => {
                // Long things along a long room.
                let turn = (item.size.0 > item.size.1) != (b.right - b.left > b.bottom - b.top);
                let turn = if turn && item.size.0 != item.size.1 {
                    90.0
                } else {
                    0.0
                };
                self.set(item, b.middle(), turn, color);
            }
            Place::Rows => self.rows(item, color),
            Place::Corners => {
                let (w, h) = (item.size.0 / 2.0 + 0.25, item.size.1 / 2.0 + 0.25);
                for (x, y) in [
                    (b.left + w, b.top + h),
                    (b.right - w, b.top + h),
                    (b.left + w, b.bottom - h),
                    (b.right - w, b.bottom - h),
                ] {
                    self.set(item, (x, y), 0.0, color);
                }
            }
            Place::Wall(n) => {
                let mut left = n;
                for _ in 0..n * 6 {
                    if left > 0 && self.at_wall(item, color, dice) {
                        left -= 1;
                    }
                }
            }
            Place::Around(n) => {
                let mut left = n;
                for _ in 0..n * 6 {
                    let at = (
                        b.left + dice.share() * (b.right - b.left),
                        b.top + dice.share() * (b.bottom - b.top),
                    );
                    let turn = f64::from(dice.below(24)) * 15.0;
                    if left > 0 && self.set(item, at, turn, color) {
                        left -= 1;
                    }
                }
            }
        }
    }

    /// Equal rows and columns around the middle, with room to walk.
    fn rows(&mut self, item: &Item, color: Rgb) {
        let b = self.bounds;
        let walk = 0.9;
        let count = |long: f64, size: f64| ((long - walk) / (size + walk)).floor().max(1.0) as u32;
        let (w, h) = item.size;
        let (across, down) = (count(b.right - b.left, w), count(b.bottom - b.top, h));
        let middle = b.middle();
        let offset = |i: u32, n: u32| f64::from(i) - f64::from(n - 1) / 2.0;
        for row in 0..down {
            for column in 0..across {
                let at = (
                    middle.0 + offset(column, across) * (w + walk),
                    middle.1 + offset(row, down) * (h + walk),
                );
                self.set(item, at, 0.0, color);
            }
        }
    }

    /// Somewhere along the walls; from ragged ones it moves away until it
    /// fits.
    fn at_wall(&mut self, item: &Item, color: Rgb, dice: &mut Dice) -> bool {
        let b = self.bounds;
        let side = dice.below(4);
        let t = dice.share();
        let (w, h) = (item.size.0 / 2.0, item.size.1 / 2.0);
        // Turned, its width runs along the side walls.
        let along = |from: f64, to: f64| from + w + t * (to - from - 2.0 * w).max(0.0);
        let deep = 0.35 * (b.right - b.left).min(b.bottom - b.top);
        for step in 0..=(deep / 0.15) as u32 {
            let off = h + 0.12 + f64::from(step) * 0.15;
            let at = match side {
                0 => (along(b.left, b.right), b.top + off),
                1 => (b.right - off, along(b.top, b.bottom)),
                2 => (along(b.left, b.right), b.bottom - off),
                _ => (b.left + off, along(b.top, b.bottom)),
            };
            let turn = f64::from(side) * 90.0;
            if bounds_of(item, at, turn).is_in(&self.space.floor) {
                // As close to the wall as it gets: free or not.
                return self.set(item, at, turn, color);
            }
        }
        false
    }

    /// Puts it there if there is room.
    fn set(&mut self, item: &Item, at: Pt, rotation: f64, color: Rgb) -> bool {
        let place = bounds_of(item, at, rotation);
        if self.taken.iter().any(|r| r.overlaps(&place)) || !place.is_in(&self.space.floor) {
            return false;
        }
        self.taken.push(place);
        self.out.things.push(Thing {
            item: item.clone(),
            at,
            rotation,
            color,
        });
        true
    }
}

/// The space `item` takes up when turned, with a little around it.
fn bounds_of(item: &Item, at: Pt, rotation: f64) -> Rect {
    let (sin, cos) = rotation.to_radians().sin_cos();
    let (w, h) = item.size;
    let size = (
        w * cos.abs() + h * sin.abs() + GAP,
        w * sin.abs() + h * cos.abs() + GAP,
    );
    Rect::around(at, size)
}

/// Whether `p` is in the polygon `ring`.
fn contains(ring: &[Pt], p: Pt) -> bool {
    let next = ring.iter().cycle().skip(1);
    let crossed = ring.iter().zip(next).filter(|(a, b)| {
        (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0
    });
    crossed.count() % 2 == 1
}
