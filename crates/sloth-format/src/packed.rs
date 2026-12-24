//! Packed collections (ADR-0120): a `.slothcollection` with its maps
//! inside, for sharing and backups. Assets are never in it (ADR-0008).

use std::{
    collections::HashSet,
    fs::File,
    io::{BufReader, Read, Seek, Write, copy},
    path::{Path, PathBuf},
};

use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{
    CategoryDto, CollectionDocument, FormatError,
    collection::{MANIFEST, read_collection, write_collection_file},
    container::{MAX_MANIFEST_BYTES, write_file},
};

const MAP: &str = ".slothmap";

/// Whether a packed map may be called `name`: a relative path below the
/// collection's folder that is one on every system.
fn is_packable(name: &str) -> bool {
    name.len() > MAP.len()
        && name.ends_with(MAP)
        && !name.contains(|c: char| c.is_control() || "\\:*?\"<>|".contains(c))
        && name
            .split('/')
            .all(|part| !matches!(part, "" | "." | "..") && !part.ends_with(['.', ' ']))
}

/// The name the map listed as `file` gets in a packed collection: its own
/// if it is below the collection's folder, else one in `maps/`; none of
/// `taken` (in lower case: some systems don't tell the cases apart).
pub fn packed_name(file: &str, taken: &mut HashSet<String>) -> String {
    let mut name = file.to_string();
    if !is_packable(&name) {
        let last = file.rsplit(['/', '\\']).next().unwrap_or_default();
        let stem = last.strip_suffix(MAP).unwrap_or(last);
        let safe = |c: char| c.is_alphanumeric() || " -_()'".contains(c);
        let stem: String = stem
            .chars()
            .map(|c| if safe(c) { c } else { '_' })
            .collect();
        let stem = stem.trim();
        let stem = if stem.is_empty() { "map" } else { stem };
        name = format!("maps/{stem}{MAP}");
    }
    let stem = name[..name.len() - MAP.len()].to_string();
    let mut n = 1;
    while !taken.insert(name.to_lowercase()) {
        n += 1;
        name = format!("{stem} {n}{MAP}");
    }
    name
}

/// Writes `doc` with the maps it lists to `path`, atomically. `maps` are
/// their files, by the names `doc` lists them under ([`packed_name`]).
pub fn pack_collection_file(
    path: &Path,
    doc: &CollectionDocument,
    maps: &[(String, PathBuf)],
) -> Result<(), FormatError> {
    let doc = CollectionDocument {
        packed: true,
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
        let mut left = MAX_MANIFEST_BYTES;
        for (name, file) in maps {
            let mut map = File::open(file)?;
            // A map is compressed already.
            zip.start_file(
                name.as_str(),
                options.compression_method(CompressionMethod::Stored),
            )?;
            left = copy_up_to(&mut map, &mut zip, left)?;
        }
        zip.finish()?;
        Ok(())
    })
}

/// Unpacks the packed collection in `path` into a new folder beside it,
/// called like it, and returns the collection's file there. `None`, and
/// nothing is written, if it isn't packed.
pub fn unpack_collection_file(path: &Path) -> Result<Option<PathBuf>, FormatError> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut doc = read_collection(&mut reader)?;
    if !doc.packed {
        return Ok(None);
    }
    let mut names = Vec::new();
    collect(&doc.root, &mut names);
    if let Some(bad) = names.iter().find(|n| !is_packable(n)) {
        return Err(FormatError::Container(format!(
            "a map can't be called “{bad}”"
        )));
    }
    doc.packed = false;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let folder = new_folder(path.with_file_name(""), &stem)?;
    let file = folder.join(format!("{stem}.slothcollection"));
    let written = unpack_maps(reader, &names, &folder, MAX_MANIFEST_BYTES)
        .and_then(|()| write_collection_file(&file, &doc));
    if let Err(e) = written {
        // All of it was made here just now.
        let _ = std::fs::remove_dir_all(&folder);
        return Err(e);
    }
    Ok(Some(file))
}

fn collect(category: &CategoryDto, names: &mut Vec<String>) {
    names.extend(category.maps.iter().map(|m| m.file.clone()));
    for c in &category.categories {
        collect(c, names);
    }
}

/// A new folder `name` in `parent`, else "name 2", "name 3" ….
fn new_folder(parent: PathBuf, name: &str) -> Result<PathBuf, FormatError> {
    let mut n = 1;
    loop {
        let folder = match n {
            1 => parent.join(name),
            n => parent.join(format!("{name} {n}")),
        };
        match std::fs::create_dir(&folder) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            made => return Ok(made.map(|()| folder)?),
        }
    }
}

