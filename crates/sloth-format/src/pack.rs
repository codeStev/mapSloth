//! The `.slothpack` file (ADR-0131): a zip container with a `pack.json`
//! and the pack's images, named by their hash. The images are stored
//! uncompressed (they are compressed already), so an app can read each
//! one straight from its place in the file.

use std::{
    collections::{BTreeMap, HashSet},
    io::{Read, Seek, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{
    FormatError, SCHEMA_VERSION,
    container::{read_manifest, write_file},
    map::Extra,
    version,
};

const MANIFEST: &str = "pack.json";

/// Largest `pack.json` that is read (unpacked): 256 MiB, room for about a
/// million assets.
const MAX_MANIFEST_BYTES: u64 = 1 << 28;

/// `pack.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackDocument {
    /// Schema version ("1.0.0").
    pub schema_version: String,
    /// Stable id: a new version of the pack keeps it.
    pub id: String,
    /// Display name.
    pub name: String,
    /// The pack's version.
    #[serde(default)]
    pub version: String,
    /// Who made it.
    #[serde(default)]
    pub author: PackAuthorDto,
    /// What may be done with it.
    #[serde(default)]
    pub license: PackLicenseDto,
    /// Pixels per grid cell of images that don't say themselves.
    #[serde(default = "default_px_per_cell")]
    pub default_px_per_cell: u32,
    /// Tag set → its tags.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tag_sets: BTreeMap<String, Vec<String>>,
    /// The assets.
    #[serde(default)]
    pub assets: Vec<PackAssetDto>,
    /// Fields this version doesn't know.
    #[serde(flatten)]
    pub extra: Extra,
}

fn default_px_per_cell() -> u32 {
    256
}

/// Who made a pack.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PackAuthorDto {
    /// Name.
    #[serde(default)]
    pub name: String,
    /// Web page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Fields this version doesn't know.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A pack's license, for people (`text`, `url`) and for apps (`allows`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PackLicenseDto {
    /// SPDX id, if it is a known license.
    #[serde(default)]
    pub spdx: Option<String>,
    /// Short summary.
    #[serde(default)]
    pub text: String,
    /// The full text's page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// What is allowed.
    #[serde(default)]
    pub allows: PackAllowsDto,
    /// Fields this version doesn't know.
    #[serde(flatten)]
    pub extra: Extra,
}

/// What a pack's license allows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PackAllowsDto {
    /// Use at one's own table.
    pub personal_use: bool,
    /// Maps made with it may be sold.
    pub commercial_maps: bool,
    /// Maps exported to a VTT may show it, baked into the map's image.
    pub vtt_export_baked: bool,
    /// Its images may go into files that are shared, as they are.
    pub embed_in_shared_files: bool,
    /// The pack itself may be passed on.
    pub redistribution: bool,
    /// Fields this version doesn't know.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Where nothing is said: use at one's own table.
impl Default for PackAllowsDto {
    fn default() -> Self {
        Self {
            personal_use: true,
            commercial_maps: false,
            vtt_export_baked: true,
            embed_in_shared_files: false,
            redistribution: false,
            extra: Extra::default(),
        }
    }
}

/// An asset of a pack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackAssetDto {
    /// `sha256-…` of the image file.
    pub hash: String,
    /// The image's name in the container.
    pub file: String,
    /// Display name.
    pub name: String,
    /// Kind: `object`, `terrain`, `wall`, `path`, `portal`, `pattern` ….
    pub category: String,
    /// Tags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Pixels per grid cell; the pack's default if not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub px_per_cell: Option<u32>,
    /// Where the image came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<PackOriginDto>,
    /// Fields this version doesn't know.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Where a pack's image came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackOriginDto {
    /// Its path in the pack's folders (`textures/objects/Barrel.png`): the
    /// name maps of other tools know it by.
    pub path: String,
    /// Fields this version doesn't know.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Where an image is in a `.slothpack` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackEntry {
    /// Byte offset in the file.
    pub offset: u64,
    /// Length in bytes.
    pub size: u64,
}

/// Reads the manifest of a `.slothpack`, and where the image of each asset
/// is (`None`: it isn't in the file).
pub fn read_pack(
    mut reader: impl Read + Seek,
) -> Result<(PackDocument, Vec<Option<PackEntry>>), FormatError> {
    let raw = read_manifest(&mut reader, MANIFEST, MAX_MANIFEST_BYTES)?;
    version::check(&raw)?;
    let doc: PackDocument = serde_json::from_value(raw)?;
    let mut archive = ZipArchive::new(reader)?;
    let mut entries = Vec::with_capacity(doc.assets.len());
    for asset in &doc.assets {
        let Some(index) = archive.index_for_name(&asset.file) else {
            entries.push(None);
            continue;
        };
        let file = archive.by_index_raw(index)?;
        if file.compression() != CompressionMethod::Stored {
            return Err(FormatError::Container(format!(
                "“{}” is compressed; images in a .slothpack are stored as they are",
                asset.file
            )));
        }
        entries.push(file.data_start().map(|offset| PackEntry {
            offset,
            size: file.size(),
        }));
    }
    Ok((doc, entries))
}

