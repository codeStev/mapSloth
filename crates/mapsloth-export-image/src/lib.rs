//! Driven adapter: exports the baked map as a PNG image (ADR-0027).

use std::path::Path;

use image::{ImageFormat, RgbaImage};
use mapsloth_application::bake::Baked;
use mapsloth_domain::scene::Scene;
use mapsloth_plugin_api::{ExportError, Exporter};

/// Writes the baked map as a PNG file.
#[derive(Debug, Default, Clone, Copy)]
pub struct PngExporter;

impl Exporter for PngExporter {
    fn name(&self) -> &str {
        "Image (PNG)"
    }

    fn extension(&self) -> &str {
        "png"
    }

    fn export(&self, _: &Scene, baked: &Baked, path: &Path) -> Result<(), ExportError> {
        let image = RgbaImage::from_raw(
            baked.image.width,
            baked.image.height,
            baked.image.rgba.clone(),
        )
        .ok_or_else(|| ExportError::Encode("image size doesn't match its pixels".into()))?;
        image
            .save_with_format(path, ImageFormat::Png)
            .map_err(|e| ExportError::Io(format!("{}: {e}", path.display())))
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_application::ports::DecodedImage;
    use mapsloth_domain::{geometry::Point, id::SceneId, scene::Grid};

    use super::*;

    #[test]
    fn writes_a_png_with_the_baked_pixels() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("map.png");
        let baked = Baked {
            image: DecodedImage {
                width: 2,
                height: 1,
                rgba: vec![255, 0, 0, 255, 0, 0, 255, 128],
            },
            pixels_per_cell: 1,
            missing: Vec::new(),
        };
        let scene = Scene::new(
            SceneId(1),
            "t",
            Grid::default(),
            Point::new(2.0, 1.0),
            vec![],
        );
        PngExporter.export(&scene, &baked, &path).unwrap();
        let read = image::open(&path).unwrap().to_rgba8();
        assert_eq!(read.into_raw(), baked.image.rgba);
    }
}
