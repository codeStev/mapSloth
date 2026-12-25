//! OpenGL 3.3 core / ES 3.0 resources and drawing (ADR-0021).

use std::ffi::{CStr, c_void};

use glow::HasContext;
use mapsloth_application::ports::ViewportFrame;
use mapsloth_domain::{scene::GridKind, terrain::MAX_SLOTS};

use mapsloth_application::ports::DecodedImage;

use crate::{
    atlas::{self, PAGE, PAGES, TILE},
    fills::{FLOATS_PER_PATH_VERTEX, FLOATS_PER_VERTEX},
    instances::FLOATS_PER_OBJECT,
    lights::{FLOATS_PER_LIGHT_VERTEX, preview_darkness},
};

const CAMERA: &str = r#"
uniform vec2 u_center;
uniform float u_zoom;
uniform vec2 u_viewport;
const vec2 C[6] = vec2[6](vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0),
                          vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
vec4 to_clip(vec2 world) {
    vec2 ndc = (world - u_center) * u_zoom / (u_viewport * 0.5);
    return vec4(ndc.x, -ndc.y, 0.0, 1.0);
}
"#;

/// Map background, grid and border: one full-viewport quad, computed per pixel.
const GROUND_VS: &str = r#"
out vec2 v_world;
void main() {
    vec2 c = C[gl_VertexID];
    gl_Position = vec4(c, 0.0, 1.0);
    v_world = u_center + vec2(c.x, -c.y) * u_viewport * 0.5 / u_zoom;
}
"#;
const GROUND_FS: &str = r#"
uniform float u_zoom;
uniform vec2 u_map_size;
// 0: no grid, 1: square, 2: hex rows, 3: hex columns.
uniform float u_grid;
// 0: background; 1: grid lines and border only (drawn above floor fills).
uniform float u_overlay;
// Around the map: the UI theme's ground.
uniform vec3 u_backdrop;
in vec2 v_world;
out vec4 o;
void main() {
    vec2 px = fwidth(v_world);
    bool inside = all(greaterThanEqual(v_world, vec2(0.0))) && all(lessThanEqual(v_world, u_map_size));
    if (u_overlay < 0.5) {
        o = vec4(inside ? vec3(0.16, 0.20, 0.16) : u_backdrop, 1.0);
        return;
    }
    if (!inside) discard;
    vec4 c = vec4(0.0);
    float line = 0.0;
    if (u_grid > 0.5 && u_grid < 1.5) {
        vec2 d = abs(fract(v_world + 0.5) - 0.5) / px;
        line = 1.0 - clamp(min(d.x, d.y), 0.0, 1.0);
    } else if (u_grid > 1.5) {
        // Same lattice as mapsloth-application::hex: two rectangular
        // lattices of centers, the nearer one wins; columns swap x and y.
        vec2 p = u_grid > 2.5 ? v_world.yx : v_world;
        vec2 s = vec2(1.0, 1.7320508);
        vec2 base = vec2(0.5, 0.8660254);
        vec2 a = mod(p - base + 0.5 * s, s) - 0.5 * s;
        vec2 b = mod(p - base - vec2(0.5, 0.8660254) + 0.5 * s, s) - 0.5 * s;
        vec2 q = abs(dot(a, a) < dot(b, b) ? a : b);
        // Distance to the hex border (flat sides at x = ±0.5).
        float h = max(q.x, dot(q, vec2(0.5, 0.8660254)));
        float d = (0.5 - h) / max(px.x, px.y);
        line = 1.0 - clamp(d, 0.0, 1.0);
    }
    if (line > 0.0) {
        float fade = smoothstep(4.0, 10.0, u_zoom);
        float a = line * fade * 0.45;
        c = vec4(vec3(0.45, 0.52, 0.45) * a, a);
    }
    vec2 e = min(v_world, u_map_size - v_world) / px;
    float border = 1.0 - clamp(min(e.x, e.y) - 1.0, 0.0, 1.0);
    c = mix(c, vec4(0.58, 0.66, 0.58, 1.0), border);
    if (c.a <= 0.0) discard;
    o = c;
}
"#;

/// The levels below the current one, baked into one image over the map
/// area (with the ground's full-viewport quad).
const UNDERLAY_FS: &str = r#"
uniform sampler2D u_underlay;
uniform vec2 u_map_size;
in vec2 v_world;
out vec4 o;
void main() {
    if (any(lessThan(v_world, vec2(0.0))) || any(greaterThan(v_world, u_map_size))) discard;
    vec4 c = texture(u_underlay, v_world / u_map_size);
    o = vec4(c.rgb * c.a, c.a);
}
"#;

/// A flat color over the viewport (with the ground's full-viewport quad).
const SHADE_FS: &str = r#"
uniform vec4 u_shade;
in vec2 v_world;
out vec4 o;
void main() {
    o = u_shade;
}
"#;

/// Painted terrain: tiled textures blended by a weight map (four slots per
/// layer of `u_weights`, ADR-0049), over the map area (with the ground's
/// full-viewport quad).
const TERRAIN_FS: &str = r#"
uniform highp sampler2DArray u_pages;
uniform highp sampler2DArray u_weights;
uniform vec2 u_map_size;
uniform vec2 u_samples;
uniform float u_spc;
uniform int u_slot_count;
uniform vec4 u_slot_uv[32];
uniform float u_slot_layer[32];
uniform vec2 u_slot_tile[32];
// Plain colour of slots without a texture (premultiplied; a = 0: none).
uniform vec4 u_slot_color[32];
// 1: the base slot shows through see-through textures (the ground's
// terrain); 0: only what was painted shows (paint on a layer, ADR-0056).
uniform float u_through;
// The layer's opacity (1 for the ground).
uniform float u_opacity;
in vec2 v_world;
out vec4 o;
void main() {
    if (any(lessThan(v_world, vec2(0.0))) || any(greaterThan(v_world, u_map_size))) discard;
    vec2 at = (v_world * u_spc + 0.5) / u_samples;
    vec2 dx = dFdx(v_world);
    vec2 dy = dFdy(v_world);
    vec4 sum = vec4(0.0);
    vec4 w = vec4(0.0);
    // The base slot's texture, which shows through where another slot's
    // texture is transparent (an object such as scattered leaves).
    vec4 base = vec4(0.0);
    float through = 0.0;
    for (int i = 0; i < u_slot_count; i++) {
        if (i % 4 == 0) w = texture(u_weights, vec3(at, float(i / 4)));
        float weight = w[i % 4];
        if (weight <= 0.0 && i > 0) continue;
        vec4 c;
        if (u_slot_layer[i] >= 0.0) {
            vec2 tiles = v_world / u_slot_tile[i];
            vec2 inset = vec2(0.5 / 4096.0);
            vec2 size = u_slot_uv[i].zw;
            vec2 uv = u_slot_uv[i].xy + inset + fract(tiles) * (size - 2.0 * inset);
            vec4 t = textureGrad(u_pages, vec3(uv, u_slot_layer[i]),
                                 dx / u_slot_tile[i] * size, dy / u_slot_tile[i] * size);
            c = vec4(t.rgb * t.a, t.a);
        } else if (u_slot_color[i].a > 0.0) {
            c = u_slot_color[i];
        } else {
            continue;
        }
        if (i == 0) base = c;
        else through += weight * (1.0 - c.a);
        sum += weight * c;
    }
    sum += through * base * u_through;
    sum *= u_opacity;
    if (sum.a <= 0.001) discard;
    o = sum * u_opacity;
}
"#;

/// Paths: a strip with the texture repeating along it and soft edges.
const PATH_VS: &str = r#"
layout(location = 0) in vec2 world;
layout(location = 1) in vec2 coord;
layout(location = 2) in vec2 uv_min;
layout(location = 3) in vec2 uv_size;
layout(location = 4) in float layer;
layout(location = 5) in float fade;
layout(location = 6) in float opacity;
out vec2 v_coord;
flat out vec2 v_uv_min;
flat out vec2 v_uv_size;
flat out float v_layer;
flat out float v_fade;
flat out float v_opacity;
void main() {
    gl_Position = to_clip(world);
    v_coord = coord;
    v_uv_min = uv_min;
    v_uv_size = uv_size;
    v_layer = layer;
    v_fade = fade;
    v_opacity = opacity;
}
"#;
const PATH_FS: &str = r#"
uniform highp sampler2DArray u_pages;
in vec2 v_coord;
flat in vec2 v_uv_min;
flat in vec2 v_uv_size;
flat in float v_layer;
flat in float v_fade;
flat in float v_opacity;
out vec4 o;
void main() {
    float edge = min(v_coord.y, 1.0 - v_coord.y) * 2.0;
    float a = v_opacity * smoothstep(0.0, v_fade, edge);
    if (v_layer < 0.0) {
        o = vec4(0.45, 0.36, 0.25, 1.0) * 0.7 * a;
        return;
    }
    vec2 inset = vec2(0.5 / 4096.0);
    vec2 local = vec2(fract(v_coord.x), clamp(v_coord.y, 0.0, 1.0));
    vec2 uv = v_uv_min + inset + local * (v_uv_size - 2.0 * inset);
    vec2 dx = dFdx(v_coord) * v_uv_size;
    vec2 dy = dFdy(v_coord) * v_uv_size;
    vec4 t = textureGrad(u_pages, vec3(uv, v_layer), dx, dy);
    o = vec4(t.rgb * t.a, t.a) * a;
}
"#;

