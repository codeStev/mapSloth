//! Objects as Foundry tiles (ADR-0084): one tile document per object on a
//! tile layer, its image shared by every object of the same look.

use std::collections::HashMap;

use mapsloth_application::{bake::LevelBake, tiles::Tile};
use serde_json::{Value, json};

use crate::scene::level_doc_id;

/// Tile documents for `tiles`, with image sources by key (`srcs`); the
/// levels give the pixels per cell and each level's floor elevation.
/// Tiles whose image or level is missing are left out.
pub fn tile_docs(
    tiles: &[Tile],
    levels: &[LevelBake],
    srcs: &HashMap<String, String>,
) -> Vec<Value> {
    let Some(first) = levels.first() else {
        return Vec::new();
    };
    let ppc = f64::from(first.baked.pixels_per_cell);
    tiles
        .iter()
        .filter_map(|t| {
            let src = srcs.get(&t.key)?;
            let level = levels.iter().find(|l| l.info.id == t.level)?;
            let (w, h) = ((t.size.x * ppc).round(), (t.size.y * ppc).round());
            Some(json!({
                // Foundry: x and y are the unrotated rectangle's corner,
                // turned about its middle, clockwise like MapSloth.
                "x": (t.center.x * ppc - w / 2.0).round(),
                "y": (t.center.y * ppc - h / 2.0).round(),
                "width": w.max(1.0),
                "height": h.max(1.0),
                "rotation": t.rotation,
                "texture": {
                    "src": src,
                    "scaleX": if t.mirror { -1 } else { 1 },
                    "scaleY": 1,
                },
                "alpha": t.alpha.clamp(0.0, 1.0),
                "hidden": t.hidden,
                // On its level's floor: above the level image, below tokens.
                "elevation": level.info.elevation,
                "levels": [level_doc_id(t.level)],
                "sort": t.sort,
            }))
        })
        .collect()
}
