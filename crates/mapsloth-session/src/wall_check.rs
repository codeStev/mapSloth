//! The Wall check: walls lying on other walls and doors narrower than a
//! cell on the current level, marked on the map; *Next* goes round them,
//! *Fix* removes the redundant wall pieces.

use std::cell::RefCell;

use mapsloth_application::{
    camera::Camera,
    wall_check::{self, Overlap},
};
use mapsloth_domain::{geometry::Point, id::LevelId};

use crate::{Context, Session, unit_label};

/// A door narrower than a cell, with its width as the badge says it.
#[derive(Debug, Clone, PartialEq)]
pub struct NarrowDoor {
    /// Its ends, in grid units.
    pub from: Point,
    /// See `from`.
    pub to: Point,
    /// Its middle (where the badge goes).
    pub mid: Point,
    /// Its width in the grid's unit: "2.5 ft".
    pub label: String,
}

/// What the Wall check marks on the current level.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WallIssues {
    /// Overlapping wall pieces (ends in grid units).
    pub overlaps: Vec<(Point, Point)>,
    /// Doors narrower than a cell.
    pub narrow: Vec<NarrowDoor>,
    /// "3 overlapping walls (1 over doors) · 1 door narrower than a cell".
    pub summary: String,
    /// The issue *Next* went to last (its middle).
    pub current: Option<Point>,
}

/// Overlaps of the current level and the (generation, revision, level)
/// they were found for.
type Found = Option<((u64, u64, LevelId), Vec<Overlap>)>;

/// The Wall check's cache and the issue shown last.
#[derive(Default)]
pub(crate) struct WallCheck {
    found: RefCell<Found>,
    current: Option<Point>,
}

fn mid(a: Point, b: Point) -> Point {
    Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}

impl Session {
    /// Walls lying on other walls on the current level, found again only
    /// when the map changed.
    fn overlaps(&self) -> Vec<Overlap> {
        let key = (
            self.document.generation(),
            self.document.editor().revision(),
            self.document.scene().level.id,
        );
        let mut found = self.wall_check.found.borrow_mut();
        if found.as_ref().map(|(k, _)| *k) != Some(key) {
            *found = Some((key, wall_check::overlaps(self.document.scene())));
        }
        found.as_ref().map(|(_, o)| o.clone()).unwrap_or_default()
    }

    /// What the Wall check marks.
    pub fn wall_issues(&self) -> WallIssues {
        let found = self.overlaps();
        let scene = self.document.scene();
        let narrow = wall_check::narrow_doors(scene);
        let doors = found.iter().filter(|o| o.blocks_door).count();
        let mut parts = Vec::new();
        match (found.len(), doors) {
            (0, _) => {}
            (n, 0) => parts.push(format!("{n} overlapping walls")),
            (n, d) => parts.push(format!("{n} overlapping walls ({d} over doors)")),
        }
        match narrow.len() {
            0 => {}
            1 => parts.push("1 door narrower than a cell".into()),
            n => parts.push(format!("{n} doors narrower than a cell")),
        }
        let unit = unit_label(&scene.grid.unit);
        WallIssues {
            overlaps: found.iter().map(|o| (o.from, o.to)).collect(),
            narrow: narrow
                .iter()
                .map(|d| {
                    let length = (d.width * scene.grid.cell_size * 10.0).round() / 10.0;
                    NarrowDoor {
                        from: d.from,
                        to: d.to,
                        mid: mid(d.from, d.to),
                        label: format!("{length} {unit}"),
                    }
                })
                .collect(),
            summary: parts.join(" · "),
            current: self.wall_check.current,
        }
    }

    /// Centres the view on the next issue after the one shown last
    /// (overlaps first, then narrow doors), going round.
    pub(crate) fn next_wall_issue(&mut self) {
        let narrow = wall_check::narrow_doors(self.document.scene());
        let spots: Vec<(Point, String)> = self
            .overlaps()
            .iter()
            .map(|o| {
                let what = if o.blocks_door {
                    "Wall over a door"
                } else {
                    "Overlapping wall"
                };
                (mid(o.from, o.to), what.to_string())
            })
            .chain(
                narrow
                    .iter()
                    .map(|d| (mid(d.from, d.to), format!("Door {:.2} cells wide", d.width))),
            )
            .collect();
        if spots.is_empty() {
            self.set_status("No wall issues".into());
            return;
        }
        let index = self
            .wall_check
            .current
            .and_then(|p| spots.iter().position(|(q, _)| *q == p))
            .map_or(0, |i| (i + 1) % spots.len());
        let (at, what) = &spots[index];
        let zoom = self.camera.map_or(48.0, |c| c.zoom.max(48.0));
        self.camera = Some(Camera { center: *at, zoom });
        self.wall_check.current = Some(*at);
        let status = format!("Issue {} of {}: {what}", index + 1, spots.len());
        self.set_status(status);
    }

    /// Removes overlapping wall pieces on the current level.
    pub(crate) fn fix_overlaps(&mut self, cx: &mut Context) {
        let status = match wall_check::fix_overlaps(self.document.editor_mut(), cx.ids) {
            Ok(0) => "Nothing to fix (overlaps where both walls have doors need a hand)".into(),
            Ok(n) => format!(
                "Removed {n} overlapping wall pieces – doors let light and tokens through again"
            ),
            Err(e) => format!("Could not fix the walls: {e}"),
        };
        self.set_status(status);
        self.selection.set_wall(None);
    }
}
