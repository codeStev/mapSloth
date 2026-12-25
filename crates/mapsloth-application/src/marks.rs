//! The editor's marks for walls, doors and windows (ADR-0072): one colour
//! per wall type and door kind, the same in every theme (the map doesn't
//! follow the theme, ADR-0063), and the legend listing what the current
//! level has. The renderer draws with these colours; the UI's legend shows
//! them.

use mapsloth_domain::{
    color::Color,
    door::{DoorKind, DoorState},
    scene::Scene,
    wall::Blocking,
};

/// Wall types with a colour of their own, in legend order.
const WALLS: [(Blocking, &str, Color); 4] = [
    (Blocking::WALL, "Wall", rgb(0xee, 0xf0, 0xf3)),
    (Blocking::TERRAIN, "Terrain wall", rgb(0x7b, 0xd9, 0x6b)),
    (Blocking::INVISIBLE, "Invisible wall", rgb(0x5a, 0xa9, 0xff)),
    (Blocking::ETHEREAL, "Ethereal wall", rgb(0xb9, 0x8c, 0xff)),
];
/// Walls that block in any other way.
const OTHER_WALL: (&str, Color) = ("Other blocking", rgb(0xff, 0x9e, 0x57));

/// Door kinds, in legend order.
const DOORS: [(DoorKind, &str, Color); 5] = [
    (DoorKind::Door, "Door", rgb(0xc9, 0x8a, 0x4b)),
    (DoorKind::Secret, "Secret door", rgb(0xff, 0x6f, 0xb5)),
    (DoorKind::Window, "Window", rgb(0x4f, 0xe0, 0xd0)),
    (DoorKind::Portcullis, "Portcullis", rgb(0xa7, 0xb0, 0xba)),
    (DoorKind::Gate, "Gate", rgb(0xe8, 0xe0, 0x6a)),
];

/// The dark casing under every mark, so marks stay visible on light and
/// dark floors (the canvas token `canvas-casing`).
pub const CASING: Color = Color {
    r: 0x0b,
    g: 0x0d,
    b: 0x0f,
    a: 0xa6,
};

/// How opaque an open or broken door's mark is.
pub const OPEN_ALPHA: f64 = 0.45;

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::rgb(r, g, b)
}

/// The colour of a wall that blocks as `blocks` says.
pub fn wall(blocks: Blocking) -> Color {
    WALLS
        .iter()
        .find(|w| w.0 == blocks)
        .map_or(OTHER_WALL.1, |w| w.2)
}

/// The colour of a door of `kind`.
pub fn door(kind: DoorKind) -> Color {
    DOORS
        .iter()
        .find(|d| d.0 == kind)
        .map_or(DOORS[0].2, |d| d.2)
}

/// `color` tinted red (a locked or jammed door).
pub fn locked(color: Color) -> Color {
    let mix = |c: u8, red: f64| (f64::from(c) * 0.45 + red * 0.55).round() as u8;
    Color {
        r: mix(color.r, 255.0),
        g: mix(color.g, 70.0),
        b: mix(color.b, 60.0),
        a: color.a,
    }
}

/// What a legend entry's swatch looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swatch {
    /// A thin line (a wall).
    Line,
    /// A thick bar (a door or window).
    Bar,
}

/// One entry of the legend.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// What it stands for.
    pub label: String,
    /// The mark's colour.
    pub color: Color,
    /// Its swatch.
    pub swatch: Swatch,
    /// Drawn faded (open or broken).
    pub faded: bool,
}

/// A section of the legend: its heading and entries.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// The heading.
    pub heading: &'static str,
    /// The entries, in a fixed order.
    pub entries: Vec<Entry>,
}

