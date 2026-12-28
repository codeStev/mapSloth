//! Drives tools in tests: a scene, the state a host keeps, and pointer events.

use std::sync::{Arc, LazyLock};

use mapsloth_application::{
    camera::Camera,
    editor::SceneEditor,
    ports::{AssetLookup, DecodedImage, NoAssets, SequentialIdGenerator},
    selection::Selection,
    snap::{SnapMode, SnapSettings},
    walls::{self, WallSnap},
};
use mapsloth_domain::{
    color::Color,
    door::DoorSound,
    geometry::Point,
    id::{DoorId, LayerId, SceneId, WallId},
    scene::{ContentHash, Grid, Layer, LayerKind, Scene},
    wall::Blocking,
};
use mapsloth_plugin_api::{
    Button, Modifiers, Panel, PanelEvent, PointerEvent, PointerKind, PointerPhase, Shape, Tool,
    ToolContext, ToolView,
};

/// The state a host keeps around a tool.
pub struct Harness {
    pub editor: SceneEditor,
    pub selection: Selection,
    pub camera: Camera,
    pub ids: SequentialIdGenerator,
    pub view_size: Point,
    pub snap: SnapSettings,
    pub status: String,
    /// The door the tool asked to preview opening.
    pub preview_door: Option<DoorId>,
    /// The door sound the tool asked to hear.
    pub preview_sound: Option<DoorSound>,
    pub saved_prefab: Option<String>,
    pub modifiers: Modifiers,
    /// The pen's pressure in the next events (`None`: a mouse).
    pub pressure: Option<f32>,
    /// What the pointer is in the next events.
    pub kind: PointerKind,
    /// The UI is a touch UI (texts for touch, ADR-0109).
    pub touch: bool,
    pub picked_asset: Option<ContentHash>,
    pub color: Option<Color>,
    /// Assets have a 2 × 2 px image (else none, like before decoding).
    pub textured: bool,
    /// Assets are colorable with a 2 × 2 px pure-red mask image (wins
    /// over `textured`).
    pub colorable: bool,
    /// Assets are wall-mounted (like a wall torch).
    pub wall_mounted: bool,
}

/// Every asset is a wall-mounted 1 × 1 cell placeholder.
struct Mounted;

impl AssetLookup for Mounted {
    fn base_size(&self, h: &ContentHash) -> Point {
        NoAssets.base_size(h)
    }
    fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
        None
    }
    fn colorable(&self, _: &ContentHash) -> bool {
        false
    }
    fn wall_mounted(&self, _: &ContentHash) -> bool {
        true
    }
}

/// Every asset is a 1 × 1 cell placeholder with a 2 × 2 px image.
struct Textured;

impl AssetLookup for Textured {
    fn base_size(&self, h: &ContentHash) -> Point {
        NoAssets.base_size(h)
    }
    fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
        Some(Arc::new(DecodedImage {
            width: 2,
            height: 2,
            rgba: vec![200; 16],
        }))
    }
    fn colorable(&self, _: &ContentHash) -> bool {
        false
    }
}

/// The mask image of [`RedMask`] (one image, as a host's cache keeps it).
static MASK: LazyLock<Arc<DecodedImage>> = LazyLock::new(|| {
    Arc::new(DecodedImage {
        width: 2,
        height: 2,
        rgba: [255, 0, 0, 255].repeat(4),
    })
});

/// Every asset is a colorable 1 × 1 cell placeholder with a red mask image.
struct RedMask;

impl AssetLookup for RedMask {
    fn base_size(&self, h: &ContentHash) -> Point {
        NoAssets.base_size(h)
    }
    fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
        Some(MASK.clone())
    }
    fn colorable(&self, _: &ContentHash) -> bool {
        true
    }
}

impl Harness {
    /// A 20 × 20 map, 32 px per cell, with (0, 0) at the screen's top-left.
    pub fn new() -> Self {
        let scene = Scene::new(
            SceneId(1),
            "test",
            Grid::default(),
            Point::new(20.0, 20.0),
            vec![
                Layer::new(LayerId(2), "Floor", LayerKind::Raster),
                Layer::new(LayerId(1), "Objects", LayerKind::Objects),
            ],
        );
        let view_size = Point::new(640.0, 640.0);
        Self {
            editor: SceneEditor::new(scene),
            selection: Selection::default(),
            camera: Camera {
                center: Point::new(10.0, 10.0),
                zoom: 32.0,
            },
            ids: SequentialIdGenerator::default(),
            view_size,
            snap: SnapSettings {
                mode: SnapMode::Cells,
                objects: false,
                threshold: 0.0,
            },
            status: String::new(),
            preview_door: None,
            preview_sound: None,
            saved_prefab: None,
            modifiers: Modifiers::default(),
            pressure: None,
            kind: PointerKind::Mouse,
            touch: false,
            picked_asset: None,
            color: None,
            textured: false,
            colorable: false,
            wall_mounted: false,
        }
    }

