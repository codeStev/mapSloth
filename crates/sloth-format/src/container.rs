//! The `.slothmap` zip container: `map.json` plus optional regenerable
//! content (`cache/`). Assets are never embedded (ADR-0008).

use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, Write},
    path::Path,
};

use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{FormatError, MapDocument, version};

const MANIFEST: &str = "map.json";

/// Reads and migrates the manifest of a `.slothmap` container.
pub fn read_map(reader: impl Read + Seek) -> Result<MapDocument, FormatError> {
    let mut archive = ZipArchive::new(reader)?;
    let mut json = Vec::new();
    archive.by_name(MANIFEST)?.read_to_end(&mut json)?;
    let raw: serde_json::Value = serde_json::from_slice(&json)?;
    Ok(serde_json::from_value(version::migrate(raw)?)?)
}

/// Writes a `.slothmap` container holding `doc` as `map.json`.
pub fn write_map(writer: impl Write + Seek, doc: &MapDocument) -> Result<(), FormatError> {
    let mut zip = ZipWriter::new(writer);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file(MANIFEST, options)?;
    serde_json::to_writer_pretty(&mut zip, doc)?;
    zip.finish()?;
    Ok(())
}

/// Reads a `.slothmap` file.
pub fn read_map_file(path: &Path) -> Result<MapDocument, FormatError> {
    read_map(BufReader::new(File::open(path)?))
}

/// Writes a `.slothmap` file atomically: a temporary file next to `path` is
/// renamed over it only after it was written completely.
pub fn write_map_file(path: &Path, doc: &MapDocument) -> Result<(), FormatError> {
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    let result = (|| {
        let file = File::create(&tmp)?;
        let mut writer = BufWriter::new(file);
        write_map(&mut writer, doc)?;
        writer
            .into_inner()
            .map_err(|e| e.into_error())?
            .sync_all()?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}
