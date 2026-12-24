//! Map collections as `.slothcollection` files (ADR-0119). A map's file is
//! written relative to the collection's folder where the two share one, so
//! a campaign's folder can move or be synced as a whole.

use std::{
    collections::HashSet,
    path::{Component, MAIN_SEPARATOR, Path, PathBuf},
};

use mapsloth_application::ports::{CollectionStore, RepositoryError};
use mapsloth_domain::{
    collection::{Category, Collection, MapRef},
    id::CategoryId,
};
use sloth_format::{
    CategoryDto, CollectionDocument, MapRefDto, SCHEMA_VERSION, pack_collection_file, packed_name,
    read_collection_file, unpack_collection_file, write_collection_file,
};

use crate::{
    error,
    mapping::{extra, id, opaque, uuid},
};

/// Stores collections as `.slothcollection` files.
#[derive(Debug, Default, Clone, Copy)]
pub struct FileCollectionStore;

impl CollectionStore for FileCollectionStore {
    fn load(&self, path: &Path) -> Result<Collection, RepositoryError> {
        let doc = read_collection_file(path).map_err(error)?;
        to_domain(&doc, folder(path)).map_err(RepositoryError::Invalid)
    }

    fn save(&self, collection: &Collection, path: &Path) -> Result<(), RepositoryError> {
        let doc = to_document(collection, folder(path)).map_err(RepositoryError::Invalid)?;
        write_collection_file(path, &doc).map_err(error)
    }

    fn pack(
        &self,
        collection: &Collection,
        path: &Path,
        to: &Path,
    ) -> Result<usize, RepositoryError> {
        let mut there = collection.clone();
        there.retain_maps(|m| m.file.is_file());
        let left_out = collection.maps().len() - there.maps().len();
        let mut doc = to_document(&there, folder(path)).map_err(RepositoryError::Invalid)?;
        let (mut taken, mut maps) = (HashSet::new(), Vec::new());
        rename(&mut doc.root, &mut |file| {
            let source = resolved(folder(path), file);
            *file = packed_name(file, &mut taken);
            maps.push((file.clone(), source));
        });
        pack_collection_file(to, &doc, &maps).map_err(error)?;
        Ok(left_out)
    }

    fn unpack(&self, path: &Path) -> Result<Option<PathBuf>, RepositoryError> {
        unpack_collection_file(path).map_err(error)
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }
}

/// Gives every map in `category` to `rename`.
fn rename(category: &mut CategoryDto, rename_map: &mut dyn FnMut(&mut String)) {
    for map in &mut category.maps {
        rename_map(&mut map.file);
    }
    for c in &mut category.categories {
        rename(c, rename_map);
    }
}

fn folder(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new(""))
}

fn to_domain(doc: &CollectionDocument, folder: &Path) -> Result<Collection, String> {
    let mut collection = Collection::with_root(category(&doc.root, folder)?);
    // A map is in a collection once: a file edited by hand may say otherwise.
    let mut seen = HashSet::new();
    collection.retain_maps(|m| seen.insert(m.file.clone()));
    Ok(collection)
}

fn category(dto: &CategoryDto, folder: &Path) -> Result<Category, String> {
    Ok(Category {
        id: CategoryId(id(&dto.id, "category")?),
        name: dto.name.clone(),
        categories: dto
            .categories
            .iter()
            .map(|c| category(c, folder))
            .collect::<Result<_, _>>()?,
        maps: dto
            .maps
            .iter()
            .map(|m| MapRef {
                file: resolved(folder, &m.file),
                opaque: opaque(m.extra.clone()),
            })
            .collect(),
        opaque: opaque(dto.extra.clone()),
    })
}

fn to_document(collection: &Collection, folder: &Path) -> Result<CollectionDocument, String> {
    Ok(CollectionDocument {
        schema_version: SCHEMA_VERSION.into(),
        packed: false,
        root: category_dto(collection.root(), folder)?,
    })
}

fn category_dto(c: &Category, folder: &Path) -> Result<CategoryDto, String> {
    Ok(CategoryDto {
        id: uuid(c.id.0),
        name: c.name.clone(),
        categories: c
            .categories
            .iter()
            .map(|c| category_dto(c, folder))
            .collect::<Result<_, _>>()?,
        maps: c
            .maps
            .iter()
            .map(|m| {
                Ok(MapRefDto {
                    file: written(folder, &m.file),
                    extra: extra(&m.opaque)?,
                })
            })
            .collect::<Result<_, String>>()?,
        extra: extra(&c.opaque)?,
    })
}

/// `file` as the collection in `folder` writes it: relative (with `..` if
/// need be) where the two share a folder, else absolute; with `/`.
fn written(folder: &Path, file: &Path) -> String {
    let (from, to): (Vec<_>, Vec<_>) = (folder.components().collect(), file.components().collect());
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let related = from[..shared]
        .iter()
        .any(|c| matches!(c, Component::Normal(_)));
    if !related && !from.is_empty() {
        return slashes(file);
    }
    let mut out = PathBuf::new();
    for _ in shared..from.len() {
        out.push("..");
    }
    out.extend(&to[shared..]);
    slashes(&out)
}

