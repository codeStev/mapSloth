//! Drawing the map (ADR-0098): the session builds each frame for the UI's
//! [`Viewport`] (the UI hands it over with its GL context), keeps the view
//! where it was when the map area moves, plays door previews (ADR-0069)
//! and bakes the levels below (ADR-0046) in the background. Also the
//! marks' legend (ADR-0072) and stamp thumbnails.

use std::{sync::Arc, time::Instant};

use mapsloth_application::{
    art::{self, DoorPreview},
    bake::{BakeOptions, BelowKey, LibraryLookup, bake_below, below_key},
    marks::{self, Section},
    ports::{AssetImages, AssetLookup, DecodedImage, Marks, Underlay, Viewport, ViewportFrame},
    prefabs,
};
use mapsloth_domain::{color::Color, geometry::Point, id::DoorId, scene::Scene};

use crate::Session;

/// Room (logical pixels) kept between the map area's edge and the map's.
const MAP_MARGIN: f64 = 8.0;
/// Room (logical pixels) between what was touched and a panel opening over it.
const TOUCH_MARGIN: f64 = 64.0;
/// Longest side of the levels-below image, in pixels.
const BELOW_SIDE: f64 = 4096.0;
/// Pixels per cell at most for it (more doesn't show at usual zoom levels).
const BELOW_PPC: f64 = 64.0;

/// What the UI knows about the frame to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameInputs {
    /// The map area in physical pixels: x, y from the bottom, width, height.
    pub rect_px: [i32; 4],
    /// The map area's size in logical pixels.
    pub view_size: Point,
    /// Light preview on.
    pub light_preview: bool,
    /// Wall and light marks shown.
    pub marks: Marks,
    /// Where the vision preview looks from (grid units: it stays there
    /// when the view moves), if it is on.
    pub vision_from: Option<Point>,
    /// The levels below shown under the current one.
    pub levels_below: bool,
    /// The colour around the map.
    pub backdrop: Color,
}

/// The levels below and the bake behind them.
#[derive(Default)]
pub(crate) struct Below {
    /// Scene state last looked at (to skip comparing keys every frame).
    seen: Option<(u64, u64)>,
    /// What the current (or running) bake is for.
    key: Option<BelowKey>,
    image: Option<DecodedImage>,
    revision: u64,
    running: bool,
}

fn below_ppc(size: Point) -> u32 {
    (BELOW_SIDE / size.x.max(size.y).max(1.0)).clamp(4.0, BELOW_PPC) as u32
}

impl Session {
    /// The map area moved from `old_left` to `new_left` (logical pixels;
    /// it was `old_width` wide, is `new_width` now), e.g. the tool panel
    /// opened: the view moves with it, so the map stays where it is on
    /// screen – unless the map's left edge was in view and the panel would
    /// hide it. A map nothing was done with since it was fitted is fitted
    /// into the new area instead.
    pub fn map_area_moved(&mut self, old_left: f64, old_width: f64, new_left: f64, new_width: f64) {
        if self.just_fitted {
            self.camera = None;
            return;
        }
        let map_width = self.document.scene().size.x;
        let Some(camera) = self.camera.as_mut() else {
            return;
        };
        let shift = (new_left + new_width / 2.0) - (old_left + old_width / 2.0);
        camera.center.x += shift / camera.zoom;
        let width = map_width * camera.zoom;
        // Where the map's left edge is in the new map area, and was in the old one.
        let edge = new_width / 2.0 - camera.center.x * camera.zoom;
        let was = edge + new_left - old_left;
        if new_left > old_left
            && was >= 0.0
            && edge < MAP_MARGIN
            && width + 2.0 * MAP_MARGIN <= new_width
        {
            camera.center.x -= (MAP_MARGIN - edge) / camera.zoom;
        }
        // What was just touched stays in view, once the pointer is up.
        self.tools.covered += old_left + old_width - new_left - new_width;
        if !self.tools.pressed {
            self.uncover(new_width);
        }
    }

    /// Moves the view (`width` wide) as far as what was touched last lies
    /// under a panel that opened over its place at the right.
    pub(crate) fn uncover(&mut self, width: f64) {
        let covered = std::mem::take(&mut self.tools.covered);
        let (Some(camera), Some(at)) = (self.camera.as_mut(), self.tools.touched) else {
            return;
        };
        let x = (at.x - camera.center.x) * camera.zoom + width / 2.0;
        if covered > 0.0 && x > width - TOUCH_MARGIN && x <= width + covered {
            camera.center.x += (x - width + TOUCH_MARGIN) / camera.zoom;
        }
    }

