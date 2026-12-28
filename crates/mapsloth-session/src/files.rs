//! New, open and save, unsaved changes and autosave (ADR-0029).

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use mapsloth_application::{
    autosave,
    document::{Document, SaveError, new_scene_of},
    ports::Recovery,
    vtt_check,
};
use mapsloth_domain::geometry::Point;
use mapsloth_plugin_api::{DocumentError, Importer};

use crate::{After, Context, Event, FileFilter, PathRequest, Pending, Session, pack};

/// MapSloth's own map files.
pub(crate) const MAP_EXTENSION: &str = "slothmap";

/// Collections' files.
pub(crate) const COLLECTION_EXTENSION: &str = "slothcollection";

pub(crate) fn map_filter() -> FileFilter {
    FileFilter {
        name: "MapSloth map".into(),
        extensions: vec![MAP_EXTENSION.into()],
    }
}

/// `path`, ending in `extension`: added if it isn't there, in place of
/// another of MapSloth's own endings (a collection must not land in a map's
/// file). Other dots belong to the name (`Ruins v1.2`).
pub(crate) fn with_extension(mut path: PathBuf, extension: &str) -> PathBuf {
    let ends_in = |e: &str| path.extension().is_some_and(|x| x.eq_ignore_ascii_case(e));
    if ends_in(extension) {
        return path;
    }
    if ends_in(MAP_EXTENSION) || ends_in(COLLECTION_EXTENSION) {
        path.set_extension(extension);
        return path;
    }
    // Added to the path as it was given: joining it anew would write
    // Windows' own separators into it.
    let mut path = path.into_os_string();
    path.push(format!(".{extension}"));
    path.into()
}

/// How long ago `saved_at` (seconds since the Unix epoch) was, in words.
fn ago(saved_at: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    match now.saturating_sub(saved_at) / 60 {
        0 => "less than a minute ago".into(),
        1 => "a minute ago".into(),
        m if m < 120 => format!("{m} minutes ago"),
        m => format!("{} hours ago", m / 60),
    }
}

impl Session {
    /// Closes the app: asks about running work first, then about unsaved
    /// changes.
    pub(crate) fn close(&mut self, cx: &mut Context) {
        let running = self.running();
        if running.is_empty() {
            self.confirm(After::Close, cx);
            return;
        }
        let stopping = self.closing;
        self.ask(
            Event::AskStopWork { running, stopping },
            Pending::StopWork { stopping },
        );
    }

    /// Cancels the work, then closes once it stopped; at once if it was
    /// `stopping` already.
    pub(crate) fn stop_work_and_close(&mut self, stopping: bool, cx: &mut Context) {
        if stopping {
            self.closing = false;
            self.confirm(After::Close, cx);
            return;
        }
        self.stop_all();
        self.closing = true;
        self.set_status("MapSloth closes as soon as the work has stopped".into());
        self.close_when_stopped(cx);
    }

    /// Goes on closing if that waited for the work, and it is over.
    pub(crate) fn close_when_stopped(&mut self, cx: &mut Context) {
        if self.closing && self.running().is_empty() {
            self.closing = false;
            self.confirm(After::Close, cx);
        }
    }

    /// Deals with unsaved changes (asking if there are any), then goes on
    /// with `then`.
    pub(crate) fn confirm(&mut self, then: After, cx: &mut Context) {
        if self.document.is_dirty() {
            let map = self.document.title().trim_end_matches(" *").to_string();
            self.ask(Event::AskSaveChanges { map }, Pending::SaveChanges(then));
        } else {
            self.go_on(then, cx);
        }
    }

    /// The open map's changes were saved or dropped: its recovery copy goes,
    /// then `then` happens.
    pub(crate) fn go_on(&mut self, then: After, cx: &mut Context) {
        if then == After::Nothing {
            return;
        }
        let _ = self
            .autosave
            .discard(&self.document, self.ports.recovery.as_ref());
        match then {
            After::Nothing => {}
            After::NewMap(size) => self.new_map(size, cx),
            After::Open => {
                let mut filters = vec![map_filter()];
                filters.extend(self.importers().map(|i| FileFilter {
                    name: i.name().into(),
                    extensions: vec![i.extension().into()],
                }));
                self.ask(
                    Event::AskPath(PathRequest::Open { filters }),
                    Pending::OpenPath,
                );
            }
            After::Close => {
                // Other maps of the collection may have unsaved changes too:
                // each is shown and asked about.
                if self.show_unsaved_aside() {
                    self.confirm(After::Close, cx);
                } else if self.pack_unsaved() {
                    self.leave_pack(pack::Then::Close, cx);
                } else {
                    self.close_allowed = true;
                }
            }
            After::Switch(path) => self.show_map(&path),
            After::AddToCollection => self.add_shown_map(),
            After::Follow(target) => self.open_elsewhere(&target),
        }
    }

    /// Saves the map, asking where first if `ask_path` or it has no file;
    /// then `then`.
    pub(crate) fn save(&mut self, ask_path: bool, then: After, cx: &mut Context) {
        if ask_path || self.document.path().is_none() {
            let suggested = format!(
                "{}.{MAP_EXTENSION}",
                self.document.title().trim_end_matches(" *")
            );
            let request = PathRequest::Save {
                suggested,
                filter: map_filter(),
            };
            self.ask(Event::AskPath(request), Pending::SavePath(then));
        } else {
            self.save_and_go_on(None, then, cx);
        }
    }

