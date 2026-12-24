use mapsloth_domain::{
    fill::Fill,
    geometry::Point,
    id::{FillId, LayerId, SceneId},
    level::{Level, LevelInfo},
    opaque::Opaque,
    scene::{ContentHash, Grid, Layer},
};

use super::*;
use crate::ports::{AssetError, DecodedImage, NoAssets};

struct Solid;

impl AssetImages for Solid {
    fn decode(&self, _: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
        Ok(DecodedImage {
            width: 1,
            height: 1,
            rgba: vec![90, 90, 90, 255],
        })
    }
}

fn fill(id: u128, layer: u128, x0: f64, y0: f64, x1: f64, y1: f64) -> Fill {
    Fill {
        id: FillId(id),
        layer: LayerId(layer),
        polygon: vec![
            Point::new(x0, y0),
            Point::new(x1, y0),
            Point::new(x1, y1),
            Point::new(x0, y1),
        ],
        texture: ContentHash::parse(&format!("sha256-{}", "cd".repeat(32))).unwrap(),
        scale: 1.0,
        rotation: 0.0,
        shade: 0.0,
        tint: None,
        opaque: Opaque::default(),
    }
}

/// A ground floor with a roof, and an upper floor over part of it.
fn house() -> (Scene, LevelId, LevelId) {
    let layers = vec![
        Layer::new(LayerId(1), "Floor", LayerKind::Raster),
        Layer::new(LayerId(2), "Roofs", LayerKind::Overhead),
    ];
    let mut s = Scene::new(
        SceneId(1),
        "House",
        Grid::default(),
        Point::new(12.0, 10.0),
        layers.clone(),
    );
    s.fills.push(fill(1, 1, 0.0, 0.0, 12.0, 10.0));
    s.fills.push(fill(2, 2, 2.0, 2.0, 6.0, 5.0));
    let upper = LevelId(7);
    s.other_levels.push(Level {
        info: LevelInfo {
            id: upper,
            name: "Upper floor".into(),
            elevation: 10.0,
            height: 10.0,
        },
        layers,
        objects: Vec::new(),
        fills: vec![fill(3, 1, 7.0, 1.0, 11.0, 4.0)],
        terrain: None,
        paints: Vec::new(),
        fluids: Vec::new(),
        paths: Vec::new(),
        opaque: Opaque::default(),
    });
    let ground = s.level.id;
    (s, ground, upper)
}

fn choice(level: LevelId, role: Role, roof: bool) -> LevelChoice {
    LevelChoice {
        source: Source::Open,
        level,
        role,
        roof,
    }
}

#[test]
fn levels_go_where_they_are_chosen() {
    let (s, ground, upper) = house();
    let p = prepare(
        &s,
        None,
        &[
            choice(ground, Role::Front, false),
            choice(upper, Role::Back, false),
        ],
        Grouping::Together,
        &NoAssets,
        &Solid,
    );
    assert_eq!(p.job.front.len(), 1);
    assert_eq!(p.job.back.len(), 1);
    assert_eq!(p.job.back[0].name, "Upper floor");
    assert!(p.job.overlays.is_empty());
    assert_eq!(p.levels.len(), 2);
}

#[test]
fn levels_not_chosen_are_not_printed() {
    let (s, ground, upper) = house();
    let p = prepare(
        &s,
        None,
        &[
            choice(ground, Role::Front, false),
            choice(upper, Role::Off, true),
        ],
        Grouping::Together,
        &NoAssets,
        &Solid,
    );
    assert_eq!(p.job.front.len(), 1);
    assert!(p.job.back.is_empty() && p.job.overlays.is_empty());
}

#[test]
fn an_upper_level_lies_on_the_one_below_cut_to_its_art() {
    let (s, ground, upper) = house();
    assert_eq!(level_below(&s, upper), Some(ground));
    assert_eq!(level_below(&s, ground), None);
    let p = prepare(
        &s,
        None,
        &[
            choice(ground, Role::Front, false),
            choice(upper, Role::Overlay, false),
        ],
        Grouping::Together,
        &NoAssets,
        &Solid,
    );
    assert_eq!(p.job.overlays.len(), 1);
    let o = &p.job.overlays[0];
    assert_eq!(o.over, s.level.name);
    assert_eq!(o.pieces.len(), 1);
    assert!((o.pieces[0].bounds.x - 7.0).abs() < 0.3);
    assert!(p.levels.iter().any(|l| l.key == o.key && l.overlay));
}

#[test]
fn a_roof_overlay_takes_the_roof_off_the_level() {
    let (s, ground, _) = house();
    assert!(has_roof(&s, ground));
    let p = prepare(
        &s,
        None,
        &[choice(ground, Role::Front, true)],
        Grouping::Together,
        &NoAssets,
        &Solid,
    );
    assert_eq!(p.job.overlays.len(), 1);
    assert_eq!(p.job.overlays[0].name, format!("{} roof", s.level.name));
    let poster = &p.levels.iter().find(|l| !l.overlay).unwrap().scene;
    assert!(
        poster
            .layers
            .iter()
            .filter(|l| l.kind == LayerKind::Overhead)
            .all(|l| !l.visible)
    );
}

#[test]
fn levels_of_another_map_say_which_map() {
    let (s, ground, _) = house();
    let (other, other_ground, _) = house();
    let p = prepare(
        &s,
        Some((&other, "Crypt")),
        &[
            choice(ground, Role::Front, false),
            LevelChoice {
                source: Source::Other,
                level: other_ground,
                role: Role::Back,
                roof: false,
            },
        ],
        Grouping::Together,
        &NoAssets,
        &Solid,
    );
    assert!(p.job.back[0].name.ends_with("(Crypt)"));
}
