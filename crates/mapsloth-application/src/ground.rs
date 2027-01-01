//! Use case: painting the ground by whole strokes and areas, naming what
//! to paint with instead of a slot (mods, ADR-0140). The Terrain tool's
//! brush, which paints while it moves, is in [`crate::terrain`].

use mapsloth_domain::{
    color::Color,
    command::{CommandError, PaintTerrainCommand, SetTerrainCommand},
    geometry::Point,
    scene::{ContentHash, Scene},
    terrain::{MAX_SLOTS, SAMPLES_PER_CELL, Surface, Terrain, WeightPatch},
};

use crate::{editor::SceneEditor, paths, terrain};

/// What the ground is painted with.
#[derive(Debug, Clone, PartialEq)]
pub enum GroundPaint {
    /// An asset, repeated.
    Texture(ContentHash),
    /// A plain colour.
    Color(Color),
}

/// Most samples the dabs of one stroke may cover together.
const MOST_WORK: f64 = 50_000_000.0;
/// Most dabs of one stroke.
const MOST_DABS: usize = 200_000;
/// Rows an area's edge is measured at within a sample.
const ROWS_PER_SAMPLE: i64 = 4;

/// How much of each ground sample is painted, 0 to 1, in the part of the
/// map that is touched.
#[derive(Debug, Clone, PartialEq)]
pub struct Cover {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    values: Vec<f64>,
}

/// A rectangle of samples, `x0..x1` and `y0..y1`; may reach off the map.
#[derive(Clone, Copy)]
struct Samples {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
}

impl Samples {
    /// Around `points` (in samples) and `reach` more on each side, cut to
    /// `margin` samples around a map of `width` × `height` samples.
    fn around(points: &[Point], reach: f64, map: (u32, u32), margin: i64) -> Option<Self> {
        let low = |v: fn(&Point) -> f64| points.iter().map(v).fold(f64::INFINITY, f64::min);
        let high = |v: fn(&Point) -> f64| points.iter().map(v).fold(f64::NEG_INFINITY, f64::max);
        let (right, bottom) = (i64::from(map.0) + margin, i64::from(map.1) + margin);
        let s = Self {
            x0: ((low(|p| p.x) - reach).floor() as i64).max(-margin),
            y0: ((low(|p| p.y) - reach).floor() as i64).max(-margin),
            x1: ((high(|p| p.x) + reach).ceil() as i64)
                .saturating_add(1)
                .min(right),
            y1: ((high(|p| p.y) + reach).ceil() as i64)
                .saturating_add(1)
                .min(bottom),
        };
        (s.x0 < s.x1 && s.y0 < s.y1).then_some(s)
    }

    fn width(self) -> usize {
        (self.x1 - self.x0) as usize
    }

    fn height(self) -> usize {
        (self.y1 - self.y0) as usize
    }
}

/// The ground's samples along x and y and per cell, also if there is no
/// ground yet.
fn samples_of(scene: &Scene) -> ((u32, u32), f64) {
    scene.surface(Surface::Ground).map_or_else(
        || {
            let samples = Terrain::samples_for(scene.size);
            (samples, f64::from(SAMPLES_PER_CELL))
        },
        |t| ((t.width, t.height), f64::from(t.samples_per_cell)),
    )
}

fn in_samples(points: &[Point], per_cell: f64) -> Vec<Point> {
    points
        .iter()
        .map(|p| Point::new(p.x * per_cell, p.y * per_cell))
        .collect()
}

impl Cover {
    fn nothing() -> Self {
        Self {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            values: Vec::new(),
        }
    }

    /// A stroke of a round brush of `radius` cells along `points` on
    /// `scene`'s ground, `softness` (0 to 1) of it fading out. Every spot is
    /// covered as much as the brush covers it at its closest. `None` if
    /// that is too much for one stroke.
    pub fn stroke(scene: &Scene, points: &[Point], radius: f64, softness: f64) -> Option<Self> {
        let (map, per_cell) = samples_of(scene);
        let r = radius * per_cell;
        let mut dabs = in_samples(
            &paths::steps_along(points, radius * 0.1, MOST_DABS)?,
            per_cell,
        );
        let near = |v: f64, most: u32| v + r >= 0.0 && v - r <= f64::from(most);
        dabs.retain(|p| near(p.x, map.0) && near(p.y, map.1));
        if dabs.len() as f64 * (2.0 * r + 1.0).powi(2) > MOST_WORK {
            return None;
        }
        let Some(area) = Samples::around(&dabs, r, map, 0) else {
            return Some(Self::nothing());
        };
        let mut values = vec![0.0f64; area.width() * area.height()];
        for dab in &dabs {
            let Some(part) = Samples::around(&[*dab], r, map, 0) else {
                continue;
            };
            for y in part.y0..part.y1 {
                for x in part.x0..part.x1 {
                    let d = (x as f64 - dab.x).hypot(y as f64 - dab.y) / r;
                    let at = (y - area.y0) as usize * area.width() + (x - area.x0) as usize;
                    values[at] = values[at].max(terrain::fade(d, r, 1.0 - softness));
                }
            }
        }
        Some(Self {
            x: area.x0 as u32,
            y: area.y0 as u32,
            width: area.width() as u32,
            height: area.height() as u32,
            values,
        })
    }

