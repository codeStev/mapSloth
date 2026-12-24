//! The Layer menu of tools whose art goes on the ground or a layer
//! (ADR-0123: Path, Liquid): the ground first, then the layers, top first
//! like the Layers list.

use mapsloth_domain::{
    id::{LayerId, SceneId},
    scene::Scene,
};
use mapsloth_plugin_api::Widget;

/// What the menu calls the ground.
const GROUND: &str = "Ground (above the floor layers)";

/// The layer chosen for new art and the map it was chosen in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ChosenLayer(Option<(SceneId, LayerId)>);

impl ChosenLayer {
    /// Chooses `layer` (`None`: the ground) in `scene`.
    pub(crate) fn choose(&mut self, scene: &Scene, layer: Option<LayerId>) {
        self.0 = layer.map(|l| (scene.id, l));
    }

    /// The layer new art goes on: the ground in another map, on another
    /// level or once the layer is gone.
    pub(crate) fn of(self, scene: &Scene) -> Option<LayerId> {
        self.0
            .filter(|(map, id)| *map == scene.id && scene.layer(*id).is_some())
            .map(|(_, id)| id)
    }
}

/// The menu `id` showing `layer`.
pub(crate) fn menu(id: &str, scene: &Scene, layer: Option<LayerId>) -> Widget {
    let names = scene.layers.iter().rev().map(|l| l.name.clone());
    Widget::Menu {
        id: id.into(),
        options: std::iter::once(GROUND.to_string()).chain(names).collect(),
        selected: layer
            .and_then(|id| scene.layers.iter().rev().position(|l| l.id == id))
            .map_or(0, |i| i + 1),
    }
}

/// What entry `index` of [`menu`] stands for: a layer, or the ground.
pub(crate) fn picked(scene: &Scene, index: usize) -> Option<LayerId> {
    let i = index.checked_sub(1)?;
    scene.layers.iter().rev().nth(i).map(|l| l.id)
}
