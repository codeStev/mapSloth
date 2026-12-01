//! What a bake needs from the app, copied on its main thread so the bake
//! itself can run on the server's threads (screenshots never freeze the UI).

use std::{collections::HashMap, sync::Arc};

use mapsloth_application::ports::{AssetLookup, DecodedImage};
use mapsloth_domain::{
    geometry::Point,
    scene::{ContentHash, PLACEHOLDER_SIZE, Scene},
};

/// Size and colourability of the assets a scene uses.
pub struct AssetFacts(HashMap<ContentHash, (Point, bool)>);

impl AssetFacts {
    /// The facts `assets` knows about everything `scene` shows, on every level.
    pub fn of(scene: &Scene, assets: &dyn AssetLookup) -> Self {
        let others = scene.other_levels.iter();
        let hashes = scene
            .objects
            .iter()
            .chain(others.clone().flat_map(|l| &l.objects))
            .map(|o| &o.asset)
            .chain(scene.fills.iter().map(|f| &f.texture))
            .chain(others.clone().flat_map(|l| &l.fills).map(|f| &f.texture))
            .chain(scene.walls.iter().filter_map(|w| w.style.as_ref()))
            .chain(scene.paths.iter().map(|p| &p.texture))
            .chain(others.clone().flat_map(|l| &l.paths).map(|p| &p.texture))
            .chain(
                scene
                    .terrain
                    .iter()
                    .chain(scene.paints.iter().map(|p| &p.terrain))
                    .chain(others.clone().flat_map(|l| &l.terrain))
                    .chain(others.flat_map(|l| &l.paints).map(|p| &p.terrain))
                    .flat_map(|t| t.slots.iter().flatten()),
            );
        let mut facts = HashMap::new();
        for hash in hashes {
            facts
                .entry(hash.clone())
                .or_insert_with(|| (assets.base_size(hash), assets.colorable(hash)));
        }
        Self(facts)
    }
}

impl AssetLookup for AssetFacts {
    fn base_size(&self, hash: &ContentHash) -> Point {
        self.0.get(hash).map_or(PLACEHOLDER_SIZE, |f| f.0)
    }

    fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
        None
    }

    fn colorable(&self, hash: &ContentHash) -> bool {
        self.0.get(hash).is_some_and(|f| f.1)
    }
}