    /// The inside of `outline` on `scene`'s ground, its edge fading over
    /// `edge` cells, half of them inside.
    pub fn area(scene: &Scene, outline: &[Point], edge: f64) -> Self {
        let (map, per_cell) = samples_of(scene);
        let outline = in_samples(outline, per_cell);
        let blur = (edge * per_cell / 2.0).round().max(0.0) as i64;
        // With what lies just off the map, so that nothing fades out at
        // the map's own edge.
        let Some(area) = Samples::around(&outline, blur as f64 + 1.0, map, blur + 1) else {
            return Self::nothing();
        };
        let mut values = filled(&outline, area);
        blur_rows(&mut values, area.width(), blur as usize);
        let mut turned = turned(&values, area.width());
        blur_rows(&mut turned, area.height(), blur as usize);
        let on_map = Samples {
            x0: area.x0.max(0),
            y0: area.y0.max(0),
            x1: area.x1.min(map.0.into()),
            y1: area.y1.min(map.1.into()),
        };
        if on_map.x0 >= on_map.x1 || on_map.y0 >= on_map.y1 {
            return Self::nothing();
        }
        let mut values = Vec::with_capacity(on_map.width() * on_map.height());
        for y in on_map.y0..on_map.y1 {
            let value = |x| turned[(x - area.x0) as usize * area.height() + (y - area.y0) as usize];
            values.extend((on_map.x0..on_map.x1).map(value));
        }
        Self {
            x: on_map.x0 as u32,
            y: on_map.y0 as u32,
            width: on_map.width() as u32,
            height: on_map.height() as u32,
            values,
        }
    }
}

/// How much of each sample of `area` lies in `outline` (even-odd).
fn filled(outline: &[Point], area: Samples) -> Vec<f64> {
    let width = area.width();
    let mut values = vec![0.0; width * area.height()];
    let share = 1.0 / ROWS_PER_SAMPLE as f64;
    let mut crossings = Vec::new();
    for row in 0..area.height() as i64 * ROWS_PER_SAMPLE {
        let y = area.y0 as f64 - 0.5 + (row as f64 + 0.5) * share;
        crossings.clear();
        for (i, b) in outline.iter().enumerate() {
            let a = outline[(i + outline.len() - 1) % outline.len()];
            if (a.y > y) != (b.y > y) {
                let x = a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y);
                // From the area's left edge; a sample reaches half a
                // sample to each side.
                crossings.push((x - area.x0 as f64 + 0.5).clamp(0.0, width as f64));
            }
        }
        crossings.sort_by(f64::total_cmp);
        let line = (row / ROWS_PER_SAMPLE) as usize * width;
        for span in crossings.chunks_exact(2) {
            let (from, to) = (span[0], span[1]);
            for x in from.floor() as usize..(to.ceil() as usize).min(width) {
                let inside = to.min(x as f64 + 1.0) - from.max(x as f64);
                values[line + x] += inside.max(0.0) * share;
            }
        }
    }
    values
}

/// Each value becomes the average of those up to `reach` beside it in its
/// row of `width`.
fn blur_rows(values: &mut [f64], width: usize, reach: usize) {
    if reach == 0 {
        return;
    }
    let mut sums = vec![0.0; width + 1];
    for row in values.chunks_exact_mut(width) {
        for (i, v) in row.iter().enumerate() {
            sums[i + 1] = sums[i] + v;
        }
        for (i, v) in row.iter_mut().enumerate() {
            let (from, to) = (i.saturating_sub(reach), (i + reach + 1).min(width));
            *v = (sums[to] - sums[from]) / (2 * reach + 1) as f64;
        }
    }
}

/// Columns as rows.
fn turned(values: &[f64], width: usize) -> Vec<f64> {
    (0..width)
        .flat_map(|x| values.iter().skip(x).step_by(width).copied())
        .collect()
}

