//! The map's layout: levels and layers.

use super::*;

#[tool_router(router = layout_router, vis = "pub(super)")]
impl MapSlothMcp {
    #[tool(
        description = "Add a level above the current one (e.g. an upper floor), or below it with below=true (a cellar), as high as the current one, and switch to it unless switch_to is false. Walls, lights and objects you add go on the current level. One undo step."
    )]
    pub(super) async fn add_level(&self, Parameters(p): Parameters<AddLevel>) -> CallToolResult {
        self.on_main(move |cx| {
            let here = cx.editor.scene().level.id;
            cx.editor.begin_transaction("add level");
            // Adding a level switches to it.
            let add = if p.below.unwrap_or(false) {
                levels::add_level_below
            } else {
                levels::add_level
            };
            let result = add(cx.editor, cx.ids, p.name.trim()).and_then(|id| {
                if !p.switch_to.unwrap_or(true) {
                    levels::switch_level(cx.editor, here)?;
                }
                Ok(id)
            });
            finish(cx, result.map(|id| json!({ "id": id_text(id.0) })))
        })
        .await
    }

    #[tool(
        description = "Switch to another level by name; listing and editing tools work on the current level. Like in the app, a switch is an undo step."
    )]
    pub(super) async fn switch_level(
        &self,
        Parameters(p): Parameters<SwitchLevel>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let Some(id) = level_named(cx.editor.scene(), &p.name) else {
                return fail(format!("no level named {}", p.name));
            };
            cx.selection.clear();
            cx.selection.clear_element();
            match levels::switch_level(cx.editor, id) {
                Ok(()) => ok(json!({ "current_level": level_name(cx.editor.scene(), id) })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Rename a level, set its elevation and height (grid unit, e.g. ft; get_map lists them), remove its painted terrain so it is transparent where nothing else is drawn (upper levels: the ones below show through in VTTs), remove all its liquid, or remove the level (with what is only on it; the last level stays). One undo step."
    )]
    pub(super) async fn edit_level(&self, Parameters(p): Parameters<EditLevel>) -> CallToolResult {
        check!(checked(p.elevation, |e| limits::within(
            "a floor height",
            e,
            -limits::MAX_COORD,
            limits::MAX_COORD
        )));
        check!(checked(p.height, |h| limits::within(
            "a level height",
            h,
            0.01,
            limits::MAX_COORD
        )));
        self.on_main(move |cx| {
            let Some(id) = level_named(cx.editor.scene(), &p.name) else {
                return fail(format!("no level named {}", p.name));
            };
            if p.remove.unwrap_or(false) {
                cx.selection.clear();
                cx.selection.clear_element();
                return match levels::remove_level(cx.editor, id) {
                    Ok(()) => ok(json!({ "removed": p.name })),
                    Err(e) => fail(e.to_string()),
                };
            }
            let new_name = p
                .new_name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty());
            if new_name.is_none()
                && p.elevation.is_none()
                && p.height.is_none()
                && !p.remove_terrain.unwrap_or(false)
                && !p.remove_liquids.unwrap_or(false)
            {
                return fail(
                    "give new_name, elevation, height, remove_terrain, remove_liquids or remove",
                );
            }
            cx.editor.begin_transaction("edit level");
            let result = (|| {
                let mut out = Map::new();
                if p.elevation.is_some() || p.height.is_some() {
                    let info = cx
                        .editor
                        .scene()
                        .levels()
                        .into_iter()
                        .find(|l| l.id == id)
                        .cloned()
                        .ok_or(CommandError::UnknownLevel(id))?;
                    let elevation = p.elevation.unwrap_or(info.elevation);
                    let height = p.height.unwrap_or(info.height);
                    levels::set_level_heights(cx.editor, id, elevation, height)?;
                    out.insert("elevation".into(), json!(elevation));
                    out.insert("height".into(), json!(height));
                }
                if p.remove_terrain.unwrap_or(false) {
                    let had = levels::remove_terrain(cx.editor, id)?;
                    out.insert("terrain_removed".into(), json!(had));
                }
                if p.remove_liquids.unwrap_or(false) {
                    let had = levels::remove_liquids(cx.editor, id)?;
                    out.insert("liquids_removed".into(), json!(had));
                }
                if let Some(name) = new_name {
                    levels::rename_level(cx.editor, id, name)?;
                    out.insert("renamed".into(), json!(name));
                }
                Ok(Value::Object(out))
            })();
            finish(cx, result)
        })
        .await
    }

    #[tool(
        description = "Add a layer (layers are drawn bottom to top; any layer holds objects and floor fills). One undo step."
    )]
    pub(super) async fn add_layer(&self, Parameters(p): Parameters<AddLayer>) -> CallToolResult {
        self.on_main(move |cx| {
            let kind = match layer_kind(p.kind.as_deref().unwrap_or("objects")) {
                Ok(k) => k,
                Err(e) => return fail(e),
            };
            let above = match p.above.as_deref() {
                Some(name) => match layer_named(cx.editor.scene(), name) {
                    Some(id) => Some(id),
                    None => return fail(format!("no layer named {name}")),
                },
                None => None,
            };
            cx.editor.begin_transaction("add layer");
            let result =
                layers::add_layer(cx.editor, cx.ids, p.name.trim(), kind, above).and_then(|id| {
                    match p.tiles {
                        Some(tiles) => layers::edit_layer(cx.editor, id, |l| l.tiles = tiles),
                        None => Ok(()),
                    }
                });
            let names = layer_names(cx.editor.scene());
            finish(cx, result.map(|()| json!({ "layers": names })))
        })
        .await
    }

    #[tool(
        description = "Change a layer: rename it, set its role, show or hide it, lock it (nothing on it can change), set its opacity, whether its objects go to Foundry as tiles, move it up or down, or remove it (its content moves to the layer below). One undo step."
    )]
    pub(super) async fn edit_layer(&self, Parameters(p): Parameters<EditLayer>) -> CallToolResult {
        check!(checked(p.opacity, |o| limits::within(
            "opacity", o, 0.0, 1.0
        )));
        self.on_main(move |cx| {
            let Some(id) = layer_named(cx.editor.scene(), &p.name) else {
                return fail(format!("no layer named {}", p.name));
            };
            if p.remove == Some(true) {
                return match layers::remove_layer(cx.editor, id) {
                    Ok(_) => ok(json!({ "layers": layer_names(cx.editor.scene()) })),
                    Err(e) => fail(e.to_string()),
                };
            }
            let kind = match p.kind.as_deref().map(layer_kind).transpose() {
                Ok(k) => k,
                Err(e) => return fail(e),
            };
            cx.editor.begin_transaction("edit layer");
            let mut result = layers::edit_layer(cx.editor, id, |l| {
                if let Some(name) = p
                    .new_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                {
                    l.name = name.to_string();
                }
                if let Some(kind) = kind {
                    l.kind = kind;
                }
                if let Some(visible) = p.visible {
                    l.visible = visible;
                }
                if let Some(locked) = p.locked {
                    l.locked = locked;
                }
                if let Some(opacity) = p.opacity {
                    l.opacity = opacity;
                }
                if let Some(tiles) = p.tiles {
                    l.tiles = tiles;
                }
            });
            if let (Some(steps), true) = (p.move_by, result.is_ok()) {
                result = layers::move_layer(cx.editor, id, steps).map(|_| ());
            }
            let names = layer_names(cx.editor.scene());
            finish(cx, result.map(|()| json!({ "layers": names })))
        })
        .await
    }

    #[tool(
        description = "Show or hide a layer (e.g. hide \"Overhead\" to see under roofs). One undo step."
    )]
    pub(super) async fn set_layer(&self, Parameters(p): Parameters<SetLayer>) -> CallToolResult {
        self.on_main(move |cx| {
            let Some(mut layer) = cx
                .editor
                .scene()
                .layers
                .iter()
                .find(|l| l.name.eq_ignore_ascii_case(p.name.trim()))
                .cloned()
            else {
                return fail(format!("no layer named {}", p.name));
            };
            layer.visible = p.visible;
            match cx.editor.execute(&SetLayerCommand { layer }) {
                Ok(()) => ok(json!({ "visible": p.visible })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }
}
