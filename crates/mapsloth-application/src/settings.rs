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
    /// Show the levels below an upper level under it.
    pub levels_below: bool,
    /// Mark walls lying on other walls (in every tool).
    pub wall_check: bool,
    /// Whether the tool panel on the left is open.
    pub tool_panel_open: bool,
    /// Export resolution (index into the resolution menu).
    pub export_resolution: u32,
    /// Image format of file exports (index into its menu, ADR-0118).
    pub export_images: u32,
    /// Mask color for new colorable objects (`#rrggbb`), empty = original.
    pub color: String,
    /// Whether the asset browser's Browse tree is open.
    pub browse_open: bool,
    /// Whether the right dock's Map section (level, size, layers) is open.
    pub map_open: bool,
    /// Seconds between autosaves (at least 5).
    pub autosave_seconds: u32,
    /// The UI theme's id (ADR-0063), or `system` to follow the desktop's
    /// dark or light setting. An unknown id falls back to the default.
    pub theme: String,
    /// The UI density (ADR-0063): `comfortable` or `compact`.
    pub density: String,
    /// Options of tools on the plugin API, by tool id, then option name.
    pub tools: BTreeMap<String, BTreeMap<String, String>>,
    /// Options of service plugins (incl. whether they run), by id.
    pub services: BTreeMap<String, BTreeMap<String, String>>,
    /// Options of VTT links (ADR-0073: relay URL, last world), by link id;
    /// never their keys.
    pub links: BTreeMap<String, BTreeMap<String, String>>,
    /// Window layout the UI keeps for itself (e.g. dock sizes, folded docks;
    /// ADR-0059): not interpreted here.
    pub layout: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            snap_mode: 1,
            snap_objects: true,
            light_preview: true,
            levels_below: true,
            wall_check: true,
            tool_panel_open: true,
            export_resolution: 2,
            export_images: 0,
            color: "#8a6a4b".into(),
            browse_open: false,
            map_open: true,
            autosave_seconds: 30,
            theme: "moss-dark".into(),
            density: "comfortable".into(),
            tools: BTreeMap::new(),
            services: BTreeMap::new(),
            links: BTreeMap::new(),
            layout: BTreeMap::new(),
        }
    }
}

/// Smallest brush radius, in grid cells.
pub const MIN_BRUSH: f64 = 0.25;
/// Largest brush radius, in grid cells.
pub const MAX_BRUSH: f64 = 16.0;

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
        clamp(&mut self.export_images, 2, d.export_images);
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
pub trait SettingsStore: Send {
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
            autosave_seconds: 1,
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(s.snap_mode, 1);
        assert_eq!(s.autosave_seconds, 5);
    }
}
