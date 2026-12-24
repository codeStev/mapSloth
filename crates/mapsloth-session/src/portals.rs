//! Portals on the map and the portal panel (ADR-0033): areas leading to
//! another area on the same map (on its level), or to a portal in another
//! map; linking to another map's portal, and following a link.

use std::path::{Path, PathBuf};

use mapsloth_application::{camera::Camera, levels, portals};
use mapsloth_domain::{
    geometry::{Point, Rect},
    id::{AnchorId, PortalId, SceneId},
    level::on_level,
    portal::{Anchor, Target},
    scene::Scene,
};

use crate::{After, Context, Event, FileFilter, PathRequest, Pending, Session};

/// Another map loaded to pick a link target from.
pub(crate) struct LinkChoice {
    scene: Scene,
    file: Option<String>,
    anchors: Vec<(AnchorId, String)>,
}

/// A portal's area on the current level.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PortalMarker {
    /// The area, in grid units.
    pub rect: Rect,
    /// Its label ("Stairs", "Stairs (target)").
    pub label: String,
    /// Whether its portal is selected.
    pub selected: bool,
}

/// A line from a portal to its target area on the same level.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PortalLink {
    /// The portal's middle, in grid units.
    pub from: Point,
    /// Its target area's middle.
    pub to: Point,
}

/// The portals on the current level and the portal panel.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PortalView {
    /// The areas.
    pub markers: Vec<PortalMarker>,
    /// Lines from a portal to its target area on the same level.
    pub links: Vec<PortalLink>,
    /// Whether a portal is selected.
    pub selected: bool,
    /// Where the selected portal leads, in words.
    pub target: String,
    /// The portals of the other map loaded to link to.
    pub link_choices: Vec<String>,
}

/// A portal in another map to open.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Elsewhere {
    path: PathBuf,
    scene: SceneId,
    anchor: AnchorId,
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

/// `to` relative to the directory of `from` if it's inside it, else absolute.
fn relative(from: Option<&Path>, to: &Path) -> String {
    from.and_then(Path::parent)
        .and_then(|dir| to.strip_prefix(dir).ok())
        .unwrap_or(to)
        .to_string_lossy()
        .replace('\\', "/")
}

fn center(r: Rect) -> Point {
    Point::new((r.min.x + r.max.x) / 2.0, (r.min.y + r.max.y) / 2.0)
}

impl Session {
    /// The portals on the current level and the portal panel.
    pub fn portal_view(&self) -> PortalView {
        let scene = self.document.scene();
        let level = scene.level.id;
        let mut view = PortalView::default();
        for p in scene.level_portals() {
            let selected = self.selection.portal() == Some(p.id);
            let start_here = on_level(&p.levels, level);
            if start_here {
                view.markers.push(PortalMarker {
                    rect: p.anchor.rect,
                    label: p.label.clone(),
                    selected,
                });
            }
            if let Target::Here(a) = &p.target {
                let target_here = a.level.map_or(start_here, |l| l == level);
                if target_here {
                    view.markers.push(PortalMarker {
                        rect: a.rect,
                        label: format!("{} (target)", p.label),
                        selected,
                    });
                }
                if start_here && target_here {
                    view.links.push(PortalLink {
                        from: center(p.anchor.rect),
                        to: center(a.rect),
                    });
                }
            }
        }
        if let Some(p) = self.selection.portal().and_then(|id| scene.portal(id)) {
            view.selected = true;
            view.target = describe(scene, &p.target);
        }
        view.link_choices = self
            .link_choice
            .as_ref()
            .map(|c| c.anchors.iter().map(|(_, l)| l.clone()).collect())
            .unwrap_or_default();
        view
    }

    /// Asks for another map to link the selected portal to.
    pub(crate) fn portal_choose_map(&mut self) {
        let filters = vec![FileFilter {
            name: "MapSloth map".into(),
            extensions: vec!["slothmap".into()],
        }];
        self.ask(
            Event::AskPath(PathRequest::Open { filters }),
            Pending::PortalMap,
        );
    }

    pub(crate) fn portal_map_picked(&mut self, path: &Path) {
        match self.ports.repository.load(path) {
            Ok(scene) => {
                let anchors = portals::anchors(&scene);
                if anchors.is_empty() {
                    self.set_status(format!(
                        "“{}” has no portals to link to – add one there first",
                        scene.name
                    ));
                    return;
                }
                self.set_status(format!(
                    "Pick the target in “{}” and press Link",
                    scene.name
                ));
                self.link_choice = Some(LinkChoice {
                    file: Some(relative(self.document.path(), path)),
                    anchors,
                    scene,
                });
            }
            Err(e) => self.fail("Could not open map", format!("{}: {e}", path.display())),
        }
    }