/// Paints where `cover` says with `paint`, `strength` (0 to 1) of it, or
/// without one takes paint away. Unpainted ground stays see-through. One
/// step per change of the map (within a transaction: part of it).
pub fn paint(
    editor: &mut SceneEditor,
    cover: &Cover,
    strength: f64,
    paint: Option<&GroundPaint>,
) -> Result<(), CommandError> {
    if cover.values.iter().all(|v| *v <= 0.0) {
        return Ok(());
    }
    let slot = paint.map(|p| slot_of(editor, p)).transpose()?;
    let Some(ground) = editor.scene().surface(Surface::Ground) else {
        return Ok(()); // nothing to take away
    };
    let mut patch = WeightPatch {
        x: cover.x,
        y: cover.y,
        width: cover.width.min(ground.width.saturating_sub(cover.x)),
        height: cover.height.min(ground.height.saturating_sub(cover.y)),
        slots: ground.slot_count(),
        weights: Vec::new(),
    }
    .read_from(ground);
    for y in 0..patch.height {
        for x in 0..patch.width {
            let f = cover.values[(y * cover.width + x) as usize] * strength;
            if f <= 0.0 {
                continue;
            }
            let weights = patch.sample_mut((y * patch.width + x) as usize);
            match slot {
                Some(slot) => terrain::blend(weights, slot, f.min(1.0)),
                None => terrain::erase(weights, f.min(1.0), 0, true),
            }
        }
    }
    editor.execute(&PaintTerrainCommand {
        surface: Surface::Ground,
        patch,
    })
}

/// The ground's slot that holds `paint`, added (and with it the ground,
/// unpainted) if there is none.
fn slot_of(editor: &mut SceneEditor, paint: &GroundPaint) -> Result<usize, CommandError> {
    let scene = editor.scene();
    let ground = scene.surface(Surface::Ground);
    if let Some(ground) = ground {
        let holds = |i: &usize| paint_of(ground, *i).as_ref() == Some(paint);
        if let Some(slot) = (0..ground.slot_count()).find(holds) {
            return Ok(slot);
        }
    }
    let (texture, color) = match paint {
        GroundPaint::Texture(hash) => (Some(hash.clone()), None),
        GroundPaint::Color(color) => (None, Some(*color)),
    };
    let mut ground = match ground {
        Some(ground) => ground
            .with_slot_added(None, 1.0)
            .ok_or(CommandError::TerrainMismatch)?,
        None => Terrain::transparent(scene.size),
    };
    let slot = ground.slot_count() - 1;
    ground.slots[slot] = texture;
    ground.colors[slot] = color;
    editor.execute(&SetTerrainCommand {
        surface: Surface::Ground,
        terrain: Some(ground),
    })?;
    Ok(slot)
}

fn paint_of(ground: &Terrain, slot: usize) -> Option<GroundPaint> {
    let texture = ground.slots.get(slot)?.clone().map(GroundPaint::Texture);
    texture.or_else(|| ground.colors.get(slot)?.map(GroundPaint::Color))
}

/// Whether the ground has no room for another paint besides `paint`.
pub fn is_full_for(editor: &SceneEditor, paint: &GroundPaint) -> bool {
    let Some(ground) = editor.scene().surface(Surface::Ground) else {
        return false;
    };
    let count = ground.slot_count();
    count >= MAX_SLOTS && !(0..count).any(|i| paint_of(ground, i).as_ref() == Some(paint))
}

