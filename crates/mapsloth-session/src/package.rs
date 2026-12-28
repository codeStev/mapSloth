//! The open collection as one file a VTT installs (ADR-0132): its maps
//! are baked and written one after the other on a background job, as they
//! are now, unsaved changes included.

use std::{path::PathBuf, sync::Arc};

use mapsloth_application::{bake::LibraryLookup, ports::SceneRepository};
use mapsloth_domain::{
    collection::{Category, Collection},
    scene::Scene,
};
use mapsloth_plugin_api::{
    ExportError, ImageFormat, MapPackager, MapSource, PackageInfo, PackageJob,
};

use crate::{
    Event, FileFilter, PathRequest, Pending, Session,
    activity::{Kind, Outcome},
    collections::maps_text,
    export::{failed, left_out},
};

/// What exporting all maps of the collection writes, for the export dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PackageView {
    /// The collection's name.
    pub collection: String,
    /// The format's name.
    pub format: String,
    /// What gets written, line by line.
    pub summary: Vec<String>,
}

/// A packaging waiting for the file to write.
#[derive(Clone)]
pub(crate) struct PendingPackage {
    packager: Arc<dyn MapPackager>,
    ppc: u32,
}

impl PendingPackage {
    /// The package's file ending.
    pub(crate) fn extension(&self) -> &str {
        self.packager.extension()
    }
}

/// A map for the job: what is open, or a file to read.
enum Source {
    Open(Box<Scene>),
    File(PathBuf),
}

impl Source {
    /// The map under the name the collection shows.
    fn load(self, maps: &dyn SceneRepository, name: &str) -> Result<Scene, String> {
        let mut scene = match self {
            Self::Open(scene) => *scene,
            Self::File(path) => maps.load(&path).map_err(|e| e.to_string())?,
        };
        scene.name = name.into();
        Ok(scene)
    }
}

/// Every map of `collection` with the categories it is in, in the order
/// shown.
fn placed(collection: &Collection) -> Vec<(Vec<String>, PathBuf, String)> {
    fn visit(c: &Category, above: &[String], out: &mut Vec<(Vec<String>, PathBuf, String)>) {
        for inner in &c.categories {
            let mut path = above.to_vec();
            path.push(inner.name.clone());
            visit(inner, &path, out);
        }
        let maps = c.maps.iter();
        out.extend(maps.map(|m| (above.to_vec(), m.file.clone(), m.name())));
    }
    let mut out = Vec::new();
    visit(collection.root(), &[], &mut out);
    out
}

impl Session {
    /// What exporting all maps at `ppc` pixels per cell writes; `None`
    /// without a collection.
    pub fn package_view(&self, ppc: u32) -> Option<PackageView> {
        let collection = self.open_collection_ref()?;
        let packager = &self.ports.packager;
        let all = placed(collection);
        let missing = all
            .iter()
            .filter(|(_, file, _)| !self.ports.collections.exists(file))
            .count();
        let unsaved = all
            .iter()
            .filter_map(|(_, file, _)| self.open_document(file))
            .filter(|d| d.is_dirty())
            .count();
        let mut summary = vec![
            format!(
                "{} in one .{} file ({ppc} px per cell)",
                maps_text(all.len() - missing),
                packager.extension()
            ),
            "Every map becomes a scene, in folders like the categories".into(),
        ];
        if unsaved > 0 {
            summary.push(format!(
                "{} with unsaved changes: they go along",
                maps_text(unsaved)
            ));
        }
        if missing > 0 {
            summary.push(format!("{} missing: left out", maps_text(missing)));
        }
        Some(PackageView {
            collection: collection.root().name.clone(),
            format: packager.name().into(),
            summary,
        })
    }

    /// Packages the collection with images in the `images`th format at
    /// `ppc` pixels per cell: asks for the file first.
    pub(crate) fn package_collection(&mut self, images: usize, ppc: u32) {
        let Some(collection) = self.open_collection_ref() else {
            return;
        };
        if self.exporting() {
            self.set_status("An export is still running".into());
            return;
        }
        if collection.maps().is_empty() {
            self.set_status("The collection has no maps yet".into());
            return;
        }
        let packager = Arc::clone(&self.ports.packager);
        let request = PathRequest::Save {
            suggested: format!("{}.{}", collection.root().name, packager.extension()),
            filter: FileFilter {
                name: packager.name().into(),
                extensions: vec![packager.extension().into()],
            },
        };
        let images = ImageFormat::ALL.get(images).copied().unwrap_or_default();
        let packager = packager.with_images(images);
        self.ask(
            Event::AskPath(request),
            Pending::PackageCollection(PendingPackage { packager, ppc }),
        );
    }

    /// Bakes and writes on a job.
    pub(crate) fn package_path_picked(&mut self, pending: PendingPackage, path: PathBuf) {
        let Some(collection) = self.open_collection_ref() else {
            return;
        };
        let again = (pending.clone(), path.clone());
        let PendingPackage { packager, ppc } = pending;
        let root = collection.root();
        let about = PackageInfo {
            id: root.id.0,
            name: root.name.clone(),
        };
        let all = placed(collection);
        let count = all.len();
        let sources: Vec<_> = all
            .into_iter()
            .filter(|(_, file, _)| self.ports.collections.exists(file))
            .map(|(categories, file, name)| {
                let source = match self.open_document(&file) {
                    Some(document) => Source::Open(Box::new(document.scene().clone())),
                    None => Source::File(file),
                };
                (categories, name, source)
            })
            .collect();
        let gone = count - sources.len();
        let open_library = Arc::clone(&self.ports.open_library);
        let images = Arc::clone(&self.ports.images);
        let maps = Arc::clone(&self.ports.repository);
        let title = format!("{}: {}", packager.name(), about.name);
        let what = format!(
            "Packaging {} at {ppc} px per cell…",
            maps_text(sources.len())
        );
        let task = self.begin(Kind::Export, title, what);
        self.retry_with(task.id(), move |session| {
            if !session.exporting() {
                session.package_path_picked(again.0, again.1);
            }
        });
        self.spawn(move |_| {
            let total = sources.len();
            let maps = maps.as_ref();
            let sources = sources
                .into_iter()
                .map(|(categories, name, source)| MapSource {
                    categories,
                    name: name.clone(),
                    load: Box::new(move || source.load(maps, &name)),
                })
                .collect();
            let result = open_library()
                .map_err(|e| ExportError::Io(e.to_string()))
                .and_then(|library| {
                    let job = PackageJob {
                        packager: packager.as_ref(),
                        assets: &LibraryLookup::new(library.as_ref()),
                        images: images.as_ref(),
                        pixels_per_cell: ppc,
                    };
                    job.run(&about, &path, sources, &mut |done, name| {
                        let text = format!("Packaging map {} of {total}: {name}…", done + 1);
                        task.tell(&text, Some(done as f32 / total.max(1) as f32))
                    })
                });
            match result {
                Ok(done) => {
                    let gone = match gone {
                        0 => String::new(),
                        n => format!(" – {} missing", maps_text(n)),
                    };
                    let text = format!(
                        "Packaged {} into {}{gone}{}",
                        maps_text(done.maps),
                        path.display(),
                        left_out(done.missing)
                    );
                    task.end(Outcome::Done(text, vec![path]), |_, _| {});
                }
                Err(e) => task.end(failed(&e), |_, _| {}),
            }
        });
    }
}
