#![allow(dead_code, missing_docs, unused_imports)]
//! Violates hexagonal assert_2 and external-libraries assert_1.
use glow as _;
use mapsloth_plugin_api as _;

pub mod ports {
    pub trait SceneRepository {}

    /// naming assert_2: a SceneRepository not named *SceneRepository.
    pub struct FileStore;
    impl SceneRepository for FileStore {}

    pub trait AssetLibrary {}

    /// naming assert_3: an AssetLibrary not named *AssetLibrary.
    pub struct Catalog;
    impl AssetLibrary for Catalog {}
}
