//! The renderer's shaders (GLSL 330 / ES 300 without the version line).

pub(super) const CAMERA: &str = r#"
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
pub(super) const GROUND_VS: &str = r#"
out vec2 v_world;
void main() {
    vec2 c = C[gl_VertexID];
    gl_Position = vec4(c, 0.0, 1.0);
    v_world = u_center + vec2(c.x, -c.y) * u_viewport * 0.5 / u_zoom;
}
"#;
pub(super) const GROUND_FS: &str = r#"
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
pub(super) const UNDERLAY_FS: &str = r#"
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
pub(super) const SHADE_FS: &str = r#"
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
pub(super) const TERRAIN_FS: &str = r#"
uniform highp sampler2DArray u_pages;
uniform highp sampler2DArray u_masks;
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
            t.gb *= 1.0 - textureGrad(u_masks, vec3(uv, u_slot_layer[i]),
                                      dx / u_slot_tile[i] * size, dy / u_slot_tile[i] * size).r;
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
pub(super) const PATH_VS: &str = r#"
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
pub(super) const PATH_FS: &str = r#"
uniform highp sampler2DArray u_pages;
uniform highp sampler2DArray u_masks;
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
    // A wall's shadow (ADR-0133).
    if (v_layer < -1.5) {
        o = vec4(0.0, 0.0, 0.0, a);
        return;
    }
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
    // Colorable masks are stored as gray: without a colour they stay red.
    t.gb *= 1.0 - textureGrad(u_masks, vec3(uv, v_layer), dx, dy).r;
    o = vec4(t.rgb * t.a, t.a) * a;
}
"#;

/// Liquids: one mask channel per kind (water, lava, swamp, acid) with
/// soft shores, depth tint and an animated surface.
pub(super) const FLUID_FS: &str = r#"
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
pub(super) const FILL_VS: &str = r#"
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
pub(super) const FILL_FS: &str = r#"
uniform highp sampler2DArray u_pages;
uniform highp sampler2DArray u_masks;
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
    // Colorable masks are stored as gray: without a colour they stay red.
    t.gb *= 1.0 - textureGrad(u_masks, vec3(uv, v_layer), dx, dy).r;
    // Tinted (colorable) textures are shading only: grey ones and red
    // masks alike take the tint (their brightest channel is the shade).
    vec3 rgb = t.rgb;
    if (any(notEqual(v_color.rgb, vec3(v_color.a)))) rgb = vec3(max(t.r, max(t.g, t.b)));
    o = vec4(rgb * t.a * v_light, t.a) * v_color;
}
"#;

/// Light preview: fans with a radial falloff, added onto the map.
pub(super) const LIGHT_VS: &str = r#"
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
pub(super) const LIGHT_FS: &str = r#"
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
pub(super) const OBJECT_VS: &str = r#"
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
pub(super) const OBJECT_FS: &str = r#"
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
        // Soft edge along the cut, reaching half a pixel out, so that pieces
        // smaller than a pixel don't slip through between two samples.
        float out_of = inside ? near : -near;
        fade = clamp(out_of + 0.5, 0.0, 1.0);
        if (fade <= 0.0 || (!inside && u_outline > 0.5)) discard;
        d = min(d, near);
        // Darkened like a crack.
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
