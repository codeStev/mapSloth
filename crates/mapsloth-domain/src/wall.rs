//! Walls: polylines that block movement, sight, light and sound in a VTT.

use crate::{
    geometry::Point,
    id::{LevelId, WallId},
    opaque::Opaque,
    scene::ContentHash,
};

/// How much a wall blocks one sense.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Block {
    /// Doesn't block.
    None,
    /// Blocks partially (e.g. terrain walls: one is fine, two block).
    Limited,
    /// Blocks completely.
    #[default]
    Full,
}

/// What a wall blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Blocking {
    /// Movement of tokens.
    pub movement: Block,
    /// Vision.
    pub sight: Block,
    /// Light.
    pub light: Block,
    /// Sound.
    pub sound: Block,
}

impl Blocking {
    /// Blocks everything (a normal wall).
    pub const WALL: Self = Self::all(Block::Full);
    /// Blocks movement; sight and light only partially (low walls, hedges).
    pub const TERRAIN: Self = Self {
        movement: Block::Full,
        sight: Block::Limited,
        light: Block::Limited,
        sound: Block::Limited,
    };
    /// Blocks movement only (glass walls, force fields).
    pub const INVISIBLE: Self = Self {
        movement: Block::Full,
        sight: Block::None,
        light: Block::None,
        sound: Block::None,
    };
    /// Blocks sight, light and sound, but not movement (illusory walls).
    pub const ETHEREAL: Self = Self {
        movement: Block::None,
        sight: Block::Full,
        light: Block::Full,
        sound: Block::Full,
    };

    /// The same level for every sense.
    pub const fn all(level: Block) -> Self {
        Self {
            movement: level,
            sight: level,
            light: level,
            sound: level,
        }
    }
}

/// A wall: a polyline through `points`, each segment blocking as `blocks`.
#[derive(Debug, Clone, PartialEq)]
pub struct Wall {
    /// Stable id.
    pub id: WallId,
    /// Vertices in grid units; at least two.
    pub points: Vec<Point>,
    /// What it blocks.
    pub blocks: Blocking,
    /// Levels it is on (empty = every level).
    pub levels: Vec<LevelId>,
    /// The wall texture it is drawn with (ADR-0042); `None`: invisible.
    pub style: Option<ContentHash>,
    /// How thick it is drawn, in grid units (ADR-0048); `None`: as thick as
    /// its texture is high.
    pub thickness: Option<f64>,
    /// Whether its art casts a soft shadow on what lies under it
    /// (ADR-0133).
    pub shadow: bool,
    /// Blocks only what comes from one side (ADR-0083); `None`: both.
    pub one_way: Option<OneWay>,
    /// Sight and light pass it depending on how close they come from
    /// (ADR-0083); `None`: never.
    pub proximity: Option<Proximity>,
    /// File content not modeled by the domain (e.g. `height`).
    pub opaque: Opaque,
}

/// The side a one-way wall blocks (ADR-0083): left or right as seen on
/// the map, walking along the wall from its first point to its last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OneWay {
    /// Blocks what comes from its left.
    Left,
    /// Blocks what comes from its right.
    Right,
}

impl OneWay {
    /// The other side.
    pub fn flipped(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    /// Whether `p` is on the side the wall blocks from, for segment `a`–`b`
    /// (`false` on the line itself).
    pub fn blocks_from(self, a: Point, b: Point, p: Point) -> bool {
        // y points down: negative = left as seen on the map.
        let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        match self {
            Self::Left => cross < 0.0,
            Self::Right => cross > 0.0,
        }
    }
}

/// When sight and light pass a wall (ADR-0083), as Foundry's proximity
/// walls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Proximity {
    /// Up close or from afar.
    pub mode: ProximityMode,
    /// The distance, in grid units.
    pub distance: f64,
}

/// Which sources pass a proximity wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProximityMode {
    /// Sources closer than the distance see through it (a window, an
    /// arrow slit).
    Near,
    /// Sources farther than the distance see through it: it blocks only
    /// up close.
    Far,
}

impl Proximity {
    /// Whether a source at `distance` from the wall passes it.
    pub fn passes(self, distance: f64) -> bool {
        match self.mode {
            ProximityMode::Near => distance < self.distance,
            ProximityMode::Far => distance > self.distance,
        }
    }
}

impl Wall {
    /// Sets the side it lets sight and light through, replacing one from
    /// the file MapSloth doesn't know (ADR-0089).
    pub fn set_one_way(&mut self, one_way: Option<OneWay>) {
        self.one_way = one_way;
        self.opaque.forget(Self::ONE_WAY);
    }

    /// Sets how it reacts to nearby tokens, replacing a setting from the
    /// file MapSloth doesn't know (ADR-0089).
    pub fn set_proximity(&mut self, proximity: Option<Proximity>) {
        self.proximity = proximity;
        self.opaque.forget(Self::PROXIMITY);
    }

    /// The field name of [`Wall::one_way`] in [`Opaque::unknown`].
    pub const ONE_WAY: &'static str = "one_way";
    /// The field name of [`Wall::proximity`] in [`Opaque::unknown`].
    pub const PROXIMITY: &'static str = "proximity";

    /// The segments as point pairs.
    pub fn segments(&self) -> impl Iterator<Item = (Point, Point)> + '_ {
        self.points.windows(2).map(|w| (w[0], w[1]))
    }
}

/// The point of segment `a`–`b` closest to `p`, and its distance to `p`.
pub fn closest_on_segment(p: Point, a: Point, b: Point) -> (Point, f64) {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
    };
    let q = Point::new(a.x + t * dx, a.y + t * dy);
    (q, q.distance(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closest_point_is_clamped_to_the_segment() {
        let (a, b) = (Point::new(0.0, 0.0), Point::new(4.0, 0.0));
        assert_eq!(
            closest_on_segment(Point::new(1.0, 2.0), a, b),
            (Point::new(1.0, 0.0), 2.0)
        );
        assert_eq!(closest_on_segment(Point::new(6.0, 0.0), a, b).0, b);
    }

    #[test]
    fn segments_pair_neighbors() {
        let wall = Wall {
            id: WallId(1),
            points: vec![
                Point::new(0.0, 0.0),
                Point::new(1.0, 0.0),
                Point::new(1.0, 1.0),
            ],
            blocks: Blocking::WALL,
            levels: Vec::new(),
            style: None,
            thickness: None,
            shadow: false,
            one_way: None,
            proximity: None,
            opaque: Opaque::default(),
        };
        assert_eq!(wall.segments().count(), 2);
    }
}
