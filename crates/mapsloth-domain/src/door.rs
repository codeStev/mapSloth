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
    /// The sound it makes opening and closing in VTTs that play one
    /// (ADR-0081); `None`: the VTT's default.
    pub sound: Option<DoorSound>,
    /// File content not modeled by the domain (lock, other sounds, …).
    pub opaque: Opaque,
}

/// A door's sound (ADR-0081): named presets, as Foundry VTT has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DoorSound {
    /// Futuristic, fast.
    FuturisticFast,
    /// Futuristic, hydraulic.
    FuturisticHydraulic,
    /// Futuristic, forcefield.
    FuturisticForcefield,
    /// Industrial.
    Industrial,
    /// Industrial, creaky.
    IndustrialCreaky,
    /// Jail.
    Jail,
    /// Jail, creaky.
    JailCreaky,
    /// Jail, heavy.
    JailHeavy,
    /// Magical door.
    MagicDoor,
    /// Magical wall.
    MagicWall,
    /// Metal.
    Metal,
    /// Sliding, metal (light).
    SlidingMetal,
    /// Sliding, metal (heavy).
    SlidingMetalHeavy,
    /// Sliding, modern.
    SlidingModern,
    /// Sliding, wood.
    SlidingWood,
    /// Stone.
    StoneBasic,
    /// Stone, rocky.
    StoneRocky,
    /// Stone, sandy.
    StoneSandy,
    /// Wood.
    WoodBasic,
    /// Wood, creaky.
    WoodCreaky,
    /// Wood, heavy.
    WoodHeavy,
}

impl DoorSound {
    /// Every sound, as listed for picking.
    pub const ALL: [Self; 21] = [
        Self::WoodBasic,
        Self::WoodCreaky,
        Self::WoodHeavy,
        Self::StoneBasic,
        Self::StoneRocky,
        Self::StoneSandy,
        Self::Metal,
        Self::Industrial,
        Self::IndustrialCreaky,
        Self::Jail,
        Self::JailCreaky,
        Self::JailHeavy,
        Self::SlidingWood,
        Self::SlidingMetal,
        Self::SlidingMetalHeavy,
        Self::SlidingModern,
        Self::MagicDoor,
        Self::MagicWall,
        Self::FuturisticFast,
        Self::FuturisticHydraulic,
        Self::FuturisticForcefield,
    ];

    /// Its name in the map format (Foundry's key).
    pub fn key(self) -> &'static str {
        match self {
            Self::FuturisticFast => "futuristicFast",
            Self::FuturisticHydraulic => "futuristicHydraulic",
            Self::FuturisticForcefield => "futuristicForcefield",
            Self::Industrial => "industrial",
            Self::IndustrialCreaky => "industrialCreaky",
            Self::Jail => "jail",
            Self::JailCreaky => "jailCreaky",
            Self::JailHeavy => "jailHeavy",
            Self::MagicDoor => "magicDoor",
            Self::MagicWall => "magicWall",
            Self::Metal => "metal",
            Self::SlidingMetal => "slidingMetal",
            Self::SlidingMetalHeavy => "slidingMetalHeavy",
            Self::SlidingModern => "slidingModern",
            Self::SlidingWood => "slidingWood",
            Self::StoneBasic => "stoneBasic",
            Self::StoneRocky => "stoneRocky",
            Self::StoneSandy => "stoneSandy",
            Self::WoodBasic => "woodBasic",
            Self::WoodCreaky => "woodCreaky",
            Self::WoodHeavy => "woodHeavy",
        }
    }

    /// Its name as shown.
    pub fn label(self) -> &'static str {
        match self {
            Self::FuturisticFast => "Futuristic, fast",
            Self::FuturisticHydraulic => "Futuristic, hydraulic",
            Self::FuturisticForcefield => "Futuristic, forcefield",
            Self::Industrial => "Industrial",
            Self::IndustrialCreaky => "Industrial, creaky",
            Self::Jail => "Jail",
            Self::JailCreaky => "Jail, creaky",
            Self::JailHeavy => "Jail, heavy",
            Self::MagicDoor => "Magical door",
            Self::MagicWall => "Magical wall",
            Self::Metal => "Metal",
            Self::SlidingMetal => "Sliding, metal (light)",
            Self::SlidingMetalHeavy => "Sliding, metal (heavy)",
            Self::SlidingModern => "Sliding, modern",
            Self::SlidingWood => "Sliding, wood",
            Self::StoneBasic => "Stone",
            Self::StoneRocky => "Stone, rocky",
            Self::StoneSandy => "Stone, sandy",
            Self::WoodBasic => "Wood",
            Self::WoodCreaky => "Wood, creaky",
            Self::WoodHeavy => "Wood, heavy",
        }
    }

    /// The sound named `key` in the map format.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }
}

impl Door {
    /// Sets its sound, replacing one from the file MapSloth doesn't know
    /// (ADR-0089).
    pub fn set_sound(&mut self, sound: Option<DoorSound>) {
        self.sound = sound;
        self.opaque.forget(Self::SOUND);
    }

    /// The field name of [`Door::sound`] in [`Opaque::unknown`].
    pub const SOUND: &'static str = "sound";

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
            shadow: false,
            one_way: None,
            proximity: None,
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
            sound: None,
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
