//! Android tablet spike: MapSloth on Slint's Android backend.
//!
//! The composition root for Android, like `mapsloth-app`'s `main.rs`:
//! the same adapters, with Android paths, no system keyring and no MCP
//! server.

#[cfg(target_os = "android")]
mod app {
    use std::{
        path::{Path, PathBuf},
        sync::Arc,
    };

    use mapsloth_adapter_assets::{AssetImageDecoder, SqliteAssetLibrary};
    use mapsloth_adapter_file::{
        FilePrefabStore, FileRecoveryStore, FileSceneRepository, FileSettingsStore,
    };
    use mapsloth_application::ports::{AssetImages, AssetLibrary, IdGenerator};
    use mapsloth_export_foundry::{FoundryExporter, FoundryVttLink};
    use mapsloth_export_image::PngExporter;
    use mapsloth_export_pdf::PdfPrintWriter;
    use mapsloth_export_uvtt::UvttExporter;
    use mapsloth_import_dungeondraft::DungeondraftImporter;
    use mapsloth_plugin_api::Exporter;
    use mapsloth_render::GlViewport;
    use mapsloth_ui_slint::{OpenLibrary, Services, run};

    /// The shared folder for maps and packs (read with All files access).
    pub const SHARED: &str = "/storage/emulated/0/Documents/MapSloth";

    struct RandomIdGenerator;

    impl IdGenerator for RandomIdGenerator {
        fn next_id(&mut self) -> u128 {
            uuid::Uuid::new_v4().as_u128()
        }
    }

    fn services(data: &Path) -> Result<Services, String> {
        let dir = data.join("assets");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let library = SqliteAssetLibrary::open(&dir)
            .map_err(|e| format!("asset library at {}: {e}", dir.display()))?;
        let images: Arc<dyn AssetImages> =
            Arc::new(AssetImageDecoder::open(&dir).map_err(|e| e.to_string())?);
        let exporters: Vec<Arc<dyn Exporter>> = vec![
            Arc::new(FoundryExporter),
            Arc::new(UvttExporter),
            Arc::new(PngExporter),
        ];
        let prefab_dir = data.join("prefabs");
        let owned = dir.clone();
        let open_library: OpenLibrary = Arc::new(move || {
            SqliteAssetLibrary::open(&owned).map(|l| Box::new(l) as Box<dyn AssetLibrary + Send>)
        });
        Ok(Services {
            repository: Box::new(FileSceneRepository),
            ids: Box::new(RandomIdGenerator),
            viewport: Box::new(GlViewport::default()),
            library: Box::new(library),
            images: images.clone(),
            open_library,
            recovery: Box::new(FileRecoveryStore::new(data.join("recovery"))),
            tools: mapsloth_tools::built_in(
                Arc::new(FilePrefabStore::new(prefab_dir.clone())),
                images,
            ),
            prefabs: Box::new(FilePrefabStore::new(prefab_dir)),
            services: Vec::new(),
            themes_dir: Some(data.join("themes")),
            importers: vec![Arc::new(DungeondraftImporter)],
            settings: Box::new(FileSettingsStore::new(data.join("settings.json"))),
            exporters,
            links: vec![Arc::new(FoundryVttLink)],
            secrets: None,
            printer: Arc::new(PdfPrintWriter),
        })
    }

    /// The first `.slothmap` in the shared folder, if any.
    fn sample_map() -> Option<PathBuf> {
        let mut maps: Vec<PathBuf> = std::fs::read_dir(SHARED)
            .ok()?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "slothmap"))
            .collect();
        maps.sort();
        maps.into_iter().next()
    }

    pub fn start(data: &Path) {
        let open = sample_map();
        log::info!("data dir {}, opening {open:?}", data.display());
        let result = services(data).and_then(|s| run(s, open));
        if let Err(e) = result {
            log::error!("MapSloth stopped: {e}");
        }
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("mapsloth"),
    );
    std::panic::set_hook(Box::new(|info| log::error!("panic: {info}")));
    log::info!("android_main started");
    let data = app
        .internal_data_path()
        .unwrap_or_else(|| std::path::PathBuf::from("/data/local/tmp/mapsloth"));
    slint::android::init(app).expect("Slint's Android backend");
    app::start(&data);
}
