//! The asset library in the UI: lookups for map drawing and hit-testing,
//! and the lazily loaded asset grid of the browser panel.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::{Arc, Mutex, mpsc},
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
use slint::{
    ComponentHandle, Image, Model, ModelNotify, ModelTracker, Rgba8Pixel, SharedPixelBuffer,
};

use crate::{
    OpenLibrary,
    generated::{AssetCell, AssetRow, MainWindow},
};

/// Longest side of map textures, matching the renderer's texture slots.
pub const TEXTURE_SIDE: u32 = 512;
/// Longest side of browser thumbnails.
const THUMBNAIL_SIDE: u32 = 96;
/// Assets per row of the browser grid.
pub const COLUMNS: usize = 3;

/// The library plus caches. Each part has its own `RefCell`: Slint calls the
/// grid model synchronously, so nothing here may be borrowed across UI calls.
pub struct Assets {
    pub library: RefCell<Box<dyn AssetLibrary>>,
    pub images: RefCell<ImageCache>,
    /// Base size and whether the asset is colorable, per asset.
    sizes: RefCell<HashMap<ContentHash, (Point, bool)>>,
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

impl Assets {
    fn info(&self, hash: &ContentHash) -> (Point, bool) {
        if let Some(info) = self.sizes.borrow().get(hash) {
            return *info;
        }
        let info = match self.library.borrow().asset(hash) {
            Ok(Some(a)) if a.width > 0 && a.height > 0 => (
                Point::new(
                    a.width as f64 / ASSET_PIXELS_PER_CELL,
                    a.height as f64 / ASSET_PIXELS_PER_CELL,
                ),
                a.colorable,
            ),
            Ok(Some(a)) => (PLACEHOLDER_SIZE, a.colorable),
            _ => (PLACEHOLDER_SIZE, false),
        };
        self.sizes.borrow_mut().insert(hash.clone(), info);
        info
    }
}

impl AssetLookup for Assets {
    fn base_size(&self, hash: &ContentHash) -> Point {
        self.info(hash).0
    }

    fn colorable(&self, hash: &ContentHash) -> bool {
        self.info(hash).1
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

/// Results of the newest search, waiting for the UI thread.
type Ready = Arc<Mutex<Option<(u64, Vec<AssetSummary>)>>>;

/// Runs searches on a background thread with its own library connection,
/// so the UI never waits for the index. Only the newest request counts.
pub struct SearchWorker {
    requests: mpsc::Sender<(u64, String)>,
    ready: Ready,
}

impl SearchWorker {
    /// Starts the thread; it posts `search-ready` to `ui` for each result.
    pub fn start(open_library: OpenLibrary, ui: &MainWindow) -> Self {
        let (requests, inbox) = mpsc::channel::<(u64, String)>();
        let ready: Ready = Arc::default();
        let (slot, weak) = (ready.clone(), ui.as_weak());
        std::thread::spawn(move || {
            let library = match open_library() {
                Ok(library) => library,
                Err(e) => {
                    let message = format!("Asset search unavailable: {e}");
                    let _ = weak.upgrade_in_event_loop(move |ui| ui.set_status(message.into()));
                    return;
                }
            };
            while let Ok(mut request) = inbox.recv() {
                // Typing sends many requests; only the newest one matters.
                while let Ok(newer) = inbox.try_recv() {
                    request = newer;
                }
                let (generation, text) = request;
                let query = AssetQuery {
                    text,
                    limit: usize::MAX,
                    ..Default::default()
                };
                let results = library.search(&query).unwrap_or_default();
                *slot.lock().unwrap() = Some((generation, results));
                let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_search_ready());
            }
        });
        Self { requests, ready }
    }
}

/// The browser grid: rows of [`COLUMNS`] assets from the current search
/// result (held in memory), with thumbnails requested only for rows Slint
/// actually shows.
pub struct AssetGrid {
    assets: Rc<Assets>,
    worker: SearchWorker,
    text: RefCell<String>,
    generation: Cell<u64>,
    /// The search text changed since the last result: scroll to the top.
    text_changed: Cell<bool>,
    items: RefCell<Vec<AssetSummary>>,
    thumbnails: RefCell<HashMap<ContentHash, Image>>,
    /// Thumbnails requested but not ready yet → row to refresh.
    waiting: RefCell<HashMap<ContentHash, usize>>,
    notify: ModelNotify,
}

impl AssetGrid {
    pub fn new(assets: Rc<Assets>, worker: SearchWorker) -> Self {
        let grid = Self {
            assets,
            worker,
            text: RefCell::default(),
            generation: Cell::new(0),
            text_changed: Cell::new(false),
            items: RefCell::default(),
            thumbnails: RefCell::default(),
            waiting: RefCell::default(),
            notify: ModelNotify::default(),
        };
        grid.search("");
        grid
    }

    /// Number of assets in the current result.
    pub fn count(&self) -> usize {
        self.items.borrow().len()
    }

    /// Starts a new search; the result arrives via [`AssetGrid::results_arrived`].
    pub fn search(&self, text: &str) {
        if *self.text.borrow() != text {
            self.text_changed.set(true);
        }
        *self.text.borrow_mut() = text.to_string();
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        let _ = self.worker.requests.send((generation, text.to_string()));
    }

    /// Re-runs the current search (e.g. after an import).
    pub fn refresh(&self) {
        let text = self.text.borrow().clone();
        self.search(&text);
    }

    /// Takes the newest search result, if it belongs to the newest search.
    /// Returns `true` if the view should scroll to the top (the search text
    /// changed; refreshes after imports keep the position).
    pub fn results_arrived(&self) -> bool {
        let Some((generation, items)) = self.worker.ready.lock().unwrap().take() else {
            return false;
        };
        if generation != self.generation.get() {
            return false;
        }
        *self.items.borrow_mut() = items;
        self.waiting.borrow_mut().clear();
        self.notify.reset();
        self.text_changed.replace(false)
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

    /// The asset shown at `hash`, if loaded.
    pub fn summary(&self, hash: &ContentHash) -> Option<AssetSummary> {
        self.items
            .borrow()
            .iter()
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
        self.count().div_ceil(COLUMNS)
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
