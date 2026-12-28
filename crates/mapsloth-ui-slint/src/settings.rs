//! Applying and collecting user settings (tool and view options).

use slint::ComponentHandle;
use std::collections::BTreeMap;

use mapsloth_session::app::Settings;

use crate::{
    MainWindow, State,
    generated::{ExportState, LayoutState, LevelState, LibraryState, MapState, ViewState},
    print, services, stamps, theme,
};

fn index(v: i32) -> u32 {
    u32::try_from(v).unwrap_or(0)
}

/// Puts `settings` into the window and the state.
pub fn apply(ui: &MainWindow, s: &mut State, settings: &Settings) {
    let library_state = ui.global::<LibraryState>();
    let view_state = ui.global::<ViewState>();
    view_state.set_snap_mode(settings.snap_mode as i32);
    view_state.set_snap_objects(settings.snap_objects);
    view_state.set_light_preview(settings.light_preview);
    view_state.set_levels_below(settings.levels_below);
    view_state.set_wall_check(settings.wall_check);
    ui.global::<LayoutState>()
        .set_tool_panel_open(settings.tool_panel_open);
    ui.global::<ExportState>()
        .set_resolution(settings.export_resolution as i32);
    ui.global::<ExportState>()
        .set_image(settings.export_images as i32);
    library_state.set_browse_open(settings.browse_open);
    ui.global::<LevelState>().set_open(settings.map_open);
    apply_layout(ui, &settings.layout);
    stamps::refresh_if_shown(ui, s);
    // The session's share: tools, colour, library switches and recent assets, VTT connections.
    s.session.restore_settings(settings);
    library_state.set_for_tool(s.session.library_for_tool());
    library_state.set_recent(s.session.library_recent());
    print::restore_settings(ui, s.session.print_form());
    s.autosave_seconds = settings.autosave_seconds;
    theme::set_density(ui, s, settings.density == theme::COMPACT);
    theme::choose(ui, s, &settings.theme);
    services::restore(ui, s, &settings.services);
}

/// The current settings from the window and the state.
pub fn collect(ui: &MainWindow, s: &State) -> Settings {
    let view_state = ui.global::<ViewState>();
    let mut settings = Settings {
        snap_mode: index(view_state.get_snap_mode()),
        snap_objects: view_state.get_snap_objects(),
        light_preview: view_state.get_light_preview(),
        levels_below: view_state.get_levels_below(),
        wall_check: view_state.get_wall_check(),
        tool_panel_open: ui.global::<LayoutState>().get_tool_panel_open(),
        export_resolution: index(ui.global::<ExportState>().get_resolution()),
        export_images: index(ui.global::<ExportState>().get_image()),
        color: String::new(),
        browse_open: ui.global::<LibraryState>().get_browse_open(),
        map_open: ui.global::<LevelState>().get_open(),
        autosave_seconds: s.autosave_seconds,
        theme: s.themes.choice().to_string(),
        density: s.themes.density().to_string(),
        tools: Default::default(),
        services: services::settings(s),
        links: Default::default(),
        layout: layout(ui),
    };
    // The session's share: tools, colour, library switches and recent assets, VTT connections.
    s.session.store_settings(&mut settings);
    settings.sanitized()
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
        ui.global::<LayoutState>().set_left_dock_width(w);
    }
    if let Some(w) = width(RIGHT_DOCK, 240.0, 560.0) {
        ui.global::<LayoutState>().set_right_dock_width(w);
    }
    ui.global::<LayoutState>()
        .set_right_folded(layout.get(RIGHT_FOLDED).is_some_and(|v| v == "true"));
    if let Some(h) = width(BOTTOM_DOCK, 150.0, 2000.0) {
        ui.global::<LayoutState>().set_bottom_dock_height(h);
    }
    ui.global::<LayoutState>()
        .set_bottom_folded(layout.get(BOTTOM_FOLDED).is_some_and(|v| v == "true"));
    if let Some(t) = width(THUMB_SIZE, 48.0, 140.0) {
        ui.global::<LibraryState>().set_thumb_size(t);
    }
    ui.global::<LibraryState>().set_tab(i32::from(
        layout.get(LIBRARY_TAB).is_some_and(|v| v == "stamps"),
    ));
    ui.global::<ViewState>()
        .set_wheel_button(match layout.get(WHEEL_BUTTON).map(String::as_str) {
            Some("forward") => 1,
            Some("other") => 2,
            _ => 0,
        });
    ui.global::<ViewState>()
        .set_show_legend(layout.get(LEGEND).is_none_or(|v| v == "true"));
    ui.global::<MapState>()
        .set_legend_folded(layout.get(LEGEND_FOLDED).is_some_and(|v| v == "true"));
}

fn layout(ui: &MainWindow) -> BTreeMap<String, String> {
    let layout_state = ui.global::<LayoutState>();
    BTreeMap::from([
        (
            LEFT_DOCK.to_string(),
            layout_state.get_left_dock_width().round().to_string(),
        ),
        (
            RIGHT_DOCK.to_string(),
            layout_state.get_right_dock_width().round().to_string(),
        ),
        (
            RIGHT_FOLDED.to_string(),
            layout_state.get_right_folded().to_string(),
        ),
        (
            BOTTOM_DOCK.to_string(),
            layout_state.get_bottom_dock_height().round().to_string(),
        ),
        (
            BOTTOM_FOLDED.to_string(),
            layout_state.get_bottom_folded().to_string(),
        ),
        (
            THUMB_SIZE.to_string(),
            ui.global::<LibraryState>()
                .get_thumb_size()
                .round()
                .to_string(),
        ),
        (
            WHEEL_BUTTON.to_string(),
            match ui.global::<ViewState>().get_wheel_button() {
                1 => "forward",
                2 => "other",
                _ => "back",
            }
            .to_string(),
        ),
        (
            LEGEND.to_string(),
            ui.global::<ViewState>().get_show_legend().to_string(),
        ),
        (
            LEGEND_FOLDED.to_string(),
            ui.global::<MapState>().get_legend_folded().to_string(),
        ),
        (
            LIBRARY_TAB.to_string(),
            if ui.global::<LibraryState>().get_tab() == 1 {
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
/// The mouse button that opens the tool wheel: `back`, `forward` or `other`.
const WHEEL_BUTTON: &str = "toolWheelButton";
/// The library's tab: `assets` or `stamps`.
const LIBRARY_TAB: &str = "libraryTab";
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
    s.kept_settings = Some(settings);
}

/// Stores the settings if they changed since they were stored last, so a
/// crash loses little of them.
pub fn save_changes(ui: &MainWindow, s: &mut State) {
    if s.kept_settings.as_ref() != Some(&collect(ui, s)) {
        save(ui, s);
    }
}
