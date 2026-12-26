//! The pack builder (ADR-0131): an asset pack put together from images and
//! folders. The pack stays open until another one takes its place; its
//! `.slothpack` is also the file to go on working with later. Reading and
//! writing images runs on background jobs.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use mapsloth_application::{
    pack_builder::{
        CATEGORIES, COLORABLE_TAG, PackAsset, PackDraft, PackFormat, PackLicense, WALL_MOUNTED_TAG,
        parse_tags,
    },
    ports::{AssetError, IdGenerator},
};
use mapsloth_plugin_api::Picture;

use crate::{
    Context, Event, FileFilter, PathRequest, Pending, SaveChoice, Session,
    activity::{Kind, Outcome},
    file_names,
};

/// The picked image's size on the screen, at most.
const PICTURE_SIDE: u32 = 256;

/// What a pack says about itself, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PackForm {
    /// Its name.
    pub name: String,
    /// Its version.
    pub version: String,
    /// Who made it.
    pub author: String,
    /// The license in a few words.
    pub license: String,
    /// The license's page.
    pub license_url: String,
    /// Maps made with it may be sold.
    pub commercial_maps: bool,
    /// Maps exported to a VTT may show it, baked into the image.
    pub vtt_export_baked: bool,
    /// Its images may go into shared files as they are.
    pub embed_in_shared_files: bool,
    /// The pack may be passed on.
    pub redistribution: bool,
}

/// An image of the pack.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PackRow {
    /// Its name.
    pub name: String,
    /// Its category and tags, in small.
    pub meta: String,
    /// Picked: what the fields change.
    pub picked: bool,
}

/// What the picked images have in common, to change for all of them.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PackPicked {
    /// How many are picked.
    pub count: usize,
    /// The name of a single one.
    pub name: Option<String>,
    /// Their category (into [`PackView::categories`]), if it is the same.
    pub category: Option<usize>,
    /// The tags all of them have, with commas.
    pub tags: String,
    /// All of them take a colour.
    pub colorable: bool,
    /// All of them hang on walls.
    pub wall_mounted: bool,
}

/// A tag set of the pack.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PackTagSet {
    /// Its name.
    pub name: String,
    /// Its tags, with commas.
    pub tags: String,
}

/// The pack being built.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PackView {
    /// What it says about itself.
    pub form: PackForm,
    /// Its images.
    pub rows: Vec<PackRow>,
    /// What is picked of them.
    pub picked: Option<PackPicked>,
    /// The categories' names.
    pub categories: Vec<String>,
    /// Its tag sets.
    pub tag_sets: Vec<PackTagSet>,
    /// What just happened, or what is being done.
    pub note: String,
    /// How far that is (0 to 1), while it runs.
    pub share: Option<f32>,
    /// Images are being read or the pack is being written: nothing else
    /// goes on until that is done.
    pub busy: bool,
    /// Something isn't saved.
    pub unsaved: bool,
}

/// A change to every picked image.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum PackEdit {
    /// The name of the one picked.
    Name(String),
    /// The category (into [`PackView::categories`]).
    Category(usize),
    /// The tags they have in common, with commas; other tags stay.
    Tags(String),
    /// Whether they take a colour.
    Colorable(bool),
    /// Whether they hang on walls.
    WallMounted(bool),
    /// They are taken out of the pack.
    Remove,
}

/// What goes on once the pack's changes are saved or dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Then {
    /// Another, empty pack.
    New,
    /// Another pack from its file.
    Open,
    /// The app closes.
    Close,
}

/// The pack on the bench.
struct Work {
    draft: PackDraft,
    /// Its `.slothpack`, once saved.
    path: Option<PathBuf>,
    unsaved: bool,
    picked: BTreeSet<usize>,
    /// The first picked image, by its place in a file.
    picture: Option<(PathBuf, Option<u64>, Picture)>,
}

/// The pack builder.
#[derive(Default)]
pub(crate) struct Bench {
    work: Option<Work>,
    view: Option<PackView>,
    note: String,
    share: Option<f32>,
    busy: bool,
    /// After the save that runs.
    then: Option<Then>,
}

/// `n image`/`n images`.
fn images(n: usize) -> String {
    format!("{n} image{}", if n == 1 { "" } else { "s" })
}

fn category_index(id: &str) -> Option<usize> {
    CATEGORIES.iter().position(|(c, _)| *c == id)
}

