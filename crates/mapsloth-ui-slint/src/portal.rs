//! The Portal tool and portal panel: areas leading to another area on the
//! same map, or to a portal in another map; following a link opens it.

use std::path::{Path, PathBuf};

use mapsloth_application::{
    camera::Camera,
    document::Document,
    levels, portals,
    snap::{self, SnapMode},
};
use mapsloth_domain::{
    geometry::{Point, Rect},
    id::{AnchorId, LevelId, PortalId},
    level::on_level,
    portal::{Anchor, Target, Trigger},
    scene::Scene,
};
use rfd::FileDialog;
use slint::{ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State, action,
    files::{confirm_discard, error_dialog},
    generated::PortalMarker,
    with_state,
};

/// Triggers in the order of the panel's menu.
const TRIGGERS: [Trigger; 3] = [Trigger::Enter, Trigger::Interact, Trigger::Gm];

/// Another map loaded to pick a link target from.
pub struct LinkChoice {
    scene: Scene,
    file: Option<String>,
    anchors: Vec<(AnchorId, String)>,
}

impl State {
    /// A dragged rectangle (screen corners) in world units, snapped.
    fn portal_rect(&mut self, ui: &MainWindow, a: Point, b: Point, ctrl: bool) -> Rect {
        let mode = if ctrl {
            SnapMode::Off
        } else {
            usize::try_from(ui.get_snap_mode())
                .ok()
                .and_then(|i| SnapMode::ALL.get(i).copied())
                .unwrap_or_default()
        };
        let kind = self.document.scene().grid.kind;
        let (a, b) = (self.screen_to_world(a), self.screen_to_world(b));
        Rect::spanning(
            snap::snap_point_on(kind, a, mode),
            snap::snap_point_on(kind, b, mode),
        )
    }
}

/// A drag in the Portal tool: the first one is the entrance, the second
/// one the target on this map.
pub fn dragged(ui: &MainWindow, s: &mut State, a: Point, b: Point, ctrl: bool) {
    let rect = s.portal_rect(ui, a, b, ctrl);
    if rect.max.x - rect.min.x < 0.1 || rect.max.y - rect.min.y < 0.1 {
        return;
    }
    match s.portal_draft.take() {
        None => {
            s.portal_draft = Some((rect, s.document.scene().level.id));
            s.status = "Now drag the target area (switch the level first for stairs), or press Enter to place it unlinked (link it to another map in the panel)".into();
        }
        Some((entrance, from)) => create(s, entrance, from, Some(rect)),
    }
}

/// Places the drafted entrance without a target (Enter).
pub fn finish(s: &mut State) {
    if let Some((entrance, from)) = s.portal_draft.take() {
        create(s, entrance, from, None);
    }
}

fn create(s: &mut State, entrance: Rect, from: LevelId, to: Option<Rect>) {
    let State {
        services, document, ..
    } = s;
    s.status = match portals::add_portal(
        document.editor_mut(),
        services.ids.as_mut(),
        entrance,
        from,
        to,
    ) {
        Ok(id) => {
            s.selection.set_portal(Some(id));
            "Portal added – name it and link it in the panel".into()
        }
        Err(e) => format!("Could not add the portal: {e}"),
    };
}

/// Forgets a selected portal that no longer exists (e.g. after undo).
pub fn retain_selected(s: &mut State) {
    if let Some(id) = s.selection.portal()
        && s.document.scene().portal(id).is_none()
    {
        s.selection.set_portal(None);
    }
}

/// Removes the selected portal. Returns `false` if none is selected.
pub fn delete_selected(s: &mut State) -> bool {
    let Some(id) = s.selection.take_portal() else {
        return false;
    };
    s.status = match portals::remove_portal(s.document.editor_mut(), id) {
        Ok(()) => "Portal deleted".into(),
        Err(e) => format!("Could not delete the portal: {e}"),
    };
    true
}

fn describe(scene: &Scene, target: &Target) -> String {
    match target {
        Target::None => "Not linked".into(),
        Target::Here(Anchor { level: Some(l), .. }) => {
            let name = scene
                .levels()
                .into_iter()
                .find(|i| i.id == *l)
                .map_or_else(|| "another level".to_string(), |i| format!("“{}”", i.name));
            format!("Leads to the target area on {name}")
        }
        Target::Here(_) => "Leads to the other area on this map".into(),
        Target::Elsewhere { label, file, .. } => {
            let file = file
                .as_deref()
                .map(|f| format!(" ({f})"))
                .unwrap_or_default();
            format!("Leads to {label}{file}")
        }
    }
}

