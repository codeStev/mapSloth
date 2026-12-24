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
        check!(checked_xy(p.x, p.y));
        check!(checked(p.rotation, |r| limits::within(
            "a rotation",
            r,
            -3600.0,
            3600.0
        )));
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
                Err(e) => fail(e.to_string()),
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
                Err(e) => fail(e.to_string()),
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
            d.new_map(Point::new(p.width, p.height));
            ok(json!({ "size_cells": [p.width, p.height] }))
        })
        .await
    }

    #[tool(
        description = "Export the map for a VTT or as an image (absolute path; the extension picks the format, e.g. .dd2vtt for Universal VTT/Roll20). Everything goes into a folder named like the file next to it (exports/village.json → exports/village/village.json; not nested again inside such a folder); levels go to one file each where the format needs it. The result lists the files written; formats keeping the map along (Foundry VTT) also save a copy of the map file in the folder (map_file). Never replaces an existing file (any of the files it writes) unless overwrite is true; ask the user first."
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
        let Some(exporter) = extension
            .as_deref()
            .and_then(|e| exporter_for(&self.ports.exporters, e))
        else {
            return fail(format!(
                "use one of these extensions: {}",
                formats.join(", ")
            ));
        };
        let exporter = match &p.images {
            None => exporter,
            Some(name) => {
                let named = ImageFormat::ALL
                    .into_iter()
                    .find(|f| f.extension() == name.to_lowercase());
                let Some(images) = named else {
                    return fail("images is one of png, webp or jpg");
                };
                match exporter.with_images(images) {
                    // An image's own extension says its format.
                    Some(e) if e.extension() == exporter.extension() => e,
                    Some(_) => return fail("images and the path's extension disagree"),
                    None => return fail(format!("{} has no choice of images", exporter.name())),
                }
            }
        };
        if !path.is_absolute() {
            return fail("give an absolute path");
        }
        // Each export gets a folder of its own (with all its images).
        let path = export_path(&path);
        let overwrite = p.overwrite.unwrap_or(false);
        let ppc = p.pixels_per_cell.unwrap_or(100).clamp(10, 256);
        self.on_main_then(
            |cx| {
                let scene = cx.editor.scene();
                (scene.clone(), AssetFacts::of(scene, cx.assets))
            },
            move |(scene, facts), ports| {
                // Every file the export writes, not only the one named: an
                // earlier export of another format may sit in the folder.
                let existing = existing_export_files(exporter.as_ref(), &scene, &path);
                if !existing.is_empty() && !overwrite {
                    let names: Vec<String> =
                        existing.iter().map(|f| f.display().to_string()).collect();
                    return fail(format!(
                        "these files exist and would be replaced: {}; ask the user, then pass overwrite: true",
                        names.join(", ")
                    ));
                }
                let options = BakeOptions {
                    pixels_per_cell: ppc,
                };
                let baked = for_export(
                    &scene,
                    &facts,
                    ports.images.as_ref(),
                    options,
                    exporter.split_overhead(),
                    exporter.drawn_by_vtt(),
                );
                let (levels, art) = match baked {
                    Ok(baked) => baked,
                    Err(e) => return fail(e.to_string()),
                };
                let started = SystemTime::now();
                if let Some(dir) = path.parent()
                    && let Err(e) = std::fs::create_dir_all(dir)
                {
                    return fail(format!("could not create {}: {e}", dir.display()));
                }
                if let Err(e) = exporter.export_separate(&scene, &levels, &art, &path) {
                    return fail(e.to_string());
                }
                // The map it was made from goes along (ADR-0096).
                let copy = exporter.map_copy(&path);
                if let Some(copy) = &copy
                    && let Err(e) = ports.maps.save(&scene, copy)
                {
                    return fail(format!("could not save the map to {}: {e}", copy.display()));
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
                    "map_file": copy,
                    "missing_assets": missing,
                }))
            },
        )
        .await
    }

    #[tool(
        description = "Send the map straight into the running VTT world the user last sent to from MapSloth's export dialog (File › Send to Foundry VTT…); never any other world. Fails if they never picked one or it isn't open. If that world has this map's scene from an earlier send, it refuses unless update is true (MapSloth's walls, doors, lights and images there are replaced; tokens, notes and what was added in the VTT stay); ask the user first."
    )]
    pub(super) async fn send_map(&self, Parameters(p): Parameters<SendMap>) -> CallToolResult {
        let ppc = p.pixels_per_cell.unwrap_or(100).clamp(10, 256);
        let update = p.update.unwrap_or(false);
        let (host, ports) = (self.host.clone(), self.ports.clone());
        task::spawn_blocking(move || {
            let (target, title) = host
                .call_documents(|d| (d.vtt_target(), d.state().title))
                .map_err(|e| e.to_string())?;
            let VttTarget {
                link,
                connection,
                world,
                scene: sent_to,
                smaller_images,
                options,
            } = target.ok_or(
                "no VTT world picked yet: the user picks one in MapSloth's File › Send to Foundry VTT… and sends once",
            )?;
            let rename = p
                .scene_name
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty());
            let (scene, facts) = host
                .call(move |cx| {
                    if let Some(name) = rename
                        && name != cx.editor.scene().name
                    {
                        cx.editor
                            .execute(&RenameMapCommand { name })
                            .map_err(|e| e.to_string())?;
                    }
                    let scene = cx.editor.scene();
                    Ok::<_, String>((scene.clone(), AssetFacts::of(scene, cx.assets)))
                })
                .map_err(|e| e.to_string())??;
            let worlds = link.worlds(&connection).map_err(|e| e.to_string())?;
            let world = worlds
                .into_iter()
                .find(|w| w.id == world)
                .ok_or("the world last sent to isn't known to the relay any more: the user picks it again in the export dialog")?;
            if !world.online {
                return Err(format!(
                    "“{}” isn't open: a GM has to open it in the browser first",
                    world.title
                ));
            }
            // The scene the user sent the map to last (maybe another one).
            let scene_id = sent_to.unwrap_or_else(|| link.scene_id(&scene));
            let state = link
                .scene_state(&connection, &world, &scene_id)
                .map_err(|e| e.to_string())?;
            match state {
                SceneState::Sent if !update => {
                    return Err(format!(
                        "“{}” has this map's scene from an earlier send; ask the user, then pass update: true",
                        world.title
                    ));
                }
                SceneState::Other if !update => {
                    return Err(format!(
                        "the user sent this map to a scene in “{}” that MapSloth didn't make: updating replaces all its walls, lights, regions and levels; ask the user, then pass update: true",
                        world.title
                    ));
                }
                _ => {}
            }
            let place = match &p.folder {
                Some(path) => Some(
                    folder_at(link.as_ref(), &connection, &world, path)
                        .map_err(|e| e.to_string())?,
                ),
                None => None,
            };
            let exporter = link.exporter();
            let (levels, art) = for_export(
                &scene,
                &facts,
                ports.images.as_ref(),
                BakeOptions {
                    pixels_per_cell: ppc,
                },
                exporter.split_overhead(),
                exporter.drawn_by_vtt(),
            )
            .map_err(|e| e.to_string())?;
            let sent = link
                .send(
                    &connection,
                    &Destination {
                        world: &world,
                        scene: &scene_id,
                        folder: place.as_ref().map(|f| f.id.as_str()),
                        files: &title,
                        smaller_images,
                        options: SceneOptions {
                            activate: p.activate.unwrap_or(false),
                            ..options
                        },
                    },
                    &scene,
                    &levels,
                    &art,
                    &mut |_| {},
                )
                .map_err(|e| e.to_string())?;
            let mut missing: Vec<&str> = levels
                .iter()
                .flat_map(|l| l.baked.missing.iter().map(ContentHash::as_str))
                .collect();
            missing.sort_unstable();
            missing.dedup();
            // No folder asked for: an update keeps the scene where it is.
            let folder = match place {
                Some(f) => Some(f.label()),
                None => link
                    .structure(&connection, &world)
                    .ok()
                    .and_then(|st| {
                        let id = st.scenes.into_iter().find(|s| s.id == scene_id)?.folder?;
                        st.folders.into_iter().find(|f| f.id == id)
                    })
                    .map(|f| f.label()),
            };
            Ok(json!({
                "world": world.title,
                "vtt": link.name(),
                "scene": if sent.created { "created" } else { "updated" },
                "scene_name": scene.name,
                "folder": folder,
                "images": sent.images,
                "images_unchanged": sent.unchanged,
                "removed": sent.removed,
                "pixels_per_cell": ppc,
                "missing_assets": missing,
            }))
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r)
        .map_or_else(fail, ok)
    }

    #[tool(description = "Delete a saved prefab (by name or key). Can't be undone.")]
    pub(super) async fn delete_prefab(
        &self,
        Parameters(p): Parameters<DeletePrefab>,
    ) -> CallToolResult {
        let ports = self.ports.clone();
        task::spawn_blocking(move || {
            let key = prefab_key(&ports, &p.prefab)?;
            ports.prefabs.remove(&key).map_err(|e| e.to_string())?;
            Ok::<_, String>(key)
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()))
        .map_or_else(fail, |key| ok(json!({ "deleted": key })))
    }

    #[tool(
        description = "Take parts out of a saved prefab: every copy of one asset, and/or its lights (like the Stamp tool's ×). Saved at once."
    )]
    pub(super) async fn edit_prefab(
        &self,
        Parameters(p): Parameters<EditPrefab>,
    ) -> CallToolResult {
        let ports = self.ports.clone();
        task::spawn_blocking(move || {
            let asset = p
                .remove_asset
                .as_deref()
                .map(|a| ContentHash::parse(a).ok_or_else(|| format!("not an asset hash: {a}")))
                .transpose()?;
            let lights = p.remove_lights.unwrap_or(false);
            if asset.is_none() && !lights {
                return Err("give remove_asset and/or remove_lights".to_string());
            }
            let key = prefab_key(&ports, &p.prefab)?;
            let mut prefab = ports.prefabs.load(&key).map_err(|e| e.to_string())?;
            if let Some(asset) = &asset {
                prefabs::remove_part(&mut prefab, Some(asset));
            }
            if lights {
                prefabs::remove_part(&mut prefab, None);
            }
            ports.prefabs.save(&prefab).map_err(|e| e.to_string())?;
            Ok(json!({
                "prefab": key,
                "objects": prefab.objects.len(),
                "lights": prefab.lights.len(),
            }))
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()))
        .map_or_else(fail, ok)
    }
}