fn form_of(draft: &PackDraft) -> PackForm {
    let license = &draft.license;
    PackForm {
        name: draft.name.clone(),
        version: draft.version.clone(),
        author: draft.author.clone(),
        license: license.text.clone(),
        license_url: license.url.clone(),
        commercial_maps: license.commercial_maps,
        vtt_export_baked: license.vtt_export_baked,
        embed_in_shared_files: license.embed_in_shared_files,
        redistribution: license.redistribution,
    }
}

impl Work {
    fn new(draft: PackDraft, path: Option<PathBuf>) -> Self {
        Self {
            draft,
            path,
            unsaved: false,
            picked: BTreeSet::new(),
            picture: None,
        }
    }

    fn row(&self, (n, asset): (usize, &PackAsset)) -> PackRow {
        let category =
            category_index(&asset.category).map_or(&*asset.category, |i| CATEGORIES[i].1);
        let mut meta = category.to_string();
        if !asset.tags.is_empty() {
            meta += &format!(" · {}", asset.tags.join(", "));
        }
        PackRow {
            name: asset.name.clone(),
            meta,
            picked: self.picked.contains(&n),
        }
    }

    fn picked_assets(&self) -> impl Iterator<Item = &PackAsset> {
        self.picked.iter().filter_map(|&n| self.draft.assets.get(n))
    }

    /// The tags all picked images have.
    fn common_tags(&self) -> Vec<String> {
        let Some(first) = self.picked_assets().next() else {
            return Vec::new();
        };
        first
            .tags
            .iter()
            .filter(|t| self.picked_assets().all(|a| a.has_tag(t)))
            .cloned()
            .collect()
    }

    fn picked_view(&self) -> Option<PackPicked> {
        let first = self.picked_assets().next()?;
        let same = self.picked_assets().all(|a| a.category == first.category);
        Some(PackPicked {
            count: self.picked.len(),
            name: (self.picked.len() == 1).then(|| first.name.clone()),
            category: category_index(&first.category).filter(|_| same),
            tags: self.common_tags().join(", "),
            colorable: self.picked_assets().all(|a| a.has_tag(COLORABLE_TAG)),
            wall_mounted: self.picked_assets().all(|a| a.has_tag(WALL_MOUNTED_TAG)),
        })
    }

    fn edit(&mut self, edit: PackEdit) {
        if matches!(edit, PackEdit::Remove) {
            let picked = std::mem::take(&mut self.picked);
            let mut n = 0;
            self.draft.assets.retain(|_| {
                n += 1;
                !picked.contains(&(n - 1))
            });
            return;
        }
        let common = self.common_tags();
        for &n in &self.picked {
            let Some(asset) = self.draft.assets.get_mut(n) else {
                continue;
            };
            match &edit {
                PackEdit::Name(name) if !name.trim().is_empty() => {
                    asset.name = name.trim().into();
                }
                PackEdit::Category(index) => {
                    if let Some((id, _)) = CATEGORIES.get(*index) {
                        asset.category = (*id).into();
                    }
                }
                PackEdit::Tags(text) => {
                    for tag in &common {
                        asset.set_tag(tag, false);
                    }
                    for tag in parse_tags(text) {
                        asset.set_tag(&tag, true);
                    }
                }
                PackEdit::Colorable(on) => asset.set_tag(COLORABLE_TAG, *on),
                PackEdit::WallMounted(on) => asset.set_tag(WALL_MOUNTED_TAG, *on),
                PackEdit::Name(_) | PackEdit::Remove => {}
            }
        }
    }
}

impl Bench {
    fn say(&mut self, note: String) {
        self.note = note;
        self.show();
    }

    /// Works the view out anew, after any change.
    fn show(&mut self) {
        self.view = self.work.as_ref().map(|work| PackView {
            form: form_of(&work.draft),
            rows: work
                .draft
                .assets
                .iter()
                .enumerate()
                .map(|a| work.row(a))
                .collect(),
            picked: work.picked_view(),
            categories: CATEGORIES.iter().map(|(_, name)| (*name).into()).collect(),
            tag_sets: work
                .draft
                .tag_sets
                .iter()
                .map(|(name, tags)| PackTagSet {
                    name: name.clone(),
                    tags: tags.join(", "),
                })
                .collect(),
            note: self.note.clone(),
            share: self.share,
            busy: self.busy,
            unsaved: work.unsaved,
        });
    }

    fn start(&mut self, note: String, share: Option<f32>) {
        self.busy = true;
        self.share = share;
        self.say(note);
    }

    fn done(&mut self, note: String) {
        self.busy = false;
        self.share = None;
        self.say(note);
    }
}

