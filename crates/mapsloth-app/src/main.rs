//! MapSloth application binary: composition root wiring adapters to ports.
//!
//! Usage: `mapsloth-app [map.slothmap]`, or `mapsloth-app --mcp-stdio` to
//! bridge an MCP client on stdin/stdout to the running app (ADR-0040).

// Release builds on Windows open no console window next to the app
// (errors still show in dialogs).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::{path::PathBuf, process::ExitCode, sync::Arc};

use mapsloth_adapter_file::{FilePrefabStore, FileSceneRepository, SystemSecretStore};
use mapsloth_application::settings::SettingsStore;
use mapsloth_mcp::{McpService, Ports, SERVICE_ID, configured_url, run_stdio_bridge};
use mapsloth_render::GlViewport;
use mapsloth_ui_slint::{Services, run, startup_error};
use mapsloth_wiring::{Dirs, Files, Wired, settings_store, wire};

fn env(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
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

/// The desktop's directories: the asset library in `<data dir>/assets`
/// unless `MAPSLOTH_ASSETS_DIR` says otherwise (testing, portable setups).
fn dirs() -> Dirs {
    let data = data_dir();
    Dirs {
        assets: env("MAPSLOTH_ASSETS_DIR").unwrap_or_else(|| data.join("assets")),
        mods: data.join("mods"),
        data,
        config: config_dir(),
    }
}

/// The shared wiring plus the desktop's own pieces: the MCP server, the
/// system's password store, the user's themes.
fn services(dirs: &Dirs) -> Result<Services, String> {
    let Wired {
        repository,
        ids,
        library,
        images,
        open_library,
        exporters,
        recovery,
        collections,
        packs,
        mods,
        settings,
        importers,
        tools,
        prefabs,
        links,
        printer,
        packager,
    } = wire(dirs, None, Files::default())?;
    let mcp = McpService::new(Ports {
        images: Arc::clone(&images),
        prefabs: Box::new(FilePrefabStore::new(dirs.prefabs())),
        exporters: exporters.clone(),
        printer: Arc::clone(&printer),
        maps: Arc::new(FileSceneRepository),
    });
    Ok(Services {
        repository,
        ids,
        viewport: Box::new(GlViewport::default()),
        library,
        images,
        open_library,
        recovery,
        collections,
        packs,
        mods,
        tools,
        prefabs,
        services: vec![Box::new(mcp)],
        themes_dir: Some(dirs.config.join("themes")),
        importers,
        settings,
        exporters,
        links,
        secrets: Some(Arc::new(SystemSecretStore::new(dirs.config.clone()))),
        printer,
        packager,
    })
}

/// Bridges stdio to the app's MCP server, on the port from the settings.
fn mcp_stdio() -> ExitCode {
    let settings = settings_store(&dirs()).load().ok();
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
    let result = services(&dirs()).and_then(|services| run(services, open));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mapsloth: {e}");
            startup_error(&e);
            ExitCode::FAILURE
        }
    }
}
