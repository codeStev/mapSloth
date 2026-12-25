use mapsloth_domain::{
    fill::Fill,
    id::{FillId, LayerId, SceneId},
    opaque::Opaque,
    scene::{ContentHash, Grid, Layer},
};

use super::*;
use crate::{
    ports::{AssetError, DecodedImage, NoAssets},
    print::{
        layout::{PrintJob, plan},
        sheets::Edge,
    },
};

/// Every asset is one opaque grey pixel.
struct Solid;

impl AssetImages for Solid {
    fn decode(&self, _: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
        Ok(DecodedImage {
            width: 1,
            height: 1,
            rgba: vec![90, 90, 90, 255],
        })
    }
}

fn hash() -> ContentHash {
    ContentHash::parse(&format!("sha256-{}", "ab".repeat(32))).unwrap()
}

fn fill(id: u128, layer: u128, x0: f64, y0: f64, x1: f64, y1: f64) -> Fill {
    Fill {
        id: FillId(id),
        layer: LayerId(layer),
        polygon: vec![
            Point::new(x0, y0),
            Point::new(x1, y0),
            Point::new(x1, y1),
            Point::new(x0, y1),
        ],
        texture: hash(),
        scale: 1.0,
        rotation: 0.0,
        shade: 0.0,
        tint: None,
        opaque: Opaque::default(),
    }
}

/// A floor everywhere and, on the Overhead layer, two roofs: a small one
/// and a larger one with a courtyard.
fn tavern() -> Scene {
    let mut s = Scene::new(
        SceneId(1),
        "Tavern",
        Grid::default(),
        Point::new(20.0, 12.0),
        vec![
            Layer::new(LayerId(1), "Floor", LayerKind::Raster),
            Layer::new(LayerId(2), "Roofs", LayerKind::Overhead),
        ],
    );
    s.fills.push(fill(1, 1, 0.0, 0.0, 20.0, 12.0));
    s.fills.push(fill(2, 2, 1.0, 1.0, 4.0, 3.0));
    s.fills.push(fill(3, 2, 8.0, 2.0, 16.0, 10.0));
    s
}

fn roof_pieces() -> Vec<Piece> {
    let s = tavern();
    let roof = roof_copy(&s, s.level.id).unwrap();
    pieces(&roof, &NoAssets, &Solid)
}

#[test]
fn a_roof_is_cut_to_its_overhead_art() {
    let mut p = roof_pieces();
    assert_eq!(p.len(), 2, "two separate roofs");
    p.sort_by(|a, b| a.bounds.x.total_cmp(&b.bounds.x));
    let b = p[0].bounds;
    assert!((b.x - 1.0).abs() < 0.3 && (b.w - 3.0).abs() < 0.5, "{b:?}");
    let b = p[1].bounds;
    assert!((b.x - 8.0).abs() < 0.3 && (b.h - 8.0).abs() < 0.5, "{b:?}");
}

#[test]
fn large_holes_are_cut_out_small_ones_filled() {
    let mut s = tavern();
    // A courtyard (4 × 4) and a chimney gap (0.5 × 0.5) in the big roof.
    s.fills.retain(|f| f.id != FillId(3));
    for (i, (x0, y0, x1, y1)) in [
        (8.0, 2.0, 16.0, 4.0),
        (8.0, 8.0, 16.0, 10.0),
        (8.0, 4.0, 10.0, 8.0),
        (14.0, 4.0, 16.0, 8.0),
        (10.0, 4.0, 14.0, 4.5),
    ]
    .into_iter()
    .enumerate()
    {
        s.fills.push(fill(10 + i as u128, 2, x0, y0, x1, y1));
    }
    let roof = roof_copy(&s, s.level.id).unwrap();
    let big = pieces(&roof, &NoAssets, &Solid)
        .into_iter()
        .max_by(|a, b| a.bounds.w.total_cmp(&b.bounds.w))
        .unwrap();
    assert_eq!(big.rings.len(), 2, "the courtyard is a hole");
    assert!(!inside(&big.rings, Point::new(12.0, 6.5)), "courtyard open");
    assert!(inside(&big.rings, Point::new(9.0, 3.0)), "roof itself");
}

