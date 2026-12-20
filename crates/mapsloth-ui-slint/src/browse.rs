//! The browse sidebar of the asset panel: the session's tree of
//! categories, packs, tag sets and tags with counts (ADR-0098), as a Slint
//! model. Picking an entry filters the asset grid together with the text
//! search.

use std::cell::RefCell;

use mapsloth_session::{FilterRow, Intent};
use slint::{Model, ModelNotify, ModelTracker, SharedString};

use crate::{MainWindow, Shared, State, action, generated, intents::send, with_state};

/// The tree as a flat list of visible rows.
#[derive(Default)]
pub struct FilterTree {
    shown: RefCell<Vec<FilterRow>>,
    rows: RefCell<Vec<generated::FilterRow>>,
    notify: ModelNotify,
}

impl FilterTree {
    /// Shows `rows` if they changed.
    fn show(&self, rows: Vec<FilterRow>) {
        if *self.shown.borrow() == rows {
            return;
        }
        *self.rows.borrow_mut() = rows
            .iter()
            .map(|r| generated::FilterRow {
                depth: i32::try_from(r.depth).unwrap_or(0),
                key: r.key.as_str().into(),
                label: r.label.as_str().into(),
                count: r.count.map(|n| n.to_string()).unwrap_or_default().into(),
                expandable: r.expandable,
                expanded: r.expanded,
                selected: r.selected,
            })
            .collect();
        *self.shown.borrow_mut() = rows;
        self.notify.reset();
    }
}

/// Shows the session's browse tree.
pub fn show(s: &State) {
    s.browse.show(s.session.filter_rows());
}

impl Model for FilterTree {
    type Data = generated::FilterRow;

    fn row_count(&self) -> usize {
        self.rows.borrow().len()
    }

    fn row_data(&self, row: usize) -> Option<generated::FilterRow> {
        self.rows.borrow().get(row).cloned()
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_facets_ready(action(ui, state, |ui, s| {
        if let Some((generation, facets)) = s.grid.take_facets() {
            send(ui, s, Intent::FacetsFound { generation, facets });
        }
    }));
    ui.on_filter_picked(with_state(ui, state, |ui, s, key: SharedString| {
        send(ui, s, Intent::PickFilter(key.into()));
    }));
    ui.on_filter_toggled(with_state(ui, state, |ui, s, key: SharedString| {
        send(ui, s, Intent::ToggleFilter(key.into()));
    }));
    ui.on_clear_filters(action(ui, state, |ui, s| {
        send(ui, s, Intent::ClearFilters);
    }));
}