impl Session {
    /// The pack being built; `None` before the builder was used.
    pub fn pack_view(&self) -> Option<&PackView> {
        self.bench.view.as_ref()
    }

    /// The first picked image of the pack.
    pub fn pack_picture(&self) -> Option<&Picture> {
        let work = self.bench.work.as_ref()?;
        work.picture.as_ref().map(|(_, _, picture)| picture)
    }

    fn pack_filter(format: PackFormat) -> FileFilter {
        let name = match format {
            PackFormat::Sloth => "MapSloth pack",
            PackFormat::Dungeondraft => "Dungeondraft pack",
        };
        FileFilter {
            name: name.into(),
            extensions: vec![format.extension().into()],
        }
    }

    /// The builder was opened: with the pack left in it, or an empty one.
    pub(crate) fn open_pack_builder(&mut self, ids: &mut dyn IdGenerator) {
        if self.bench.work.is_none() {
            self.start_pack(ids);
        }
    }

    fn start_pack(&mut self, ids: &mut dyn IdGenerator) {
        self.bench.work = Some(Work::new(PackDraft::new(ids.next_id()), None));
        self.bench.say("Add images or a folder of them.".into());
    }

    /// Goes on with `then` once unsaved changes are dealt with.
    pub(crate) fn leave_pack(&mut self, then: Then, cx: &mut Context) {
        if self.bench.busy {
            self.set_status("The pack builder is still busy".into());
            return;
        }
        match &self.bench.work {
            Some(work) if work.unsaved => {
                let map = if work.draft.name.is_empty() {
                    "Untitled pack".into()
                } else {
                    work.draft.name.clone()
                };
                self.ask(Event::AskSaveChanges { map }, Pending::PackChanges(then));
            }
            _ => self.pack_left(then, cx),
        }
    }

    pub(crate) fn pack_changes_answered(
        &mut self,
        then: Then,
        choice: SaveChoice,
        cx: &mut Context,
    ) {
        match choice {
            SaveChoice::Save => {
                self.bench.then = Some(then);
                self.save_pack(PackFormat::Sloth, false);
            }
            SaveChoice::Discard => {
                if let Some(work) = &mut self.bench.work {
                    work.unsaved = false;
                }
                self.pack_left(then, cx);
            }
            SaveChoice::Cancel => {}
        }
    }

    fn pack_left(&mut self, then: Then, cx: &mut Context) {
        match then {
            Then::New => self.start_pack(cx.ids),
            Then::Open => {
                let filters = vec![Self::pack_filter(PackFormat::Sloth)];
                self.ask(
                    Event::AskPath(PathRequest::Open { filters }),
                    Pending::PackOpen,
                );
            }
            Then::Close => self.close_allowed = true,
        }
    }

    /// Whether closing has to wait for the pack's changes.
    pub(crate) fn pack_unsaved(&self) -> bool {
        self.bench.work.as_ref().is_some_and(|w| w.unsaved) || self.bench.busy
    }

    pub(crate) fn pack_open_picked(&mut self, path: PathBuf) {
        let builder = Arc::clone(&self.ports.packs);
        self.bench.start("Opening the pack…".into(), None);
        self.spawn(move |report| {
            let opened = builder.open(&path);
            report.send(move |session| match opened {
                Ok(draft) => {
                    let note = format!("Opened {}", images(draft.assets.len()));
                    session.bench.work = Some(Work::new(draft, Some(path)));
                    session.bench.done(note);
                }
                Err(e) => {
                    session.bench.done(String::new());
                    session.fail("Could not open the pack", e.to_string());
                }
            });
        });
    }

    /// Asks for images to add.
    pub(crate) fn add_pack_images(&mut self) {
        let filter = FileFilter {
            name: "Images".into(),
            extensions: ["png", "webp", "jpg", "jpeg"].map(String::from).into(),
        };
        self.ask_for_pack(Event::AskImages { filter }, Pending::PackImages);
    }

    /// Asks for a folder whose images to add.
    pub(crate) fn add_pack_folder(&mut self) {
        self.ask_for_pack(Event::AskPath(PathRequest::Folder), Pending::PackFolder);
    }

    fn ask_for_pack(&mut self, event: Event, pending: Pending) {
        if self.bench.work.is_some() && !self.bench.busy {
            self.ask(event, pending);
        }
    }

