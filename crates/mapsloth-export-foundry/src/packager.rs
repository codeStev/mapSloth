//! A map collection as a Foundry module (ADR-0132): a zip to unpack into
//! `Data/modules`, or to install from an address. It holds one compendium
//! with one adventure; importing that makes every map's scene, in folders
//! like the collection's categories.

use std::{
    collections::HashSet,
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use mapsloth_domain::portal::Target;
use mapsloth_image_encoding::{encode, fitting};
use mapsloth_plugin_api::{
    ExportError, Exporter, ImageFormat, MapPackage, MapPackager, PackageInfo, PackagedMap,
};
use serde_json::{Value, json};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

use crate::{
    FOUNDRY_CORE_VERSION, FoundryExporter, image_src, leveldb,
    link::{file_name, fnv, folder_name, marked, rename_source, thumbnail},
    package,
    regions::teleport,
    scene::{doc_id, initial_level},
};

/// How deep Foundry nests folders.
const FOLDER_DEPTH: usize = 4;

/// Writes map collections as Foundry modules.
#[derive(Debug, Default, Clone, Copy)]
pub struct FoundryMapPackager {
    scenes: FoundryExporter,
}

impl MapPackager for FoundryMapPackager {
    fn name(&self) -> &str {
        "Foundry VTT module"
    }

    fn extension(&self) -> &str {
        "zip"
    }

    fn exporter(&self) -> &dyn Exporter {
        &self.scenes
    }

    fn with_images(&self, images: ImageFormat) -> Arc<dyn MapPackager> {
        let scenes = FoundryExporter { images };
        Arc::new(Self { scenes })
    }

    fn start(&self, about: &PackageInfo, path: &Path) -> Result<Box<dyn MapPackage>, ExportError> {
        let unfinished = path.with_extension("zip.part");
        let file = File::create(&unfinished).map_err(|e| failed(&unfinished, e))?;
        Ok(Box::new(Module {
            id: format!("mapsloth-{}", folder_name(&about.name).to_lowercase()),
            about: about.clone(),
            images: self.scenes.images,
            path: path.to_path_buf(),
            unfinished: Unfinished(unfinished),
            zip: ZipWriter::new(BufWriter::new(file)),
            names: HashSet::new(),
            scenes: Vec::new(),
            links: Vec::new(),
            folders: vec![Folder {
                path: Vec::new(),
                id: format!("{:016x}", fnv(&about.id.to_be_bytes())),
            }],
        }))
    }
}

fn failed(path: &Path, e: impl ToString) -> ExportError {
    ExportError::Io(format!("{}: {}", path.display(), e.to_string()))
}

/// The file while it is written; gone when dropped.
struct Unfinished(PathBuf);

impl Drop for Unfinished {
    fn drop(&mut self) {
        // Finished, it was renamed and isn't there.
        let _ = fs::remove_file(&self.0);
    }
}

/// A scene folder: the categories down to it (none: the collection's).
struct Folder {
    path: Vec<String>,
    id: String,
}

/// A portal into another map: usable if that map is in the package too.
struct Link {
    /// The scene it is in, and its region there.
    scene: usize,
    region: String,
    /// The scene and region it leads to, and what moves tokens there.
    to: (String, String),
    behavior: Value,
}

/// A module being written: images go straight into the file, the scenes
/// at the end.
struct Module {
    id: String,
    about: PackageInfo,
    images: ImageFormat,
    path: PathBuf,
    zip: ZipWriter<BufWriter<File>>,
    /// After `zip`: closed before it is removed.
    unfinished: Unfinished,
    /// The maps' folder names given out.
    names: HashSet<String>,
    scenes: Vec<Value>,
    links: Vec<Link>,
    folders: Vec<Folder>,
}

impl Module {
    /// Puts `bytes` into the module as `name`; images are compressed as
    /// they are.
    fn put(&mut self, name: &str, bytes: &[u8], image: bool) -> Result<(), ExportError> {
        let method = if image {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        };
        let options = SimpleFileOptions::default().compression_method(method);
        let name = format!("{}/{name}", self.id);
        self.zip
            .start_file(name, options)
            .map_err(|e| failed(&self.path, e))?;
        self.zip.write_all(bytes).map_err(|e| failed(&self.path, e))
    }

    /// A folder name of its own for the map `name`.
    fn own_name(&mut self, name: &str) -> String {
        let base = folder_name(name).to_lowercase();
        let mut own = base.clone();
        let mut n = 1;
        while !self.names.insert(own.clone()) {
            n += 1;
            own = format!("{base}-{n}");
        }
        own
    }

    /// The scene folder for `categories`, made with those above it.
    /// Deeper than Foundry nests, maps go into the last one.
    fn folder(&mut self, categories: &[String]) -> String {
        // The collection's own folder is the first level.
        let depth = categories.len().min(FOLDER_DEPTH - 1);
        for depth in 1..=depth {
            let path = &categories[..depth];
            if !self.folders.iter().any(|f| f.path == path) {
                let key = format!("{:x}/{}", self.about.id, path.join("/"));
                self.folders.push(Folder {
                    path: path.to_vec(),
                    id: format!("{:016x}", fnv(key.as_bytes())),
                });
            }
        }
        let path = &categories[..depth];
        self.folders
            .iter()
            .find(|f| f.path == path)
            .map(|f| f.id.clone())
            .unwrap_or_default()
    }

    fn folder_docs(&self) -> Vec<Value> {
        let above = |f: &Folder| {
            let (_, above) = f.path.split_last()?;
            self.folders.iter().find(|o| o.path == above)
        };
        self.folders
            .iter()
            .enumerate()
            .map(|(i, f)| {
                json!({
                    "_id": f.id,
                    "name": f.path.last().unwrap_or(&self.about.name),
                    "type": "Scene",
                    "folder": above(f).map(|o| &o.id),
                    "sorting": "m",
                    "sort": i,
                })
            })
            .collect()
    }

    /// Portals into maps of the package move tokens there.
    fn link_maps(&mut self) {
        let has = |scenes: &[Value], (scene, region): &(String, String)| {
            scenes.iter().any(|s| {
                s["_id"] == scene.as_str()
                    && s["regions"]
                        .as_array()
                        .is_some_and(|r| r.iter().any(|r| r["_id"] == region.as_str()))
            })
        };
        for link in std::mem::take(&mut self.links) {
            if !has(&self.scenes, &link.to) {
                continue;
            }
            let regions = self.scenes[link.scene]["regions"].as_array_mut();
            let region = regions.and_then(|r| r.iter_mut().find(|r| r["_id"] == *link.region));
            if let Some(region) = region {
                region["behaviors"] = json!([link.behavior]);
            }
        }
    }

    /// The compendium's one document.
    fn adventure(&mut self) -> Value {
        self.link_maps();
        let scenes: Vec<Value> = std::mem::take(&mut self.scenes)
            .into_iter()
            .map(marked)
            .collect();
        json!({
            "_id": doc_id(self.about.id),
            "name": self.about.name,
            "img": scenes.first().map(|s| &s["thumb"]),
            "caption": "",
            "description": "<p>Battlemaps with walls, doors and lights, made with MapSloth. \
                            Import the adventure to get the scenes.</p>",
            "folders": self.folder_docs(),
            "scenes": scenes,
            "actors": [], "cards": [], "combats": [], "items": [],
            "journal": [], "macros": [], "playlists": [], "tables": [],
            "folder": null,
            "sort": 0,
            "_stats": { "coreVersion": FOUNDRY_CORE_VERSION },
        })
    }

    fn manifest(&self) -> Value {
        // Foundry v14 has the scene levels the maps use.
        let generation = FOUNDRY_CORE_VERSION.split('.').next();
        json!({
            "id": self.id,
            "title": self.about.name,
            "description": "Battlemaps made with MapSloth.",
            "version": "1.0.0",
            "compatibility": { "minimum": generation, "verified": generation },
            "packs": [{
                "name": "maps",
                "label": self.about.name,
                "path": "packs/maps",
                "type": "Adventure",
                "ownership": { "PLAYER": "NONE", "ASSISTANT": "OWNER" },
            }],
        })
    }
}

impl MapPackage for Module {
    fn add(&mut self, map: &PackagedMap) -> Result<(), ExportError> {
        let (scene, baked) = (map.scene, map.baked);
        let name = self.own_name(&scene.name);
        let home = format!("scenes/{name}");
        let file = PathBuf::from(&name).join(format!("{name}.json"));
        let made = package(scene, &baked.levels, &baked.art, &file, self.images);
        let mut document = made.document;
        for (file, image) in &made.images {
            let bytes = encode(image, fitting(image, self.images))?;
            let own = format!("{home}/{}", file_name(file));
            let src = format!("modules/{}/{own}?v={:016x}", self.id, fnv(&bytes));
            rename_source(&mut document, &image_src(file), &src);
            self.put(&own, &bytes, true)?;
        }
        if let Some(level) = initial_level(&baked.levels) {
            let small = thumbnail(&level.baked.image);
            let own = format!("{home}/{name}-thumb.webp");
            self.put(&own, &encode(&small, ImageFormat::WebP)?, true)?;
            document["thumb"] = json!(format!("modules/{}/{own}", self.id));
        }
        document["folder"] = json!(self.folder(map.categories));
        document["sort"] = json!(self.scenes.len());
        document["navigation"] = json!(false);
        for p in &scene.portals {
            if let Target::Elsewhere { scene, anchor, .. } = &p.target {
                let to = (doc_id(scene.0), doc_id(anchor.0));
                self.links.push(Link {
                    scene: self.scenes.len(),
                    region: doc_id(p.anchor.id.0),
                    behavior: teleport(p, &to.0, &to.1),
                    to,
                });
            }
        }
        self.scenes.push(document);
        Ok(())
    }

    fn finish(mut self: Box<Self>) -> Result<(), ExportError> {
        let adventure = self.adventure();
        let text = |v: &Value| {
            serde_json::to_vec_pretty(v).map_err(|e| ExportError::Encode(e.to_string()))
        };
        let key = format!("!adventures!{}", doc_id(self.about.id));
        let record =
            serde_json::to_vec(&adventure).map_err(|e| ExportError::Encode(e.to_string()))?;
        for (name, bytes) in leveldb::files(&[(key, record)]) {
            self.put(&format!("packs/maps/{name}"), &bytes, false)?;
        }
        let manifest = text(&self.manifest())?;
        self.put("module.json", &manifest, false)?;
        let Self {
            zip,
            unfinished,
            path,
            ..
        } = *self;
        let out = zip.finish().map_err(|e| failed(&path, e))?;
        // Closed before it is renamed.
        drop(out.into_inner().map_err(|e| failed(&path, e))?);
        fs::rename(&unfinished.0, &path).map_err(|e| failed(&path, e))
    }
}

#[cfg(test)]
mod tests;
