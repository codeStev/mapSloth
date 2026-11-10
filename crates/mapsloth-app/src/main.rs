//! MapSloth application binary: composition root wiring adapters to ports.
//!
//! Usage: `mapsloth-app [map.slothmap]`

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
};

use mapsloth_adapter_assets::{AssetImageDecoder, SqliteAssetLibrary};
use mapsloth_adapter_file::FileSceneRepository;
use mapsloth_application::ports::{AssetLibrary, IdGenerator};
use mapsloth_export_foundry::FoundryExporter;
use mapsloth_export_image::PngExporter;
use mapsloth_export_uvtt::UvttExporter;
use mapsloth_render::GlViewport;
use mapsloth_ui_slint::{OpenLibrary, Services, run};
use uuid::Uuid;

/// Random UUIDv4 ids for everything created in the app.
struct RandomIdGenerator;

impl IdGenerator for RandomIdGenerator {
    fn next_id(&mut self) -> u128 {
        Uuid::new_v4().as_u128()
    }
}

/// Where the asset library lives: `$XDG_DATA_HOME/mapsloth/assets` (or
/// `~/.local/share/…`) on Linux, `%APPDATA%\MapSloth\assets` on Windows,
/// `~/Library/Application Support/MapSloth/assets` on macOS.
/// `MAPSLOTH_ASSETS_DIR` overrides it (testing, portable setups).
fn library_dir() -> PathBuf {
    let env = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if let Some(dir) = env("MAPSLOTH_ASSETS_DIR") {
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
        .join("assets")
}

/// All ports wired to their adapters, with the asset library in `dir`.
fn services(dir: &Path) -> Result<Services, String> {
    let library = SqliteAssetLibrary::open(dir)
        .map_err(|e| format!("asset library at {}: {e}", dir.display()))?;
    let images = AssetImageDecoder::open(dir).map_err(|e| e.to_string())?;
    let owned = dir.to_path_buf();
    let open_library: OpenLibrary = Arc::new(move || {
        SqliteAssetLibrary::open(&owned).map(|l| Box::new(l) as Box<dyn AssetLibrary + Send>)
    });
    Ok(Services {
        repository: Box::new(FileSceneRepository),
        ids: Box::new(RandomIdGenerator),
        viewport: Box::new(GlViewport::default()),
        library: Box::new(library),
        images: Arc::new(images),
        open_library,
        exporters: vec![
            Arc::new(UvttExporter),
            Arc::new(FoundryExporter),
            Arc::new(PngExporter),
        ],
    })
}

fn main() -> ExitCode {
    let open = std::env::args_os().nth(1).map(PathBuf::from);
    let result = services(&library_dir()).and_then(|services| run(services, open));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mapsloth: {e}");
            ExitCode::FAILURE
        }
    }
}