/// The paints at `at` and how much each covers there, 0 to 1.
pub fn paints_at(ground: &Terrain, at: Point) -> Vec<(GroundPaint, f64)> {
    terrain::weights_at(ground, at)
        .into_iter()
        .enumerate()
        .filter(|(_, weight)| *weight > 0.0)
        .filter_map(|(slot, weight)| Some((paint_of(ground, slot)?, f64::from(weight))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{document::new_scene_of, ports::SequentialIdGenerator};

    const SIZE: Point = Point { x: 10.0, y: 8.0 };

    fn editor() -> SceneEditor {
        SceneEditor::new(new_scene_of(&mut SequentialIdGenerator::default(), SIZE))
    }

    fn red() -> GroundPaint {
        GroundPaint::Color(Color {
            r: 200,
            g: 0,
            b: 0,
            a: 255,
        })
    }

    fn stone() -> GroundPaint {
        GroundPaint::Texture(ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap())
    }

    fn square(a: f64, b: f64) -> Vec<Point> {
        vec![
            Point::new(a, a),
            Point::new(b, a),
            Point::new(b, b),
            Point::new(a, b),
        ]
    }

    fn at(editor: &SceneEditor, x: f64, y: f64) -> Vec<(GroundPaint, f64)> {
        let ground = editor.scene().surface(Surface::Ground);
        ground.map_or_else(Vec::new, |g| paints_at(g, Point::new(x, y)))
    }

    #[test]
    fn an_area_is_painted_inside_its_outline_and_the_rest_stays_unpainted() {
        let mut e = editor();
        let cover = Cover::area(e.scene(), &square(2.0, 5.0), 0.0);
        paint(&mut e, &cover, 1.0, Some(&red())).unwrap();
        assert_eq!(at(&e, 3.5, 3.5), [(red(), 1.0)]);
        assert_eq!(at(&e, 2.5, 4.5), [(red(), 1.0)]);
        assert_eq!(at(&e, 1.5, 3.5), []);
        assert_eq!(at(&e, 5.5, 3.5), []);
    }

    #[test]
    fn an_edge_fades_evenly_but_not_at_the_maps_own_edge() {
        let mut e = editor();
        let cover = Cover::area(e.scene(), &square(-3.0, 5.0), 2.0);
        paint(&mut e, &cover, 1.0, Some(&red())).unwrap();
        assert_eq!(at(&e, 0.0, 0.0), [(red(), 1.0)], "the map's corner");
        let across: Vec<f64> = [3.5, 4.5, 5.0, 5.5, 6.5]
            .iter()
            .map(|x| at(&e, *x, 2.0).first().map_or(0.0, |p| p.1))
            .collect();
        assert!(across.windows(2).all(|w| w[0] >= w[1]), "{across:?}");
        assert_eq!((across[0], across[4]), (1.0, 0.0));
        assert!((across[2] - 0.5).abs() < 0.1, "{across:?}");
    }

    #[test]
    fn a_stroke_covers_evenly_and_a_second_paint_gets_its_own_slot() {
        let mut e = editor();
        let line = [Point::new(2.0, 4.0), Point::new(8.0, 4.0)];
        let cover = Cover::stroke(e.scene(), &line, 1.0, 0.0).unwrap();
        paint(&mut e, &cover, 1.0, Some(&stone())).unwrap();
        for x in [2.0, 3.3, 5.0, 8.0] {
            assert_eq!(at(&e, x, 4.0), [(stone(), 1.0)], "at {x}");
        }
        assert_eq!(at(&e, 5.0, 6.0), []);
        let half = Cover::area(e.scene(), &square(0.0, 8.0), 0.0);
        paint(&mut e, &half, 0.5, Some(&red())).unwrap();
        paint(&mut e, &half, 0.0, Some(&stone())).unwrap();
        let ground = e.scene().surface(Surface::Ground).unwrap();
        assert_eq!(ground.slot_count(), 2, "used again, not added twice");
        let mixed = at(&e, 5.0, 4.0);
        assert!(mixed.iter().all(|(_, w)| (w - 0.5).abs() < 0.01));
        assert_eq!(mixed.len(), 2);
    }

    #[test]
    fn taking_paint_away_makes_no_ground_and_leaves_it_see_through() {
        let mut e = editor();
        let cover = Cover::area(e.scene(), &square(2.0, 5.0), 0.0);
        paint(&mut e, &cover, 1.0, None).unwrap();
        assert!(e.scene().surface(Surface::Ground).is_none());
        paint(&mut e, &cover, 1.0, Some(&red())).unwrap();
        paint(&mut e, &cover, 1.0, None).unwrap();
        assert_eq!(at(&e, 3.5, 3.5), []);
    }

    #[test]
    fn nothing_off_the_map_and_nothing_too_large_is_painted() {
        let e = editor();
        let far = square(50.0, 60.0);
        assert_eq!(Cover::area(e.scene(), &far, 3.0), Cover::nothing());
        assert_eq!(
            Cover::stroke(e.scene(), &far, 2.0, 0.5),
            Some(Cover::nothing())
        );
        let back_and_forth: Vec<Point> = (0..10_000)
            .map(|i| Point::new(if i % 2 == 0 { 0.0 } else { 10.0 }, 4.0))
            .collect();
        assert_eq!(Cover::stroke(e.scene(), &back_and_forth, 2.0, 0.5), None);
    }

    #[test]
    fn a_full_ground_takes_only_the_paints_it_has() {
        let mut e = editor();
        let cover = Cover::area(e.scene(), &square(2.0, 5.0), 0.0);
        let shade = |r| {
            GroundPaint::Color(Color {
                r,
                g: 0,
                b: 0,
                a: 255,
            })
        };
        for r in 0..MAX_SLOTS as u8 {
            assert!(!is_full_for(&e, &shade(r)));
            paint(&mut e, &cover, 1.0, Some(&shade(r))).unwrap();
        }
        assert!(is_full_for(&e, &red()));
        assert!(!is_full_for(&e, &shade(3)));
        paint(&mut e, &cover, 1.0, Some(&red())).unwrap_err();
    }
}
