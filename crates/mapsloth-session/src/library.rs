//! The asset library as the user narrows it: search text, browse filters,
//! "For this tool", "Recent", the assets picked lately and the picked one.
//!
//! The session decides what to search for, runs the search in the
//! background (`search.rs`) and decides which result to show; the UI draws
//! the thumbnails.

use std::collections::{HashMap, HashSet};

use mapsloth_application::ports::{AssetFacets, AssetQuery, AssetSummary, FacetCount};
use mapsloth_domain::scene::ContentHash;
use mapsloth_plugin_api::Handled;

use crate::{Context, PLACE_TOOL, Session};

/// How many picked assets "Recent" remembers.
const RECENT: usize = 60;

/// Section headers of the browse tree; their keys start with `h:`.
const SECTIONS: [(&str, &str); 4] = [
    ("h:categories", "Categories"),
    ("h:packs", "Packs"),
    ("h:sets", "Tag sets"),
    ("h:tags", "All tags"),
];

/// What the browse tree narrows the library to. The UIs show it through
/// [`Filters::summary`]; its parts are the session's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filters {
    /// A category, e.g. `terrain`.
    pub(crate) category: Option<String>,
    /// A pack id, and its name for display.
    pub(crate) pack: Option<(String, String)>,
    /// A tag set or a single tag: its name, and the tags it stands for.
    pub(crate) tags: Option<(String, Vec<String>)>,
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

    /// Whether row `key` of the browse tree is the active filter of its kind.
    fn selects(&self, key: &str) -> bool {
        if let Some(c) = key.strip_prefix("c:") {
            self.category.as_deref() == Some(c)
        } else if let Some(p) = key.strip_prefix("p:") {
            self.pack.as_ref().is_some_and(|(id, _)| id == p)
        } else if let Some(name) = key.strip_prefix("s:").or_else(|| key.strip_prefix("t:")) {
            // A set and a tag can share a name ("[FA] Storage"); match the kind too.
            self.tags.as_ref().is_some_and(|(n, tags)| {
                n == name && (key.starts_with("s:") || tags.len() == 1 && tags[0] == name)
            })
        } else {
            false
        }
    }
}

/// A row of the browse tree (categories, packs, tag sets, tags).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FilterRow {
    /// How deep it is indented.
    pub depth: u32,
    /// What [`Intent::PickFilter`](crate::Intent::PickFilter) and
    /// [`Intent::ToggleFilter`](crate::Intent::ToggleFilter) name it by.
    pub key: String,
    /// What it shows.
    pub label: String,
    /// How many assets it has (none for section headers).
    pub count: Option<usize>,
    /// Whether it opens and closes.
    pub expandable: bool,
    /// Whether it is open.
    pub expanded: bool,
    /// Whether it is the active filter of its kind.
    pub selected: bool,
}

fn row(depth: u32, key: String, label: &str, count: Option<usize>, expandable: bool) -> FilterRow {
    FilterRow {
        depth,
        key,
        label: label.into(),
        count,
        expandable,
        expanded: false,
        selected: false,
    }
}

/// The library as the user narrowed it.
pub(crate) struct Library {
    text: String,
    filters: Filters,
    for_tool: bool,
    show_recent: bool,
    /// Assets picked lately, newest first.
    recent: Vec<ContentHash>,
    /// The tool category the last search was for (`None`: none sent yet).
    searched_category: Option<String>,
    /// The newest search; older results are dropped.
    generation: u64,
    /// The search changed since the last result: show it from the top.
    from_top: bool,
    /// The newest result, as shown.
    shown: Vec<AssetSummary>,
    /// Counts up with each result shown.
    revision: u64,
    scroll_to_top: bool,
    facets: AssetFacets,
    /// Keys of open rows of the browse tree.
    expanded: HashSet<String>,
    /// The asset picked in the library (or dragged from it).
    picked: Option<ContentHash>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            text: String::new(),
            filters: Filters::default(),
            for_tool: false,
            show_recent: false,
            recent: Vec::new(),
            searched_category: None,
            generation: 0,
            from_top: false,
            shown: Vec::new(),
            revision: 0,
            scroll_to_top: false,
            facets: AssetFacets::default(),
            expanded: HashSet::from(["h:categories".to_string()]),
            picked: None,
        }
    }
}