/// Pushes portal outlines, same-map link lines and the panel.
pub fn show(ui: &MainWindow, s: &State) {
    let Some(camera) = s.camera else {
        return;
    };
    let screen = |p: Point| camera.world_to_screen(p, s.map_size);
    let mut markers = Vec::new();
    let mut links = String::new();
    let mut marker = |rect: Rect, label: &str, selected: bool| {
        let (a, b) = (screen(rect.min), screen(rect.max));
        markers.push(PortalMarker {
            x: a.x as f32,
            y: a.y as f32,
            width: (b.x - a.x) as f32,
            height: (b.y - a.y) as f32,
            label: label.into(),
            selected,
        });
    };
    let center = |r: Rect| Point::new((r.min.x + r.max.x) / 2.0, (r.min.y + r.max.y) / 2.0);
    let scene = s.document.scene();
    let level = scene.level.id;
    for p in scene.level_portals() {
        let selected = s.selection.portal() == Some(p.id);
        let start_here = on_level(&p.levels, level);
        if start_here {
            marker(p.anchor.rect, &p.label, selected);
        }
        if let Target::Here(a) = &p.target {
            let target_here = a.level.map_or(start_here, |l| l == level);
            if target_here {
                marker(a.rect, &format!("{} (target)", p.label), selected);
            }
            if start_here && target_here {
                let (from, to) = (screen(center(p.anchor.rect)), screen(center(a.rect)));
                links.push_str(&format!(
                    "M {:.1} {:.1} L {:.1} {:.1} ",
                    from.x, from.y, to.x, to.y
                ));
            }
        }
    }
    if let Some((draft, from)) = s.portal_draft {
        let label = if from == s.document.scene().level.id {
            "New portal"
        } else {
            "New portal (on another level)"
        };
        marker(draft, label, true);
    }
    ui.set_portal_markers(ModelRc::new(VecModel::from(markers)));
    ui.set_portal_links(links.into());

    let portal = s
        .selection
        .portal()
        .and_then(|id| s.document.scene().portal(id));
    ui.set_portal_selected(portal.is_some());
    if let Some(p) = portal {
        if s.shown_portal.get() != Some(p.id) {
            s.shown_portal.set(Some(p.id));
            ui.set_portal_label(p.label.as_str().into());
        }
        ui.set_portal_trigger(TRIGGERS.iter().position(|t| *t == p.trigger).unwrap_or(0) as i32);
        ui.set_portal_target(describe(s.document.scene(), &p.target).into());
    } else {
        s.shown_portal.set(None);
    }
    let choices: Vec<SharedString> = s
        .link_choice
        .as_ref()
        .map(|c| {
            c.anchors
                .iter()
                .map(|(_, l)| SharedString::from(l.as_str()))
                .collect()
        })
        .unwrap_or_default();
    ui.set_link_choices(ModelRc::new(VecModel::from(choices)));
}

/// `to` relative to the directory of `from` if it's inside it, else absolute.
fn relative(from: Option<&Path>, to: &Path) -> String {
    from.and_then(Path::parent)
        .and_then(|dir| to.strip_prefix(dir).ok())
        .unwrap_or(to)
        .to_string_lossy()
        .replace('\\', "/")
}

fn choose_map(s: &mut State) {
    let Some(path) = FileDialog::new()
        .add_filter("MapSloth map", &["slothmap"])
        .pick_file()
    else {
        return;
    };
    match s.services.repository.load(&path) {
        Ok(scene) => {
            let anchors = portals::anchors(&scene);
            if anchors.is_empty() {
                s.status = format!(
                    "“{}” has no portals to link to – add one there first",
                    scene.name
                );
                return;
            }
            s.status = format!("Pick the target in “{}” and press Link", scene.name);
            s.link_choice = Some(LinkChoice {
                file: Some(relative(s.document.path(), &path)),
                anchors,
                scene,
            });
        }
        Err(e) => error_dialog("Could not open map", &format!("{}: {e}", path.display())),
    }
}

