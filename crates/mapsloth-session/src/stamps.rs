//! The library's Stamps tab (ADR-0034): the saved prefabs, narrowed by a
//! search for their names; picking one hands it to the tool that stamps
//! prefabs. And where assets are stored (ADR-0095): the inspector's File
//! row and the library's "where is it" popup.

use mapsloth_application::{
    ports::{AssetLibrary, AssetLocation},
    selection,
};
use mapsloth_domain::scene::{ContentHash, Scene};

use crate::{PLACE_TOOL, Session};

/// A saved stamp as the Stamps tab shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Stamp {
    /// What [`Intent::PickPrefab`](crate::Intent::PickPrefab) names it by.
    pub key: String,
    /// Its name.
    pub name: String,
    /// What it holds: `3 objects · 1 light`.
    pub contents: String,
}

/// The stamps in the store and the search over them.
#[derive(Default)]
pub(crate) struct Stamps {
    /// Every stamp, by name.
    items: Vec<(Stamp, Scene)>,
    /// The words searched for (lower case).
    words: Vec<String>,
    /// Indices into `items` of the stamps the search finds.
    shown: Vec<usize>,
    /// Counts up whenever what shows changes.
    revision: u64,
}

impl Stamps {
    fn filter(&mut self) {
        let words = &self.words;
        self.shown = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, (s, _))| {
                let name = s.name.to_lowercase();
                words.iter().all(|w| name.contains(w.as_str()))
            })
            .map(|(i, _)| i)
            .collect();
        self.revision += 1;
    }
}

/// What a stamp holds: `3 objects · 1 light`.
fn contents(scene: &Scene) -> String {
    let plural = |n: usize, one: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {one}s")
        }
    };
    let mut text = plural(scene.objects.len(), "object");
    if !scene.lights.is_empty() {
        text.push_str(" · ");
        text.push_str(&plural(scene.lights.len(), "light"));
    }
    text
}

/// The inspector's File row: which asset it is about, and whether it is
/// the one picked in the library (with the Place tool and nothing
/// selected) rather than the selected objects'.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    /// The asset.
    pub(crate) asset: ContentHash,
    /// Whether it is the picked one (says the title).
    pub(crate) picked: bool,
}

impl FileRow {
    /// The asset the row is about.
    pub fn asset(&self) -> &ContentHash {
        &self.asset
    }
}

impl Session {
    /// The stamps the search finds, by name.
    pub fn stamps_shown(&self) -> Vec<&Stamp> {
        let stamps = &self.stamps;
        stamps.shown.iter().map(|&i| &stamps.items[i].0).collect()
    }

    /// The stamp `key` itself (for its thumbnail).
    pub fn stamp_scene(&self, key: &str) -> Option<&Scene> {
        let mut items = self.stamps.items.iter();
        items.find(|(s, _)| s.key == key).map(|(_, scene)| scene)
    }

    /// How many stamps there are.
    pub fn stamp_total(&self) -> usize {
        self.stamps.items.len()
    }

    /// Counts up whenever [`stamps_shown`](Self::stamps_shown) changes.
    pub fn stamps_revision(&self) -> u64 {
        self.stamps.revision
    }

    /// Every stamp in the store, key and name (read again, e.g. for the
    /// command palette).
    pub fn stamp_names(&self) -> Vec<(String, String)> {
        self.ports
            .prefabs
            .list()
            .unwrap_or_default()
            .into_iter()
            .map(|p| (p.key, p.name))
            .collect()
    }

    /// Reads the stamps again (the Stamps tab opened, or the Stamp tool
    /// saved, renamed or deleted one).
    pub(crate) fn refresh_stamps(&mut self) {
        let list = match self.ports.prefabs.list() {
            Ok(list) => list,
            Err(e) => {
                self.set_status(format!("Could not read the stamps: {e}"));
                return;
            }
        };
        self.stamps.items = list
            .into_iter()
            .filter_map(|info| {
                let scene = self.ports.prefabs.load(&info.key).ok()?;
                let stamp = Stamp {
                    key: info.key,
                    name: scene.name.clone(),
                    contents: contents(&scene),
                };
                Some((stamp, scene))
            })
            .collect();
        self.stamps.filter();
    }

    /// Shows only stamps whose name holds every word of `text` (any case;
    /// empty: all).
    pub(crate) fn search_stamps(&mut self, text: &str) {
        self.stamps.words = text.split_whitespace().map(str::to_lowercase).collect();
        self.stamps.filter();
    }

    /// The asset the inspector's File row is about: the selected objects'
    /// asset when they all show one; else, with the Place tool, the one
    /// picked in the library.
    pub fn file_row(&self) -> Option<FileRow> {
        if let Some(asset) = selection::selection_asset(self.document.scene(), &self.selection) {
            return Some(FileRow {
                asset,
                picked: false,
            });
        }
        let placing = self.active_tool().is_some_and(|t| t.id == PLACE_TOOL);
        let asset = self.library.picked_asset().filter(|_| placing)?.clone();
        Some(FileRow {
            asset,
            picked: true,
        })
    }

    /// The File row's title: `File`, or `Picked asset: <name>`.
    pub fn file_row_title(&self, row: &FileRow, library: &dyn AssetLibrary) -> String {
        if row.picked {
            format!("Picked asset: {}", asset_name(library, &row.asset))
        } else {
            "File".into()
        }
    }
}

/// The asset's name ("Missing asset" if the library lacks it).
pub fn asset_name(library: &dyn AssetLibrary, asset: &ContentHash) -> String {
    library
        .asset(asset)
        .ok()
        .flatten()
        .map_or_else(|| "Missing asset".to_string(), |a| a.name)
}

/// Where `asset` is stored: packs, files and paths inside them.
pub fn asset_locations(library: &dyn AssetLibrary, asset: &ContentHash) -> Vec<AssetLocation> {
    library.locations(asset).unwrap_or_default()
}