    pub(crate) fn pack_images_picked(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() || self.bench.busy {
            return;
        }
        let builder = Arc::clone(&self.ports.packs);
        self.bench.start("Looking for images…".into(), None);
        self.spawn(move |report| {
            let mut found = Vec::new();
            let mut errors = Vec::new();
            for path in &paths {
                match builder.images(path) {
                    Ok(images) => found.extend(images),
                    Err(e) => errors.push(e.to_string()),
                }
            }
            report.send(move |session| session.pack_images_found(found, &errors));
        });
    }

    fn pack_images_found(&mut self, found: Vec<PackAsset>, errors: &[String]) {
        let Some(work) = &mut self.bench.work else {
            return;
        };
        let count = found.len();
        let first = work.draft.assets.len();
        let added = work.draft.add(found);
        if added > 0 {
            work.unsaved = true;
            // What came in is picked, to be tagged at once.
            work.picked = (first..first + added).collect();
        }
        let mut note = match (count, added) {
            (0, _) => "No images found".to_string(),
            (_, added) => format!("Added {}", images(added)),
        };
        if added < count {
            note += &format!(" – {} there already", count - added);
        }
        if !errors.is_empty() {
            note += &format!(" – {}", errors.join("; "));
        }
        self.bench.done(note);
        self.show_pack_picture();
    }

    /// Image `row` was clicked: it alone is picked, or with `more` it joins
    /// or leaves the picked ones.
    pub(crate) fn pick_pack_row(&mut self, row: usize, more: bool) {
        let Some(work) = &mut self.bench.work else {
            return;
        };
        if row >= work.draft.assets.len() {
            return;
        }
        if !more {
            work.picked = BTreeSet::from([row]);
        } else if !work.picked.remove(&row) {
            work.picked.insert(row);
        }
        self.bench.show();
        self.show_pack_picture();
    }

    /// Picks every image, or none.
    pub(crate) fn pick_pack_rows(&mut self, all: bool) {
        if let Some(work) = &mut self.bench.work {
            let count = if all { work.draft.assets.len() } else { 0 };
            work.picked = (0..count).collect();
            self.bench.show();
            self.show_pack_picture();
        }
    }

    /// Gets the first picked image, unless it shows already.
    fn show_pack_picture(&mut self) {
        let Some(work) = &mut self.bench.work else {
            return;
        };
        let Some(asset) = work.picked_assets().next().cloned() else {
            work.picture = None;
            return;
        };
        let shown = |(file, offset, _): &(PathBuf, Option<u64>, Picture)| {
            *file == asset.file && *offset == asset.offset
        };
        if work.picture.as_ref().is_some_and(shown) {
            return;
        }
        work.picture = None;
        let builder = Arc::clone(&self.ports.packs);
        self.spawn(move |report| {
            // An image that can't be read is told when the pack is written.
            let Ok(picture) = builder.picture(&asset, PICTURE_SIDE) else {
                return;
            };
            report.send(move |session| {
                let Some(work) = &mut session.bench.work else {
                    return;
                };
                let still = work
                    .picked_assets()
                    .next()
                    .is_some_and(|a| a.file == asset.file && a.offset == asset.offset);
                if still {
                    let picture = Picture(Arc::new(picture));
                    work.picture = Some((asset.file, asset.offset, picture));
                }
            });
        });
    }

    /// Changes the pack, unless it is being written.
    fn change_pack(&mut self, change: impl FnOnce(&mut Work)) {
        if self.bench.busy {
            return;
        }
        if let Some(work) = &mut self.bench.work {
            let before = work.draft.clone();
            change(work);
            work.unsaved |= work.draft != before;
            self.bench.show();
        }
    }

    pub(crate) fn set_pack_form(&mut self, form: PackForm) {
        self.change_pack(|work| {
            work.draft.name = form.name;
            work.draft.version = form.version;
            work.draft.author = form.author;
            work.draft.license = PackLicense {
                text: form.license,
                url: form.license_url,
                commercial_maps: form.commercial_maps,
                vtt_export_baked: form.vtt_export_baked,
                embed_in_shared_files: form.embed_in_shared_files,
                redistribution: form.redistribution,
            };
        });
    }

    pub(crate) fn edit_pack_images(&mut self, edit: PackEdit) {
        self.change_pack(|work| work.edit(edit));
        self.show_pack_picture();
    }

    /// Gives tag set `name` the tags typed; without any, it goes.
    pub(crate) fn set_pack_tag_set(&mut self, name: &str, tags: &str) {
        let (name, tags) = (name.trim().to_string(), parse_tags(tags));
        self.change_pack(|work| {
            let sets: &mut BTreeMap<_, _> = &mut work.draft.tag_sets;
            if tags.is_empty() {
                sets.remove(&name);
            } else if !name.is_empty() {
                sets.insert(name, tags);
            }
        });
    }

