//! Scanning import sources into a list of assets with their locations:
//! Dungeondraft packs and plain image folders.

use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use mapsloth_application::ports::AssetError;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::pck;

/// Image formats the library accepts (ADR-0025).
const IMAGE_EXTENSIONS: &[&str] = &["png", "webp", "jpg", "jpeg"];

/// Where an asset's bytes are.
#[derive(Debug, Clone)]
pub struct Location {
    /// The pack file or image file.
    pub file: PathBuf,
    /// Offset inside a pack; `None` for a plain file.
    pub offset: Option<u64>,
    /// Length in bytes.
    pub size: u64,
}

impl Location {
    /// Reads the bytes. A missing file is reported as `NotFound`.
    pub fn read(&self) -> std::io::Result<Vec<u8>> {
        let mut file = File::open(&self.file)?;
        // Offset and size come from the pack's file table (or an old
        // index): check them before reserving `size` bytes.
        let end = self.offset.unwrap_or(0).checked_add(self.size);
        if end.is_none_or(|end| end > file.metadata().map_or(0, |m| m.len())) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "the asset lies outside its file",
            ));
        }
        if let Some(offset) = self.offset {
            file.seek(SeekFrom::Start(offset))?;
        }
        let mut bytes = vec![0; self.size as usize];
        file.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

/// An asset found in a source, before hashing.
#[derive(Debug, Clone)]
pub struct SourceAsset {
    /// Path relative to the pack, e.g. `textures/objects/Barrel_A.webp`.
    pub path: String,
    /// Display name (file stem, `_` as spaces).
    pub name: String,
    /// Kind, e.g. `objects`.
    pub category: String,
    /// Tag names.
    pub tags: Vec<String>,
    /// Where the bytes are.
    pub location: Location,
}

/// A scanned source.
#[derive(Debug, Clone)]
pub struct ScannedPack {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    /// `dungeondraft` or `folder`.
    pub kind: &'static str,
    pub assets: Vec<SourceAsset>,
    /// Dungeondraft tag sets (empty for folders).
    pub tag_sets: TagSets,
}

/// Scans a `.dungeondraft_pack` file or a folder of images.
pub fn scan(source: &Path) -> Result<ScannedPack, AssetError> {
    if source.is_dir() {
        scan_folder(source)
    } else if source.is_file() {
        scan_dungeondraft(source)
    } else {
        Err(AssetError::Io(format!(
            "{} doesn't exist",
            source.display()
        )))
    }
}

fn extension(path: &str) -> Option<String> {
    Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
}

fn is_image(path: &str) -> bool {
    extension(path).is_some_and(|e| IMAGE_EXTENSIONS.contains(&e.as_str()))
}

fn display_name(path: &str) -> String {
    let stem = Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    stem.replace('_', " ")
}

/// `path` without its extension: Dungeondraft tag files sometimes name a
/// texture `.png` that is stored as `.webp`.
fn without_extension(path: &str) -> &str {
    path.rsplit_once('.').map_or(path, |(stem, _)| stem)
}

#[derive(Deserialize)]
struct DungeondraftMeta {
    id: String,
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    author: String,
    /// The pack author's wish about other mapping software reading the
    /// pack (absent in most packs).
    #[serde(default)]
    allow_3rd_party_mapping_software_to_read: Option<bool>,
}

#[derive(Deserialize, Default)]
struct DungeondraftTags {
    #[serde(default)]
    tags: HashMap<String, Vec<String>>,
    /// Tag set name → tag names, e.g. "[FA] Decor" → ["[FA] Rugs - Circle", …].
    #[serde(default)]
    sets: HashMap<String, Vec<String>>,
}

/// Tag set name → its tag names, sorted.
pub type TagSets = BTreeMap<String, Vec<String>>;

/// Godot writes JSON with trailing commas; drop those outside strings.
pub fn strip_trailing_commas(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if in_string {
            out.push(c);
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        if c == '"' {
            in_string = true;
        } else if c == ',' {
            let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
            if matches!(next, Some(']' | '}')) {
                continue;
            }
        }
        out.push(c);
    }
    out
}

fn read_entry(pack: &Path, entry: &pck::Entry) -> Result<Vec<u8>, AssetError> {
    Location {
        file: pack.to_path_buf(),
        offset: Some(entry.offset),
        size: entry.size,
    }
    .read()
    .map_err(|e| AssetError::Io(format!("{}: {e}", pack.display())))
}

/// The pack's tag files: path (without extension) → tag names, and tag sets.
fn read_tags(
    pack: &Path,
    entries: &[pck::Entry],
    prefix: &str,
) -> Result<(HashMap<String, Vec<String>>, TagSets), AssetError> {
    let mut tags_by_path: HashMap<String, Vec<String>> = HashMap::new();
    let mut sets = TagSets::new();
    for entry in entries
        .iter()
        .filter(|e| e.path.starts_with(prefix) && e.path.ends_with(".dungeondraft_tags"))
    {
        let text = String::from_utf8_lossy(&read_entry(pack, entry)?).into_owned();
        let tags: DungeondraftTags =
            serde_json::from_str(&strip_trailing_commas(&text)).unwrap_or_default();
        for (tag, paths) in tags.tags {
            for p in paths {
                tags_by_path
                    .entry(without_extension(&p).to_string())
                    .or_default()
                    .push(tag.clone());
            }
        }
        for (set, names) in tags.sets {
            let entry = sets.entry(set).or_default();
            entry.extend(names);
            entry.sort();
            entry.dedup();
        }
    }
    Ok((tags_by_path, sets))
}

