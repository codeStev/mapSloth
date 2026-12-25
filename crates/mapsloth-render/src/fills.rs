//! Floor fills → triangles with tiling parameters. Pure, so it's testable
//! without a GPU.

use mapsloth_application::{
    fluids::FluidField,
    paths::{self, StripVertex},
    ports::AssetLookup,
    walls::{self, WallArt},
};
use mapsloth_domain::{
    fluid::FluidKind,
    geometry::Point,
    id::LayerId,
    path::Path,
    scene::{ContentHash, Layer, Scene},
};

use crate::instances::{Slot, placeholder_color};

/// Floats per fill vertex: world position (2), texture UV min (2) and size
/// (2) of the slot, tile size in grid units (2), texture layer (1, `-1` =
/// not loaded yet), premultiplied RGBA multiplier (4), the texture's turn
/// (radians clockwise, 1) and brightness (1).
pub const FLOATS_PER_VERTEX: usize = 15;

/// Vertex data (triangles) for every fill on a visible layer, bottom to top.
pub fn fill_vertices(
    scene: &Scene,
    layer: &Layer,
    assets: &dyn AssetLookup,
    slot: &dyn Fn(&ContentHash) -> Option<Slot>,
) -> Vec<f32> {
    let mut out = Vec::new();
    if !layer.visible {
        return out;
    }
    for fill in scene.fills.iter().filter(|f| f.layer == layer.id) {
        let opacity = layer.opacity as f32;
        let base = assets.base_size(&fill.texture);
        let tile = [
            (base.x * fill.scale).max(0.01) as f32,
            (base.y * fill.scale).max(0.01) as f32,
        ];
        let (uv_min, uv_size, layer, rgb) = match slot(&fill.texture) {
            Some(s) => {
                let tint = fill
                    .tint
                    .map_or([1.0; 4], |c| [c.r, c.g, c.b, c.a].map(|v| v as f32 / 255.0));
                (
                    s.uv_min,
                    [s.uv_max[0] - s.uv_min[0], s.uv_max[1] - s.uv_min[1]],
                    s.layer,
                    [tint[0], tint[1], tint[2], tint[3]],
                )
            }
            None => {
                let [r, g, b] = placeholder_color(&fill.texture);
                ([0.0; 2], [1.0; 2], -1.0, [r, g, b, 0.6])
            }
        };
        let a = rgb[3] * opacity;
        let color = [rgb[0] * a, rgb[1] * a, rgb[2] * a, a];
        let turn = fill.rotation.to_radians() as f32;
        let light = 1.0 - fill.shade.clamp(0.0, 1.0) as f32;
        for p in triangulate(&fill.polygon) {
            out.extend_from_slice(&[
                p.x as f32, p.y as f32, uv_min[0], uv_min[1], uv_size[0], uv_size[1], tile[0],
                tile[1], layer, color[0], color[1], color[2], color[3], turn, light,
            ]);
        }
    }
    out
}

/// Triangles (three points each) covering a simple polygon in either
/// winding, by ear clipping. Degenerate input gives fewer or no triangles.
pub fn triangulate(polygon: &[Point]) -> Vec<Point> {
    let mut points: Vec<Point> = polygon.to_vec();
    // Drop a closing point that repeats the first.
    if points.len() > 3 && points.first() == points.last() {
        points.pop();
    }
    let mut out = Vec::with_capacity(points.len().saturating_sub(2) * 3);
    if points.len() < 3 {
        return out;
    }
    // Work counter-clockwise in a y-down system means positive signed area here.
    if signed_area(&points) < 0.0 {
        points.reverse();
    }
    let mut idx: Vec<usize> = (0..points.len()).collect();
    let mut guard = 0;
    while idx.len() > 3 && guard < points.len() * points.len() {
        guard += 1;
        let n = idx.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (
                points[idx[(i + n - 1) % n]],
                points[idx[i]],
                points[idx[(i + 1) % n]],
            );
            cross(a, b, c) > 1e-12
                && !idx.iter().any(|&j| {
                    let p = points[j];
                    p != a && p != b && p != c && in_triangle(p, a, b, c)
                })
        });
        let Some(i) = ear else {
            break;
        };
        let n = idx.len();
        out.extend([
            points[idx[(i + n - 1) % n]],
            points[idx[i]],
            points[idx[(i + 1) % n]],
        ]);
        idx.remove(i);
    }
    if idx.len() == 3 {
        out.extend(idx.iter().map(|&i| points[i]));
    }
    out
}

