//! The `.slothcollection` file (ADR-0119): a zip container whose
//! `collection.json` names the maps of a campaign in nested categories.

use std::{
    fs::File,
    io::{BufReader, Read, Seek, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::{
    FormatError,
    container::{read_manifest, write_file, write_manifest},
    map::Extra,
    version,
};

/// `collection.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionDocument {
    /// Schema version ("1.0.0").
    pub schema_version: String,
    /// The maps are inside this file (ADR-0120), under the names they are
    /// listed by.
    #[serde(default, skip_serializing_if = "is_false")]
    pub packed: bool,
    /// The outermost category; its name is the collection's.
    #[serde(flatten)]
    pub root: CategoryDto,
}

/// A category.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CategoryDto {
    /// UUID.
    pub id: String,
    /// Its name.
    pub name: String,
    /// The categories in it, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<CategoryDto>,
    /// The maps in it, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub maps: Vec<MapRefDto>,
    /// Fields this version doesn't know.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A map in a category.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapRefDto {
    /// Its file, with `/`: relative to the collection's folder where it
    /// can be, else absolute.
    pub file: String,
    /// Fields this version doesn't know.
    #[serde(flatten)]
    pub extra: Extra,
}

#[expect(clippy::trivially_copy_pass_by_ref)] // serde passes a reference
fn is_false(value: &bool) -> bool {
    !value
}

pub(crate) const MANIFEST: &str = "collection.json";

/// Largest `collection.json` that is read (unpacked): 64 MiB, far above
/// any real collection.
const MAX_MANIFEST_BYTES: u64 = 1 << 26;

/// Reads the manifest of a `.slothcollection` container.
pub fn read_collection(reader: impl Read + Seek) -> Result<CollectionDocument, FormatError> {
    let raw = read_manifest(reader, MANIFEST, MAX_MANIFEST_BYTES)?;
    version::check(&raw)?;
    Ok(serde_json::from_value(raw)?)
}

/// Writes a `.slothcollection` container.
pub fn write_collection(
    writer: impl Write + Seek,
    doc: &CollectionDocument,
) -> Result<(), FormatError> {
    write_manifest(writer, MANIFEST, &serde_json::to_vec_pretty(doc)?)
}

/// Reads a `.slothcollection` file.
pub fn read_collection_file(path: &Path) -> Result<CollectionDocument, FormatError> {
    read_collection(BufReader::new(File::open(path)?))
}

/// Writes a `.slothcollection` file atomically.
pub fn write_collection_file(path: &Path, doc: &CollectionDocument) -> Result<(), FormatError> {
    write_file(path, |writer| write_collection(writer, doc))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use serde_json::json;

    use super::*;

    fn round_trip(doc: &CollectionDocument) -> CollectionDocument {
        let mut bytes = Cursor::new(Vec::new());
        write_collection(&mut bytes, doc).unwrap();
        read_collection(bytes).unwrap()
    }

    #[test]
    fn unknown_fields_survive_at_every_depth() {
        let json = json!({
            "schemaVersion": "1.3.0",
            "id": "a", "name": "Campaign", "system": "dnd5e",
            "categories": [{
                "id": "b", "name": "City", "icon": "tower",
                "maps": [{ "file": "maps/gate.slothmap", "note": "north" }]
            }]
        });
        let doc: CollectionDocument = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(doc.root.categories[0].maps[0].file, "maps/gate.slothmap");
        assert_eq!(serde_json::to_value(round_trip(&doc)).unwrap(), json);
    }

    #[test]
    fn a_map_is_no_collection_and_other_majors_are_refused() {
        let mut bytes = Cursor::new(Vec::new());
        write_manifest(&mut bytes, "map.json", b"{}").unwrap();
        assert!(matches!(
            read_collection(bytes),
            Err(FormatError::MissingManifest(MANIFEST))
        ));
        let mut bytes = Cursor::new(Vec::new());
        write_manifest(&mut bytes, MANIFEST, br#"{"schemaVersion":"2.0.0"}"#).unwrap();
        assert!(matches!(
            read_collection(bytes),
            Err(FormatError::UnsupportedVersion(_))
        ));
    }
}