    /// Plays door `door`'s opening and closing in the map view.
    pub(crate) fn preview_door(&mut self, door: DoorId) {
        self.door_preview = Some((door, Instant::now()));
    }

    /// Takes a finished levels-below bake and starts a new one if the
    /// levels below changed.
    fn update_below(&mut self, on: bool) {
        if !on {
            return;
        }
        let state = (
            self.document.generation(),
            self.document.editor().revision(),
        );
        if self.below.seen == Some(state) || self.below.running {
            return;
        }
        self.below.seen = Some(state);
        let key = below_key(self.document.scene());
        if key == self.below.key {
            return;
        }
        self.below.key.clone_from(&key);
        let Some(key) = key else {
            self.below.image = None;
            return;
        };
        self.below.running = true;
        let scene = self.document.scene().clone();
        let open_library = Arc::clone(&self.ports.open_library);
        let images = Arc::clone(&self.ports.images);
        self.spawn(move |report| {
            let image = open_library().ok().and_then(|library| {
                let lookup = LibraryLookup::new(library.as_ref());
                let options = BakeOptions {
                    pixels_per_cell: below_ppc(scene.size),
                };
                bake_below(&scene, &lookup, images.as_ref(), options)
                    .ok()
                    .flatten()
                    .map(|b| b.image)
            });
            report.send(move |session| {
                let below = &mut session.below;
                below.running = false;
                if below.key.as_ref() == Some(&key) {
                    below.image = image;
                    below.revision += 1;
                }
                // Look again: the levels below may have changed meanwhile.
                below.seen = None;
            });
        });
    }

    /// Draws the map with `viewport`; `true` if it should be drawn again
    /// soon (something moves). The view is fitted on the first frame.
    pub fn draw(
        &mut self,
        viewport: &mut dyn Viewport,
        inputs: FrameInputs,
        assets: &dyn AssetLookup,
    ) -> bool {
        let camera = *self.fitted_camera(inputs.view_size);
        self.update_below(inputs.levels_below);
        // A previewed door opens and closes; then the preview ends.
        let preview = self.door_preview.and_then(|(door, since)| {
            art::preview_progress(since.elapsed().as_secs_f64())
                .map(|open| DoorPreview { door, open })
        });
        if preview.is_none() {
            self.door_preview = None;
        }
        let below = &self.below;
        let frame = ViewportFrame {
            scene: self.document.scene(),
            scene_state: (
                self.document.generation(),
                self.document.editor().revision(),
            ),
            selection: self.selection.ids(),
            selection_state: self.selection.revision(),
            assets,
            camera,
            size: inputs.view_size,
            light_preview: inputs.light_preview,
            marks: inputs.marks,
            vision_from: inputs.vision_from,
            rect_px: inputs.rect_px,
            underlay: below
                .image
                .as_ref()
                .filter(|_| inputs.levels_below)
                .map(|image| Underlay {
                    image,
                    revision: below.revision,
                }),
            backdrop: inputs.backdrop,
            door_preview: preview,
        };
        viewport.render(&frame) || preview.is_some()
    }

    /// The marks to draw: all with `editor_marks`; without, those the
    /// active tool works on.
    pub fn marks(&self, editor_marks: bool) -> Marks {
        let tool = self.active_tool().map(|t| t.id).unwrap_or_default();
        Marks {
            walls: editor_marks || matches!(tool.as_str(), "mapsloth.wall" | "mapsloth.door"),
            lights: editor_marks || tool == "mapsloth.light",
        }
    }

    /// Whether the portals show: with `editor_marks`, else while the Portal
    /// tool works on them.
    pub fn portals_shown(&self, editor_marks: bool) -> bool {
        editor_marks
            || self
                .active_tool()
                .is_some_and(|t| t.id == "mapsloth.portal")
    }

    /// What the colours of the wall and door marks mean, for what the
    /// current level has.
    pub fn legend(&self) -> Vec<Section> {
        marks::legend(self.document.scene())
    }
}

/// A stamp's thumbnail, `side` pixels on its longer side.
pub fn stamp_thumbnail(
    stamp: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    side: f64,
) -> Option<DecodedImage> {
    prefabs::preview(stamp, assets, images, side).map(|p| p.image)
}
