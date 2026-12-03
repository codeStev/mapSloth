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
        ASSET_PIXELS_PER_CELL, AssetFacets, AssetLibrary, AssetLookup, AssetQuery, AssetSummary,
        DecodedImage,
    },
};
use mapsloth_domain::{
    geometry::Point,
    scene::{ContentHash, PLACEHOLDER_SIZE},
};
use slint::{
    ComponentHandle, Image, Model, ModelNotify, ModelRc, ModelTracker, Rgba8Pixel,
    SharedPixelBuffer, VecModel,
};

use crate::{
    OpenLibrary,
    generated::{AssetCell, AssetRow, MainWindow},
};

/// Longest side of map textures, matching the renderer's texture slots.
pub const TEXTURE_SIDE: u32 = 512;
/// Longest side of browser thumbnails.
pub const THUMBNAIL_SIDE: u32 = 96;
/// Assets per row of the browser grid until the library reports its width.
const COLUMNS: usize = 3;

/// The library plus caches. Each part has its own `RefCell`: Slint calls the
/// grid model synchronously, so nothing here may be borrowed across UI calls.
/// Base size and kind of an asset, cached.
#[derive(Debug, Clone, Copy)]
struct AssetInfo {
    size: Point,
    colorable: bool,
    wall_mounted: bool,
    tintable: bool,
}

pub struct Assets {
    pub library: RefCell<Box<dyn AssetLibrary>>,
    pub images: RefCell<ImageCache>,
    /// What the editor needs to know per asset.
    sizes: RefCell<HashMap<ContentHash, AssetInfo>>,
}

impl Assets {
    /// The asset's name for panels ("Missing asset" if the library lacks it).
    pub fn name(&self, hash: &ContentHash) -> String {
        self.library
            .borrow()
            .asset(hash)
            .ok()
            .flatten()
            .map_or_else(|| "Missing asset".to_string(), |a| a.name)
    }

    /// The asset's thumbnail for panels, and whether it is final (`false`
    /// while it is still decoding: ask again after `images-ready`).
    pub fn thumbnail(&self, hash: &ContentHash) -> (Image, bool) {
        match self.images.borrow_mut().get(hash, THUMBNAIL_SIDE) {
            ImageState::Ready(decoded) => (slint_image(&decoded), true),
            ImageState::Pending => (Image::default(), false),
            ImageState::Failed(_) => (Image::default(), true),
        }
    }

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
    fn info(&self, hash: &ContentHash) -> AssetInfo {
        if let Some(info) = self.sizes.borrow().get(hash) {
            return *info;
        }
        let info = match self.library.borrow().asset(hash) {
            Ok(Some(a)) => AssetInfo {
                size: if a.width > 0 && a.height > 0 {
                    Point::new(
                        a.width as f64 / ASSET_PIXELS_PER_CELL,
                        a.height as f64 / ASSET_PIXELS_PER_CELL,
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

    fn texture(&self, hash: &ContentHash) -> Option<std::sync::Arc<DecodedImage>> {
        match self.images.borrow_mut().get(hash, TEXTURE_SIDE) {
            ImageState::Ready(image) => Some(image),
            _ => None,
        }
    }
}

pub fn slint_image(image: &DecodedImage) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &image.rgba,
        image.width,
        image.height,
    ))
}

/// What the browse sidebar narrows the library to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filters {
    /// A category, e.g. `terrain`.
    pub category: Option<String>,
    /// A pack id, and its name for display.
    pub pack: Option<(String, String)>,
    /// A tag set or a single tag: its name, and the tags it stands for.
    pub tags: Option<(String, Vec<String>)>,
}

impl Filters {
    /// The library query for `text` under these filters.
    pub fn query(&self, text: String) -> AssetQuery {
        AssetQuery {
            text,
            category: self.category.clone(),
            pack: self.pack.as_ref().map(|(id, _)| id.clone()),
            tags: self
                .tags
                .as_ref()
                .map(|(_, t)| t.clone())
                .unwrap_or_default(),
            offset: 0,
            limit: usize::MAX,
        }
    }

