//! Exporting a map with an [`Exporter`]: where the files go, which are
//! there already, and the export itself, the same for the app and for
//! service plugins.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use mapsloth_application::{
    bake::{BakeError, BakeOptions, LevelBake, SeparateArt, for_export},
    ports::{AssetImages, AssetLookup, SceneRepository},
    progress::{Progress, Steps},
};
use mapsloth_domain::scene::{ContentHash, Scene};

use crate::{ExportError, Exporter, ImageFormat};

/// A map baked for a format.
#[derive(Debug, Clone, PartialEq)]
pub struct BakedMap {
    /// The levels, bottom first.
    pub levels: Vec<LevelBake>,
    /// What the VTT draws itself (door images, tiles).
    pub art: SeparateArt,
    /// Assets that couldn't be decoded and were left out, sorted.
    pub missing: Vec<ContentHash>,
}

/// Bakes `scene` the way `exporter` wants it ([`Exporter::split_overhead`],
/// [`Exporter::drawn_by_vtt`]), for a file or to be sent to a VTT;
/// `progress` hears of each level before.
pub fn bake_for(
    exporter: &dyn Exporter,
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    pixels_per_cell: u32,
    progress: &mut Progress<'_>,
) -> Result<BakedMap, BakeError> {
    let (levels, art) = for_export(
        scene,
        assets,
        images,
        BakeOptions { pixels_per_cell },
        exporter.split_overhead(),
        exporter.drawn_by_vtt(),
        progress,
    )?;
    let mut missing: Vec<ContentHash> = levels
        .iter()
        .flat_map(|l| l.baked.missing.iter().cloned())
        .collect();
    missing.sort();
    missing.dedup();
    Ok(BakedMap {
        levels,
        art,
        missing,
    })
}

/// An export to run, with what it works with.
pub struct ExportJob<'a> {
    /// Writes the format.
    pub exporter: &'a dyn Exporter,
    /// Saves the map's copy ([`Exporter::map_copy`]).
    pub maps: &'a dyn SceneRepository,
    /// The assets' sizes and kinds.
    pub assets: &'a dyn AssetLookup,
    /// The assets' images.
    pub images: &'a dyn AssetImages,
    /// The resolution.
    pub pixels_per_cell: u32,
}

/// What an export wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exported {
    /// Every file of the export, the map's copy too, sorted.
    pub files: Vec<PathBuf>,
    /// The map's copy, if the format takes one along.
    pub map_copy: Option<PathBuf>,
    /// Assets that couldn't be decoded and were left out, sorted.
    pub missing: Vec<ContentHash>,
}

impl ExportJob<'_> {
    /// Bakes `scene` and writes it to `path` (see [`export_path`]), making
    /// its folder, together with the map's copy (ADR-0096). Replaces what
    /// is there: ask first ([`existing_export_files`]). `progress` hears
    /// each step; stopped by it, nothing is written.
    pub fn run(
        &self,
        scene: &Scene,
        path: &Path,
        progress: &mut Steps<'_>,
    ) -> Result<Exported, ExportError> {
        let baked = bake_for(
            self.exporter,
            scene,
            self.assets,
            self.images,
            self.pixels_per_cell,
            &mut |done, count| progress(&baking(done, count), Some(baked_share(done, count))),
        )?;
        progress("Writing the files…", Some(BAKED))?;
        make_folder_of(path)?;
        let map_copy = self.exporter.map_copy(path);
        if let Some(copy) = &map_copy {
            self.maps
                .save(scene, copy)
                .map_err(|e| ExportError::Io(format!("the map's copy {}: {e}", copy.display())))?;
        }
        self.exporter
            .export_separate(scene, &baked.levels, &baked.art, path)?;
        Ok(Exported {
            files: existing_export_files(self.exporter, scene, path),
            map_copy,
            missing: baked.missing,
        })
    }
}

/// How much of an export or a send is done once all is baked.
pub const BAKED: f32 = 0.6;

/// What an export or a send tells before it bakes level `done` of `count`.
pub fn baking(done: usize, count: usize) -> String {
    match count {
        0 | 1 => "Drawing the map…".into(),
        _ => format!("Drawing level {} of {count}…", done + 1),
    }
}

/// How much of an export or a send is done after `done` of `count` levels.
pub fn baked_share(done: usize, count: usize) -> f32 {
    BAKED * done as f32 / count.max(1) as f32
}

/// Makes the folder the file `path` goes into, if it isn't there.
pub(crate) fn make_folder_of(path: &Path) -> Result<(), ExportError> {
    match path.parent() {
        Some(folder) => fs::create_dir_all(folder)
            .map_err(|e| ExportError::Io(format!("{}: {e}", folder.display()))),
        None => Ok(()),
    }
}

/// Which of `exporters` writes files with `extension`: one as it is, else
/// one with other images (a `.webp` named while PNG is set).
pub fn exporter_for(exporters: &[Arc<dyn Exporter>], extension: &str) -> Option<Arc<dyn Exporter>> {
    let as_they_are = exporters.iter().cloned();
    let with_other_images = exporters
        .iter()
        .flat_map(|e| ImageFormat::ALL.map(|images| e.with_images(images)))
        .flatten();
    as_they_are
        .chain(with_other_images)
        .find(|e| e.extension() == extension)
}

/// Where an export to the chosen file `chosen` goes: into a folder of the
/// file's name next to it (`exports/village.json` →
/// `exports/village/village.json`), so each export keeps its files
/// together. A file chosen inside such a folder already stays there.
pub fn export_path(chosen: &Path) -> PathBuf {
    let (Some(dir), Some(stem), Some(name)) =
        (chosen.parent(), chosen.file_stem(), chosen.file_name())
    else {
        return chosen.to_path_buf();
    };
    if dir.file_name() == Some(stem) {
        return chosen.to_path_buf();
    }
    dir.join(stem).join(name)
}

