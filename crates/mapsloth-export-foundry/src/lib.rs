//! Driven adapter: Foundry VTT exporter (ADR-0027) and the direct export
//! into a running world (ADR-0073).
//!
//! Writes scene data for Foundry's "Import Data" (`<name>.json`) and the
//! baked background next to it (`<name>.png`, or WebP or JPEG, ADR-0118). Walls become wall documents
//! per segment (door spans become door walls), lights become ambient
//! lights. Coordinates are pixels; light radii are in the grid's units.

mod leveldb;
mod link;
mod packager;
mod regions;
mod scene;
mod tiles;
mod walls;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

pub use link::{FoundryVttLink, Roots};
use mapsloth_application::{
    bake::{LevelBake, SeparateArt, animated, export_levels},
    ports::DecodedImage,
    tiles::{look_key, tiled},
};
use mapsloth_domain::scene::{ContentHash, Scene};
use mapsloth_image_encoding::{encode, fitting};
use mapsloth_plugin_api::{ExportError, Exporter, ImageFormat, VttData, level_path, level_paths};
pub use packager::FoundryMapPackager;
pub use scene::{FOUNDRY_CORE_VERSION, foundry};
use walls::DoorTextures;

/// Writes Foundry VTT scene data and its background image.
#[derive(Debug, Default, Clone, Copy)]
pub struct FoundryExporter {
    /// The images' format.
    pub images: ImageFormat,
}

impl Exporter for FoundryExporter {
    fn name(&self) -> &str {
        "Foundry VTT scene"
    }

    fn extension(&self) -> &str {
        "json"
    }

    fn with_images(&self, images: ImageFormat) -> Option<Arc<dyn Exporter>> {
        Some(Arc::new(Self { images }))
    }

    // Stairs as Change Level and Teleport Token regions (ADR-0033).
    fn vtt_data(&self) -> VttData {
        VttData {
            walls: true,
            doors: true,
            lights: true,
            light_directions: true,
            stairs: true,
            tiles: true,
        }
    }

    /// One Foundry v14 scene with a level per MapSloth level; each level's
    /// background and foreground images are written next to the JSON.
    fn export(&self, scene: &Scene, levels: &[LevelBake], path: &Path) -> Result<(), ExportError> {
        self.export_separate(scene, levels, &SeparateArt::default(), path)
    }

    // Doors with an image become Foundry's animated doors (ADR-0066).
    fn animates_doors(&self) -> bool {
        true
    }

    /// Objects on tile layers become Foundry tiles (ADR-0084).
    fn takes_tiles(&self) -> bool {
        true
    }

    /// [`export`](Exporter::export), with the door images written next to
    /// the JSON and used as the doors' textures.
    fn export_separate(
        &self,
        scene: &Scene,
        levels: &[LevelBake],
        art: &SeparateArt,
        path: &Path,
    ) -> Result<(), ExportError> {
        let package = package(scene, levels, art, path, self.images);
        for (file, image) in &package.images {
            save_image(image, file, fitting(image, self.images))?;
        }
        let text = serde_json::to_string_pretty(&package.document)
            .map_err(|e| ExportError::Encode(e.to_string()))?;
        std::fs::write(path, text).map_err(|e| ExportError::Io(format!("{}: {e}", path.display())))
    }

    /// The JSON, and each level's background and foreground (if its
    /// overhead layers hold art) next to it. With JPEG, an image's
    /// transparency decides its format only once it is baked: both are
    /// listed.
    fn files(&self, scene: &Scene, path: &Path) -> Vec<PathBuf> {
        let mut files = vec![path.to_path_buf()];
        files.extend(images(scene, path, self.images));
        if self.images == ImageFormat::Jpeg {
            files.extend(images(scene, path, ImageFormat::WebP));
        }
        files
    }

    /// Levels as Foundry draws them: roofs above tokens, upper floors
    /// transparent (ADR-0044).
    fn split_overhead(&self) -> bool {
        true
    }

    /// The map file beside the scene's JSON, of its name (ADR-0096).
    fn map_copy(&self, path: &Path) -> Option<PathBuf> {
        Some(path.with_extension("slothmap"))
    }
}

/// The image files of an export of `scene` to `path`, all in `format`.
fn images(scene: &Scene, path: &Path, format: ImageFormat) -> Vec<PathBuf> {
    let backgrounds = level_paths(&path.with_extension(format.extension()), scene);
    let mut files = Vec::new();
    for (background, (_, foreground)) in backgrounds.into_iter().zip(export_levels(scene, true)) {
        if foreground {
            files.push(foreground_path(&background, format));
        }
        files.push(background);
    }
    let mut arts: Vec<&ContentHash> = scene
        .doors
        .iter()
        .filter(|d| animated(d))
        .filter_map(|d| d.art.as_ref())
        .collect();
    arts.sort();
    arts.dedup();
    files.extend(arts.into_iter().map(|a| door_path(path, a, format)));
    let mut looks: Vec<String> = tiled(scene)
        .into_iter()
        .map(|(_, _, o)| look_key(o))
        .collect();
    looks.sort();
    looks.dedup();
    files.extend(looks.iter().map(|k| tile_path(path, k, format)));
    files
}

