//! Scenarios of background jobs: exporting and importing packs.

use std::path::PathBuf;

use mapsloth_application::testing::EmptyAssetLibrary;

use crate::{
    Answer, Event, Intent, PathRequest,
    import::import_all,
    tests::{Fixture, PackLibrary},
};

fn status(f: &mut Fixture) -> String {
    f.session.take_status().unwrap_or_default()
}

/// Exports to `<dir>/<name>` (as picked in the file dialog).
fn export(f: &mut Fixture, dir: &std::path::Path, name: &str) -> Vec<Event> {
    let asked = f.send(Intent::Export {
        format: 0,
        images: 0,
        ppc: 50,
    });
    let [Event::AskPath(PathRequest::Export { suggested, filters })] = asked.as_slice() else {
        panic!("asks where to export: {asked:?}");
    };
    assert_eq!(suggested, "Untitled map");
    assert_eq!(filters[0].extensions, ["note"]);
    f.send(Intent::Answer(Answer::Path(Some(dir.join(name)))))
}

#[test]
fn an_export_bakes_in_the_background_into_a_folder_of_its_own() {
    let mut f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(export(&mut f, dir.path(), "cave"), vec![]);
    assert!(f.session.exporting());
    assert_eq!(status(&mut f), "Exporting Note at 50 px per cell…");
    f.send(Intent::Export {
        format: 0,
        images: 0,
        ppc: 50,
    });
    assert_eq!(status(&mut f), "An export is still running");
    let news = f.wait_for_jobs(1);
    assert!(!f.session.exporting());
    let written: PathBuf = dir.path().join("cave").join("cave.note");
    assert_eq!(status(&mut f), format!("Exported to {}", written.display()));
    assert_eq!(
        *f.exporter.written.lock().unwrap(),
        std::slice::from_ref(&written)
    );
    assert!(
        f.repository_has(&written.with_extension("slothmap")),
        "the map goes along (ADR-0096)"
    );
    let [Event::Exported { files }] = news.as_slice() else {
        panic!("says it's done: {news:?}");
    };
    assert_eq!(files, &[written], "what there is to share");
}

#[test]
fn exporting_again_asks_before_replacing_the_files() {
    let mut f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    export(&mut f, dir.path(), "cave.note");
    f.wait_for_jobs(1);
    let asked = export(&mut f, dir.path(), "keep.note");
    assert!(asked.is_empty(), "another export, other files");
    f.wait_for_jobs(2);
    // The same name again: its folder's files would be replaced, and the
    // file dialog didn't ask about them.
    let asked = export(&mut f, dir.path(), "cave.note");
    let [Event::AskReplaceFiles { files, .. }] = asked.as_slice() else {
        panic!("asks: {asked:?}");
    };
    assert_eq!(files, &["cave.note".to_string()]);
    f.send(Intent::Answer(Answer::ReplaceFiles(false)));
    assert_eq!(status(&mut f), "Export cancelled");
    assert!(!f.session.exporting());
    // Picked in its own folder, the file dialog has asked already.
    let asked = export(&mut f, &dir.path().join("cave"), "cave.note");
    assert!(asked.is_empty(), "{asked:?}");
    f.wait_for_jobs(3);
    assert_eq!(f.exporter.written.lock().unwrap().len(), 3);
}

#[test]
fn a_map_copy_that_cannot_be_saved_stops_the_export() {
    let mut f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    f.break_storage();
    export(&mut f, dir.path(), "cave");
    let failed = f.wait_for_jobs(1);
    let [Event::Error { title, message }] = failed.as_slice() else {
        panic!("reports it: {failed:?}");
    };
    assert_eq!(title, "Export failed");
    assert!(message.contains("disk full"), "{message}");
    assert!(!f.session.exporting());
    assert!(f.exporter.written.lock().unwrap().is_empty());
}

#[test]
fn the_export_summary_says_what_gets_written() {
    let f = Fixture::new();
    assert_eq!(f.session.export_formats(), ["Note"]);
    let (lines, issues) = f
        .session
        .export_summary(0, 100, &EmptyAssetLibrary)
        .unwrap();
    assert_eq!(lines, ["One image, 4000 × 3000 px (100 px per cell)"]);
    assert_eq!(issues, 0);
    assert!(
        f.session
            .export_summary(5, 100, &EmptyAssetLibrary)
            .is_none()
    );
}

