//! Example mod: a command that splits the map into rooms with doors.

wit_bindgen::generate!({
    path: "../../crates/mapsloth-mods/wit",
    inline: "
        package example:dungeon-rooms;
        world dungeon-rooms {
            import mapsloth:mods/map-read@1.0.0;
            import mapsloth:mods/map-edit@1.0.0;
            export mapsloth:mods/commands@1.0.0;
        }
    ",
    generate_all,
});

use exports::mapsloth::mods::commands::{Command, Guest};
use mapsloth::mods::{
    map_edit, map_read,
    types::{Blocking, DoorKind, NewDoor, NewWall, Point, Stops},
};

struct DungeonRooms;

export!(DungeonRooms);

impl Guest for DungeonRooms {
    fn list_commands() -> Vec<Command> {
        vec![Command {
            id: "make-rooms".into(),
            title: "Make dungeon rooms".into(),
        }]
    }

    fn run(_command: String) -> Result<String, String> {
        let size = map_read::info().size;
        let (width, height) = (size.x as u32, size.y as u32);
        if width.min(height) < 2 * SMALLEST {
            return Err(format!("The map is too small: {width} × {height}"));
        }
        // Mods have no clock: the walls already there make the difference,
        // so running it again after an undo gives the same rooms.
        let seed = map_read::walls().len() as u64;
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15 ^ (seed + 1));
        let all = Room {
            x: 0,
            y: 0,
            width,
            height,
        };
        wall(&[(0, 0), (width, 0), (width, height), (0, height), (0, 0)])?;
        let rooms = split(all, &mut dice)?;
        Ok(format!("Made {rooms} rooms"))
    }
}

/// The shortest side of a room, in cells.
const SMALLEST: u32 = 4;

struct Room {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

/// Splits `room` with walls until its parts are small; returns how many.
fn split(room: Room, dice: &mut Dice) -> Result<u32, String> {
    let across = room.width >= room.height;
    let long = if across { room.width } else { room.height };
    if long < 2 * SMALLEST {
        return Ok(1);
    }
    let cut = SMALLEST + dice.below(long - 2 * SMALLEST + 1);
    let (first, second, from, to) = if across {
        let x = room.x + cut;
        (
            Room { width: cut, ..room },
            Room {
                x,
                width: room.width - cut,
                ..room
            },
            (x, room.y),
            (x, room.y + room.height),
        )
    } else {
        let y = room.y + cut;
        (
            Room {
                height: cut,
                ..room
            },
            Room {
                y,
                height: room.height - cut,
                ..room
            },
            (room.x, y),
            (room.x + room.width, y),
        )
    };
    let id = wall(&[from, to])?;
    let short = if across { room.height } else { room.width };
    let along = f64::from(dice.below(short)) + 0.5;
    let at = if across {
        Point {
            x: f64::from(from.0),
            y: f64::from(from.1) + along,
        }
    } else {
        Point {
            x: f64::from(from.0) + along,
            y: f64::from(from.1),
        }
    };
    map_edit::add_door(&NewDoor {
        wall: id,
        at,
        width: 1.0,
        kind: DoorKind::Door,
    })?;
    Ok(split(first, dice)? + split(second, dice)?)
}

fn wall(points: &[(u32, u32)]) -> Result<String, String> {
    let point = |&(x, y): &(u32, u32)| Point {
        x: f64::from(x),
        y: f64::from(y),
    };
    map_edit::add_wall(&NewWall {
        points: points.iter().map(point).collect(),
        blocks: Blocking {
            movement: Stops::Everything,
            sight: Stops::Everything,
            light: Stops::Everything,
            sound: Stops::Everything,
        },
        texture: None,
        thickness: None,
        shadow: false,
    })
}

/// Repeatable random numbers (xorshift).
struct Dice(u64);

impl Dice {
    fn below(&mut self, end: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 32) % u64::from(end)) as u32
    }
}
