//! Scenarios of the pack builder (ADR-0131).

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

use mapsloth_application::{
    pack_builder::{PackAsset, PackBuilder, PackDraft, PackFormat},
    ports::{AssetError, DecodedImage},
};

use crate::{Answer, Event, Intent, PackEdit, PackView, PathRequest, SaveChoice, tests::Fixture};

/// Finds two images in a folder and one at any other path; keeps what is
/// written.
#[derive(Default)]
pub(crate) struct NotePackBuilder {
    written: Mutex<Vec<(PathBuf, PackFormat, PackDraft)>>,
}

fn image(file: PathBuf) -> PackAsset {
    PackAsset {
        name: file.file_stem().unwrap().to_string_lossy().into(),
        file,
        offset: None,
        size: 1,
        category: "objects".into(),
        tags: vec!["Town".into()],
    }
}

impl PackBuilder for NotePackBuilder {
    fn images(&self, path: &Path) -> Result<Vec<PackAsset>, AssetError> {
        if path.starts_with("/gone") {
            return Err(AssetError::Io("it is gone".into()));
        }
        Ok(match path.extension() {
            None => ["Barrel", "Crate"].map(|n| image(path.join(n))).into(),
            Some(_) => vec![image(path.into())],
        })
    }
    fn open(&self, path: &Path) -> Result<PackDraft, AssetError> {
        let written = self.written.lock().unwrap();
        let found = written.iter().rev().find(|(p, ..)| p == path);
        found
            .map(|(.., draft)| draft.clone())
            .ok_or_else(|| AssetError::Invalid("no pack".into()))
    }
    fn write(
        &self,
        draft: &PackDraft,
        path: &Path,
        format: PackFormat,
        progress: &mut mapsloth_application::progress::Progress<'_>,
    ) -> Result<(), AssetError> {
        if path.starts_with("/full") {
            return Err(AssetError::Io("disk full".into()));
        }
        progress(1, 2)?;
        let mut written = self.written.lock().unwrap();
        written.push((path.into(), format, draft.clone()));
        Ok(())
    }
    fn picture(&self, _: &PackAsset, _: u32) -> Result<DecodedImage, AssetError> {
        Ok(DecodedImage {
            width: 1,
            height: 1,
            rgba: vec![9; 4],
        })
    }
}

fn view(f: &Fixture) -> PackView {
    f.session.pack_view().cloned().expect("a pack")
}