/// The name of the `.dungeondraft_pack` at `pack` if its `pack.json`
/// explicitly asks other mapping software not to read it (ADR-0031).
pub fn dungeondraft_denies_third_party(pack: &Path) -> Result<Option<String>, AssetError> {
    let entries = pck::read_entries(pack)?;
    let (meta, _) = dungeondraft_meta(pack, &entries)?;
    Ok((meta.allow_3rd_party_mapping_software_to_read == Some(false)).then_some(meta.name))
}

/// Only the tag sets of a `.dungeondraft_pack` (to fill in indexes made
/// before tag sets were stored).
pub fn dungeondraft_tag_sets(pack: &Path) -> Result<TagSets, AssetError> {
    let entries = pck::read_entries(pack)?;
    let (_, prefix) = dungeondraft_meta(pack, &entries)?;
    Ok(read_tags(pack, &entries, &prefix)?.1)
}

fn dungeondraft_meta(
    pack: &Path,
    entries: &[pck::Entry],
) -> Result<(DungeondraftMeta, String), AssetError> {
    let meta_entry = entries
        .iter()
        .find(|e| e.path.starts_with("res://packs/") && e.path.ends_with("/pack.json"))
        .ok_or_else(|| AssetError::Invalid(format!("{} has no pack.json", pack.display())))?;
    let meta: DungeondraftMeta = serde_json::from_str(&strip_trailing_commas(
        &String::from_utf8_lossy(&read_entry(pack, meta_entry)?),
    ))
    .map_err(|e| AssetError::Invalid(format!("pack.json: {e}")))?;
    let prefix = format!("res://packs/{}/", meta.id);
    Ok((meta, prefix))
}

fn scan_dungeondraft(pack: &Path) -> Result<ScannedPack, AssetError> {
    let entries = pck::read_entries(pack)?;
    let (meta, prefix) = dungeondraft_meta(pack, &entries)?;
    let (tags_by_path, tag_sets) = read_tags(pack, &entries, &prefix)?;

    let assets = entries
        .iter()
        .filter_map(|e| {
            let rel = e.path.strip_prefix(&prefix)?;
            let category = rel
                .strip_prefix("textures/")?
                .split('/')
                .next()?
                .to_string();
            if !is_image(rel) || !rel.strip_prefix("textures/")?.contains('/') {
                return None;
            }
            let mut tags = tags_by_path
                .get(without_extension(rel))
                .cloned()
                .unwrap_or_default();
            tags.sort();
            Some(SourceAsset {
                path: rel.to_string(),
                name: display_name(rel),
                category,
                tags,
                location: Location {
                    file: pack.to_path_buf(),
                    offset: Some(e.offset),
                    size: e.size,
                },
            })
        })
        .collect();
    Ok(ScannedPack {
        id: meta.id,
        name: meta.name,
        version: meta.version,
        author: meta.author,
        kind: "dungeondraft",
        assets,
        tag_sets,
    })
}

fn scan_folder(dir: &Path) -> Result<ScannedPack, AssetError> {
    let dir = dir
        .canonicalize()
        .map_err(|e| AssetError::Io(format!("{}: {e}", dir.display())))?;
    let mut assets = Vec::new();
    let mut stack = vec![dir.clone()];
    while let Some(current) = stack.pop() {
        let read = std::fs::read_dir(&current)
            .map_err(|e| AssetError::Io(format!("{}: {e}", current.display())))?;
        for entry in read.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let rel = path
                .strip_prefix(&dir)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if !is_image(&rel) {
                continue;
            }
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            assets.push(SourceAsset {
                name: display_name(&rel),
                category: "objects".into(),
                tags: rel
                    .split('/')
                    .rev()
                    .skip(1)
                    .map(|s| s.replace('_', " "))
                    .collect(),
                path: rel,
                location: Location {
                    file: path,
                    offset: None,
                    size,
                },
            });
        }
    }
    assets.sort_by(|a, b| a.path.cmp(&b.path));
    let digest = Sha256::digest(dir.to_string_lossy().as_bytes());
    let id: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    Ok(ScannedPack {
        id: format!("folder-{id}"),
        name: dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Images".into()),
        version: "1".into(),
        author: String::new(),
        kind: "folder",
        assets,
        tag_sets: TagSets::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_location_outside_its_file_is_an_error_not_an_allocation() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pack");
        std::fs::write(&file, b"0123456789").unwrap();
        let read = |offset, size| {
            Location {
                file: file.clone(),
                offset,
                size,
            }
            .read()
        };
        assert_eq!(read(Some(2), 3).unwrap(), b"234");
        assert_eq!(read(None, 10).unwrap(), b"0123456789");
        for (offset, size) in [(Some(8), 3), (None, u64::MAX), (Some(u64::MAX), 2)] {
            let error = read(offset, size).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::UnexpectedEof);
        }
    }

    #[test]
    fn trailing_commas_outside_strings_are_removed() {
        let text = r#"{"tags": {"A": ["x,]", "y",], "B": [],}, "s": "a,}",}"#;
        let clean = strip_trailing_commas(text);
        let v: serde_json::Value = serde_json::from_str(&clean).unwrap();
        assert_eq!(v["tags"]["A"][0], "x,]");
        assert_eq!(v["s"], "a,}");
    }

    #[test]
    fn names_and_extensions() {
        assert_eq!(
            display_name("textures/objects/Big_Barrel_A.webp"),
            "Big Barrel A"
        );
        assert_eq!(
            without_extension("textures/objects/a.b/x.png"),
            "textures/objects/a.b/x"
        );
        assert!(is_image("x.WEBP") && !is_image("x.import"));
    }
}
