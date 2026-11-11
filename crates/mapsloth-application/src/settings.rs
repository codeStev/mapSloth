//! User preferences that outlive a session (M7): tool and view options.
//! Stored through the [`SettingsStore`] port; values out of range fall
//! back to their defaults, so old or newer files never break startup.

use std::{collections::BTreeMap, fmt};

/// The preferences. Menu choices are indexes into the UI's menus.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Grid snap mode (index: off, cells, half cells, centers).
    pub snap_mode: u32,
    /// Snap to other objects.
    pub snap_objects: bool,
    /// Draw the light preview.
    pub light_preview: bool,
    /// Mark walls lying on other walls (in every tool).
    pub wall_check: bool,
    /// Whether the tool panel on the left is open.
    pub tool_panel_open: bool,
    /// Export resolution (index into the resolution menu).
    pub export_resolution: u32,
    /// Brush radius in grid cells (Terrain, Scatter, Liquid).
    pub brush_radius: f64,
    /// Terrain brush strength (index).
    pub brush_strength: u32,
    /// Scatter density (index).
    pub scatter_density: u32,
    /// Liquid kind (index).
    pub liquid_kind: u32,
    /// Wall blocking preset (index).
    pub wall_preset: u32,
    /// Door kind (index).
    pub door_kind: u32,
    /// Mask color for new colorable objects (`#rrggbb`), empty = original.
    pub color: String,
    /// Whether the asset browser's Browse tree is open.
    pub browse_open: bool,
    /// Seconds between autosaves (at least 5).
    pub autosave_seconds: u32,
    /// Options of tools on the plugin API, by tool id, then option name.
    pub tools: BTreeMap<String, BTreeMap<String, String>>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            snap_mode: 1,
            snap_objects: true,
            light_preview: true,
            wall_check: true,
            tool_panel_open: true,
            export_resolution: 2,
            brush_radius: 2.0,
            brush_strength: 1,
            scatter_density: 1,
            liquid_kind: 0,
            wall_preset: 0,
            door_kind: 0,
            color: "#8a6a4b".into(),
            browse_open: false,
            autosave_seconds: 30,
            tools: BTreeMap::new(),
        }
    }
}

/// Smallest brush radius, in grid cells.
pub const MIN_BRUSH: f64 = 0.25;
/// Largest brush radius, in grid cells.
pub const MAX_BRUSH: f64 = 16.0;
/// Brush radii of the old size menu (settings written before free sizes).
pub const OLD_BRUSH_SIZES: [f64; 5] = [0.5, 1.0, 2.0, 4.0, 8.0];

impl Settings {
    /// Clamps every value into its valid range.
    pub fn sanitized(mut self) -> Self {
        let d = Self::default();
        let clamp = |v: &mut u32, max: u32, default: u32| {
            if *v > max {
                *v = default;
            }
        };
        clamp(&mut self.snap_mode, 3, d.snap_mode);
        clamp(&mut self.export_resolution, 5, d.export_resolution);
        self.brush_radius = if self.brush_radius.is_finite() {
            self.brush_radius.clamp(MIN_BRUSH, MAX_BRUSH)
        } else {
            d.brush_radius
        };
        clamp(&mut self.brush_strength, 2, d.brush_strength);
        clamp(&mut self.scatter_density, 2, d.scatter_density);
        clamp(&mut self.liquid_kind, 3, d.liquid_kind);
        clamp(&mut self.wall_preset, 3, d.wall_preset);
        clamp(&mut self.door_kind, 4, d.door_kind);
        self.autosave_seconds = self.autosave_seconds.clamp(5, 3600);
        self
    }
}

/// Why settings couldn't be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsError(pub String);

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "settings: {}", self.0)
    }
}

impl std::error::Error for SettingsError {}

/// Where settings live (implemented by `mapsloth-adapter-file`).
pub trait SettingsStore {
    /// The stored settings; defaults if there are none yet.
    fn load(&self) -> Result<Settings, SettingsError>;

    /// Stores `settings`.
    fn save(&self, settings: &Settings) -> Result<(), SettingsError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn out_of_range_values_fall_back_to_defaults() {
        let s = Settings {
            snap_mode: 9,
            brush_radius: 100.0,
            autosave_seconds: 1,
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(s.snap_mode, 1);
        assert_eq!(s.brush_radius, MAX_BRUSH, "clamped");
        assert_eq!(s.autosave_seconds, 5);
    }
}
