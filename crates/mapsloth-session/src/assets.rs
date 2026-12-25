//! The asset library as the map sees it (ADR-0098): each asset's size and
//! kind, cached, and its decoded texture, for drawing and hit-testing.

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use mapsloth_application::{
    images::{ImageCache, ImageState},
    ports::{ASSET_PIXELS_PER_CELL, AssetLibrary, AssetLookup, DecodedImage},
};
use mapsloth_domain::{
    geometry::Point,
    scene::{ContentHash, PLACEHOLDER_SIZE},
};

/// Longest side of map textures, matching the renderer's texture slots.
pub const TEXTURE_SIDE: u32 = 512;

/// Base size and kind of an asset.
#[derive(Debug, Clone, Copy)]
struct AssetInfo {
    size: Point,
    colorable: bool,
    wall_mounted: bool,
    tintable: bool,
}

/// The library and its caches. Each part has its own `RefCell`: a UI may
/// ask while drawing a list, so nothing here is borrowed across calls.
pub struct Assets {
    /// The asset library.
    pub library: RefCell<Box<dyn AssetLibrary>>,
    /// Decoded images (textures, thumbnails), decoded on worker threads.
    pub images: RefCell<ImageCache>,
    /// What the map needs to know per asset.
    sizes: RefCell<HashMap<ContentHash, AssetInfo>>,
    /// The end pieces of wall textures (ADR-0133).
    wall_ends: RefCell<HashMap<ContentHash, Option<ContentHash>>>,
}

impl Assets {
    /// The caches over `library`, with images from `images`.
    pub fn new(library: Box<dyn AssetLibrary>, images: ImageCache) -> Self {
        Self {
            library: RefCell::new(library),
            images: RefCell::new(images),
            sizes: RefCell::default(),
            wall_ends: RefCell::default(),
        }
    }

    /// The asset's name ("Missing asset" if the library lacks it).
    pub fn name(&self, hash: &ContentHash) -> String {
        crate::asset_name(self.library.borrow().as_ref(), hash)
    }

    /// Forgets cached sizes and failed images (after an import, assets may
    /// have become known or readable).
    pub fn forget_sizes(&self) {
        self.sizes.borrow_mut().clear();
        self.wall_ends.borrow_mut().clear();
        self.images.borrow_mut().retry_failed();
    }

    fn info(&self, hash: &ContentHash) -> AssetInfo {
        if let Some(info) = self.sizes.borrow().get(hash) {
            return *info;
        }
        let info = match self.library.borrow().asset(hash) {
            Ok(Some(a)) => AssetInfo {
                size: if a.width > 0 && a.height > 0 {
                    Point::new(
                        f64::from(a.width) / ASSET_PIXELS_PER_CELL,
                        f64::from(a.height) / ASSET_PIXELS_PER_CELL,
                    )
                } else {
                    PLACEHOLDER_SIZE
                },
                colorable: a.colorable,
                wall_mounted: a.wall_mounted,
                tintable: a.tintable,
            },
            _ => AssetInfo {
                size: PLACEHOLDER_SIZE,
                colorable: false,
                wall_mounted: false,
                tintable: false,
            },
        };
        self.sizes.borrow_mut().insert(hash.clone(), info);
        info
    }
}

impl AssetLookup for Assets {
    fn base_size(&self, hash: &ContentHash) -> Point {
        self.info(hash).size
    }

    fn colorable(&self, hash: &ContentHash) -> bool {
        self.info(hash).colorable
    }

    fn wall_mounted(&self, hash: &ContentHash) -> bool {
        self.info(hash).wall_mounted
    }

    fn tintable(&self, hash: &ContentHash) -> bool {
        self.info(hash).tintable
    }

    fn name(&self, hash: &ContentHash) -> String {
        Assets::name(self, hash)
    }

    fn texture(&self, hash: &ContentHash) -> Option<Arc<DecodedImage>> {
        match self.images.borrow_mut().get(hash, TEXTURE_SIDE) {
            ImageState::Ready(image) => Some(image),
            _ => None,
        }
    }

    fn detailed_texture(&self, hash: &ContentHash, max_side: u32) -> Option<Arc<DecodedImage>> {
        match self.images.borrow_mut().get(hash, max_side) {
            ImageState::Ready(image) => Some(image),
            _ => None,
        }
    }

    fn wall_end(&self, hash: &ContentHash) -> Option<ContentHash> {
        if let Some(end) = self.wall_ends.borrow().get(hash) {
            return end.clone();
        }
        let end = self.library.borrow().wall_end(hash).ok().flatten();
        self.wall_ends
            .borrow_mut()
            .insert(hash.clone(), end.clone());
        end
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_application::ports::AssetImages;

    use super::*;
    use crate::tests::{Grey, PackLibrary};

    fn hash(c: char) -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", c.to_string().repeat(64))).unwrap()
    }

    fn assets() -> Assets {
        let images: Arc<dyn AssetImages> = Arc::new(Grey);
        Assets::new(Box::new(PackLibrary), ImageCache::new(images, 1, 1 << 20))
    }

    #[test]
    fn a_known_asset_has_its_size_in_cells_and_a_missing_one_a_placeholder() {
        let assets = assets();
        let crate_ = hash('c');
        let cells = 256.0 / ASSET_PIXELS_PER_CELL;
        assert_eq!(assets.base_size(&crate_), Point::new(cells, cells));
        assert_eq!(AssetLookup::name(&assets, &crate_), "Crate");
        assert!(!assets.colorable(&crate_));
        assert!(!assets.wall_mounted(&crate_));
        assert!(!assets.tintable(&crate_));
        assert_eq!(assets.base_size(&hash('d')), PLACEHOLDER_SIZE);
        assert_eq!(assets.name(&hash('d')), "Missing asset");
        assets.forget_sizes();
        assert_eq!(assets.base_size(&crate_), Point::new(cells, cells));
    }

    #[test]
    fn textures_come_once_decoded() {
        let assets = assets();
        let crate_ = hash('c');
        let mut texture = assets.texture(&crate_);
        for _ in 0..500 {
            if texture.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
            assets.images.borrow_mut().poll();
            texture = assets.texture(&crate_);
        }
        assert_eq!(texture.unwrap().width, 4);
    }
}
