//! Use case: painting terrain (Terrain tool). A brush dab moves the
//! weights of the samples under it towards one slot, with a soft edge
//! (weights add up to 255; erasing lowers them, ADR-0045). Slots can be
//! added and removed (ADR-0049). Every use case works on a [`Surface`]:
//! the level's ground terrain or a layer's paint, which starts transparent
//! and loses what a removed slot painted (ADR-0056).

use mapsloth_domain::{
    color::Color,
    command::{CommandError, PaintTerrainCommand, SetTerrainCommand, SetTerrainSlotCommand},
    geometry::Point,
    id::LayerId,
    scene::{ContentHash, Scene},
    terrain::{Surface, Terrain, WeightPatch},
};

use crate::{editor::SceneEditor, ports::DecodedImage};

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
    /// Erases instead: lowers every slot's weight, so the terrain gets
    /// transparent (weights summing to less than full let what's below
    /// show through); `slot` is ignored.
    pub erase: bool,
}

/// A new splat map for `surface`: the ground starts covered by its first
/// slot, a layer's paint transparent.
fn fresh(scene: &Scene, surface: Surface) -> Terrain {
    match surface {
        Surface::Ground => Terrain::new(scene.size),
        Surface::Layer(_) => Terrain::transparent(scene.size),
    }
}

/// Creates the splat map of `surface` for the whole map if there is none
/// yet (one undo step).
pub fn ensure_terrain(editor: &mut SceneEditor, surface: Surface) -> Result<(), CommandError> {
    if editor.scene().surface(surface).is_some() {
        return Ok(());
    }
    let terrain = fresh(editor.scene(), surface);
    editor.execute(&SetTerrainCommand {
        surface,
        terrain: Some(terrain),
    })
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
        // A new splat map's first slot is the one added.
        None => {
            let mut t = fresh(scene, surface);
            t.slots[0] = texture;
            t
        }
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
            Surface::Layer(_) => t.with_slot_dropped(slot),
        })
        .ok_or(CommandError::TerrainMismatch)?;
    editor.execute(&SetTerrainCommand {
        surface,
        terrain: Some(terrain),
    })
}

/// Removes the paint on layer `layer` (one undo step); `false` if it has none.
pub fn remove_paint(editor: &mut SceneEditor, layer: LayerId) -> Result<bool, CommandError> {
    if editor.scene().paint(layer).is_none() {
        return Ok(false);
    }
    editor.execute(&SetTerrainCommand {
        surface: Surface::Layer(layer),
        terrain: None,
    })?;
    Ok(true)
}

/// The weights of the samples under `brush` after one dab, as a patch;
/// `None` if the brush misses the terrain.
pub fn dab(terrain: &Terrain, brush: Brush) -> Option<WeightPatch> {
    if brush.slot >= terrain.slot_count() || brush.radius <= 0.0 {
        return None;
    }
    let spc = terrain.samples_per_cell as f64;
    let (cx, cy) = (brush.center.x * spc, brush.center.y * spc);
    let r = brush.radius * spc;
    let clamp = |v: f64, max: u32| v.max(0.0).min(max as f64 - 1.0) as u32;
    let (x0, x1) = (
        clamp((cx - r).floor(), terrain.width),
        clamp((cx + r).ceil(), terrain.width),
    );
    let (y0, y1) = (
        clamp((cy - r).floor(), terrain.height),
        clamp((cy + r).ceil(), terrain.height),
    );
    if cx + r < 0.0
        || cy + r < 0.0
        || cx - r > terrain.width as f64
        || cy - r > terrain.height as f64
    {
        return None;
    }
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
            let d = (x - cx).hypot(y - cy) / r;
            if d >= 1.0 {
                continue;
            }
            // Smooth falloff: full strength in the middle, soft edge.
            let t = 1.0 - d;
            let f = (t * t * (3.0 - 2.0 * t) * brush.strength).clamp(0.0, 1.0);
            let w = patch.sample_mut((row * patch.width + col) as usize);
            if brush.erase {
                for v in w.iter_mut() {
                    *v = (f64::from(*v) * (1.0 - f)).round() as u8;
                }
            } else {
                blend(w, brush.slot, f);
            }
        }
    }
    Some(patch)
}

/// Moves weights `w` towards `slot` by `f` (0..=1), keeping the sum at 255.
fn blend(w: &mut [u8], slot: usize, f: f64) {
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
    w[slot] = (i32::from(w[slot]) + 255 - sum).clamp(0, 255) as u8;
}

/// Paints one dab on `surface` (within a transaction: part of the stroke).
pub fn paint(editor: &mut SceneEditor, surface: Surface, brush: Brush) -> Result<(), CommandError> {
    if brush.erase && editor.scene().surface(surface).is_none() {
        return Ok(());
    }
    ensure_terrain(editor, surface)?;
    let Some(patch) = editor.scene().surface(surface).and_then(|t| dab(t, brush)) else {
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

/// The paint on layer `layer`, if it is worth drawing.
pub fn drawn_paint(scene: &Scene, layer: LayerId) -> Option<&Terrain> {
    scene.paint(layer).filter(|t| t.is_used())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::{Document, new_scene},
        ports::SequentialIdGenerator,
    };

    fn texture() -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", "e".repeat(64))).unwrap()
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
        };
        assert!(dab(&t, brush).is_none());
    }
}
