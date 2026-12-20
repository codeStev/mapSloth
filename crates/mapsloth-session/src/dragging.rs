//! Dragging an asset from the library onto the map: a preview object
//! follows the cursor (snapped, with guides) inside an open edit, which
//! dropping keeps and leaving the map or Esc takes back.

use mapsloth_application::{
    selection,
    snap::{self, Guide, SnapMode, SnapSettings},
};
use mapsloth_domain::{
    color::Appearance,
    geometry::{Point, Transform},
    id::ObjectId,
    scene::ContentHash,
};

use crate::{Context, Session};

/// How far (logical pixels) beyond its back edge a wall-mounted object
/// looks for a wall to hang on.
const WALL_MOUNT_REACH: f64 = 24.0;

/// An asset dragged from the library.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Drag {
    asset: ContentHash,
    /// The preview object while the cursor is over the map.
    placed: Option<ObjectId>,
    /// Esc took the preview back: no new one until the drag ends.
    cancelled: bool,
}

/// The snapping that applies with Ctrl held or not: Ctrl toggles it, like
/// in the tools.
fn snapping(snap: SnapSettings, ctrl: bool) -> SnapSettings {
    if !ctrl {
        return snap;
    }
    if snap.mode == SnapMode::Off && !snap.objects {
        SnapSettings {
            mode: SnapMode::Cells,
            objects: true,
            ..snap
        }
    } else {
        SnapSettings {
            mode: SnapMode::Off,
            objects: false,
            threshold: 0.0,
        }
    }
}

impl Session {
    /// Lines the dragged object snapped to (grid units), for the map view.
    pub fn guides(&self) -> &[Guide] {
        &self.guides
    }

    /// Whether an asset is being dragged from the library.
    pub fn dragging_asset(&self) -> bool {
        self.drag.is_some()
    }

    /// The palette colour applied to a new object of `asset`: its mask for
    /// colourable assets, a tint for grey textures meant to be tinted.
    pub fn new_appearance(&self, asset: &ContentHash, cx: &Context) -> Appearance {
        Appearance {
            mask_color: self.color.filter(|_| cx.assets.colorable(asset)),
            tint: self.color.filter(|_| cx.assets.tintable(asset)),
        }
    }

    /// Where a new `asset` goes when let go at `world`; sets the guides.
    fn drop_position(
        &mut self,
        asset: &ContentHash,
        world: Point,
        exclude: &[ObjectId],
        ctrl: bool,
        cx: &Context,
    ) -> Transform {
        let zoom = self.fitted_camera(cx.view_size).zoom;
        let (transform, guides) = snap::placement(
            self.document.scene(),
            cx.assets,
            asset,
            world,
            exclude,
            snapping(cx.snap, ctrl),
            WALL_MOUNT_REACH / zoom,
        );
        self.guides = guides;
        transform
    }

    /// `asset` is dragged to `at` (logical pixels of the map area; `None`:
    /// outside it).
    pub(crate) fn drag_asset(
        &mut self,
        asset: ContentHash,
        at: Option<Point>,
        ctrl: bool,
        cx: &mut Context,
    ) {
        let mut drag = match self.drag.take() {
            Some(drag) if drag.asset == asset => drag,
            _ => {
                self.library.pick(asset.clone());
                Drag {
                    asset,
                    placed: None,
                    cancelled: false,
                }
            }
        };
        let at = at.filter(|_| !drag.cancelled);
        match (at, drag.placed) {
            (Some(screen), None) => {
                let world = self
                    .fitted_camera(cx.view_size)
                    .screen_to_world(screen, cx.view_size);
                let transform = self.drop_position(&drag.asset, world, &[], ctrl, cx);
                let appearance = self.new_appearance(&drag.asset, cx);
                self.document.editor_mut().begin_transaction("place object");
                match self.document.place_object_with(
                    cx.ids,
                    drag.asset.clone(),
                    transform,
                    appearance,
                ) {
                    Ok(id) => drag.placed = Some(id),
                    Err(e) => self.set_status(format!("Could not place object: {e}")),
                }
            }
            (Some(screen), Some(id)) => {
                let world = self
                    .fitted_camera(cx.view_size)
                    .screen_to_world(screen, cx.view_size);
                let target = self.drop_position(&drag.asset, world, &[id], ctrl, cx);
                if let Some(mut t) = self.document.scene().object(id).map(|o| o.transform) {
                    t.position = target.position;
                    t.rotation = target.rotation;
                    let editor = self.document.editor_mut();
                    if let Err(e) = selection::set_transforms(editor, "place object", vec![(id, t)])
                    {
                        self.set_status(format!("Could not move the preview: {e}"));
                    }
                }
            }
            (None, Some(_)) => {
                self.guides.clear();
                if let Err(e) = self.document.editor_mut().rollback_transaction() {
                    self.set_status(format!("Could not remove the preview: {e}"));
                }
                drag.placed = None;
            }
            (None, None) => {}
        }
        self.drag = Some(drag);
    }

    /// The dragged asset was let go: the preview stays as a placed object.
    pub(crate) fn drop_asset(&mut self) {
        self.guides.clear();
        if let Some(Drag {
            placed: Some(_), ..
        }) = self.drag.take()
        {
            self.document.editor_mut().commit_transaction();
            // Not selected (like the Place tool): a colour picked next is
            // for the next object, not this one.
            self.set_status("Placed – Ctrl+Z takes it back".into());
        }
    }

    /// Esc took the open edit back: a drag goes on without a preview.
    pub(crate) fn drag_cancelled(&mut self) {
        self.guides.clear();
        if let Some(drag) = self.drag.as_mut() {
            drag.placed = None;
            drag.cancelled = true;
        }
    }
}
