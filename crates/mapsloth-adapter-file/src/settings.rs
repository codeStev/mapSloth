//! User settings as a small JSON file (`settings.json`).

use std::{collections::BTreeMap, fs, path::PathBuf};

use mapsloth_application::settings::{Settings, SettingsError, SettingsStore};
use serde_json::{Map, Value, json};

use crate::write_atomically;

/// Stores settings as JSON in a file.
#[derive(Debug, Clone)]
pub struct FileSettingsStore {
    path: PathBuf,
}

impl FileSettingsStore {
    /// Settings live in `path` (its directory is created on save).
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

fn error(e: impl ToString) -> SettingsError {
    SettingsError(e.to_string())
}

/// An object of strings; anything else is dropped.
fn strings(v: Option<&Value>) -> BTreeMap<String, String> {
    let Some(Value::Object(map)) = v else {
        return BTreeMap::new();
    };
    map.iter()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
        .collect()
}

/// Tool options: an object of objects of strings; anything else is dropped.
fn tools(v: Option<&Value>) -> BTreeMap<String, BTreeMap<String, String>> {
    let Some(Value::Object(tools)) = v else {
        return BTreeMap::new();
    };
    tools
        .iter()
        .filter_map(|(id, options)| {
            let options = options.as_object()?;
            let options = options
                .iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect();
            Some((id.clone(), options))
        })
        .collect()
}

impl SettingsStore for FileSettingsStore {
    fn load(&self) -> Result<Settings, SettingsError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
            Err(e) => return Err(error(e)),
        };
        let v: Value = serde_json::from_str(&text).map_err(error)?;
        let d = Settings::default();
        let int = |k: &str, default: u32| {
            v.get(k)
                .and_then(Value::as_u64)
                .map_or(default, |n| n.min(u32::MAX as u64) as u32)
        };
        let flag = |k: &str, default: bool| v.get(k).and_then(Value::as_bool).unwrap_or(default);
        Ok(Settings {
            snap_mode: int("snapMode", d.snap_mode),
            snap_objects: flag("snapObjects", d.snap_objects),
            light_preview: flag("lightPreview", d.light_preview),
            levels_below: flag("levelsBelow", d.levels_below),
            wall_check: flag("wallCheck", d.wall_check),
            tool_panel_open: flag("toolPanelOpen", d.tool_panel_open),
            export_resolution: int("exportResolution", d.export_resolution),
            export_images: int("exportImages", d.export_images),
            color: v
                .get("color")
                .and_then(Value::as_str)
                .map_or(d.color.clone(), str::to_string),
            browse_open: flag("browseOpen", d.browse_open),
            map_open: flag("mapOpen", d.map_open),
            autosave_seconds: int("autosaveSeconds", d.autosave_seconds),
            theme: v
                .get("theme")
                .and_then(Value::as_str)
                .map_or(d.theme.clone(), str::to_string),
            density: v
                .get("density")
                .and_then(Value::as_str)
                .map_or(d.density.clone(), str::to_string),
            tools: tools(v.get("tools")),
            services: tools(v.get("services")),
            links: tools(v.get("links")),
            layout: strings(v.get("layout")),
        }
        .sanitized())
    }

    fn save(&self, s: &Settings) -> Result<(), SettingsError> {
        // Keep keys this version doesn't know (written by newer versions).
        let mut out: Map<String, Value> = fs::read_to_string(&self.path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let ours = json!({
            "snapMode": s.snap_mode,
            "snapObjects": s.snap_objects,
            "lightPreview": s.light_preview,
            "levelsBelow": s.levels_below,
            "wallCheck": s.wall_check,
            "toolPanelOpen": s.tool_panel_open,
            "exportResolution": s.export_resolution,
            "exportImages": s.export_images,
            "color": s.color,
            "browseOpen": s.browse_open,
            "mapOpen": s.map_open,
            "autosaveSeconds": s.autosave_seconds,
            "theme": s.theme,
            "density": s.density,
            "tools": s.tools,
            "services": s.services,
            "links": s.links,
            "layout": s.layout,
        });
        if let Value::Object(map) = ours {
            out.extend(map);
        }
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(error)?;
        }
        let text = serde_json::to_string_pretty(&Value::Object(out)).map_err(error)?;
        write_atomically(&self.path, &text).map_err(error)
    }
}