#[test]
fn under_a_roof_overlay_the_level_is_printed_without_it() {
    let s = tavern();
    let base = without_roof(s.clone());
    assert!(
        base.layers
            .iter()
            .filter(|l| l.kind == LayerKind::Overhead)
            .all(|l| !l.visible)
    );
    let roof = roof_copy(&s, s.level.id).unwrap();
    assert!(
        roof.layers
            .iter()
            .filter(|l| l.kind != LayerKind::Overhead)
            .all(|l| !l.visible)
    );
}

fn overlay(pieces: Vec<Piece>) -> OverlayLevel {
    OverlayLevel {
        base: None,
        cell: 25.4,
        key: 5,
        name: "Roof".into(),
        over: "Tavern".into(),
        base_width: 20.0,
        base_height: 12.0,
        pieces,
    }
}

fn job(o: OverlayLevel) -> PrintJob {
    PrintJob {
        by_hand: Vec::new(),
        overlays: vec![o],
        ..PrintJob::default()
    }
}

#[test]
fn small_pieces_share_a_sheet_with_labels_off_the_piece() {
    let small: Vec<Piece> = roof_pieces()
        .into_iter()
        .filter(|p| p.bounds.w < 5.0)
        .collect();
    let three = vec![small[0].clone(), small[0].clone(), small[0].clone()];
    let plan = plan(&job(overlay(three)), &PrintSettings::default()).unwrap();
    let pages = plan.pages();
    assert_eq!(pages[0].kind, PageKind::OverlayCover(0));
    let sheets: Vec<&Page> = pages
        .iter()
        .filter(|p| matches!(p.kind, PageKind::Overlay(_)))
        .collect();
    assert_eq!(sheets.len(), 1, "packed onto one sheet");
    let page = sheets[0];
    let outlines: Vec<RectMm> = page
        .items
        .iter()
        .filter(|i| matches!(i, Item::Outline(_)))
        .map(Item::bounds)
        .collect();
    assert_eq!(outlines.len(), 3);
    let paper = RectMm::new(0.0, 0.0, page.paper.width, page.paper.height);
    for item in &page.items {
        assert!(paper.contains(&item.bounds()), "{item:?} off the sheet");
        if let Item::Text(t) = item {
            for o in &outlines {
                assert!(!t.bounds().overlaps(o), "label {:?} on a piece", t.text);
            }
        }
    }
    // The label says where it goes.
    assert!(
        page.items.iter().any(
            |i| matches!(i, Item::Text(t) if t.text.starts_with("on Tavern at 1 right, 1 down"))
        )
    );
}

#[test]
fn a_piece_larger_than_a_sheet_is_split_and_cut_along_its_outline() {
    let big: Vec<Piece> = roof_pieces()
        .into_iter()
        .filter(|p| p.bounds.w >= 5.0)
        .collect();
    let plan = plan(&job(overlay(big)), &PrintSettings::default()).unwrap();
    let sheets: Vec<Page> = plan
        .pages()
        .into_iter()
        .filter(|p| matches!(p.kind, PageKind::Overlay(_)))
        .collect();
    assert!(sheets.len() > 1, "8 × 8 inches don't fit one A4 sheet");
    let kinds: Vec<PageKind> = sheets.iter().map(|p| p.kind).collect();
    let mut unique = kinds.clone();
    unique.dedup();
    assert_eq!(kinds, unique, "each sheet its own number");
    for page in &sheets {
        assert!(page.items.iter().any(|i| matches!(i, Item::Outline(_))));
        assert!(
            page.items
                .iter()
                .any(|i| matches!(i, Item::Text(t) if t.text.starts_with("O1.1-")))
        );
    }
    // Seams between them are numbered as on posters.
    assert!(
        sheets
            .iter()
            .flat_map(|p| &p.items)
            .any(|i| matches!(i, Item::Hatch(_)))
    );
}