/// An export in memory: the scene data and every image with the file it
/// goes to (its `src` in the data is [`image_src`] of that file).
struct Package<'a> {
    document: serde_json::Value,
    images: Vec<(PathBuf, &'a DecodedImage)>,
}

/// The export of `scene` to the JSON file `path`: level images next to it
/// (one per level, foregrounds where a level has overhead art) and the
/// door images Foundry draws itself, named for images in `format`.
fn package<'a>(
    scene: &Scene,
    levels: &'a [LevelBake],
    art: &'a SeparateArt,
    path: &Path,
    format: ImageFormat,
) -> Package<'a> {
    let mut files = Vec::new();
    let mut textures = DoorTextures::new();
    for door in &art.doors {
        let file = door_path(path, &door.asset, fitting(&door.image, format));
        textures.insert(door.asset.clone(), (image_src(&file), door.pixels_per_cell));
        files.push((file, &door.image));
    }
    let mut images = Vec::with_capacity(levels.len());
    for (i, level) in levels.iter().enumerate() {
        let extension = fitting(&level.baked.image, format).extension();
        let background = level_path(&path.with_extension(extension), levels, i);
        let foreground = level.foreground.as_ref().map(|baked| {
            let file = foreground_path(&background, fitting(&baked.image, format));
            let src = image_src(&file);
            files.push((file, &baked.image));
            src
        });
        images.push(LevelImages {
            background: image_src(&background),
            foreground,
        });
        files.push((background, &level.baked.image));
    }
    let mut srcs = HashMap::new();
    for tile in &art.tile_images {
        let file = tile_path(path, &tile.key, fitting(&tile.image, format));
        srcs.insert(tile.key.clone(), image_src(&file));
        files.push((file, &tile.image));
    }
    let mut document = foundry(scene, levels, &images, &textures);
    let tiles = tiles::tile_docs(&art.tiles, levels, &srcs);
    if !tiles.is_empty() {
        document["tiles"] = serde_json::Value::Array(tiles);
    }
    Package {
        document,
        images: files,
    }
}

/// A level's image files, as paths in Foundry's user data (see
/// [`image_src`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelImages {
    /// Drawn below tokens.
    pub background: String,
    /// Drawn above tokens (roofs, canopies), if the level has such art.
    pub foreground: Option<String>,
}

fn save_image(image: &DecodedImage, path: &Path, format: ImageFormat) -> Result<(), ExportError> {
    std::fs::write(path, encode(image, format)?)
        .map_err(|e| ExportError::Io(format!("{}: {e}", path.display())))
}

/// Where exports go in Foundry's user data: the export folder is copied
/// into `Data/mapsloth/` as it is (e.g. `Data/mapsloth/village/`).
pub const DATA_FOLDER: &str = "mapsloth";

/// The path Foundry finds image `path` at once its export folder is copied
/// into `Data/mapsloth/`: `mapsloth/<export folder>/<file>`.
fn image_src(path: &Path) -> String {
    let file = path
        .file_name()
        .map_or_else(|| "map.png".into(), |n| n.to_string_lossy().into_owned());
    match path.parent().and_then(Path::file_name) {
        Some(folder) => format!("{DATA_FOLDER}/{}/{file}", folder.to_string_lossy()),
        None => file,
    }
}

/// The file for the tile image `key` (an asset and look, ADR-0084):
/// `<map>-tile-<key>.<ext>` next to the JSON.
fn tile_path(path: &Path, key: &str, format: ImageFormat) -> PathBuf {
    let stem = path
        .file_stem()
        .map_or_else(|| "map".into(), |s| s.to_string_lossy().into_owned());
    path.with_file_name(format!("{stem}-tile-{key}.{}", format.extension()))
}

/// Where a door image goes: `<map>-door-<hash start>.<ext>` next to the JSON.
fn door_path(path: &Path, asset: &ContentHash, format: ImageFormat) -> PathBuf {
    let stem = path
        .file_stem()
        .map_or_else(|| "map".into(), |s| s.to_string_lossy().into_owned());
    let hex = asset.as_str().trim_start_matches("sha256-");
    path.with_file_name(format!(
        "{stem}-door-{}.{}",
        &hex[..hex.len().min(12)],
        format.extension()
    ))
}

/// `map-1-ground.png` → `map-1-ground-foreground.png`.
fn foreground_path(background: &Path, format: ImageFormat) -> PathBuf {
    let stem = background
        .file_stem()
        .map_or_else(|| "map".into(), |s| s.to_string_lossy().into_owned());
    background.with_file_name(format!("{stem}-foreground.{}", format.extension()))
}

#[cfg(test)]
mod tests;
