//! Buffers and textures: creating them and uploading into them.

use glow::HasContext;

use crate::{
    atlas::{PAGE, PAGES, TILE},
    fills::FLOATS_PER_VERTEX,
    instances::FLOATS_PER_OBJECT,
};

/// Texels per row of a clip texture (the object shader's `% 1024`).
const CLIP_ROW: usize = 1024;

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

/// A texture array for a weight map (linear, clamped).
///
/// # Safety
/// The GL context must be current.
pub(super) unsafe fn weight_texture(gl: &glow::Context) -> Result<glow::Texture, String> {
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
pub(super) unsafe fn mask_texture(gl: &glow::Context) -> Result<glow::Texture, String> {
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
pub(super) unsafe fn upload_weights(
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
pub(super) fn weight_layers(slots: usize, weights: &[u8]) -> Vec<u8> {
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
pub(super) fn holds(
    data: &[u8],
    width: u32,
    height: u32,
    depth: usize,
    bytes_per_texel: usize,
) -> bool {
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(depth))
        .and_then(|n| n.checked_mul(bytes_per_texel))
        .is_some_and(|needed| data.len() >= needed)
}

/// A texture holding clip polygon vertices, one RG32F texel each.
pub(super) unsafe fn clip_texture(gl: &glow::Context) -> Result<glow::Texture, String> {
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
pub(super) unsafe fn upload_clips(gl: &glow::Context, texture: glow::Texture, data: &[f32]) {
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

pub(super) unsafe fn upload(gl: &glow::Context, vbo: glow::Buffer, data: &[f32]) {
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
pub(super) unsafe fn texture_array(
    gl: &glow::Context,
    format: u32,
) -> Result<glow::Texture, String> {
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

/// A vertex array reading per-vertex data (`floats` per vertex, with the
/// given `(location, size, byte offset)` attributes) from a new buffer.
pub(super) unsafe fn attribute_buffer(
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
pub(super) unsafe fn vertex_buffer(
    gl: &glow::Context,
) -> Result<(glow::VertexArray, glow::Buffer), String> {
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

/// Points the bound vertex array's instance attributes at instance `first`
/// of the buffer bound to `ARRAY_BUFFER`.
///
/// # Safety
/// The GL context must be current, with an instance vertex array and its
/// buffer bound.
pub(super) unsafe fn point_instances(gl: &glow::Context, first: usize) {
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

pub(super) unsafe fn instance_buffer(
    gl: &glow::Context,
) -> Result<(glow::VertexArray, glow::Buffer), String> {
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
