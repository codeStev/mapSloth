//! Floors, paths, terrain and liquids.

use super::*;

#[tool_router(router = ground_router, vis = "pub(super)")]
impl MapSlothMcp {
    #[tool(
        description = "Cover a polygon or rectangle with a repeating floor texture (on the floor layer, under objects). One undo step."
    )]
    pub(super) async fn add_fill(&self, Parameters(p): Parameters<AddFill>) -> CallToolResult {
        check!(checked(p.polygon.as_deref(), checked_points));
        check!(checked(p.rect, checked_rect));
        check!(checked(p.scale, |s| limits::within(
            "a texture scale",
            s,
            limits::TEXTURE_SCALE.0,
            limits::TEXTURE_SCALE.1
        )));
        self.on_main(move |cx| {
            let Some(texture) = ContentHash::parse(&p.texture) else {
                return fail(format!("not an asset hash: {}", p.texture));
            };
            let polygon = match (p.polygon, p.rect) {
                (Some(points), _) if points.len() >= 3 => points_of(&points),
                (None, Some([x, y, w, h])) if w > 0.0 && h > 0.0 => {
                    rectangle(Rect::spanning(Point::new(x, y), Point::new(x + w, y + h)))
                }
                _ => return fail("give a polygon of at least three points or a rect with a size"),
            };
            let tint = match parse_color(p.color.as_deref()) {
                Ok(c) => c,
                Err(e) => return fail(e),
            };
            let scale = p.scale.unwrap_or(1.0);
            let layer = match p.layer.as_deref() {
                Some(name) => match layer_named(cx.editor.scene(), name) {
                    Some(id) => id,
                    None => return fail(format!("no layer named {name}")),
                },
                None => match layers::fill_layer(cx.editor.scene()) {
                    Some(id) => id,
                    None => return fail("the level has no layer"),
                },
            };
            let look = FillLook {
                texture,
                scale,
                rotation: p.rotation.unwrap_or(0.0).rem_euclid(360.0),
                tint,
            };
            match fills::add_fill_on(cx.editor, cx.ids, layer, polygon, look) {
                Ok(id) => ok(json!({ "id": id_text(id.0) })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Change a floor fill: outline (polygon or rect), texture, scale, rotation, shade, tint. One undo step."
    )]
    pub(super) async fn edit_fill(&self, Parameters(p): Parameters<EditFill>) -> CallToolResult {
        check!(checked(p.polygon.as_deref(), checked_points));
        check!(checked(p.rect, checked_rect));
        check!(checked(p.scale, |s| limits::within(
            "a texture scale",
            s,
            limits::TEXTURE_SCALE.0,
            limits::TEXTURE_SCALE.1
        )));
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => FillId(id),
                Err(e) => return fail(e),
            };
            let polygon = match (&p.polygon, p.rect) {
                (Some(points), _) if points.len() >= 3 => Some(points_of(points)),
                (Some(_), _) => return fail("a fill needs at least three points"),
                (None, Some([x, y, w, h])) if w > 0.0 && h > 0.0 => Some(rectangle(
                    Rect::spanning(Point::new(x, y), Point::new(x + w, y + h)),
                )),
                (None, Some(_)) => return fail("the rect needs a size"),
                (None, None) => None,
            };
            let texture = match p.texture.as_deref().map(|t| ContentHash::parse(t).ok_or(t)) {
                None => None,
                Some(Ok(t)) => Some(t),
                Some(Err(t)) => return fail(format!("not an asset hash: {t}")),
            };
            // `Some(None)` removes the tint.
            let tint = match p.color.as_deref() {
                None => None,
                Some("none") => Some(None),
                Some(c) => match parse_color(Some(c)) {
                    Ok(c) => Some(c),
                    Err(e) => return fail(e),
                },
            };
            let result = fills::edit_fill(cx.editor, id, |f| {
                if let Some(polygon) = polygon {
                    f.polygon = polygon;
                }
                if let Some(texture) = texture {
                    f.texture = texture;
                }
                if let Some(scale) = p.scale {
                    f.scale = scale.max(0.01);
                }
                if let Some(rotation) = p.rotation {
                    f.rotation = rotation.rem_euclid(360.0);
                }
                if let Some(shade) = p.shade {
                    f.shade = shade.clamp(0.0, 1.0);
                }
                if let Some(tint) = tint {
                    f.tint = tint;
                }
            });
            match result {
                Ok(()) => ok(json!({ "changed": p.id })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(description = "Draw a road or trail through points with a path texture. One undo step.")]
    pub(super) async fn draw_path(&self, Parameters(p): Parameters<DrawPath>) -> CallToolResult {
        check!(checked_points(&p.points));
        check!(checked(p.width, |w| limits::within(
            "a path width",
            w,
            0.0,
            limits::MAX_PATH_WIDTH
        )));
        self.on_main(move |cx| {
            let Some(texture) = ContentHash::parse(&p.texture) else {
                return fail(format!("not an asset hash: {}", p.texture));
            };
            if p.points.len() < 2 {
                return fail("a path needs at least two points");
            }
            let width = p.width.unwrap_or(1.5);
            let layer = match ground_or_layer(cx.editor.scene(), p.layer.as_deref()) {
                Ok(layer) => layer,
                Err(e) => return fail(e),
            };
            let points = points_of(&p.points);
            match paths::add_path(cx.editor, cx.ids, points, width, texture, layer) {
                Ok(id) => ok(json!({ "id": id_text(id.0) })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Change a path: points, width, texture, smoothness, edge softness, loop, layer. One undo step."
    )]
    pub(super) async fn edit_path(&self, Parameters(p): Parameters<EditPath>) -> CallToolResult {
        check!(checked(p.points.as_deref(), checked_points));
        check!(checked(p.width, |w| limits::within(
            "a path width",
            w,
            0.0,
            limits::MAX_PATH_WIDTH
        )));
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => PathId(id),
                Err(e) => return fail(e),
            };
            let texture = match p.texture.as_deref().map(|t| ContentHash::parse(t).ok_or(t)) {
                None => None,
                Some(Ok(t)) => Some(t),
                Some(Err(t)) => return fail(format!("not an asset hash: {t}")),
            };
            if p.points.as_ref().is_some_and(|points| points.len() < 2) {
                return fail("a path needs at least two points");
            }
            let layer = match p.layer.as_deref() {
                None => None,
                name => match ground_or_layer(cx.editor.scene(), name) {
                    Ok(layer) => Some(layer),
                    Err(e) => return fail(e),
                },
            };
            let result = paths::edit_path(cx.editor, id, |path| {
                if let Some(layer) = layer {
                    path.layer = layer;
                }
                if let Some(points) = &p.points {
                    path.points = points_of(points);
                }
                if let Some(width) = p.width {
                    path.width = width.max(0.1);
                }
                if let Some(texture) = texture {
                    path.texture = texture;
                }
                if let Some(smooth) = p.smooth {
                    path.smooth = smooth;
                }
                if let Some(fade) = p.fade {
                    path.fade = fade.clamp(0.0, 1.0);
                }
                if let Some(closed) = p.closed {
                    path.closed = closed;
                }
            });
            match result {
                Ok(()) => ok(json!({ "changed": p.id })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Put a terrain texture into a slot of the painted terrain (slot 1 is the base covering the whole map; get_map lists the slots); one past the last adds a slot (up to 32). Instead of a texture a slot can be a plain colour (color). remove=true removes a slot instead, its paint going to the base. With layer (and optionally above: an object id): the slots of a paint sheet on that layer instead, made on first use: drawn over the layer's floors and the layers below, under all its objects, or with above right over that object and under the objects above it; transparent where unpainted; get_map lists the sheets per layer; a removed slot's paint disappears. One undo step."
    )]
    pub(super) async fn set_terrain_slot(
        &self,
        Parameters(p): Parameters<SetTerrainSlot>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            cx.editor.begin_transaction("terrain slot");
            let surface = match surface(cx, p.layer.as_deref(), p.above.as_deref()) {
                Ok(s) => s,
                Err(e) => return done(cx, Err(e)),
            };
            let count = cx
                .editor
                .scene()
                .surface(surface)
                .map_or(1, |t| t.slot_count()); // without terrain, setting a slot creates the base one
            if p.remove.unwrap_or(false) {
                if !(1..=count).contains(&p.slot) || count < 2 {
                    let e = format!("there are {count} slots; the last one stays");
                    return done(cx, Err(e));
                }
                let result = terrain::remove_slot(cx.editor, surface, p.slot - 1)
                    .map(|()| json!({ "removed": p.slot, "slots": count - 1 }))
                    .map_err(|e| e.to_string());
                return done(cx, result);
            }
            let max = (count + 1).min(MAX_SLOTS);
            if !(1..=max).contains(&p.slot) {
                return done(cx, Err(format!("slot must be 1 to {max}")));
            }
            let result = match (p.texture.as_deref(), parse_color(p.color.as_deref())) {
                (Some(text), Ok(None)) => match ContentHash::parse(text) {
                    Some(texture) => {
                        terrain::set_slot(cx.editor, surface, p.slot - 1, Some(texture))
                    }
                    None => return done(cx, Err(format!("not an asset hash: {text}"))),
                },
                (None, Ok(Some(color))) => {
                    terrain::set_slot_color(cx.editor, surface, p.slot - 1, color)
                }
                (_, Err(e)) => return done(cx, Err(e)),
                _ => {
                    let e = "give a texture or a color, or remove=true".to_string();
                    return done(cx, Err(e));
                }
            };
            let result = result.map(|()| json!({ "slot": p.slot }));
            done(cx, result.map_err(|e| e.to_string()))
        })
        .await
    }

    #[tool(
        description = "Paint a terrain slot (from 1) with a soft brush along a stroke (fill the slot first with set_terrain_slot), or erase the terrain to transparency (erase=true). With layer and/or above (an object id): paint on that paint sheet instead (over the layer's floors and the layers below, under its objects or right over the object `above`, e.g. blood on a floor, or over one table but under the chair beside it), with the sheet's own slots. One undo step."
    )]
    pub(super) async fn paint_terrain(
        &self,
        Parameters(p): Parameters<PaintTerrain>,
    ) -> CallToolResult {
        check!(checked_points(&p.points));
        self.on_main(move |cx| {
            let erase = p.erase.unwrap_or(false);
            if p.points.is_empty() {
                return fail("give at least one point");
            }
            let radius = p
                .radius
                .unwrap_or(2.0)
                .clamp(limits::BRUSH_RADIUS.0, limits::BRUSH_RADIUS.1);
            let dabs = match stroke(&points_of(&p.points), radius * 0.1) {
                Ok(dabs) => dabs,
                Err(e) => return fail(e),
            };
            cx.editor.begin_transaction("paint terrain");
            let surface = match surface(cx, p.layer.as_deref(), p.above.as_deref()) {
                Ok(s) => s,
                Err(e) => return done(cx, Err(e)),
            };
            let count = cx
                .editor
                .scene()
                .surface(surface)
                .map_or(1, |t| t.slot_count());
            if !erase && !(1..=count).contains(&p.slot) {
                return done(cx, Err(format!("slot must be 1 to {count}")));
            }
            let strength = p.strength.unwrap_or(1.0).clamp(0.05, 1.0);
            let mut result = if erase {
                Ok(())
            } else {
                terrain::ensure_terrain(cx.editor, surface)
            };
            // One stroke: each spot covered by its strongest dab, so the
            // stroke has round ends whatever the dab spacing.
            let mut brush_stroke = terrain::Stroke::new(
                surface,
                Brush {
                    center: Point::default(),
                    radius,
                    slot: p.slot.saturating_sub(1).min(count - 1),
                    strength,
                    erase,
                    spare: 0,
                    hardness: p.hardness.unwrap_or(terrain::HARDNESS).clamp(0.0, 1.0),
                },
            );
            for at in dabs {
                if result.is_err() {
                    break;
                }
                result = brush_stroke.dab(cx.editor, at);
            }
            finish(cx, result.map(|()| json!({ "painted": true })))
        })
        .await
    }

    #[tool(
        description = "Remove a paint sheet (painted with set_terrain_slot and paint_terrain with layer/above): the layer's sheet under its objects, or with above the one over that object. One undo step."
    )]
    pub(super) async fn remove_paint(
        &self,
        Parameters(p): Parameters<RemovePaint>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let scene = cx.editor.scene();
            let found =
                sheet_of(scene, p.layer.as_deref(), p.above.as_deref()).map(|(layer, above)| {
                    scene
                        .paints_on(layer)
                        .find(|s| s.above == above)
                        .map(|s| s.id)
                });
            match found {
                Ok(Some(id)) => match terrain::remove_paint(cx.editor, id) {
                    Ok(had) => ok(json!({ "removed": had })),
                    Err(e) => fail(e.to_string()),
                },
                Ok(None) => ok(json!({ "removed": false })),
                Err(e) => fail(e),
            }
        })
        .await
    }

    #[tool(
        description = "Move a paint sheet one object up (over the next object of its layer) or down (under the object it lies on), keeping its paint. One undo step."
    )]
    pub(super) async fn move_paint(&self, Parameters(p): Parameters<MovePaint>) -> CallToolResult {
        self.on_main(move |cx| {
            let up = match p.direction.trim() {
                "up" => true,
                "down" => false,
                other => return fail(format!("unknown direction {other:?}: use up or down")),
            };
            let scene = cx.editor.scene();
            let found = sheet_of(scene, p.layer.as_deref(), p.above.as_deref()).and_then(
                |(layer, above)| {
                    scene
                        .paints_on(layer)
                        .find(|s| s.above == above)
                        .map(|s| s.id)
                        .ok_or_else(|| "no such paint sheet".to_string())
                },
            );
            let id = match found {
                Ok(id) => id,
                Err(e) => return fail(e),
            };
            match terrain::move_sheet(cx.editor, id, up) {
                Ok(moved) => {
                    let above = cx.editor.scene().paint(id).and_then(|s| s.above);
                    ok(json!({ "moved": moved, "above": above.map(|a| id_text(a.0)) }))
                }
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Paint water, lava, swamp or acid with a soft brush along a stroke; erase=true removes liquid there (every kind, or only `kind` if given). One undo step."
    )]
    pub(super) async fn paint_liquid(
        &self,
        Parameters(p): Parameters<PaintLiquid>,
    ) -> CallToolResult {
        check!(checked_points(&p.points));
        self.on_main(move |cx| {
            let erase = p.erase.unwrap_or(false);
            let kind = match p.kind.as_deref() {
                // Erasing without a kind takes every liquid.
                None if erase => None,
                None | Some("water") => Some(FluidKind::Water),
                Some("lava") => Some(FluidKind::Lava),
                Some("swamp") => Some(FluidKind::Swamp),
                Some("acid") => Some(FluidKind::Acid),
                Some(other) => return fail(format!("unknown liquid {other}")),
            };
            if p.points.is_empty() {
                return fail("give at least one point");
            }
            let radius = p
                .radius
                .unwrap_or(2.0)
                .clamp(limits::BRUSH_RADIUS.0, limits::BRUSH_RADIUS.1);
            let spacing = (radius * 0.25).max(0.1);
            let dabs = match stroke(&points_of(&p.points), spacing) {
                Ok(dabs) => dabs,
                Err(e) => return fail(e),
            };
            let layer = match ground_or_layer(cx.editor.scene(), p.layer.as_deref()) {
                Ok(layer) => layer,
                Err(e) => return fail(e),
            };
            cx.editor.begin_transaction(if erase {
                "erase liquid"
            } else {
                "paint liquid"
            });
            let mut result = Ok(());
            match kind {
                Some(kind) => {
                    let mut field = FluidField::of_kind(cx.editor.scene(), &kind, layer);
                    for &at in &dabs {
                        let brush = LiquidBrush {
                            center: at,
                            radius,
                            kind: kind.clone(),
                            layer,
                            erase,
                        };
                        result = fluids::paint(cx.editor, cx.ids, &mut field, &brush);
                        if result.is_err() {
                            break;
                        }
                    }
                }
                None => {
                    let mut eraser = LiquidEraser::of(cx.editor.scene(), layer);
                    for &at in &dabs {
                        result = fluids::erase(cx.editor, cx.ids, &mut eraser, at, radius);
                        if result.is_err() {
                            break;
                        }
                    }
                }
            }
            finish(
                cx,
                result.map(|()| json!({ "painted": !erase, "erased": erase })),
            )
        })
        .await
    }
}

/// The layer named `name` for a path or liquid; "ground" or none: the
/// ground (`None`), unless a layer is called that.
fn ground_or_layer(scene: &Scene, name: Option<&str>) -> Result<Option<LayerId>, String> {
    let Some(name) = name else {
        return Ok(None);
    };
    match layer_named(scene, name) {
        Some(id) => Ok(Some(id)),
        None if name.trim().eq_ignore_ascii_case("ground") => Ok(None),
        None => Err(format!("no layer named {name}")),
    }
}

/// Ends the open transaction: kept on success, undone on failure.
fn done(cx: &mut HostContext, result: Result<Value, String>) -> CallToolResult {
    match result {
        Ok(value) => {
            cx.editor.commit_transaction();
            ok(value)
        }
        Err(e) => {
            let _ = cx.editor.rollback_transaction();
            fail(e)
        }
    }
}

/// The layer and object a paint sheet is named by: `layer` by name and/or
/// `above` (an object id; alone, its layer).
fn sheet_of(
    scene: &Scene,
    layer: Option<&str>,
    above: Option<&str>,
) -> Result<(LayerId, Option<ObjectId>), String> {
    let object = above
        .map(|a| {
            let id = ObjectId(parse_id(a)?);
            scene
                .object(id)
                .map(|o| (o.id, o.layer))
                .ok_or_else(|| format!("no object {a} on this level"))
        })
        .transpose()?;
    let layer = match layer {
        Some(name) => layer_named(scene, name)
            .ok_or_else(|| format!("no layer named {name:?} on this level"))?,
        None => object
            .map(|(_, l)| l)
            .ok_or_else(|| "give a layer or an object".to_string())?,
    };
    if let Some((_, l)) = object
        && l != layer
    {
        return Err("that object is on another layer".into());
    }
    Ok((layer, object.map(|(id, _)| id)))
}

/// The splat map a terrain tool works on: the ground, or the paint sheet
/// named by `layer` and `above` (made if needed, inside the caller's
/// transaction).
fn surface(
    cx: &mut HostContext,
    layer: Option<&str>,
    above: Option<&str>,
) -> Result<Surface, String> {
    if layer.is_none() && above.is_none() {
        return Ok(Surface::Ground);
    }
    let (layer, above) = sheet_of(cx.editor.scene(), layer, above)?;
    terrain::sheet(cx.editor, cx.ids, layer, above)
        .map(Surface::Paint)
        .map_err(|e| e.to_string())
}
