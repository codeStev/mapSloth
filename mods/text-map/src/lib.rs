//! Example mod: maps as text. `#` is rock, `+` a door in a passage,
//! everything else is floor.

wit_bindgen::generate!({
    path: "../../crates/mapsloth-mods/wit",
    inline: "
        package example:text-map;
        world text-map {
            import mapsloth:mods/log@1.0.0;
            import mapsloth:mods/map-read@1.0.0;
            import mapsloth:mods/map-edit@1.0.0;
            export mapsloth:mods/importers@1.0.0;
            export mapsloth:mods/exporters@1.0.0;
        }
    ",
    generate_all,
});

use exports::mapsloth::mods::{
    exporters::{self, File, Picture},
    importers,
};
use mapsloth::mods::{
    log, map_edit, map_read,
    types::{Blocking, DoorKind, NewDoor, NewWall, Point, Stops},
};

struct TextMap;

export!(TextMap);

impl importers::Guest for TextMap {
    fn list_formats() -> Vec<importers::Format> {
        vec![importers::Format {
            id: "text".into(),
            name: "Text map".into(),
            extension: "txt".into(),
        }]
    }

    fn import(_format: String, name: String, bytes: Vec<u8>) -> Result<Vec<String>, String> {
        let text = String::from_utf8(bytes).map_err(|_| "it isn't UTF-8 text")?;
        let rows: Vec<Vec<char>> = text
            .lines()
            .map(|l| l.trim_end().chars().collect())
            .collect();
        let (width, height) = (rows.iter().map(Vec::len).max().unwrap_or(0), rows.len());
        if width == 0 {
            return Err("there is nothing in it".into());
        }
        map_edit::resize(point(width, height))?;
        let at = |x: usize, y: usize| rows.get(y).and_then(|r| r.get(x)).copied().unwrap_or('#');
        let rock = |x: usize, y: usize| at(x, y) == '#';
        // Walls along the edges between rock and floor, as long as they go.
        let mut walls = 0;
        for y in 1..height {
            for (from, to) in runs(width, |x| rock(x, y - 1) != rock(x, y)) {
                wall(point(from, y), point(to, y))?;
                walls += 1;
            }
        }
        for x in 1..width {
            for (from, to) in runs(height, |y| rock(x - 1, y) != rock(x, y)) {
                wall(point(x, from), point(x, to))?;
                walls += 1;
            }
        }
        for y in 0..height {
            for x in 0..width {
                if at(x, y) == '+' {
                    // Across the passage: between the rock on its sides.
                    let (px, py) = (x as f64, y as f64);
                    let sideways = x > 0 && rock(x - 1, y) && rock(x + 1, y);
                    let (a, b) = if sideways {
                        ((px, py + 0.5), (px + 1.0, py + 0.5))
                    } else {
                        ((px + 0.5, py), (px + 0.5, py + 1.0))
                    };
                    let id = wall(Point { x: a.0, y: a.1 }, Point { x: b.0, y: b.1 })?;
                    map_edit::add_door(&NewDoor {
                        wall: id,
                        at: Point {
                            x: px + 0.5,
                            y: py + 0.5,
                        },
                        width: 1.0,
                        kind: DoorKind::Door,
                    })?;
                }
            }
        }
        log::write(&format!("Read {name}: {width} × {height}, {walls} walls"));
        Ok(Vec::new())
    }
}

/// The stretches `from..to` of `0..end` where `on` holds.
fn runs(end: usize, on: impl Fn(usize) -> bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = None;
    for i in 0..=end {
        match (from, i < end && on(i)) {
            (None, true) => from = Some(i),
            (Some(start), false) => {
                out.push((start, i));
                from = None;
            }
            _ => {}
        }
    }
    out
}

fn point(x: usize, y: usize) -> Point {
    Point {
        x: x as f64,
        y: y as f64,
    }
}

fn wall(from: Point, to: Point) -> Result<String, String> {
    map_edit::add_wall(&NewWall {
        points: vec![from, to],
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

impl exporters::Guest for TextMap {
    fn list_formats() -> Vec<exporters::Format> {
        vec![exporters::Format {
            id: "text".into(),
            name: "Text map".into(),
            extension: "txt".into(),
            also_writes: Vec::new(),
        }]
    }

    /// Cells that can be reached from the map's edge without crossing a
    /// wall are rock, doors are `+`, all others floor.
    fn export(_: String, _: String, _: Vec<Picture>) -> Result<Vec<File>, String> {
        let size = map_read::info().size;
        let (width, height) = (size.x as usize, size.y as usize);
        let segments: Vec<(Point, Point)> = map_read::walls()
            .iter()
            .flat_map(|w| {
                w.wall
                    .points
                    .windows(2)
                    .map(|p| (p[0], p[1]))
                    .collect::<Vec<_>>()
            })
            .collect();
        let blocked = |a: (usize, usize), b: (usize, usize)| {
            let middle = |c: (usize, usize)| Point {
                x: c.0 as f64 + 0.5,
                y: c.1 as f64 + 0.5,
            };
            segments
                .iter()
                .any(|s| cross(middle(a), middle(b), s.0, s.1))
        };
        let mut rock = vec![vec![false; width]; height];
        let mut next: Vec<(usize, usize)> = (0..width)
            .flat_map(|x| [(x, 0), (x, height - 1)])
            .chain((0..height).flat_map(|y| [(0, y), (width - 1, y)]))
            .collect();
        while let Some((x, y)) = next.pop() {
            if rock[y][x] {
                continue;
            }
            rock[y][x] = true;
            let beside = [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ];
            let open = |c: &(usize, usize)| c.0 < width && c.1 < height && !blocked((x, y), *c);
            next.extend(beside.into_iter().filter(open));
        }
        let mut rows: Vec<Vec<char>> = rock
            .iter()
            .map(|r| r.iter().map(|&rock| if rock { '#' } else { '.' }).collect())
            .collect();
        for door in map_read::doors() {
            let (x, y) = (
                ((door.start.x + door.end.x) / 2.0) as usize,
                ((door.start.y + door.end.y) / 2.0) as usize,
            );
            if let Some(cell) = rows.get_mut(y).and_then(|r| r.get_mut(x)) {
                *cell = '+';
            }
        }
        let text: String = rows
            .into_iter()
            .map(|r| r.into_iter().chain(['\n']).collect::<String>())
            .collect();
        Ok(vec![File {
            suffix: String::new(),
            bytes: text.into_bytes(),
        }])
    }
}

/// Whether the lines a–b and c–d cross.
fn cross(a: Point, b: Point, c: Point, d: Point) -> bool {
    let side = |p: Point, q: Point, r: Point| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    side(a, b, c) * side(a, b, d) <= 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}
