//! MapSloth application binary: composition root wiring adapters to ports.
//!
//! Usage: `mapsloth-app [map.slothmap]`, or `mapsloth-app --mcp-stdio` to
//! bridge an MCP client on stdin/stdout to the running app (ADR-0040).

// Release builds on Windows open no console window next to the app
// (errors still show in dialogs).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
};

use mapsloth_adapter_assets::{AssetImageDecoder, SqliteAssetLibrary};
use mapsloth_adapter_file::{
    FilePrefabStore, FileRecoveryStore, FileSceneRepository, FileSettingsStore, SystemSecretStore,
};
use mapsloth_application::{
    ports::{AssetImages, AssetLibrary, IdGenerator},
    settings::SettingsStore,
};
use mapsloth_export_foundry::{FoundryExporter, FoundryVttLink};
use mapsloth_export_image::PngExporter;
use mapsloth_export_pdf::PdfPrintWriter;
use mapsloth_export_uvtt::UvttExporter;
use mapsloth_import_dungeondraft::DungeondraftImporter;
use mapsloth_mcp::{McpService, Ports, SERVICE_ID, configured_url, run_stdio_bridge};
use mapsloth_plugin_api::Exporter;
use mapsloth_render::GlViewport;
use mapsloth_ui_slint::{OpenLibrary, Services, run, startup_error};
use uuid::Uuid;

/// Random UUIDv4 ids for everything created in the app.
struct RandomIdGenerator;

impl IdGenerator for RandomIdGenerator {
    fn next_id(&mut self) -> u128 {
        Uuid::new_v4().as_u128()
    }
}

fn env(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Where the asset library lives: `<data dir>/assets`.
/// `MAPSLOTH_ASSETS_DIR` overrides it (testing, portable setups).
fn library_dir() -> PathBuf {
    env("MAPSLOTH_ASSETS_DIR").unwrap_or_else(|| data_dir().join("assets"))
}

/// MapSloth's data directory: `$XDG_DATA_HOME/mapsloth` (or
/// `~/.local/share/…`) on Linux, `%APPDATA%\MapSloth` on Windows,
/// `~/Library/Application Support/MapSloth` on macOS.
/// `MAPSLOTH_DATA_DIR` overrides it.
fn data_dir() -> PathBuf {
    if let Some(dir) = env("MAPSLOTH_DATA_DIR") {
        return dir;
    }
    let base = if cfg!(windows) {
        env("APPDATA").map(|p| p.join("MapSloth"))
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support/MapSloth"))
    } else {
        env("XDG_DATA_HOME")
            .or_else(|| env("HOME").map(|h| h.join(".local/share")))
            .map(|p| p.join("mapsloth"))
    };
    base.unwrap_or_else(|| PathBuf::from(".mapsloth"))
}

/// Where settings live: `$XDG_CONFIG_HOME/mapsloth` (or `~/.config/…`) on
/// Linux, `%APPDATA%\MapSloth` on Windows, `~/Library/Preferences/MapSloth`
/// on macOS. `MAPSLOTH_CONFIG_DIR` overrides it.
fn config_dir() -> PathBuf {
    if let Some(dir) = env("MAPSLOTH_CONFIG_DIR") {
        return dir;
    }
    let base = if cfg!(windows) {
        env("APPDATA").map(|p| p.join("MapSloth"))
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Preferences/MapSloth"))
    } else {
        env("XDG_CONFIG_HOME")
            .or_else(|| env("HOME").map(|h| h.join(".config")))
            .map(|p| p.join("mapsloth"))
    };
    base.unwrap_or_else(|| PathBuf::from(".mapsloth"))
}

/// All ports wired to their adapters, with the asset library in `dir`.
fn services(dir: &Path) -> Result<Services, String> {
    let library = SqliteAssetLibrary::open(dir)
        .map_err(|e| format!("asset library at {}: {e}", dir.display()))?;
    let images: Arc<dyn AssetImages> =
        Arc::new(AssetImageDecoder::open(dir).map_err(|e| e.to_string())?);
    // The first one is the export dialog's default.
    let exporters: Vec<Arc<dyn Exporter>> = vec![
        Arc::new(FoundryExporter),
        Arc::new(UvttExporter),
        Arc::new(PngExporter),
    ];
    let prefab_dir = data_dir().join("prefabs");
    let mcp = McpService::new(Ports {
        images: images.clone(),
        prefabs: Box::new(FilePrefabStore::new(prefab_dir.clone())),
        exporters: exporters.clone(),
        maps: Arc::new(FileSceneRepository),
    });
    let owned = dir.to_path_buf();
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
        recovery: Box::new(FileRecoveryStore::new(data_dir().join("recovery"))),
        tools: mapsloth_tools::built_in(Box::new(FilePrefabStore::new(prefab_dir.clone())), images),
        prefabs: Box::new(FilePrefabStore::new(prefab_dir)),
        services: vec![Box::new(mcp)],
        themes_dir: Some(config_dir().join("themes")),
        importers: vec![Arc::new(DungeondraftImporter)],
        settings: Box::new(settings_store()),
        exporters,
        links: vec![Arc::new(FoundryVttLink)],
        secrets: Some(Arc::new(SystemSecretStore::new(config_dir()))),
        printer: Arc::new(PdfPrintWriter),
    })
}

fn settings_store() -> FileSettingsStore {
    FileSettingsStore::new(config_dir().join("settings.json"))
}

/// Bridges stdio to the app's MCP server, on the port from the settings.
fn mcp_stdio() -> ExitCode {
    let settings = settings_store().load().ok();
    let options = settings.as_ref().and_then(|s| s.services.get(SERVICE_ID));
    match run_stdio_bridge(configured_url(options)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mapsloth: {e}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--mcp-stdio")
    {
        return mcp_stdio();
    }
    let open = std::env::args_os().nth(1).map(PathBuf::from);
    let result = services(&library_dir()).and_then(|services| run(services, open));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mapsloth: {e}");
            startup_error(&e);
            ExitCode::FAILURE
        }
    }
}