impl Library {
    pub(crate) fn picked_asset(&self) -> Option<&ContentHash> {
        self.picked.as_ref()
    }

    /// `asset` is the one picked now (dragged from the library).
    pub(crate) fn pick(&mut self, asset: ContentHash) {
        self.picked = Some(asset);
    }
}

/// The `recent` assets among `items`, in `recent`'s order.
fn recent_first(items: Vec<AssetSummary>, recent: &[ContentHash]) -> Vec<AssetSummary> {
    let mut by_hash: HashMap<ContentHash, AssetSummary> =
        items.into_iter().map(|a| (a.hash.clone(), a)).collect();
    recent.iter().filter_map(|h| by_hash.remove(h)).collect()
}

impl Session {
    /// The assets the library shows, in order.
    pub fn assets_shown(&self) -> &[AssetSummary] {
        &self.library.shown
    }

    /// Counts up whenever [`assets_shown`](Self::assets_shown) changes.
    pub fn assets_revision(&self) -> u64 {
        self.library.revision
    }

    /// Whether the library should show its result from the top (once).
    pub fn take_scroll_to_top(&mut self) -> bool {
        std::mem::take(&mut self.library.scroll_to_top)
    }

    /// The browse filters.
    pub fn filters(&self) -> &Filters {
        &self.library.filters
    }

    /// Whether "For this tool" narrows the library to the active tool's
    /// assets.
    pub fn library_for_tool(&self) -> bool {
        self.library.for_tool
    }

    /// Why the library shows nothing, when it doesn't: what it is narrowed
    /// to (empty: it shows assets, or nothing narrows it).
    pub fn library_note(&self) -> String {
        let library = &self.library;
        if !library.shown.is_empty() {
            return String::new();
        }
        let category = self.tool_category();
        let mut by = Vec::new();
        if !library.text.trim().is_empty() {
            by.push(format!("the search “{}”", library.text.trim()));
        }
        if library.for_tool && !category.is_empty() {
            by.push(format!("“For this tool” ({category})"));
        }
        if library.show_recent {
            by.push("“Recent”".to_owned());
        }
        let filters = library.filters.summary();
        if !filters.is_empty() {
            by.push(format!("Browse ({filters})"));
        }
        if by.is_empty() {
            return String::new();
        }
        format!("Nothing found. Narrowed by {}.", by.join(", "))
    }

    /// Whether "Recent" shows only the assets picked lately.
    pub fn library_recent(&self) -> bool {
        self.library.show_recent
    }

    /// The assets picked lately, newest first (for the settings file).
    pub fn recent_assets(&self) -> &[ContentHash] {
        &self.library.recent
    }

    /// Takes over the assets picked lately from the settings file.
    pub fn restore_recent_assets(&mut self, mut recent: Vec<ContentHash>) {
        recent.truncate(RECENT);
        self.library.recent = recent;
    }

    /// The asset picked in the library (or dragged from it).
    pub fn picked_asset(&self) -> Option<&ContentHash> {
        self.library.picked.as_ref()
    }