/// Polls until the builder is no longer busy; what came out.
fn wait(f: &mut Fixture) -> Vec<Event> {
    let mut out = Vec::new();
    for _ in 0..500 {
        out.extend(f.send(Intent::Poll));
        if !view(f).busy {
            return out;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the builder didn't finish");
}

fn add(f: &mut Fixture, folder: &str) {
    let asked = f.send(Intent::AddPackFolder);
    assert_eq!(asked, [Event::AskPath(PathRequest::Folder)]);
    f.send(Intent::Answer(Answer::Path(Some(folder.into()))));
    wait(f);
}

/// A pack called "Ruins" with a barrel and a crate.
fn built() -> Fixture {
    let mut f = Fixture::new();
    assert!(f.session.pack_view().is_none());
    f.send(Intent::OpenPackBuilder);
    add(&mut f, "/art");
    let mut form = view(&f).form;
    form.name = "Ruins".into();
    f.send(Intent::SetPackForm(form));
    f
}

fn save(f: &mut Fixture, format: PackFormat) -> Vec<Event> {
    f.send(Intent::SavePack {
        format,
        import: false,
    })
}

fn answer_path(f: &mut Fixture, path: &str) -> Vec<Event> {
    let mut out = f.send(Intent::Answer(Answer::Path(Some(path.into()))));
    out.extend(wait(f));
    out
}

fn metas(f: &Fixture) -> Vec<String> {
    let row = |r: crate::PackRow| format!("{}: {}", r.name, r.meta);
    view(f).rows.into_iter().map(row).collect()
}

#[test]
fn images_come_from_folders_and_files_and_are_picked() {
    let mut f = built();
    assert_eq!(
        metas(&f),
        ["Barrel: Objects · Town", "Crate: Objects · Town"]
    );
    assert_eq!(view(&f).picked.unwrap().count, 2, "what came in");
    assert!(view(&f).unsaved);
    let asked = f.send(Intent::AddPackImages);
    let [Event::AskImages { filter }] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert!(filter.extensions.contains(&"webp".into()));
    let paths = ["/art/Barrel", "/x/Rug.png", "/gone/a.png"].map(PathBuf::from);
    f.send(Intent::Answer(Answer::Paths(paths.into())));
    wait(&mut f);
    let v = view(&f);
    assert_eq!(v.rows.len(), 5, "{:?}", v.rows);
    assert!(
        v.note.contains("Added 3") && v.note.contains("gone"),
        "{}",
        v.note
    );
    add(&mut f, "/art");
    assert_eq!(view(&f).note, "Added 0 images – 2 there already");
}

#[test]
fn the_picked_images_are_changed_together() {
    let mut f = built();
    f.send(Intent::PickPackImage {
        row: 0,
        more: false,
    });
    f.send(Intent::EditPackImages(PackEdit::Tags("Town, Wood".into())));
    f.send(Intent::EditPackImages(PackEdit::Name("Old barrel".into())));
    f.send(Intent::EditPackImages(PackEdit::Name(" ".into())));
    f.send(Intent::PickPackImage { row: 1, more: true });
    let picked = view(&f).picked.unwrap();
    assert_eq!(
        (picked.count, picked.name, picked.tags.as_str()),
        (2, None, "Town")
    );
    f.send(Intent::EditPackImages(PackEdit::Tags("City".into())));
    f.send(Intent::EditPackImages(PackEdit::Category(3)));
    f.send(Intent::EditPackImages(PackEdit::Colorable(true)));
    assert_eq!(
        metas(&f),
        [
            "Old barrel: Walls · Wood, City, Colorable",
            "Crate: Walls · City, Colorable"
        ],
        "a tag only one of them has stays"
    );
    assert!(view(&f).picked.unwrap().colorable);
    f.send(Intent::PickPackImage { row: 1, more: true });
    f.send(Intent::EditPackImages(PackEdit::Remove));
    assert_eq!(view(&f).rows.len(), 1);
    assert_eq!(view(&f).picked, None);
    f.send(Intent::PickPackImages(true));
    assert_eq!(view(&f).picked.unwrap().count, 1);
    f.send(Intent::PickPackImages(false));
    assert_eq!(view(&f).picked, None);
}

#[test]
fn tag_sets_go_with_their_last_tag() {
    let mut f = built();
    let set = |tags: &str| Intent::SetPackTagSet {
        name: " Places ".into(),
        tags: tags.into(),
    };
    f.send(set("Town, City"));
    let sets = view(&f).tag_sets;
    assert_eq!(
        (sets[0].name.as_str(), sets[0].tags.as_str()),
        ("Places", "Town, City")
    );
    f.send(set(""));
    assert!(view(&f).tag_sets.is_empty());
}

#[test]
fn the_first_picked_image_is_shown() {
    let mut f = built();
    f.send(Intent::PickPackImage {
        row: 1,
        more: false,
    });
    for _ in 0..500 {
        f.send(Intent::Poll);
        if f.session.pack_picture().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(f.session.pack_picture().is_some());
    f.send(Intent::PickPackImages(false));
    assert!(f.session.pack_picture().is_none());
}

#[test]
fn a_pack_is_saved_to_its_file_and_exported_for_dungeondraft() {
    let mut f = built();
    let asked = save(&mut f, PackFormat::Sloth);
    let [Event::AskPath(PathRequest::Save { suggested, .. })] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(suggested, "Ruins.slothpack");
    answer_path(&mut f, "/packs/Ruins v1.2");
    let file = Path::new("/packs").join("Ruins v1.2.slothpack");
    assert_eq!(view(&f).note, format!("Saved to {}", file.display()));
    assert!(!view(&f).unsaved);
    f.send(Intent::EditPackImages(PackEdit::WallMounted(true)));
    assert!(view(&f).unsaved);
    assert_eq!(save(&mut f, PackFormat::Sloth), [], "it knows where");
    wait(&mut f);
    let asked = save(&mut f, PackFormat::Dungeondraft);
    assert!(matches!(
        asked[..],
        [Event::AskPath(PathRequest::Save { .. })]
    ));
    answer_path(&mut f, "/packs/Ruins.dungeondraft_pack");
    let written = f.packs.written.lock().unwrap();
    let files: Vec<_> = written
        .iter()
        .map(|(p, format, _)| (p.as_path(), *format))
        .collect();
    let own = (file.as_path(), PackFormat::Sloth);
    let other = (
        Path::new("/packs/Ruins.dungeondraft_pack"),
        PackFormat::Dungeondraft,
    );
    assert_eq!(files, [own, own, other]);
}

#[test]
fn what_is_missing_is_said_and_a_full_disk_told() {
    let mut f = Fixture::new();
    f.send(Intent::OpenPackBuilder);
    assert_eq!(save(&mut f, PackFormat::Sloth), []);
    assert_eq!(view(&f).note, "Give the pack a name first");
    let mut form = view(&f).form;
    form.name = "Ruins".into();
    f.send(Intent::SetPackForm(form));
    assert_eq!(save(&mut f, PackFormat::Sloth), []);
    assert_eq!(view(&f).note, "Add images first");
    add(&mut f, "/art");
    save(&mut f, PackFormat::Sloth);
    let told = answer_path(&mut f, "/full/a.slothpack");
    assert!(matches!(&told[..], [Event::Error { message, .. }] if message.contains("disk full")));
    assert!(view(&f).unsaved);
}

#[test]
fn another_pack_asks_about_unsaved_changes() {
    let mut f = built();
    let ask = [Event::AskSaveChanges {
        map: "Ruins".into(),
    }];
    assert_eq!(f.send(Intent::NewPack), ask);
    f.send(Intent::Answer(Answer::SaveChanges(SaveChoice::Cancel)));
    assert_eq!(view(&f).rows.len(), 2);
    // Saved first, then the new one comes.
    assert_eq!(f.send(Intent::NewPack), ask);
    f.send(Intent::Answer(Answer::SaveChanges(SaveChoice::Save)));
    answer_path(&mut f, "/packs/Ruins.slothpack");
    assert!(view(&f).rows.is_empty());
    // And back to the saved one.
    let asked = f.send(Intent::OpenPack);
    assert!(matches!(
        asked[..],
        [Event::AskPath(PathRequest::Open { .. })]
    ));
    answer_path(&mut f, "/packs/Ruins.slothpack");
    assert_eq!((view(&f).rows.len(), view(&f).unsaved), (2, false));
}

#[test]
fn closing_the_app_asks_about_the_pack() {
    let mut f = built();
    let asked = f.send(Intent::Close);
    assert_eq!(
        asked,
        [Event::AskSaveChanges {
            map: "Ruins".into()
        }]
    );
    f.send(Intent::Answer(Answer::SaveChanges(SaveChoice::Cancel)));
    assert!(!f.session.take_close_allowed());
    f.send(Intent::Close);
    f.send(Intent::Answer(Answer::SaveChanges(SaveChoice::Discard)));
    assert!(f.session.take_close_allowed());
}
