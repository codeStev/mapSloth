//! The `.slothmap` zip container: `map.json` plus optional regenerable
//! content (`cache/`). Assets are never embedded (ADR-0008).

use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, Write},
    path::Path,
};

use serde_json::Value;
use zip::{CompressionMethod, ZipArchive, ZipWriter, result::ZipError, write::SimpleFileOptions};

use crate::{FormatError, MapDocument, version};

const MANIFEST: &str = "map.json";

/// Largest `map.json` that is read (unpacked): 4 GiB. Above any real map
/// (the largest terrain, 1000 × 1000 cells with 32 slots, is about 0.7 GiB
/// of base64 per level); it keeps a damaged or hostile archive from
/// unpacking without end.
pub const MAX_MANIFEST_BYTES: u64 = 1 << 32;

/// Reads and migrates the manifest of a `.slothmap` container.
pub fn read_map(reader: impl Read + Seek) -> Result<MapDocument, FormatError> {
    read_map_up_to(reader, MAX_MANIFEST_BYTES)
}

fn read_map_up_to(reader: impl Read + Seek, limit: u64) -> Result<MapDocument, FormatError> {
    let raw = read_manifest(reader, MANIFEST, limit)?;
    Ok(serde_json::from_value(version::migrate(raw)?)?)
}

/// Reads the JSON file `name` of a zip container, up to `limit` bytes.
pub(crate) fn read_manifest(
    reader: impl Read + Seek,
    name: &'static str,
    limit: u64,
) -> Result<Value, FormatError> {
    let mut archive = ZipArchive::new(reader)?;
    let mut json = Vec::new();
    // One byte more than allowed tells "at the limit" from "over it".
    archive
        .by_name(name)
        .map_err(|e| match e {
            ZipError::FileNotFound => FormatError::MissingManifest(name),
            other => other.into(),
        })?
        .take(limit.saturating_add(1))
        .read_to_end(&mut json)?;
    if json.len() as u64 > limit {
        return Err(FormatError::TooLarge(limit));
    }
    Ok(serde_json::from_slice(&json)?)
}

/// Writes a zip container holding `json` as its file `name`.
pub(crate) fn write_manifest(
    writer: impl Write + Seek,
    name: &str,
    json: &[u8],
) -> Result<(), FormatError> {
    let mut zip = ZipWriter::new(writer);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file(name, options)?;
    zip.write_all(json)?;
    zip.finish()?;
    Ok(())
}

/// Writes a `.slothmap` container holding `doc` as `map.json`. Refuses
/// (writing nothing) if `map.json` wouldn't read back: JSON has no
/// infinite numbers, so they would be written as `null` and the map
/// could never be opened again.
pub fn write_map(writer: impl Write + Seek, doc: &MapDocument) -> Result<(), FormatError> {
    let json = serde_json::to_vec_pretty(doc)?;
    if let Err(e) = serde_json::from_slice::<MapDocument>(&json) {
        return Err(FormatError::Unwritable(e.to_string()));
    }
    write_manifest(writer, MANIFEST, &json)
}

/// Reads a `.slothmap` file.
pub fn read_map_file(path: &Path) -> Result<MapDocument, FormatError> {
    read_map(BufReader::new(File::open(path)?))
}

/// Writes a `.slothmap` file atomically: a temporary file next to `path` is
/// renamed over it only after it was written completely.
pub fn write_map_file(path: &Path, doc: &MapDocument) -> Result<(), FormatError> {
    write_file(path, |writer| write_map(writer, doc))
}

/// Writes `path` atomically with what `write` writes.
pub(crate) fn write_file(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<File>) -> Result<(), FormatError>,
) -> Result<(), FormatError> {
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    let result = (|| {
        let file = File::create(&tmp)?;
        let mut writer = BufWriter::new(file);
        write(&mut writer)?;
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

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn container(doc: &serde_json::Value) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        let mut zip = ZipWriter::new(&mut bytes);
        zip.start_file(MANIFEST, SimpleFileOptions::default())
            .unwrap();
        zip.write_all(doc.to_string().as_bytes()).unwrap();
        zip.finish().unwrap();
        bytes.into_inner()
    }

    #[test]
    fn a_manifest_over_the_limit_is_rejected_before_parsing() {
        // Not even a valid map: the size is checked first.
        let bytes = container(&serde_json::json!({ "padding": "x".repeat(4096) }));
        assert!(matches!(
            read_map_up_to(Cursor::new(&bytes), 1024),
            Err(FormatError::TooLarge(1024))
        ));
        assert!(matches!(
            read_map_up_to(Cursor::new(&bytes), 1 << 20),
            Err(FormatError::UnsupportedVersion(_))
        ));
    }
}
