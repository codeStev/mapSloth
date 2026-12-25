//! The wiring both composition roots share (ADR-0100): which adapter
//! stands behind which port. A platform hands over its directories and its
//! own pieces (secret store, service plugins, viewport); the rest is the
//! same everywhere.

use std::{path::PathBuf, sync::Arc};

use mapsloth_adapter_assets::{AssetImageDecoder, FilePackBuilder, SqliteAssetLibrary};
pub use mapsloth_adapter_assets::{Files, RemoteFiles};
use mapsloth_adapter_file::{
    FileCollectionStore, FilePrefabStore, FileRecoveryStore, FileSceneRepository, FileSettingsStore,
};
use mapsloth_application::{
    pack_builder::PackBuilder,
    ports::{
        AssetImages, AssetLibrary, CollectionStore, IdGenerator, PrefabStore, RecoveryStore,
        SceneRepository,
    },
    settings::SettingsStore,
};
pub use mapsloth_export_foundry::Roots;
use mapsloth_export_foundry::{FoundryExporter, FoundryMapPackager, FoundryVttLink};
use mapsloth_export_image::ImageExporter;
use mapsloth_export_pdf::PdfPrintWriter;
use mapsloth_export_uvtt::UvttExporter;
use mapsloth_import_dungeondraft::DungeondraftImporter;
use mapsloth_mods::WasmModRuntime;
use mapsloth_plugin_api::{
    Exporter, Importer, MapPackager, ModRuntime, PrintWriter, Tool, VttLink,
};
use mapsloth_session::OpenLibrary;
use uuid::Uuid;

/// Where a platform keeps MapSloth's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dirs {
    /// Data: stamps in `prefabs/`, autosave copies in `recovery/`.
    pub data: PathBuf,
    /// Settings (`settings.json`), themes, connection keys.
    pub config: PathBuf,
    /// The asset library's index.
    pub assets: PathBuf,
}

impl Dirs {
    /// Where the stamps are saved (ADR-0034).
    pub fn prefabs(&self) -> PathBuf {
        self.data.join("prefabs")
    }

    /// The installed mods.
    fn mods(&self) -> PathBuf {
        self.data.join("mods")
    }

    /// Where autosave keeps its recovery copies (ADR-0029).
    pub fn recovery(&self) -> PathBuf {
        self.data.join("recovery")
    }

    /// The settings file.
    pub fn settings(&self) -> PathBuf {
        self.config.join("settings.json")
    }
}

/// Random UUIDv4 ids for everything created in the app.
pub struct RandomIdGenerator;

impl IdGenerator for RandomIdGenerator {
    fn next_id(&mut self) -> u128 {
        Uuid::new_v4().as_u128()
    }
}

/// The ports, each with its adapter.
pub struct Wired {
    /// Where maps are loaded from and saved to.
    pub repository: Arc<dyn SceneRepository>,
    /// Source of new ids.
    pub ids: Box<dyn IdGenerator>,
    /// The asset library.
    pub library: Box<dyn AssetLibrary>,
    /// Decodes asset images.
    pub images: Arc<dyn AssetImages>,
    /// Opens the library again, for background jobs.
    pub open_library: OpenLibrary,
    /// Export formats (the first is the export dialog's default).
    pub exporters: Vec<Arc<dyn Exporter>>,
    /// Keeps autosave recovery copies.
    pub recovery: Box<dyn RecoveryStore>,
    /// Keeps map collections.
    pub collections: Arc<dyn CollectionStore>,
    /// Builds asset packs.
    pub packs: Arc<dyn PackBuilder>,
    /// Keeps and runs mods (ADR-0134).
    pub mods: Arc<dyn ModRuntime>,
    /// Keeps user settings.
    pub settings: Box<dyn SettingsStore>,
    /// Map formats of other tools that open as new maps.
    pub importers: Vec<Arc<dyn Importer>>,
    /// The editing tools (ADR-0036).
    pub tools: Vec<Box<dyn Tool>>,
    /// The saved stamps.
    pub prefabs: Box<dyn PrefabStore>,
    /// Running VTTs a map can be sent to.
    pub links: Vec<Arc<dyn VttLink>>,
    /// Writes printed posters.
    pub printer: Arc<dyn PrintWriter>,
    /// Writes map collections for a VTT (ADR-0132).
    pub packager: Arc<dyn MapPackager>,
}

