//! The map as a whole: overview, size, grid, darkness, history and screenshots.

use super::*;

#[tool_router(router = map_router, vis = "pub(super)")]
impl MapSlothMcp {
    #[tool(
        description = "The open map: name, size in cells, grid, levels, layers, how many objects/walls/doors/lights/notes the current level has, the selection, and what undo/redo would do."
    )]
    pub(super) async fn get_map(&self) -> CallToolResult {
        let host = self.host.clone();
        let file = task::spawn_blocking(move || host.call_documents(|d| d.state())).await;
        let Ok(Ok(file)) = file else {
            return fail(HostGone.to_string());
        };
        self.on_main(move |cx| {
            let mut info = map_info(cx);
            info["file"] = json!({
                "path": file.path,
                "title": file.title,
                "unsaved_changes": file.dirty,
            });
            ok(info)
        })
        .await
    }

    #[tool(
        description = "Change the map: size in cells (keeps the top-left corner), grid kind and cell size, darkness (0 day … 1 night). One undo step."
    )]
    pub(super) async fn set_map(&self, Parameters(p): Parameters<SetMap>) -> CallToolResult {
        check!(checked(p.cell_size, |c| limits::within(
            "cell_size",
            c,
            0.001,
            10_000.0
        )));
        self.on_main(move |cx| {
            let scene = cx.editor.scene();
            let size = Point::new(
                p.width.unwrap_or(scene.size.x),
                p.height.unwrap_or(scene.size.y),
            );
            if !(1.0..=MAX_MAP_CELLS).contains(&size.x) || !(1.0..=MAX_MAP_CELLS).contains(&size.y)
            {
                return fail(format!("width and height must be 1 to {MAX_MAP_CELLS}"));
            }
            let mut grid = scene.grid.clone();
            if let Some(kind) = p.grid.as_deref() {
                grid.kind = match kind {
                    "square" => GridKind::Square,
                    "hex_row" => GridKind::HexRow,
                    "hex_column" => GridKind::HexColumn,
                    "none" => GridKind::None,
                    other => return fail(format!("unknown grid {other}")),
                };
            }
            if let Some(cell) = p.cell_size {
                if cell.is_nan() || cell <= 0.0 {
                    return fail("cell_size must be above 0");
                }
                grid.cell_size = cell;
            }
            let (size_changed, grid_changed) = (size != scene.size, grid != scene.grid);
            cx.editor.begin_transaction("change map");
            let mut result = Ok(());
            if size_changed {
                result = cx.editor.execute(&ResizeMapCommand::to(size));
            }
            if grid_changed && result.is_ok() {
                result = cx.editor.execute(&SetGridCommand { grid });
            }
            if let (Some(darkness), true) = (p.darkness, result.is_ok()) {
                result = cx.editor.execute(&SetDarknessCommand { darkness });
            }
            finish(cx, result.map(|()| map_info(cx)))
        })
        .await
    }

    #[tool(description = "Undo the last steps (the user's or yours).")]
    pub(super) async fn undo(&self, Parameters(p): Parameters<Steps>) -> CallToolResult {
        self.on_main(move |cx| {
            let mut undone = Vec::new();
            for _ in 0..p.steps.unwrap_or(1) {
                let label = cx.editor.undo_label();
                match cx.editor.undo() {
                    Ok(true) => undone.extend(label),
                    Ok(false) => break,
                    Err(e) => return fail(e.to_string()),
                }
            }
            cx.selection.retain_editable(cx.editor.scene());
            ok(json!({ "undone": undone }))
        })
        .await
    }

    #[tool(description = "Redo steps undone before.")]
    pub(super) async fn redo(&self, Parameters(p): Parameters<Steps>) -> CallToolResult {
        self.on_main(move |cx| {
            let mut redone = Vec::new();
            for _ in 0..p.steps.unwrap_or(1) {
                let label = cx.editor.redo_label();
                match cx.editor.redo() {
                    Ok(true) => redone.extend(label),
                    Ok(false) => break,
                    Err(e) => return fail(e.to_string()),
                }
            }
            ok(json!({ "redone": redone }))
        })
        .await
    }

    #[tool(
        description = "A PNG of the current level (or an area of it) as the map is baked for export: floors, terrain, objects, liquids, paths and lights' glow, with walls (red), doors (yellow), lights, notes and portals (cyan) drawn on top unless overlay is false. lighting=true shows the darkness and lights as a VTT does. Look after each building step."
    )]
    pub(super) async fn screenshot(&self, Parameters(p): Parameters<Screenshot>) -> CallToolResult {
        // Only copying the map happens on the app's thread; the bake doesn't.
        self.on_main_then(
            |cx| {
                let scene = cx.editor.scene();
                (scene.clone(), AssetFacts::of(scene, cx.assets))
            },
            move |(scene, facts), ports| {
                let whole = [0.0, 0.0, scene.size.x, scene.size.y];
                let shown = p.area.unwrap_or(whole);
                // A close-up bakes only its cells, at full detail.
                let (scene, area) = match p.area {
                    Some(area) => framed(scene, area),
                    None => (scene, whole),
                };
                let longest = area[2].max(area[3]).max(0.1);
                let ppc = f64::from(p.pixels_per_cell.unwrap_or(32))
                    .min(MAX_SIDE / longest)
                    .min(MAX_BAKE_SIDE / scene.size.x.max(scene.size.y).max(1.0))
                    .max(1.0) as u32;
                let options = BakeOptions {
                    pixels_per_cell: ppc,
                };
                let mut full = match bake(&scene, &facts, ports.images.as_ref(), options) {
                    Ok(b) => b.image,
                    Err(e) => return fail(e.to_string()),
                };
                let lit = p.lighting.unwrap_or(false);
                if lit {
                    lighting::light(&scene, &mut full, ppc);
                }
                if p.overlay.unwrap_or(true) {
                    overlay::draw(&scene, &mut full, ppc, !lit);
                }
                let image = crop(&full, area, ppc);
                match encode(&image, ImageFormat::Png) {
                    Ok(bytes) => CallToolResult::success(vec![
                        Content::image(base64(&bytes), "image/png"),
                        Content::text(format!(
                            "{}×{} px, {ppc} px per cell, top-left at cell ({}, {})",
                            image.width, image.height, shown[0], shown[1]
                        )),
                    ]),
                    Err(e) => fail(e.to_string()),
                }
            },
        )
        .await
    }
}
