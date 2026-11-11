//! Applying and collecting user settings (tool and view options).

use mapsloth_application::settings::Settings;
use mapsloth_domain::color::Color;

use crate::{MainWindow, State};

fn index(v: i32) -> u32 {
    u32::try_from(v).unwrap_or(0)
}

/// Puts `settings` into the window and the state.
pub fn apply(ui: &MainWindow, s: &mut State, settings: &Settings) {
    ui.set_snap_mode(settings.snap_mode as i32);
    ui.set_snap_objects(settings.snap_objects);
    ui.set_light_preview(settings.light_preview);
    ui.set_wall_check(settings.wall_check);
    ui.set_tool_panel_open(settings.tool_panel_open);
    ui.set_export_resolution(settings.export_resolution as i32);
    ui.set_brush_radius(settings.brush_radius as f32);
    ui.set_brush_strength(settings.brush_strength as i32);
    ui.set_scatter_density(settings.scatter_density as i32);
    ui.set_liquid_kind(settings.liquid_kind as i32);
    ui.set_wall_preset(settings.wall_preset as i32);
    ui.set_door_kind(settings.door_kind as i32);
    ui.set_browse_open(settings.browse_open);
    s.color = Color::from_hex(&settings.color);
    s.autosave_seconds = settings.autosave_seconds;
}

/// The current settings from the window and the state.
pub fn collect(ui: &MainWindow, s: &State) -> Settings {
    Settings {
        snap_mode: index(ui.get_snap_mode()),
        snap_objects: ui.get_snap_objects(),
        light_preview: ui.get_light_preview(),
        wall_check: ui.get_wall_check(),
        tool_panel_open: ui.get_tool_panel_open(),
        export_resolution: index(ui.get_export_resolution()),
        brush_radius: f64::from(ui.get_brush_radius()),
        brush_strength: index(ui.get_brush_strength()),
        scatter_density: index(ui.get_scatter_density()),
        liquid_kind: index(ui.get_liquid_kind()),
        wall_preset: index(ui.get_wall_preset()),
        door_kind: index(ui.get_door_kind()),
        color: s.color.map(Color::to_hex).unwrap_or_default(),
        browse_open: ui.get_browse_open(),
        autosave_seconds: s.autosave_seconds,
        tools: Default::default(),
    }
    .sanitized()
}

/// Stores the current settings; failures only go to the status bar.
pub fn save(ui: &MainWindow, s: &mut State) {
    let settings = collect(ui, s);
    if let Err(e) = s.services.settings.save(&settings) {
        s.status = e.to_string();
    }
}
