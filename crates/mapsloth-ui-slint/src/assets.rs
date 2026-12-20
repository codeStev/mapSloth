//! The asset library in the UI: thumbnails and the lazily loaded asset
//! grid of the browser panel (the session looks assets up for the map).

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

pub use mapsloth_session::Assets;
use mapsloth_session::app::{AssetSummary, DecodedImage, ImageState};
use mapsloth_session::domain::scene::ContentHash;
use slint::{
    Image, Model, ModelNotify, ModelRc, ModelTracker, Rgba8Pixel, SharedPixelBuffer, VecModel,
};

use crate::generated::{AssetCell, AssetRow};

/// Longest side of browser thumbnails.
pub const THUMBNAIL_SIDE: u32 = 96;
/// Assets per row of the browser grid until the library reports its width.
const COLUMNS: usize = 3;

/// The asset's thumbnail for panels, and whether it is final (`false`
/// while it is still decoding: ask again after `images-ready`).
pub fn thumbnail(assets: &Assets, hash: &ContentHash) -> (Image, bool) {
    match assets.images.borrow_mut().get(hash, THUMBNAIL_SIDE) {
        ImageState::Ready(decoded) => (slint_image(&decoded), true),
        ImageState::Pending => (Image::default(), false),
        ImageState::Failed(_) => (Image::default(), true),
    }
}

pub fn slint_image(image: &DecodedImage) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &image.rgba,
        image.width,
        image.height,
    ))
}

/// The browser grid: rows of as many assets as fit (`columns`) of the
/// session's search result, with thumbnails requested only for rows Slint
/// actually shows. The session runs the searches (ADR-0098).
pub struct AssetGrid {
    assets: Rc<Assets>,
    items: RefCell<Vec<AssetSummary>>,
    thumbnails: RefCell<HashMap<ContentHash, Image>>,
    /// Thumbnails requested but not ready yet → row to refresh.
    waiting: RefCell<HashMap<ContentHash, usize>>,
    notify: ModelNotify,
    /// Assets per row, as many as fit the library's width.
    columns: Cell<usize>,
    /// The session's result revision the grid shows.
    shown: Cell<Option<u64>>,
}

impl AssetGrid {
    pub fn new(assets: Rc<Assets>) -> Self {
        Self {
            assets,
            items: RefCell::default(),
            thumbnails: RefCell::default(),
            waiting: RefCell::default(),
            notify: ModelNotify::default(),
            columns: Cell::new(COLUMNS),
            shown: Cell::new(None),
        }
    }

    /// Lays the grid out in `columns` per row (the library's width changed).
    pub fn set_columns(&self, columns: usize) {
        let columns = columns.max(1);
        if self.columns.replace(columns) != columns {
            // Rows waiting for thumbnails are numbered differently now.
            self.waiting.borrow_mut().clear();
            self.notify.reset();
        }
    }

    /// Number of assets shown.
    pub fn count(&self) -> usize {
        self.items.borrow().len()
    }

    /// Shows the session's result `revision` if the grid doesn't yet.
    pub fn show(&self, revision: u64, items: &[AssetSummary]) {
        if self.shown.replace(Some(revision)) == Some(revision) {
            return;
        }
        *self.items.borrow_mut() = items.to_vec();
        self.waiting.borrow_mut().clear();
        self.notify.reset();
    }

    fn item(&self, index: usize) -> Option<AssetSummary> {
        self.items.borrow().get(index).cloned()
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
        self.count().div_ceil(self.columns.get())
    }

    fn row_data(&self, row: usize) -> Option<AssetRow> {
        let columns = self.columns.get();
        (row < self.row_count()).then(|| {
            let first = row * columns;
            let last = (first + columns).min(self.count());
            let cells: Vec<AssetCell> = (first..last).map(|i| self.cell(i, row)).collect();
            AssetRow {
                cells: ModelRc::new(VecModel::from(cells)),
            }
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}
