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
    /// File content not modeled by the domain (e.g. `oneWay`, `height`).
    pub opaque: Opaque,
}

impl Wall {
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
    (q, (q.x - p.x).hypot(q.y - p.y))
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
            opaque: Opaque::default(),
        };
        assert_eq!(wall.segments().count(), 2);
    }
}