/// Liquids: one mask channel per kind (water, lava, swamp, acid) with
/// soft shores, depth tint and an animated surface.
const FLUID_FS: &str = r#"
uniform sampler2D u_fluids;
uniform vec2 u_fluid_size;
uniform vec2 u_map_size;
uniform float u_time;
uniform float u_opacity;
in vec2 v_world;
out vec4 o;
const vec3 SHALLOW[4] = vec3[4](vec3(0.22, 0.48, 0.62), vec3(1.0, 0.55, 0.12),
                                vec3(0.36, 0.42, 0.20), vec3(0.55, 0.92, 0.25));
const vec3 DEEP[4] = vec3[4](vec3(0.06, 0.20, 0.38), vec3(0.75, 0.16, 0.03),
                             vec3(0.16, 0.20, 0.10), vec3(0.20, 0.55, 0.08));
void main() {
    if (any(lessThan(v_world, vec2(-0.5))) || any(greaterThan(v_world, u_map_size + 0.5))) discard;
    vec4 m = texture(u_fluids, (v_world * 4.0 + 1.5) / u_fluid_size);
    vec4 sum = vec4(0.0);
    for (int i = 0; i < 4; i++) {
        float f = m[i];
        float cover = smoothstep(0.45, 0.55, f);
        if (cover <= 0.0) continue;
        float deep = smoothstep(0.55, 1.0, f);
        float speed = i == 1 ? 0.35 : 1.2;
        float wave = sin(dot(v_world, vec2(1.7, 2.3)) * 2.0 + u_time * speed)
                   * sin(dot(v_world, vec2(-2.1, 1.1)) * 1.6 - u_time * speed * 0.8);
        vec3 c = mix(SHALLOW[i], DEEP[i], deep) * (1.0 + 0.08 * wave);
        if (i == 1) c += vec3(0.35, 0.12, 0.0) * max(wave, 0.0) * deep;
        float foam = (1.0 - smoothstep(0.55, 0.68, f)) * (i == 0 || i == 3 ? 0.55 : 0.25);
        c = mix(c, vec3(0.92, 0.95, 0.95), foam);
        float a = cover * (i == 1 ? 1.0 : 0.88);
        sum = vec4(c * a, a) + sum * (1.0 - a);
    }
    if (sum.a <= 0.001) discard;
    o = sum;
}
"#;

/// Floor fills: triangles with a texture repeated every `tile` grid units.
const FILL_VS: &str = r#"
layout(location = 0) in vec2 world;
layout(location = 1) in vec2 uv_min;
layout(location = 2) in vec2 uv_size;
layout(location = 3) in vec2 tile;
layout(location = 4) in float layer;
layout(location = 5) in vec4 color;
layout(location = 6) in vec2 turn_light;
out vec2 v_tiles;
flat out vec2 v_uv_min;
flat out vec2 v_uv_size;
flat out float v_layer;
flat out vec4 v_color;
flat out float v_light;
void main() {
    gl_Position = to_clip(world);
    // Turned back into the texture's own directions.
    float s = sin(turn_light.x);
    float c = cos(turn_light.x);
    v_tiles = vec2(world.x * c + world.y * s, world.y * c - world.x * s) / tile;
    v_uv_min = uv_min;
    v_uv_size = uv_size;
    v_layer = layer;
    v_color = color;
    v_light = turn_light.y;
}
"#;
const FILL_FS: &str = r#"
uniform highp sampler2DArray u_pages;
in vec2 v_tiles;
flat in vec2 v_uv_min;
flat in vec2 v_uv_size;
flat in float v_layer;
flat in vec4 v_color;
flat in float v_light;
out vec4 o;
void main() {
    if (v_layer < 0.0) {
        // Texture not loaded yet: a soft checkerboard.
        vec2 cell = floor(v_tiles * 2.0);
        float check = mod(cell.x + cell.y, 2.0);
        o = vec4(v_color.rgb * v_light, v_color.a) * (0.75 + 0.25 * check);
        return;
    }
    // Stay half a texel inside the slot so filtering never reads neighbors.
    vec2 inset = vec2(0.5 / 4096.0);
    vec2 uv = v_uv_min + inset + fract(v_tiles) * (v_uv_size - 2.0 * inset);
    // Gradients of the continuous coordinate avoid mip seams at tile edges.
    vec2 dx = dFdx(v_tiles) * v_uv_size;
    vec2 dy = dFdy(v_tiles) * v_uv_size;
    vec4 t = textureGrad(u_pages, vec3(uv, v_layer), dx, dy);
    // Tinted (colorable) textures are shading only: grey ones and red
    // masks alike take the tint (their brightest channel is the shade).
    vec3 rgb = t.rgb;
    if (any(notEqual(v_color.rgb, vec3(v_color.a)))) rgb = vec3(max(t.r, max(t.g, t.b)));
    o = vec4(rgb * t.a * v_light, t.a) * v_color;
}
"#;

/// Light preview: fans with a radial falloff, added onto the map.
const LIGHT_VS: &str = r#"
layout(location = 0) in vec2 world;
layout(location = 1) in vec2 center;
layout(location = 2) in vec2 radii;
layout(location = 3) in vec4 color;
layout(location = 4) in vec4 anim;
out vec2 v_world;
flat out vec2 v_center;
flat out vec2 v_radii;
flat out vec4 v_color;
flat out vec4 v_anim;
void main() {
    gl_Position = to_clip(world);
    v_world = world;
    v_center = center;
    v_radii = radii;
    v_color = color;
    v_anim = anim;
}
"#;
// Animated lights (ADR-0082) are MapSloth's own approximations of what
// each Foundry animation does (flicker, pulse, waves, colour, rotation,
// sparkles), not Foundry's shaders.
const LIGHT_FS: &str = r#"
uniform float u_darkness;
uniform float u_time;
in vec2 v_world;
flat in vec2 v_center;
flat in vec2 v_radii;
flat in vec4 v_color;
flat in vec4 v_anim;
out vec4 o;
float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x),
               mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y);
}
vec3 hue(float h) {
    return clamp(abs(mod(h * 6.0 + vec3(0.0, 4.0, 2.0), 6.0) - 3.0) - 1.0, 0.0, 1.0);
}
void main() {
    float d = distance(v_world, v_center);
    // Like a VTT: full light inside the bright radius, half up to the dim
    // radius, with visible edges.
    float edge = max(v_radii.y * 0.02, 0.02);
    float bright = 1.0 - smoothstep(v_radii.x - edge, v_radii.x, d);
    float dim = 1.0 - smoothstep(v_radii.y - edge, v_radii.y, d);
    float level = max(bright, 0.5 * dim);
    vec3 tint = mix(vec3(1.0), v_color.rgb, 0.35 * v_color.a);
    int kind = int(v_anim.x + 0.5);
    if (kind > 0) {
        float speed = 0.3 + v_anim.y * 0.35;
        // Clearly visible from the middle (5) on, full from 6.
        float k = min(1.0, v_anim.z / 6.0);
        float t = u_time * speed + v_anim.w;
        vec2 rel = v_world - v_center;
        float r = d / max(v_radii.y, 0.01);
        float a = atan(rel.y, rel.x);
        float m = 1.0;
        if (kind == 1) m = 1.0 - k * 0.45 * noise(vec2(t * 2.0, 0.5));
        else if (kind == 2) m = 1.0 - k * 0.7 * noise(vec2(t * 6.0, 1.5));
        else if (kind == 3 || kind == 23) m = 1.0 - k * 0.6 * (0.5 + 0.5 * sin(t * 2.0));
        else if (kind == 4) m = 1.0 - k * 0.6 * (0.5 + 0.5 * sin(r * 12.0 - t * 4.0));
        else if (kind == 5) tint = mix(tint, hue(fract(t * 0.1)), 0.6 * k);
        else if (kind == 6 || kind == 20)
            m = 1.0 - k * 0.7 * noise(rel * 0.8 + vec2(t * 0.4, t * 0.3));
        else if (kind == 7) m = 1.0 - k * 0.6 * (0.5 + 0.5 * sin(a * 12.0 + t * 1.5));
        else if (kind == 8)
            m = 1.0 + k * 1.2 * smoothstep(0.7, 0.95, r) * (0.6 + 0.4 * sin(t * 2.0));
        else if (kind == 9) m = 1.0 - k * 0.6 * (0.5 + 0.5 * sin(a * 6.0 + r * 8.0 - t * 2.0));
        else if (kind == 10) {
            vec2 g = rel * 2.0;
            float hx = abs(sin(g.x * 3.0 + t)) * abs(sin((g.x * 0.5 + g.y * 0.866) * 3.0 - t));
            m = 1.0 - k * 0.6 * hx;
        }
        else if (kind == 11) m = 1.0 - k * 0.6 * (0.5 + 0.5 * sin(t * 1.3)) * noise(rel * 1.5 + t * 0.5);
        else if (kind == 12) m = 1.0 - k * 0.7 * step(0.6, noise(rel * 3.0 + vec2(t * 3.0, -t * 2.0)));
        else if (kind == 13) m = 1.0 - k * 0.6 * (0.5 + 0.5 * sin(a * 4.0 + r * 10.0 - t * 3.0));
        else if (kind == 14) m = 1.0 - k * 0.6 * (0.5 + 0.5 * sin(r * 10.0 - t * 3.0 + sin(a * 3.0 + t)));
        else if (kind == 15) tint = mix(tint, hue(fract(a / 6.2832 + t * 0.1)), 0.7 * k);
        else if (kind == 16) tint = mix(tint, hue(fract(r - t * 0.15)), 0.7 * k);
        else if (kind == 17 || kind == 19) {
            float s = noise(rel * 6.0 + vec2(0.0, t));
            m = 1.0 + k * 1.5 * smoothstep(0.75, 0.9, s) * (0.5 + 0.5 * sin(t * 5.0 + s * 20.0));
            if (kind == 17) m *= 1.0 - 0.2 * k;
        }
        else if (kind == 18) {
            vec2 g = fract(rel * 1.5 + t * 0.2);
            float line = 1.0 - smoothstep(0.0, 0.08, min(min(g.x, 1.0 - g.x), min(g.y, 1.0 - g.y)));
            m = 1.0 - k * 0.5 + k * line;
        }
        else if (kind == 21) m = mix(1.0, pow(0.5 + 0.5 * cos(a - t * 1.5), 4.0), k);
        else if (kind == 22) m = mix(1.0, pow(abs(cos(a - t * 2.0)), 6.0), k);
        level *= max(m, 0.0);
    }
    // Blended as dst * (1 + src): undoes the darkening (dst * (1 - D)).
    float restore = u_darkness / max(1.0 - u_darkness, 0.05);
    o = vec4(tint * restore * level, 0.0);
}
"#;

