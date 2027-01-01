//! Example mod: a command that makes a pond, with a shore painted on the
//! ground and a portal to its island. Shows what version 1.1 of the
//! interface brought.

wit_bindgen::generate!({
    path: "../../crates/mapsloth-mods/wit",
    inline: "
        package example:landscape;
        world landscape {
            import mapsloth:mods/map-read@1.1.0;
            import mapsloth:mods/map-edit@1.1.0;
            export mapsloth:mods/commands@1.1.0;
        }
    ",
    generate_all,
});

use std::f64::consts::TAU;

use exports::mapsloth::mods::commands::{Command, Guest};
use mapsloth::mods::{
    map_edit, map_read,
    types::{
        Color, GroundArea, GroundStroke, LiquidKind, NewLiquid, NewPortal, Paint, Point,
        PortalArea, PortalTarget, PortalTrigger,
    },
};

struct Landscape;

export!(Landscape);

const GRASS: Color = color(96, 122, 66);
const MUD: Color = color(112, 88, 60);

const fn color(r: u8, g: u8, b: u8) -> Color {
    Color { r, g, b, a: 255 }
}

/// A wavy ring around `middle`, `radius` cells wide on average.
fn blob(middle: Point, radius: f64) -> Vec<Point> {
    (0..48)
        .map(|i| {
            let turn = TAU * f64::from(i) / 48.0;
            let r = radius * (1.0 + 0.08 * (3.0 * turn).sin() + 0.05 * (5.0 * turn).cos());
            Point {
                x: middle.x + r * turn.cos(),
                y: middle.y + r * turn.sin(),
            }
        })
        .collect()
}

/// One cell of the map, for a portal.
fn cell(x: f64, y: f64) -> PortalArea {
    PortalArea {
        at: Point {
            x: x.floor(),
            y: y.floor(),
        },
        size: Point { x: 1.0, y: 1.0 },
        level: None,
        image: None,
        facing: 0.0,
    }
}

fn pond() -> Result<String, String> {
    let size = map_read::info().size;
    let middle = Point {
        x: size.x / 2.0,
        y: size.y / 2.0,
    };
    let radius = (size.x.min(size.y) * 0.3).min(8.0);
    if radius < 2.5 {
        return Err("The map is too small for a pond".into());
    }
    let corner = |x, y| Point { x, y };
    map_edit::cover_ground(&GroundArea {
        outline: vec![
            corner(0.0, 0.0),
            corner(size.x, 0.0),
            corner(size.x, size.y),
            corner(0.0, size.y),
        ],
        edge: 0.0,
        cover: 1.0,
        paint: Some(Paint::Color(GRASS)),
    })?;
    map_edit::cover_ground(&GroundArea {
        outline: blob(middle, radius + 0.7),
        edge: 1.0,
        cover: 0.9,
        paint: Some(Paint::Color(MUD)),
    })?;
    // A trail from the map's left edge to the shore.
    map_edit::paint_ground(&GroundStroke {
        points: vec![corner(0.0, middle.y), corner(middle.x - radius, middle.y)],
        radius: 0.6,
        softness: 0.6,
        cover: 0.8,
        paint: Some(Paint::Color(MUD)),
    })?;
    map_edit::add_liquid(&NewLiquid {
        kind: LiquidKind::Water,
        outline: blob(middle, radius),
        islands: vec![blob(middle, radius * 0.4)],
        depth: None,
        layer: None,
    })?;
    map_edit::add_portal(&NewPortal {
        name: "Ferry".into(),
        start: cell(middle.x - radius - 1.5, middle.y),
        target: PortalTarget::Area(cell(middle.x, middle.y)),
        both_ways: true,
        trigger: PortalTrigger::Use,
    })?;
    Ok("Made a pond".into())
}

impl Guest for Landscape {
    fn list_commands() -> Vec<Command> {
        vec![Command {
            id: "pond".into(),
            title: "Make a pond".into(),
        }]
    }

    fn run(_: String) -> Result<String, String> {
        pond()
    }
}
