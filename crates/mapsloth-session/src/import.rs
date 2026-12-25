//! Importing asset packs or folders of images into the library (ADR-0023):
//! asks for them, lists packs whose authors ask other mapping software not
//! to read them in one confirmation (ADR-0031, never refused), then
//! imports one after another. Both read the packs, which may lie on a
//! slow network share, so both run on background jobs, with progress.

use std::path::{Path, PathBuf};

use mapsloth_application::ports::AssetLibrary;

use crate::{Event, FileFilter, PathRequest, Pending, Session};

/// The pack files the library reads.
const PACKS: [&str; 2] = ["dungeondraft_pack", "slothpack"];

/// `n source`/`n sources`.
fn sources(n: usize) -> String {
    format!("{n} source{}", if n == 1 { "" } else { "s" })
}

/// The file's name, as progress and errors call it.
fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The import running, or how the last one went.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ImportView {
    /// What is being read and how far it is, or what came in.
    pub text: String,
    /// How much of all sources is done (0 to 1); `None`: can't be told yet.
    pub share: Option<f32>,
    /// Whether it still runs (another import has to wait).
    pub running: bool,
}

impl ImportView {
    fn running(text: String, share: Option<f32>) -> Self {
        Self {
            text,
            share,
            running: true,
        }
    }
}

/// Imports `paths` one after another, telling what is being read and how
/// much of all is done (0 to 1); returns what came in, in words.
pub(crate) fn import_all(
    paths: &[PathBuf],
    library: &mut dyn AssetLibrary,
    tell: &mut dyn FnMut(String, f32),
) -> String {
    let count = paths.len();
    let (mut imported, mut new_assets, mut errors) = (0, 0, Vec::new());
    for (i, path) in paths.iter().enumerate() {
        let name = name(path);
        let what = format!("Importing {name} ({}/{count})", i + 1);
        // Listing what is in it takes a while over a network.
        tell(format!("{what}…"), i as f32 / count as f32);
        let mut progress = |done: usize, total: usize| {
            let part = done as f32 / total.max(1) as f32;
            tell(
                format!("{what}: {done} of {total} assets"),
                (i as f32 + part) / count as f32,
            );
        };
        match library.import(path, &mut progress) {
            Ok(found) => {
                imported += 1;
                new_assets += found.new_assets;
            }
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    let mut text = format!("Imported {}, {new_assets} new assets", sources(imported));
    if !errors.is_empty() {
        text += &format!(" – {} failed: {}", errors.len(), errors.join("; "));
    }
    text
}

impl Session {
    /// Whether an import is running.
    pub fn importing(&self) -> bool {
        self.import.as_ref().is_some_and(|i| i.running)
    }

    /// The import running, or how the last one went (`None`: there was none).
    pub fn import_view(&self) -> Option<&ImportView> {
        self.import.as_ref()
    }

    /// Shows how the import goes, in the status line too.
    fn show_import(&mut self, view: ImportView) {
        self.set_status(view.text.clone());
        self.import = Some(view);
    }

    /// Asks for packs to import.
    pub(crate) fn import_packs(&mut self) {
        let filter = FileFilter {
            name: "Asset packs".into(),
            extensions: PACKS.map(String::from).into(),
        };
        self.ask(Event::AskPacks { filter }, Pending::ImportPaths);
    }

    /// Asks for a folder of images to import.
    pub(crate) fn import_folder(&mut self) {
        self.ask(Event::AskPath(PathRequest::Folder), Pending::ImportFolder);
    }

    /// `paths` were picked: packs asking not to be read are listed in one
    /// question first.
    pub(crate) fn import_picked(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() || self.importing() {
            return;
        }
        let text = format!("Looking at {}…", sources(paths.len()));
        self.show_import(ImportView::running(text, None));
        let open_library = std::sync::Arc::clone(&self.ports.open_library);
        self.spawn(move |report| {
            // A library that doesn't open is told when importing.
            let packs: Vec<String> = open_library().map_or_else(
                |_| Vec::new(),
                |library| {
                    paths
                        .iter()
                        .filter_map(|p| library.denies_third_party(p).ok().flatten())
                        .collect()
                },
            );
            report.send(move |session| {
                if packs.is_empty() {
                    session.start_import(paths);
                } else {
                    session.import = None;
                    session.ask(
                        Event::AskImportRestricted { packs },
                        Pending::ImportRestricted(paths),
                    );
                }
            });
        });
    }

    pub(crate) fn import_restricted_answered(&mut self, paths: Vec<PathBuf>, import: bool) {
        if import {
            self.start_import(paths);
        } else {
            self.set_status("Import cancelled".into());
        }
    }

    /// Imports `paths` one after another on a job.
    fn start_import(&mut self, paths: Vec<PathBuf>) {
        let text = format!("Importing {}…", sources(paths.len()));
        self.show_import(ImportView::running(text, Some(0.0)));
        let open_library = std::sync::Arc::clone(&self.ports.open_library);
        self.spawn(move |report| {
            let text = match open_library() {
                Err(e) => format!("Could not open the asset library: {e}"),
                Ok(mut library) => import_all(&paths, library.as_mut(), &mut |text, share| {
                    let view = ImportView::running(text, Some(share));
                    report.send(move |session| session.show_import(view));
                }),
            };
            report.send(move |session| {
                session.show_import(ImportView {
                    text,
                    share: None,
                    running: false,
                });
                // Assets may have become known: the UI's caches are stale,
                // and the library shows them.
                session.events.push_back(Event::LibraryImported);
                session.search_assets(true);
            });
        });
    }
}