/// Objects: textured quads from the texture array, or rounded placeholder
/// tiles (layer < 0); with `u_outline`, only the selection outline.
const OBJECT_VS: &str = r#"
layout(location = 0) in vec2 center;
layout(location = 1) in vec2 half_size;
layout(location = 2) in float rotation;
layout(location = 3) in vec4 color;
layout(location = 4) in vec2 uv_min;
layout(location = 5) in vec2 uv_max;
layout(location = 6) in float layer;
layout(location = 7) in vec4 mask;
layout(location = 8) in vec2 clip;
out vec2 v_local;
out vec2 v_img;
flat out vec2 v_clip;
out vec2 v_half_px;
out vec4 v_color;
out vec2 v_uv;
flat out float v_layer;
flat out vec4 v_mask;
void main() {
    vec2 c = C[gl_VertexID];
    vec2 l = c * half_size;
    float cs = cos(rotation), sn = sin(rotation);
    gl_Position = to_clip(center + vec2(l.x * cs - l.y * sn, l.x * sn + l.y * cs));
    v_local = c;
    v_half_px = half_size * u_zoom;
    v_color = color;
    v_uv = mix(uv_min, uv_max, c * 0.5 + 0.5);
    v_layer = layer;
    v_mask = mask;
    // Image coordinates (0..1, before the object's mirroring) for clips.
    v_img = c * 0.5 + 0.5;
    if (uv_max.x < uv_min.x) v_img.x = 1.0 - v_img.x;
    v_clip = clip;
}
"#;
const OBJECT_FS: &str = r#"
uniform float u_outline;
uniform highp sampler2DArray u_pages;
uniform highp sampler2DArray u_masks;
uniform highp sampler2D u_clips;
in vec2 v_local;
in vec2 v_half_px;
in vec4 v_color;
in vec2 v_uv;
in vec2 v_img;
flat in vec2 v_clip;
flat in float v_layer;
flat in vec4 v_mask;
out vec4 o;
vec2 clip_point(int i) {
    int k = int(v_clip.x) + i;
    return texelFetch(u_clips, ivec2(k % 1024, k / 1024), 0).xy;
}
void main() {
    vec2 edge = (1.0 - abs(v_local)) * v_half_px;
    float d = min(edge.x, edge.y);
    // A broken piece (ADR-0047): only the image inside its clip polygon;
    // `d` becomes the distance in pixels to the polygon's edge.
    int n = int(v_clip.y);
    float fade = 1.0;
    float crack = 0.0;
    if (n >= 3) {
        vec2 px = 2.0 * v_half_px;
        vec2 p = v_img * px;
        bool inside = false;
        float near = 1e9;
        float near_crack = 1e9;
        vec2 ia = clip_point(n - 1);
        for (int i = 0; i < n; i++) {
            vec2 ib = clip_point(i);
            vec2 a = ia * px;
            vec2 b = ib * px;
            if ((a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x) {
                inside = !inside;
            }
            vec2 ab = b - a;
            float t = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-6), 0.0, 1.0);
            float dist = length(p - a - ab * t);
            near = min(near, dist);
            // Edges along the image's own border aren't cracks.
            bool border = (abs(ia.x - ib.x) < 1e-4 && (ia.x < 1e-4 || ia.x > 0.9999))
                || (abs(ia.y - ib.y) < 1e-4 && (ia.y < 1e-4 || ia.y > 0.9999));
            if (!border) near_crack = min(near_crack, dist);
            ia = ib;
        }
        if (!inside) discard;
        d = min(d, near);
        // Soft edge along the cut, darkened like a crack.
        fade = clamp(near + 0.5, 0.0, 1.0);
        crack = 1.0 - smoothstep(0.0, 1.8, near_crack);
    }
    if (u_outline > 0.5) {
        // Selection: a 2.5 px outline along the inside of the object edge.
        float ring = 1.0 - smoothstep(2.5, 3.5, d);
        if (ring <= 0.0) discard;
        o = v_color * ring;
        return;
    }
    if (v_layer >= 0.0) {
        // Colorable masks are stored as gray (their shading) plus a mask
        // value, so filtering blends correctly. Recolor them with the
        // object's mask color, or restore the original red.
        vec4 t = texture(u_pages, vec3(v_uv, v_layer));
        float m = texture(u_masks, vec3(v_uv, v_layer)).r;
        vec3 masked = v_mask.a > 0.5 ? v_mask.rgb * t.r : vec3(t.r, 0.0, 0.0);
        vec3 rgb = mix(t.rgb, masked, m);
        // Tinted (colorable) textures are shading only, like fills: grey
        // ones and red ones alike take the tint's colour.
        if (any(notEqual(v_color.rgb, vec3(v_color.a)))) rgb = vec3(max(rgb.r, max(rgb.g, rgb.b)));
        rgb *= 1.0 - 0.6 * crack;
        o = vec4(rgb * t.a, t.a) * v_color * fade;
        return;
    }
    float border = 1.0 - smoothstep(1.0, 2.0, d);
    vec4 fill = v_color * 0.85;
    vec4 line = vec4(min(v_color.rgb * 1.5, vec3(v_color.a)), v_color.a);
    o = mix(fill, line, border);
}
"#;

struct Program {
    id: glow::Program,
    center: Option<glow::UniformLocation>,
    zoom: Option<glow::UniformLocation>,
    viewport: Option<glow::UniformLocation>,
}

/// Where the terrain's slot textures are, for the terrain shader (at most
/// [`MAX_SLOTS`] slots).
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainSlots {
    /// Per slot: UV min x, y and size x, y in the texture array.
    pub uv: Vec<f32>,
    /// Per slot: texture array layer, `-1` = no texture (yet).
    pub layer: Vec<f32>,
    /// Per slot: tile size in grid units.
    pub tile: Vec<f32>,
    /// Per slot: plain colour (premultiplied RGBA; alpha 0 = none), used
    /// where the slot has no texture.
    pub color: Vec<f32>,
    /// Weight samples (width, height) and samples per cell.
    pub samples: [f32; 2],
    /// Samples per grid cell.
    pub samples_per_cell: f32,
}

struct TerrainUniforms {
    pages: Option<glow::UniformLocation>,
    count: Option<glow::UniformLocation>,
    weights: Option<glow::UniformLocation>,
    map_size: Option<glow::UniformLocation>,
    samples: Option<glow::UniformLocation>,
    spc: Option<glow::UniformLocation>,
    uv: Option<glow::UniformLocation>,
    layer: Option<glow::UniformLocation>,
    tile: Option<glow::UniformLocation>,
    color: Option<glow::UniformLocation>,
    through: Option<glow::UniformLocation>,
    opacity: Option<glow::UniformLocation>,
}

/// A paint sheet for the next frames (ADR-0056).
#[derive(Debug, Clone, PartialEq)]
pub struct PaintSlots {
    /// Where its slot textures are.
    pub slots: TerrainSlots,
    /// The layer's opacity.
    pub opacity: f32,
    /// How many of the layer's objects are drawn before it.
    pub after: usize,
    /// Its weight map (see [`Gpu::upload_paint_weights`]).
    pub weights: usize,
}

pub struct Gpu {
    gl: glow::Context,
    ground: Program,
    map_size: Option<glow::UniformLocation>,
    grid_kind: Option<glow::UniformLocation>,
    overlay: Option<glow::UniformLocation>,
    backdrop: Option<glow::UniformLocation>,
    fills: Program,
    lights: Program,
    terrain: Program,
    paths: Program,
    path_pages: Option<glow::UniformLocation>,
    path_vao: glow::VertexArray,
    path_vbo: glow::Buffer,
    path_count: i32,
    /// Wall art (ADR-0042), in the path vertex layout.
    wall_vao: glow::VertexArray,
    wall_vbo: glow::Buffer,
    wall_count: i32,
    fluid: Program,
    fluid_uniforms: [Option<glow::UniformLocation>; 5],
    /// The ground's liquids, then each layer's (made as needed).
    fluids: Vec<FluidMap>,
    /// The levels below (see [`UNDERLAY_FS`]); drawn while `underlay_on`.
    underlay: Program,
    underlay_texture: glow::Texture,
    underlay_uniforms: [Option<glow::UniformLocation>; 2],
    underlay_on: bool,
    time: f32,
    terrain_uniforms: TerrainUniforms,
    weights: glow::Texture,
    terrain_slots: Option<TerrainSlots>,
    /// Weight maps of the paint sheets (made as needed).
    paint_weights: Vec<glow::Texture>,
    /// The paint sheets by layer position, in drawing order.
    paints: Vec<Vec<PaintSlots>>,
    shade: Program,
    shade_color: Option<glow::UniformLocation>,
    light_darkness: Option<glow::UniformLocation>,
    light_time: Option<glow::UniformLocation>,
    vision_vao: glow::VertexArray,
    vision_vbo: glow::Buffer,
    vision_count: i32,
    light_vao: glow::VertexArray,
    light_vbo: glow::Buffer,
    light_count: i32,
    fill_pages: Option<glow::UniformLocation>,
    /// Fills, paths and objects per layer, in draw order (ADR-0043).
    layers: Vec<LayerBuffers>,
    /// How many of `layers` hold data this frame.
    layer_count: usize,
    /// Layers drawn below the ground's paths and liquids and the grid.
    ground_layers: usize,
    /// The layer wall art is drawn below.
    walls_before: usize,
    /// Door and portal images, drawn with the wall art (ADR-0066); made on
    /// first use.
    art: Option<LayerBuffers>,
    objects: Program,
    outline: Option<glow::UniformLocation>,
    empty_vao: glow::VertexArray,
    /// The editor's marks on top of everything (wall lines, doors, lights).
    marks_vao: glow::VertexArray,
    marks_vbo: glow::Buffer,
    marks_count: i32,
    selection_vao: glow::VertexArray,
    selection_vbo: glow::Buffer,
    selection_count: i32,
    pages: glow::Texture,
    pages_uniform: Option<glow::UniformLocation>,
    masks: glow::Texture,
    masks_uniform: Option<glow::UniformLocation>,
    /// Clip polygons of the layers' objects, of the selection (ADR-0047)
    /// and of the door and portal images (a broken door's pieces, ADR-0070).
    clips_uniform: Option<glow::UniformLocation>,
    scene_clips: glow::Texture,
    selection_clips: glow::Texture,
    art_clips: glow::Texture,
    mips_dirty: bool,
}

