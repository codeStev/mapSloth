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
    /// The facts `assets` knows about everything `scene`'s current level shows.
    pub fn of(scene: &Scene, assets: &dyn AssetLookup) -> Self {
        let hashes = scene
            .objects
            .iter()
            .map(|o| &o.asset)
            .chain(scene.fills.iter().map(|f| &f.texture))
            .chain(scene.paths.iter().map(|p| &p.texture))
            .chain(scene.terrain.iter().flat_map(|t| t.slots.iter().flatten()));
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