    /// Writes the pack: the `.slothpack` to its file, else asks where.
    /// With `import`, the library takes it in.
    pub(crate) fn save_pack(&mut self, format: PackFormat, import: bool) {
        let Some(work) = &self.bench.work else {
            return;
        };
        if self.bench.busy {
            return;
        }
        let missing = if work.draft.name.trim().is_empty() {
            Some("Give the pack a name first")
        } else if work.draft.assets.is_empty() {
            Some("Add images first")
        } else {
            None
        };
        if let Some(missing) = missing {
            self.bench.then = None;
            self.bench.say(missing.into());
            self.set_status(missing.into());
            return;
        }
        if let (PackFormat::Sloth, Some(path)) = (format, &work.path) {
            let path = path.clone();
            self.write_pack(path, format, import);
            return;
        }
        let name = file_names::fitted(&work.draft.name).unwrap_or_else(|| "Pack".into());
        let request = PathRequest::Save {
            suggested: format!("{name}.{}", format.extension()),
            filter: Self::pack_filter(format),
        };
        self.ask(Event::AskPath(request), Pending::PackPath(format, import));
    }

    /// Where to was not answered: what waited for the save doesn't happen.
    pub(crate) fn pack_not_saved(&mut self) {
        self.bench.then = None;
    }

    pub(crate) fn pack_path_picked(&mut self, mut path: PathBuf, format: PackFormat, import: bool) {
        let named = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(format.extension()));
        if !named {
            // A name may have dots of its own (`Ruins v1.2`).
            let mut name = path.file_name().unwrap_or_default().to_os_string();
            name.push(format!(".{}", format.extension()));
            path.set_file_name(name);
        }
        self.write_pack(path, format, import);
    }

    fn write_pack(&mut self, path: PathBuf, format: PackFormat, import: bool) {
        let Some(work) = &self.bench.work else {
            return;
        };
        let draft = work.draft.clone();
        let builder = Arc::clone(&self.ports.packs);
        self.bench.start("Writing the pack…".into(), Some(0.0));
        let title = format!("Pack: {}", draft.name.trim());
        let task = self.begin(Kind::Other, title, "Writing the pack…".into());
        self.spawn(move |report| {
            let mut told = 0;
            let mut progress = |done: usize, total: usize| {
                let percent = done * 100 / total.max(1);
                if percent > told {
                    told = percent;
                    let share = percent as f32 / 100.0;
                    let note = format!("Writing the pack: {percent} %");
                    let shown = note.clone();
                    report.send(move |session| session.bench.start(shown, Some(share)));
                    return task.tell(&note, Some(share));
                }
                Ok(())
            };
            let written = builder.write(&draft, &path, format, &mut progress);
            // An own pack's images are in it from now on.
            let kept = match (&written, format) {
                (Ok(()), PackFormat::Sloth) => builder.open(&path).ok(),
                _ => None,
            };
            let outcome = match &written {
                Ok(()) => Outcome::Done(format!("Saved to {}", path.display()), vec![path.clone()]),
                Err(AssetError::Cancelled) => {
                    Outcome::Stopped("Stopped, nothing was written".into())
                }
                Err(e) => Outcome::Failed(e.to_string()),
            };
            task.end(outcome, move |session, cx| match written {
                Ok(()) => session.pack_written(&path, format, kept, import, cx),
                Err(e) => {
                    session.bench.then = None;
                    if e == AssetError::Cancelled {
                        session.bench.done("Stopped, nothing was written".into());
                    } else {
                        // The builder is in front of the activities.
                        session.bench.done(String::new());
                        session.fail("Could not write the pack", e.to_string());
                    }
                }
            });
        });
    }

    fn pack_written(
        &mut self,
        path: &Path,
        format: PackFormat,
        kept: Option<PackDraft>,
        import: bool,
        cx: &mut Context,
    ) {
        if let (Some(work), PackFormat::Sloth) = (&mut self.bench.work, format) {
            work.unsaved = false;
            work.path = Some(path.into());
            if let Some(draft) = kept.filter(|d| d.assets.len() == work.draft.assets.len()) {
                work.draft = draft;
            }
        }
        self.bench.done(format!("Saved to {}", path.display()));
        if import {
            self.import_picked(vec![path.into()]);
        }
        if let Some(then) = self.bench.then.take() {
            self.leave_pack(then, cx);
        }
    }
}
