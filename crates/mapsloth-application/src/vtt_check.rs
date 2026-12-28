//! Use case: is the map ready for a VTT? Looks at every level for what an
//! export needs: walls lying on each other (they keep doors blocked),
//! doors a medium token doesn't fit through, portals that lead nowhere,
//! stairs between levels, lights against the darkness and assets missing
//! from the library (left out of the images). The findings are data; the
//! UI words them.

use std::collections::BTreeSet;

use mapsloth_domain::{
    geometry::Point,
    id::{LevelId, PortalId},
    level::LevelInfo,
    portal::Target,
    scene::{ContentHash, Scene},
};

use crate::{
    bake::level_view,
    wall_check::{self, NarrowDoor, Overlap},
};

/// Something found on a level, with where to look.
#[derive(Debug, Clone, PartialEq)]
pub struct OnLevel<T> {
    /// The level it is on.
    pub level: LevelInfo,
    /// What was found.
    pub item: T,
    /// Where to center the view to show it.
    pub at: Point,
}

/// What [`check`] found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Readiness {
    /// Walls on walls, per level (`ambiguous` ones can't be fixed
    /// automatically).
    pub overlaps: Vec<OnLevel<Overlap>>,
    /// Doors narrower than a cell, per level.
    pub narrow_doors: Vec<OnLevel<NarrowDoor>>,
    /// Portals without a target.
    pub unlinked: Vec<OnLevel<PortalId>>,
    /// Portals that lead to another level of this map: the levels they
    /// join (names, from and to).
    pub stairs: Vec<(String, String)>,
    /// Lights that are on.
    pub lights: usize,
    /// The map's darkness (0 daylight … 1 pitch dark).
    pub darkness: f64,
    /// Assets the map uses that aren't in the library, sorted.
    pub missing: Vec<ContentHash>,
    /// How many different assets the map uses.
    pub assets: usize,
}

impl Readiness {
    /// Whether lights are placed but the map is in daylight: VTTs show
    /// them only where it is dark.
    pub fn lights_in_daylight(&self) -> bool {
        self.lights > 0 && self.darkness <= 0.0
    }

    /// How many things need a look (the count on the checklist's button).
    pub fn issues(&self) -> usize {
        let parts = [
            self.overlaps.is_empty(),
            self.narrow_doors.is_empty(),
            self.unlinked.is_empty(),
            self.missing.is_empty(),
            !self.lights_in_daylight(),
        ];
        parts.iter().filter(|ok| !**ok).count()
    }
}

/// Checks every level of `scene`; `in_library` tells whether an asset can
/// be drawn.
pub fn check(scene: &Scene, in_library: &dyn Fn(&ContentHash) -> bool) -> Readiness {
    let mut out = Readiness {
        lights: scene.lights.iter().filter(|l| l.on).count(),
        darkness: scene.darkness,
        ..Readiness::default()
    };
    let mut used: BTreeSet<ContentHash> = BTreeSet::new();
    let mut seen_overlaps = Vec::new();
    let mut seen_doors = Vec::new();
    let mut seen_portals = Vec::new();
    let levels: Vec<LevelId> = scene.levels().iter().map(|l| l.id).collect();
    for id in levels {
        let Some(view) = level_view(scene, id) else {
            continue;
        };
        let level = view.level.clone();
        let mid = |a: Point, b: Point| Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        // Walls, doors and portals are map-wide with level sets: each is
        // reported once, on the first level it is on.
        for o in wall_check::overlaps(&view) {
            let key = (o.kept, o.cut, o.segment);
            if !seen_overlaps.contains(&key) {
                seen_overlaps.push(key);
                out.overlaps.push(OnLevel {
                    level: level.clone(),
                    at: mid(o.from, o.to),
                    item: o,
                });
            }
        }
        for d in wall_check::narrow_doors(&view) {
            if !seen_doors.contains(&d.door) {
                seen_doors.push(d.door);
                out.narrow_doors.push(OnLevel {
                    level: level.clone(),
                    at: mid(d.from, d.to),
                    item: d,
                });
            }
        }
        for p in view.level_portals() {
            if seen_portals.contains(&p.id) {
                continue;
            }
            seen_portals.push(p.id);
            match &p.target {
                Target::None => out.unlinked.push(OnLevel {
                    level: level.clone(),
                    at: mid(p.anchor.rect.min, p.anchor.rect.max),
                    item: p.id,
                }),
                Target::Here(anchor) => {
                    if let Some(to) = anchor
                        .level
                        .filter(|t| *t != id)
                        .and_then(|t| scene.levels().into_iter().find(|l| l.id == t))
                    {
                        out.stairs.push((level.name.clone(), to.name.clone()));
                    }
                }
                Target::Elsewhere { .. } => {}
            }
        }
        add_level_assets(&view, &mut used);
    }
    add_map_wide_assets(scene, &mut used);
    out.assets = used.len();
    out.missing = used.into_iter().filter(|h| !in_library(h)).collect();
    out
}

/// The assets `scene` uses that aren't in the library, sorted.
pub fn missing_assets(
    scene: &Scene,
    in_library: &dyn Fn(&ContentHash) -> bool,
) -> Vec<ContentHash> {
    let mut used = BTreeSet::new();
    for level in scene.levels() {
        if let Some(view) = level_view(scene, level.id) {
            add_level_assets(&view, &mut used);
        }
    }
    add_map_wide_assets(scene, &mut used);
    used.into_iter().filter(|h| !in_library(h)).collect()
}

