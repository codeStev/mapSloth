//! Use case: painting terrain (Terrain tool). A brush dab moves the
//! weights of the samples under it towards one slot, with a soft edge;
//! weights always add up to 255.

use mapsloth_domain::{
    command::{CommandError, PaintTerrainCommand, SetTerrainCommand, SetTerrainSlotCommand},
    geometry::Point,
    scene::{ContentHash, Scene},
    terrain::{SLOTS, Terrain, WeightPatch},
};

use crate::editor::SceneEditor;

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

/// Creates terrain for the whole map if there is none yet (one undo step).
pub fn ensure_terrain(editor: &mut SceneEditor) -> Result<(), CommandError> {
    if editor.scene().terrain.is_some() {
        return Ok(());
    }
    let terrain = Terrain::new(editor.scene().size);
    editor.execute(&SetTerrainCommand {
        terrain: Some(terrain),
    })
}

/// Sets slot `slot`'s texture, creating the terrain if needed.
pub fn set_slot(
    editor: &mut SceneEditor,
    slot: usize,
    texture: Option<ContentHash>,
) -> Result<(), CommandError> {
    ensure_terrain(editor)?;
    let scale = editor
        .scene()
        .terrain
        .as_ref()
        .and_then(|t| t.scales.get(slot).copied())
        .unwrap_or(1.0);
    editor.execute(&SetTerrainSlotCommand {
        slot,
        texture,
        scale,
    })
}

/// The weights of the samples under `brush` after one dab, as a patch;
/// `None` if the brush misses the terrain.
pub fn dab(terrain: &Terrain, brush: Brush) -> Option<WeightPatch> {
    if brush.slot >= SLOTS || brush.radius <= 0.0 {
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
            let w = &mut patch.weights[(row * patch.width + col) as usize];
            *w = if brush.erase {
                w.map(|v| (f64::from(v) * (1.0 - f)).round() as u8)
            } else {
                blend(*w, brush.slot, f)
            };
        }
    }
    Some(patch)
}

/// Moves weights `w` towards `slot` by `f` (0..=1), keeping the sum at 255.
fn blend(w: [u8; SLOTS], slot: usize, f: f64) -> [u8; SLOTS] {
    let mut out = [0f64; SLOTS];
    for (i, v) in w.iter().enumerate() {
        out[i] = *v as f64 * (1.0 - f);
    }
    out[slot] += 255.0 * f;
    // Round, then put the rounding error on the painted slot.
    let mut rounded = out.map(|v| v.round().clamp(0.0, 255.0) as i32);
    let sum: i32 = rounded.iter().sum();
    rounded[slot] = (rounded[slot] + 255 - sum).clamp(0, 255);
    rounded.map(|v| v as u8)
}

/// Paints one dab (within a transaction: part of the stroke).
pub fn paint(editor: &mut SceneEditor, brush: Brush) -> Result<(), CommandError> {
    if brush.erase && editor.scene().terrain.is_none() {
        return Ok(());
    }
    ensure_terrain(editor)?;
    let Some(patch) = editor.scene().terrain.as_ref().and_then(|t| dab(t, brush)) else {
        return Ok(());
    };
    editor.execute(&PaintTerrainCommand { patch })
}

/// Normalized weights (0..=1) of the terrain at world position `p`,
/// bilinearly interpolated between samples.
pub fn weights_at(terrain: &Terrain, p: Point) -> [f32; SLOTS] {
    let spc = terrain.samples_per_cell as f64;
    let x = (p.x * spc).clamp(0.0, (terrain.width - 1) as f64);
    let y = (p.y * spc).clamp(0.0, (terrain.height - 1) as f64);
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = (
        (x0 + 1).min(terrain.width - 1),
        (y0 + 1).min(terrain.height - 1),
    );
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let w = |x, y| terrain.weights[terrain.index(x, y)].map(|v| v as f32 / 255.0);
    let (a, b, c, d) = (w(x0, y0), w(x1, y0), w(x0, y1), w(x1, y1));
    let mut out = [0.0; SLOTS];
    for i in 0..SLOTS {
        let top = a[i] + (b[i] - a[i]) * fx;
        let bottom = c[i] + (d[i] - c[i]) * fx;
        out[i] = top + (bottom - top) * fy;
    }
    out
}

/// Whether the scene's terrain is worth drawing.
pub fn drawn(scene: &Scene) -> Option<&Terrain> {
    scene.terrain.as_ref().filter(|t| t.is_used())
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
            let w = blend([200, 30, 25, 0], 2, f);
            assert_eq!(w.iter().map(|v| *v as u32).sum::<u32>(), 255, "{f}: {w:?}");
        }
        assert_eq!(blend([255, 0, 0, 0], 1, 1.0), [0, 255, 0, 0]);
    }

    #[test]
    fn a_stroke_paints_softly_and_is_one_undo_step() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        set_slot(doc.editor_mut(), 1, Some(texture())).unwrap();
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
            paint(editor, brush).unwrap();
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