    /// The browse tree's visible rows.
    pub fn filter_rows(&self) -> Vec<FilterRow> {
        let library = &self.library;
        let (facets, expanded) = (&library.facets, &library.expanded);
        let mut rows = Vec::new();
        let leaves = |rows: &mut Vec<FilterRow>, prefix: &str, depth: u32, items: &[FacetCount]| {
            for f in items {
                let key = format!("{prefix}{}", f.value);
                rows.push(row(depth, key, &f.label, Some(f.count), false));
            }
        };
        for (key, label) in SECTIONS {
            rows.push(row(0, key.into(), label, None, true));
            if !expanded.contains(key) {
                continue;
            }
            match key {
                "h:categories" => leaves(&mut rows, "c:", 1, &facets.categories),
                "h:packs" => leaves(&mut rows, "p:", 1, &facets.packs),
                "h:sets" => {
                    for set in &facets.tag_sets {
                        let set_key = format!("s:{}", set.name);
                        let open = expanded.contains(&set_key);
                        let expandable = !set.tags.is_empty();
                        rows.push(row(1, set_key, &set.name, Some(set.count), expandable));
                        if open {
                            leaves(&mut rows, "t:", 2, &set.tags);
                        }
                    }
                }
                _ => leaves(&mut rows, "t:", 1, &facets.tags),
            }
        }
        for r in &mut rows {
            r.expanded = expanded.contains(&r.key);
            r.selected = library.filters.selects(&r.key);
        }
        rows
    }

    /// The active tool's library category (empty: none).
    fn tool_category(&self) -> String {
        self.active_tool()
            .map(|t| t.asset_category)
            .unwrap_or_default()
    }

    /// Searches for what the library shows now (in the background).
    pub(crate) fn search_assets(&mut self, library_changed: bool) {
        let category = self.tool_category();
        let library = &mut self.library;
        library.generation += 1;
        let mut query = library.filters.query(library.text.clone());
        if library.for_tool && !category.is_empty() {
            query.category = Some(category.clone());
        }
        library.searched_category = Some(category);
        let generation = self.library.generation;
        self.request_search((generation, query, library_changed));
    }

    /// Searches again from the top.
    fn search_from_top(&mut self) {
        self.library.from_top = true;
        self.search_assets(false);
    }

    /// The active tool changed: with "For this tool" on, its assets show.
    pub(crate) fn tool_category_changed(&mut self) {
        let category = self.tool_category();
        if self.library.searched_category.as_ref() != Some(&category) {
            if self.library.for_tool {
                self.search_from_top();
            } else {
                self.library.searched_category = Some(category);
            }
        }
    }

    pub(crate) fn search_text(&mut self, text: String) {
        if self.library.text != text {
            self.library.text = text;
            self.search_from_top();
        } else {
            self.search_assets(false);
        }
    }

    pub(crate) fn set_for_tool(&mut self, on: bool) {
        if std::mem::replace(&mut self.library.for_tool, on) != on {
            self.search_from_top();
        }
    }

    pub(crate) fn set_show_recent(&mut self, on: bool) {
        if std::mem::replace(&mut self.library.show_recent, on) != on {
            self.search_from_top();
        }
    }

    pub(crate) fn assets_found(&mut self, generation: u64, items: Vec<AssetSummary>) {
        let library = &mut self.library;
        if generation != library.generation {
            return;
        }
        library.shown = if library.show_recent {
            recent_first(items, &library.recent)
        } else {
            items
        };
        library.revision += 1;
        library.scroll_to_top = std::mem::take(&mut library.from_top);
    }

    pub(crate) fn facets_found(&mut self, generation: u64, facets: AssetFacets) {
        if generation == self.library.generation {
            self.library.facets = facets;
        }
    }

    /// Opens or closes a section or tag set of the browse tree.
    pub(crate) fn toggle_filter(&mut self, key: &str) {
        let expanded = &mut self.library.expanded;
        if !expanded.remove(key) {
            expanded.insert(key.to_string());
        }
    }