/// A texture array for a weight map (linear, clamped).
///
/// # Safety
/// The GL context must be current.
unsafe fn weight_texture(gl: &glow::Context) -> Result<glow::Texture, String> {
    // SAFETY: the GL context is current (this function's contract); only sets parameters
    // of the texture it just made.
    unsafe {
        let weights = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(weights));
        for (name, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, name, value as i32);
        }
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, None);
        Ok(weights)
    }
}

/// A texture for a liquid mask (linear, clamped).
///
/// # Safety
/// The GL context must be current.
unsafe fn mask_texture(gl: &glow::Context) -> Result<glow::Texture, String> {
    // SAFETY: the GL context is current (this function's contract); only sets parameters
    // of the texture it just made.
    unsafe {
        let mask = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(mask));
        for (name, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
        }
        gl.bind_texture(glow::TEXTURE_2D, None);
        Ok(mask)
    }
}

/// Uploads a weight map with `slots` bytes per sample into `texture`, four
/// slots per RGBA layer.
///
/// # Safety
/// The GL context must be current.
unsafe fn upload_weights(
    gl: &glow::Context,
    texture: glow::Texture,
    width: u32,
    height: u32,
    slots: usize,
    weights: &[u8],
) {
    let rgba = weight_layers(slots, weights);
    let layers = slots.div_ceil(4).max(1);
    if !holds(&rgba, width, height, layers, 4) {
        debug_assert!(false, "terrain weights don't match {width} × {height}");
        return;
    }
    // SAFETY: the GL context is current (this function's contract); `rgba` was checked to
    // hold the `width × height × layers` RGBA texels GL reads.
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(texture));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        gl.tex_image_3d(
            glow::TEXTURE_2D_ARRAY,
            0,
            glow::RGBA8 as i32,
            width as i32,
            height as i32,
            layers as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(&rgba)),
        );
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, None);
    }
}

/// Terrain weights with `slots` bytes per sample as RGBA layers of four
/// slots each (missing slots of the last layer are 0), layer after layer.
fn weight_layers(slots: usize, weights: &[u8]) -> Vec<u8> {
    let slots = slots.max(1);
    let samples = weights.len() / slots;
    let layers = slots.div_ceil(4);
    let mut out = vec![0; samples * layers * 4];
    for (i, sample) in weights.chunks_exact(slots).enumerate() {
        for (k, &w) in sample.iter().enumerate() {
            out[(k / 4) * samples * 4 + i * 4 + k % 4] = w;
        }
    }
    out
}

/// Whether `data` holds the `width × height × depth` texels of
/// `bytes_per_texel` that a texture upload reads. GL reads that many bytes
/// from the pointer whatever the slice's length, so every upload of data
/// it didn't size itself checks first.
fn holds(data: &[u8], width: u32, height: u32, depth: usize, bytes_per_texel: usize) -> bool {
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(depth))
        .and_then(|n| n.checked_mul(bytes_per_texel))
        .is_some_and(|needed| data.len() >= needed)
}

/// Texels per row of a clip texture (the object shader's `% 1024`).
const CLIP_ROW: usize = 1024;

/// A texture holding clip polygon vertices, one RG32F texel each.
unsafe fn clip_texture(gl: &glow::Context) -> Result<glow::Texture, String> {
    // SAFETY: the GL context is current (this function's contract); creates and configures a
    // texture, reads no client memory.
    unsafe {
        let texture = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        for (name, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::NEAREST),
            (glow::TEXTURE_MAG_FILTER, glow::NEAREST),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
        }
        upload_clips(gl, texture, &[]);
        Ok(texture)
    }
}

/// Puts clip vertices (`x, y` pairs) into `texture`, [`CLIP_ROW`] per row.
unsafe fn upload_clips(gl: &glow::Context, texture: glow::Texture, data: &[f32]) {
    let texels = (data.len() / 2).max(1);
    let rows = texels.div_ceil(CLIP_ROW);
    let width = texels.min(CLIP_ROW);
    let mut padded = data.to_vec();
    padded.resize(width * rows * 2, 0.0);
    let bytes: Vec<u8> = padded.iter().flat_map(|f| f.to_ne_bytes()).collect();
    // SAFETY: the GL context is current (this function's contract); `bytes` holds exactly the
    // `width × rows` RG32F texels (8 bytes each) GL reads, padded above.
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RG32F as i32,
            width as i32,
            rows as i32,
            0,
            glow::RG,
            glow::FLOAT,
            glow::PixelUnpackData::Slice(Some(&bytes)),
        );
        gl.bind_texture(glow::TEXTURE_2D, None);
    }
}

/// Why setting up the GPU failed (mapped to the port's `ViewportError`).
#[derive(Debug)]
pub enum GpuError {
    /// A shader did not compile or link.
    Shader(String),
    /// Creating a buffer, texture or program failed.
    Resources(String),
}

impl From<String> for GpuError {
    /// glow reports resource creation failures as strings.
    fn from(e: String) -> Self {
        Self::Resources(e)
    }
}

unsafe fn compile(
    gl: &glow::Context,
    header: &str,
    vs: &str,
    fs: &str,
) -> Result<Program, GpuError> {
    // SAFETY: the GL context is current (this function's contract); uses only the objects
    // created here, sources are Rust strings.
    unsafe {
        let program = gl.create_program()?;
        for (kind, src) in [
            (glow::VERTEX_SHADER, format!("{CAMERA}{vs}")),
            (glow::FRAGMENT_SHADER, fs.to_string()),
        ] {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, &format!("{header}{src}"));
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                return Err(GpuError::Shader(gl.get_shader_info_log(shader)));
            }
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(GpuError::Shader(gl.get_program_info_log(program)));
        }
        Ok(Program {
            center: gl.get_uniform_location(program, "u_center"),
            zoom: gl.get_uniform_location(program, "u_zoom"),
            viewport: gl.get_uniform_location(program, "u_viewport"),
            id: program,
        })
    }
}

/// One layer's data to upload: fill and path vertices, object instances.
#[derive(Debug, Clone, Default)]
pub struct LayerData {
    pub fills: Vec<f32>,
    pub paths: Vec<f32>,
    pub objects: Vec<f32>,
}

/// The liquids of the ground or a layer: the mask's texture and its size
/// (`None`: no liquids there).
struct FluidMap {
    mask: glow::Texture,
    size: Option<(u32, u32)>,
}

/// One layer's fill and path vertices and object instances.
struct LayerBuffers {
    fill_vao: glow::VertexArray,
    fill_vbo: glow::Buffer,
    fill_count: i32,
    path_vao: glow::VertexArray,
    path_vbo: glow::Buffer,
    path_count: i32,
    object_vao: glow::VertexArray,
    object_vbo: glow::Buffer,
    object_count: i32,
}

/// Empty buffers for a layer.
///
/// # Safety
/// The GL context must be current.
unsafe fn layer_buffers(gl: &glow::Context) -> Result<LayerBuffers, String> {
    // SAFETY: the context is current (this function's contract).
    let (fill_vao, fill_vbo) = unsafe { vertex_buffer(gl)? };
    // SAFETY: the context is current (this function's contract).
    let (path_vao, path_vbo) =
        unsafe { attribute_buffer(gl, FLOATS_PER_PATH_VERTEX, &PATH_ATTRIBUTES)? };
    // SAFETY: the context is current (this function's contract).
    let (object_vao, object_vbo) = unsafe { instance_buffer(gl)? };
    Ok(LayerBuffers {
        fill_vao,
        fill_vbo,
        fill_count: 0,
        path_vao,
        path_vbo,
        path_count: 0,
        object_vao,
        object_vbo,
        object_count: 0,
    })
}

/// The path vertex attributes: location, floats, byte offset.
const PATH_ATTRIBUTES: [(u32, i32, i32); 7] = [
    (0, 2, 0),
    (1, 2, 8),
    (2, 2, 16),
    (3, 2, 24),
    (4, 1, 32),
    (5, 1, 36),
    (6, 1, 40),
];

unsafe fn upload(gl: &glow::Context, vbo: glow::Buffer, data: &[f32]) {
    let bytes: Vec<u8> = data.iter().flat_map(|f| f.to_ne_bytes()).collect();
    // SAFETY: the GL context is current (this function's contract); `buffer_data_u8_slice`
    // copies exactly `bytes.len()` bytes.
    unsafe {
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::DYNAMIC_DRAW);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
    }
}