/// The legend for the current level: only the wall types, door kinds and
/// door states it has; empty if it has no walls.
pub fn legend(scene: &Scene) -> Vec<Section> {
    let walls: Vec<Blocking> = scene.level_walls().map(|w| w.blocks).collect();
    let doors: Vec<(DoorKind, DoorState)> =
        scene.level_doors().map(|d| (d.kind, d.state)).collect();
    let mut out = Vec::new();
    let mut entries: Vec<Entry> = WALLS
        .iter()
        .filter(|w| walls.contains(&w.0))
        .map(|w| entry(w.1, w.2, Swatch::Line, false))
        .collect();
    if walls.iter().any(|b| !WALLS.iter().any(|w| w.0 == *b)) {
        entries.push(entry(OTHER_WALL.0, OTHER_WALL.1, Swatch::Line, false));
    }
    if !entries.is_empty() {
        out.push(Section {
            heading: "Walls",
            entries,
        });
    }
    let entries: Vec<Entry> = DOORS
        .iter()
        .filter(|d| doors.iter().any(|(k, _)| *k == d.0))
        .map(|d| entry(d.1, d.2, Swatch::Bar, false))
        .collect();
    if !entries.is_empty() {
        out.push(Section {
            heading: "Doors and windows",
            entries,
        });
    }
    // States, shown on a door's colour (the first kind the level has).
    let sample = doors.first().map_or(DOORS[0].2, |(k, _)| door(*k));
    let mut states = Vec::new();
    if doors.iter().any(|(_, s)| s.is_open()) {
        states.push(entry("Open or broken", sample, Swatch::Bar, true));
    }
    if doors
        .iter()
        .any(|(_, s)| matches!(s, DoorState::Locked | DoorState::Jammed))
    {
        states.push(entry(
            "Locked or jammed",
            locked(sample),
            Swatch::Bar,
            false,
        ));
    }
    if !states.is_empty() {
        out.push(Section {
            heading: "States",
            entries: states,
        });
    }
    out
}

fn entry(label: &str, color: Color, swatch: Swatch, faded: bool) -> Entry {
    Entry {
        label: label.into(),
        color,
        swatch,
        faded,
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{
        door::Door,
        geometry::Point,
        id::{DoorId, WallId},
        opaque::Opaque,
        wall::{Block, Wall},
    };

    use super::*;
    use crate::{document::new_scene, ports::SequentialIdGenerator};

    #[test]
    fn every_wall_type_and_door_kind_has_its_own_colour() {
        let mut colours: Vec<Color> = WALLS.iter().map(|w| w.2).collect();
        colours.push(OTHER_WALL.1);
        colours.extend(DOORS.iter().map(|d| d.2));
        for (i, a) in colours.iter().enumerate() {
            for b in &colours[i + 1..] {
                assert_ne!(a, b);
            }
        }
        let custom = Blocking {
            sight: Block::None,
            ..Blocking::WALL
        };
        assert_eq!(wall(custom), OTHER_WALL.1);
    }

    #[test]
    fn the_legend_lists_only_what_the_level_has() {
        let mut scene = new_scene(&mut SequentialIdGenerator::default());
        assert!(legend(&scene).is_empty());
        for (id, blocks) in [(1, Blocking::WALL), (2, Blocking::INVISIBLE)] {
            scene.walls.push(Wall {
                id: WallId(id),
                points: vec![Point::new(0.0, 0.0), Point::new(4.0, 0.0)],
                blocks,
                style: None,
                thickness: None,
                shadow: false,
                levels: Vec::new(),
                one_way: None,
                proximity: None,
                opaque: Opaque::default(),
            });
        }
        scene.doors.push(Door {
            id: DoorId(3),
            wall: WallId(1),
            segment: 0,
            span: (0.25, 0.5),
            kind: DoorKind::Window,
            state: DoorState::Broken,
            art: None,
            animation: Default::default(),
            sound: None,
            opaque: Opaque::default(),
        });
        let sections = legend(&scene);
        let shown: Vec<(&str, Vec<&str>)> = sections
            .iter()
            .map(|s| {
                (
                    s.heading,
                    s.entries.iter().map(|e| e.label.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("Walls", vec!["Wall", "Invisible wall"]),
                ("Doors and windows", vec!["Window"]),
                ("States", vec!["Open or broken"]),
            ]
        );
        assert!(sections[2].entries[0].faded);
        assert_eq!(sections[2].entries[0].color, door(DoorKind::Window));
    }
}
