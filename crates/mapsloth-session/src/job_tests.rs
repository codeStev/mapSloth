//! Scenarios of background jobs: exporting and importing packs.

use std::path::PathBuf;

use mapsloth_application::{progress::Cancelled, testing::EmptyAssetLibrary};

use crate::{
    ActivityState, Answer, Event, Intent, PathRequest, SaveChoice,
    activity::{Kind, Outcome},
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
    let a = f.activity();
    assert_eq!(a.title, "Export: Untitled map");
    assert_eq!(a.text, "Exporting Note at 50 px per cell…");
    assert!(a.state.runs() && a.can_stop);
    assert_eq!(status(&mut f), "", "the status line is the tools'");
    f.send(Intent::Export {
        format: 0,
        images: 0,
        ppc: 50,
    });
    assert_eq!(status(&mut f), "An export is still running");
    let news = f.wait_for_jobs(1);
    assert!(!f.session.exporting());
    let written: PathBuf = dir.path().join("cave").join("cave.note");
    let a = f.activity();
    assert_eq!(a.state, ActivityState::Done);
    assert_eq!(a.text, format!("Exported to {}", written.display()));
    assert_eq!(a.files, std::slice::from_ref(&written));
    assert!(!a.can_stop && !a.can_retry);
    assert_eq!(
        *f.exporter.written.lock().unwrap(),
        std::slice::from_ref(&written)
    );
    assert!(
        f.repository_has(&written.with_extension("slothmap")),
        "the map goes along (ADR-0096)"
    );
    assert_eq!(news, [], "nothing to answer");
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
    let events = f.wait_for_jobs(1);
    assert!(events.is_empty(), "no dialog in the way: {events:?}");
    let a = f.activity();
    assert_eq!(a.state, ActivityState::Failed);
    assert!(a.text.contains("disk full"), "{}", a.text);
    assert!(a.can_retry);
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

/// Polls until the import is over.
fn import_over(f: &mut Fixture) -> Vec<Event> {
    let mut events = Vec::new();
    for _ in 0..500 {
        events.extend(f.send(Intent::Poll));
        if !f.session.importing() {
            return events;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the import didn't finish");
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
    assert_eq!(f.activity().text, "Looking at 2 sources…");
    assert_eq!(f.session.import_view().unwrap().share, None);
    import_over(&mut f);
    let a = f.activity();
    assert_eq!(a.state, ActivityState::Failed, "not all came in");
    assert_eq!(
        a.text,
        "Imported 1 source, 2 new assets – 1 failed: broken.dungeondraft_pack: could not read asset files: not a pack"
    );
    let result = f.session.import_view().expect("the result stays");
    assert!(!result.running);
    assert_eq!(result.text, a.text);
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
        Ok(())
    });
    let shares: Vec<f32> = told.iter().map(|(_, share)| *share).collect();
    // Each pack's start, then its two steps.
    assert_eq!(shares, [0.0, 0.25, 0.5, 0.5, 0.75, 1.0]);
    assert_eq!(told[0].0, "Importing a (1/2)…");
    assert_eq!(told[4].0, "Importing b (2/2): 1 of 2 assets");
    assert_eq!(result.text(), "Imported 2 sources, 4 new assets");
}

#[test]
fn the_finished_import_refreshes_the_library() {
    let mut f = Fixture::new();
    f.send(Intent::ImportFolder);
    let events = f.send(Intent::Answer(Answer::Path(Some("/images/forest".into()))));
    assert!(events.is_empty());
    let done = import_over(&mut f);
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
    assert_eq!(f.activity().text, "Imported 1 source, 2 new assets");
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
    assert_eq!(status(&mut f), "", "a line would outlast the next import");
    assert!(f.session.activities().is_empty(), "it never began");
    assert!(!f.session.importing());
    f.send(Intent::ImportPacks);
    f.send(Intent::Answer(Answer::Paths(picked)));
    f.wait_for_jobs(2);
    f.send(Intent::Answer(Answer::ImportRestricted(true)));
    assert!(f.session.importing(), "imported anyway (ADR-0031)");
    import_over(&mut f);
    assert_eq!(f.activity().text, "Imported 3 sources, 6 new assets");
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

#[test]
fn a_stopped_import_keeps_what_came_in_and_goes_on_when_tried_again() {
    let packs = ["a", "b", "c"].map(|n| PathBuf::from(format!("/p/{n}")));
    let mut told = 0;
    let result = import_all(&packs, &mut PackLibrary, &mut |_, _| {
        told += 1;
        // In the middle of the second pack.
        if told > 4 { Err(Cancelled) } else { Ok(()) }
    });
    assert_eq!(
        result.text(),
        "Imported 1 source, 2 new assets – stopped, 2 sources left out"
    );

    let mut f = Fixture::new();
    f.send(Intent::ImportPacks);
    f.send(Intent::Answer(Answer::Paths(packs.to_vec())));
    let id = f.activity().id;
    f.send(Intent::StopActivity(id));
    let a = f.activity();
    assert_eq!((a.state, a.can_stop), (ActivityState::Stopping, false));
    import_over(&mut f);
    let a = f.activity();
    assert_eq!((a.id, a.state), (id, ActivityState::Stopped));
    f.send(Intent::RetryActivity(id));
    assert!(f.session.importing(), "tried again");
    import_over(&mut f);
    let a = f.activity();
    assert_eq!(a.state, ActivityState::Done);
    assert_eq!(a.text, "Imported 3 sources, 6 new assets");
    assert_eq!(f.session.activities().len(), 1, "the old entry is gone");
}

#[test]
fn the_summary_says_what_runs_or_how_the_last_one_went() {
    let mut f = Fixture::new();
    assert_eq!(f.session.activity_summary(), None);
    let first = f
        .session
        .begin(Kind::Other, "Print: Cave".into(), "…".into());
    first.tell("Printing page 1 of 2…", Some(0.5)).unwrap();
    f.send(Intent::Poll);
    let summary = |f: &Fixture| {
        let s = f.session.activity_summary().unwrap();
        (s.text, s.state, s.fresh)
    };
    let running = ("Print: Cave – 50 %".into(), ActivityState::Running, false);
    assert_eq!(summary(&f), running);
    let second = f
        .session
        .begin(Kind::Other, "Mod: Rooms".into(), "…".into());
    assert_eq!(summary(&f).0, "2 running");
    f.session
        .end(second, Outcome::Done("Installed".into(), Vec::new()));
    assert_eq!(summary(&f), running, "what runs goes first");
    f.session.end(first, Outcome::Failed("no paper".into()));
    f.send(Intent::ActivitiesSeen);
    assert_eq!(
        summary(&f),
        ("Mod: Rooms – done".into(), ActivityState::Done, false)
    );
    f.send(Intent::ClearActivities);
    assert_eq!(f.session.activity_summary(), None);
}

#[test]
fn work_that_breaks_down_counts_as_failed() {
    let mut f = Fixture::new();
    drop(
        f.session
            .begin(Kind::Export, "Export: Cave".into(), "…".into()),
    );
    f.send(Intent::Poll);
    assert_eq!(f.activity().state, ActivityState::Failed);
    assert!(!f.session.exporting());
}

#[test]
fn closing_asks_about_running_work_and_waits_until_it_stopped() {
    let mut f = Fixture::new();
    let task = f
        .session
        .begin(Kind::Export, "Export: Cave".into(), "…".into());
    let asked = |stopping| {
        [Event::AskStopWork {
            running: vec!["Export: Cave".into()],
            stopping,
        }]
    };
    assert_eq!(f.send(Intent::Close), asked(false));
    f.send(Intent::Answer(Answer::StopWork(false)));
    assert!(!f.session.take_close_allowed());
    assert_eq!(f.activity().state, ActivityState::Running, "it goes on");

    f.send(Intent::Close);
    f.send(Intent::Answer(Answer::StopWork(true)));
    assert_eq!(f.activity().state, ActivityState::Stopping);
    assert!(!f.session.take_close_allowed(), "not while it writes");
    task.end(Outcome::Stopped("Stopped".into()), |_, _| {});
    f.send(Intent::Poll);
    assert!(f.session.take_close_allowed());
}

#[test]
fn work_that_does_not_stop_need_not_be_waited_for() {
    let mut f = Fixture::new();
    f.edit();
    let _task = f
        .session
        .begin(Kind::Other, "Import: forest".into(), "…".into());
    f.send(Intent::Close);
    f.send(Intent::Answer(Answer::StopWork(true)));
    let asked = f.send(Intent::Close);
    assert!(
        matches!(asked[..], [Event::AskStopWork { stopping: true, .. }]),
        "{asked:?}"
    );
    let asked = f.send(Intent::Answer(Answer::StopWork(true)));
    assert!(
        matches!(asked[..], [Event::AskSaveChanges { .. }]),
        "the map's changes are asked about all the same: {asked:?}"
    );
    f.send(Intent::Answer(Answer::SaveChanges(SaveChoice::Discard)));
    assert!(f.session.take_close_allowed());
}