/// Writes the maps `names` into `folder`, together up to `limit` bytes.
fn unpack_maps(
    reader: impl Read + Seek,
    names: &[String],
    folder: &Path,
    limit: u64,
) -> Result<(), FormatError> {
    let mut archive = ZipArchive::new(reader)?;
    let mut left = limit;
    for name in names {
        let mut map = archive.by_name(name)?;
        let to = folder.join(name);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        left = copy_up_to(&mut map, &mut File::create_new(to)?, left)?;
    }
    Ok(())
}

/// Copies `from` to `to` if it is no more than `left` bytes; what is left
/// of them.
fn copy_up_to(from: &mut impl Read, to: &mut impl Write, left: u64) -> Result<u64, FormatError> {
    // One byte more than allowed tells "at the limit" from "over it".
    let copied = copy(&mut from.take(left.saturating_add(1)), to)?;
    left.checked_sub(copied)
        .ok_or(FormatError::TooLarge(MAX_MANIFEST_BYTES))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn doc(files: &[&str]) -> CollectionDocument {
        let maps: Vec<_> = files.iter().map(|f| json!({ "file": f })).collect();
        serde_json::from_value(json!({
            "schemaVersion": "1.0.0", "id": "a", "name": "Campaign",
            "categories": [{ "id": "b", "name": "City", "icon": "tower", "maps": maps }]
        }))
        .unwrap()
    }

    /// Packs `files`, each holding its own name, into `<dir>/c.slothcollection`.
    fn packed(dir: &Path, files: &[&str]) -> PathBuf {
        let maps: Vec<_> = files
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let file = dir.join(format!("{i}.src"));
                std::fs::write(&file, name).unwrap();
                ((*name).to_string(), file)
            })
            .collect();
        let path = dir.join("c.slothcollection");
        pack_collection_file(&path, &doc(files), &maps).unwrap();
        path
    }

    #[test]
    fn a_packed_collection_unpacks_into_a_new_folder_each_time() {
        let dir = tempfile::tempdir().unwrap();
        let files = ["gate.slothmap", "maps/inn.slothmap"];
        let path = packed(dir.path(), &files);
        for folder in ["c", "c 2"] {
            let file = unpack_collection_file(&path).unwrap().unwrap();
            let folder = dir.path().join(folder);
            assert_eq!(file, folder.join("c.slothcollection"));
            assert_eq!(crate::read_collection_file(&file).unwrap(), doc(&files));
            for name in files {
                assert_eq!(std::fs::read_to_string(folder.join(name)).unwrap(), name);
            }
            assert_eq!(unpack_collection_file(&file).unwrap(), None);
        }
    }

    #[test]
    fn nothing_is_written_outside_the_new_folder() {
        for name in [
            "../out.slothmap",
            "/tmp/out.slothmap",
            "a/../../out.slothmap",
            "..\\out.slothmap",
            "C:out.slothmap",
            "run.sh",
            ".slothmap",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = packed(dir.path(), &[name]);
            let before = std::fs::read_dir(dir.path()).unwrap().count();
            assert!(unpack_collection_file(&path).is_err(), "{name}");
            let after = std::fs::read_dir(dir.path()).unwrap().count();
            assert_eq!(after, before, "{name}");
        }
    }

    #[test]
    fn a_damaged_one_leaves_no_folder_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.slothcollection");
        pack_collection_file(&path, &doc(&["gone.slothmap"]), &[]).unwrap();
        assert!(unpack_collection_file(&path).is_err());
        assert!(!dir.path().join("c").exists());
    }

    #[test]
    fn unpacking_stops_at_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let names = ["a.slothmap", "b.slothmap"];
        let path = packed(dir.path(), &names);
        let unpack = |to: &str, limit| {
            let names = names.map(String::from);
            unpack_maps(
                File::open(&path).unwrap(),
                &names,
                &dir.path().join(to),
                limit,
            )
        };
        assert!(unpack("fits", 20).is_ok());
        assert!(matches!(unpack("over", 19), Err(FormatError::TooLarge(_))));
    }

    #[test]
    fn maps_from_elsewhere_get_names_of_their_own() {
        let mut taken = HashSet::new();
        let mut name = |file: &str| packed_name(file, &mut taken);
        assert_eq!(name("town/gate.slothmap"), "town/gate.slothmap");
        assert_eq!(name("../old/gate.slothmap"), "maps/gate.slothmap");
        assert_eq!(name("/media/Gate.slothmap"), "maps/Gate 2.slothmap");
        assert_eq!(name("a: b?.slothmap"), "maps/a_ b_.slothmap");
        assert_eq!(name("Town/Gate.slothmap"), "Town/Gate 2.slothmap");
        assert_eq!(name("../.slothmap"), "maps/map.slothmap");
    }
}
