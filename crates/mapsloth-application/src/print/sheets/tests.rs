use super::*;
use crate::print::paper::PaperSize;

fn whole(result: Paper) -> Vec<RectMm> {
    vec![RectMm::new(0.0, 0.0, result.width, result.height)]
}

fn a0_on_a4(duplex: bool) -> SheetGrid {
    let result = PaperSize::A0.paper();
    let s = SheetSettings {
        duplex,
        ..SheetSettings::default()
    };
    sheet_grid(result, &whole(result), &whole(result), &s).unwrap()
}

fn side_of(edges: &Edges, which: usize) -> Edge {
    edges.all()[which]
}

#[test]
fn a0_takes_25_upright_a4_sheets() {
    let g = a0_on_a4(false);
    assert!(!g.paper.is_landscape());
    assert_eq!((g.cols.count, g.rows.count), (5, 5));
    assert_eq!(g.sheets.len(), 25);
    // 5 × 4 seams across, 4 × 5 down.
    assert_eq!(g.seams, 40);
    assert_eq!(g.sheets[0].label, "A1");
    assert_eq!(g.sheets[24].label, "E5");
}

#[test]
fn a_fixed_orientation_is_used_even_when_it_needs_more_sheets() {
    let result = PaperSize::A0.paper();
    let s = SheetSettings {
        orientation: Orientation::Landscape,
        ..SheetSettings::default()
    };
    let g = sheet_grid(result, &whole(result), &[], &s).unwrap();
    assert!(g.paper.is_landscape());
    assert_eq!(g.sheets.len(), 28);
}

#[test]
fn every_seam_joins_two_neighbours_at_facing_sides() {
    for duplex in [false, true] {
        let g = a0_on_a4(duplex);
        for seam in 1..=g.seams {
            let mut found = Vec::new();
            for sh in &g.sheets {
                for (side, e) in sh.edges.all().iter().enumerate() {
                    if e.seam() == Some(seam) {
                        found.push((sh, side, *e));
                    }
                }
            }
            assert_eq!(found.len(), 2, "seam {seam}");
            let (a, sa, ea) = found[0];
            let (b, sb, eb) = found[1];
            // Left(0)/Right(2) or Top(1)/Bottom(3) of neighbours.
            assert_eq!((sa + 2) % 4, sb, "seam {seam} on facing sides");
            let (under, over) = match (ea, eb) {
                (Edge::Under { .. }, Edge::Over { .. }) => (ea, eb),
                (Edge::Over { .. }, Edge::Under { .. }) => (eb, ea),
                other => panic!("seam {seam}: {other:?}"),
            };
            let dist = a.col.abs_diff(b.col) + a.row.abs_diff(b.row);
            assert_eq!(dist, 1, "seam {seam} joins neighbours");
            if let (Edge::Under { covered_from, .. }, Edge::Over { cut, .. }) = (under, over) {
                assert_eq!(covered_from, cut, "seam {seam}: the cut lands on the strip");
            }
        }
    }
}

#[test]
fn single_sided_strips_are_not_cut_double_sided_ones_are() {
    for (duplex, cut) in [(false, false), (true, true)] {
        let g = a0_on_a4(duplex);
        let a1 = g.sheet(0, 0).unwrap();
        match a1.edges.right {
            Edge::Under {
                cut: c, strip_end, ..
            } => {
                assert_eq!(c.is_some(), cut);
                assert_eq!(strip_end - g.cols.cut(1), g.cols.overlap);
            }
            e => panic!("{e:?}"),
        }
    }
}

#[test]
fn the_image_runs_past_every_cut_line() {
    for duplex in [false, true] {
        let g = a0_on_a4(duplex);
        let b = g.cols.bleed;
        for sh in &g.sheets {
            let p = sh.printed;
            for (side, e) in sh.edges.all().iter().enumerate() {
                let (lo, hi) = if side % 2 == 0 {
                    (p.x, p.right())
                } else {
                    (p.y, p.bottom())
                };
                if let Some(cut) = e.cut() {
                    if side < 2 {
                        assert!(lo <= cut - b + 1e-9, "{} side {side}", sh.label);
                    } else {
                        assert!(hi >= cut + b - 1e-9, "{} side {side}", sh.label);
                    }
                }
                if let Edge::Under { strip_end, .. } = e {
                    assert!(hi >= strip_end - 1e-9, "{} strip printed", sh.label);
                }
            }
        }
    }
}

#[test]
fn visible_parts_cover_the_result_without_gaps_or_overlaps() {
    for duplex in [false, true] {
        let g = a0_on_a4(duplex);
        let result = PaperSize::A0.paper();
        for back in [false, true] {
            if back && !duplex {
                continue;
            }
            let parts: Vec<RectMm> = g
                .sheets
                .iter()
                .map(|s| {
                    if back {
                        s.visible_back
                    } else {
                        s.visible_front
                    }
                })
                .collect();
            let area: f64 = parts.iter().map(|r| r.w * r.h).sum();
            assert!(
                (area - result.area()).abs() < 1e-3,
                "duplex {duplex} back {back}"
            );
            for (i, a) in parts.iter().enumerate() {
                assert!(RectMm::new(0.0, 0.0, result.width, result.height).contains(a));
                for b in &parts[i + 1..] {
                    assert!(!a.overlaps(b), "{a:?} {b:?}");
                }
            }
        }
    }
}