/// `path` with `/` on every system (a `\` in a Unix file name stays).
fn slashes(path: &Path) -> String {
    let text = path.to_string_lossy();
    if MAIN_SEPARATOR == '\\' {
        text.replace('\\', "/")
    } else {
        text.into_owned()
    }
}

/// The file written as `file` in a collection in `folder`, without `..`
/// where it can be told what that leads to.
fn resolved(folder: &Path, file: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for part in folder.join(file).components() {
        match part {
            Component::ParentDir
                if matches!(out.components().next_back(), Some(Component::Normal(_))) =>
            {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_collection_comes_back_after_its_folder_moved() {
        let root = tempfile::tempdir().unwrap();
        let old = root.path().join("old");
        std::fs::create_dir_all(old.join("collections")).unwrap();
        let mut c = Collection::new(CategoryId(1), "Campaign");
        c.add_category(CategoryId(2), "City", CategoryId(1));
        c.add_map(old.join("maps/gate.slothmap"), CategoryId(2));
        c.add_map(old.join("collections/inn.slothmap"), CategoryId(1));
        let file = old.join("collections/campaign.slothcollection");
        let store = FileCollectionStore;
        store.save(&c, &file).unwrap();
        assert_eq!(store.load(&file).unwrap(), c);

        let new = root.path().join("new");
        std::fs::rename(&old, &new).unwrap();
        let moved = store
            .load(&new.join("collections/campaign.slothcollection"))
            .unwrap();
        assert!(moved.contains(&new.join("maps/gate.slothmap")));
        assert!(moved.contains(&new.join("collections/inn.slothmap")));
        assert!(!store.exists(&new.join("maps/gate.slothmap")));
        assert!(store.exists(&new.join("collections")));
        assert_eq!(store.load(&file), Err(RepositoryError::NotFound));
    }

    #[test]
    fn a_packed_collection_brings_its_maps_along() {
        let root = tempfile::tempdir().unwrap();
        let (home, away) = (root.path().join("home"), root.path().join("away"));
        std::fs::create_dir_all(home.join("town")).unwrap();
        std::fs::create_dir_all(&away).unwrap();
        let maps = [home.join("town/gate.slothmap"), away.join("gate.slothmap")];
        let mut c = Collection::new(CategoryId(1), "Campaign");
        c.add_category(CategoryId(2), "City", CategoryId(1));
        for (i, map) in maps.iter().enumerate() {
            std::fs::write(map, format!("map {i}")).unwrap();
            c.add_map(map.clone(), CategoryId(2));
        }
        c.add_map(home.join("gone.slothmap"), CategoryId(1));
        let store = FileCollectionStore;
        let file = home.join("campaign.slothcollection");
        store.save(&c, &file).unwrap();
        assert_eq!(store.unpack(&file), Ok(None), "not packed");

        let to = root.path().join("share.slothcollection");
        assert_eq!(store.pack(&c, &file, &to), Ok(1), "one is missing");
        let unpacked = store.unpack(&to).unwrap().unwrap();
        let folder = root.path().join("share");
        assert_eq!(unpacked, folder.join("share.slothcollection"));
        let got = store.load(&unpacked).unwrap();
        let city = &got.category(CategoryId(2)).unwrap().maps;
        for (i, name) in ["town/gate.slothmap", "maps/gate.slothmap"]
            .iter()
            .enumerate()
        {
            assert_eq!(city[i].file, folder.join(name));
            let text = std::fs::read_to_string(&city[i].file).unwrap();
            assert_eq!(text, format!("map {i}"));
        }
        assert_eq!(got.maps().len(), 2);
    }

    #[test]
    fn files_are_written_relative_where_they_share_a_folder() {
        let written = |folder: &str, file: &str| written(Path::new(folder), Path::new(file));
        assert_eq!(
            written("/home/a/c", "/home/a/c/m/x.slothmap"),
            "m/x.slothmap"
        );
        assert_eq!(written("/home/a/c", "/home/a/x.slothmap"), "../x.slothmap");
        assert_eq!(written("/home/a", "/media/x.slothmap"), "/media/x.slothmap");
        assert_eq!(
            resolved(Path::new("/home/a/c"), "../m/./x.slothmap"),
            Path::new("/home/a/m/x.slothmap")
        );
        assert_eq!(
            resolved(Path::new("/home/a"), "/media/x.slothmap"),
            Path::new("/media/x.slothmap")
        );
    }

    #[test]
    fn a_map_named_twice_is_taken_once_and_unknown_fields_stay() {
        let json = serde_json::json!({
            "schemaVersion": "1.0.0",
            "id": "00000000-0000-0000-0000-000000000001", "name": "C", "system": "dnd5e",
            "maps": [{ "file": "a.slothmap", "note": "x" }, { "file": "./a.slothmap" }]
        });
        let doc = serde_json::from_value(json).unwrap();
        let c = to_domain(&doc, Path::new("/maps")).unwrap();
        assert_eq!(c.maps().len(), 1);
        let back = to_document(&c, Path::new("/maps")).unwrap();
        assert_eq!(back.root.extra["system"], "dnd5e");
        assert_eq!(back.root.maps[0].extra["note"], "x");
    }
}
