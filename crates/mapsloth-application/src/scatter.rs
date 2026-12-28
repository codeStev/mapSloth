//! Use case: scattering copies of an asset with a brush (Scatter tool):
//! random positions, rotations, slight size changes and mirroring.

use std::f64::consts::TAU;

use mapsloth_domain::{
    color::Appearance,
    command::{Command, CommandError, CompositeCommand, RemoveObjectCommand},
    geometry::{Point, Rect, Transform},
    id::LayerId,
    scene::ContentHash,
};

use crate::{
    document::place_object,
    editor::SceneEditor,
    ports::{AssetLookup, IdGenerator},
};

/// A small deterministic random number generator (xorshift64*), so the
/// application needs no random-number dependency and tests are repeatable.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    /// Seeds the generator (any value; 0 is replaced).
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    /// The next value in 0..1.
    pub fn unit(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// How to scatter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scatter {
    /// Brush center in grid units.
    pub center: Point,
    /// Brush radius in grid units.
    pub radius: f64,
    /// Objects per square cell the brush aims for.
    pub density: f64,
    /// Random size change, e.g. 0.15 = ±15 %.
    pub scale_jitter: f64,
}

/// How much of the circle lies on the map, in square cells (sampled).
fn area_inside(map: &Rect, center: Point, radius: f64) -> f64 {
    const SAMPLES: i32 = 24;
    let step = 2.0 * radius / f64::from(SAMPLES);
    let along = |i: i32| (f64::from(i) + 0.5) * step - radius;
    let (mut circle, mut inside) = (0, 0);
    for (x, y) in (0..SAMPLES).flat_map(|i| (0..SAMPLES).map(move |j| (along(i), along(j)))) {
        if x.hypot(y) <= radius {
            circle += 1;
            inside += i32::from(map.contains(Point::new(center.x + x, center.y + y)));
        }
    }
    TAU / 2.0 * radius * radius * f64::from(inside) / f64::from(circle.max(1))
}

/// Places copies of the assets in `mix` (each with its appearance; one
/// picked at random per copy) under the brush until it reaches its density,
/// keeping copies apart (by about their size) and on the map. Copies of any asset in the
/// mix count towards the density. Returns how many it placed. Within a
/// transaction, a drag is one undo step.
pub fn scatter(
    editor: &mut SceneEditor,
    layer: LayerId,
    ids: &mut dyn IdGenerator,
    assets: &dyn AssetLookup,
    mix: &[(ContentHash, Appearance)],
    brush: Scatter,
    rng: &mut Rng,
) -> Result<usize, CommandError> {
    if mix.is_empty() {
        return Ok(0);
    }
    let spacing = |asset: &ContentHash| {
        let size = assets.base_size(asset);
        size.x.max(size.y).max(0.1) * 0.6
    };
    let map = Rect::spanning(Point::default(), editor.scene().size);
    let area = area_inside(&map, brush.center, brush.radius);
    let wanted = (brush.density * area).round() as usize;
    let near = |editor: &SceneEditor, p: Point, d: f64| {
        editor
            .scene()
            .objects
            .iter()
            .filter(|o| mix.iter().any(|(a, _)| *a == o.asset))
            .filter(|o| (o.transform.position.x - p.x).hypot(o.transform.position.y - p.y) < d)
            .count()
    };
    let present = near(editor, brush.center, brush.radius);
    let mut placed = 0;
    // A bounded number of tries: crowded brushes simply place fewer.
    for _ in 0..wanted.saturating_sub(present) * 4 {
        if present + placed >= wanted {
            break;
        }
        let pick = ((rng.unit() * mix.len() as f64) as usize).min(mix.len() - 1);
        let (asset, appearance) = &mix[pick];
        let (angle, distance) = (rng.unit() * TAU, brush.radius * rng.unit().sqrt());
        let p = Point::new(
            brush.center.x + angle.cos() * distance,
            brush.center.y + angle.sin() * distance,
        );
        if !map.contains(p) || near(editor, p, spacing(asset)) > 0 {
            continue;
        }
        let factor = 1.0 + (rng.unit() * 2.0 - 1.0) * brush.scale_jitter;
        let transform = Transform {
            position: p,
            rotation: rng.unit() * 360.0,
            scale: Point::new(factor, factor),
            mirror: rng.unit() < 0.5,
        };
        place_object(editor, ids, layer, asset.clone(), transform, *appearance)?;
        placed += 1;
    }
    Ok(placed)
}

