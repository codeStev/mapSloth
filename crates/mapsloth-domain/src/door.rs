//! Doors, windows and secret doors: spans on a wall segment that block
//! depending on their state. Spans are fractions along the segment, so a
//! door stays in place when the wall is edited.

use crate::{
    geometry::Point,
    id::{DoorId, WallId},
    opaque::Opaque,
    scene::ContentHash,
    wall::Wall,
};

/// What kind of opening it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DoorKind {
    /// A normal door.
    #[default]
    Door,
    /// A secret door (hidden from players in a VTT).
    Secret,
    /// A window: blocks movement, lets sight and light through.
    Window,
    /// A portcullis.
    Portcullis,
    /// A gate.
    Gate,
}

/// Whether it's open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DoorState {
    /// Closed.
    #[default]
    Closed,
    /// Open.
    Open,
    /// Closed and locked.
    Locked,
    /// Stuck.
    Jammed,
    /// Broken (ADR-0070): an opening for good, until it is repaired; a
    /// broken window still keeps tokens out.
    Broken,
}

impl DoorState {
    /// Open becomes closed; a broken door stays broken; everything else
    /// opens.
    pub fn toggled(self) -> Self {
        match self {
            Self::Open => Self::Closed,
            Self::Broken => Self::Broken,
            _ => Self::Open,
        }
    }

    /// Whether sight and light pass (open or broken).
    pub fn is_open(self) -> bool {
        matches!(self, Self::Open | Self::Broken)
    }
}

/// How a door with an image opens in a VTT that animates doors (Foundry's
/// door animation types, ADR-0066).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpenStyle {
    /// Turns on its hinge.
    #[default]
    Swing,
    /// Slides along the wall.
    Slide,
    /// Rises out of the way.
    Ascend,
    /// Sinks out of the way.
    Descend,
    /// Turns around its middle.
    Swivel,
}

/// The end of a door its hinge is at (or a sliding door slides to).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hinge {
    /// The door's start (its lower fraction along the segment).
    #[default]
    Start,
    /// The door's end.
    End,
}

/// The side of the wall a door swings to, looking from the door's start to
/// its end on the map (y down).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SwingSide {
    /// To the right (clockwise around a hinge at the start).
    #[default]
    Right,
    /// To the left.
    Left,
}

/// How a door's image moves when it opens (ADR-0066, ADR-0069).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DoorAnimation {
    /// The movement.
    pub style: OpenStyle,
    /// Two leaves: the image in each half of the door, each opening.
    pub double: bool,
    /// Where a single door's hinge is (a sliding door slides to it).
    pub hinge: Hinge,
    /// Where a swinging door swings to.
    pub side: SwingSide,
}

/// A door in a wall segment.
#[derive(Debug, Clone, PartialEq)]
pub struct Door {
    /// Stable id.
    pub id: DoorId,
    /// The wall it sits in.
    pub wall: WallId,
    /// Index of the wall segment (its first vertex).
    pub segment: usize,
    /// Start and end as fractions (0..=1) along the segment.
    pub span: (f64, f64),
    /// Door, window, …
    pub kind: DoorKind,
    /// Open, closed, …
    pub state: DoorState,
    /// How it looks closed, drawn in the wall's gap (ADR-0066).
    pub art: Option<ContentHash>,
    /// How the image opens in VTTs that animate doors.
    pub animation: DoorAnimation,
    /// File content not modeled by the domain (lock, sounds, …).
    pub opaque: Opaque,
}

impl Door {
    /// The door's end points on `wall` (`None` if the segment is gone).
    pub fn endpoints(&self, wall: &Wall) -> Option<(Point, Point)> {
        let a = *wall.points.get(self.segment)?;
        let b = *wall.points.get(self.segment + 1)?;
        let at = |t: f64| Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        Some((at(self.span.0), at(self.span.1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wall::Blocking;

    #[test]
    fn endpoints_follow_the_segment() {
        let wall = Wall {
            id: WallId(1),
            points: vec![
                Point::new(0.0, 0.0),
                Point::new(4.0, 0.0),
                Point::new(4.0, 4.0),
            ],
            blocks: Blocking::WALL,
            levels: Vec::new(),
            style: None,
            thickness: None,
            opaque: Opaque::default(),
        };
        let door = Door {
            id: DoorId(1),
            wall: WallId(1),
            segment: 1,
            span: (0.25, 0.5),
            kind: DoorKind::Door,
            state: DoorState::Closed,
            art: None,
            animation: Default::default(),
            opaque: Opaque::default(),
        };
        assert_eq!(
            door.endpoints(&wall),
            Some((Point::new(4.0, 1.0), Point::new(4.0, 2.0)))
        );
        assert_eq!(DoorState::Locked.toggled(), DoorState::Open);
        assert_eq!(DoorState::Open.toggled(), DoorState::Closed);
    }
}
