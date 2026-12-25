//! `cargo xtask mods`: builds the example mods in `mods/` for WebAssembly
//! and packs each into `mods/built/<name>.slothmod` (ADR-0134).

use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
    process::Command,
};

use wit_component::ComponentEncoder;
use zip::{CompressionMethod, DateTime, ZipWriter, write::SimpleFileOptions};

const TARGET: &str = "wasm32-unknown-unknown";

/// Builds all example mods; returns the files' names.
///
/// # Errors
///
/// If one doesn't build or its files can't be read or written.
pub fn build(root: &Path) -> Result<Vec<String>, String> {
    let dir = root.join("mods");
    let target = dir.join("target");
    let status = Command::new("cargo")
        .args(["build", "--release", "--locked", "--target", TARGET])
        .arg("--target-dir")
        .arg(&target)
        // The same bytes wherever the repository lies.
        .env(
            "RUSTFLAGS",
            format!("--remap-path-prefix={}=/mapsloth", root.display()),
        )
        .current_dir(&dir)
        .status()
        .map_err(|e| format!("running cargo: {e}"))?;
    if !status.success() {
        return Err("the example mods didn't build".into());
    }
    let built = dir.join("built");
    fs::create_dir_all(&built).map_err(|e| e.to_string())?;
    let mut names = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let folder = entry.map_err(|e| e.to_string())?.path();
        let manifest = folder.join("mod.json");
        if !manifest.is_file() {
            continue;
        }
        let name = folder
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("a mod's folder has no plain name")?;
        let module = target
            .join(TARGET)
            .join("release")
            .join(format!("{}.wasm", name.replace('-', "_")));
        let component = component(&module).map_err(|e| format!("{name}: {e}"))?;
        let manifest = fs::read(&manifest).map_err(|e| e.to_string())?;
        let file = format!("{name}.slothmod");
        fs::write(built.join(&file), pack(&manifest, &component)?).map_err(|e| e.to_string())?;
        names.push(file);
    }
    names.sort();
    Ok(names)
}

/// The module rustc wrote, as a component of the interface it was built for.
fn component(module: &Path) -> Result<Vec<u8>, String> {
    let bytes = fs::read(module).map_err(|e| format!("{}: {e}", module.display()))?;
    ComponentEncoder::default()
        .validate(true)
        .module(&bytes)
        .and_then(|encoder| encoder.encode())
        .map_err(|e| format!("{e:#}"))
}

/// The `.slothmod`: a zip of `mod.json` and `mod.wasm`.
fn pack(manifest: &[u8], component: &[u8]) -> Result<Vec<u8>, String> {
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(DateTime::default());
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in [("mod.json", manifest), ("mod.wasm", component)] {
        zip.start_file(name, options).map_err(|e| e.to_string())?;
        zip.write_all(bytes).map_err(|e| e.to_string())?;
    }
    zip.finish()
        .map(Cursor::into_inner)
        .map_err(|e| e.to_string())
}
