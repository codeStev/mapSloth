//! Use case: painting terrain (Terrain tool). A brush dab moves the
//! weights of the samples under it towards one slot, with a soft edge
//! (weights add up to 255; erasing lowers them, ADR-0045). Slots can be
//! added and removed (ADR-0049). Every use case works on a [`Surface`]:
//! the level's ground terrain or a paint sheet on a layer, which starts
//! transparent, lies in the layer's object order and loses what a removed
//! slot painted (ADR-0056).

use mapsloth_domain::{
    color::Color,
    command::{
        CommandError, PaintTerrainCommand, SetPaintCommand, SetTerrainCommand,
        SetTerrainSlotCommand,
    },
    geometry::Point,
    id::{LayerId, ObjectId, PaintId},
    scene::{ContentHash, Scene},
    terrain::{Paint, Surface, Terrain, WeightPatch},
};

use crate::{
    editor::SceneEditor,
    ports::{DecodedImage, IdGenerator},
};

/// A brush: where, how big, which slot, how strong.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Brush {
    /// Center in grid units.
    pub center: Point,
    /// Radius in grid units.
    pub radius: f64,
    /// Slot painted towards.
    pub slot: usize,
    /// 0..=1: how far one dab moves the weights at the center.
    pub strength: f64,
    /// Erases instead: lowers the slots' weights, so the terrain gets
    /// transparent (weights summing to less than full let what's below
    /// show through); `slot` is ignored.
    pub erase: bool,
    /// Slots erasing leaves alone (bit `i`: slot `i`; 0: it erases every
    /// slot). The erased slots' share goes to the spared ones under the
    /// brush; where there are none, to the base (slot 0) on the ground if
    /// it is spared, else the terrain gets transparent there.
    pub spare: u32,
    /// 0..=1: how much of the radius is fully covered; the rest fades out
    /// (0: soft from the middle, 1: a hard edge, kept a few samples wide).
    pub hardness: f64,
}

/// Default [`Brush::hardness`].
pub const HARDNESS: f64 = 0.5;

/// Samples the soft edge spans at least, so even a hard brush has a
/// smooth, round edge instead of steps between samples.
const MIN_EDGE_SAMPLES: f64 = 1.5;

/// How much a dab of `brush` covers at distance `d` (in radii) from its
/// middle, for a radius of `r` samples: full inside the hard part, then a
/// smooth fade to 0 at the rim.
fn falloff(brush: &Brush, d: f64, r: f64) -> f64 {
    fade(d, r, brush.hardness) * brush.strength.clamp(0.0, 1.0)
}