/// The file for level `index` when exporting `levels` to `path`: `path`
/// itself for a single level, else `<stem>-<level name>.<ext>` next to it.
pub fn level_path(path: &Path, levels: &[LevelBake], index: usize) -> PathBuf {
    let names: Vec<&str> = levels.iter().map(|l| l.info.name.as_str()).collect();
    level_file(path, &names, index)
}

/// [`level_path`] for every level of `scene`, bottom first, before it is
/// baked.
pub fn level_paths(path: &Path, scene: &Scene) -> Vec<PathBuf> {
    let levels = scene.levels();
    let names: Vec<&str> = levels.iter().map(|l| l.name.as_str()).collect();
    (0..names.len().max(1))
        .map(|i| level_file(path, &names, i))
        .collect()
}

/// The files `exporter` would write for `scene` at `path` (with the map's
/// copy, [`Exporter::map_copy`]) that exist already, sorted, so the user
/// can be asked once before an export replaces any of them.
pub fn existing_export_files(exporter: &dyn Exporter, scene: &Scene, path: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = exporter
        .files(scene, path)
        .into_iter()
        .chain(exporter.map_copy(path))
        .filter(|f| f.exists())
        .collect();
    files.sort();
    files.dedup();
    files
}

fn level_file(path: &Path, names: &[&str], index: usize) -> PathBuf {
    if names.len() <= 1 {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .map_or_else(|| "map".into(), |s| s.to_string_lossy().into_owned());
    let name: String = names
        .get(index)
        .copied()
        .unwrap_or("level")
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let name = name.trim_matches('-');
    let name = if name.is_empty() {
        format!("level-{}", index + 1)
    } else {
        format!("{}-{name}", index + 1)
    };
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned());
    let file = match ext {
        Some(ext) => format!("{stem}-{name}.{ext}"),
        None => format!("{stem}-{name}"),
    };
    path.with_file_name(file)
}

#[cfg(test)]
mod tests {
    use mapsloth_application::{
        ports::{AssetError, DecodedImage, NoAssets},
        testing::MemorySceneRepository,
    };
    use mapsloth_domain::{geometry::Point, id::SceneId, scene::Grid};

    use super::*;

    struct NoImages;

    impl AssetImages for NoImages {
        fn decode(&self, _: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
            unreachable!("the map has no assets")
        }
    }

    /// Writes the number of levels, next to a copy of the map.
    struct CountExporter;

    impl Exporter for CountExporter {
        fn name(&self) -> &str {
            "Count"
        }

        fn extension(&self) -> &str {
            "txt"
        }

        fn export(&self, _: &Scene, levels: &[LevelBake], path: &Path) -> Result<(), ExportError> {
            fs::write(path, levels.len().to_string()).map_err(|e| ExportError::Io(e.to_string()))
        }

        fn map_copy(&self, path: &Path) -> Option<PathBuf> {
            Some(path.with_extension("slothmap"))
        }
    }

    #[test]
    fn an_export_makes_its_folder_and_takes_the_map_along() {
        let dir = tempfile::tempdir().unwrap();
        let path = export_path(&dir.path().join("exports").join("mill.txt"));
        let size = Point::new(2.0, 2.0);
        let scene = Scene::new(SceneId(1), "Mill", Grid::default(), size, vec![]);
        let maps = MemorySceneRepository::default();
        let job = ExportJob {
            exporter: &CountExporter,
            maps: &maps,
            assets: &NoAssets,
            images: &NoImages,
            pixels_per_cell: 10,
        };
        let exported = job.run(&scene, &path, &mut |_, _| Ok(())).unwrap();
        let copy = path.with_extension("slothmap");
        assert_eq!(fs::read_to_string(&path).unwrap(), "1");
        assert_eq!(maps.load(&copy).unwrap(), scene);
        assert_eq!(exported.map_copy, Some(copy));
        assert_eq!(exported.files, [path], "the copy is only in memory here");
        assert!(exported.missing.is_empty());
    }

    #[test]
    fn each_export_gets_a_folder_of_its_name() {
        assert_eq!(
            export_path(Path::new("/maps/exports/village.json")),
            Path::new("/maps/exports/village/village.json")
        );
        assert_eq!(
            export_path(Path::new("/maps/exports/village/village.json")),
            Path::new("/maps/exports/village/village.json"),
            "exporting again into the folder doesn't nest"
        );
    }

    #[test]
    fn level_files_are_known_before_baking() {
        use mapsloth_domain::{
            geometry::Point,
            id::{LevelId, SceneId},
            level::{Level, LevelInfo},
            opaque::Opaque,
            scene::Grid,
        };
        let mut scene = Scene::new(
            SceneId(1),
            "t",
            Grid::default(),
            Point::new(2.0, 2.0),
            vec![],
        );
        let path = Path::new("/x/crypt/crypt.png");
        assert_eq!(
            level_paths(path, &scene),
            [path],
            "one level: the file named"
        );
        scene.other_levels.push(Level {
            info: LevelInfo {
                id: LevelId(2),
                name: "Upper floor".into(),
                elevation: 10.0,
                height: 10.0,
            },
            layers: Vec::new(),
            objects: Vec::new(),
            fills: Vec::new(),
            terrain: None,
            paints: Vec::new(),
            fluids: Vec::new(),
            paths: Vec::new(),
            opaque: Opaque::default(),
        });
        assert_eq!(
            level_paths(path, &scene),
            [
                Path::new("/x/crypt/crypt-1-ground-floor.png"),
                Path::new("/x/crypt/crypt-2-upper-floor.png")
            ]
        );
    }
}