fn link(s: &mut State, index: i32) {
    let (Some(id), Some(choice)) = (s.selection.portal(), s.link_choice.take()) else {
        return;
    };
    let Some((anchor, _)) = usize::try_from(index)
        .ok()
        .and_then(|i| choice.anchors.get(i))
    else {
        return;
    };
    s.status = match portals::link_elsewhere(
        s.document.editor_mut(),
        id,
        &choice.scene,
        *anchor,
        choice.file.clone(),
    ) {
        Ok(()) => format!("Linked to “{}”", choice.scene.name),
        Err(e) => format!("Could not link the portal: {e}"),
    };
}

/// Centers the view on `rect` and selects the portal there.
fn show_area(s: &mut State, rect: Rect, portal: Option<PortalId>) {
    let zoom = s.camera.map_or(32.0, |c| c.zoom);
    s.camera = Some(Camera {
        center: Point::new(
            (rect.min.x + rect.max.x) / 2.0,
            (rect.min.y + rect.max.y) / 2.0,
        ),
        zoom,
    });
    s.selection.set_portal(portal);
}

fn follow(s: &mut State) {
    let Some(portal) = s
        .selection
        .portal()
        .and_then(|id| s.document.scene().portal(id))
        .cloned()
    else {
        return;
    };
    match portal.target {
        Target::None => s.status = "This portal isn't linked yet".into(),
        Target::Here(a) => {
            // Stairs: go to the other end's level.
            let here = s.document.scene().level.id;
            let to = match a.level {
                Some(l) if l == here => portal.levels.first().copied(),
                Some(l) => Some(l),
                None => None,
            };
            if let Some(to) = to
                && let Err(e) = levels::switch_level(s.document.editor_mut(), to)
            {
                s.status = format!("Could not switch the level: {e}");
                return;
            }
            let rect = if a.level == Some(here) {
                portal.anchor.rect
            } else {
                a.rect
            };
            show_area(s, rect, Some(portal.id));
            s.status = format!("{}: target area", portal.label);
        }
        Target::Elsewhere {
            scene,
            anchor,
            file,
            ..
        } => {
            let Some(file) = file else {
                s.status = "The linked map's file is unknown – link it again".into();
                return;
            };
            let path = match s.document.path().and_then(Path::parent) {
                Some(dir) if Path::new(&file).is_relative() => dir.join(&file),
                _ => PathBuf::from(&file),
            };
            if !confirm_discard(s) {
                return;
            }
            match Document::open(s.services.repository.as_ref(), &path) {
                Ok(doc) if doc.scene().id == scene => {
                    let target = doc.scene().portal_with_anchor(anchor).map(|p| p.id);
                    let rect = portals::anchor_rect(doc.scene(), anchor);
                    s.set_document(doc);
                    if let Some(rect) = rect {
                        show_area(s, rect, target);
                    }
                    s.status = format!("Opened {} at the linked portal", path.display());
                }
                Ok(_) => {
                    s.status = format!("{} is another map now – link it again", path.display())
                }
                Err(e) => error_dialog(
                    "Could not open the linked map",
                    &format!("{}: {e}", path.display()),
                ),
            }
        }
    }
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_portal_label_accepted(with_state(ui, state, |_, s, text: SharedString| {
        if let Some(id) = s.selection.portal() {
            let label = text.to_string();
            if let Err(e) = portals::edit_portal(s.document.editor_mut(), id, |p| p.label = label) {
                s.status = format!("Could not rename the portal: {e}");
            }
        }
    }));
    ui.on_portal_trigger_changed(with_state(ui, state, |_, s, index: i32| {
        let (Some(id), Some(trigger)) = (
            s.selection.portal(),
            usize::try_from(index)
                .ok()
                .and_then(|i| TRIGGERS.get(i).copied()),
        ) else {
            return;
        };
        if let Err(e) = portals::edit_portal(s.document.editor_mut(), id, |p| p.trigger = trigger) {
            s.status = format!("Could not change the portal: {e}");
        }
    }));
    ui.on_portal_choose_map(action(ui, state, |_, s| choose_map(s)));
    ui.on_portal_link(with_state(ui, state, |_, s, index: i32| link(s, index)));
    ui.on_portal_follow(action(ui, state, |_, s| follow(s)));
    ui.on_portal_unlink(action(ui, state, |_, s| {
        if let Some(id) = s.selection.portal()
            && let Err(e) =
                portals::edit_portal(s.document.editor_mut(), id, |p| p.target = Target::None)
        {
            s.status = format!("Could not unlink the portal: {e}");
        }
    }));
}
