//! Walls, doors, lights, notes and portals.

use super::*;

/// A kind of element as the lists name it: `portal` is taken for `portals`.
fn plural(kind: &str) -> String {
    format!("{}s", kind.trim().trim_end_matches('s'))
}

#[tool_router(router = elements_router, vis = "pub(super)")]
impl MapSlothMcp {
    #[tool(
        description = "Walls, doors, lights, notes, floor fills, paths or portals of the current level with their ids and positions (cells)."
    )]
    pub(super) async fn list_elements(
        &self,
        Parameters(p): Parameters<ListElements>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let scene = cx.editor.scene();
            let items: Vec<Value> = match plural(&p.kind).as_str() {
                "walls" => scene
                    .level_walls()
                    .map(|w| {
                        json!({
                            "id": id_text(w.id.0),
                            "points": w.points.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
                            "blocks": blocking_name(w.blocks),
                            "texture": w.style.as_ref().map(ContentHash::as_str),
                            "thickness": walls::drawn_thickness(cx.assets, w),
                            "shadow": w.shadow,
                            "one_way": w.one_way.map(|s| match s {
                                OneWay::Left => "left",
                                OneWay::Right => "right",
                            }),
                            "proximity": w.proximity.map(|q| json!({
                                "mode": match q.mode {
                                    ProximityMode::Near => "near",
                                    ProximityMode::Far => "far",
                                },
                                "distance": q.distance,
                            })),
                        })
                    })
                    .collect(),
                "doors" => scene
                    .level_doors()
                    .map(|d| {
                        let ends = scene.wall(d.wall).and_then(|w| d.endpoints(w));
                        json!({
                            "id": id_text(d.id.0),
                            "kind": format!("{:?}", d.kind).to_lowercase(),
                            "state": format!("{:?}", d.state).to_lowercase(),
                            "ends": ends.map(|(a, b)| [[a.x, a.y], [b.x, b.y]]),
                            "sound": d.sound.map(DoorSound::key),
                        })
                    })
                    .collect(),
                "lights" => scene
                    .level_lights()
                    .map(|l| {
                        json!({
                            "id": id_text(l.id.0),
                            "x": l.position.x,
                            "y": l.position.y,
                            "bright": l.bright,
                            "dim": l.dim,
                            "color": l.color.to_hex(),
                            "on": l.on,
                            "angle": l.angle,
                            "rotation": l.rotation,
                            "animation": l.animation.map(|a| json!({
                                "type": a.kind.key(), "speed": a.speed, "intensity": a.intensity
                            })),
                        })
                    })
                    .collect(),
                "notes" => scene
                    .level_notes()
                    .map(|n| {
                        json!({
                            "id": id_text(n.id.0),
                            "key": n.key,
                            "title": n.title,
                            "x": n.position.x,
                            "y": n.position.y,
                        })
                    })
                    .collect(),
                "fills" => scene
                    .fills
                    .iter()
                    .map(|f| {
                        json!({
                            "id": id_text(f.id.0),
                            "texture": f.texture.as_str(),
                            "rotation": f.rotation,
                            "shade": f.shade,
                            "polygon": f.polygon.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
                        })
                    })
                    .collect(),
                "paths" => scene
                    .paths
                    .iter()
                    .map(|path| {
                        json!({
                            "id": id_text(path.id.0),
                            "texture": path.texture.as_str(),
                            "points": path.points.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
                            "width": path.width,
                            "layer": path.layer.and_then(|id| scene.layer(id)).map_or("ground", |l| &l.name),
                        })
                    })
                    .collect(),
                "portals" => scene
                    .level_portals()
                    .map(|portal| {
                        let target = match &portal.target {
                            Target::None => Value::Null,
                            Target::Here(a) => json!({
                                "area": rect_json(a.rect),
                                "level": a.level.and_then(|l| level_name(scene, l)),
                            }),
                            Target::Elsewhere { label, file, .. } => json!({
                                "map": file,
                                "portal": label,
                            }),
                        };
                        json!({
                            "id": id_text(portal.id.0),
                            "label": portal.label,
                            "entrance": rect_json(portal.anchor.rect),
                            "target": target,
                            "trigger": format!("{:?}", portal.trigger).to_lowercase(),
                        })
                    })
                    .collect(),
                other => {
                    return fail(format!(
                        "unknown kind {other}: use walls, doors, lights, notes, fills, paths or portals"
                    ));
                }
            };
            ok(json!(items))
        })
        .await
    }

    #[tool(
        description = "Draw a wall through points (cells); points on existing walls join them. closed=true makes a room. With a wall texture (category \"walls\") it is also drawn on the map, as thick as the texture is high or `thickness` cells, else it only blocks. One undo step."
    )]
    pub(super) async fn draw_wall(&self, Parameters(p): Parameters<DrawWall>) -> CallToolResult {
        check!(checked_points(&p.points));
        check!(checked(p.thickness, |t| limits::within(
            "a wall thickness",
            t,
            0.0,
            limits::MAX_WALL_THICKNESS
        )));
        self.on_main(move |cx| {
            if p.points.len() < 2 {
                return fail("a wall needs at least two points");
            }
            let blocks = match parse_blocking(p.blocks.as_deref().unwrap_or("wall")) {
                Ok(b) => b,
                Err(e) => return fail(e),
            };
            let scene = cx.editor.scene();
            let mut snaps: Vec<WallSnap> = p
                .points
                .iter()
                .map(|&[x, y]| {
                    walls::snap_wall_point(scene, Point::new(x, y), 0.05, SnapMode::Off, &[])
                })
                .collect();
            if p.closed.unwrap_or(false)
                && let Some(first) = snaps.first().copied()
            {
                snaps.push(WallSnap::Vertex(first.point()));
            }
            let style = match optional_hash(p.texture.as_deref()) {
                Ok(h) => h,
                Err(e) => return fail(e),
            };
            let look = WallLook {
                style,
                thickness: p.thickness,
                shadow: p.shadow.unwrap_or(false),
            };
            match walls::add_styled_wall(cx.editor, cx.ids, &snaps, blocks, look) {
                Ok(id) => ok(json!({ "id": id_text(id.0) })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Change a wall: new corner points (its doors move along), what it blocks, its texture and/or its thickness (cells; 0 = the texture's). One undo step."
    )]
    pub(super) async fn edit_wall(&self, Parameters(p): Parameters<EditWall>) -> CallToolResult {
        check!(checked(p.points.as_deref(), checked_points));
        check!(checked(p.thickness, |t| limits::within(
            "a wall thickness",
            t,
            0.0,
            limits::MAX_WALL_THICKNESS
        )));
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => WallId(id),
                Err(e) => return fail(e),
            };
            let blocks = match p.blocks.as_deref().map(parse_blocking).transpose() {
                Ok(b) => b,
                Err(e) => return fail(e),
            };
            if p.points.as_ref().is_some_and(|points| points.len() < 2) {
                return fail("a wall needs at least two points");
            }
            let style = match p.texture.as_deref() {
                None => None,
                Some("none") => Some(None),
                Some(t) => match ContentHash::parse(t) {
                    Some(h) => Some(Some(h)),
                    None => return fail(format!("not an asset hash: {t}")),
                },
            };
            cx.editor.begin_transaction("edit wall");
            let mut result = Ok(());
            if let Some(points) = &p.points {
                result = walls::reshape_wall(cx.editor, id, points_of(points));
            }
            if let (Some(blocks), true) = (blocks, result.is_ok()) {
                result = walls::set_blocking(cx.editor, id, blocks);
            }
            if let (Some(style), true) = (style, result.is_ok()) {
                result = walls::set_style(cx.editor, id, style);
            }
            if let (Some(t), true) = (p.thickness, result.is_ok()) {
                // 0 (or less): back to the texture's thickness.
                result = walls::set_thickness(cx.editor, id, Some(t).filter(|t| *t > 0.0));
            }
            if let (Some(on), true) = (p.shadow, result.is_ok()) {
                result = walls::set_shadow(cx.editor, id, on);
            }
            let changes_senses =
                p.one_way.is_some() || p.proximity.is_some() || p.proximity_distance.is_some();
            if let (true, true, Some(wall)) = (
                changes_senses,
                result.is_ok(),
                cx.editor.scene().wall(id).cloned(),
            ) {
                let one_way = match p.one_way.as_deref() {
                    None => None,
                    Some("both") => Some(None),
                    Some("left") => Some(Some(OneWay::Left)),
                    Some("right") => Some(Some(OneWay::Right)),
                    Some(other) => {
                        let _ = cx.editor.rollback_transaction();
                        return fail(format!("one_way is left, right or both, not {other}"));
                    }
                };
                let distance = p
                    .proximity_distance
                    .or(wall.proximity.map(|q| q.distance))
                    .unwrap_or(2.0);
                let changes_proximity = p.proximity.is_some() || p.proximity_distance.is_some();
                let mode = match p.proximity.as_deref() {
                    None => wall.proximity.map(|q| q.mode),
                    Some("none") => None,
                    Some("near") => Some(ProximityMode::Near),
                    Some("far") => Some(ProximityMode::Far),
                    Some(other) => {
                        let _ = cx.editor.rollback_transaction();
                        return fail(format!("proximity is near, far or none, not {other}"));
                    }
                };
                let proximity = mode.map(|mode| Proximity { mode, distance });
                // Only what was given is set, replacing a setting from the
                // file MapSloth doesn't know (ADR-0089).
                result = walls::set_senses(cx.editor, id, |w| {
                    if let Some(side) = one_way {
                        w.set_one_way(side);
                    }
                    if changes_proximity {
                        w.set_proximity(proximity);
                    }
                });
            }
            finish(cx, result.map(|()| json!({ "changed": p.id })))
        })
        .await
    }

    #[tool(
        description = "Put a door (or window, secret door, portcullis, gate) into the wall at (x, y). One undo step."
    )]
    pub(super) async fn add_door(&self, Parameters(p): Parameters<AddDoor>) -> CallToolResult {
        check!(checked_xy(p.x, p.y));
        check!(checked(p.width, |w| limits::within(
            "a door width",
            w,
            0.0,
            limits::MAX_DOOR_WIDTH
        )));
        self.on_main(move |cx| {
            let kind = match door_kind(p.kind.as_deref()) {
                Ok(k) => k,
                Err(e) => return fail(e),
            };
            let width = p.width.unwrap_or(doors::DOOR_WIDTH);
            let sound = match door_sound(p.sound.as_deref().unwrap_or_default()) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            match doors::place_door(
                cx.editor,
                cx.ids,
                Point::new(p.x, p.y),
                0.5,
                width,
                kind,
                doors::DoorLook {
                    sound,
                    ..doors::DoorLook::default()
                },
            ) {
                Ok(Some(id)) => ok(json!({ "id": id_text(id.0) })),
                Ok(None) => fail("no wall within half a cell of that point"),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(description = "Change a door's kind, width or sound, or open/close it. One undo step.")]
    pub(super) async fn edit_door(&self, Parameters(p): Parameters<EditDoor>) -> CallToolResult {
        check!(checked(p.width, |w| limits::within(
            "a door width",
            w,
            0.0,
            limits::MAX_DOOR_WIDTH
        )));
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => DoorId(id),
                Err(e) => return fail(e),
            };
            let kind = match p.kind.as_deref().map(|k| door_kind(Some(k))).transpose() {
                Ok(k) => k,
                Err(e) => return fail(e),
            };
            let sound = match p.sound.as_deref().map(door_sound).transpose() {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            cx.editor.begin_transaction("edit door");
            let mut result = doors::edit_door(cx.editor, id, |d| {
                if let Some(k) = kind {
                    d.kind = k;
                }
                if let Some(sound) = sound {
                    d.set_sound(sound);
                }
                if let Some(open) = p.open {
                    d.state = if open {
                        DoorState::Open
                    } else {
                        DoorState::Closed
                    };
                }
                match p.broken {
                    Some(true) => d.state = DoorState::Broken,
                    Some(false) if d.state == DoorState::Broken => d.state = DoorState::Closed,
                    _ => {}
                }
            });
            if let (Some(width), true) = (p.width, result.is_ok()) {
                result = doors::resize_door(cx.editor, id, width);
            }
            finish(cx, result.map(|()| json!({ "changed": p.id })))
        })
        .await
    }

    #[tool(
        description = "Add a light at (x, y) with bright and dim radii in cells, all around or as a beam (angle, rotation). One undo step."
    )]
    pub(super) async fn add_light(&self, Parameters(p): Parameters<AddLight>) -> CallToolResult {
        check!(checked_xy(p.x, p.y));
        check!(checked(p.bright, limits::light_radius));
        check!(checked(p.dim, limits::light_radius));
        check!(checked(p.angle, limits::light_beam));
        self.on_main(move |cx| {
            let color = match parse_color(p.color.as_deref()) {
                Ok(c) => c,
                Err(e) => return fail(e),
            };
            let at = Point::new(p.x, p.y);
            let animation = match light_animation(
                None,
                p.animation.as_deref(),
                p.animation_speed,
                p.animation_intensity,
            ) {
                Ok(a) => a,
                Err(e) => return fail(e),
            };
            cx.editor.begin_transaction("add light");
            let result = lights::place_light(cx.editor, cx.ids, at, color).and_then(|id| {
                let (bright, dim) = (p.bright, p.dim);
                lights::edit_light(cx.editor, id, |l| {
                    if let Some(d) = dim {
                        l.dim = d.max(0.0);
                    }
                    if let Some(b) = bright {
                        l.bright = b.max(0.0);
                    }
                    l.bright = l.bright.min(l.dim);
                    l.angle = p.angle.unwrap_or(l.angle);
                    l.rotation = p.rotation.unwrap_or(l.rotation);
                    l.animation = animation;
                })
                .map(|()| id)
            });
            match result {
                Ok(id) => {
                    cx.editor.commit_transaction();
                    ok(json!({ "id": id_text(id.0) }))
                }
                Err(e) => {
                    let _ = cx.editor.rollback_transaction();
                    fail(e.to_string())
                }
            }
        })
        .await
    }

    #[tool(
        description = "Change a light: position, bright/dim radius (cells), colour, on/off, beam (angle, rotation), animation. One undo step."
    )]
    pub(super) async fn edit_light(&self, Parameters(p): Parameters<EditLight>) -> CallToolResult {
        check!(checked(p.position, |[x, y]| checked_xy(x, y)));
        check!(checked(p.bright, limits::light_radius));
        check!(checked(p.dim, limits::light_radius));
        check!(checked(p.angle, limits::light_beam));
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => LightId(id),
                Err(e) => return fail(e),
            };
            let color = match parse_color(p.color.as_deref()) {
                Ok(c) => c,
                Err(e) => return fail(e),
            };
            let animation = match cx.editor.scene().light(id).map(|l| {
                light_animation(
                    l.animation,
                    p.animation.as_deref(),
                    p.animation_speed,
                    p.animation_intensity,
                )
            }) {
                Some(Ok(a)) => a,
                Some(Err(e)) => return fail(e),
                None => return fail(format!("no light {}", p.id)),
            };
            let sets_animation = p.animation.is_some()
                || p.animation_speed.is_some()
                || p.animation_intensity.is_some();
            let result = lights::edit_light(cx.editor, id, |l| {
                // Given: replaces one from the file MapSloth doesn't know
                // (ADR-0089).
                if sets_animation {
                    l.set_animation(animation);
                }
                if let Some([x, y]) = p.position {
                    l.position = Point::new(x, y);
                }
                if let Some(d) = p.dim {
                    l.dim = d.max(0.0);
                }
                if let Some(b) = p.bright {
                    l.bright = b.max(0.0);
                }
                l.bright = l.bright.min(l.dim);
                if let Some(c) = color {
                    l.color = c;
                }
                if let Some(on) = p.on {
                    l.on = on;
                }
                l.angle = p.angle.unwrap_or(l.angle);
                l.rotation = p.rotation.unwrap_or(l.rotation);
            });
            match result {
                Ok(()) => ok(json!({ "changed": p.id })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Add a keyed note (numbered marker) with title, read-aloud text and GM notes. One undo step."
    )]
    pub(super) async fn add_note(&self, Parameters(p): Parameters<AddNote>) -> CallToolResult {
        check!(checked_xy(p.x, p.y));
        self.on_main(move |cx| {
            cx.editor.begin_transaction("add note");
            let result =
                notes::place_note(cx.editor, cx.ids, Point::new(p.x, p.y)).and_then(|id| {
                    notes::edit_note(cx.editor, id, |n| {
                        set_note_texts(n, p.key, p.title, p.read_aloud, p.gm_notes);
                    })
                    .map(|()| id)
                });
            finish(cx, result.map(|id| json!({ "id": id_text(id.0) })))
        })
        .await
    }

    #[tool(description = "Change a note's key, title, texts or position. One undo step.")]
    pub(super) async fn edit_note(&self, Parameters(p): Parameters<EditNote>) -> CallToolResult {
        check!(checked(p.position, |[x, y]| checked_xy(x, y)));
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => NoteId(id),
                Err(e) => return fail(e),
            };
            let result = notes::edit_note(cx.editor, id, |n| {
                set_note_texts(n, p.key, p.title, p.read_aloud, p.gm_notes);
                if let Some([x, y]) = p.position {
                    n.position = Point::new(x, y);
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
        description = "Add a portal: an entrance area on the current level leading to a target area on this level or (stairs) on target_level. One undo step."
    )]
    pub(super) async fn add_portal(&self, Parameters(p): Parameters<AddPortal>) -> CallToolResult {
        check!(checked_rect(p.entrance));
        check!(checked(p.target, checked_rect));
        self.on_main(move |cx| {
            let trigger = match parse_trigger(p.trigger.as_deref().unwrap_or("enter")) {
                Ok(t) => t,
                Err(e) => return fail(e),
            };
            let rect =
                |[x, y, w, h]: [f64; 4]| Rect::spanning(Point::new(x, y), Point::new(x + w, y + h));
            let here = cx.editor.scene().level.id;
            let there = match p.target_level.as_deref() {
                None => here,
                Some(name) => match level_named(cx.editor.scene(), name) {
                    Some(id) => id,
                    None => return fail(format!("no level named {name}")),
                },
            };
            cx.editor.begin_transaction("add portal");
            // The target lies on the level that is current when it's added.
            let result = levels::switch_level(cx.editor, there)
                .and_then(|()| {
                    portals::add_portal(
                        cx.editor,
                        cx.ids,
                        rect(p.entrance),
                        here,
                        p.target.map(rect),
                    )
                })
                .and_then(|id| {
                    levels::switch_level(cx.editor, here)?;
                    portals::edit_portal(cx.editor, id, |portal| {
                        portal.trigger = trigger;
                        if let Some(label) = p.label {
                            portal.label = label;
                        }
                    })?;
                    Ok(id)
                });
            finish(cx, result.map(|id| json!({ "id": id_text(id.0) })))
        })
        .await
    }

    #[tool(
        description = "Change a portal: name, trigger, entrance or target area, unlink it, one-way or both ways, on or off. One undo step."
    )]
    pub(super) async fn edit_portal(
        &self,
        Parameters(p): Parameters<EditPortal>,
    ) -> CallToolResult {
        check!(checked(p.entrance, checked_rect));
        check!(checked(p.target, checked_rect));
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => PortalId(id),
                Err(e) => return fail(e),
            };
            let trigger = match p.trigger.as_deref().map(parse_trigger).transpose() {
                Ok(t) => t,
                Err(e) => return fail(e),
            };
            let rect =
                |[x, y, w, h]: [f64; 4]| Rect::spanning(Point::new(x, y), Point::new(x + w, y + h));
            let here = cx.editor.scene().level.id;
            let ids = &mut *cx.ids;
            let result = portals::edit_portal(cx.editor, id, |portal| {
                if let Some(label) = p.label {
                    portal.label = label;
                }
                if let Some(trigger) = trigger {
                    portal.trigger = trigger;
                }
                if let Some(entrance) = p.entrance {
                    portal.anchor.rect = rect(entrance);
                }
                if p.unlink == Some(true) {
                    portal.target = Target::None;
                } else if let Some(target) = p.target {
                    match &mut portal.target {
                        Target::Here(anchor) => anchor.rect = rect(target),
                        _ => {
                            let on_other_level = !portal.levels.contains(&here);
                            portal.target = Target::Here(Anchor {
                                id: AnchorId(ids.next_id()),
                                rect: rect(target),
                                facing: 0.0,
                                level: on_other_level.then_some(here),
                                art: None,
                            });
                        }
                    }
                }
                if let Some(both) = p.bidirectional {
                    portal.bidirectional = both;
                }
                if let Some(active) = p.active {
                    portal.active = active;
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
        description = "Delete walls, doors, lights, notes, paths, fills or portals by id. One undo step."
    )]
    pub(super) async fn delete_elements(
        &self,
        Parameters(p): Parameters<DeleteElements>,
    ) -> CallToolResult {
        const KINDS: [&str; 7] = [
            "walls", "doors", "lights", "notes", "paths", "fills", "portals",
        ];
        let kind = plural(&p.kind);
        if !KINDS.contains(&kind.as_str()) {
            return fail(format!("unknown kind {}: use {}", p.kind, KINDS.join(", ")));
        }
        self.on_main(move |cx| {
            let mut ids = Vec::new();
            for text in &p.ids {
                match parse_id(text) {
                    Ok(id) => ids.push(id),
                    Err(e) => return fail(e),
                }
            }
            cx.editor.begin_transaction("delete elements");
            let mut result = Ok(());
            for id in ids {
                result = match kind.as_str() {
                    "walls" => walls::remove_wall(cx.editor, WallId(id)),
                    "doors" => doors::remove_door(cx.editor, DoorId(id)),
                    "lights" => lights::remove_light(cx.editor, LightId(id)),
                    "notes" => notes::remove_note(cx.editor, NoteId(id)),
                    "paths" => paths::remove_path(cx.editor, PathId(id)),
                    "fills" => fills::remove_fill(cx.editor, FillId(id)),
                    "portals" => portals::remove_portal(cx.editor, PortalId(id)),
                    _ => unreachable!("checked above"),
                };
                if result.is_err() {
                    break;
                }
            }
            cx.selection.clear_element();
            finish(cx, result.map(|()| json!({ "deleted": p.ids.len() })))
        })
        .await
    }

    #[tool(
        description = "Check the current level's walls like the app's Wall check: walls lying on top of other walls (redundant pieces, drawn and exported twice) and doors narrower than a cell (a medium token doesn't fit). fix=true cuts the redundant pieces first (one undo step; overlaps where both walls have a door are left alone)."
    )]
    pub(super) async fn check_walls(
        &self,
        Parameters(p): Parameters<CheckWalls>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let fixed = if p.fix.unwrap_or(false) {
                match wall_check::fix_overlaps(cx.editor, cx.ids) {
                    Ok(n) => n,
                    Err(e) => return fail(e.to_string()),
                }
            } else {
                0
            };
            let scene = cx.editor.scene();
            // Two decimals are plenty for cells.
            let round = |v: f64| (v * 100.0).round() / 100.0;
            let point = |p: Point| json!([round(p.x), round(p.y)]);
            let overlaps: Vec<Value> = wall_check::overlaps(scene)
                .iter()
                .map(|o| {
                    json!({
                        "wall": id_text(o.cut.0),
                        "on": id_text(o.kept.0),
                        "from": point(o.from),
                        "to": point(o.to),
                        "over_a_door": o.blocks_door,
                        "both_have_doors": o.ambiguous,
                    })
                })
                .collect();
            let narrow: Vec<Value> = wall_check::narrow_doors(scene)
                .iter()
                .map(|d| {
                    json!({
                        "door": id_text(d.door.0),
                        "from": point(d.from),
                        "to": point(d.to),
                        "width_cells": round(d.width),
                    })
                })
                .collect();
            ok(json!({ "fixed": fixed, "overlaps": overlaps, "narrow_doors": narrow }))
        })
        .await
    }

    #[tool(
        description = "Link a portal to a portal in another map (an absolute path to a .slothmap): tokens entering it go there (Foundry, VTT exports; Go to in the app). Name the arrival portal by its label; without one, the other map's only portal, else the answer lists them. One undo step."
    )]
    pub(super) async fn link_portal(
        &self,
        Parameters(p): Parameters<LinkPortal>,
    ) -> CallToolResult {
        let id = match parse_id(&p.id) {
            Ok(id) => PortalId(id),
            Err(e) => return fail(e),
        };
        let (ports, host) = (self.ports.clone(), self.host.clone());
        let path = PathBuf::from(&p.map);
        if !path.is_absolute() {
            return fail("give the other map as an absolute path");
        }
        let loaded = task::spawn_blocking(move || {
            let other = ports
                .maps
                .load(&path)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let here = host
                .call_documents(|d| d.state().path)
                .map_err(|e| e.to_string())?;
            Ok::<_, String>((other, here, path))
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
        let (other, here, path) = match loaded {
            Ok(v) => v,
            Err(e) => return fail(e),
        };
        let anchors = portals::anchors(&other);
        let wanted = p.target.as_deref().map(str::trim);
        let chosen = match wanted {
            Some(label) => anchors
                .iter()
                .find(|(_, l)| l.eq_ignore_ascii_case(label))
                .or_else(|| {
                    anchors
                        .iter()
                        .find(|(_, l)| l.to_lowercase().contains(&label.to_lowercase()))
                }),
            None if anchors.len() == 1 => anchors.first(),
            None => None,
        };
        let Some(&(anchor, _)) = chosen else {
            let labels: Vec<&str> = anchors.iter().map(|(_, l)| l.as_str()).collect();
            return fail(if labels.is_empty() {
                "that map has no portals to arrive at – add one there first".to_string()
            } else {
                format!("name the target: {}", labels.join(", "))
            });
        };
        // The file as the app stores it: next to this map's file if it can.
        let file = here
            .as_deref()
            .and_then(Path::parent)
            .and_then(|dir| path.strip_prefix(dir).ok())
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        self.on_main(move |cx| {
            if cx.editor.scene().portal(id).is_none() {
                return fail(format!("no portal {} on this map", p.id));
            }
            match portals::link_elsewhere(cx.editor, id, &other, anchor, Some(file.clone())) {
                Ok(()) => ok(json!({ "linked": p.id, "map": file })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Scale the bright and dim radius of every light on the current level by a factor (0.25 to 4), like the Light tool's slider. One undo step."
    )]
    pub(super) async fn scale_lights(
        &self,
        Parameters(p): Parameters<ScaleLights>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            if !p.factor.is_finite() || !(0.25..=4.0).contains(&p.factor) {
                return fail("the factor must be 0.25 to 4");
            }
            match lights::scale_level_lights(cx.editor, p.factor) {
                Ok(n) => ok(json!({ "scaled": n })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }
}