/// The status lines seen while the session polls until `times` news.
fn statuses_until(f: &mut Fixture, times: usize) -> Vec<String> {
    let mut seen = Vec::new();
    for _ in 0..500 {
        f.send(Intent::Poll);
        if let Some(status) = f.session.take_status() {
            seen.push(status);
        }
        if f.changed.load(std::sync::atomic::Ordering::SeqCst) >= times && !f.session.importing() {
            return seen;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the import didn't finish: {seen:?}");
}

#[test]
fn packs_are_imported_one_after_another_with_progress() {
    let mut f = Fixture::new();
    let asked = f.send(Intent::ImportPacks);
    let [Event::AskPacks { filter }] = asked.as_slice() else {
        panic!("asks for packs: {asked:?}");
    };
    assert_eq!(filter.extensions, ["dungeondraft_pack", "slothpack"]);
    let packs = vec![
        PathBuf::from("/p/a.dungeondraft_pack"),
        PathBuf::from("/p/broken.dungeondraft_pack"),
    ];
    f.send(Intent::Answer(Answer::Paths(packs)));
    assert!(f.session.importing());
    assert_eq!(status(&mut f), "Looking at 2 sources…");
    assert_eq!(f.session.import_view().unwrap().share, None);
    let seen = statuses_until(&mut f, 1);
    assert_eq!(
        seen.last().unwrap(),
        "Imported 1 source, 2 new assets – 1 failed: broken.dungeondraft_pack: could not read asset files: not a pack"
    );
    let result = f.session.import_view().expect("the result stays");
    assert!(!result.running);
    assert_eq!(&result.text, seen.last().unwrap());
    // One poll applies all news; the UI shows the newest line.
    assert!(
        f.changed.load(std::sync::atomic::Ordering::SeqCst) >= 3,
        "two progress steps and the result signalled"
    );
    let events = f.send(Intent::Poll);
    assert!(events.is_empty(), "applied once: {events:?}");
}

#[test]
fn an_import_tells_how_much_of_all_packs_is_done() {
    let packs = ["a", "b"].map(|n| PathBuf::from(format!("/p/{n}")));
    let mut told = Vec::new();
    let result = import_all(&packs, &mut PackLibrary, &mut |text, share| {
        told.push((text, share));
    });
    let shares: Vec<f32> = told.iter().map(|(_, share)| *share).collect();
    // Each pack's start, then its two steps.
    assert_eq!(shares, [0.0, 0.25, 0.5, 0.5, 0.75, 1.0]);
    assert_eq!(told[0].0, "Importing a (1/2)…");
    assert_eq!(told[4].0, "Importing b (2/2): 1 of 2 assets");
    assert_eq!(result, "Imported 2 sources, 4 new assets");
}

#[test]
fn the_finished_import_refreshes_the_library() {
    let mut f = Fixture::new();
    f.send(Intent::ImportFolder);
    let events = f.send(Intent::Answer(Answer::Path(Some("/images/forest".into()))));
    assert!(events.is_empty());
    let done = loop {
        let events = f.send(Intent::Poll);
        if !f.session.importing() {
            break events;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert!(done.contains(&Event::LibraryImported), "{done:?}");
    assert!(
        f.session
            .search
            .asked
            .iter()
            .any(|(_, _, changed)| *changed),
        "the import searches again: {:?}",
        f.session.search.asked
    );
    assert_eq!(status(&mut f), "Imported 1 source, 2 new assets");
}

#[test]
fn packs_asking_not_to_be_read_are_listed_once_and_never_refused() {
    let mut f = Fixture::new();
    f.send(Intent::ImportPacks);
    let picked = vec![
        PathBuf::from("/p/nope-a.dungeondraft_pack"),
        PathBuf::from("/p/fine.dungeondraft_pack"),
        PathBuf::from("/p/nope-b.dungeondraft_pack"),
    ];
    let asked = f.send(Intent::Answer(Answer::Paths(picked.clone())));
    assert!(asked.is_empty(), "the packs are read on a job: {asked:?}");
    let asked = f.wait_for_jobs(1);
    assert_eq!(
        asked,
        vec![Event::AskImportRestricted {
            packs: vec![
                "nope-a.dungeondraft_pack by Someone".into(),
                "nope-b.dungeondraft_pack by Someone".into()
            ]
        }]
    );
    f.send(Intent::Answer(Answer::ImportRestricted(false)));
    assert_eq!(status(&mut f), "Import cancelled");
    assert!(!f.session.importing());
    f.send(Intent::ImportPacks);
    f.send(Intent::Answer(Answer::Paths(picked)));
    f.wait_for_jobs(2);
    f.send(Intent::Answer(Answer::ImportRestricted(true)));
    assert!(f.session.importing(), "imported anyway (ADR-0031)");
    let seen = statuses_until(&mut f, 1);
    assert_eq!(seen.last().unwrap(), "Imported 3 sources, 6 new assets");
}

#[test]
fn nothing_picked_imports_nothing() {
    let mut f = Fixture::new();
    f.send(Intent::ImportPacks);
    f.send(Intent::Answer(Answer::Paths(Vec::new())));
    assert!(!f.session.importing());
    f.send(Intent::ImportFolder);
    f.send(Intent::Answer(Answer::Path(None)));
    assert!(!f.session.importing());
}