#[test]
fn outer_edges_of_split_pieces_have_no_straight_cut_lines() {
    let big: Vec<Piece> = roof_pieces()
        .into_iter()
        .filter(|p| p.bounds.w >= 5.0)
        .collect();
    let s = PrintSettings::default();
    let o = overlay(big);
    let pages = split(&o, 0, 0, &s).unwrap();
    // Count dashed straight lines: only seam cuts, none at outer edges.
    let piece = &o.pieces[0];
    let pad = PAD / 25.4;
    let result = Paper::new(
        cells_to_mm(piece.bounds.w + 2.0 * pad),
        cells_to_mm(piece.bounds.h + 2.0 * pad),
    );
    let grid = sheet_grid(
        result,
        &[RectMm::new(0.0, 0.0, result.width, result.height)],
        &[],
        &s.sheets,
    )
    .unwrap();
    let seam_cuts: usize = grid
        .sheets
        .iter()
        .flat_map(|sh| sh.edges.all())
        .filter(|e| matches!(e, Edge::Over { .. }))
        .count();
    let dashed: usize = pages
        .iter()
        .flat_map(|p| &p.items)
        .filter(|i| matches!(i, Item::Line(l) if l.dash.is_some()))
        .count();
    assert!(
        dashed <= seam_cuts,
        "{dashed} dashed lines, {seam_cuts} seam cuts"
    );
}

#[test]
fn positions_read_in_whole_or_half_squares() {
    assert_eq!(cells_text(14.02), "14");
    assert_eq!(cells_text(6.48), "6.5");
}

mod packing {
    use super::*;
    use crate::print::sheets::SheetSettings;

    /// A rectangular piece at `x`, `y`, `w` × `h` cells.
    fn rect_piece(x: f64, y: f64, w: f64, h: f64) -> Piece {
        Piece {
            rings: vec![vec![
                Point::new(x, y),
                Point::new(x + w, y),
                Point::new(x + w, y + h),
                Point::new(x, y + h),
            ]],
            bounds: CellRect { x, y, w, h },
        }
    }

    fn sheets_of(pages: &[Page]) -> Vec<&Page> {
        pages
            .iter()
            .filter(|p| matches!(p.kind, PageKind::Overlay(_)))
            .collect()
    }

    fn pieces_on(orientation: Orientation) -> PrintSettings {
        PrintSettings {
            sheets: SheetSettings {
                orientation,
                ..SheetSettings::default()
            },
            ..PrintSettings::default()
        }
    }

    #[test]
    fn a_piece_that_only_fits_turned_is_turned_not_split() {
        // 254 mm long: too wide for an upright A4 sheet, fine turned.
        let o = overlay(vec![rect_piece(2.0, 3.0, 10.0, 1.5)]);
        let pages = overlay_pages(&[o], &pieces_on(Orientation::Portrait)).unwrap();
        let sheets = sheets_of(&pages);
        assert_eq!(sheets.len(), 1);
        let items = &sheets[0].items;
        assert!(
            !items
                .iter()
                .any(|i| matches!(i, Item::Text(t) if t.text.starts_with("O1.")))
        );
        let Some(Item::Map(map)) = items.iter().find(|i| matches!(i, Item::Map(_))) else {
            panic!("no image");
        };
        assert!(map.turned);
        assert!(map.rect.h > map.rect.w);
        // The cut line runs PAD inside the image all round (its bounds
        // include half its 0.25 mm stroke).
        let outline = items
            .iter()
            .find(|i| matches!(i, Item::Outline(_)))
            .unwrap()
            .bounds();
        let inner = RectMm::new(
            map.rect.x + PAD,
            map.rect.y + PAD,
            map.rect.w - 2.0 * PAD,
            map.rect.h - 2.0 * PAD,
        );
        for (a, b) in [
            (outline.x, inner.x),
            (outline.y, inner.y),
            (outline.w, inner.w),
            (outline.h, inner.h),
        ] {
            assert!((a - b).abs() <= 0.25 + 1e-6, "{outline:?} vs {inner:?}");
        }
        assert!(
            items
                .iter()
                .any(|i| matches!(i, Item::Text(t) if t.text.ends_with("(turned)")))
        );
    }

