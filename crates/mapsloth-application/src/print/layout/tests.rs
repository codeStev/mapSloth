use super::*;

fn level(key: usize, w: f64, h: f64) -> PrintLevel {
    PrintLevel {
        key,
        name: format!("Level {key}"),
        width: w,
        height: h,
    }
}

fn duplex_settings() -> PrintSettings {
    PrintSettings::default()
}

fn single() -> PrintLayout {
    layout(&[level(0, 30.0, 40.0)], &[], &PrintSettings::default()).unwrap()
}

fn double() -> PrintLayout {
    layout(
        &[level(0, 30.0, 40.0)],
        &[level(1, 28.0, 38.0)],
        &duplex_settings(),
    )
    .unwrap()
}

fn faces(l: &PrintLayout) -> Vec<Face> {
    if l.duplex() {
        vec![Face::Front, Face::Back]
    } else {
        vec![Face::Front]
    }
}

#[test]
fn no_mark_shows_on_the_glued_poster() {
    for l in [single(), double()] {
        for sheet in &l.grid.sheets {
            for face in faces(&l) {
                let forbidden = forbidden(sheet, face);
                let visible = match face {
                    Face::Front => sheet.visible_front,
                    Face::Back => sheet.visible_back,
                };
                for mark in sheet_marks(&l.grid, sheet, face) {
                    assert!(mark.is_mark());
                    // Cut lines lie right at the cut, outside what shows;
                    // everything else keeps its clearance.
                    let keep_off = match mark {
                        Item::Line(Line { dash: Some(_), .. }) => visible,
                        _ => forbidden,
                    };
                    assert!(
                        !mark.bounds().overlaps(&keep_off),
                        "{} {face:?}: {mark:?} shows (visible {forbidden:?})",
                        sheet.label
                    );
                }
            }
        }
    }
}

#[test]
fn marks_lie_where_the_printer_prints() {
    for l in [single(), double()] {
        for sheet in &l.grid.sheets {
            let p = sheet.printed;
            let printable = RectMm::new(p.x - 0.2, p.y - 0.2, p.w + 0.4, p.h + 0.4);
            for face in faces(&l) {
                for mark in sheet_marks(&l.grid, sheet, face) {
                    assert!(
                        printable.contains(&mark.bounds()),
                        "{} {face:?}: {mark:?}",
                        sheet.label
                    );
                }
            }
        }
    }
}

/// The seam numbers printed on a sheet's face.
fn seam_numbers(l: &PrintLayout, sheet: &Sheet, face: Face) -> Vec<u32> {
    sheet_marks(&l.grid, sheet, face)
        .iter()
        .filter_map(|m| match m {
            Item::Text(t) => t.text.parse().ok(),
            _ => None,
        })
        .collect()
}

#[test]
fn each_seam_number_is_on_both_of_its_sheets() {
    for l in [single(), double()] {
        assert!(l.grid.seams > 0);
        for seam in 1..=l.grid.seams {
            for face in faces(&l) {
                let on: Vec<&str> = l
                    .grid
                    .sheets
                    .iter()
                    .filter(|s| seam_numbers(&l, s, face).contains(&seam))
                    .map(|s| s.label.as_str())
                    .collect();
                assert_eq!(on.len(), 2, "seam {seam} on {face:?}: {on:?}");
            }
        }
    }
}

#[test]
fn single_sided_glue_strips_are_hatched_only_under_the_neighbour() {
    let l = single();
    let a1 = l.grid.sheet(0, 0).unwrap();
    let hatches: Vec<RectMm> = sheet_marks(&l.grid, a1, Face::Front)
        .iter()
        .filter_map(|m| match m {
            Item::Hatch(h) => Some(h.rect),
            _ => None,
        })
        .collect();
    // Right and bottom strips.
    assert_eq!(hatches.len(), 2);
    for h in hatches {
        assert!(!h.overlaps(&a1.visible_front));
    }
}