#[test]
fn every_visible_part_is_printed() {
    for duplex in [false, true] {
        let g = a0_on_a4(duplex);
        for sh in &g.sheets {
            assert!(sh.printed.contains(&sh.visible_front), "{}", sh.label);
            if duplex {
                assert!(sh.printed.contains(&sh.visible_back), "{}", sh.label);
            }
        }
    }
}

#[test]
fn sheets_showing_nothing_are_left_out() {
    let result = PaperSize::A0.paper();
    // A level in the top left corner only.
    let front = [RectMm::new(10.0, 10.0, 150.0, 150.0)];
    let g = sheet_grid(result, &front, &[], &SheetSettings::default()).unwrap();
    assert_eq!(g.sheets.len(), 1);
    assert_eq!(g.seams, 0);
    let a1 = &g.sheets[0];
    assert!(matches!(a1.edges.right, Edge::Outer { cut } if cut == g.cols.cut(1)));
    assert!(matches!(a1.edges.bottom, Edge::Outer { .. }));
}

#[test]
fn double_sided_a_sheet_stays_for_its_back() {
    let result = PaperSize::A0.paper();
    let front = [RectMm::new(10.0, 10.0, 150.0, 150.0)];
    // Something in the bottom right corner of the back (front coordinates).
    let back = [RectMm::new(
        result.width - 50.0,
        result.height - 50.0,
        40.0,
        40.0,
    )];
    let s = SheetSettings {
        duplex: true,
        ..SheetSettings::default()
    };
    let g = sheet_grid(result, &front, &back, &s).unwrap();
    assert_eq!(g.sheets.len(), 2);
    assert!(g.sheet(g.cols.count - 1, g.rows.count - 1).is_some());
}

#[test]
fn a_small_result_is_one_sheet_with_outer_cuts_all_round() {
    let result = Paper::new(150.0, 150.0);
    let g = sheet_grid(result, &whole(result), &[], &SheetSettings::default()).unwrap();
    assert_eq!(g.sheets.len(), 1);
    let e = g.sheets[0].edges;
    assert_eq!(e.left, Edge::Outer { cut: 0.0 });
    assert_eq!(e.top, Edge::Outer { cut: 0.0 });
    assert_eq!(e.right, Edge::Outer { cut: 150.0 });
    assert_eq!(e.bottom, Edge::Outer { cut: 150.0 });
    assert!(matches!(side_of(&e, 0), Edge::Outer { .. }));
}

#[test]
fn too_little_left_of_a_piece_is_refused() {
    let s = SheetSettings {
        piece: Paper::new(60.0, 60.0),
        margin: 15.0,
        ..SheetSettings::default()
    };
    let r = sheet_grid(PaperSize::A0.paper(), &[], &[], &s);
    assert!(matches!(r, Err(SheetError::PieceTooSmall { .. })));
}

#[test]
fn columns_are_lettered_like_a_spreadsheet() {
    let names: Vec<String> = [0, 1, 25, 26, 27, 701, 702]
        .iter()
        .map(|&i| column_name(i))
        .collect();
    assert_eq!(names, ["A", "B", "Z", "AA", "AB", "ZZ", "AAA"]);
}

#[test]
fn mirroring_twice_gives_the_rect_back() {
    let r = RectMm::new(10.0, 20.0, 30.0, 40.0);
    assert_eq!(mirrored(r, 100.0), RectMm::new(60.0, 20.0, 30.0, 40.0));
    assert_eq!(mirrored(mirrored(r, 100.0), 100.0), r);
}

mod counting {
    use super::*;
    use proptest::prelude::*;

    fn rect() -> impl Strategy<Value = RectMm> {
        (
            0.0..900.0_f64,
            0.0..900.0_f64,
            1.0..400.0_f64,
            1.0..400.0_f64,
        )
            .prop_map(|(x, y, w, h)| RectMm::new(x, y, w, h))
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn the_count_is_the_grid_s(
            front in prop::collection::vec(rect(), 0..4),
            back in prop::collection::vec(rect(), 0..4),
            duplex in any::<bool>(),
            orientation in prop_oneof![
                Just(Orientation::Auto),
                Just(Orientation::Portrait),
                Just(Orientation::Landscape),
            ],
        ) {
            let result = PaperSize::A1.paper();
            let s = SheetSettings { duplex, orientation, ..SheetSettings::default() };
            let grid = sheet_grid(result, &front, &back, &s).unwrap();
            prop_assert_eq!(sheet_count(result, &front, &back, &s).unwrap(), grid.sheets.len());
        }
    }
}