    /// Short description, e.g. `terrain · FA Assets A · [FA] Rugs`.
    pub fn summary(&self) -> String {
        [
            self.category.clone(),
            self.pack.as_ref().map(|(_, name)| name.clone()),
            self.tags.as_ref().map(|(name, _)| name.clone()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
    }
}

/// Results of the newest search, waiting for the UI thread.
type Ready = Arc<Mutex<Option<(u64, Vec<AssetSummary>)>>>;
/// Browse counts of the newest search, waiting for the UI thread.
type FacetsReady = Arc<Mutex<Option<(u64, AssetFacets)>>>;

/// A search for the worker: generation, query, and whether the library
/// changed (an import) so cached counts are stale.
type Request = (u64, AssetQuery, bool);

/// Runs searches on a background thread with its own library connection,
/// so the UI never waits for the index. Only the newest request counts.
/// Posts the results first, then the browse counts.
pub struct SearchWorker {
    requests: mpsc::Sender<Request>,
    ready: Ready,
    facets: FacetsReady,
}

impl SearchWorker {
    /// Starts the thread; it posts `search-ready` and `facets-ready` to `ui`
    /// for each request.
    pub fn start(open_library: OpenLibrary, ui: &MainWindow) -> Self {
        let (requests, inbox) = mpsc::channel::<Request>();
        let ready: Ready = Arc::default();
        let facets: FacetsReady = Arc::default();
        let (slot, facet_slot, weak) = (ready.clone(), facets.clone(), ui.as_weak());
        std::thread::spawn(move || {
            let library = match open_library() {
                Ok(library) => library,
                Err(e) => {
                    let message = format!("Asset search unavailable: {e}");
                    let _ = weak.upgrade_in_event_loop(move |ui| ui.set_status(message.into()));
                    return;
                }
            };
            // Counts of the unfiltered library are the slowest and the most
            // asked for; keep them until the library changes.
            let mut unfiltered: Option<AssetFacets> = None;
            while let Ok(mut request) = inbox.recv() {
                // Typing sends many requests; only the newest one matters.
                let mut changed = request.2;
                while let Ok(newer) = inbox.try_recv() {
                    changed |= newer.2;
                    request = newer;
                }
                let (generation, query, _) = request;
                if changed {
                    unfiltered = None;
                }
                let results = library.search(&query).unwrap_or_default();
                *slot.lock().unwrap() = Some((generation, results));
                let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_search_ready());

                let plain = query.text.trim().is_empty()
                    && query.category.is_none()
                    && query.pack.is_none()
                    && query.tags.is_empty();
                let counts = match (&unfiltered, plain) {
                    (Some(cached), true) => cached.clone(),
                    _ => {
                        let counts = library.facets(&query).unwrap_or_default();
                        if plain {
                            unfiltered = Some(counts.clone());
                        }
                        counts
                    }
                };
                *facet_slot.lock().unwrap() = Some((generation, counts));
                let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_facets_ready());
            }
        });
        Self {
            requests,
            ready,
            facets,
        }
    }
}

/// The browser grid: rows of as many assets as fit (`columns`) from the current search
/// result (held in memory), with thumbnails requested only for rows Slint
/// actually shows.
pub struct AssetGrid {
    assets: Rc<Assets>,
    worker: SearchWorker,
    text: RefCell<String>,
    /// Browse filters combined with the text.
    filters: RefCell<Filters>,
    generation: Cell<u64>,
    /// The search text changed since the last result: scroll to the top.
    text_changed: Cell<bool>,
    items: RefCell<Vec<AssetSummary>>,
    thumbnails: RefCell<HashMap<ContentHash, Image>>,
    /// Thumbnails requested but not ready yet → row to refresh.
    waiting: RefCell<HashMap<ContentHash, usize>>,
    notify: ModelNotify,
    /// Assets per row, as many as fit the library's width.
    columns: Cell<usize>,
}

impl AssetGrid {
    pub fn new(assets: Rc<Assets>, worker: SearchWorker) -> Self {
        let grid = Self {
            assets,
            worker,
            text: RefCell::default(),
            filters: RefCell::default(),
            generation: Cell::new(0),
            text_changed: Cell::new(false),
            items: RefCell::default(),
            thumbnails: RefCell::default(),
            waiting: RefCell::default(),
            notify: ModelNotify::default(),
            columns: Cell::new(COLUMNS),
        };
        grid.search("");
        grid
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
        self.send(false);
    }

    /// The current browse filters.
    pub fn filters(&self) -> Filters {
        self.filters.borrow().clone()
    }

    /// Replaces the browse filters and searches again from the top.
    pub fn set_filters(&self, filters: Filters) {
        *self.filters.borrow_mut() = filters;
        self.text_changed.set(true);
        self.send(false);
    }

    /// Re-runs the current search after the library changed (an import).
    pub fn refresh(&self) {
        self.send(true);
    }

    fn send(&self, library_changed: bool) {
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        let query = self.filters.borrow().query(self.text.borrow().clone());
        let _ = self
            .worker
            .requests
            .send((generation, query, library_changed));
    }

    /// Takes the newest browse counts, if they belong to the newest search.
    pub fn facets_arrived(&self) -> Option<AssetFacets> {
        let (generation, facets) = self.worker.facets.lock().unwrap().take()?;
        (generation == self.generation.get()).then_some(facets)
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
