//! `.slothmod` files: a zip with `mod.json` and `mod.wasm`.

use std::{
    fs::File,
    io::{Read, Seek},
    path::Path,
};

use mapsloth_plugin_api::{Capability, ModError, ModInfo};
use serde::Deserialize;
use zip::ZipArchive;

/// The extension of mod files, without the dot.
pub const EXTENSION: &str = "slothmod";

/// The interface's major version this runtime speaks.
const API: u32 = 1;

/// More than any mod needs; keeps a broken file from filling the memory.
const LARGEST_MANIFEST: u64 = 64 * 1024;
const LARGEST_CODE: u64 = 64 * 1024 * 1024;

#[derive(Deserialize)]
struct Manifest {
    id: String,
    name: String,
    version: String,
    /// Major version of `mapsloth:mods` it is written against.
    api: u32,
    #[serde(default)]
    author: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    capabilities: Vec<String>,
}

fn invalid(e: impl ToString) -> ModError {
    ModError::Invalid(e.to_string())
}

/// Whether `id` can name a mod (and its file).
pub fn valid_id(id: &str) -> bool {
    let first = id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
    let allowed = |c: char| c.is_ascii_alphanumeric() || ".-_".contains(c);
    first && id.len() <= 100 && id.chars().all(allowed)
}

fn entry<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    name: &str,
    largest: u64,
) -> Result<Vec<u8>, ModError> {
    let file = zip
        .by_name(name)
        .map_err(|_| invalid(format!("it has no {name}")))?;
    let mut bytes = Vec::new();
    // The size the zip states may be wrong: count what really comes.
    file.take(largest + 1)
        .read_to_end(&mut bytes)
        .map_err(invalid)?;
    if bytes.len() as u64 > largest {
        return Err(invalid(format!("its {name} is too large")));
    }
    Ok(bytes)
}

fn open(path: &Path) -> Result<ZipArchive<File>, ModError> {
    let file = File::open(path).map_err(|e| ModError::Io(e.to_string()))?;
    ZipArchive::new(file).map_err(invalid)
}

fn manifest(zip: &mut ZipArchive<File>) -> Result<ModInfo, ModError> {
    let bytes = entry(zip, "mod.json", LARGEST_MANIFEST)?;
    let m: Manifest = serde_json::from_slice(&bytes).map_err(invalid)?;
    if !valid_id(&m.id) {
        return Err(invalid(format!("its id {:?} can't be used", m.id)));
    }
    if m.api != API {
        return Err(invalid(format!(
            "it is written for version {} of the mod interface, this is version {API}",
            m.api
        )));
    }
    let mut capabilities = m
        .capabilities
        .iter()
        .map(|key| {
            Capability::from_key(key).ok_or_else(|| {
                invalid(format!("it wants {key:?}, which this version doesn't know"))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    capabilities.sort();
    capabilities.dedup();
    Ok(ModInfo {
        name: if m.name.trim().is_empty() {
            m.id.clone()
        } else {
            m.name
        },
        id: m.id,
        version: m.version,
        author: m.author,
        description: m.description,
        capabilities,
    })
}

/// What the mod file at `path` says about itself.
pub fn info(path: &Path) -> Result<ModInfo, ModError> {
    manifest(&mut open(path)?)
}

/// The mod file at `path`: what it says about itself, and its code.
pub fn read(path: &Path) -> Result<(ModInfo, Vec<u8>), ModError> {
    let mut zip = open(path)?;
    Ok((
        manifest(&mut zip)?,
        entry(&mut zip, "mod.wasm", LARGEST_CODE)?,
    ))
}
