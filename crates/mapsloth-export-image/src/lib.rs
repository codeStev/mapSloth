//! Driven adapter: exports the baked map as an image (ADR-0027), PNG,
//! WebP or JPEG (ADR-0118).

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use mapsloth_application::bake::LevelBake;
use mapsloth_domain::scene::Scene;
use mapsloth_image_encoding::encode;
use mapsloth_plugin_api::{ExportError, Exporter, ImageFormat, level_path, level_paths};

/// Writes the baked map as an image file.
#[derive(Debug, Default, Clone, Copy)]
pub struct ImageExporter {
    /// The image's format.
    pub images: ImageFormat,
}

impl Exporter for ImageExporter {
    fn name(&self) -> &str {
        "Image"
    }

    fn extension(&self) -> &str {
        self.images.extension()
    }

    fn with_images(&self, images: ImageFormat) -> Option<Arc<dyn Exporter>> {
        Some(Arc::new(Self { images }))
    }

    fn export(&self, _: &Scene, levels: &[LevelBake], path: &Path) -> Result<(), ExportError> {
        for (i, level) in levels.iter().enumerate() {
            let file = level_path(path, levels, i);
            let bytes = encode(&level.baked.image, self.images)?;
            std::fs::write(&file, bytes)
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
    fn writes_the_baked_pixels_in_the_format_chosen() {
        let dir = tempfile::tempdir().unwrap();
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
        for images in [ImageFormat::Png, ImageFormat::WebP] {
            let exporter = ImageExporter::default().with_images(images).unwrap();
            let path = dir.path().join("map").with_extension(exporter.extension());
            exporter
                .export(&scene, std::slice::from_ref(&level), &path)
                .unwrap();
            let read = image::open(&path).unwrap().to_rgba8();
            assert_eq!(read.into_raw(), baked.image.rgba);
        }
        let jpeg = ImageExporter {
            images: ImageFormat::Jpeg,
        };
        let path = dir.path().join("map.jpg");
        jpeg.export(&scene, &[level], &path).unwrap();
        assert_eq!(image::open(&path).unwrap().width(), 2);
    }
}