/// Writes a `.slothpack` to `path`, atomically. `image` gives the bytes of
/// asset `n`; images with the same name in the container are written once.
/// `path` is replaced only at the end, so `image` may read from it.
pub fn write_pack_file(
    path: &Path,
    doc: &PackDocument,
    mut image: impl FnMut(usize) -> Result<Vec<u8>, FormatError>,
) -> Result<(), FormatError> {
    let doc = PackDocument {
        schema_version: SCHEMA_VERSION.into(),
        ..doc.clone()
    };
    let json = serde_json::to_vec_pretty(&doc)?;
    write_file(path, |writer| {
        let mut zip = ZipWriter::new(writer);
        let options = SimpleFileOptions::default();
        zip.start_file(
            MANIFEST,
            options.compression_method(CompressionMethod::Deflated),
        )?;
        zip.write_all(&json)?;
        let mut written = HashSet::new();
        for (n, asset) in doc.assets.iter().enumerate() {
            if !written.insert(asset.file.as_str()) {
                continue;
            }
            let bytes = image(n)?;
            zip.start_file(
                asset.file.as_str(),
                options.compression_method(CompressionMethod::Stored),
            )?;
            zip.write_all(&bytes)?;
        }
        zip.finish()?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use std::{fs::File, io::Cursor};

    use serde_json::json;

    use super::*;

    fn doc() -> PackDocument {
        serde_json::from_value(json!({
            "schemaVersion": "1.0.0", "id": "a", "name": "Ruins",
            "license": { "text": "Be kind", "allows": { "commercialMaps": true, "print": true } },
            "tagSets": { "Decor": ["Stone"] },
            "styles": { "walls": [] },
            "assets": [
                { "hash": "sha256-1", "file": "assets/sha256-1.png", "name": "Pillar",
                  "category": "object", "tags": ["Stone"], "tileable": false,
                  "origin": { "path": "textures/objects/Pillar.png" } },
                { "hash": "sha256-1", "file": "assets/sha256-1.png", "name": "Column",
                  "category": "object" },
                { "hash": "sha256-2", "file": "assets/sha256-2.png", "name": "Gone",
                  "category": "object" }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn a_pack_reads_back_with_its_images_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.slothpack");
        write_pack_file(&path, &doc(), |n| Ok(format!("image {n}").into_bytes())).unwrap();
        let (back, entries) = read_pack(File::open(&path).unwrap()).unwrap();
        assert_eq!(back, doc(), "unknown fields included");
        let bytes = std::fs::read(&path).unwrap();
        let at = |n: usize| {
            let e = entries[n].unwrap();
            &bytes[e.offset as usize..(e.offset + e.size) as usize]
        };
        assert_eq!(
            (at(0), at(1), at(2)),
            (&b"image 0"[..], &b"image 0"[..], &b"image 2"[..])
        );
        assert!(!back.license.allows.redistribution, "not unless it says so");
        assert!(back.license.allows.vtt_export_baked);
    }

    #[test]
    fn an_image_that_cannot_be_read_leaves_the_old_pack() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.slothpack");
        std::fs::write(&path, "old").unwrap();
        let failed = write_pack_file(&path, &doc(), |_| Err(FormatError::TooLarge(1)));
        assert!(failed.is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    fn zipped(image: CompressionMethod, with_image: bool) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(MANIFEST, SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&serde_json::to_vec(&doc()).unwrap()).unwrap();
        if with_image {
            let options = SimpleFileOptions::default().compression_method(image);
            zip.start_file("assets/sha256-1.png", options).unwrap();
            zip.write_all(b"image").unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn missing_images_are_told_and_compressed_ones_refused() {
        let read = |bytes| read_pack(Cursor::new(bytes));
        let (_, entries) = read(zipped(CompressionMethod::Stored, true)).unwrap();
        assert_eq!(entries.iter().filter(|e| e.is_some()).count(), 2);
        let (_, entries) = read(zipped(CompressionMethod::Stored, false)).unwrap();
        assert_eq!(entries, [None; 3]);
        let refused = read(zipped(CompressionMethod::Deflated, true)).unwrap_err();
        assert!(refused.to_string().contains("compressed"), "{refused}");
    }
}