/// Removes the copies of `assets` on `layer` whose center lies within
/// `radius` of `center` (the Scatter brush with Shift). Returns how many it
/// removed. Within a transaction, a drag is one undo step.
pub fn unscatter(
    editor: &mut SceneEditor,
    layer: LayerId,
    assets: &[ContentHash],
    center: Point,
    radius: f64,
) -> Result<usize, CommandError> {
    let scene = editor.scene();
    // Highest index first, so undo puts each one back at its old position.
    let commands: Vec<Box<dyn Command>> = scene
        .objects
        .iter()
        .rev()
        .filter(|o| o.layer == layer && assets.contains(&o.asset))
        .filter(|o| o.transform.position.distance(center) <= radius)
        .map(|o| Box::new(RemoveObjectCommand { id: o.id }) as Box<dyn Command>)
        .collect();
    let n = commands.len();
    if n > 0 {
        editor.execute(&CompositeCommand {
            label: "remove scattered objects",
            commands,
        })?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::{Document, new_scene},
        ports::{NoAssets, SequentialIdGenerator},
    };

    fn asset() -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", "f".repeat(64))).unwrap()
    }

    #[test]
    fn rng_stays_in_range_and_repeats() {
        let (mut a, mut b) = (Rng::new(7), Rng::new(7));
        for _ in 0..1000 {
            let v = a.unit();
            assert!((0.0..1.0).contains(&v));
            assert_eq!(v, b.unit());
        }
    }

    #[test]
    fn copies_stay_on_the_map_and_no_denser_at_its_edge() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let map = Rect::spanning(Point::default(), doc.scene().size);
        let layer = doc.scene().layers[0].id;
        let brush = Scatter {
            center: Point::new(0.0, 10.0),
            radius: 5.0,
            density: 1.0,
            scale_jitter: 0.0,
        };
        let mix = [(asset(), Appearance::default())];
        let mut rng = Rng::new(3);
        let editor = doc.editor_mut();
        scatter(editor, layer, &mut ids, &NoAssets, &mix, brush, &mut rng).unwrap();
        let objects = &doc.scene().objects;
        assert!(objects.iter().all(|o| map.contains(o.transform.position)));
        // Half of the circle's 79 cells are on the map.
        assert!((10..=42).contains(&objects.len()), "{}", objects.len());
    }

    #[test]
    fn scatter_fills_to_the_density_without_overlaps_in_one_step() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let brush = Scatter {
            center: Point::new(10.0, 10.0),
            radius: 3.0,
            density: 0.3,
            scale_jitter: 0.15,
        };
        let mut rng = Rng::new(42);
        doc.editor_mut().begin_transaction("scatter");
        let layer = doc.object_layer().unwrap();
        let first = scatter(
            doc.editor_mut(),
            layer,
            &mut ids,
            &NoAssets,
            &[(asset(), Appearance::default())],
            brush,
            &mut rng,
        )
        .unwrap();
        let again = scatter(
            doc.editor_mut(),
            layer,
            &mut ids,
            &NoAssets,
            &[(asset(), Appearance::default())],
            brush,
            &mut rng,
        )
        .unwrap();
        doc.editor_mut().commit_transaction();
        assert!((5..=8).contains(&first), "about 0.3 × 28 cells: {first}");
        assert!(again <= 8 - first, "the brush is already full");
        let objects = &doc.scene().objects;
        for (i, a) in objects.iter().enumerate() {
            let p = a.transform.position;
            assert!((p.x - 10.0).hypot(p.y - 10.0) <= 3.0 + 1e-9);
            for b in &objects[i + 1..] {
                let q = b.transform.position;
                assert!((p.x - q.x).hypot(p.y - q.y) >= 0.6 - 1e-9, "kept apart");
            }
            assert!((0.85..=1.15).contains(&a.transform.scale.x));
        }
        doc.editor_mut().undo().unwrap();
        assert!(doc.scene().objects.is_empty(), "one undo step");
    }

    #[test]
    fn a_mix_scatters_all_of_its_assets() {
        let other = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let brush = Scatter {
            center: Point::new(15.0, 15.0),
            radius: 8.0,
            density: 0.3,
            scale_jitter: 0.0,
        };
        let mix = [
            (asset(), Appearance::default()),
            (other.clone(), Appearance::default()),
        ];
        let layer = doc.object_layer().unwrap();
        let placed = scatter(
            doc.editor_mut(),
            layer,
            &mut ids,
            &NoAssets,
            &mix,
            brush,
            &mut Rng::new(3),
        )
        .unwrap();
        let objects = &doc.scene().objects;
        assert_eq!(objects.len(), placed);
        assert!(objects.iter().any(|o| o.asset == asset()));
        assert!(
            objects.iter().any(|o| o.asset == other),
            "both assets come up"
        );
        let layer = doc.object_layer().unwrap();
        let none = scatter(
            doc.editor_mut(),
            layer,
            &mut ids,
            &NoAssets,
            &[],
            brush,
            &mut Rng::new(3),
        );
        assert_eq!(none.unwrap(), 0);
    }
}
