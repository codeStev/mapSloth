//! The asset library in the UI: lookups for map drawing and hit-testing,
//! and the lazily loaded asset grid of the browser panel.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use mapsloth_application::{
    images::{ImageCache, ImageState},
    ports::{
        ASSET_PIXELS_PER_CELL, AssetLibrary, AssetLookup, AssetQuery, AssetSummary, DecodedImage,
    },
};
use mapsloth_domain::{
    geometry::Point,
    scene::{ContentHash, PLACEHOLDER_SIZE},
};
use slint::{Image, Model, ModelNotify, ModelTracker, Rgba8Pixel, SharedPixelBuffer};

use crate::generated::{AssetCell, AssetRow};

/// Longest side of map textures, matching the renderer's texture slots.
pub const TEXTURE_SIDE: u32 = 512;
/// Longest side of browser thumbnails.
const THUMBNAIL_SIDE: u32 = 96;
/// Assets per row of the browser grid.
pub const COLUMNS: usize = 3;
/// Search results fetched per query.
const PAGE: usize = 120;

/// The library plus caches. Each part has its own `RefCell`: Slint calls the
/// grid model synchronously, so nothing here may be borrowed across UI calls.
pub struct Assets {
    pub library: RefCell<Box<dyn AssetLibrary>>,
    pub images: RefCell<ImageCache>,
    sizes: RefCell<HashMap<ContentHash, Point>>,
}

impl Assets {
    pub fn new(library: Box<dyn AssetLibrary>, images: ImageCache) -> Self {
        Self {
            library: RefCell::new(library),
            images: RefCell::new(images),
            sizes: RefCell::default(),
        }
    }

    /// Forgets cached sizes (after an import, assets may have become known).
    pub fn forget_sizes(&self) {
        self.sizes.borrow_mut().clear();
    }
}

impl AssetLookup for Assets {
    fn base_size(&self, hash: &ContentHash) -> Point {
        if let Some(size) = self.sizes.borrow().get(hash) {
            return *size;
        }
        let size = match self.library.borrow().asset(hash) {
            Ok(Some(a)) if a.width > 0 && a.height > 0 => Point::new(
                a.width as f64 / ASSET_PIXELS_PER_CELL,
                a.height as f64 / ASSET_PIXELS_PER_CELL,
            ),
            _ => PLACEHOLDER_SIZE,
        };
        self.sizes.borrow_mut().insert(hash.clone(), size);
        size
    }

    fn texture(&self, hash: &ContentHash) -> Option<std::sync::Arc<DecodedImage>> {
        match self.images.borrow_mut().get(hash, TEXTURE_SIDE) {
            ImageState::Ready(image) => Some(image),
            _ => None,
        }
    }
}

fn slint_image(image: &DecodedImage) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &image.rgba,
        image.width,
        image.height,
    ))
}

/// The browser grid: rows of [`COLUMNS`] assets, fetched page by page and
/// with thumbnails requested only for rows Slint actually shows.
pub struct AssetGrid {
    assets: Rc<Assets>,
    text: RefCell<String>,
    count: Cell<usize>,
    pages: RefCell<HashMap<usize, Vec<AssetSummary>>>,
    thumbnails: RefCell<HashMap<ContentHash, Image>>,
    /// Thumbnails requested but not ready yet → row to refresh.
    waiting: RefCell<HashMap<ContentHash, usize>>,
    notify: ModelNotify,
}

impl AssetGrid {
    pub fn new(assets: Rc<Assets>) -> Self {
        let grid = Self {
            assets,
            text: RefCell::default(),
            count: Cell::new(0),
            pages: RefCell::default(),
            thumbnails: RefCell::default(),
            waiting: RefCell::default(),
            notify: ModelNotify::default(),
        };
        grid.search("");
        grid
    }

    /// Number of assets matching the current search.
    pub fn count(&self) -> usize {
        self.count.get()
    }

    /// Runs a new search (also used to refresh after imports).
    pub fn search(&self, text: &str) {
        *self.text.borrow_mut() = text.to_string();
        let query = AssetQuery {
            text: text.to_string(),
            ..Default::default()
        };
        let count = self.assets.library.borrow().count(&query).unwrap_or(0);
        self.count.set(count);
        self.pages.borrow_mut().clear();
        self.waiting.borrow_mut().clear();
        self.notify.reset();
    }

    /// Re-runs the current search.
    pub fn refresh(&self) {
        let text = self.text.borrow().clone();
        self.search(&text);
    }

    fn item(&self, index: usize) -> Option<AssetSummary> {
        if index >= self.count.get() {
            return None;
        }
        let page = index / PAGE;
        if !self.pages.borrow().contains_key(&page) {
            let query = AssetQuery {
                text: self.text.borrow().clone(),
                offset: page * PAGE,
                limit: PAGE,
                ..Default::default()
            };
            let items = self
                .assets
                .library
                .borrow()
                .search(&query)
                .unwrap_or_default();
            self.pages.borrow_mut().insert(page, items);
        }
        self.pages.borrow().get(&page)?.get(index % PAGE).cloned()
    }

    fn cell(&self, index: usize, row: usize) -> AssetCell {
        let Some(asset) = self.item(index) else {
            return AssetCell::default();
        };
        let image = self.thumbnails.borrow().get(&asset.hash).cloned();
        let image = image.unwrap_or_else(|| {
            match self
                .assets
                .images
                .borrow_mut()
                .get(&asset.hash, THUMBNAIL_SIDE)
            {
                ImageState::Ready(decoded) => {
                    let image = slint_image(&decoded);
                    let mut thumbnails = self.thumbnails.borrow_mut();
                    if thumbnails.len() > 4000 {
                        thumbnails.clear();
                    }
                    thumbnails.insert(asset.hash.clone(), image.clone());
                    image
                }
                ImageState::Pending => {
                    self.waiting.borrow_mut().insert(asset.hash.clone(), row);
                    Image::default()
                }
                ImageState::Failed(_) => Image::default(),
            }
        });
        AssetCell {
            valid: true,
            hash: asset.hash.as_str().into(),
            name: asset.name.into(),
            image,
            size: format!("{}×{}", asset.width, asset.height).into(),
        }
    }

    /// The asset shown at `hash`, if loaded.
    pub fn summary(&self, hash: &ContentHash) -> Option<AssetSummary> {
        self.pages
            .borrow()
            .values()
            .flatten()
            .find(|a| &a.hash == hash)
            .cloned()
    }

    /// Refreshes rows whose thumbnails have arrived.
    pub fn thumbnails_arrived(&self) {
        let rows: Vec<usize> = {
            let mut waiting = self.waiting.borrow_mut();
            let mut images = self.assets.images.borrow_mut();
            let ready: Vec<ContentHash> = waiting
                .keys()
                .filter(|h| {
                    matches!(
                        images.get(h, THUMBNAIL_SIDE),
                        ImageState::Ready(_) | ImageState::Failed(_)
                    )
                })
                .cloned()
                .collect();
            ready.iter().filter_map(|h| waiting.remove(h)).collect()
        };
        for row in rows {
            self.notify.row_changed(row);
        }
    }
}

impl Model for AssetGrid {
    type Data = AssetRow;

    fn row_count(&self) -> usize {
        self.count.get().div_ceil(COLUMNS)
    }

    fn row_data(&self, row: usize) -> Option<AssetRow> {
        (row < self.row_count()).then(|| AssetRow {
            a: self.cell(row * COLUMNS, row),
            b: self.cell(row * COLUMNS + 1, row),
            c: self.cell(row * COLUMNS + 2, row),
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}
