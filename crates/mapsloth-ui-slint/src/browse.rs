//! The browse sidebar of the asset panel: a collapsible tree of categories,
//! packs, tag sets and tags with counts. Picking an entry filters the asset
//! grid together with the text search.

use std::{cell::RefCell, collections::HashSet, rc::Rc};

use mapsloth_application::ports::{AssetFacets, FacetCount};
use slint::{Model, ModelNotify, ModelTracker, SharedString};

use crate::{
    MainWindow, Shared, action,
    assets::{AssetGrid, Filters},
    generated::FilterRow,
    with_state,
};

/// Section headers; their keys start with `h:`.
const SECTIONS: [(&str, &str); 4] = [
    ("h:categories", "Categories"),
    ("h:packs", "Packs"),
    ("h:sets", "Tag sets"),
    ("h:tags", "All tags"),
];

/// The tree as a flat list of visible rows (a Slint model).
pub struct FilterTree {
    grid: Rc<AssetGrid>,
    facets: RefCell<AssetFacets>,
    /// Keys of expanded rows.
    expanded: RefCell<HashSet<String>>,
    rows: RefCell<Vec<FilterRow>>,
    notify: ModelNotify,
}

fn row(depth: i32, key: String, label: &str, count: Option<usize>, expandable: bool) -> FilterRow {
    FilterRow {
        depth,
        key: key.into(),
        label: label.into(),
        count: count.map(|n| n.to_string()).unwrap_or_default().into(),
        expandable,
        expanded: false,
        selected: false,
    }
}

impl FilterTree {
    pub fn new(grid: Rc<AssetGrid>) -> Self {
        Self {
            grid,
            facets: RefCell::default(),
            expanded: RefCell::new(HashSet::from(["h:categories".to_string()])),
            rows: RefCell::default(),
            notify: ModelNotify::default(),
        }
    }

    /// New counts arrived: rebuild the rows.
    pub fn set_facets(&self, facets: AssetFacets) {
        *self.facets.borrow_mut() = facets;
        self.rebuild();
    }

    fn rebuild(&self) {
        let facets = self.facets.borrow();
        let expanded = self.expanded.borrow();
        let filters = self.grid.filters();
        let mut rows = Vec::new();
        let leaves = |rows: &mut Vec<FilterRow>, prefix: &str, depth: i32, items: &[FacetCount]| {
            for f in items {
                rows.push(row(
                    depth,
                    format!("{prefix}{}", f.value),
                    &f.label,
                    Some(f.count),
                    false,
                ));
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
                        rows.push(row(
                            1,
                            set_key,
                            &set.name,
                            Some(set.count),
                            !set.tags.is_empty(),
                        ));
                        if open {
                            leaves(&mut rows, "t:", 2, &set.tags);
                        }
                    }
                }
                _ => leaves(&mut rows, "t:", 1, &facets.tags),
            }
        }
        for r in &mut rows {
            r.expanded = expanded.contains(r.key.as_str());
            r.selected = is_selected(&filters, &r.key);
        }
        *self.rows.borrow_mut() = rows;
        self.notify.reset();
    }

    /// Opens or closes a section or tag set.
    pub fn toggle(&self, key: &str) {
        {
            let mut expanded = self.expanded.borrow_mut();
            if !expanded.remove(key) {
                expanded.insert(key.to_string());
            }
        }
        self.rebuild();
    }

    /// Picks (or, if already picked, drops) the filter of row `key`.
    pub fn pick(&self, key: &str) {
        if key.starts_with("h:") {
            self.toggle(key);
            return;
        }
        let mut filters = self.grid.filters();
        let selected = is_selected(&filters, key);
        let facets = self.facets.borrow().clone();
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
        self.grid.set_filters(filters);
        self.rebuild();
    }

    /// Drops every filter.
    pub fn clear(&self) {
        self.grid.set_filters(Filters::default());
        self.rebuild();
    }
}

/// Whether row `key` is the active filter of its kind.
fn is_selected(filters: &Filters, key: &str) -> bool {
    if let Some(c) = key.strip_prefix("c:") {
        filters.category.as_deref() == Some(c)
    } else if let Some(p) = key.strip_prefix("p:") {
        filters.pack.as_ref().is_some_and(|(id, _)| id == p)
    } else if let Some(name) = key.strip_prefix("s:").or_else(|| key.strip_prefix("t:")) {
        // A set and a tag can share a name ("[FA] Storage"); match the kind too.
        filters.tags.as_ref().is_some_and(|(n, tags)| {
            n == name && (key.starts_with("s:") || tags.len() == 1 && tags[0] == name)
        })
    } else {
        false
    }
}

impl Model for FilterTree {
    type Data = FilterRow;

    fn row_count(&self) -> usize {
        self.rows.borrow().len()
    }

    fn row_data(&self, row: usize) -> Option<FilterRow> {
        self.rows.borrow().get(row).cloned()
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_facets_ready(action(ui, state, |_, s| {
        if let Some(facets) = s.grid.facets_arrived() {
            s.browse.set_facets(facets);
        }
    }));
    ui.on_filter_picked(with_state(ui, state, |_, s, key: SharedString| {
        s.browse.pick(&key);
    }));
    ui.on_filter_toggled(with_state(ui, state, |_, s, key: SharedString| {
        s.browse.toggle(&key);
    }));
    ui.on_clear_filters(action(ui, state, |_, s| s.browse.clear()));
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
        assert!(is_selected(&set, "s:[FA] Storage"));
        assert!(
            !is_selected(&set, "t:[FA] Storage"),
            "a tag named like the set isn't the set"
        );
        let tag = tag_filter("[FA] Storage", &["[FA] Storage"]);
        assert!(is_selected(&tag, "t:[FA] Storage"));

        let filters = Filters {
            category: Some("terrain".into()),
            pack: Some(("FA30DD01".into(), "FA Assets A".into())),
            tags: None,
        };
        assert!(is_selected(&filters, "c:terrain"));
        assert!(is_selected(&filters, "p:FA30DD01"));
        assert!(!is_selected(&filters, "c:objects"));
        assert!(!is_selected(&filters, "h:categories"));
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
