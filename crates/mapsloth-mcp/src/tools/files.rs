//! Prefabs and the map as a file: save, open, new and export.

use super::*;

#[tool_router(router = files_router, vis = "pub(super)")]
impl MapSlothMcp {
    #[tool(
        description = "The saved prefabs (groups of objects and lights from the Stamp tool) by name and key."
    )]
    pub(super) async fn list_prefabs(&self) -> CallToolResult {
        let ports = self.ports.clone();
        task::spawn_blocking(move || match ports.prefabs.list() {
            Ok(list) => ok(json!(
                list.iter()
                    .map(|p| json!({ "name": p.name, "key": p.key }))
                    .collect::<Vec<_>>()
            )),
            Err(e) => fail(e.to_string()),
        })
        .await
        .unwrap_or_else(|e| fail(e.to_string()))
    }

    #[tool(
        description = "Place a copy of a saved prefab centred at a point, turned by a rotation. One undo step."
    )]
    pub(super) async fn stamp_prefab(
        &self,
        Parameters(p): Parameters<StampPrefab>,
    ) -> CallToolResult {
        let ports = self.ports.clone();
        let wanted = p.prefab.clone();
        let loaded = task::spawn_blocking(move || {
            let list = ports.prefabs.list().map_err(|e| e.to_string())?;
            let key = list
                .iter()
                .find(|i| i.key == wanted)
                .or_else(|| {
                    list.iter()
                        .find(|i| i.name.eq_ignore_ascii_case(wanted.trim()))
                })
                .map(|i| i.key.clone())
                .ok_or_else(|| format!("no prefab named {wanted}"))?;
            ports.prefabs.load(&key).map_err(|e| e.to_string())
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
        let prefab = match loaded {
            Ok(prefab) => prefab,
            Err(e) => return fail(e),
        };
        self.on_main(move |cx| {
            let layer = match object_layer(cx, p.layer.as_deref()) {
                Ok(l) => l,
                Err(e) => return fail(e),
            };
            let at = Point::new(p.x, p.y);
            let rotation = p.rotation.unwrap_or(0.0);
            match prefabs::stamp(cx.editor, layer, cx.ids, &prefab, at, rotation) {
                Ok(placed) => ok(json!({
                    "objects": placed.iter().map(|id| id_text(id.0)).collect::<Vec<_>>(),
                })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Save objects (and lights to carry along) as a prefab the user can stamp in the app."
    )]
    pub(super) async fn save_prefab(
        &self,
        Parameters(p): Parameters<SavePrefab>,
    ) -> CallToolResult {
        let name = p.name.trim().to_string();
        if name.is_empty() {
            return fail("give the prefab a name");
        }
        let mut lights = Vec::new();
        for text in p.lights.iter().flatten() {
            match parse_id(text) {
                Ok(id) => lights.push(LightId(id)),
                Err(e) => return fail(e),
            }
        }
        // Copying happens on the app's thread, writing the file doesn't.
        self.on_main_then(
            move |cx| {
                let selection = selection_of(cx.editor.scene(), &p.objects)?;
                prefabs::capture(cx.editor.scene(), &selection, &lights, &name, cx.ids)
                    .ok_or_else(|| "give at least one object".to_string())
            },
            |captured, ports| match captured.and_then(|prefab| {
                let key = ports.prefabs.save(&prefab).map_err(|e| e.to_string())?;
                Ok((key, prefab.name))
            }) {
                Ok((key, name)) => ok(json!({ "key": key, "name": name })),
                Err(e) => fail(e),
            },
        )
        .await
    }

    #[tool(
        description = "Save the map to its file, or to a new .slothmap file (absolute path). Never replaces another existing file unless overwrite is true; ask the user first."
    )]
    pub(super) async fn save_map(&self, Parameters(p): Parameters<SaveMap>) -> CallToolResult {
        let path = match p
            .path
            .as_deref()
            .map(|t| map_file(t, "slothmap"))
            .transpose()
        {
            Ok(path) => path,
            Err(e) => return fail(e),
        };
        self.on_documents(move |d| {
            let current = d.state().path;
            if let Some(path) = &path
                && path.exists()
                && current.as_deref() != Some(path.as_path())
                && !p.overwrite.unwrap_or(false)
            {
                return fail(format!(
                    "{} exists; ask the user, then pass overwrite: true",
                    path.display()
                ));
            }
            if path.is_none() && current.is_none() {
                return fail("the map has no file yet: give a path ending in .slothmap");
            }
            match d.save(path.as_deref()) {
                Ok(saved) => ok(json!({ "saved": saved })),
                Err(e) => fail(e),
            }
        })
        .await
    }

    #[tool(
        description = "Open a map file (absolute path; .slothmap or another tool's map the app imports, e.g. .dungeondraft_map) in place of the open one. With unsaved changes it refuses unless discard_changes is true; ask the user first."
    )]
    pub(super) async fn open_map(&self, Parameters(p): Parameters<OpenMap>) -> CallToolResult {
        let path = PathBuf::from(&p.path);
        if !path.is_absolute() || !path.is_file() {
            return fail(format!("no file at {} (give an absolute path)", p.path));
        }
        self.on_documents(move |d| {
            if let Err(e) = may_drop(d.state(), p.discard_changes) {
                return fail(e);
            }
            match d.open(&path) {
                Ok(status) => ok(json!({ "opened": path, "status": status })),
                Err(e) => fail(e),
            }
        })
        .await
    }

    #[tool(
        description = "Start a new, empty map of width × height cells in place of the open one. With unsaved changes it refuses unless discard_changes is true; ask the user first."
    )]
    pub(super) async fn new_map(&self, Parameters(p): Parameters<NewMap>) -> CallToolResult {
        if !(1.0..=MAX_MAP_CELLS).contains(&p.width) || !(1.0..=MAX_MAP_CELLS).contains(&p.height) {
            return fail(format!("width and height must be 1 to {MAX_MAP_CELLS}"));
        }
        self.on_documents(move |d| {
            if let Err(e) = may_drop(d.state(), p.discard_changes) {
                return fail(e);
            }
            match d.new_map(Point::new(p.width, p.height)) {
                Ok(()) => ok(json!({ "size_cells": [p.width, p.height] })),
                Err(e) => fail(e),
            }
        })
        .await
    }

    #[tool(
        description = "Export the map for a VTT or as an image (absolute path; the extension picks the format, e.g. .dd2vtt for Universal VTT/Roll20). Everything goes into a folder named like the file next to it (exports/village.json → exports/village/village.json; not nested again inside such a folder); levels go to one file each where the format needs it. The result lists the files written. Never replaces an existing file unless overwrite is true; ask the user first."
    )]
    pub(super) async fn export_map(&self, Parameters(p): Parameters<ExportMap>) -> CallToolResult {
        let formats: Vec<String> = self
            .ports
            .exporters
            .iter()
            .map(|e| format!("{} (.{})", e.name(), e.extension()))
            .collect();
        let path = PathBuf::from(&p.path);
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_lowercase);
        let Some(exporter) = self
            .ports
            .exporters
            .iter()
            .find(|e| extension.as_deref() == Some(e.extension()))
            .cloned()
        else {
            return fail(format!(
                "use one of these extensions: {}",
                formats.join(", ")
            ));
        };
        if !path.is_absolute() {
            return fail("give an absolute path");
        }
        // Each export gets a folder of its own (with all its images).
        let path = export_path(&path);
        if path.exists() && !p.overwrite.unwrap_or(false) {
            return fail(format!(
                "{} exists; ask the user, then pass overwrite: true",
                path.display()
            ));
        }
        let ppc = p.pixels_per_cell.unwrap_or(100).clamp(10, 256);
        self.on_main_then(
            |cx| {
                let scene = cx.editor.scene();
                (scene.clone(), AssetFacts::of(scene, cx.assets))
            },
            move |(scene, facts), ports| {
                let options = BakeOptions {
                    pixels_per_cell: ppc,
                };
                let bake = if exporter.split_overhead() {
                    bake_levels_split
                } else {
                    bake_levels
                };
                let levels = match bake(&scene, &facts, ports.images.as_ref(), options) {
                    Ok(levels) => levels,
                    Err(e) => return fail(e.to_string()),
                };
                let started = SystemTime::now();
                if let Some(dir) = path.parent()
                    && let Err(e) = std::fs::create_dir_all(dir)
                {
                    return fail(format!("could not create {}: {e}", dir.display()));
                }
                if let Err(e) = exporter.export(&scene, &levels, &path) {
                    return fail(e.to_string());
                }
                let files = written_since(&path, started);
                let mut missing: Vec<&str> = levels
                    .iter()
                    .flat_map(|l| l.baked.missing.iter().map(ContentHash::as_str))
                    .collect();
                missing.sort_unstable();
                missing.dedup();
                ok(json!({
                    "format": exporter.name(),
                    "pixels_per_cell": ppc,
                    "files": files,
                    "missing_assets": missing,
                }))
            },
        )
        .await
    }
}