fn signed_area(points: &[Point]) -> f64 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f64>()
        / 2.0
}

fn cross(a: Point, b: Point, c: Point) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn in_triangle(p: Point, a: Point, b: Point, c: Point) -> bool {
    cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0
}

/// The liquid mask: per sample the field of water (and custom liquids),
/// lava, swamp and acid in R, G, B, A; `None` without liquids on `layer`
/// (`None`: the ground) or if it is hidden.
pub fn fluid_mask(scene: &Scene, layer: Option<LayerId>) -> Option<(u32, u32, Vec<u8>)> {
    if !scene.is_shown(layer) || scene.fluids_on(layer).next().is_none() {
        return None;
    }
    let channel = |kind: &FluidKind| match kind {
        FluidKind::Water | FluidKind::Custom(_) => 0,
        FluidKind::Lava => 1,
        FluidKind::Swamp => 2,
        FluidKind::Acid => 3,
    };
    let mut mask: Option<(usize, usize, Vec<u8>)> = None;
    for c in 0..4 {
        let fluids: Vec<_> = scene
            .fluids_on(layer)
            .filter(|f| channel(&f.kind) == c)
            .collect();
        let field = FluidField::of(scene.size, fluids);
        let (w, h, bytes) = mask
            .get_or_insert_with(|| (field.width, field.height, vec![0; field.values.len() * 4]));
        debug_assert_eq!((*w, *h), (field.width, field.height));
        for (i, v) in field.values.iter().enumerate() {
            bytes[i * 4 + c] = (v * 255.0).round() as u8;
        }
    }
    mask.map(|(w, h, bytes)| (w as u32, h as u32, bytes))
}

/// Floats per path vertex: world position (2), along in tiles and across
/// (2), slot UV min (2) and size (2), texture layer (1, `-1` = not loaded),
/// edge fade (1), opacity (1).
pub const FLOATS_PER_PATH_VERTEX: usize = 11;

/// Triangles for every path on `layer` (`None`: the ground), bottom to
/// top; none if it is hidden.
pub fn path_vertices(
    scene: &Scene,
    layer: Option<LayerId>,
    assets: &dyn AssetLookup,
    slot: &dyn Fn(&ContentHash) -> Option<Slot>,
) -> Vec<f32> {
    if !scene.is_shown(layer) {
        return Vec::new();
    }
    let opacity = layer
        .and_then(|id| scene.layer(id))
        .map_or(1.0, |l| l.opacity as f32);
    let strips: Vec<_> = scene
        .paths_on(layer)
        .map(|p| (p, paths::strip(p)))
        .collect();
    strip_vertices(&strips, opacity, assets, slot)
}

/// Triangles for the wall art (ADR-0042), ragged at breaches (ADR-0070).
pub fn wall_vertices(
    walls: &[WallArt],
    assets: &dyn AssetLookup,
    slot: &dyn Fn(&ContentHash) -> Option<Slot>,
) -> Vec<f32> {
    let strips: Vec<_> = walls.iter().map(|w| (&w.path, w.strip())).collect();
    let mut out: Vec<f32> = walls.iter().flat_map(shadow_vertices).collect();
    out.extend(strip_vertices(&strips, 1.0, assets, slot));
    out
}

/// The layer that says a strip is a shadow, not a texture (ADR-0133).
const SHADOW_LAYER: f32 = -2.0;