/// [`falloff`] of a brush of `hardness` at full strength.
pub(crate) fn fade(d: f64, r: f64, hardness: f64) -> f64 {
    if d >= 1.0 {
        return 0.0;
    }
    let soft = (1.0 - hardness.clamp(0.0, 1.0)).max(MIN_EDGE_SAMPLES / r.max(1.0));
    let t = ((1.0 - d) / soft).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The samples of `terrain` a dab of `brush` may touch (`x0..=x1`,
/// `y0..=y1`), its middle and radius in samples; `None` off the map.
fn dab_area(terrain: &Terrain, brush: &Brush) -> Option<([u32; 4], f64, f64, f64)> {
    if brush.radius <= 0.0 {
        return None;
    }
    let spc = terrain.samples_per_cell as f64;
    let (cx, cy) = (brush.center.x * spc, brush.center.y * spc);
    let r = brush.radius * spc;
    if cx + r < 0.0
        || cy + r < 0.0
        || cx - r > terrain.width as f64
        || cy - r > terrain.height as f64
    {
        return None;
    }
    let clamp = |v: f64, max: u32| v.max(0.0).min(max as f64 - 1.0) as u32;
    let area = [
        clamp((cx - r).floor(), terrain.width),
        clamp((cy - r).floor(), terrain.height),
        clamp((cx + r).ceil(), terrain.width),
        clamp((cy + r).ceil(), terrain.height),
    ];
    Some((area, cx, cy, r))
}

/// A brush stroke on one surface: within it, every sample is covered as
/// much as the strongest dab over it, not as the sum of them, so a stroke
/// has round ends and an even edge however densely it is dabbed (the
/// strength is how much one stroke covers). Inside a transaction the
/// whole stroke is one undo step.
#[derive(Debug)]
pub struct Stroke {
    surface: Surface,
    brush: Brush,
    /// Per touched sample: its weights before the stroke and its cover so far.
    touched: std::collections::HashMap<usize, (Vec<u8>, f64)>,
}

impl Stroke {
    /// Whether the stroke erases.
    pub fn erases(&self) -> bool {
        self.brush.erase
    }

    /// Paints on with `strength` (0 to 1), e.g. a pen's pressure times the
    /// brush's: the samples already covered keep what they got.
    pub fn set_strength(&mut self, strength: f64) {
        self.brush.strength = strength.clamp(0.0, 1.0);
    }

    /// A stroke of `brush` (its center is ignored) on `surface`.
    pub fn new(surface: Surface, brush: Brush) -> Self {
        Self {
            surface,
            brush,
            touched: std::collections::HashMap::new(),
        }
    }

    /// Dabs the brush at `center` (creating the ground terrain if needed).
    pub fn dab(&mut self, editor: &mut SceneEditor, center: Point) -> Result<(), CommandError> {
        if self.brush.erase && editor.scene().surface(self.surface).is_none() {
            return Ok(());
        }
        ensure_terrain(editor, self.surface)?;
        let Some(terrain) = editor.scene().surface(self.surface) else {
            return Ok(());
        };
        let brush = Brush {
            center,
            ..self.brush
        };
        if !brush.erase && brush.slot >= terrain.slot_count() {
            return Ok(());
        }
        let Some(([x0, y0, x1, y1], cx, cy, r)) = dab_area(terrain, &brush) else {
            return Ok(());
        };
        let mut patch = WeightPatch {
            x: x0,
            y: y0,
            width: x1 - x0 + 1,
            height: y1 - y0 + 1,
            slots: terrain.slot_count(),
            weights: Vec::new(),
        }
        .read_from(terrain);
        let mut changed = false;
        for row in 0..patch.height {
            for col in 0..patch.width {
                let (x, y) = (x0 + col, y0 + row);
                let d = (f64::from(x) - cx).hypot(f64::from(y) - cy) / r;
                let f = falloff(&brush, d, r);
                if f <= 0.0 {
                    continue;
                }
                let at = (row * patch.width + col) as usize;
                let sample = terrain.index(x, y);
                let (before, cover) = self
                    .touched
                    .entry(sample)
                    .or_insert_with(|| (patch.sample(at).to_vec(), 0.0));
                if f <= *cover {
                    continue;
                }
                *cover = f;
                let w = patch.sample_mut(at);
                w.copy_from_slice(before);
                if brush.erase {
                    erase(w, f, brush.spare, self.surface == Surface::Ground);
                } else {
                    blend(w, brush.slot, f);
                }
                changed = true;
            }
        }
        if !changed {
            return Ok(());
        }
        editor.execute(&PaintTerrainCommand {
            surface: self.surface,
            patch,
        })
    }
}

/// Creates the ground terrain for the whole map if there is none yet (one
/// undo step); a paint sheet must exist already ([`sheet`] makes one).
pub fn ensure_terrain(editor: &mut SceneEditor, surface: Surface) -> Result<(), CommandError> {
    if editor.scene().surface(surface).is_some() {
        return Ok(());
    }
    if surface != Surface::Ground {
        return Err(CommandError::TerrainMismatch);
    }
    let terrain = Terrain::new(editor.scene().size);
    editor.execute(&SetTerrainCommand {
        surface,
        terrain: Some(terrain),
    })
}

/// The paint sheet on `layer` right above object `above` (`None`: under
/// all the layer's objects), made transparent if there is none yet (one
/// undo step).
pub fn sheet(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    layer: LayerId,
    above: Option<ObjectId>,
) -> Result<PaintId, CommandError> {
    let scene = editor.scene();
    if let Some(p) = scene
        .paints_on(layer)
        .find(|p| p.above == above.filter(|a| on_layer(scene, *a, layer)))
    {
        return Ok(p.id);
    }
    if let Some(a) = above
        && !on_layer(scene, a, layer)
    {
        return Err(CommandError::UnknownObject(a));
    }
    let id = PaintId(ids.next_id());
    let paint = Paint {
        id,
        layer,
        above,
        terrain: Terrain::transparent(scene.size),
    };
    editor.execute(&SetPaintCommand {
        id,
        paint: Some(paint),
        at: None,
    })?;
    Ok(id)
}

/// Whether object `id` is on `layer`.
fn on_layer(scene: &Scene, id: ObjectId, layer: LayerId) -> bool {
    scene.object(id).is_some_and(|o| o.layer == layer)
}

/// Where sheet `paint` lies among its layer's objects: how many of them
/// are drawn before it (0: under all of them, also when its object left
/// the layer).
pub fn position(scene: &Scene, paint: &Paint) -> usize {
    let Some(above) = paint.above else {
        return 0;
    };
    scene
        .objects
        .iter()
        .filter(|o| o.layer == paint.layer)
        .position(|o| o.id == above)
        .map_or(0, |i| i + 1)
}

/// The sheets on `layer` worth drawing, with their [`position`], in
/// drawing order.
pub fn sheets(scene: &Scene, layer: LayerId) -> Vec<(usize, &Paint)> {
    let mut out = sheets_all(scene, layer);
    out.retain(|(_, p)| p.terrain.is_used());
    out
}

/// Every sheet on `layer` (also ones with nothing painted yet), with its
/// [`position`], in drawing order.
pub fn sheets_all(scene: &Scene, layer: LayerId) -> Vec<(usize, &Paint)> {
    let mut out: Vec<(usize, &Paint)> = scene
        .paints_on(layer)
        .map(|p| (position(scene, p), p))
        .collect();
    // Stable: sheets on the same object keep their order.
    out.sort_by_key(|(at, _)| *at);
    out
}

/// Moves sheet `id` one object up (over the next object of its layer) or
/// down. One undo step; `false` if it is at the end already.
pub fn move_sheet(editor: &mut SceneEditor, id: PaintId, up: bool) -> Result<bool, CommandError> {
    let scene = editor.scene();
    let paint = scene.paint(id).ok_or(CommandError::TerrainMismatch)?;
    let objects: Vec<ObjectId> = scene
        .objects
        .iter()
        .filter(|o| o.layer == paint.layer)
        .map(|o| o.id)
        .collect();
    let at = position(scene, paint);
    let to = if up {
        (at + 1).min(objects.len())
    } else {
        at.saturating_sub(1)
    };
    if to == at {
        return Ok(false);
    }
    let mut moved = paint.clone();
    moved.above = to.checked_sub(1).map(|i| objects[i]);
    editor.execute(&SetPaintCommand {
        id,
        paint: Some(moved),
        at: None,
    })?;
    Ok(true)
}

/// Sets slot `slot`'s texture, creating the splat map if needed; the slot
/// after the last one is added.
pub fn set_slot(
    editor: &mut SceneEditor,
    surface: Surface,
    slot: usize,
    texture: Option<ContentHash>,
) -> Result<(), CommandError> {
    ensure_terrain(editor, surface)?;
    let count = editor
        .scene()
        .surface(surface)
        .map_or(0, Terrain::slot_count);
    if slot == count {
        return add_slot(editor, surface, texture).map(|_| ());
    }
    let terrain = editor.scene().surface(surface);
    let scale = terrain
        .and_then(|t| t.scales.get(slot).copied())
        .unwrap_or(1.0);
    let color = terrain.and_then(|t| t.colors.get(slot).copied().flatten());
    editor.execute(&SetTerrainSlotCommand {
        surface,
        slot,
        texture,
        scale,
        color,
    })
}

/// Paints slot `slot` with the plain colour `color` instead of a texture
/// (ADR-0051), creating the splat map if needed; the slot after the last
/// one is added. One undo step.
pub fn set_slot_color(
    editor: &mut SceneEditor,
    surface: Surface,
    slot: usize,
    color: Color,
) -> Result<(), CommandError> {
    // One undo step, unless the caller groups it already.
    let own = !editor.in_transaction();
    if own {
        editor.begin_transaction("terrain colour");
    }
    let result = (|| {
        ensure_terrain(editor, surface)?;
        let count = editor
            .scene()
            .surface(surface)
            .map_or(0, Terrain::slot_count);
        if slot == count {
            add_slot(editor, surface, None)?;
        }
        let scale = editor
            .scene()
            .surface(surface)
            .and_then(|t| t.scales.get(slot).copied())
            .unwrap_or(1.0);
        editor.execute(&SetTerrainSlotCommand {
            surface,
            slot,
            texture: None,
            scale,
            color: Some(color),
        })
    })();
    if own {
        match &result {
            Ok(()) => editor.commit_transaction(),
            Err(_) => {
                let _ = editor.rollback_transaction();
            }
        }
    }
    result
}

/// Adds a slot with `texture` after the others (creating the splat map if
/// needed). One undo step; returns its index.
pub fn add_slot(
    editor: &mut SceneEditor,
    surface: Surface,
    texture: Option<ContentHash>,
) -> Result<usize, CommandError> {
    let scene = editor.scene();
    let terrain = match scene.surface(surface) {
        Some(t) => t
            .with_slot_added(texture, 1.0)
            .ok_or(CommandError::TerrainMismatch)?,
        // A new ground terrain's first slot is the one added.
        None if surface == Surface::Ground => {
            let mut t = Terrain::new(scene.size);
            t.slots[0] = texture;
            t
        }
        None => return Err(CommandError::TerrainMismatch),
    };
    let index = terrain.slot_count() - 1;
    editor.execute(&SetTerrainCommand {
        surface,
        terrain: Some(terrain),
    })?;
    Ok(index)
}

/// Removes slot `slot`: on the ground what was painted with it goes to the
/// base slot, on a layer it disappears. The last slot stays. One undo step.
pub fn remove_slot(
    editor: &mut SceneEditor,
    surface: Surface,
    slot: usize,
) -> Result<(), CommandError> {
    let terrain = editor
        .scene()
        .surface(surface)
        .and_then(|t| match surface {
            Surface::Ground => t.with_slot_removed(slot),
            Surface::Paint(_) => t.with_slot_dropped(slot),
        })
        .ok_or(CommandError::TerrainMismatch)?;
    editor.execute(&SetTerrainCommand {
        surface,
        terrain: Some(terrain),
    })
}

/// Removes paint sheet `id` (one undo step); `false` if there is none.
pub fn remove_paint(editor: &mut SceneEditor, id: PaintId) -> Result<bool, CommandError> {
    if editor.scene().paint(id).is_none() {
        return Ok(false);
    }
    editor.execute(&SetPaintCommand {
        id,
        paint: None,
        at: None,
    })?;
    Ok(true)
}

/// The weights of the samples under `brush` after one dab on `surface`'s
/// `terrain`, as a patch; `None` if the brush misses the terrain.
pub fn dab(terrain: &Terrain, surface: Surface, brush: Brush) -> Option<WeightPatch> {
    if brush.slot >= terrain.slot_count() {
        return None;
    }
    let ([x0, y0, x1, y1], cx, cy, r) = dab_area(terrain, &brush)?;
    let mut patch = WeightPatch {
        x: x0,
        y: y0,
        width: x1 - x0 + 1,
        height: y1 - y0 + 1,
        slots: terrain.slot_count(),
        weights: Vec::new(),
    };
    patch = patch.read_from(terrain);
    for row in 0..patch.height {
        for col in 0..patch.width {
            let (x, y) = ((x0 + col) as f64, (y0 + row) as f64);
            let f = falloff(&brush, (x - cx).hypot(y - cy) / r, r);
            if f <= 0.0 {
                continue;
            }
            let w = patch.sample_mut((row * patch.width + col) as usize);
            if brush.erase {
                erase(w, f, brush.spare, surface == Surface::Ground);
            } else {
                blend(w, brush.slot, f);
            }
        }
    }
    Some(patch)
}

/// Takes `f` (0..=1) of every slot's weight in `w` away, except the slots
/// in `spare` (see [`Brush::spare`]): their share goes to the spared slots
/// in proportion to their weights; where none has any, to the base (slot 0)
/// if `base_fills` and it is spared; else it's gone (transparent).
pub(crate) fn erase(w: &mut [u8], f: f64, spare: u32, base_fills: bool) {
    let spared = |i: usize| i < 32 && spare & (1 << i) != 0;
    let mut freed = 0.0;
    for (i, v) in w.iter_mut().enumerate() {
        if !spared(i) {
            let x = f64::from(*v);
            let left = (x * (1.0 - f)).round();
            freed += x - left;
            *v = left as u8;
        }
    }
    if spare == 0 || freed <= 0.0 {
        return;
    }
    let others: f64 = (0..w.len())
        .filter(|i| spared(*i))
        .map(|i| f64::from(w[i]))
        .sum();
    if others > 0.0 {
        let room = 255.0 - w.iter().map(|v| f64::from(*v)).sum::<f64>();
        let freed = freed.min(room.max(0.0));
        for i in (0..w.len()).filter(|i| spared(*i)) {
            let x = f64::from(w[i]);
            w[i] = (x + freed * x / others).round().clamp(0.0, 255.0) as u8;
        }
    } else if base_fills && spared(0) {
        w[0] = (f64::from(w[0]) + freed).round().clamp(0.0, 255.0) as u8;
    }
}

/// Moves weights `w` towards `slot` by `f` (0..=1): every weight keeps
/// `1 - f` of itself and the slot gains `f` of full cover, so the sum (the
/// cover, ADR-0045) moves by `f` towards 255 too: full stays full, a
/// transparent sample (paint sheets start so) gets just `f` of cover.
pub(crate) fn blend(w: &mut [u8], slot: usize, f: f64) {
    let before: f64 = w.iter().map(|v| f64::from(*v)).sum();
    let target = (before * (1.0 - f) + 255.0 * f).round().clamp(0.0, 255.0) as i32;
    let mut sum = 0i32;
    for (i, v) in w.iter_mut().enumerate() {
        let mut x = f64::from(*v) * (1.0 - f);
        if i == slot {
            x += 255.0 * f;
        }
        *v = x.round().clamp(0.0, 255.0) as u8;
        sum += i32::from(*v);
    }
    // Put the rounding error on the painted slot.
    w[slot] = (i32::from(w[slot]) + target - sum).clamp(0, 255) as u8;
}

/// Paints one dab on `surface` (within a transaction: part of the stroke).
pub fn paint(editor: &mut SceneEditor, surface: Surface, brush: Brush) -> Result<(), CommandError> {
    if brush.erase && editor.scene().surface(surface).is_none() {
        return Ok(());
    }
    ensure_terrain(editor, surface)?;
    let Some(patch) = editor
        .scene()
        .surface(surface)
        .and_then(|t| dab(t, surface, brush))
    else {
        return Ok(());
    };
    editor.execute(&PaintTerrainCommand { surface, patch })
}

/// Normalized weights (0..=1, one per slot) of the terrain at world
/// position `p`, bilinearly interpolated between samples.
pub fn weights_at(terrain: &Terrain, p: Point) -> Vec<f32> {
    let mut out = vec![0.0; terrain.slot_count()];
    weights_into(terrain, p, &mut out);
    out
}

/// [`weights_at`] into `out` (one per slot), without allocating.
pub fn weights_into(terrain: &Terrain, p: Point, out: &mut [f32]) {
    let spc = terrain.samples_per_cell as f64;
    let x = (p.x * spc).clamp(0.0, (terrain.width - 1) as f64);
    let y = (p.y * spc).clamp(0.0, (terrain.height - 1) as f64);
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = (
        (x0 + 1).min(terrain.width - 1),
        (y0 + 1).min(terrain.height - 1),
    );
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let w = |x, y| terrain.sample(terrain.index(x, y));
    let (a, b, c, d) = (w(x0, y0), w(x1, y0), w(x0, y1), w(x1, y1));
    for (i, o) in out.iter_mut().enumerate().take(terrain.slot_count()) {
        let v = |s: &[u8]| f32::from(s[i]) / 255.0;
        let top = v(a) + (v(b) - v(a)) * fx;
        let bottom = v(c) + (v(d) - v(c)) * fx;
        *o = top + (bottom - top) * fy;
    }
}

/// Alpha from which a pixel counts as part of the picture.
const VISIBLE_ALPHA: u8 = 24;

/// The part of `image` that is visible, as image coordinates (u0, v0, u1,
/// v1 in 0..=1): without the transparent border objects have, so they
/// tile without gaps when used as terrain (terrain textures fill their
/// image and stay whole). The whole image if nothing is visible.
pub fn visible_part(image: &DecodedImage) -> [f64; 4] {
    let (w, h) = (image.width as usize, image.height as usize);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if image.rgba[(y * w + x) * 4 + 3] >= VISIBLE_ALPHA {
                x0 = x0.min(x);
                x1 = x1.max(x + 1);
                y0 = y0.min(y);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return [0.0, 0.0, 1.0, 1.0];
    }
    [
        x0 as f64 / w as f64,
        y0 as f64 / h as f64,
        x1 as f64 / w as f64,
        y1 as f64 / h as f64,
    ]
}

/// Whether the scene's terrain is worth drawing.
pub fn drawn(scene: &Scene) -> Option<&Terrain> {
    scene.terrain.as_ref().filter(|t| t.is_used())
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::geometry::Transform;

    use super::*;
    use crate::{
        document::{Document, new_scene, place_object},
        ports::SequentialIdGenerator,
        selection::{Selection, delete_selection},
    };

    fn texture() -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", "e".repeat(64))).unwrap()
    }

    #[test]
    fn erasing_all_slots_makes_it_transparent() {
        let mut w = [200, 55, 0];
        erase(&mut w, 0.5, 0, true);
        assert_eq!(w, [100, 28, 0], "every slot loses half; nothing fills in");
    }

    #[test]
    fn erasing_chosen_slots_lets_the_others_fill_in() {
        // Grass (base) and cobbles; erase only the cobbles.
        let mut w = [155, 100, 0];
        erase(&mut w, 0.5, !0b010, true);
        assert_eq!(w[1], 50);
        assert_eq!(
            w.iter().map(|v| u32::from(*v)).sum::<u32>(),
            255,
            "still full"
        );
        // Two spared slots share in proportion to their weights (150 : 45).
        let mut w = [0, 60, 150, 45];
        erase(&mut w, 1.0, 0b1101, false);
        assert_eq!(w, [0, 0, 196, 59]);
    }

    #[test]
    fn where_nothing_else_is_the_base_fills_in_on_the_ground_only() {
        let mut ground = [0, 255, 0];
        erase(&mut ground, 1.0, !0b010, true);
        assert_eq!(ground, [255, 0, 0], "the background shows");
        let mut sheet = [0, 255, 0];
        erase(&mut sheet, 1.0, !0b010, false);
        assert_eq!(sheet, [0, 0, 0], "a sheet gets transparent");
        // Erasing the base itself never fills it back in.
        let mut base = [255, 0, 0];
        erase(&mut base, 1.0, !0b001, true);
        assert_eq!(base, [0, 0, 0]);
    }

    #[test]
    fn blending_keeps_the_sum() {
        for f in [0.0, 0.1, 0.37, 0.5, 0.99, 1.0] {
            let mut w = [200, 30, 25, 0];
            blend(&mut w, 2, f);
            assert_eq!(w.iter().map(|v| *v as u32).sum::<u32>(), 255, "{f}: {w:?}");
        }
        let mut w = [255, 0, 0, 0, 0, 0];
        blend(&mut w, 5, 1.0);
        assert_eq!(w, [0, 0, 0, 0, 0, 255], "any number of slots");
        // A transparent sample (a paint sheet) gets only the dab's cover,
        // so a sheet's brush edge stays soft instead of jumping to full.
        let mut w = [0];
        blend(&mut w, 0, 0.3);
        assert_eq!(w, [77]);
        let mut w = [0, 0];
        blend(&mut w, 1, 0.5);
        assert_eq!(w, [0, 128]);
    }

    #[test]
    fn a_stroke_paints_softly_and_is_one_undo_step() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        set_slot(doc.editor_mut(), Surface::Ground, 1, Some(texture())).unwrap();
        let editor = doc.editor_mut();
        editor.begin_transaction("paint terrain");
        for x in [5.0, 5.5, 6.0] {
            let brush = Brush {
                center: Point::new(x, 5.0),
                radius: 1.0,
                slot: 1,
                strength: 1.0,
                erase: false,
                spare: 0,
                hardness: 0.0,
            };
            paint(editor, Surface::Ground, brush).unwrap();
        }
        editor.commit_transaction();
        let t = doc.scene().terrain.as_ref().unwrap();
        let center = weights_at(t, Point::new(5.5, 5.0));
        assert!(center[1] > 0.99, "{center:?}");
        let edge = weights_at(t, Point::new(5.5, 5.9));
        assert!(edge[1] > 0.0 && edge[1] < 0.5, "soft edge: {edge:?}");
        assert_eq!(weights_at(t, Point::new(10.0, 10.0))[0], 1.0, "untouched");

        assert_eq!(doc.editor().undo_label(), Some("paint terrain"));
        doc.editor_mut().undo().unwrap();
        let t = doc.scene().terrain.as_ref().unwrap();
        assert_eq!(
            weights_at(t, Point::new(5.5, 5.0))[0],
            1.0,
            "one undo reverts the stroke"
        );
    }

    #[test]
    fn slots_are_added_beyond_four_and_removed() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        for slot in 0..6 {
            set_slot(doc.editor_mut(), Surface::Ground, slot, Some(texture())).unwrap();
        }
        assert_eq!(doc.scene().terrain.as_ref().unwrap().slot_count(), 6);
        let brush = Brush {
            center: Point::new(5.0, 5.0),
            radius: 1.0,
            slot: 5,
            strength: 1.0,
            erase: false,
            spare: 0,
            hardness: 0.0,
        };
        paint(doc.editor_mut(), Surface::Ground, brush).unwrap();
        let t = doc.scene().terrain.as_ref().unwrap();
        assert!(
            weights_at(t, Point::new(5.0, 5.0))[5] > 0.99,
            "slot 6 paints"
        );
        remove_slot(doc.editor_mut(), Surface::Ground, 5).unwrap();
        let t = doc.scene().terrain.as_ref().unwrap();
        assert_eq!(t.slot_count(), 5);
        assert!(
            weights_at(t, Point::new(5.0, 5.0))[0] > 0.99,
            "back to the base"
        );
        doc.editor_mut().undo().unwrap();
        assert_eq!(doc.scene().terrain.as_ref().unwrap().slot_count(), 6);
        assert!(
            set_slot(doc.editor_mut(), Surface::Ground, 9, None).is_err(),
            "no gaps"
        );
    }

    #[test]
    fn the_visible_part_leaves_out_a_transparent_border() {
        // 4 × 2 px, only the middle two columns visible.
        let mut rgba = vec![0u8; 4 * 2 * 4];
        for y in 0..2 {
            for x in 1..3 {
                rgba[(y * 4 + x) * 4 + 3] = 255;
            }
        }
        let image = DecodedImage {
            width: 4,
            height: 2,
            rgba,
        };
        assert_eq!(visible_part(&image), [0.25, 0.0, 0.75, 1.0]);
        let empty = DecodedImage {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        };
        assert_eq!(visible_part(&empty), [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn a_slot_can_be_a_plain_colour() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let before = doc.scene().clone();
        let red = Color::rgb(200, 30, 30);
        set_slot_color(doc.editor_mut(), Surface::Ground, 1, red).unwrap();
        let t = doc.scene().terrain.as_ref().unwrap();
        assert_eq!(
            (t.slot_count(), t.colors[1], &t.slots[1]),
            (2, Some(red), &None)
        );
        assert!(t.is_used(), "a colour alone is drawn");
        doc.editor_mut().undo().unwrap();
        assert_eq!(doc.scene(), &before, "one undo step");
    }

    #[test]
    fn brushes_off_the_map_do_nothing() {
        let t = Terrain::new(Point::new(4.0, 4.0));
        let brush = Brush {
            center: Point::new(-5.0, -5.0),
            radius: 1.0,
            slot: 1,
            strength: 1.0,
            erase: false,
            spare: 0,
            hardness: 0.0,
        };
        assert!(dab(&t, Surface::Ground, brush).is_none());
    }

    #[test]
    fn sheets_lie_above_their_object_move_along_the_order_and_fall_back_under_all() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let layer = doc.object_layer().unwrap();
        let place = |doc: &mut Document, ids: &mut SequentialIdGenerator, x: f64| {
            place_object(
                doc.editor_mut(),
                ids,
                layer,
                texture(),
                Transform::at(Point::new(x, 1.0)),
                Default::default(),
            )
            .unwrap()
        };
        let (a, b) = (
            place(&mut doc, &mut ids, 1.0),
            place(&mut doc, &mut ids, 2.0),
        );
        let id = sheet(doc.editor_mut(), &mut ids, layer, Some(a)).unwrap();
        assert_eq!(
            sheet(doc.editor_mut(), &mut ids, layer, Some(a)).unwrap(),
            id,
            "the same sheet again"
        );
        let at = |doc: &Document| position(doc.scene(), doc.scene().paint(id).unwrap());
        assert_eq!(at(&doc), 1, "over a, under b");
        assert!(move_sheet(doc.editor_mut(), id, true).unwrap());
        assert_eq!(doc.scene().paint(id).unwrap().above, Some(b));
        assert!(
            !move_sheet(doc.editor_mut(), id, true).unwrap(),
            "on top already"
        );
        assert!(move_sheet(doc.editor_mut(), id, false).unwrap());
        assert!(move_sheet(doc.editor_mut(), id, false).unwrap());
        assert_eq!(doc.scene().paint(id).unwrap().above, None, "under all");
        // Nothing painted yet: not drawn.
        assert!(sheets(doc.scene(), layer).is_empty());
        set_slot_color(doc.editor_mut(), Surface::Paint(id), 0, Color::rgb(9, 9, 9)).unwrap();
        assert_eq!(sheets(doc.scene(), layer).len(), 1);
        // Deleting the object a sheet lies on moves it to the one below.
        move_sheet(doc.editor_mut(), id, true).unwrap();
        move_sheet(doc.editor_mut(), id, true).unwrap();
        assert_eq!(doc.scene().paint(id).unwrap().above, Some(b));
        let mut selection = Selection::default();
        selection.set([b]);
        delete_selection(doc.editor_mut(), &mut selection).unwrap();
        assert_eq!(doc.scene().paint(id).unwrap().above, Some(a));
        assert!(doc.editor_mut().undo().unwrap());
        assert_eq!(
            doc.scene().paint(id).unwrap().above,
            Some(b),
            "one undo step"
        );
        assert!(remove_paint(doc.editor_mut(), id).unwrap());
        assert!(doc.scene().paints.is_empty());
    }

    #[test]
    fn a_stroke_covers_by_its_strongest_dab_so_its_ends_are_round() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        set_slot(doc.editor_mut(), Surface::Ground, 1, Some(texture())).unwrap();
        let brush = Brush {
            center: Point::default(),
            radius: 2.0,
            slot: 1,
            strength: 1.0,
            erase: false,
            spare: 0,
            hardness: HARDNESS,
        };
        let editor = doc.editor_mut();
        editor.begin_transaction("paint terrain");
        let mut stroke = Stroke::new(Surface::Ground, brush);
        // Densely dabbed along y = 10, from x = 5 to x = 15.
        for i in 0..=40 {
            stroke
                .dab(editor, Point::new(5.0 + f64::from(i) * 0.25, 10.0))
                .unwrap();
        }
        editor.commit_transaction();
        let t = doc.scene().terrain.as_ref().unwrap();
        let at = |x, y| weights_at(t, Point::new(x, y))[1];
        // As far out from the line's side as from its end: the same cover.
        let (side, end) = (at(10.0, 11.5), at(16.5, 10.0));
        assert!((side - end).abs() < 0.05, "round: side {side}, end {end}");
        assert!(side > 0.05 && side < 0.9, "a soft edge: {side}");
        assert!(at(10.0, 10.0) > 0.99, "the middle is covered");
        assert_eq!(doc.editor().undo_label(), Some("paint terrain"));
    }

    #[test]
    fn strength_is_how_much_one_stroke_covers() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        set_slot(doc.editor_mut(), Surface::Ground, 1, Some(texture())).unwrap();
        let brush = Brush {
            center: Point::default(),
            radius: 2.0,
            slot: 1,
            strength: 0.4,
            erase: false,
            spare: 0,
            hardness: 1.0,
        };
        let mut stroke = Stroke::new(Surface::Ground, brush);
        for _ in 0..10 {
            stroke.dab(doc.editor_mut(), Point::new(8.0, 8.0)).unwrap();
        }
        let w = weights_at(doc.scene().terrain.as_ref().unwrap(), Point::new(8.0, 8.0))[1];
        assert!(
            (w - 0.4).abs() < 0.02,
            "dabbing on the spot doesn't add up: {w}"
        );
    }

    #[test]
    fn a_stroke_on_a_sheet_has_a_soft_edge() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let layer = doc.object_layer().unwrap();
        let id = sheet(doc.editor_mut(), &mut ids, layer, None).unwrap();
        let surface = Surface::Paint(id);
        set_slot_color(doc.editor_mut(), surface, 0, Color::rgb(0, 0, 0)).unwrap();
        let brush = Brush {
            center: Point::default(),
            radius: 3.0,
            slot: 0,
            strength: 1.0,
            erase: false,
            spare: 0,
            hardness: 0.0,
        };
        let mut stroke = Stroke::new(surface, brush);
        stroke
            .dab(doc.editor_mut(), Point::new(10.0, 10.0))
            .unwrap();
        let t = &doc.scene().paint(id).unwrap().terrain;
        let cover = |x: f64| weights_at(t, Point::new(x, 10.0))[0];
        assert!(cover(10.0) > 0.99, "the middle");
        // Halfway out the cover is about half, falling off towards the rim.
        let (half, rim) = (cover(11.5), cover(12.8));
        assert!((0.35..0.65).contains(&half), "soft: {half}");
        assert!(rim < 0.05, "fading out: {rim}");
    }
}
