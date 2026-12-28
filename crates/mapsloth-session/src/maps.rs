//! The maps in a folder, for a start screen (Android's, ADR-0097; the
//! desktop opens maps through its file dialog).

use std::path::{Path, PathBuf};

use mapsloth_application::{
    bake::{BakeOptions, bake_from_above},
    ports::{AssetImages, AssetLookup, DecodedImage, SceneRepository},
};

/// A map as the start screen shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MapCard {
    /// Where it is (what opening it answers).
    pub path: PathBuf,
    /// Its file name without the extension, as the title shows it once it's open.
    pub name: String,
    /// What else to say: `2 levels`, or why it can't be read.
    pub meta: String,
    /// When it was last written, in seconds since the Unix epoch.
    pub modified: u64,
}

/// The maps stored in `dir`, last written first.
pub fn map_cards(repository: &dyn SceneRepository, dir: &Path) -> Result<Vec<MapCard>, String> {
    let stored = repository
        .list(dir)
        .map_err(|e| format!("Could not read {}: {e}", dir.display()))?;
    let mut cards: Vec<MapCard> = stored
        .into_iter()
        .map(|map| {
            let stem = map
                .path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let meta = match repository.load(&map.path) {
                Ok(scene) => {
                    let levels = 1 + scene.other_levels.len();
                    if levels == 1 {
                        "1 level".to_string()
                    } else {
                        format!("{levels} levels")
                    }
                }
                Err(e) => format!("Can't be read: {e}"),
            };
            MapCard {
                path: map.path,
                name: stem,
                meta,
                modified: map.modified,
            }
        })
        .collect();
    cards.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.name.cmp(&b.name)));
    Ok(cards)
}

/// A picture of the map in `path`, about `side` pixels on its longer side:
/// the level it opens on, over those below it. `None` if it can't be read or drawn.
pub fn map_picture(
    repository: &dyn SceneRepository,
    path: &Path,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    side: u32,
) -> Option<DecodedImage> {
    let scene = repository.load(path).ok()?;
    let longer = scene.size.x.max(scene.size.y).max(1.0);
    let options = BakeOptions {
        pixels_per_cell: (f64::from(side) / longer).floor().max(1.0) as u32,
    };
    bake_from_above(&scene, assets, images, options)
        .ok()
        .map(|b| b.image)
}

#[cfg(test)]
mod tests {
    use mapsloth_application::{
        document::{Document, new_scene},
        fills, levels,
        ports::{NoAssets, RepositoryError, SequentialIdGenerator, StoredMap},
        testing::MemorySceneRepository,
    };
    use mapsloth_domain::{
        geometry::Point,
        scene::{ContentHash, Scene},
    };

    use super::*;
    use crate::tests::Grey;

    /// Two maps, one damaged, written at different times.
    struct Folder(MemorySceneRepository);

    impl SceneRepository for Folder {
        fn list(&self, dir: &Path) -> Result<Vec<StoredMap>, RepositoryError> {
            let mut maps = self.0.list(dir)?;
            maps.push(StoredMap {
                path: dir.join("broken.slothmap"),
                modified: 5,
            });
            for map in &mut maps {
                if map.path.ends_with("cellar.slothmap") {
                    map.modified = 9;
                }
            }
            Ok(maps)
        }
        fn load(&self, path: &Path) -> Result<Scene, RepositoryError> {
            if path.ends_with("broken.slothmap") {
                return Err(RepositoryError::Invalid("not a map".into()));
            }
            self.0.load(path)
        }
        fn save(&self, scene: &Scene, path: &Path) -> Result<(), RepositoryError> {
            self.0.save(scene, path)
        }
    }

    #[test]
    fn a_map_s_picture_is_about_as_large_as_asked() {
        let mut ids = SequentialIdGenerator::default();
        let repository = MemorySceneRepository::default();
        let hall = Path::new("/maps/hall.slothmap");
        repository.save(&new_scene(&mut ids), hall).unwrap();
        let repository = Folder(repository);
        let picture = |path: &Path, side| {
            map_picture(&repository, path, &NoAssets, &Grey, side).map(|p| (p.width, p.height))
        };
        assert_eq!(picture(hall, 100), Some((80, 60)), "40 × 30 cells");
        assert_eq!(
            picture(hall, 7),
            Some((40, 30)),
            "a pixel per cell at least"
        );
        assert_eq!(picture(Path::new("/maps/broken.slothmap"), 100), None);
    }

    #[test]
    fn an_upper_level_s_picture_shows_what_lies_below() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let corners = [(5.0, 5.0), (35.0, 5.0), (35.0, 25.0), (5.0, 25.0)];
        let outline = corners.iter().map(|&(x, y)| Point::new(x, y)).collect();
        let floor = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
        fills::add_fill(doc.editor_mut(), &mut ids, floor, outline, 1.0, None).unwrap();
        let repository = MemorySceneRepository::default();
        let map = Path::new("/maps/tower.slothmap");
        let picture = |doc: &Document| {
            repository.save(doc.scene(), map).unwrap();
            map_picture(&repository, map, &NoAssets, &Grey, 100).unwrap()
        };
        let ground = picture(&doc);
        levels::add_level(doc.editor_mut(), &mut ids, "Upstairs").unwrap();
        let upstairs = doc.scene().levels().last().unwrap().id;
        levels::switch_level(doc.editor_mut(), upstairs).unwrap();
        assert_eq!(picture(&doc), ground, "nothing is drawn upstairs yet");
        assert!(ground.rgba.chunks(4).any(|p| p != &ground.rgba[..4]));
    }

    #[test]
    fn the_newest_map_comes_first_and_a_damaged_one_says_why() {
        let mut ids = SequentialIdGenerator::default();
        let repository = MemorySceneRepository::default();
        let mut hall = new_scene(&mut ids);
        hall.name = "Great hall".into();
        repository
            .save(&hall, Path::new("/maps/hall.slothmap"))
            .unwrap();
        let mut cellar = new_scene(&mut ids);
        cellar.name = String::new();
        let mut doc = Document::new(cellar);
        levels::add_level(doc.editor_mut(), &mut ids, "Upstairs").unwrap();
        let cellar = doc.scene().clone();
        repository
            .save(&cellar, Path::new("/maps/cellar.slothmap"))
            .unwrap();
        repository
            .save(&hall, Path::new("/elsewhere/other.slothmap"))
            .unwrap();
        let cards = map_cards(&Folder(repository), Path::new("/maps")).unwrap();
        let shown: Vec<(&str, &str)> = cards
            .iter()
            .map(|c| (c.name.as_str(), c.meta.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("cellar", "2 levels"),
                (
                    "broken",
                    "Can't be read: the file is damaged or invalid: not a map"
                ),
                ("hall", "1 level"),
            ]
        );
        assert_eq!(cards[0].path, Path::new("/maps/cellar.slothmap"));
    }
}