/// The key of the prefab named (or keyed) `wanted`.
fn prefab_key(ports: &Ports, wanted: &str) -> Result<String, String> {
    let list = ports.prefabs.list().map_err(|e| e.to_string())?;
    list.iter()
        .find(|i| i.key == wanted)
        .or_else(|| {
            list.iter()
                .find(|i| i.name.eq_ignore_ascii_case(wanted.trim()))
        })
        .map(|i| i.key.clone())
        .ok_or_else(|| format!("no prefab named {wanted}"))
}

/// The scene folder at `path` ("Campaign/Act 1") in `world`, creating the
/// parts that are missing.
fn folder_at(
    link: &dyn VttLink,
    connection: &Connection,
    world: &World,
    path: &str,
) -> Result<VttFolder, LinkError> {
    let names: Vec<&str> = path
        .split('/')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .collect();
    if names.is_empty() {
        return Err(LinkError::Remote("give the folder a name".into()));
    }
    let existing = link.structure(connection, world)?.folders;
    let mut parent: Option<VttFolder> = None;
    for (depth, name) in names.iter().enumerate() {
        let wanted = &names[..=depth];
        let found = existing
            .iter()
            .find(|f| f.path.iter().map(String::as_str).eq(wanted.iter().copied()))
            .cloned();
        parent = Some(match found {
            Some(f) => f,
            None => link.create_folder(connection, world, name, parent.as_ref())?,
        });
    }
    parent.ok_or_else(|| LinkError::Remote("no folder".into()))
}