/// A texture array of [`PAGES`] layers of [`PAGE`]², with mip levels down
/// to 8 px per slot.
unsafe fn texture_array(gl: &glow::Context, format: u32) -> Result<glow::Texture, String> {
    // SAFETY: the GL context is current (this function's contract); allocates storage, reads
    // no client memory.
    unsafe {
        let texture = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(texture));
        let levels = (TILE.ilog2() - 2) as i32;
        gl.tex_storage_3d(
            glow::TEXTURE_2D_ARRAY,
            levels,
            format,
            PAGE as i32,
            PAGE as i32,
            PAGES as i32,
        );
        for (name, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, name, value as i32);
        }
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, None);
        Ok(texture)
    }
}

/// Pads `image` to a full slot and splits off its colorable mask: pure-red
/// pixels (green = blue = 0, red > 0; the Dungeondraft convention) become
/// gray with their red value as shading and get mask 255.
/// Returns (RGBA, mask).
pub fn split_masks(image: &DecodedImage) -> (Vec<u8>, Vec<u8>) {
    let (w, h) = (
        image.width.min(TILE) as usize,
        image.height.min(TILE) as usize,
    );
    let tile = TILE as usize;
    let mut rgba = vec![0u8; tile * tile * 4];
    let mut mask = vec![0u8; tile * tile];
    for y in 0..h {
        for x in 0..w {
            let src = (y * image.width as usize + x) * 4;
            let px = &image.rgba[src..src + 4];
            let dst = y * tile + x;
            if px[0] > 0 && px[1] == 0 && px[2] == 0 {
                rgba[dst * 4..dst * 4 + 4].copy_from_slice(&[px[0], px[0], px[0], px[3]]);
                mask[dst] = 255;
            } else {
                rgba[dst * 4..dst * 4 + 4].copy_from_slice(px);
            }
        }
    }
    (rgba, mask)
}

/// A vertex array reading per-vertex data (`floats` per vertex, with the
/// given `(location, size, byte offset)` attributes) from a new buffer.
unsafe fn attribute_buffer(
    gl: &glow::Context,
    floats: usize,
    attributes: &[(u32, i32, i32)],
) -> Result<(glow::VertexArray, glow::Buffer), String> {
    // SAFETY: the GL context is current (this function's contract); creates a buffer and
    // describes its layout, reads no client memory.
    unsafe {
        let vao = gl.create_vertex_array()?;
        let vbo = gl.create_buffer()?;
        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        let stride = (floats * 4) as i32;
        for &(location, size, offset) in attributes {
            gl.enable_vertex_attrib_array(location);
            gl.vertex_attrib_pointer_f32(location, size, glow::FLOAT, false, stride, offset);
        }
        gl.bind_vertex_array(None);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
        Ok((vao, vbo))
    }
}

/// A vertex array reading per-vertex fill data from a new buffer.
unsafe fn vertex_buffer(gl: &glow::Context) -> Result<(glow::VertexArray, glow::Buffer), String> {
    // SAFETY: the GL context is current (this function's contract); creates a buffer and
    // describes its layout, reads no client memory.
    unsafe {
        let vao = gl.create_vertex_array()?;
        let vbo = gl.create_buffer()?;
        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        let stride = (FLOATS_PER_VERTEX * 4) as i32;
        for (location, size, offset) in [
            (0, 2, 0),
            (1, 2, 8),
            (2, 2, 16),
            (3, 2, 24),
            (4, 1, 32),
            (5, 4, 36),
            (6, 2, 52),
        ] {
            gl.enable_vertex_attrib_array(location);
            gl.vertex_attrib_pointer_f32(location, size, glow::FLOAT, false, stride, offset);
        }
        gl.bind_vertex_array(None);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
        Ok((vao, vbo))
    }
}

/// A vertex array reading per-instance object data from a new buffer.
/// The object instance attributes: location, floats, byte offset.
const INSTANCE_ATTRIBUTES: [(u32, i32, i32); 9] = [
    (0, 2, 0),
    (1, 2, 8),
    (2, 1, 16),
    (3, 4, 20),
    (4, 2, 36),
    (5, 2, 44),
    (6, 1, 52),
    (7, 4, 56),
    (8, 2, 72),
];

/// Points the bound vertex array's instance attributes at instance `first`
/// of the buffer bound to `ARRAY_BUFFER`.
///
/// # Safety
/// The GL context must be current, with an instance vertex array and its
/// buffer bound.
unsafe fn point_instances(gl: &glow::Context, first: usize) {
    let stride = (FLOATS_PER_OBJECT * 4) as i32;
    let base = first as i32 * stride;
    for (location, size, offset) in INSTANCE_ATTRIBUTES {
        // SAFETY: the context is current with the array and buffer bound (this function's
        // contract); only describes where attributes are, reads no client memory.
        unsafe {
            gl.vertex_attrib_pointer_f32(location, size, glow::FLOAT, false, stride, base + offset)
        };
    }
}

unsafe fn instance_buffer(gl: &glow::Context) -> Result<(glow::VertexArray, glow::Buffer), String> {
    // SAFETY: the GL context is current (this function's contract); creates a buffer and
    // describes its layout, reads no client memory.
    unsafe {
        let vao = gl.create_vertex_array()?;
        let vbo = gl.create_buffer()?;
        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        for (location, _, _) in INSTANCE_ATTRIBUTES {
            gl.enable_vertex_attrib_array(location);
            gl.vertex_attrib_divisor(location, 1);
        }
        point_instances(gl, 0);
        gl.bind_vertex_array(None);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
        Ok((vao, vbo))
    }
}

impl Gpu {
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn new(get_proc_address: &dyn Fn(&CStr) -> *const c_void) -> Result<Self, GpuError> {
        // SAFETY: the caller made the context current (this function's contract) and
        // `get_proc_address` resolves its functions.
        unsafe {
            let gl = glow::Context::from_loader_function_cstr(|name| get_proc_address(name));
            let header = if gl.version().is_embedded {
                "#version 300 es\nprecision highp float;\n"
            } else {
                "#version 330 core\n"
            };
            let ground = compile(&gl, header, GROUND_VS, GROUND_FS)?;
            let map_size = gl.get_uniform_location(ground.id, "u_map_size");
            let grid_kind = gl.get_uniform_location(ground.id, "u_grid");
            let overlay = gl.get_uniform_location(ground.id, "u_overlay");
            let backdrop = gl.get_uniform_location(ground.id, "u_backdrop");
            let objects = compile(&gl, header, OBJECT_VS, OBJECT_FS)?;
            let fills = compile(&gl, header, FILL_VS, FILL_FS)?;
            let lights = compile(&gl, header, LIGHT_VS, LIGHT_FS)?;
            let light_darkness = gl.get_uniform_location(lights.id, "u_darkness");
            let light_time = gl.get_uniform_location(lights.id, "u_time");
            let terrain = compile(&gl, header, GROUND_VS, TERRAIN_FS)?;
            let paths = compile(&gl, header, PATH_VS, PATH_FS)?;
            let path_pages = gl.get_uniform_location(paths.id, "u_pages");
            let (path_vao, path_vbo) =
                attribute_buffer(&gl, FLOATS_PER_PATH_VERTEX, &PATH_ATTRIBUTES)?;
            let (wall_vao, wall_vbo) =
                attribute_buffer(&gl, FLOATS_PER_PATH_VERTEX, &PATH_ATTRIBUTES)?;
            let fluid = compile(&gl, header, GROUND_VS, FLUID_FS)?;
            let fluid_uniforms = [
                "u_fluids",
                "u_fluid_size",
                "u_map_size",
                "u_time",
                "u_opacity",
            ]
            .map(|n| gl.get_uniform_location(fluid.id, n));
            let underlay = compile(&gl, header, GROUND_VS, UNDERLAY_FS)?;
            let underlay_uniforms =
                ["u_underlay", "u_map_size"].map(|n| gl.get_uniform_location(underlay.id, n));
            let underlay_texture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(underlay_texture));
            for (name, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
            let at = |name: &str| gl.get_uniform_location(terrain.id, name);
            let terrain_uniforms = TerrainUniforms {
                pages: at("u_pages"),
                weights: at("u_weights"),
                count: at("u_slot_count"),
                map_size: at("u_map_size"),
                samples: at("u_samples"),
                spc: at("u_spc"),
                uv: at("u_slot_uv"),
                layer: at("u_slot_layer"),
                tile: at("u_slot_tile"),
                color: at("u_slot_color"),
                through: at("u_through"),
                opacity: at("u_opacity"),
            };
            let weights = weight_texture(&gl)?;
            let shade = compile(&gl, header, GROUND_VS, SHADE_FS)?;
            let shade_color = gl.get_uniform_location(shade.id, "u_shade");
            let (vision_vao, vision_vbo) = attribute_buffer(
                &gl,
                FLOATS_PER_LIGHT_VERTEX,
                &[(0, 2, 0), (1, 2, 8), (2, 2, 16), (3, 4, 24)],
            )?;
            let (light_vao, light_vbo) = attribute_buffer(
                &gl,
                FLOATS_PER_LIGHT_VERTEX,
                &[(0, 2, 0), (1, 2, 8), (2, 2, 16), (3, 4, 24), (4, 4, 40)],
            )?;
            let fill_pages = gl.get_uniform_location(fills.id, "u_pages");

            let outline = gl.get_uniform_location(objects.id, "u_outline");
            let empty_vao = gl.create_vertex_array()?;
            let (marks_vao, marks_vbo) = instance_buffer(&gl)?;
            let (selection_vao, selection_vbo) = instance_buffer(&gl)?;
            let pages_uniform = gl.get_uniform_location(objects.id, "u_pages");
            let masks_uniform = gl.get_uniform_location(objects.id, "u_masks");
            let clips_uniform = gl.get_uniform_location(objects.id, "u_clips");
            let scene_clips = clip_texture(&gl)?;
            let selection_clips = clip_texture(&gl)?;
            let art_clips = clip_texture(&gl)?;

            // Asset images (RGBA) and their colorable masks (R8).
            let pages = texture_array(&gl, glow::RGBA8)?;
            let masks = texture_array(&gl, glow::R8)?;
            Ok(Self {
                gl,
                ground,
                map_size,
                grid_kind,
                overlay,
                backdrop,
                fills,
                lights,
                terrain,
                paths,
                path_pages,
                path_vao,
                path_vbo,
                path_count: 0,
                wall_vao,
                wall_vbo,
                wall_count: 0,
                fluid,
                fluid_uniforms,
                fluids: Vec::new(),
                underlay,
                underlay_texture,
                underlay_uniforms,
                underlay_on: false,
                time: 0.0,
                terrain_uniforms,
                weights,
                terrain_slots: None,
                paint_weights: Vec::new(),
                paints: Vec::new(),
                shade,
                shade_color,
                light_darkness,
                light_time,
                vision_vao,
                vision_vbo,
                vision_count: 0,
                light_vao,
                light_vbo,
                light_count: 0,
                fill_pages,
                layers: Vec::new(),
                layer_count: 0,
                ground_layers: 0,
                walls_before: 0,
                art: None,
                objects,
                outline,
                empty_vao,
                marks_vao,
                marks_vbo,
                marks_count: 0,
                selection_vao,
                selection_vbo,
                selection_count: 0,
                pages,
                pages_uniform,
                masks,
                masks_uniform,
                clips_uniform,
                scene_clips,
                selection_clips,
                art_clips,
                mips_dirty: false,
            })
        }
    }

