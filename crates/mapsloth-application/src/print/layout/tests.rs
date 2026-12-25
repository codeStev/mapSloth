use super::{
    super::{model::Line, paper::cells_to_mm, sheets::Sheet},
    *,
};

fn level(key: usize, w: f64, h: f64) -> PrintLevel {
    PrintLevel {
        key,
        name: format!("Level {key}"),
        width: w,
        height: h,
        cell: 25.4,
    }
}

fn job(front: &[PrintLevel], back: &[PrintLevel], grouping: Grouping) -> PrintJob {
    PrintJob {
        front: front.to_vec(),
        back: back.to_vec(),
        grouping,
        by_hand: Vec::new(),
        overlays: Vec::new(),
    }
}

fn duplex_settings() -> PrintSettings {
    PrintSettings {
        sheets: SheetSettings {
            orientation: Orientation::Portrait,
            ..SheetSettings::default()
        },
        ..PrintSettings::default()
    }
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
fn a_small_back_level_lies_behind_the_front_s_top_left() {
    let l = layout(
        &[level(0, 30.0, 40.0)],
        &[level(1, 3.0, 3.0)],
        &duplex_settings(),
    )
    .unwrap();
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
    // Behind the front's first sheet (A1), nowhere else.
    assert_eq!(behind.len(), 1, "{behind:?}");
    assert_eq!((behind[0].col, behind[0].row), (0, 0));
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
    let a0 = PrintSettings {
        result: ResultSize::Paper(PaperSize::A0, Orientation::Auto),
        ..PrintSettings::default()
    };
    let r = layout(&[level(0, 60.0, 60.0)], &[], &a0);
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

mod suggestions_and_posters {
    use super::*;

    #[test]
    fn a_small_map_is_not_printed_on_a0() {
        // 10 × 8 cells = 254 × 203 mm (+ name): A3 is the smallest fitting.
        let l = layout(&[level(0, 10.0, 8.0)], &[], &PrintSettings::default()).unwrap();
        assert_eq!(l.result_name, "A3");
        // A tiny one fits A5, which a single A4 sheet holds.
        let tiny = layout(&[level(0, 4.0, 4.0)], &[], &PrintSettings::default()).unwrap();
        assert_eq!(tiny.result_name, "A5");
        assert_eq!(tiny.grid.sheets.len(), 1);
    }

    #[test]
    fn both_sides_decide_the_suggestion() {
        let l = layout(
            &[level(0, 4.0, 4.0)],
            &[level(1, 20.0, 25.0)],
            &PrintSettings::default(),
        )
        .unwrap();
        assert_eq!(l.result_name, "A1");
    }

    #[test]
    fn us_pieces_suggest_us_sizes() {
        let s = PrintSettings {
            sheets: SheetSettings {
                piece: PaperSize::Letter.paper(),
                ..SheetSettings::default()
            },
            ..PrintSettings::default()
        };
        // 10 × 8 cells fit Letter on its side; 12 × 9 need Tabloid.
        assert_eq!(
            layout(&[level(0, 10.0, 8.0)], &[], &s).unwrap().result_name,
            "Letter"
        );
        let l = layout(&[level(0, 12.0, 9.0)], &[], &s).unwrap();
        assert_eq!(l.result_name, "Tabloid");
    }

    #[test]
    fn beyond_a0_a_custom_size_in_whole_centimetres() {
        let l = layout(&[level(0, 60.0, 40.0)], &[], &PrintSettings::default()).unwrap();
        let (w, h) = (l.result.width, l.result.height);
        assert_eq!((w % 10.0, h % 10.0), (0.0, 0.0));
        assert!(w * h >= cells_to_mm(60.0) * cells_to_mm(40.0));
        assert!(l.front[0].map.right() <= w && l.front[0].name.unwrap().bottom() <= h);
    }

    #[test]
    fn levels_print_together_or_each_on_its_own_poster() {
        let levels = [level(0, 10.0, 8.0), level(1, 12.0, 9.0), level(2, 6.0, 6.0)];
        let s = PrintSettings::default();
        let together = plan(&job(&levels, &[], Grouping::Together), &s).unwrap();
        assert_eq!(together.posters.len(), 1);
        assert_eq!(together.posters[0].front.len(), 3);
        assert_eq!(together.posters[0].number, None);

        let apart = plan(&job(&levels, &[], Grouping::Separately), &s).unwrap();
        assert_eq!(apart.posters.len(), 3);
        for (i, p) in apart.posters.iter().enumerate() {
            assert_eq!(p.front.len(), 1);
            assert_eq!(p.front[0].level.key, i);
            assert_eq!(p.number, Some((i + 1, 3)));
            assert!(
                p.grid
                    .sheets
                    .iter()
                    .all(|s| s.label.starts_with(&format!("{}-", i + 1)))
            );
        }
        // Each its own suggested size: the small one on a smaller paper.
        assert_eq!(apart.posters[2].result_name, "A4");
        assert_eq!(
            apart.pages().len(),
            apart.posters.iter().map(|p| p.pages.len()).sum::<usize>()
        );
        assert_eq!(
            apart.sheets(),
            apart
                .posters
                .iter()
                .map(|p| p.grid.sheets.len())
                .sum::<usize>()
        );
    }

    #[test]
    fn separate_double_sided_posters_pair_levels_in_order() {
        let front = [level(0, 10.0, 8.0), level(1, 12.0, 9.0)];
        let back = [level(10, 10.0, 8.0)];
        let p = plan(
            &job(&front, &back, Grouping::Separately),
            &PrintSettings::default(),
        )
        .unwrap();
        assert_eq!(p.posters.len(), 2);
        assert_eq!(p.posters[0].back[0].level.key, 10);
        assert!(p.posters[0].duplex());
        assert!(!p.posters[1].duplex());
    }

    #[test]
    fn only_the_chosen_levels_are_printed() {
        let p = plan(
            &job(&[level(3, 5.0, 5.0)], &[], Grouping::Together),
            &PrintSettings::default(),
        )
        .unwrap();
        let keys: Vec<usize> = p
            .pages()
            .iter()
            .flat_map(|pg| pg.items.clone())
            .filter_map(|it| match it {
                Item::Map(m) => Some(m.level),
                _ => None,
            })
            .collect();
        assert!(!keys.is_empty() && keys.iter().all(|&k| k == 3));
        assert_eq!(
            plan(
                &job(&[], &[], Grouping::Separately),
                &PrintSettings::default()
            ),
            Err(PrintError::NothingToPrint)
        );
    }
}

#[test]
fn levels_are_only_turned_when_that_is_needed() {
    // 20 × 14 cells fit A2 lying flat: not turned onto upright A2.
    let l = layout(&[level(0, 20.0, 14.0)], &[], &PrintSettings::default()).unwrap();
    assert_eq!(l.result_name, "A2");
    assert!(l.result.is_landscape());
    assert!(!l.front[0].turned);
}

#[test]
fn the_back_lies_behind_the_front() {
    let l = layout(
        &[level(0, 20.0, 14.0)],
        &[level(1, 16.0, 12.0)],
        &PrintSettings::default(),
    )
    .unwrap();
    // In front coordinates both start at the left edge.
    let back_in_front = mirrored(l.back[0].map, l.result.width);
    assert!(
        (back_in_front.right() - cells_to_mm(16.0)).abs() < 1e-9,
        "{back_in_front:?}"
    );
    assert_eq!(l.front[0].map.x, 0.0);
    // So the sheets for the front carry the back as well.
    let single = layout(&[level(0, 20.0, 14.0)], &[], &PrintSettings::default()).unwrap();
    assert_eq!(l.result_name, single.result_name);
}

mod fewer_sheets {
    use super::*;
    use proptest::prelude::*;

    /// How the layout chose before ADR-0094: the arrangement with the
    /// fewest turns (then the lowest) on the paper turned as fits.
    fn old_sheets(levels: &[PrintLevel], paper: PaperSize, s: &PrintSettings) -> Option<usize> {
        let items = items_for(levels, s);
        turns(Orientation::Auto)
            .into_iter()
            .filter_map(|o| {
                let p = paper.paper().oriented(o);
                let a = arrange::arrange(&items, p);
                a.fits(p).then(|| {
                    let n = sheets::sheet_count(p, &occupied(&a, 0.0), &[], &s.sheets).unwrap();
                    (a.turned(), n)
                })
            })
            .min_by_key(|(turned, _)| *turned)
            .map(|(_, n)| n)
    }

    fn on(paper: PaperSize, names: bool) -> PrintSettings {
        PrintSettings {
            result: ResultSize::Paper(paper, Orientation::Auto),
            names,
            ..PrintSettings::default()
        }
    }

    #[test]
    fn levels_are_laid_out_to_need_the_fewest_sheets() {
        // Side by side they are 279 mm wide and cross a cut line: two
        // sheets. Laid otherwise, one A4 sheet holds both.
        let levels = [level(0, 4.0, 4.0), level(1, 6.0, 4.0)];
        let s = on(PaperSize::A2, false);
        assert_eq!(old_sheets(&levels, PaperSize::A2, &s), Some(2));
        let l = layout(&levels, &[], &s).unwrap();
        assert_eq!(l.grid.sheets.len(), 1);
        assert!(!l.front[0].map.overlaps(&l.front[1].map));
    }

    #[test]
    fn a_name_that_would_cost_a_sheet_row_is_left_off() {
        // Upright A4 pieces: the second row starts 271 mm down. The map
        // ends at 265 mm, its name below would reach 275 mm.
        let mut s = on(PaperSize::A2, true);
        s.result = ResultSize::Paper(PaperSize::A2, Orientation::Portrait);
        s.turn_levels = false;
        s.sheets.orientation = Orientation::Portrait;
        let l = layout(&[level(0, 7.0, 265.0 / MM_PER_CELL)], &[], &s).unwrap();
        assert_eq!(l.grid.sheets.len(), 1);
        assert_eq!(l.front[0].name, None);
        // With room on the sheet, the name stays below its map.
        let l = layout(&[level(0, 7.0, 8.0)], &[], &s).unwrap();
        assert_eq!(l.grid.sheets.len(), 1);
        let map = l.front[0].map;
        assert_eq!(
            l.front[0].name,
            Some(RectMm::new(map.x, map.bottom(), map.w, NAME_HEIGHT))
        );
    }

    #[test]
    fn a_name_goes_above_its_map_when_below_it_does_not_show() {
        let map = RectMm::new(0.0, 50.0, 100.0, 100.0);
        let mut placed = vec![Placed {
            level: level(0, 1.0, 1.0),
            map,
            turned: false,
            name: None,
        }];
        place_names(&mut placed, |r| r.bottom() <= map.bottom());
        assert_eq!(
            placed[0].name,
            Some(RectMm::new(0.0, 40.0, 100.0, NAME_HEIGHT))
        );
        // Never above the first row.
        placed[0].map.y = 0.0;
        place_names(&mut placed, |r| r.bottom() <= 100.0);
        assert_eq!(placed[0].name, None);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        /// Never more sheets than before, and names never lie on a map.
        #[test]
        fn never_more_sheets_than_before(
            sizes in prop::collection::vec((3.0..30.0_f64, 3.0..30.0_f64), 1..5),
            names in any::<bool>(),
        ) {
            let levels: Vec<PrintLevel> =
                sizes.iter().enumerate().map(|(i, &(w, h))| level(i, w, h)).collect();
            let s = on(PaperSize::A0, names);
            if let (Ok(l), Some(old)) = (layout(&levels, &[], &s), old_sheets(&levels, PaperSize::A0, &on(PaperSize::A0, false))) {
                prop_assert!(l.grid.sheets.len() <= old);
                for p in &l.front {
                    if let Some(name) = p.name {
                        prop_assert!(l.front.iter().all(|q| !q.map.overlaps(&name)));
                    }
                }
            }
        }
    }
}

mod scale {
    use super::*;

    fn fitted(result: ResultSize) -> PrintSettings {
        PrintSettings {
            result,
            scale: Scale::Fit,
            ..PrintSettings::default()
        }
    }

    #[test]
    fn a_square_is_as_large_as_asked() {
        let s = PrintSettings {
            scale: Scale::Cell(10.0),
            ..PrintSettings::default()
        };
        let p = plan(&job(&[level(0, 10.0, 8.0)], &[], Grouping::Together), &s).unwrap();
        let l = &p.posters[0];
        assert_eq!(l.cell(), 10.0);
        assert_eq!((l.front[0].map.w, l.front[0].map.h), (100.0, 80.0));
        // What the sheets take from the level covers it, cell for cell.
        for page in &l.pages {
            for item in &page.items {
                if let Item::Map(m) = item {
                    assert!((m.cell() - 10.0).abs() < 1e-6, "{m:?}");
                }
            }
        }
    }

    #[test]
    fn a_large_map_fits_onto_one_sheet() {
        let s = fitted(ResultSize::default());
        let p = plan(&job(&[level(0, 60.0, 40.0)], &[], Grouping::Together), &s).unwrap();
        let l = &p.posters[0];
        assert_eq!(l.grid.sheets.len(), 1);
        // An A4 sheet's long side less margins and cut lines: 275 mm.
        assert!(l.cell() > 4.4 && l.cell() < 4.6, "{}", l.cell());
    }

    #[test]
    fn fitting_fills_the_poster_but_stays_on_it() {
        let paper = PaperSize::A1;
        let s = fitted(ResultSize::Paper(paper, Orientation::Auto));
        let two = [level(0, 30.0, 20.0), level(1, 20.0, 20.0)];
        let p = plan(&job(&two, &[], Grouping::Together), &s).unwrap();
        let l = &p.posters[0];
        for placed in &l.front {
            assert!(placed.map.x >= -1e-6 && placed.map.y >= -1e-6);
            assert!(placed.map.right() <= l.result.width + 1e-6);
            assert!(placed.map.bottom() <= l.result.height + 1e-6);
        }
        let larger = PrintSettings {
            scale: Scale::Cell(l.cell() * 1.05),
            names: false,
            ..s
        };
        assert!(plan(&job(&two, &[], Grouping::Together), &larger).is_err());
    }

    #[test]
    fn each_poster_is_fitted_and_overlays_follow_their_level() {
        let s = fitted(ResultSize::default());
        let overlay = |key, base| OverlayLevel {
            key,
            name: "Roof".into(),
            over: "Level".into(),
            base,
            cell: 25.4,
            base_width: 20.0,
            base_height: 10.0,
            pieces: Vec::new(),
        };
        let p = plan(
            &job(
                &[level(0, 60.0, 40.0), level(1, 20.0, 10.0)],
                &[],
                Grouping::Separately,
            ),
            &s,
        )
        .unwrap();
        let (large, small) = (p.posters[0].cell(), p.posters[1].cell());
        assert!(small > large * 2.0, "{small} {large}");
        // On level 1, on that overlay, and on a level that isn't printed.
        let overlays = [overlay(5, Some(1)), overlay(6, Some(5)), overlay(7, None)];
        let cells: Vec<Mm> = overlays_to_scale(&overlays, &p.posters, &s)
            .iter()
            .map(|o| o.cell)
            .collect();
        assert_eq!(cells, [small, small, large]);
    }

    #[test]
    fn a_squares_size_reads_well() {
        assert_eq!(cell_text(25.4), "25.4");
        assert_eq!(cell_text(20.0), "20");
        assert_eq!(cell_text(7.35), "7.35");
    }
}

#[test]
fn one_sided_pages_of_a_double_sided_print_get_a_blank_back() {
    // Two posters, only the first with a back.
    let job = job(
        &[level(0, 10.0, 8.0), level(1, 10.0, 8.0)],
        &[level(2, 10.0, 8.0)],
        Grouping::Separately,
    );
    let plan = plan(&job, &duplex_settings()).unwrap();
    assert!(plan.duplex() && !plan.posters[1].duplex());
    let pages = plan.pages();
    assert_eq!(pages.len() % 2, 0);
    let backs: Vec<PageKind> = pages.iter().skip(1).step_by(2).map(|p| p.kind).collect();
    assert!(backs.iter().all(|k| matches!(
        k,
        PageKind::DuplexTest | PageKind::Back(_) | PageKind::Blank
    )));
    let blank = backs.iter().filter(|k| **k == PageKind::Blank).count();
    assert_eq!(blank, plan.posters[1].pages.len());
}
