//! Encodes baked images for the exporters (ADR-0118): PNG, lossless WebP
//! or JPEG, in pure Rust, and base64 where bytes go into text. A helper
//! the export adapters and the MCP server share, no adapter itself: it
//! writes no files.

use image::{
    ExtendedColorType, ImageEncoder, ImageResult,
    codecs::{jpeg::JpegEncoder, png::PngEncoder, webp::WebPEncoder},
};
use mapsloth_application::ports::DecodedImage;
use mapsloth_plugin_api::{ExportError, ImageFormat};

/// How much of a JPEG's detail is kept, of 100: no visible loss on maps.
const JPEG_QUALITY: u8 = 88;

/// The longest side a WebP image can have, in pixels.
const MAX_WEBP_SIDE: u32 = 16_383;

/// Whether no pixel of `image` is see-through.
pub fn opaque(image: &DecodedImage) -> bool {
    let (pixels, _) = image.rgba.as_chunks::<4>();
    pixels.iter().all(|p| p[3] == u8::MAX)
}

/// The format `image` is written in when `wanted` is asked for: JPEG has
/// no transparency, so see-through images are WebP then.
pub fn fitting(image: &DecodedImage, wanted: ImageFormat) -> ImageFormat {
    match wanted {
        ImageFormat::Jpeg if !opaque(image) => ImageFormat::WebP,
        other => other,
    }
}

/// `image` as `format`. What is see-through is white in a JPEG.
pub fn encode(image: &DecodedImage, format: ImageFormat) -> Result<Vec<u8>, ExportError> {
    let (width, height) = (image.width, image.height);
    if image.rgba.len() != width as usize * height as usize * 4 {
        return Err(ExportError::Encode(
            "image size doesn't match its pixels".into(),
        ));
    }
    if format == ImageFormat::WebP && width.max(height) > MAX_WEBP_SIDE {
        return Err(ExportError::Encode(format!(
            "WebP images can't be larger than {MAX_WEBP_SIDE} pixels: use a lower resolution or PNG"
        )));
    }
    let mut out = Vec::new();
    write(image, format, &mut out).map_err(|e| ExportError::Encode(e.to_string()))?;
    Ok(out)
}

fn write(image: &DecodedImage, format: ImageFormat, out: &mut Vec<u8>) -> ImageResult<()> {
    let (width, height) = (image.width, image.height);
    let rgba = ExtendedColorType::Rgba8;
    match format {
        ImageFormat::Png => PngEncoder::new(out).write_image(&image.rgba, width, height, rgba),
        ImageFormat::WebP => {
            WebPEncoder::new_lossless(out).write_image(&image.rgba, width, height, rgba)
        }
        ImageFormat::Jpeg => JpegEncoder::new_with_quality(out, JPEG_QUALITY).write_image(
            &on_white(&image.rgba),
            width,
            height,
            ExtendedColorType::Rgb8,
        ),
    }
}

/// RGBA pixels as RGB on white.
fn on_white(rgba: &[u8]) -> Vec<u8> {
    let (pixels, _) = rgba.as_chunks::<4>();
    let white = u32::from(u8::MAX);
    pixels
        .iter()
        .flat_map(|&[r, g, b, a]| {
            let a = u32::from(a);
            [r, g, b].map(|c| ((u32::from(c) * a + white * (white - a)) / white) as u8)
        })
        .collect()
}

/// Encoded bytes as text: standard base64 (RFC 4648) with padding.
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0x00]), "//4A");
    }

    fn pixel(alpha: u8) -> DecodedImage {
        DecodedImage {
            width: 2,
            height: 1,
            rgba: vec![200, 40, 0, alpha, 200, 40, 0, alpha],
        }
    }

    #[test]
    fn png_and_webp_keep_every_pixel() {
        for (format, name) in [
            (ImageFormat::Png, image::ImageFormat::Png),
            (ImageFormat::WebP, image::ImageFormat::WebP),
        ] {
            let bytes = encode(&pixel(128), format).unwrap();
            assert_eq!(image::guess_format(&bytes).unwrap(), name);
            let read = image::load_from_memory(&bytes).unwrap().to_rgba8();
            assert_eq!(read.into_raw(), pixel(128).rgba);
        }
    }

    #[test]
    fn jpeg_is_for_opaque_images() {
        assert_eq!(fitting(&pixel(255), ImageFormat::Jpeg), ImageFormat::Jpeg);
        assert_eq!(fitting(&pixel(254), ImageFormat::Jpeg), ImageFormat::WebP);
        assert_eq!(fitting(&pixel(254), ImageFormat::Png), ImageFormat::Png);
        let bytes = encode(&pixel(0), ImageFormat::Jpeg).unwrap();
        let read = image::load_from_memory(&bytes).unwrap().to_rgb8();
        assert!(read.into_raw().iter().all(|c| *c > 250), "white");
    }

    #[test]
    fn what_cannot_be_encoded_says_so() {
        let mut broken = pixel(255);
        broken.rgba.pop();
        assert!(encode(&broken, ImageFormat::Png).is_err());
        let wide = DecodedImage {
            width: MAX_WEBP_SIDE + 1,
            height: 1,
            rgba: vec![255; (MAX_WEBP_SIDE as usize + 1) * 4],
        };
        let error = encode(&wide, ImageFormat::WebP).unwrap_err().to_string();
        assert!(error.contains("lower resolution"), "{error}");
        assert!(encode(&wide, ImageFormat::Png).is_ok());
    }
}