    /// Each layer's fill and path vertices and object instances, bottom first, and
    /// where the ground ends and wall art goes (`layers::draw_plan`).
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_layers(
        &mut self,
        layers: &[LayerData],
        clips: &[f32],
        ground: usize,
        walls_before: usize,
    ) -> Result<(), String> {
        // SAFETY: the context is current (caller's contract).
        unsafe { upload_clips(&self.gl, self.scene_clips, clips) };
        while self.layers.len() < layers.len() {
            // SAFETY: the context is current (caller's contract).
            self.layers.push(unsafe { layer_buffers(&self.gl)? });
        }
        for (buffers, data) in self.layers.iter_mut().zip(layers) {
            // SAFETY: the GL context is current (this function's contract); `upload` copies
            // exactly the slices given.
            unsafe {
                upload(&self.gl, buffers.fill_vbo, &data.fills);
                upload(&self.gl, buffers.path_vbo, &data.paths);
                upload(&self.gl, buffers.object_vbo, &data.objects);
            }
            buffers.fill_count = (data.fills.len() / FLOATS_PER_VERTEX) as i32;
            buffers.path_count = (data.paths.len() / FLOATS_PER_PATH_VERTEX) as i32;
            buffers.object_count = (data.objects.len() / FLOATS_PER_OBJECT) as i32;
        }
        self.layer_count = layers.len();
        self.ground_layers = ground.min(layers.len());
        self.walls_before = walls_before.min(layers.len());
        Ok(())
    }

    /// The editor's marks, drawn on top (object instance layout).
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_marks(&mut self, data: &[f32]) {
        // SAFETY: the GL context is current (this function's contract); `upload` copies
        // exactly `data`.
        unsafe { upload(&self.gl, self.marks_vbo, data) };
        self.marks_count = (data.len() / FLOATS_PER_OBJECT) as i32;
    }

    /// Draws layers `range`: each its fills, then its objects; wall art
    /// just before layer `walls_before`.
    fn draw_layers(&self, frame: &ViewportFrame, range: std::ops::Range<usize>) {
        let gl = &self.gl;
        // SAFETY: only called from `draw`, with the context current.
        unsafe {
            for i in range {
                if i == self.walls_before {
                    self.draw_walls(frame);
                }
                let b = &self.layers[i];
                if b.fill_count > 0 {
                    self.set_camera(&self.fills, frame);
                    gl.uniform_1_i32(self.fill_pages.as_ref(), 0);
                    gl.bind_vertex_array(Some(b.fill_vao));
                    gl.draw_arrays(glow::TRIANGLES, 0, b.fill_count);
                }
                self.draw_strips(frame, b.path_vao, b.path_count);
                let opacity = frame.scene.layers.get(i).map_or(1.0, |l| l.opacity);
                self.draw_fluids(frame, i + 1, opacity as f32);
                // Objects with the paint sheets between them (ADR-0056).
                let mut drawn = 0;
                for paint in self.paints.get(i).into_iter().flatten() {
                    self.draw_objects(frame, b, drawn, paint.after);
                    drawn = drawn.max(paint.after);
                    if let Some(&weights) = self.paint_weights.get(paint.weights) {
                        self.draw_splat(frame, weights, &paint.slots, 0.0, paint.opacity);
                    }
                }
                self.draw_objects(frame, b, drawn, usize::MAX);
            }
        }
    }

    /// `count` vertices of `vao` in the path layout (paths, wall art).
    fn draw_strips(&self, frame: &ViewportFrame, vao: glow::VertexArray, count: i32) {
        if count == 0 {
            return;
        }
        let gl = &self.gl;
        // SAFETY: only called from `draw`, with the context current.
        unsafe {
            self.set_camera(&self.paths, frame);
            gl.uniform_1_i32(self.path_pages.as_ref(), 0);
            gl.bind_vertex_array(Some(vao));
            gl.draw_arrays(glow::TRIANGLES, 0, count);
        }
    }

