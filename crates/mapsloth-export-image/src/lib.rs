//! Driven adapter: exports the baked map as a PNG image (ADR-0027).

use std::path::{Path, PathBuf};

use image::{ImageFormat, RgbaImage};
use mapsloth_application::bake::LevelBake;
use mapsloth_domain::scene::Scene;
use mapsloth_plugin_api::{ExportError, Exporter, level_path, level_paths};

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

    fn export(&self, _: &Scene, levels: &[LevelBake], path: &Path) -> Result<(), ExportError> {
        for (i, level) in levels.iter().enumerate() {
            let baked = &level.baked;
            let file = level_path(path, levels, i);
            RgbaImage::from_raw(
                baked.image.width,
                baked.image.height,
                baked.image.rgba.clone(),
            )
            .ok_or_else(|| ExportError::Encode("image size doesn't match its pixels".into()))?
            .save_with_format(&file, ImageFormat::Png)
            .map_err(|e| ExportError::Io(format!("{}: {e}", file.display())))?;
        }
        Ok(())
    }

    fn files(&self, scene: &Scene, path: &Path) -> Vec<PathBuf> {
        level_paths(path, scene)
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_application::{bake::Baked, ports::DecodedImage};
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
        let level = LevelBake {
            info: scene.level.clone(),
            baked: baked.clone(),
            foreground: None,
        };
        PngExporter.export(&scene, &[level], &path).unwrap();
        let read = image::open(&path).unwrap().to_rgba8();
        assert_eq!(read.into_raw(), baked.image.rgba);
    }
}
