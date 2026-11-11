//! The built-in editing tools, written against the plugin API like any
//! plugin tool would be (ADR-0007, ADR-0036). No UI toolkit here: tools
//! get input in grid units and describe their overlay and panel as data.

mod brush;
mod door;
mod fill;
mod light;
mod liquid;
mod note;
mod pan;
mod path;
mod place;
mod portal;
mod scatter;
mod terrain;
#[cfg(test)]
mod testing;

pub use door::DoorTool;
pub use fill::FillTool;
pub use light::LightTool;
pub use liquid::LiquidTool;
pub use note::NoteTool;
pub use pan::PanTool;
pub use path::PathTool;
pub use place::PlaceTool;
pub use portal::PortalTool;
pub use scatter::ScatterTool;
pub use terrain::TerrainTool;

use mapsloth_application::snap::{self, SnapMode};
use mapsloth_domain::{
    geometry::Point,
    scene::{DistanceUnit, Scene},
};
use mapsloth_plugin_api::{Modifiers, Tool, ToolView};

/// The built-in tools on the plugin API, in toolbar order.
pub fn built_in() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(PlaceTool::default()),
        Box::new(PanTool::default()),
        Box::new(FillTool::default()),
        Box::new(DoorTool::default()),
        Box::new(LightTool::default()),
        Box::new(NoteTool::default()),
        Box::new(TerrainTool::default()),
        Box::new(ScatterTool::default()),
        Box::new(LiquidTool::default()),
        Box::new(PathTool::default()),
        Box::new(PortalTool::default()),
    ]
}

/// `world` snapped to half cells, unless snapping is off (lights, notes).
fn half_cell_point(view: &ToolView, world: Point, modifiers: Modifiers) -> Point {
    if view.snap(modifiers).mode == SnapMode::Off {
        world
    } else {
        snap::snap_point_on(view.scene.grid.kind, world, SnapMode::HalfCells)
    }
}

/// The scene's distance unit, e.g. `ft`.
fn unit(scene: &Scene) -> String {
    match &scene.grid.unit {
        DistanceUnit::Feet => "ft".into(),
        DistanceUnit::Meters => "m".into(),
        DistanceUnit::Other(u) => u.clone(),
    }
}