/// The settings store in `dirs` (also read before anything else is wired,
/// e.g. by the desktop's MCP bridge).
pub fn settings_store(dirs: &Dirs) -> FileSettingsStore {
    FileSettingsStore::new(dirs.settings())
}

/// Wires every port to its adapter, with the files in `dirs`. VTT links
/// trust `roots`, or whatever the system's verifier does (ADR-0111). Packs
/// are read from `files` (ADR-0116).
pub fn wire(dirs: &Dirs, roots: Option<Roots>, files: Files) -> Result<Wired, String> {
    let assets = dirs.assets.clone();
    let library = SqliteAssetLibrary::open_with(&assets, files.clone())
        .map_err(|e| format!("asset library at {}: {e}", assets.display()))?;
    let images: Arc<dyn AssetImages> =
        Arc::new(AssetImageDecoder::open_with(&assets, files.clone()).map_err(|e| e.to_string())?);
    let exporters: Vec<Arc<dyn Exporter>> = vec![
        Arc::new(FoundryExporter::default()),
        Arc::new(UvttExporter::default()),
        Arc::new(ImageExporter::default()),
    ];
    let open_library: OpenLibrary = Arc::new(move || {
        SqliteAssetLibrary::open_with(&assets, files.clone())
            .map(|l| Box::new(l) as Box<dyn AssetLibrary + Send>)
    });
    let prefabs = dirs.prefabs();
    // Android's processes don't share their signal handlers and code
    // memory well with a compiler's: mods are interpreted there.
    let runtime = if cfg!(target_os = "android") {
        WasmModRuntime::interpreting
    } else {
        WasmModRuntime::new
    };
    let mods = runtime(
        dirs.mods(),
        Arc::clone(&open_library),
        Arc::new(|| Box::new(RandomIdGenerator)),
    )?;
    Ok(Wired {
        repository: Arc::new(FileSceneRepository),
        ids: Box::new(RandomIdGenerator),
        library: Box::new(library),
        tools: mapsloth_tools::built_in(
            Arc::new(FilePrefabStore::new(prefabs.clone())),
            Arc::clone(&images),
        ),
        images,
        open_library,
        exporters,
        recovery: Box::new(FileRecoveryStore::new(dirs.recovery())),
        collections: Arc::new(FileCollectionStore),
        packs: Arc::new(FilePackBuilder),
        mods: Arc::new(mods),
        settings: Box::new(settings_store(dirs)),
        importers: vec![Arc::new(DungeondraftImporter)],
        prefabs: Box::new(FilePrefabStore::new(prefabs)),
        links: vec![Arc::new(
            roots.map_or_else(FoundryVttLink::default, FoundryVttLink::with_roots),
        )],
        printer: Arc::new(PdfPrintWriter),
        packager: Arc::new(FoundryMapPackager::default()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs(root: &std::path::Path) -> Dirs {
        Dirs {
            data: root.join("data"),
            config: root.join("config"),
            assets: root.join("data/assets"),
        }
    }

    #[test]
    fn everything_is_wired_from_the_platforms_directories() {
        let root = tempfile::tempdir().unwrap();
        let dirs = dirs(root.path());
        let mut wired = wire(&dirs, None, Files::default()).unwrap();
        assert_eq!(wired.library.count(&Default::default()).unwrap(), 0);
        assert!((wired.open_library)().is_ok(), "opens again for jobs");
        assert_eq!(
            wired.exporters[0].name(),
            FoundryExporter::default().name(),
            "the default"
        );
        assert!(!wired.tools.is_empty());
        assert_ne!(wired.ids.next_id(), wired.ids.next_id());
        assert!(wired.prefabs.list().unwrap().is_empty());
        assert_eq!(dirs.prefabs(), root.path().join("data/prefabs"));
        assert!(wired.mods.installed().is_empty());
        assert_eq!(dirs.mods(), root.path().join("data/mods"));
        assert_eq!(dirs.recovery(), root.path().join("data/recovery"));
        assert_eq!(dirs.settings(), root.path().join("config/settings.json"));
    }

    #[test]
    fn an_unusable_asset_directory_is_reported() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("not-a-dir");
        std::fs::write(&file, b"x").unwrap();
        let mut dirs = dirs(root.path());
        dirs.assets = file.join("assets");
        let err = wire(&dirs, None, Files::default()).err().unwrap();
        assert!(err.starts_with("asset library at"), "{err}");
    }
}
