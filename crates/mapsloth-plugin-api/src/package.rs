//! Packaging the maps of a collection as one file a VTT installs
//! (ADR-0132).

use std::{collections::HashSet, path::Path, sync::Arc};

use mapsloth_application::{
    bake::BakeError,
    ports::{AssetImages, AssetLookup},
    progress::Cancelled,
};
use mapsloth_domain::{id::SceneId, scene::Scene};

use crate::{
    BakedMap, ExportError, Exporter, ImageFormat,
    export::{bake_for, make_folder_of},
};

/// Writes many maps as one package, e.g. a module of a VTT. Named
/// `*MapPackager`.
pub trait MapPackager: Send + Sync {
    /// Display name, e.g. `Foundry VTT module`.
    fn name(&self) -> &str;

    /// File extension, without the dot.
    fn extension(&self) -> &str;

    /// The format of a single map: it says how maps are baked.
    fn exporter(&self) -> &dyn Exporter;

    /// The same with images in `images`.
    fn with_images(&self, images: ImageFormat) -> Arc<dyn MapPackager>;

    /// Starts the package `about` at `path`; its folder is there. Nothing
    /// is at `path` before [`MapPackage::finish`].
    fn start(&self, about: &PackageInfo, path: &Path) -> Result<Box<dyn MapPackage>, ExportError>;
}

/// What a package says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageInfo {
    /// Stays the same when the collection is packaged again.
    pub id: u128,
    /// The collection's name.
    pub name: String,
}

/// A map for a package.
#[derive(Debug)]
pub struct PackagedMap<'a> {
    /// The categories it is in, outermost first (not the collection).
    pub categories: &'a [String],
    /// The map, with an id no other map of the package has.
    pub scene: &'a Scene,
    /// It, baked for [`MapPackager::exporter`].
    pub baked: &'a BakedMap,
}

/// A package being written. Dropped unfinished, it leaves nothing.
pub trait MapPackage {
    /// Adds a map.
    fn add(&mut self, map: &PackagedMap) -> Result<(), ExportError>;

    /// Completes the file.
    fn finish(self: Box<Self>) -> Result<(), ExportError>;
}

/// A map to package: where it is in the collection and how to get it.
pub struct MapSource<'a> {
    /// The categories it is in, outermost first (not the collection).
    pub categories: Vec<String>,
    /// Its name, for messages.
    pub name: String,
    /// Reads it; maps are read one at a time.
    pub load: Box<dyn FnOnce() -> Result<Scene, String> + 'a>,
}

/// A packaging to run, with what it works with.
pub struct PackageJob<'a> {
    /// Writes the package.
    pub packager: &'a dyn MapPackager,
    /// The assets' sizes and kinds.
    pub assets: &'a dyn AssetLookup,
    /// The assets' images.
    pub images: &'a dyn AssetImages,
    /// The resolution.
    pub pixels_per_cell: u32,
}

/// What a packaging wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Packaged {
    /// How many maps are in the package.
    pub maps: usize,
    /// How many assets couldn't be decoded and were left out.
    pub missing: usize,
}

impl PackageJob<'_> {
    /// Bakes `maps` one after the other into a package at `path`, calling
    /// `progress(done, name)` before each;
    /// stopped by it, nothing is written. Replaces what is there: ask
    /// first.
    pub fn run(
        &self,
        about: &PackageInfo,
        path: &Path,
        maps: Vec<MapSource>,
        progress: &mut dyn FnMut(usize, &str) -> Result<(), Cancelled>,
    ) -> Result<Packaged, ExportError> {
        make_folder_of(path)?;
        let mut package = self.packager.start(about, path)?;
        let mut ids = HashSet::new();
        let mut missing = HashSet::new();
        let count = maps.len();
        for (done, map) in maps.into_iter().enumerate() {
            progress(done, &map.name)?;
            let failed = |e: String| ExportError::Bake(format!("{}: {e}", map.name));
            let mut scene = (map.load)().map_err(failed)?;
            // A file copied outside MapSloth has its original's id.
            while !ids.insert(scene.id) {
                scene.id = SceneId(scene.id.0.wrapping_add(1));
            }
            let baked = bake_for(
                self.packager.exporter(),
                &scene,
                self.assets,
                self.images,
                self.pixels_per_cell,
                &mut |_, _| progress(done, &map.name),
            )
            .map_err(|e| match e {
                BakeError::Cancelled => ExportError::Cancelled,
                e => failed(e.to_string()),
            })?;
            missing.extend(baked.missing.iter().cloned());
            package.add(&PackagedMap {
                categories: &map.categories,
                scene: &scene,
                baked: &baked,
            })?;
        }
        package.finish()?;
        Ok(Packaged {
            maps: count,
            missing: missing.len(),
        })
    }
}
