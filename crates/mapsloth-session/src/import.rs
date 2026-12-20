//! Importing asset packs or folders of images into the library (ADR-0023):
//! asks for them, lists packs whose authors ask other mapping software not
//! to read them in one confirmation (ADR-0031, never refused), then
//! imports one after another on a background job, with progress.

use std::path::PathBuf;

use mapsloth_application::ports::AssetLibrary;

use crate::{Event, FileFilter, PathRequest, Pending, Session};

/// `n source`/`n sources`.
fn sources(n: usize) -> String {
    format!("{n} source{}", if n == 1 { "" } else { "s" })
}

impl Session {
    /// Whether an import is running.
    pub fn importing(&self) -> bool {
        self.importing
    }

    /// Asks for Dungeondraft packs to import.
    pub(crate) fn import_packs(&mut self) {
        let filter = FileFilter {
            name: "Dungeondraft pack".into(),
            extensions: vec!["dungeondraft_pack".into()],
        };
        self.ask(Event::AskPacks { filter }, Pending::ImportPaths);
    }

    /// Asks for a folder of images to import.
    pub(crate) fn import_folder(&mut self) {
        self.ask(Event::AskPath(PathRequest::Folder), Pending::ImportFolder);
    }

    /// `paths` were picked: packs asking not to be read are listed in one
    /// question first.
    pub(crate) fn import_picked(&mut self, paths: Vec<PathBuf>, library: &dyn AssetLibrary) {
        if paths.is_empty() || self.importing {
            return;
        }
        let packs: Vec<String> = paths
            .iter()
            .filter_map(|p| library.denies_third_party(p).ok().flatten())
            .collect();
        if packs.is_empty() {
            self.start_import(paths);
        } else {
            self.ask(
                Event::AskImportRestricted { packs },
                Pending::ImportRestricted(paths),
            );
        }
    }

    pub(crate) fn import_restricted_answered(&mut self, paths: Vec<PathBuf>, import: bool) {
        if import {
            self.start_import(paths);
        } else {
            self.set_status("Import cancelled".into());
        }
    }

    /// Imports `paths` one after another on a job, with progress in the
    /// status line.
    fn start_import(&mut self, paths: Vec<PathBuf>) {
        self.importing = true;
        self.set_status(format!("Importing {}…", sources(paths.len())));
        let open_library = std::sync::Arc::clone(&self.ports.open_library);
        self.spawn(move |report| {
            let summary = match open_library() {
                Err(e) => format!("Could not open the asset library: {e}"),
                Ok(mut library) => {
                    let (mut imported, mut new_assets, mut errors) = (0, 0, Vec::new());
                    for (i, path) in paths.iter().enumerate() {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let mut progress = |done: usize, total: usize| {
                            report.status(format!(
                                "Importing {name} ({}/{}): {done} of {total} assets",
                                i + 1,
                                paths.len()
                            ));
                        };
                        match library.import(path, &mut progress) {
                            Ok(found) => {
                                imported += 1;
                                new_assets += found.new_assets;
                            }
                            Err(e) => errors.push(format!("{name}: {e}")),
                        }
                    }
                    let mut text =
                        format!("Imported {}, {new_assets} new assets", sources(imported));
                    if !errors.is_empty() {
                        text += &format!(" – {} failed: {}", errors.len(), errors.join("; "));
                    }
                    text
                }
            };
            report.send(move |session| {
                session.importing = false;
                session.set_status(summary);
                // Assets may have become known: the UI's caches are stale,
                // and the library shows them.
                session.events.push_back(Event::LibraryImported);
                session.search_assets(true);
            });
        });
    }
}