    #[test]
    fn overlays_share_sheets_and_one_cover() {
        let roof = overlay(vec![rect_piece(1.0, 1.0, 2.0, 2.0)]);
        let upper = OverlayLevel {
            base: None,
            cell: 25.4,
            key: 6,
            name: "Upper floor".into(),
            ..overlay(vec![rect_piece(5.0, 1.0, 3.0, 2.0)])
        };
        let pages = overlay_pages(&[roof, upper], &PrintSettings::default()).unwrap();
        let covers: Vec<&Page> = pages
            .iter()
            .filter(|p| matches!(p.kind, PageKind::OverlayCover(_)))
            .collect();
        assert_eq!(covers.len(), 1);
        let titles = |p: &Page| -> Vec<String> {
            p.items
                .iter()
                .filter_map(|i| match i {
                    Item::Text(t) if t.text.starts_with("Overlay ") => Some(t.text.clone()),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(
            titles(covers[0]),
            vec![
                "Overlay 1: Roof on Tavern",
                "Overlay 2: Upper floor on Tavern"
            ]
        );
        let sheets = sheets_of(&pages);
        assert_eq!(sheets.len(), 1, "both pieces on one sheet");
        for name in ["Roof 1", "Upper floor 1"] {
            assert!(
                sheets[0]
                    .items
                    .iter()
                    .any(|i| matches!(i, Item::Text(t) if t.text == name))
            );
        }
    }

    #[test]
    fn a_cover_holds_up_to_four_diagrams_each_as_large_as_it_can() {
        let frames = |n: usize| -> Vec<(usize, Vec<RectMm>)> {
            let overlays: Vec<OverlayLevel> = (0..n)
                .map(|i| OverlayLevel {
                    base: None,
                    cell: 25.4,
                    key: i,
                    ..overlay(vec![rect_piece(1.0, 1.0, 2.0, 2.0)])
                })
                .collect();
            overlay_pages(&overlays, &PrintSettings::default())
                .unwrap()
                .iter()
                .filter_map(|p| match p.kind {
                    PageKind::OverlayCover(i) => Some((
                        i,
                        p.items
                            .iter()
                            .filter_map(|it| match it {
                                Item::Frame(f) => Some(f.rect),
                                _ => None,
                            })
                            .collect(),
                    )),
                    _ => None,
                })
                .collect()
        };
        // One overlay: its diagram fills the page's width.
        let one = frames(1);
        assert_eq!(one.len(), 1);
        assert!(one[0].1[0].w > 150.0, "{:?}", one[0].1[0]);
        // Two: one page, still full width.
        let two = frames(2);
        assert_eq!(two.len(), 1);
        assert!(two[0].1.iter().all(|f| f.w > 150.0));
        // Five: four on the first page, one on the second.
        let five = frames(5);
        assert_eq!(
            five.iter().map(|(i, f)| (*i, f.len())).collect::<Vec<_>>(),
            vec![(0, 4), (1, 1)]
        );
    }

    #[test]
    fn a_small_piece_fills_room_left_in_an_earlier_row() {
        // Upright A4: the first row holds the tallest piece with room
        // beside it; the second piece is too wide for that room and opens
        // a row; the third fits beside the first.
        let o = overlay(vec![
            rect_piece(0.0, 0.0, 5.0, 4.0),
            rect_piece(0.0, 5.0, 7.2, 3.0),
            rect_piece(9.0, 9.0, 1.0, 1.0),
        ]);
        let pages = overlay_pages(&[o], &pieces_on(Orientation::Portrait)).unwrap();
        let sheets = sheets_of(&pages);
        assert_eq!(sheets.len(), 1);
        let y_of = |title: &str| {
            sheets[0]
                .items
                .iter()
                .find_map(|i| match i {
                    Item::Text(t) if t.text == title => Some(t.center.y),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(y_of("Roof 3"), y_of("Roof 1"));
        assert!(y_of("Roof 2") > y_of("Roof 1"));
    }

    #[test]
    fn sheets_lie_on_their_side_when_that_needs_fewer() {
        // 279 mm long: upright they'd be split even turned; lying, both fit
        // one sheet.
        let o = overlay(vec![
            rect_piece(0.0, 0.0, 11.0, 3.0),
            rect_piece(0.0, 4.0, 11.0, 3.0),
        ]);
        let pages = overlay_pages(&[o], &PrintSettings::default()).unwrap();
        let sheets = sheets_of(&pages);
        assert_eq!(sheets.len(), 1);
        assert!(sheets[0].paper.is_landscape());
        assert!(pages.iter().all(|p| p.paper.is_landscape()));
    }
}