    pub(crate) fn save_and_go_on(&mut self, path: Option<PathBuf>, then: After, cx: &mut Context) {
        match self.save_to(path.as_deref()) {
            Ok(_) => self.go_on(then, cx),
            Err(e) => self.fail("Could not save map", e.to_string()),
        }
    }

    /// Saves the map, to `path` if given; returns where it was saved.
    pub fn save_to(&mut self, path: Option<&Path>) -> Result<PathBuf, DocumentError> {
        let repository = self.ports.repository.as_ref();
        match path {
            Some(path) => {
                self.document
                    .save_as(repository, path)
                    .map_err(|error| DocumentError::File {
                        path: path.to_path_buf(),
                        error,
                    })?;
            }
            None => self.document.save(repository).map_err(|e| match e {
                SaveError::Repository(error) => DocumentError::File {
                    path: self
                        .document
                        .path()
                        .map(Path::to_path_buf)
                        .unwrap_or_default(),
                    error,
                },
                SaveError::NoPath => DocumentError::NoPath,
            })?,
        }
        let saved = self
            .document
            .path()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        self.map_saved(&saved);
        self.set_status(format!("Saved to {}", saved.display()));
        Ok(saved)
    }

    /// Opens the map at `path` (with an importer if it is another tool's)
    /// without asking about the open one; returns the status line.
    pub fn open(&mut self, path: &Path, cx: &mut Context) -> Result<String, DocumentError> {
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_lowercase);
        let importer = self
            .importers()
            .find(|i| extension.as_deref() == Some(i.extension()))
            .cloned();
        if let Some(importer) = importer {
            return self.import(importer.as_ref(), path, cx);
        }
        // Unsaved changes of a map set aside aren't lost to its file.
        if let Some(aside) = self.take_aside(path) {
            self.show_aside(aside);
            let status = self.opened(path);
            self.set_status(status.clone());
            return Ok(status);
        }
        let document = Document::open(self.ports.repository.as_ref(), path).map_err(|error| {
            DocumentError::File {
                path: path.to_path_buf(),
                error,
            }
        })?;
        self.set_document(document);
        let status = self.opened(path);
        self.set_status(status.clone());
        Ok(status)
    }

    /// "Opened …" for the map just opened from `path`, and how many of its
    /// images the library lacks: they show as placeholders.
    pub(crate) fn opened(&self, path: &Path) -> String {
        let missing = (self.ports.open_library)().map_or(0, |library| {
            let known = |h: &_| !matches!(library.asset(h), Ok(None));
            vtt_check::missing_assets(self.document.scene(), &known).len()
        });
        let note = match missing {
            0 => String::new(),
            1 => " – 1 asset is missing from the library: import its pack".into(),
            n => format!(" – {n} assets are missing from the library: import their packs"),
        };
        format!("Opened {}{note}", path.display())
    }

    /// Opens another tool's map as a new, unsaved map; what couldn't be
    /// taken over goes to the status line.
    fn import(
        &mut self,
        importer: &dyn Importer,
        path: &Path,
        cx: &mut Context,
    ) -> Result<String, DocumentError> {
        let imported =
            importer
                .import(path, cx.ids, cx.library)
                .map_err(|error| DocumentError::Import {
                    path: path.to_path_buf(),
                    error,
                })?;
        self.set_document(Document::recovered(imported.scene, None));
        let notes = if imported.warnings.is_empty() {
            String::new()
        } else {
            format!(" – {}", imported.warnings.join("; "))
        };
        let status = format!("Imported {}{notes}", path.display());
        self.set_status(status.clone());
        Ok(status)
    }

    /// Starts a new map of `size` cells without asking about the open one.
    pub fn new_map(&mut self, size: Point, cx: &mut Context) {
        self.set_document(Document::new(new_scene_of(cx.ids, size)));
        self.set_status(format!("New map, {} × {} cells", size.x, size.y));
    }

    /// Drops the open map's recovery copy: its changes were saved or
    /// deliberately dropped.
    pub fn discard_autosave(&mut self) {
        let _ = self
            .autosave
            .discard(&self.document, self.ports.recovery.as_ref());
    }

    pub(crate) fn autosave_tick(&mut self) {
        if let Err(e) = self
            .autosave
            .tick(&self.document, self.ports.recovery.as_ref())
        {
            self.set_status(format!("Autosave failed: {e}"));
        }
    }

    pub(crate) fn offer_recoveries(&mut self) {
        let Ok(pending) = autosave::pending(self.ports.recovery.as_ref()) else {
            return;
        };
        self.offer_next(pending.into());
    }

    fn offer_next(&mut self, queue: VecDeque<Recovery>) {
        let Some(next) = queue.front() else {
            return;
        };
        let event = Event::AskRestore {
            map: next.name.clone(),
            file: next.original.clone(),
            saved: ago(next.saved_at),
        };
        self.ask(event, Pending::Restore(queue));
    }

    pub(crate) fn restore_answered(&mut self, mut queue: VecDeque<Recovery>, restore: bool) {
        let Some(recovery) = queue.pop_front() else {
            return;
        };
        if !restore {
            let _ = self.ports.recovery.remove(&recovery.key);
            self.offer_next(queue);
            return;
        }
        match autosave::restore(self.ports.recovery.as_ref(), &recovery) {
            Ok(document) => {
                let more = self.restored(document, &recovery.key);
                self.set_status(format!("Restored “{}” – save to keep it", recovery.name));
                if more {
                    self.offer_next(queue);
                }
            }
            Err(e) => {
                self.set_status(format!("Could not restore “{}”: {e}", recovery.name));
                self.offer_next(queue);
            }
        }
    }
}