    /// The liquids of `fluids[index]` (0: the ground's), if any.
    fn draw_fluids(&self, frame: &ViewportFrame, index: usize, opacity: f32) {
        let Some((map, (width, height))) = self.fluids.get(index).and_then(|f| Some((f, f.size?)))
        else {
            return;
        };
        let gl = &self.gl;
        let size = frame.scene.size;
        let [mask, mask_size, map_size, time, alpha] = &self.fluid_uniforms;
        // SAFETY: only called from `draw`, with the context current.
        unsafe {
            self.set_camera(&self.fluid, frame);
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D, Some(map.mask));
            gl.active_texture(glow::TEXTURE0);
            gl.uniform_1_i32(mask.as_ref(), 2);
            gl.uniform_2_f32(mask_size.as_ref(), width as f32, height as f32);
            gl.uniform_2_f32(map_size.as_ref(), size.x as f32, size.y as f32);
            gl.uniform_1_f32(time.as_ref(), self.time);
            gl.uniform_1_f32(alpha.as_ref(), opacity);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 6);
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
        }
    }

    /// Wall art (ADR-0042), then door and portal images (ADR-0066).
    fn draw_walls(&self, frame: &ViewportFrame) {
        self.draw_strips(frame, self.wall_vao, self.wall_count);
        if let Some(art) = &self.art {
            let gl = &self.gl;
            // SAFETY: only called from `draw`, with the context current.
            unsafe {
                gl.active_texture(glow::TEXTURE3);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.art_clips));
                gl.active_texture(glow::TEXTURE0);
            }
            self.draw_objects(frame, art, 0, usize::MAX);
            // SAFETY: as above; the layers drawn after use theirs.
            unsafe {
                gl.active_texture(glow::TEXTURE3);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.scene_clips));
                gl.active_texture(glow::TEXTURE0);
            }
        }
    }

    /// Replaces the door and portal images (object instance layout) and
    /// their clip polygons.
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_art(&mut self, data: &[f32], clips: &[f32]) -> Result<(), String> {
        // SAFETY: the context is current (caller's contract).
        unsafe { upload_clips(&self.gl, self.art_clips, clips) };
        if self.art.is_none() {
            // SAFETY: the context is current (caller's contract).
            self.art = Some(unsafe { layer_buffers(&self.gl)? });
        }
        if let Some(art) = &mut self.art {
            // SAFETY: the GL context is current (this function's contract); `upload` copies
            // exactly `data`.
            unsafe { upload(&self.gl, art.object_vbo, data) };
            art.object_count = (data.len() / FLOATS_PER_OBJECT) as i32;
        }
        Ok(())
    }

    /// Replaces the terrain weight map: `weights` has `slots` bytes per
    /// sample; it is stored four slots per RGBA layer.
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_terrain_weights(
        &mut self,
        width: u32,
        height: u32,
        slots: usize,
        weights: &[u8],
    ) {
        // SAFETY: the GL context is current (this function's contract).
        unsafe { upload_weights(&self.gl, self.weights, width, height, slots, weights) };
    }

    /// Replaces paint weight map number `layer` (like
    /// [`Gpu::upload_terrain_weights`]).
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_paint_weights(
        &mut self,
        layer: usize,
        width: u32,
        height: u32,
        slots: usize,
        weights: &[u8],
    ) {
        while self.paint_weights.len() <= layer {
            // SAFETY: the GL context is current (this function's contract).
            match unsafe { weight_texture(&self.gl) } {
                Ok(t) => self.paint_weights.push(t),
                Err(e) => {
                    eprintln!("mapsloth: paint weights: {e}");
                    return;
                }
            }
        }
        let texture = self.paint_weights[layer];
        // SAFETY: the GL context is current (this function's contract).
        unsafe { upload_weights(&self.gl, texture, width, height, slots, weights) };
    }

    /// The paint sheets for the next frames, by layer position.
    pub fn set_paints(&mut self, paints: Vec<Vec<PaintSlots>>) {
        self.paints = paints;
    }

    /// Draws objects `from..to` of layer buffers `b` (instances in order).
    fn draw_objects(&self, frame: &ViewportFrame, b: &LayerBuffers, from: usize, to: usize) {
        let to = to.min(b.object_count.max(0) as usize);
        if from >= to {
            return;
        }
        let gl = &self.gl;
        // SAFETY: only called from `draw`, with the context current; `from..to` lies within
        // the instances uploaded to `b.object_vbo`, so the attributes stay inside the buffer.
        unsafe {
            self.set_camera(&self.objects, frame);
            gl.uniform_1_f32(self.outline.as_ref(), 0.0);
            gl.bind_vertex_array(Some(b.object_vao));
            // No base instance in GL 3.3 / ES 3.0: point the attributes at `from`.
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(b.object_vbo));
            point_instances(gl, from);
            gl.draw_arrays_instanced(glow::TRIANGLES, 0, 6, (to - from) as i32);
            if from > 0 {
                point_instances(gl, 0);
            }
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
        }
    }

    /// Draws a splat map: the ground's terrain (`through` 1: the base slot
    /// shows through see-through textures) or a layer's paint (0).
    fn draw_splat(
        &self,
        frame: &ViewportFrame,
        weights: glow::Texture,
        t: &TerrainSlots,
        through: f32,
        opacity: f32,
    ) {
        let gl = &self.gl;
        let size = frame.scene.size;
        // SAFETY: only called from `draw`, with the context current; the weight texture and
        // the slot arrays (at most `MAX_SLOTS` entries) are this `Gpu`'s.
        unsafe {
            let u = &self.terrain_uniforms;
            self.set_camera(&self.terrain, frame);
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(weights));
            gl.active_texture(glow::TEXTURE0);
            gl.uniform_1_i32(u.pages.as_ref(), 0);
            gl.uniform_1_i32(u.weights.as_ref(), 2);
            gl.uniform_2_f32(u.map_size.as_ref(), size.x as f32, size.y as f32);
            gl.uniform_2_f32(u.samples.as_ref(), t.samples[0], t.samples[1]);
            gl.uniform_1_f32(u.spc.as_ref(), t.samples_per_cell);
            gl.uniform_1_i32(u.count.as_ref(), t.layer.len().min(MAX_SLOTS) as i32);
            gl.uniform_4_f32_slice(u.uv.as_ref(), &t.uv);
            gl.uniform_1_f32_slice(u.layer.as_ref(), &t.layer);
            gl.uniform_2_f32_slice(u.tile.as_ref(), &t.tile);
            gl.uniform_4_f32_slice(u.color.as_ref(), &t.color);
            gl.uniform_1_f32(u.through.as_ref(), through);
            gl.uniform_1_f32(u.opacity.as_ref(), opacity);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 6);
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, None);
            gl.active_texture(glow::TEXTURE0);
        }
    }

    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_paths(&mut self, data: &[f32]) {
        // SAFETY: the GL context is current (this function's contract); `upload` copies
        // exactly `data`.
        unsafe { upload(&self.gl, self.path_vbo, data) };
        self.path_count = (data.len() / FLOATS_PER_PATH_VERTEX) as i32;
    }

    /// Wall art in the path vertex layout (ADR-0042).
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_walls(&mut self, data: &[f32]) {
        // SAFETY: the GL context is current (this function's contract); `upload` copies
        // exactly `data`.
        unsafe { upload(&self.gl, self.wall_vbo, data) };
        self.wall_count = (data.len() / FLOATS_PER_PATH_VERTEX) as i32;
    }

    /// Replaces the liquid masks (size and RGBA: water, lava, swamp, acid):
    /// the ground's, then each layer's; `None` = no liquids there.
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_fluids(
        &mut self,
        masks: &[Option<(u32, u32, Vec<u8>)>],
    ) -> Result<(), String> {
        let gl = &self.gl;
        for f in &mut self.fluids {
            f.size = None;
        }
        // Textures only up to the last one in use.
        let used = masks.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
        while self.fluids.len() < used {
            // SAFETY: the context is current (this function's contract).
            let mask = unsafe { mask_texture(gl)? };
            self.fluids.push(FluidMap { mask, size: None });
        }
        for (map, mask) in self.fluids.iter_mut().zip(masks) {
            let Some((width, height, rgba)) = mask else {
                continue;
            };
            if !holds(rgba, *width, *height, 1, 4) {
                debug_assert!(false, "liquid mask doesn't match {width} × {height}");
                continue;
            }
            // SAFETY: the GL context is current (this function's contract); `rgba` was checked to
            // hold the `width × height` RGBA texels GL reads.
            unsafe {
                gl.bind_texture(glow::TEXTURE_2D, Some(map.mask));
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    *width as i32,
                    *height as i32,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(rgba)),
                );
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            map.size = Some((*width, *height));
        }
        Ok(())
    }

    /// Replaces the image of the levels below (RGBA, straight alpha, over
    /// the map area).
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_underlay(&mut self, image: &DecodedImage) {
        if !holds(&image.rgba, image.width, image.height, 1, 4) {
            debug_assert!(false, "underlay image is shorter than its size");
            return;
        }
        let gl = &self.gl;
        // SAFETY: the GL context is current (this function's contract); `image.rgba` was
        // checked to hold the `width × height` RGBA texels GL reads.
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.underlay_texture));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                image.width as i32,
                image.height as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&image.rgba)),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
    }

    /// Whether to draw the uploaded image of the levels below.
    pub fn show_underlay(&mut self, on: bool) {
        self.underlay_on = on;
    }

    /// Animation time in seconds for the liquid surface.
    pub fn set_time(&mut self, seconds: f32) {
        self.time = seconds;
    }

    /// Terrain slot placement for the next frames; `None` = no terrain.
    pub fn set_terrain(&mut self, slots: Option<TerrainSlots>) {
        self.terrain_slots = slots;
    }

    /// The vision preview's visible area (light vertex layout); empty = off.
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_vision(&mut self, data: &[f32]) {
        // SAFETY: the GL context is current (this function's contract); `upload` copies
        // exactly `data`.
        unsafe { upload(&self.gl, self.vision_vbo, data) };
        self.vision_count = (data.len() / FLOATS_PER_LIGHT_VERTEX) as i32;
    }

    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_lights(&mut self, data: &[f32]) {
        // SAFETY: the GL context is current (this function's contract); `upload` copies
        // exactly `data`.
        unsafe { upload(&self.gl, self.light_vbo, data) };
        self.light_count = (data.len() / FLOATS_PER_LIGHT_VERTEX) as i32;
    }

    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_selection(&mut self, data: &[f32], clips: &[f32]) {
        // SAFETY: the GL context is current (this function's contract); `upload` and
        // `upload_clips` copy exactly the slices given.
        unsafe {
            upload(&self.gl, self.selection_vbo, data);
            upload_clips(&self.gl, self.selection_clips, clips);
        }
        self.selection_count = (data.len() / FLOATS_PER_OBJECT) as i32;
    }

    /// Uploads `image` (at most [`TILE`] per side) into `slot`, padded with
    /// transparency so no pixels of a previous occupant remain.
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_tile(&mut self, slot: u32, image: &DecodedImage) {
        let (x, y, layer) = atlas::origin(slot);
        let (rgba, mask) = split_masks(image);
        let gl = &self.gl;
        // SAFETY: the GL context is current (this function's contract); `split_masks` pads
        // both images to the `TILE × TILE` texels GL reads.
        unsafe {
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            for (texture, format, data) in [
                (self.pages, glow::RGBA, &rgba),
                (self.masks, glow::RED, &mask),
            ] {
                gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(texture));
                gl.tex_sub_image_3d(
                    glow::TEXTURE_2D_ARRAY,
                    0,
                    x as i32,
                    y as i32,
                    layer as i32,
                    TILE as i32,
                    TILE as i32,
                    1,
                    format,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(data)),
                );
            }
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, None);
        }
        self.mips_dirty = true;
    }

    fn set_camera(&self, p: &Program, frame: &ViewportFrame) {
        let gl = &self.gl;
        // SAFETY: only called from `draw`, with the context current.
        unsafe {
            gl.use_program(Some(p.id));
            let c = frame.camera.center;
            gl.uniform_2_f32(p.center.as_ref(), c.x as f32, c.y as f32);
            gl.uniform_1_f32(p.zoom.as_ref(), frame.camera.zoom as f32);
            gl.uniform_2_f32(
                p.viewport.as_ref(),
                frame.size.x as f32,
                frame.size.y as f32,
            );
        }
    }

    /// Draws into `frame.rect_px` and restores the GL state the UI relies on.
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn draw(&mut self, frame: &ViewportFrame) {
        let gl = &self.gl;
        let [x, y, w, h] = frame.rect_px;
        // SAFETY: the GL context is current (this function's contract); draws only from
        // buffers and textures this `Gpu` created, with vertex counts taken from the uploaded
        // data's lengths.
        unsafe {
            gl.viewport(x, y, w, h);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(x, y, w, h);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::STENCIL_TEST);

            gl.disable(glow::BLEND);
            self.set_camera(&self.ground, frame);
            let size = frame.scene.size;
            gl.uniform_2_f32(self.map_size.as_ref(), size.x as f32, size.y as f32);
            let grid = match frame.scene.grid.kind {
                GridKind::None => 0.0,
                GridKind::Square => 1.0,
                GridKind::HexRow => 2.0,
                GridKind::HexColumn => 3.0,
            };
            gl.uniform_1_f32(self.grid_kind.as_ref(), grid);
            gl.uniform_1_f32(self.overlay.as_ref(), 0.0);
            let b = frame.backdrop;
            let channel = |v: u8| f32::from(v) / 255.0;
            gl.uniform_3_f32(
                self.backdrop.as_ref(),
                channel(b.r),
                channel(b.g),
                channel(b.b),
            );
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 6);

            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            // The levels below, under everything of the current level.
            if self.underlay_on {
                let [texture, map_size] = &self.underlay_uniforms;
                self.set_camera(&self.underlay, frame);
                gl.active_texture(glow::TEXTURE2);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.underlay_texture));
                gl.active_texture(glow::TEXTURE0);
                gl.uniform_1_i32(texture.as_ref(), 2);
                gl.uniform_2_f32(map_size.as_ref(), size.x as f32, size.y as f32);
                gl.bind_vertex_array(Some(self.empty_vao));
                gl.draw_arrays(glow::TRIANGLES, 0, 6);
                gl.active_texture(glow::TEXTURE2);
                gl.bind_texture(glow::TEXTURE_2D, None);
                gl.active_texture(glow::TEXTURE0);
            }
            if self.mips_dirty {
                for texture in [self.pages, self.masks] {
                    gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(texture));
                    gl.generate_mipmap(glow::TEXTURE_2D_ARRAY);
                }
                self.mips_dirty = false;
            }
            // Terrain, floor fills, then the grid above them, then objects.
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.pages));
            if let Some(t) = &self.terrain_slots {
                self.draw_splat(frame, self.weights, t, 1.0, 1.0);
            }
            // The objects' textures stay bound for every layer.
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.masks));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.pages));
            gl.active_texture(glow::TEXTURE3);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.scene_clips));
            gl.active_texture(glow::TEXTURE0);
            self.set_camera(&self.objects, frame);
            gl.uniform_1_i32(self.masks_uniform.as_ref(), 1);
            gl.uniform_1_i32(self.pages_uniform.as_ref(), 0);
            gl.uniform_1_i32(self.clips_uniform.as_ref(), 3);
            // Floor layers, then paths, liquids and the grid (ADR-0043).
            self.draw_layers(frame, 0..self.ground_layers);
            self.draw_strips(frame, self.path_vao, self.path_count);
            self.draw_fluids(frame, 0, 1.0);
            self.set_camera(&self.ground, frame);
            gl.uniform_1_f32(self.overlay.as_ref(), 1.0);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 6);

            // The other layers, wall art below the first Overhead/GM one.
            self.draw_layers(frame, self.ground_layers..self.layer_count);
            if self.walls_before >= self.layer_count {
                self.draw_walls(frame);
            }
            self.set_camera(&self.objects, frame);
            for (vao, count, outline) in [
                (self.marks_vao, self.marks_count, 0.0),
                (self.selection_vao, self.selection_count, 1.0),
            ] {
                if count > 0 && outline > 0.5 {
                    gl.active_texture(glow::TEXTURE3);
                    gl.bind_texture(glow::TEXTURE_2D, Some(self.selection_clips));
                    gl.active_texture(glow::TEXTURE0);
                }
                if count > 0 {
                    gl.uniform_1_f32(self.outline.as_ref(), outline);
                    gl.bind_vertex_array(Some(vao));
                    gl.draw_arrays_instanced(glow::TRIANGLES, 0, 6, count);
                }
            }
            if self.light_count > 0 && frame.light_preview {
                // Darken the map like the VTT will, then let the lights
                // restore it (multiplied onto what is below).
                let darkness = preview_darkness(frame.scene.darkness);
                self.set_camera(&self.shade, frame);
                gl.uniform_4_f32(self.shade_color.as_ref(), 0.0, 0.0, 0.0, darkness);
                gl.bind_vertex_array(Some(self.empty_vao));
                gl.draw_arrays(glow::TRIANGLES, 0, 6);
                self.set_camera(&self.lights, frame);
                gl.uniform_1_f32(self.light_darkness.as_ref(), darkness);
                gl.uniform_1_f32(self.light_time.as_ref(), self.time);
                gl.blend_func(glow::DST_COLOR, glow::ONE);
                gl.bind_vertex_array(Some(self.light_vao));
                gl.draw_arrays(glow::TRIANGLES, 0, self.light_count);
                gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            }
            if self.vision_count > 0 && frame.vision_from.is_some() {
                // Mark what is visible in the stencil buffer, then darken the rest.
                gl.enable(glow::STENCIL_TEST);
                gl.stencil_mask(0xff);
                gl.clear_stencil(0);
                gl.clear(glow::STENCIL_BUFFER_BIT);
                gl.stencil_func(glow::ALWAYS, 1, 0xff);
                gl.stencil_op(glow::KEEP, glow::KEEP, glow::REPLACE);
                gl.color_mask(false, false, false, false);
                self.set_camera(&self.lights, frame);
                gl.bind_vertex_array(Some(self.vision_vao));
                gl.draw_arrays(glow::TRIANGLES, 0, self.vision_count);
                gl.color_mask(true, true, true, true);
                gl.stencil_func(glow::NOTEQUAL, 1, 0xff);
                gl.stencil_op(glow::KEEP, glow::KEEP, glow::KEEP);
                self.set_camera(&self.shade, frame);
                gl.uniform_4_f32(self.shade_color.as_ref(), 0.0, 0.0, 0.0, 0.62);
                gl.bind_vertex_array(Some(self.empty_vao));
                gl.draw_arrays(glow::TRIANGLES, 0, 6);
                gl.disable(glow::STENCIL_TEST);
                // The UI on top (FemtoVG) fills and strokes paths through
                // the stencil buffer and expects it cleared: marks left
                // here filled the wall draft. Clear our rectangle (the
                // scissor is still on) and reset what was changed.
                gl.stencil_func(glow::ALWAYS, 0, 0xff);
                gl.stencil_op(glow::KEEP, glow::KEEP, glow::KEEP);
                gl.stencil_mask(0xff);
                gl.clear_stencil(0);
                gl.clear(glow::STENCIL_BUFFER_BIT);
            }

            gl.disable(glow::SCISSOR_TEST);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, None);
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        }
    }

    /// # Safety
    /// The GL context must be current.
    pub unsafe fn delete(self) {
        let gl = &self.gl;
        // SAFETY: the GL context is current (this function's contract); deletes only objects
        // this `Gpu` created, and `self` is consumed, so none is used again.
        unsafe {
            gl.delete_program(self.ground.id);
            gl.delete_program(self.objects.id);
            gl.delete_program(self.fills.id);
            gl.delete_program(self.lights.id);
            gl.delete_program(self.terrain.id);
            gl.delete_program(self.paths.id);
            gl.delete_vertex_array(self.path_vao);
            gl.delete_buffer(self.path_vbo);
            gl.delete_vertex_array(self.wall_vao);
            gl.delete_buffer(self.wall_vbo);
            gl.delete_program(self.fluid.id);
            for f in &self.fluids {
                gl.delete_texture(f.mask);
            }
            gl.delete_texture(self.scene_clips);
            gl.delete_texture(self.selection_clips);
            gl.delete_texture(self.art_clips);
            gl.delete_program(self.underlay.id);
            gl.delete_texture(self.underlay_texture);
            gl.delete_texture(self.weights);
            for t in &self.paint_weights {
                gl.delete_texture(*t);
            }
            gl.delete_program(self.shade.id);
            gl.delete_vertex_array(self.vision_vao);
            gl.delete_buffer(self.vision_vbo);
            gl.delete_vertex_array(self.light_vao);
            gl.delete_buffer(self.light_vbo);
            for b in self.layers.iter().chain(&self.art) {
                gl.delete_vertex_array(b.fill_vao);
                gl.delete_buffer(b.fill_vbo);
                gl.delete_vertex_array(b.path_vao);
                gl.delete_buffer(b.path_vbo);
                gl.delete_vertex_array(b.object_vao);
                gl.delete_buffer(b.object_vbo);
            }
            gl.delete_vertex_array(self.empty_vao);
            gl.delete_vertex_array(self.marks_vao);
            gl.delete_buffer(self.marks_vbo);
            gl.delete_vertex_array(self.selection_vao);
            gl.delete_buffer(self.selection_vbo);
            gl.delete_texture(self.pages);
            gl.delete_texture(self.masks);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_data_is_checked_against_what_gl_reads() {
        assert!(holds(&[0; 16], 2, 2, 1, 4));
        assert!(holds(&[0; 32], 2, 2, 2, 4), "two layers");
        assert!(!holds(&[0; 15], 2, 2, 1, 4), "one byte short");
        assert!(
            !holds(&[0; 4], u32::MAX, u32::MAX, usize::MAX, 4),
            "no overflow"
        );
    }

    #[test]
    fn pure_red_becomes_gray_with_mask() {
        let image = DecodedImage {
            width: 3,
            height: 1,
            rgba: vec![
                90, 0, 0, 255, // colorable mask pixel
                90, 40, 20, 255, // brown wood: untouched
                0, 0, 0, 0, // transparent: untouched
            ],
        };
        let (rgba, mask) = split_masks(&image);
        assert_eq!(&rgba[0..4], &[90, 90, 90, 255]);
        assert_eq!(&rgba[4..8], &[90, 40, 20, 255]);
        assert_eq!(&mask[0..3], &[255, 0, 0]);
        assert_eq!(
            rgba.len(),
            (TILE * TILE * 4) as usize,
            "padded to a full slot"
        );
    }

    #[test]
    fn terrain_weights_go_four_slots_per_layer() {
        // Two samples of six slots: two layers, the second half empty.
        let weights = [1, 2, 3, 4, 5, 6, 11, 12, 13, 14, 15, 16];
        assert_eq!(
            weight_layers(6, &weights),
            [1, 2, 3, 4, 11, 12, 13, 14, 5, 6, 0, 0, 15, 16, 0, 0]
        );
    }
}
