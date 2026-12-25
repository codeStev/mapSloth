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

    pub trait RecoveryStore {}

    /// naming assert_8: a RecoveryStore not named *RecoveryStore.
    pub struct Backups;
    impl RecoveryStore for Backups {}

    pub trait PrefabStore {}

    /// naming assert_9: a PrefabStore not named *PrefabStore.
    pub struct Stamps;
    impl PrefabStore for Stamps {}

    pub trait CollectionStore {}

    /// naming assert_13: a CollectionStore not named *CollectionStore.
    pub struct Campaigns;
    impl CollectionStore for Campaigns {}
}

pub mod settings {
    pub trait SettingsStore {}

    /// naming assert_10: a SettingsStore not named *SettingsStore.
    pub struct Preferences;
    impl SettingsStore for Preferences {}
}

pub mod secrets {
    pub trait SecretStore {}

    /// naming assert_14: a SecretStore not named *SecretStore.
    pub struct Keys;
    impl SecretStore for Keys {}
}

pub mod pack_builder {
    pub trait PackBuilder {}

    /// naming assert_15: a PackBuilder not named *PackBuilder.
    pub struct Workbench;
    impl PackBuilder for Workbench {}
}