    fn assets(&self) -> &'static dyn AssetLookup {
        if self.wall_mounted {
            &Mounted
        } else if self.colorable {
            &RedMask
        } else if self.textured {
            &Textured
        } else {
            &NoAssets
        }
    }

    /// A wall through `points` (grid units).
    pub fn wall(&mut self, points: &[(f64, f64)]) -> WallId {
        let snaps: Vec<WallSnap> = points
            .iter()
            .map(|&(x, y)| WallSnap::Grid(Point::new(x, y)))
            .collect();
        walls::add_wall(&mut self.editor, &mut self.ids, &snaps, Blocking::WALL).unwrap()
    }

    pub fn scene(&self) -> &Scene {
        self.editor.scene()
    }

    /// Screen position of grid point `(x, y)`.
    pub fn at(&self, x: f64, y: f64) -> Point {
        self.camera
            .world_to_screen(Point::new(x, y), self.view_size)
    }

    pub fn cx(&mut self) -> ToolContext<'_> {
        let assets = self.assets();
        ToolContext {
            editor: &mut self.editor,
            selection: &mut self.selection,
            camera: &mut self.camera,
            ids: &mut self.ids,
            view_size: self.view_size,
            snap: self.snap,
            assets,
            picked_asset: self.picked_asset.as_ref(),
            color: self.color,
            target_layer: Some(LayerId(1)),
            finger: self.kind == PointerKind::Touch,
            touch: self.touch,
            status: &mut self.status,
            preview_door: &mut self.preview_door,
            preview_sound: &mut self.preview_sound,
            saved_prefab: &mut self.saved_prefab,
        }
    }

    pub fn view(&self) -> ToolView<'_> {
        ToolView {
            scene: self.editor.scene(),
            selection: &self.selection,
            camera: self.camera,
            view_size: self.view_size,
            snap: self.snap,
            assets: self.assets(),
            picked_asset: self.picked_asset.as_ref(),
            color: self.color,
            target_layer: Some(LayerId(1)),
            finger: self.kind == PointerKind::Touch,
            touch: self.touch,
        }
    }

    fn event(&mut self, tool: &mut dyn Tool, phase: PointerPhase, screen: Point) {
        let event = PointerEvent {
            phase,
            button: Button::Left,
            world: self.camera.screen_to_world(screen, self.view_size),
            screen,
            modifiers: self.modifiers,
            pressure: self.pressure,
            kind: self.kind,
        };
        tool.pointer(&mut self.cx(), &event);
    }

    pub fn press(&mut self, tool: &mut dyn Tool, screen: Point) {
        self.event(tool, PointerPhase::Press, screen);
    }

    pub fn drag(&mut self, tool: &mut dyn Tool, screen: Point) {
        self.event(tool, PointerPhase::Drag, screen);
    }

    pub fn release(&mut self, tool: &mut dyn Tool, screen: Point) {
        self.event(tool, PointerPhase::Release, screen);
    }

    /// Press and release at grid point `(x, y)`.
    pub fn click(&mut self, tool: &mut dyn Tool, x: f64, y: f64) {
        let p = self.at(x, y);
        self.press(tool, p);
        self.release(tool, p);
    }

    /// Press at `from`, drag to `to` (grid points) and release.
    pub fn drag_from(&mut self, tool: &mut dyn Tool, from: (f64, f64), to: (f64, f64)) {
        let (a, b) = (self.at(from.0, from.1), self.at(to.0, to.1));
        self.press(tool, a);
        self.drag(tool, b);
        self.release(tool, b);
    }

    pub fn panel(&self, tool: &dyn Tool) -> Panel {
        tool.panel(&self.view())
    }

    pub fn overlay(&self, tool: &dyn Tool) -> Vec<Shape> {
        tool.overlay(&self.view())
    }

    pub fn panel_event(&mut self, tool: &mut dyn Tool, event: PanelEvent) {
        tool.panel_event(&mut self.cx(), &event);
    }
}