    /// Picks (or, if already picked, drops) the filter of row `key`; a
    /// section header opens or closes.
    pub(crate) fn pick_filter(&mut self, key: &str) {
        if key.starts_with("h:") {
            self.toggle_filter(key);
            return;
        }
        let library = &mut self.library;
        let selected = library.filters.selects(key);
        let facets = &library.facets;
        let filters = &mut library.filters;
        if let Some(category) = key.strip_prefix("c:") {
            filters.category = (!selected).then(|| category.to_string());
        } else if let Some(id) = key.strip_prefix("p:") {
            let name = facets
                .packs
                .iter()
                .find(|p| p.value == id)
                .map_or(id.to_string(), |p| p.label.clone());
            filters.pack = (!selected).then(|| (id.to_string(), name));
        } else if let Some(set) = key.strip_prefix("s:") {
            let tags: Vec<String> = facets
                .tag_sets
                .iter()
                .find(|s| s.name == set)
                .map(|s| s.tags.iter().map(|t| t.value.clone()).collect())
                .unwrap_or_default();
            filters.tags = (!selected && !tags.is_empty()).then(|| (set.to_string(), tags));
        } else if let Some(tag) = key.strip_prefix("t:") {
            filters.tags = (!selected).then(|| (tag.to_string(), vec![tag.to_string()]));
        }
        self.search_from_top();
    }

    pub(crate) fn clear_filters(&mut self) {
        self.library.filters = Filters::default();
        self.search_from_top();
    }

    /// An asset was picked in the library: it goes to the front of
    /// "Recent", and the active tool works with it, or the Place tool
    /// places it.
    pub(crate) fn pick_asset(&mut self, asset: ContentHash, cx: &mut Context) -> Handled {
        let name = self
            .library
            .shown
            .iter()
            .find(|a| a.hash == asset)
            .map(|a| a.name.clone())
            .unwrap_or_default();
        self.library.picked = Some(asset.clone());
        let recent = &mut self.library.recent;
        recent.retain(|h| *h != asset);
        recent.insert(0, asset.clone());
        recent.truncate(RECENT);
        if self.asset_picked(&asset, cx) == Handled::Yes {
            self.set_status(format!(
                "Picked “{name}” – it's used by this tool's options"
            ));
            return Handled::Yes;
        }
        self.select_tool(PLACE_TOOL, cx);
        self.set_status(if self.touch() {
            format!("Placing “{name}”: tap the map (Select stops it)")
        } else {
            format!("Placing “{name}”: click on the map (Esc or Select (1) to stop)")
        });
        Handled::No
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag_filter(name: &str, tags: &[&str]) -> Filters {
        Filters {
            tags: Some((name.into(), tags.iter().map(|t| t.to_string()).collect())),
            ..Filters::default()
        }
    }

    #[test]
    fn selection_matches_the_kind_of_row() {
        let set = tag_filter(
            "[FA] Storage",
            &["[FA] Storage - Chests", "[FA] Storage - Barrels"],
        );
        assert!(set.selects("s:[FA] Storage"));
        assert!(
            !set.selects("t:[FA] Storage"),
            "a tag named like the set isn't the set"
        );
        let tag = tag_filter("[FA] Storage", &["[FA] Storage"]);
        assert!(tag.selects("t:[FA] Storage"));

        let filters = Filters {
            category: Some("terrain".into()),
            pack: Some(("FA30DD01".into(), "FA Assets A".into())),
            tags: None,
        };
        assert!(filters.selects("c:terrain"));
        assert!(filters.selects("p:FA30DD01"));
        assert!(!filters.selects("c:objects"));
        assert!(!filters.selects("h:categories"));
    }

    #[test]
    fn filters_become_a_query_and_a_summary() {
        let filters = Filters {
            category: Some("objects".into()),
            pack: Some(("FA30DD01".into(), "FA Assets A".into())),
            tags: Some((
                "[FA] Decor".into(),
                vec!["[FA] Rugs".into(), "[FA] Pottery".into()],
            )),
        };
        let q = filters.query("oak".into());
        assert_eq!(q.text, "oak");
        assert_eq!(q.pack.as_deref(), Some("FA30DD01"));
        assert_eq!(q.tags.len(), 2);
        assert_eq!(filters.summary(), "objects · FA Assets A · [FA] Decor");
        assert_eq!(Filters::default().summary(), "");
    }
}