    /// Links the selected portal to portal `index` of the other map.
    pub(crate) fn portal_link(&mut self, index: usize) {
        let (Some(id), Some(choice)) = (self.selection.portal(), self.link_choice.take()) else {
            return;
        };
        let Some((anchor, _)) = choice.anchors.get(index) else {
            return;
        };
        let status = match portals::link_elsewhere(
            self.document.editor_mut(),
            id,
            &choice.scene,
            *anchor,
            choice.file.clone(),
        ) {
            Ok(()) => format!("Linked to “{}”", choice.scene.name),
            Err(e) => format!("Could not link the portal: {e}"),
        };
        self.set_status(status);
    }

    /// Centres the view on `rect` and selects the portal there.
    fn show_area(&mut self, rect: Rect, portal: Option<PortalId>) {
        let zoom = self.camera.map_or(32.0, |c| c.zoom);
        self.camera = Some(Camera {
            center: center(rect),
            zoom,
        });
        self.selection.set_portal(portal);
    }

    /// Follows the selected portal: to its target area (on its level), or
    /// into the map it leads to (asking about unsaved changes first).
    pub(crate) fn portal_follow(&mut self, cx: &mut Context) {
        let Some(portal) = self
            .selection
            .portal()
            .and_then(|id| self.document.scene().portal(id))
            .cloned()
        else {
            return;
        };
        match portal.target {
            Target::None => self.set_status("This portal isn't linked yet".into()),
            Target::Here(a) => {
                // Stairs: go to the other end's level.
                let here = self.document.scene().level.id;
                let to = match a.level {
                    Some(l) if l == here => portal.levels.first().copied(),
                    Some(l) => Some(l),
                    None => None,
                };
                if let Some(to) = to
                    && let Err(e) = levels::switch_level(self.document.editor_mut(), to)
                {
                    self.set_status(format!("Could not switch the level: {e}"));
                    return;
                }
                let rect = if a.level == Some(here) {
                    portal.anchor.rect
                } else {
                    a.rect
                };
                self.show_area(rect, Some(portal.id));
                self.set_status(format!("{}: target area", portal.label));
            }
            Target::Elsewhere {
                scene,
                anchor,
                file,
                ..
            } => {
                let Some(file) = file else {
                    self.set_status("The linked map's file is unknown – link it again".into());
                    return;
                };
                let path = match self.document.path().and_then(Path::parent) {
                    Some(dir) if Path::new(&file).is_relative() => dir.join(&file),
                    _ => PathBuf::from(&file),
                };
                let target = Elsewhere {
                    path,
                    scene,
                    anchor,
                };
                if self.may_set_aside() {
                    self.settle(cx);
                    self.open_elsewhere(&target);
                } else {
                    self.confirm(After::Follow(Box::new(target)), cx);
                }
            }
        }
    }

    /// Opens the map a portal leads to, at the linked portal. If it isn't
    /// where the link says, it may be one of the collection's maps.
    pub(crate) fn open_elsewhere(&mut self, target: &Elsewhere) {
        let mut found = self.fetch(&target.path);
        if !matches!(&found, Ok(map) if map.document().scene().id == target.scene)
            && let Some(moved) = self.find_in_collection(target.scene)
        {
            if let Ok(other) = found {
                self.keep_aside(other);
            }
            found = self.fetch(&moved);
        }
        match found {
            Ok(map) if map.document().scene().id == target.scene => {
                let scene = map.document().scene();
                let portal = scene.portal_with_anchor(target.anchor).map(|p| p.id);
                let rect = portals::anchor_rect(scene, target.anchor);
                self.switch_to(map);
                if let Some(rect) = rect {
                    self.show_area(rect, portal);
                }
                let path = self.document.path().unwrap_or(&target.path);
                let status = format!("Opened {} at the linked portal", path.display());
                self.set_status(status);
            }
            Ok(other) => {
                self.keep_aside(other);
                self.set_status(format!(
                    "{} is another map now – link it again",
                    target.path.display()
                ));
            }
            Err(e) => self.fail(
                "Could not open the linked map",
                format!("{}: {e}", target.path.display()),
            ),
        }
    }
}