/// Adds what `view`'s own level is drawn with.
fn add_level_assets(view: &Scene, used: &mut BTreeSet<ContentHash>) {
    used.extend(view.objects.iter().map(|o| o.asset.clone()));
    used.extend(view.fills.iter().map(|f| f.texture.clone()));
    used.extend(view.paths.iter().map(|p| p.texture.clone()));
    let terrains = view
        .terrain
        .iter()
        .chain(view.paints.iter().map(|p| &p.terrain));
    for t in terrains {
        used.extend(t.slots.iter().flatten().cloned());
    }
}

/// Adds what walls, doors and portals are drawn with.
fn add_map_wide_assets(scene: &Scene, used: &mut BTreeSet<ContentHash>) {
    used.extend(scene.walls.iter().filter_map(|w| w.style.clone()));
    // Door and portal images (ADR-0066).
    used.extend(scene.doors.iter().filter_map(|d| d.art.clone()));
    for p in &scene.portals {
        used.extend(p.anchor.art.clone());
        if let Target::Here(t) = &p.target {
            used.extend(t.art.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{
        color::Color,
        door::{Door, DoorKind, DoorState},
        geometry::{Rect, Transform},
        id::{AnchorId, DoorId, LayerId, LightId, ObjectId, WallId},
        light::Light,
        opaque::Opaque,
        portal::{Anchor, Portal, Trigger},
        scene::PlacedObject,
        wall::{Blocking, Wall},
    };

    use super::*;
    use crate::{
        document::new_scene,
        editor::SceneEditor,
        levels,
        ports::{IdGenerator, SequentialIdGenerator},
    };

    fn hash(n: u8) -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", format!("{n:02x}").repeat(32))).unwrap()
    }

    fn wall(id: u128, points: &[(f64, f64)]) -> Wall {
        Wall {
            id: WallId(id),
            points: points.iter().map(|&(x, y)| Point::new(x, y)).collect(),
            blocks: Blocking::default(),
            style: None,
            thickness: None,
            shadow: false,
            levels: Vec::new(),
            one_way: None,
            proximity: None,
            opaque: Opaque::default(),
        }
    }

    #[test]
    fn a_clean_map_has_nothing_to_look_at() {
        let mut ids = SequentialIdGenerator::default();
        let scene = new_scene(&mut ids);
        let r = check(&scene, &|_| true);
        assert_eq!(r.issues(), 0);
        assert_eq!(r, Readiness::default());
    }

    #[test]
    fn every_level_is_checked_and_each_finding_has_its_level() {
        let mut ids = SequentialIdGenerator::default();
        let mut editor = SceneEditor::new(new_scene(&mut ids));
        let ground = editor.scene().level.id;
        let cellar = levels::add_level(&mut editor, &mut ids, "Cellar").unwrap();
        // On the cellar (now current): two walls on each other and a
        // narrow door, an object from a pack that isn't imported.
        let mut scene = editor.scene().clone();
        assert_eq!(scene.level.id, cellar);
        let mut a = wall(1, &[(0.0, 0.0), (4.0, 0.0)]);
        let mut b = wall(2, &[(1.0, 0.0), (3.0, 0.0)]);
        a.levels = vec![cellar];
        b.levels = vec![cellar];
        scene.walls.extend([a, b]);
        scene.doors.push(Door {
            id: DoorId(9),
            wall: WallId(1),
            segment: 0,
            span: (0.0, 0.1),
            kind: DoorKind::Door,
            state: DoorState::Closed,
            art: None,
            animation: Default::default(),
            sound: None,
            opaque: Opaque::default(),
        });
        let layer: LayerId = scene.layers[0].id;
        scene.objects.push(PlacedObject {
            id: ObjectId(ids.next_id()),
            layer,
            asset: hash(7),
            transform: Transform::at(Point::new(5.0, 5.0)),
            appearance: Default::default(),
            clip: None,
            opaque: Opaque::default(),
        });
        // Stairs from the ground floor down, and a portal leading nowhere.
        let anchor = |id: u128, level| Anchor {
            id: AnchorId(id),
            rect: Rect::spanning(Point::new(2.0, 2.0), Point::new(3.0, 3.0)),
            facing: 0.0,
            level,
            art: None,
        };
        let portal = |id: u128, target, levels| Portal {
            id: PortalId(id),
            label: String::new(),
            anchor: anchor(id + 100, None),
            target,
            bidirectional: true,
            trigger: Trigger::Enter,
            elevation_change: 0.0,
            active: true,
            levels,
            opaque: Opaque::default(),
        };
        let stairs = portal(20, Target::Here(anchor(40, Some(cellar))), vec![ground]);
        let nowhere = portal(21, Target::None, vec![cellar]);
        scene.portals.extend([stairs, nowhere]);
        scene.lights.push(Light {
            id: LightId(30),
            position: Point::new(1.0, 1.0),
            bright: 2.0,
            dim: 4.0,
            color: Color::rgb(255, 255, 255),
            intensity: 1.0,
            on: true,
            angle: 360.0,
            rotation: 0.0,
            levels: Vec::new(),
            animation: None,
            opaque: Opaque::default(),
        });
        // Checked from the ground floor: the cellar's findings still show.
        let scene = level_view(&scene, ground).unwrap();
        let r = check(&scene, &|h| *h != hash(7));
        assert_eq!(r.overlaps.len(), 1);
        assert_eq!(r.overlaps[0].level.name, "Cellar");
        assert_eq!(r.overlaps[0].at, Point::new(2.0, 0.0));
        assert_eq!(r.narrow_doors.len(), 1);
        assert_eq!(r.unlinked.len(), 1);
        assert_eq!(r.unlinked[0].item, PortalId(21));
        assert_eq!(r.stairs, [(scene.level.name.clone(), "Cellar".to_string())]);
        assert_eq!((r.missing.clone(), r.assets), (vec![hash(7)], 1));
        assert!(r.lights_in_daylight(), "a light on a daylight map");
        assert_eq!(r.issues(), 5);
    }
}
