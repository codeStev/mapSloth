//! Applying and collecting user settings (tool and view options).

use std::collections::BTreeMap;

use mapsloth_session::app::Settings;
use mapsloth_session::domain::{color::Color, scene::ContentHash};

use mapsloth_session::Intent;

use crate::{MainWindow, State, hosted, intents::send, print, services, stamps, theme};

fn index(v: i32) -> u32 {
    u32::try_from(v).unwrap_or(0)
}

/// Puts `settings` into the window and the state.
pub fn apply(ui: &MainWindow, s: &mut State, settings: &Settings) {
    ui.set_snap_mode(settings.snap_mode as i32);
    ui.set_snap_objects(settings.snap_objects);
    ui.set_light_preview(settings.light_preview);
    ui.set_levels_below(settings.levels_below);
    ui.set_wall_check(settings.wall_check);
    ui.set_tool_panel_open(settings.tool_panel_open);
    ui.set_export_resolution(settings.export_resolution as i32);
    ui.set_browse_open(settings.browse_open);
    ui.set_map_open(settings.map_open);
    apply_layout(ui, &settings.layout);
    print::restore_settings(ui, &settings.layout);
    stamps::refresh_if_shown(ui, s);
    // What was picked lately and the library's filters.
    if let Some(recent) = settings.layout.get(RECENT) {
        let recent = recent.split(' ').filter_map(ContentHash::parse).collect();
        s.session.restore_recent_assets(recent);
    }
    send(ui, s, Intent::LibraryForTool(ui.get_library_for_tool()));
    send(ui, s, Intent::LibraryRecent(ui.get_library_recent()));
    s.session.restore_color(Color::from_hex(&settings.color));
    s.autosave_seconds = settings.autosave_seconds;
    theme::set_density(ui, s, settings.density == theme::COMPACT);
    theme::choose(ui, s, &settings.theme);
    hosted::restore(s, &settings.tools);
    services::restore(ui, s, &settings.services);
    s.session.restore_vtt_settings(settings.links.clone());
}

/// The current settings from the window and the state.
pub fn collect(ui: &MainWindow, s: &State) -> Settings {
    Settings {
        snap_mode: index(ui.get_snap_mode()),
        snap_objects: ui.get_snap_objects(),
        light_preview: ui.get_light_preview(),
        levels_below: ui.get_levels_below(),
        wall_check: ui.get_wall_check(),
        tool_panel_open: ui.get_tool_panel_open(),
        export_resolution: index(ui.get_export_resolution()),
        color: s.session.color().map(Color::to_hex).unwrap_or_default(),
        browse_open: ui.get_browse_open(),
        map_open: ui.get_map_open(),
        autosave_seconds: s.autosave_seconds,
        theme: s.themes.choice().to_string(),
        density: s.themes.density().to_string(),
        tools: hosted::settings(s),
        services: services::settings(s),
        links: s.session.vtt_settings(),
        layout: {
            let mut layout = layout(ui);
            let recent = s.session.recent_assets();
            let recent: Vec<&str> = recent.iter().map(ContentHash::as_str).collect();
            layout.insert(RECENT.to_string(), recent.join(" "));
            print::store_settings(ui, &mut layout);
            layout
        },
    }
    .sanitized()
}

/// Dock sizes (logical pixels), folded docks and the library's thumbnail
/// size (ADR-0059);
/// the left dock's folding is `tool_panel_open`.
fn apply_layout(ui: &MainWindow, layout: &BTreeMap<String, String>) {
    let width = |key: &str, min: f32, max: f32| {
        layout
            .get(key)
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(min, max))
    };
    if let Some(w) = width(LEFT_DOCK, 260.0, 480.0) {
        ui.set_left_dock_width(w);
    }
    if let Some(w) = width(RIGHT_DOCK, 240.0, 560.0) {
        ui.set_right_dock_width(w);
    }
    ui.set_right_folded(layout.get(RIGHT_FOLDED).is_some_and(|v| v == "true"));
    if let Some(h) = width(BOTTOM_DOCK, 150.0, 2000.0) {
        ui.set_bottom_dock_height(h);
    }
    ui.set_bottom_folded(layout.get(BOTTOM_FOLDED).is_some_and(|v| v == "true"));
    if let Some(t) = width(THUMB_SIZE, 48.0, 140.0) {
        ui.set_thumb_size(t);
    }
    ui.set_library_for_tool(layout.get(FOR_TOOL).is_some_and(|v| v == "true"));
    ui.set_library_recent(layout.get(SHOW_RECENT).is_some_and(|v| v == "true"));
    ui.set_library_tab(i32::from(
        layout.get(LIBRARY_TAB).is_some_and(|v| v == "stamps"),
    ));
    ui.set_show_legend(layout.get(LEGEND).is_none_or(|v| v == "true"));
    ui.set_legend_folded(layout.get(LEGEND_FOLDED).is_some_and(|v| v == "true"));
}

fn layout(ui: &MainWindow) -> BTreeMap<String, String> {
    BTreeMap::from([
        (
            LEFT_DOCK.to_string(),
            ui.get_left_dock_width().round().to_string(),
        ),
        (
            RIGHT_DOCK.to_string(),
            ui.get_right_dock_width().round().to_string(),
        ),
        (RIGHT_FOLDED.to_string(), ui.get_right_folded().to_string()),
        (
            BOTTOM_DOCK.to_string(),
            ui.get_bottom_dock_height().round().to_string(),
        ),
        (
            BOTTOM_FOLDED.to_string(),
            ui.get_bottom_folded().to_string(),
        ),
        (
            THUMB_SIZE.to_string(),
            ui.get_thumb_size().round().to_string(),
        ),
        (FOR_TOOL.to_string(), ui.get_library_for_tool().to_string()),
        (LEGEND.to_string(), ui.get_show_legend().to_string()),
        (
            LEGEND_FOLDED.to_string(),
            ui.get_legend_folded().to_string(),
        ),
        (SHOW_RECENT.to_string(), ui.get_library_recent().to_string()),
        (
            LIBRARY_TAB.to_string(),
            if ui.get_library_tab() == 1 {
                "stamps"
            } else {
                "assets"
            }
            .to_string(),
        ),
    ])
}

const LEFT_DOCK: &str = "leftDockWidth";
const RIGHT_DOCK: &str = "rightDockWidth";
const RIGHT_FOLDED: &str = "rightDockFolded";
const BOTTOM_DOCK: &str = "bottomDockHeight";
const BOTTOM_FOLDED: &str = "bottomDockFolded";
const FOR_TOOL: &str = "libraryForTool";
const SHOW_RECENT: &str = "libraryRecent";
/// The library's tab: `assets` or `stamps`.
const LIBRARY_TAB: &str = "libraryTab";
/// Assets picked lately, newest first, separated by spaces.
const RECENT: &str = "libraryRecentAssets";
const THUMB_SIZE: &str = "thumbnailSize";
/// The map's legend is shown (with editor marks); folded to a button.
const LEGEND: &str = "mapLegend";
const LEGEND_FOLDED: &str = "mapLegendFolded";

/// Stores the current settings; failures only go to the status bar.
pub fn save(ui: &MainWindow, s: &mut State) {
    let settings = collect(ui, s);
    if let Err(e) = s.services.settings.save(&settings) {
        s.status = e.to_string();
    }
}
