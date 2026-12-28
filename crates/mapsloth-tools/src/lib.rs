//! The built-in editing tools, written against the plugin API like any
//! plugin tool would be (ADR-0007, ADR-0036). No UI toolkit here: tools
//! get input in grid units and describe their overlay and panel as data.

mod breaking;
mod brush;
mod door;
mod fill;
mod layer_menu;
mod light;
mod liquid;
mod note;
mod pan;
mod path;
mod place;
mod portal;
mod putting;
mod saving;
mod scatter;
mod select;
mod stamp;
mod terrain;
#[cfg(test)]
mod testing;
mod wall;

pub use breaking::BreakTool;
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
pub use select::{ROTATE_HANDLE_OFFSET, SelectTool};
pub use stamp::StampTool;
pub use terrain::TerrainTool;
pub use wall::WallTool;

use std::sync::Arc;

use mapsloth_application::{
    ports::{AssetImages, PrefabStore},
    snap::{self, SnapMode},
};
use mapsloth_domain::{
    geometry::Point,
    scene::{ContentHash, DistanceUnit, Scene},
};
use mapsloth_plugin_api::{
    AssetItem, Drops, Handled, Modifiers, Tool, ToolContext, ToolView, Widget,
};

/// The built-in tools on the plugin API, in the order the UI lists them and grouped
/// (view, objects, ground, structure, notes); their shortcuts follow that
/// order, digits first, then letters. Prefabs are kept in `prefabs`
/// (saved by Select, stamped by Stamp); their previews decode assets with
/// `images`.
pub fn built_in(prefabs: Arc<dyn PrefabStore>, images: Arc<dyn AssetImages>) -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(SelectTool::saving_stamps_in(prefabs.clone())),
        Box::new(PanTool::default()),
        Box::new(PlaceTool::default()),
        Box::new(ScatterTool::default()),
        Box::new(StampTool::new(Box::new(prefabs), images)),
        Box::new(BreakTool::default()),
        Box::new(FillTool::default()),
        Box::new(TerrainTool::default()),
        Box::new(LiquidTool::default()),
        Box::new(PathTool::default()),
        Box::new(WallTool::default()),
        Box::new(DoorTool::default()),
        Box::new(PortalTool::default()),
        Box::new(LightTool::default()),
        Box::new(NoteTool::default()),
    ]
}

/// Takes back what the tool is in the middle of (Escape).
fn cancel(cx: &mut ToolContext) -> Handled {
    let message = match cx.editor.rollback_transaction() {
        Ok(()) => "Cancelled".to_string(),
        Err(e) => format!("Could not cancel: {e}"),
    };
    cx.say(message);
    Handled::Yes
}

/// The panel's slot `id` for one asset; it says `empty` without one.
fn slot(id: &str, caption: &str, asset: Option<ContentHash>, empty: &str) -> Widget {
    Widget::Assets {
        id: id.into(),
        items: vec![AssetItem {
            asset,
            caption: caption.into(),
            empty: empty.into(),
            ..AssetItem::default()
        }],
        empty: String::new(),
        removable: false,
        drops: Drops::Items,
    }
}

/// What an empty texture slot says.
fn no_texture_yet(view: &ToolView) -> &'static str {
    view.says(
        "Empty – drop or click a texture",
        "Empty – tap a texture in the Library",
    )
}

/// Whether two snapped points are the same one.
fn same(a: Point, b: Point) -> bool {
    a.distance(b) < 1e-6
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

#[cfg(test)]
mod icon_tests {
    use super::*;

    /// Every built-in tool but Stamp (it needs a prefab store) by its default.
    fn tools() -> Vec<Box<dyn Tool>> {
        vec![
            Box::new(SelectTool::default()),
            Box::new(PanTool::default()),
            Box::new(PlaceTool::default()),
            Box::new(ScatterTool::default()),
            Box::new(BreakTool::default()),
            Box::new(FillTool::default()),
            Box::new(TerrainTool::default()),
            Box::new(LiquidTool::default()),
            Box::new(PathTool::default()),
            Box::new(WallTool::default()),
            Box::new(DoorTool::default()),
            Box::new(PortalTool::default()),
            Box::new(LightTool::default()),
            Box::new(NoteTool::default()),
        ]
    }

    #[test]
    fn tools_taking_assets_name_their_library_category() {
        let categories: Vec<(String, String)> = tools()
            .iter()
            .filter(|t| !t.asset_category().is_empty())
            .map(|t| (t.name().to_string(), t.asset_category().to_string()))
            .collect();
        let expected = [
            ("Place", "objects"),
            ("Scatter", "objects"),
            ("Fill", "patterns"),
            ("Terrain", "terrain"),
            ("Path", "paths"),
            ("Wall", "walls"),
            ("Door", "portals"),
        ];
        assert_eq!(
            categories,
            expected.map(|(n, c)| (n.to_string(), c.to_string()))
        );
    }

    #[test]
    fn every_tool_has_an_icon_of_real_shapes() {
        for tool in tools() {
            let icon = tool.icon();
            assert!(icon.starts_with('M'), "{}: no icon", tool.name());
            // Zero-length segments ("dots") don't render in Slint's Path.
            for dot in ["h.01", "v.01", "h0", "v0"] {
                assert!(
                    !icon.contains(dot),
                    "{}: icon has a dot ({dot})",
                    tool.name()
                );
            }
        }
    }
}

#[cfg(test)]
mod touch_tests {
    use std::sync::Arc;

    use mapsloth_application::{
        ports::{AssetError, AssetImages, DecodedImage},
        testing::MemoryPrefabStore,
    };
    use mapsloth_domain::scene::ContentHash;

    use crate::testing::Harness;

    struct NoImages;

    impl AssetImages for NoImages {
        fn decode(&self, hash: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
            Err(AssetError::UnknownAsset(hash.clone()))
        }
    }

    /// Mouse and keyboard words a touch text must not use (ADR-0109).
    const MOUSE_WORDS: [&str; 12] = [
        "click",
        "Esc",
        "Enter",
        "Backspace",
        "Shift",
        "Ctrl",
        "Alt",
        "wheel",
        "on the right",
        "[ and ]",
        "PageUp",
        "right-click",
    ];

    /// The built-in tools' panels are worded for touch too.
    #[test]
    fn touch_panels_name_no_mouse_or_keys() {
        let mut h = Harness::new();
        h.touch = true;
        for tool in super::built_in(Arc::new(MemoryPrefabStore::default()), Arc::new(NoImages)) {
            // Its texts, ids and values as written: words with a space
            // after them, so ids don't count.
            let panel = format!("{:?}", tool.panel(&h.view()));
            for word in [
                "lick ", "drop ", "Drop ", "Ctrl", "Esc", "Enter", "Shift", "wheel", "[ and ]",
            ] {
                assert!(
                    !panel.contains(word),
                    "{}'s panel says “{word}” on touch: {panel}",
                    tool.name()
                );
            }
        }
    }

    /// Every built-in tool words its touch hint for touch: no clicks, keys
    /// or the wheel.
    #[test]
    fn touch_hints_name_no_mouse_or_keys() {
        let tools = super::built_in(Arc::new(MemoryPrefabStore::default()), Arc::new(NoImages));
        for tool in &tools {
            let hint = tool.touch_hint().to_lowercase();
            for word in MOUSE_WORDS {
                assert!(
                    !hint.contains(&word.to_lowercase()),
                    "{}'s touch hint says “{word}”: {}",
                    tool.name(),
                    tool.touch_hint()
                );
            }
        }
    }
}