/// Triangles for a wall's shadow.
fn shadow_vertices(wall: &WallArt) -> Vec<f32> {
    let fade = wall.shadow_fade() as f32;
    let vertex = |v: StripVertex| {
        let [x, y] = [v.position.x as f32, v.position.y as f32];
        let across = v.across as f32;
        [
            x,
            y,
            0.0,
            across,
            0.0,
            0.0,
            1.0,
            1.0,
            SHADOW_LAYER,
            fade,
            walls::SHADOW,
        ]
    };
    wall.shadow_strip().into_iter().flat_map(vertex).collect()
}

/// Triangles for textured strips (paths, or wall art): each path with its
/// strip's triangles.
fn strip_vertices(
    strips: &[(&Path, Vec<StripVertex>)],
    opacity: f32,
    assets: &dyn AssetLookup,
    slot: &dyn Fn(&ContentHash) -> Option<Slot>,
) -> Vec<f32> {
    let mut out = Vec::new();
    for (path, strip) in strips {
        let base = assets.base_size(&path.texture);
        // One tile keeps the texture's aspect ratio at the path's width.
        let tile = (path.width * base.x / base.y.max(0.01)).max(0.01);
        let (uv_min, uv_size, layer) = match slot(&path.texture) {
            Some(s) => (
                s.uv_min,
                [s.uv_max[0] - s.uv_min[0], s.uv_max[1] - s.uv_min[1]],
                s.layer,
            ),
            None => ([0.0; 2], [1.0; 2], -1.0),
        };
        for v in strip {
            out.extend_from_slice(&[
                v.position.x as f32,
                v.position.y as f32,
                (v.along / tile) as f32,
                v.across as f32,
                uv_min[0],
                uv_min[1],
                uv_size[0],
                uv_size[1],
                layer,
                path.fade.clamp(0.01, 1.0) as f32,
                opacity,
            ]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use mapsloth_application::ports::NoAssets;
    use mapsloth_domain::{
        fill::Fill,
        id::{FillId, SceneId},
        scene::{Grid, Layer, LayerKind},
    };

    use super::*;

    fn area(triangles: &[Point]) -> f64 {
        triangles
            .chunks(3)
            .map(|t| cross(t[0], t[1], t[2]).abs() / 2.0)
            .sum()
    }

    fn l_shape() -> Vec<Point> {
        vec![
            Point::new(0.0, 0.0),
            Point::new(2.0, 0.0),
            Point::new(2.0, 2.0),
            Point::new(4.0, 2.0),
            Point::new(4.0, 4.0),
            Point::new(0.0, 4.0),
        ]
    }

    #[test]
    fn concave_polygons_are_covered_exactly() {
        let t = triangulate(&l_shape());
        assert_eq!(t.len(), 4 * 3, "n - 2 triangles");
        assert!((area(&t) - 12.0).abs() < 1e-9);
    }

    #[test]
    fn winding_does_not_matter() {
        let mut reversed = l_shape();
        reversed.reverse();
        assert!((area(&triangulate(&reversed)) - 12.0).abs() < 1e-9);
    }

    #[test]
    fn degenerate_polygons_give_no_triangles() {
        assert!(triangulate(&[Point::new(0.0, 0.0), Point::new(1.0, 1.0)]).is_empty());
    }

    #[test]
    fn fills_on_hidden_layers_are_skipped() {
        let mut scene = Scene::new(
            SceneId(1),
            "t",
            Grid::default(),
            Point::new(10.0, 10.0),
            vec![Layer::new(LayerId(1), "Floor", LayerKind::Raster)],
        );
        scene.fills.push(Fill {
            id: FillId(1),
            layer: LayerId(1),
            polygon: l_shape(),
            texture: ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap(),
            scale: 2.0,
            rotation: 0.0,
            shade: 0.0,
            tint: None,
            opaque: Default::default(),
        });
        let data = fill_vertices(&scene, &scene.layers[0], &NoAssets, &|_| None);
        assert_eq!(data.len(), 12 * FLOATS_PER_VERTEX);
        assert_eq!(
            &data[6..9],
            &[2.0, 2.0, -1.0],
            "tile = base × scale, no texture"
        );
        scene.layers[0].visible = false;
        assert!(fill_vertices(&scene, &scene.layers[0], &NoAssets, &|_| None).is_empty());
    }
}