#[test]
fn the_visible_map_is_all_printed() {
    for l in [single(), double()] {
        for sheet in &l.grid.sheets {
            for (placed, vis, back) in [
                (&l.front, sheet.visible_front, false),
                (&l.back, mirrored(sheet.visible_back, l.result.width), true),
            ] {
                if back && !l.duplex() {
                    continue;
                }
                let area = if back {
                    mirrored(sheet.printed, l.result.width)
                } else {
                    sheet.printed
                };
                let images: Vec<RectMm> = content(placed, &area)
                    .iter()
                    .filter_map(|i| match i {
                        Item::Map(m) => Some(m.clip),
                        _ => None,
                    })
                    .collect();
                for p in placed.iter() {
                    if let Some(shown) = intersection(&p.map, &vis) {
                        assert!(
                            images.iter().any(|i| i.contains(&shown)),
                            "{} back {back}: {shown:?} not printed",
                            sheet.label
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_turned_level_maps_its_cells_turned() {
    let placed = [Placed {
        level: level(7, 10.0, 20.0),
        map: RectMm::new(0.0, 0.0, cells_to_mm(20.0), cells_to_mm(10.0)),
        turned: true,
        name: None,
    }];
    // The whole level.
    let all = content(&placed, &RectMm::new(0.0, 0.0, 1000.0, 1000.0));
    let Item::Map(m) = &all[0] else { panic!() };
    assert_eq!(m.level, 7);
    assert!(m.turned);
    let c = m.cells;
    assert!((c.x).abs() < 1e-9 && (c.y).abs() < 1e-9);
    assert!((c.w - 10.0).abs() < 1e-9 && (c.h - 20.0).abs() < 1e-9);
    // The left half on paper is the level's bottom half (turned clockwise).
    let left = content(&placed, &RectMm::new(0.0, 0.0, cells_to_mm(10.0), 1000.0));
    let Item::Map(m) = &left[0] else { panic!() };
    assert!((m.cells.y - 10.0).abs() < 1e-9, "{:?}", m.cells);
    assert!((m.cells.h - 10.0).abs() < 1e-9);
    assert!((m.cells.w - 10.0).abs() < 1e-9);
}

#[test]
fn a_back_level_in_the_top_left_corner_is_behind_the_right_column() {
    let l = layout(
        &[level(0, 30.0, 40.0)],
        &[level(1, 3.0, 3.0)],
        &duplex_settings(),
    )
    .unwrap();
    let last = l.grid.cols.count - 1;
    let behind: Vec<&Sheet> = l
        .pages
        .iter()
        .filter_map(|p| match p.kind {
            PageKind::Back(i) => Some((i, p)),
            _ => None,
        })
        .filter(|(_, p)| {
            p.items
                .iter()
                .any(|it| matches!(it, Item::Map(m) if m.level == 1))
        })
        .map(|(i, _)| &l.grid.sheets[i])
        .collect();
    // Seen from behind, the left edge is the front's right edge.
    assert!(behind.iter().any(|s| s.col == last && s.row == 0));
    assert!(
        behind.iter().all(|s| s.col + 1 >= last && s.row == 0),
        "{behind:?}"
    );
    // On the front, that sheet shows the front level's right part, not it.
    let fronts_with_back_level = l
        .pages
        .iter()
        .filter(|p| matches!(p.kind, PageKind::Front(_)))
        .filter(|p| {
            p.items
                .iter()
                .any(|it| matches!(it, Item::Map(m) if m.level == 1))
        })
        .count();
    assert_eq!(fronts_with_back_level, 0);
}

#[test]
fn pages_come_in_front_back_pairs_after_the_cover() {
    let l = double();
    assert_eq!(l.pages[0].kind, PageKind::Cover);
    assert_eq!(l.pages[1].kind, PageKind::DuplexTest);
    for (i, pair) in l.pages[2..].chunks(2).enumerate() {
        assert_eq!(pair[0].kind, PageKind::Front(i));
        assert_eq!(pair[1].kind, PageKind::Back(i));
    }
    assert_eq!(l.pages.len(), 2 + 2 * l.grid.sheets.len());
    let s = single();
    assert_eq!(s.pages.len(), 1 + s.grid.sheets.len());
}

#[test]
fn backs_turn_by_how_the_printer_flips() {
    let upright = double();
    assert!(!upright.grid.paper.is_landscape());
    let back = |l: &PrintLayout| {
        l.pages
            .iter()
            .find(|p| matches!(p.kind, PageKind::Back(_)))
            .unwrap()
            .upside_down
    };
    assert!(!back(&upright));
    let short = layout(
        &[level(0, 30.0, 40.0)],
        &[level(1, 28.0, 38.0)],
        &PrintSettings {
            flip: Flip::ShortEdge,
            ..duplex_settings()
        },
    )
    .unwrap();
    assert!(back(&short));
    // Fronts never turn.
    assert!(
        short
            .pages
            .iter()
            .filter(|p| matches!(p.kind, PageKind::Front(_)))
            .all(|p| !p.upside_down)
    );
}

#[test]
fn levels_too_large_for_the_result_say_what_they_need() {
    let r = layout(&[level(0, 60.0, 60.0)], &[], &PrintSettings::default());
    match r {
        Err(PrintError::DoesNotFit {
            back: false,
            needed,
        }) => {
            assert!(needed.width >= cells_to_mm(60.0) - 1e-9);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_smallest_fitting_result_is_picked() {
    let s = PrintSettings {
        result: ResultSize::Smallest(
            vec![PaperSize::A2, PaperSize::A1, PaperSize::A0],
            Orientation::Auto,
        ),
        ..PrintSettings::default()
    };
    // 20 × 25 cells = 508 × 635 mm (+ name): too large for A2, fits A1.
    let l = layout(&[level(0, 20.0, 25.0)], &[], &s).unwrap();
    assert_eq!(l.result, PaperSize::A1.paper());
    assert_eq!(layout(&[], &[], &s), Err(PrintError::NothingToPrint));
}

#[test]
fn the_cover_holds_a_100_mm_bar() {
    let l = single();
    let bar = l.pages[0].items.iter().any(|it| {
        matches!(it, Item::Line(line) if (line.to.x - line.from.x - 100.0).abs() < 1e-9 && line.from.y == line.to.y)
    });
    assert!(bar);
    for it in &l.pages[0].items {
        let page = RectMm::new(0.0, 0.0, l.grid.paper.width, l.grid.paper.height);
        assert!(page.contains(&it.bounds()), "{it:?} off the cover");
    }
}

#[test]
fn level_names_are_content_not_marks() {
    let l = single();
    let names = l
        .pages
        .iter()
        .flat_map(|p| &p.items)
        .filter(|it| matches!(it, Item::Name(t) if t.text == "Level 0"))
        .count();
    assert!(names >= 1);
    let none = layout(
        &[level(0, 30.0, 40.0)],
        &[],
        &PrintSettings {
            names: false,
            ..PrintSettings::default()
        },
    )
    .unwrap();
    assert!(none.front[0].name.is_none());
}

mod properties {
    use super::*;
    use proptest::{option, prelude::*};

    fn check(l: &PrintLayout) -> Result<(), TestCaseError> {
        for sheet in &l.grid.sheets {
            for face in faces(l) {
                let visible = match face {
                    Face::Front => sheet.visible_front,
                    Face::Back => sheet.visible_back,
                };
                let forbidden = forbidden(sheet, face);
                for mark in sheet_marks(&l.grid, sheet, face) {
                    let keep_off = match mark {
                        Item::Line(Line { dash: Some(_), .. }) => visible,
                        _ => forbidden,
                    };
                    prop_assert!(
                        !mark.bounds().overlaps(&keep_off),
                        "{} {:?}: {:?}",
                        sheet.label,
                        face,
                        mark
                    );
                }
            }
        }
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        #[test]
        fn no_mark_ever_shows(
            w in 2.0..45.0f64,
            h in 2.0..45.0f64,
            back in option::of((2.0..30.0f64, 2.0..30.0f64)),
            piece_w in 90.0..450.0f64,
            piece_h in 90.0..450.0f64,
            margin in 0.0..12.0f64,
            overlap in 6.0..25.0f64,
        ) {
            let s = PrintSettings {
                sheets: SheetSettings {
                    piece: Paper::new(piece_w, piece_h),
                    margin,
                    overlap,
                    ..SheetSettings::default()
                },
                ..PrintSettings::default()
            };
            let back: Vec<PrintLevel> = back.map(|(bw, bh)| level(1, bw, bh)).into_iter().collect();
            match layout(&[level(0, w, h)], &back, &s) {
                Ok(l) => check(&l)?,
                // Too little left of a piece, or too large for A0: fine.
                Err(PrintError::Sheets(_) | PrintError::DoesNotFit { .. }) => {}
                Err(e) => prop_assert!(false, "{e}"),
            }
        }
    }
}
