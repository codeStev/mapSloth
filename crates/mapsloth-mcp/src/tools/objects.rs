//! Objects: listing, placing, transforming, recolouring, breaking, selecting, scattering and moving them.

use super::*;

#[tool_router(router = objects_router, vis = "pub(super)")]
impl MapSlothMcp {
    #[tool(
        description = "Objects on the current level, bottom to top: id, asset hash and name, centre (cells), rotation, scale, layer and whether it is a broken piece."
    )]
    pub(super) async fn list_objects(
        &self,
        Parameters(p): Parameters<ListObjects>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let scene = cx.editor.scene();
            let objects: Vec<Value> = scene
                .objects
                .iter()
                .skip(p.offset.unwrap_or(0))
                .take(p.limit.unwrap_or(200))
                .map(|o| {
                    json!({
                        "id": id_text(o.id.0),
                        "asset": o.asset.as_str(),
                        "name": asset_name(cx, &o.asset),
                        "x": o.transform.position.x,
                        "y": o.transform.position.y,
                        "rotation": o.transform.rotation,
                        "scale": [o.transform.scale.x, o.transform.scale.y],
                        "layer": scene.layer(o.layer).map(|l| l.name.clone()),
                        // A broken piece shows only part of its asset.
                        "piece": o.clip.is_some(),
                    })
                })
                .collect();
            ok(json!({ "total": scene.objects.len(), "objects": objects }))
        })
        .await
    }

    #[tool(
        description = "Place an asset centred at (x, y) on the layer for new objects. One undo step. Returns the new object's id."
    )]
    pub(super) async fn place_object(
        &self,
        Parameters(p): Parameters<PlaceObject>,
    ) -> CallToolResult {
        self.on_main(move |cx| match place_one(cx, &p) {
            Ok(placed) => ok(placed),
            Err(e) => fail(e),
        })
        .await
    }

    #[tool(
        description = "Place many assets in one call (e.g. a room's furniture), each like place_object. One undo step; if one fails, none is placed. Returns the new objects' ids in order."
    )]
    pub(super) async fn place_objects(
        &self,
        Parameters(p): Parameters<PlaceObjects>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            if p.objects.is_empty() {
                return fail("no objects given");
            }
            cx.editor.begin_transaction("place objects");
            let mut placed = Vec::with_capacity(p.objects.len());
            for (i, object) in p.objects.iter().enumerate() {
                match place_one(cx, object) {
                    Ok(one) => placed.push(one),
                    Err(e) => {
                        let _ = cx.editor.rollback_transaction();
                        return fail(format!("objects[{i}]: {e}; nothing was placed"));
                    }
                }
            }
            cx.editor.commit_transaction();
            ok(json!({ "placed": placed }))
        })
        .await
    }

    #[tool(
        description = "Move objects by (dx, dy) cells and/or set their rotation or scale. One undo step."
    )]
    pub(super) async fn transform_objects(
        &self,
        Parameters(p): Parameters<TransformObjects>,
    ) -> CallToolResult {
        check!(checked(p.dx, |d| limits::within(
            "dx",
            d,
            -2.0 * limits::MAX_COORD,
            2.0 * limits::MAX_COORD
        )));
        check!(checked(p.dy, |d| limits::within(
            "dy",
            d,
            -2.0 * limits::MAX_COORD,
            2.0 * limits::MAX_COORD
        )));
        check!(checked(p.rotation, |r| limits::within(
            "a rotation",
            r,
            -3600.0,
            3600.0
        )));
        check!(checked(p.scale, |s| limits::within(
            "a scale",
            s,
            limits::OBJECT_SCALE.0,
            limits::OBJECT_SCALE.1
        )));
        self.on_main(move |cx| {
            let scene = cx.editor.scene();
            let selection = match selection_of(scene, &p.ids) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            let transforms: Vec<(ObjectId, Transform)> = selection
                .ids()
                .iter()
                .filter_map(|id| scene.object(*id).map(|o| (*id, o.transform)))
                .map(|(id, mut t)| {
                    t.position = Point::new(
                        t.position.x + p.dx.unwrap_or(0.0),
                        t.position.y + p.dy.unwrap_or(0.0),
                    );
                    if let Some(r) = p.rotation {
                        t.rotation = r.rem_euclid(360.0);
                    }
                    if let Some(s) = p.scale {
                        t.scale = Point::new(s, s);
                    }
                    (id, t)
                })
                .collect();
            if let Some(Err(e)) = transforms
                .iter()
                .map(|(_, t)| limits::point(t.position))
                .find(Result::is_err)
            {
                return fail(e.to_string());
            }
            let n = transforms.len();
            match selection::set_transforms(cx.editor, "transform objects", transforms) {
                Ok(()) => ok(json!({ "changed": n })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Recolour colorable objects (their red mask) or tint grey textures; an empty colour restores the assets' own colours. One undo step."
    )]
    pub(super) async fn recolor_objects(
        &self,
        Parameters(p): Parameters<RecolorObjects>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let color = match parse_color(p.color.as_deref()) {
                Ok(c) => c,
                Err(e) => return fail(e),
            };
            let selection = match selection_of(cx.editor.scene(), &p.ids) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            match selection::recolor_selection(cx.editor, &selection, cx.assets, color) {
                Ok(n) => ok(json!({ "recolored": n })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Break an object into jagged pieces: around impact points (radial and ring cracks, small shards near the impact) or along a crack line. Pieces stay in place; each is a normal object (the same asset cut to a polygon) you can move, turn or delete. One undo step."
    )]
    pub(super) async fn break_object(
        &self,
        Parameters(p): Parameters<BreakObject>,
    ) -> CallToolResult {
        check!(checked(p.impacts.as_deref(), checked_points));
        check!(checked(p.line.as_deref(), checked_points));
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => ObjectId(id),
                Err(e) => return fail(e),
            };
            let cut = match (p.impacts, p.line) {
                (Some(points), None) if !points.is_empty() => {
                    breaking::Cut::Impacts(points_of(&points))
                }
                (None, Some(points)) if points.len() >= 2 => {
                    breaking::Cut::Line(points_of(&points))
                }
                _ => {
                    return fail("give either impacts (at least one point) or line (at least two)");
                }
            };
            let options = breaking::BreakOptions {
                pieces: p.pieces.unwrap_or(8).clamp(3, 40),
                roughness: p.roughness.unwrap_or(0.5).clamp(0.0, 1.0),
                seed: p.seed.unwrap_or(1),
            };
            match breaking::break_object(cx.editor, cx.ids, cx.assets, id, &cut, options) {
                Ok(pieces) if pieces.is_empty() => {
                    fail("the cut doesn't split the object (impacts or line must lie on it)")
                }
                Ok(pieces) => {
                    cx.selection.retain_editable(cx.editor.scene());
                    ok(json!({
                        "pieces": pieces.iter().map(|id| id_text(id.0)).collect::<Vec<_>>(),
                    }))
                }
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(description = "Delete objects. One undo step.")]
    pub(super) async fn delete_objects(
        &self,
        Parameters(p): Parameters<ObjectIds>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let mut selection = match selection_of(cx.editor.scene(), &p.ids) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            let n = selection.ids().len();
            match selection::delete_selection(cx.editor, &mut selection) {
                Ok(()) => {
                    cx.selection.retain_editable(cx.editor.scene());
                    ok(json!({ "deleted": n }))
                }
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Select objects in the app (shows the user what you mean; empty list: select nothing)."
    )]
    pub(super) async fn select_objects(
        &self,
        Parameters(p): Parameters<SelectObjects>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let selection = match selection_of(cx.editor.scene(), &p.ids) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            cx.selection.clear_element();
            cx.selection.set(selection.ids().iter().copied());
            ok(json!({ "selected": p.ids.len() }))
        })
        .await
    }

    #[tool(
        description = "Scatter random copies of one or more assets (random turn, size and mirroring, kept apart) with a brush along a stroke through the points, or at each point with separate=true, e.g. rocks, grass or debris. Mind the count: about density × area covered (see density); returns how many it placed. erase=true removes copies of those assets under the brush instead. One undo step."
    )]
    pub(super) async fn scatter_objects(
        &self,
        Parameters(p): Parameters<ScatterObjects>,
    ) -> CallToolResult {
        check!(checked_points(&p.points));
        self.on_main(move |cx| {
            let layer = match object_layer(cx, p.layer.as_deref()) {
                Ok(l) => l,
                Err(e) => return fail(e),
            };
            let colors = p.colors.unwrap_or_default();
            let mut mix = Vec::new();
            for (i, text) in p.assets.iter().enumerate() {
                let Some(asset) = ContentHash::parse(text) else {
                    return fail(format!("not an asset hash: {text}"));
                };
                let color = match parse_color(colors.get(i).cloned().flatten().as_deref()) {
                    Ok(c) => c.or(cx.color),
                    Err(e) => return fail(e),
                };
                let look = appearance(cx, &asset, color);
                mix.push((asset, look));
            }
            if mix.is_empty() || p.points.is_empty() {
                return fail("give at least one asset and one point");
            }
            let radius = p.radius.unwrap_or(3.0).clamp(0.25, 32.0);
            let points = points_of(&p.points);
            let dabs = |spacing: f64| {
                if p.separate.unwrap_or(false) {
                    Ok(points.clone())
                } else {
                    stroke(&points, spacing)
                }
            };
            let erase = p.erase.unwrap_or(false);
            let dabs = match dabs(if erase { radius * 0.5 } else { radius }) {
                Ok(dabs) => dabs,
                Err(e) => return fail(e),
            };
            if erase {
                let assets: Vec<ContentHash> = mix.into_iter().map(|(h, _)| h).collect();
                cx.editor.begin_transaction("remove scattered objects");
                let mut removed = 0;
                let mut result = Ok(());
                for &at in &dabs {
                    match unscatter(cx.editor, layer, &assets, at, radius) {
                        Ok(n) => removed += n,
                        Err(e) => {
                            result = Err(e);
                            break;
                        }
                    }
                }
                return finish(cx, result.map(|()| json!({ "removed": removed })));
            }
            let mut rng = Rng::new(p.seed.unwrap_or(1));
            cx.editor.begin_transaction("scatter");
            let mut placed = 0;
            let mut result = Ok(());
            for &at in &dabs {
                let brush = Scatter {
                    center: at,
                    radius,
                    density: p.density.unwrap_or(0.3).clamp(0.01, 4.0),
                    scale_jitter: p.scale_jitter.unwrap_or(0.15).clamp(0.0, 0.9),
                };
                match scatter(cx.editor, layer, cx.ids, cx.assets, &mix, brush, &mut rng) {
                    Ok(n) => placed += n,
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
            }
            finish(cx, result.map(|()| json!({ "placed": placed })))
        })
        .await
    }

    #[tool(
        description = "Move objects, floor fills and paths onto a layer, keeping their order. One undo step."
    )]
    pub(super) async fn move_to_layer(
        &self,
        Parameters(p): Parameters<MoveToLayer>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let Some(layer) = layer_named(cx.editor.scene(), &p.layer) else {
                return fail(format!("no layer named {}", p.layer));
            };
            let objects = match selection_of(cx.editor.scene(), &p.objects.unwrap_or_default()) {
                Ok(s) => s.ids().to_vec(),
                Err(e) => return fail(e),
            };
            let mut fills = Vec::new();
            for text in p.fills.iter().flatten() {
                match parse_id(text) {
                    Ok(id) => fills.push(FillId(id)),
                    Err(e) => return fail(e),
                }
            }
            let mut paths = Vec::new();
            for text in p.paths.iter().flatten() {
                match parse_id(text) {
                    Ok(id) => paths.push(PathId(id)),
                    Err(e) => return fail(e),
                }
            }
            match layers::move_to_layer(cx.editor, &objects, &fills, &paths, layer) {
                Ok(n) => ok(json!({ "moved": n })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Move objects, floor fills, paths, walls (with their doors) and lights from the current level to another one, keeping ids, positions and layers (a missing layer is added there). The current level stays. One undo step."
    )]
    pub(super) async fn move_to_level(
        &self,
        Parameters(p): Parameters<MoveToLevel>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let Some(to) = level_named(cx.editor.scene(), &p.level) else {
                return fail(format!("no level named {}", p.level));
            };
            let objects = match selection_of(cx.editor.scene(), &p.objects.unwrap_or_default()) {
                Ok(s) => s.ids().to_vec(),
                Err(e) => return fail(e),
            };
            let ids = |texts: Option<Vec<String>>| -> Result<Vec<u128>, String> {
                texts.iter().flatten().map(|t| parse_id(t)).collect()
            };
            let what = match (|| {
                Ok::<_, String>(levels::Moving {
                    objects,
                    fills: ids(p.fills)?.into_iter().map(FillId).collect(),
                    paths: ids(p.paths)?.into_iter().map(PathId).collect(),
                    walls: ids(p.walls)?.into_iter().map(WallId).collect(),
                    lights: ids(p.lights)?.into_iter().map(LightId).collect(),
                })
            })() {
                Ok(what) => what,
                Err(e) => return fail(e),
            };
            // Moved elements are on the other level now.
            cx.selection.clear();
            cx.selection.clear_element();
            match levels::move_to_level(cx.editor, cx.ids, &what, to) {
                Ok(n) => ok(json!({ "moved": n, "level": level_name(cx.editor.scene(), to) })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Move objects in the drawing order of their layer: back or forward one step (past the next object they overlap), or to the back or front of their layer. Paint sheets lying on an object move with it. One undo step."
    )]
    pub(super) async fn arrange_objects(
        &self,
        Parameters(p): Parameters<ArrangeObjects>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let how = match p.how.trim() {
                "back" | "backward" => Arrange::Backward,
                "forward" => Arrange::Forward,
                "to_back" => Arrange::ToBack,
                "to_front" => Arrange::ToFront,
                other => {
                    return fail(format!(
                        "unknown how {other:?}: use back, forward, to_back or to_front"
                    ));
                }
            };
            let selection = match selection_of(cx.editor.scene(), &p.ids) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            match arrange::arrange(cx.editor, cx.assets, selection.ids(), how) {
                Ok(moved) => ok(json!({ "moved": moved })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Copy objects, each on its own layer, right above the topmost original, moved by (dx, dy) cells (default 1, 1). One undo step. Returns the copies' ids."
    )]
    pub(super) async fn duplicate_objects(
        &self,
        Parameters(p): Parameters<DuplicateObjects>,
    ) -> CallToolResult {
        check!(checked(p.dx, |d| limits::within(
            "dx",
            d,
            -2.0 * limits::MAX_COORD,
            2.0 * limits::MAX_COORD
        )));
        check!(checked(p.dy, |d| limits::within(
            "dy",
            d,
            -2.0 * limits::MAX_COORD,
            2.0 * limits::MAX_COORD
        )));
        self.on_main(move |cx| {
            let selection = match selection_of(cx.editor.scene(), &p.ids) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            if selection.is_empty() {
                return fail("give at least one object");
            }
            let offset = Point::new(p.dx.unwrap_or(1.0), p.dy.unwrap_or(1.0));
            let scene = cx.editor.scene();
            for id in selection.ids() {
                if let Some(o) = scene.object(*id) {
                    let to = o.transform.position;
                    check!(limits::point(Point::new(to.x + offset.x, to.y + offset.y)));
                }
            }
            match selection::duplicate(cx.editor, cx.ids, selection.ids(), offset) {
                Ok(copies) => ok(json!({
                    "copies": copies.iter().map(|id| id_text(id.0)).collect::<Vec<_>>(),
                })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Select a wall, door, light, note, path, floor fill or portal in the app (shows the user what you mean, and opens its settings in the tool panel); without an id, select none of that kind."
    )]
    pub(super) async fn select_element(
        &self,
        Parameters(p): Parameters<SelectElement>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let id = match p.id.as_deref().map(parse_id).transpose() {
                Ok(id) => id,
                Err(e) => return fail(e),
            };
            let scene = cx.editor.scene();
            let found = |exists: bool| {
                if exists {
                    Ok(())
                } else {
                    Err(format!(
                        "no {} {} on the current level",
                        p.kind,
                        p.id.as_deref().unwrap_or("")
                    ))
                }
            };
            let element = match (p.kind.trim().trim_end_matches('s'), id) {
                ("wall", Some(id)) => {
                    found(scene.wall(WallId(id)).is_some()).map(|()| Element::Wall(WallId(id)))
                }
                ("door", Some(id)) => {
                    found(scene.door(DoorId(id)).is_some()).map(|()| Element::Door(DoorId(id)))
                }
                ("light", Some(id)) => {
                    found(scene.light(LightId(id)).is_some()).map(|()| Element::Light(LightId(id)))
                }
                ("note", Some(id)) => {
                    found(scene.note(NoteId(id)).is_some()).map(|()| Element::Note(NoteId(id)))
                }
                ("path", Some(id)) => {
                    found(scene.path(PathId(id)).is_some()).map(|()| Element::Path(PathId(id)))
                }
                ("fill", Some(id)) => {
                    found(scene.fill(FillId(id)).is_some()).map(|()| Element::Fill(FillId(id)))
                }
                ("portal", Some(id)) => found(scene.portal(PortalId(id)).is_some())
                    .map(|()| Element::Portal(PortalId(id))),
                (_, None) => {
                    cx.selection.clear_element();
                    return ok(json!({ "selected": Value::Null }));
                }
                (other, _) => Err(format!(
                    "unknown kind {other:?}: use wall, door, light, note, path, fill or portal"
                )),
            };
            match element {
                Ok(element) => {
                    cx.selection.select_element(element);
                    ok(json!({ "selected": p.kind, "id": p.id }))
                }
                Err(e) => fail(e),
            }
        })
        .await
    }
}

/// Places one asset as `p` describes (hanging wall-mounted ones on a wall
/// nearby); the new object's id and where it ended up.
fn place_one(cx: &mut HostContext, p: &PlaceObject) -> Result<Value, String> {
    let asset =
        ContentHash::parse(&p.asset).ok_or_else(|| format!("not an asset hash: {}", p.asset))?;
    let layer = object_layer(cx, p.layer.as_deref())?;
    let color = match p.color.as_deref() {
        Some(_) => parse_color(p.color.as_deref())?,
        None => cx.color,
    };
    let scale = limits::within(
        "a scale",
        p.scale.unwrap_or(1.0),
        limits::OBJECT_SCALE.0,
        limits::OBJECT_SCALE.1,
    )
    .map_err(|e| e.to_string())?;
    let at = limits::point(Point::new(p.x, p.y)).map_err(|e| e.to_string())?;
    limits::within("a rotation", p.rotation.unwrap_or(0.0), -3600.0, 3600.0)
        .map_err(|e| e.to_string())?;
    let size = cx.assets.base_size(&asset);
    let size = Point::new(size.x * scale, size.y * scale);
    let hung = (p.on_wall.unwrap_or(true) && cx.assets.wall_mounted(&asset))
        .then(|| hang_on_wall(cx.editor.scene(), at, size, size.y / 2.0 + WALL_REACH))
        .flatten();
    let (position, rotation) = hung.unwrap_or((at, p.rotation.unwrap_or(0.0)));
    let transform = Transform {
        position,
        // `+ 0.0` turns -0 into 0.
        rotation: rotation.rem_euclid(360.0) + 0.0,
        scale: Point::new(scale, scale),
        ..Transform::at(position)
    };
    let appearance = appearance(cx, &asset, color);
    let id = place_object(cx.editor, cx.ids, layer, asset, transform, appearance)
        .map_err(|e| e.to_string())?;
    Ok(json!({
        "id": id_text(id.0),
        "hung_on_wall": hung.is_some(),
        "x": position.x,
        "y": position.y,
        "rotation": transform.rotation,
    }))
}
