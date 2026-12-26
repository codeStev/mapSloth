//! Importing asset packs or folders of images into the library (ADR-0023):
//! asks for them, lists packs whose authors ask other mapping software not
//! to read them in one confirmation (ADR-0031, never refused), then
//! imports one after another. Both read the packs, which may lie on a
//! slow network share, so both run on background jobs, with progress.

use std::path::{Path, PathBuf};

use mapsloth_application::{
    ports::{AssetError, AssetLibrary},
    progress::Cancelled,
};

use crate::{
    Event, FileFilter, PathRequest, Pending, Session,
    activity::{Kind, Outcome, Task},
};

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

/// An import's title: the one source by name, without the extension.
fn title(paths: &[PathBuf]) -> String {
    let what = match paths {
        [one] => one.file_stem().unwrap_or_default().to_string_lossy().into(),
        _ => sources(paths.len()),
    };
    format!("Import: {what}")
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

/// What an import brought in.
#[derive(Debug, Default)]
pub(crate) struct Imported {
    sources: usize,
    new_assets: usize,
    /// The sources that failed, each with why.
    failed: Vec<(PathBuf, String)>,
    /// The sources not imported as the user stopped it.
    left: Vec<PathBuf>,
}

impl Imported {
    /// What came in and what didn't, in words.
    pub(crate) fn text(&self) -> String {
        let mut text = format!(
            "Imported {}, {} new assets",
            sources(self.sources),
            self.new_assets
        );
        if !self.failed.is_empty() {
            let errors: Vec<String> = self
                .failed
                .iter()
                .map(|(path, e)| format!("{}: {e}", name(path)))
                .collect();
            text += &format!(" – {} failed: {}", errors.len(), errors.join("; "));
        }
        if !self.left.is_empty() {
            text += &format!(" – stopped, {} left out", sources(self.left.len()));
        }
        text
    }

    /// The sources worth another try.
    fn again(&self) -> Vec<PathBuf> {
        let failed = self.failed.iter().map(|(path, _)| path);
        failed.chain(&self.left).cloned().collect()
    }

    fn outcome(&self) -> Outcome {
        if !self.left.is_empty() {
            Outcome::Stopped(self.text())
        } else if !self.failed.is_empty() {
            Outcome::Failed(self.text())
        } else {
            Outcome::Done(self.text(), Vec::new())
        }
    }
}

/// Imports `paths` one after another, telling what is being read and how
/// much of all is done (0 to 1), until `tell` stops it.
pub(crate) fn import_all(
    paths: &[PathBuf],
    library: &mut dyn AssetLibrary,
    tell: &mut dyn FnMut(String, f32) -> Result<(), Cancelled>,
) -> Imported {
    let count = paths.len();
    let mut result = Imported::default();
    for (i, path) in paths.iter().enumerate() {
        let name = name(path);
        let what = format!("Importing {name} ({}/{count})", i + 1);
        // Listing what is in it takes a while over a network.
        let imported = match tell(format!("{what}…"), i as f32 / count as f32) {
            Err(stopped) => Err(stopped.into()),
            Ok(()) => library.import(path, &mut |done, total| {
                let part = done as f32 / total.max(1) as f32;
                tell(
                    format!("{what}: {done} of {total} assets"),
                    (i as f32 + part) / count as f32,
                )
            }),
        };
        match imported {
            Ok(found) => {
                result.sources += 1;
                result.new_assets += found.new_assets;
            }
            Err(AssetError::Cancelled) => {
                result.left = paths[i..].to_vec();
                break;
            }
            Err(e) => result.failed.push((path.clone(), e.to_string())),
        }
    }
    result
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
        self.import = Some(ImportView::running(text.clone(), None));
        let task = self.begin(Kind::Other, title(&paths), text);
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
                    session.start_import(paths, task);
                } else {
                    session.import = None;
                    session.forget(task);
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
            let task = self.begin(Kind::Other, title(&paths), String::new());
            self.start_import(paths, task);
        } else {
            self.set_status("Import cancelled".into());
        }
    }

    /// Imports `paths` one after another on a job.
    fn start_import(&mut self, paths: Vec<PathBuf>, task: Task) {
        let text = format!("Importing {}…", sources(paths.len()));
        self.import = Some(ImportView::running(text, Some(0.0)));
        let open_library = std::sync::Arc::clone(&self.ports.open_library);
        self.spawn(move |report| {
            let mut tell = |text: String, share| {
                task.tell(&text, Some(share))?;
                let view = ImportView::running(text, Some(share));
                report.send(move |session| session.import = Some(view));
                Ok(())
            };
            let (outcome, again) = match open_library() {
                Err(e) => {
                    let e = format!("Could not open the asset library: {e}");
                    (Outcome::Failed(e), paths)
                }
                Ok(mut library) => {
                    let done = import_all(&paths, library.as_mut(), &mut tell);
                    (done.outcome(), done.again())
                }
            };
            let text = outcome.text().to_owned();
            report.send(move |session| {
                session.import = Some(ImportView {
                    text,
                    share: None,
                    running: false,
                });
                session.retry_with(task.id(), move |session| session.import_picked(again));
                session.end(task, outcome);
                // Assets may have become known: the UI's caches are stale,
                // and the library shows them.
                session.events.push_back(Event::LibraryImported);
                session.search_assets(true);
            });
        });
    }
}
