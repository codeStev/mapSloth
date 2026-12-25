//! Scenarios of print mode: choosing levels, the preview made in the
//! background, another map on the back, saving the PDF.

use std::path::Path;

use mapsloth_application::{document::new_scene, ports::SequentialIdGenerator};

use crate::{Answer, Event, Intent, PathRequest, PrintForm, tests::Fixture};

fn status(f: &mut Fixture) -> String {
    f.session.take_status().unwrap_or_default()
}

/// A4 sheets, a suggested poster.
fn form() -> PrintForm {
    PrintForm {
        dpi: 0,
        margin: "5".into(),
        overlap: "10".into(),
        ..PrintForm::default()
    }
}

/// Polls until the preview is made (or failed).
fn wait_for_preview(f: &mut Fixture) {
    for _ in 0..1000 {
        f.send(Intent::Poll);
        if !f.session.print_busy() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the preview wasn't made");
}

#[test]
fn print_mode_puts_the_level_being_edited_on_the_front_and_previews_it() {
    let mut f = Fixture::new();
    f.send(Intent::EnterPrint(form()));
    assert!(f.session.print_active());
    assert_eq!(
        status(&mut f),
        "Print: choose the levels and sizes on the left; Esc goes back to the map."
    );
    let rows = f.session.print_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Ground floor");
    assert_eq!(rows[0].roles[rows[0].role], "Front");
    assert_eq!(rows[0].roles.len(), 3, "no level below to overlay");
    assert!(f.session.print_busy(), "made in the background");
    wait_for_preview(&mut f);
    let preview = f.session.print_preview().unwrap().as_ref().unwrap();
    assert!(preview.summary.last().unwrap().ends_with("in the PDF"));
    assert!(!preview.joined.is_empty());
    assert!(!preview.sheets.is_empty());
    assert!(!preview.duplex);
}

#[test]
fn nothing_chosen_gives_no_preview_but_says_why() {
    let mut f = Fixture::new();
    f.send(Intent::EnterPrint(form()));
    wait_for_preview(&mut f);
    f.send(Intent::SetPrintRole { row: 0, role: 0 });
    assert_eq!(f.session.print_rows()[0].role, 0);
    wait_for_preview(&mut f);
    let preview = f.session.print_preview().unwrap();
    assert!(preview.is_err(), "nothing to print: {preview:?}");
}

#[test]
fn a_map_can_be_fitted_onto_one_sheet() {
    let mut f = Fixture::new();
    f.send(Intent::EnterPrint(form()));
    wait_for_preview(&mut f);
    let preview = f.session.print_preview().unwrap().as_ref().unwrap();
    assert!(
        preview.summary[0].ends_with("1 square = 25.4 mm"),
        "{:?}",
        preview.summary
    );
    f.send(Intent::PrintChanged(PrintForm { scale: 1, ..form() }));
    wait_for_preview(&mut f);
    let preview = f.session.print_preview().unwrap().as_ref().unwrap();
    assert!(
        preview.summary[0].contains(": 1 sheet,"),
        "{:?}",
        preview.summary
    );
    f.send(Intent::PrintChanged(PrintForm {
        scale: 2,
        cell: "12,5".into(),
        ..form()
    }));
    wait_for_preview(&mut f);
    let preview = f.session.print_preview().unwrap().as_ref().unwrap();
    assert!(preview.summary[0].ends_with("1 square = 12.5 mm"));
}

/// The corner of the first level on the joined poster.
fn corner(f: &Fixture) -> (f64, f64) {
    let preview = f.session.print_preview().unwrap().as_ref().unwrap();
    let c = preview.joined[0].places[0].corner;
    (c.x, c.y)
}

fn by_hand(f: &Fixture) -> bool {
    let preview = f.session.print_preview().unwrap().as_ref().unwrap();
    preview.by_hand
}

#[test]
fn levels_can_be_arranged_by_hand() {
    let mut f = Fixture::new();
    // On an A0 there is room beside the level.
    let form = PrintForm {
        result: 1,
        scale: 2,
        cell: "10".into(),
        ..form()
    };
    f.send(Intent::EnterPrint(form.clone()));
    // Unknown yet where it lies: nothing to move.
    f.send(Intent::TurnPrintLevel(0));
    wait_for_preview(&mut f);
    assert!(!by_hand(&f));
    assert_eq!(corner(&f), (0.0, 0.0));

    f.send(Intent::MovePrintLevel {
        level: 0,
        x: 250.0,
        y: 340.0,
    });
    wait_for_preview(&mut f);
    assert!(by_hand(&f));
    assert_eq!(corner(&f), (250.0, 340.0));
    // Its look changes, its place doesn't.
    f.send(Intent::PrintChanged(PrintForm {
        colour: 1,
        overlap: "12".into(),
        ..form.clone()
    }));
    wait_for_preview(&mut f);
    assert_eq!(corner(&f), (250.0, 340.0));

    f.send(Intent::TurnPrintLevel(0));
    wait_for_preview(&mut f);
    assert!(by_hand(&f));

    f.send(Intent::ArrangePrintLevels);
    wait_for_preview(&mut f);
    assert!(!by_hand(&f));
    assert_eq!(corner(&f), (0.0, 0.0));
}

#[test]
fn another_poster_size_arranges_the_levels_anew() {
    let mut f = Fixture::new();
    let a0 = PrintForm {
        result: 1,
        scale: 2,
        cell: "10".into(),
        ..form()
    };
    f.send(Intent::EnterPrint(a0.clone()));
    wait_for_preview(&mut f);
    f.send(Intent::MovePrintLevel {
        level: 0,
        x: 250.0,
        y: 340.0,
    });
    wait_for_preview(&mut f);
    f.send(Intent::PrintChanged(PrintForm { result: 2, ..a0 }));
    wait_for_preview(&mut f);
    assert!(!by_hand(&f));
    assert_eq!(corner(&f), (0.0, 0.0));
}

#[test]
fn leaving_drops_a_preview_still_underway() {
    let mut f = Fixture::new();
    f.send(Intent::EnterPrint(form()));
    f.send(Intent::LeavePrint);
    assert!(!f.session.print_active());
    assert!(!f.session.print_busy());
    assert_eq!(status(&mut f), "Back to the map.");
    std::thread::sleep(std::time::Duration::from_millis(200));
    f.send(Intent::Poll);
    assert!(f.session.print_preview().is_none(), "dropped");
    // Changes while print mode is off lay nothing out.
    f.send(Intent::PrintChanged(form()));
    assert!(!f.session.print_busy());
}

#[test]
fn another_map_s_level_goes_on_the_back() {
    let mut f = Fixture::new();
    let mut ids = SequentialIdGenerator::default();
    let mut other = new_scene(&mut ids);
    other.name = "Cellar".into();
    f.save_map(&other, Path::new("/maps/cellar.slothmap"));
    f.send(Intent::EnterPrint(form()));
    let asked = f.send(Intent::PickPrintMap);
    let [Event::AskPath(PathRequest::Open { filters })] = asked.as_slice() else {
        panic!("asks for the map: {asked:?}");
    };
    assert_eq!(filters[0].extensions, ["slothmap"]);
    f.send(Intent::Answer(Answer::Path(Some(
        "/maps/cellar.slothmap".into(),
    ))));
    assert_eq!(f.session.print_other_map(), Some("cellar"));
    let rows = f.session.print_rows();
    assert_eq!(rows[1].name, "Ground floor (cellar)");
    assert_eq!(rows[1].roles[rows[1].role], "Back");
    wait_for_preview(&mut f);
    let preview = f.session.print_preview().unwrap().as_ref().unwrap();
    assert!(preview.duplex, "both sides");
    f.send(Intent::DropPrintMap);
    assert_eq!(f.session.print_other_map(), None);
    assert_eq!(f.session.print_rows().len(), 1);
    // A map that can't be read is reported.
    f.send(Intent::PickPrintMap);
    let failed = f.send(Intent::Answer(Answer::Path(Some(
        "/maps/gone.slothmap".into(),
    ))));
    assert!(
        matches!(failed.as_slice(), [Event::Error { title, .. }] if title == "Could not open map")
    );
}

#[test]
fn the_print_is_saved_as_a_pdf_in_the_background() {
    let mut f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    f.send(Intent::EnterPrint(form()));
    let asked = f.send(Intent::SavePrint(form()));
    let [Event::AskPath(PathRequest::Save { suggested, filter })] = asked.as_slice() else {
        panic!("asks where: {asked:?}");
    };
    assert_eq!(suggested, "Untitled map.pdf");
    assert_eq!(filter.extensions, ["pdf"]);
    let path = dir.path().join("poster");
    f.send(Intent::Answer(Answer::Path(Some(path.clone()))));
    assert!(f.session.print_saving());
    let pdf = path.with_extension("pdf");
    assert_eq!(status(&mut f), format!("Printing to {}…", pdf.display()));
    let mut news = Vec::new();
    for _ in 0..1000 {
        news.extend(f.send(Intent::Poll));
        if !f.session.print_saving() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(
        status(&mut f),
        format!("Saved the print to {}", pdf.display())
    );
    assert!(pdf.exists());
    assert_eq!(news, [Event::Exported { files: vec![pdf] }]);
}

#[test]
fn a_print_is_written_for_the_printer() {
    let mut f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("print");
    f.send(Intent::EnterPrint(form()));
    f.send(Intent::PrintNow {
        form: PrintForm { flip: 1, ..form() },
        folder: folder.clone(),
    });
    assert!(f.session.print_saving());
    let mut news = Vec::new();
    for _ in 0..1000 {
        news.extend(f.send(Intent::Poll));
        if !f.session.print_saving() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let [Event::PrintReady(print)] = news.as_slice() else {
        panic!("ready to print: {news:?}");
    };
    assert_eq!(print.file, folder.join("Untitled map.pdf"));
    assert!(print.file.exists());
    assert_eq!((print.paper.width, print.paper.height), (210.0, 297.0));
    assert!(!print.two_sided && print.short_edge);
    assert_eq!(status(&mut f), "The print is ready");
}

#[test]
fn a_failed_print_is_reported() {
    let mut f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    f.send(Intent::EnterPrint(form()));
    f.send(Intent::SavePrint(form()));
    f.send(Intent::Answer(Answer::Path(Some(
        dir.path().join("broken.pdf"),
    ))));
    let mut events = Vec::new();
    for _ in 0..1000 {
        events.extend(f.send(Intent::Poll));
        if !f.session.print_saving() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Error { title, .. } if title == "Printing failed")),
        "{events:?}"
    );
    assert_eq!(
        status(&mut f),
        "Printing failed: could not write the export: the printer jammed"
    );
}
