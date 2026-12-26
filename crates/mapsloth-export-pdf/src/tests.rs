use std::path::Path;

use mapsloth_application::{
    ports::DecodedImage,
    print::{
        bake::{PageImages, PartError},
        layout::{PrintLevel, PrintSettings, ResultSize, layout},
        model::MapImage,
        paper::{Paper, PaperSize},
        sheets::SheetSettings,
    },
    testing::assert_golden,
};

use super::*;

/// Plain grey parts of the asked size (4 px per cell).
struct Grey;

impl PageImages for Grey {
    fn image(&self, map: &MapImage) -> Result<DecodedImage, PartError> {
        let (w, h) = (
            ((map.cells.w * 4.0).ceil() as u32).max(1),
            ((map.cells.h * 4.0).ceil() as u32).max(1),
        );
        let (w, h) = if map.turned { (h, w) } else { (w, h) };
        Ok(DecodedImage {
            width: w,
            height: h,
            rgba: [128, 128, 128, 255].repeat((w * h) as usize),
        })
    }
}

fn small_print(duplex: bool) -> Vec<Page> {
    let level = |key, w, h| PrintLevel {
        key,
        name: format!("Level {key}"),
        width: w,
        height: h,
        cell: 25.4,
    };
    let back: Vec<PrintLevel> = if duplex {
        vec![level(1, 5.0, 4.0)]
    } else {
        vec![]
    };
    let s = PrintSettings {
        result: ResultSize::Paper(
            PaperSize::Custom(Paper::new(250.0, 200.0)),
            Default::default(),
        ),
        sheets: SheetSettings {
            piece: PaperSize::A5.paper(),
            ..SheetSettings::default()
        },
        ..PrintSettings::default()
    };
    layout(&[level(0, 6.0, 5.0)], &back, &s).unwrap().pages
}

#[test]
fn page_contents_stay_as_they_were() {
    for (duplex, name) in [(false, "single"), (true, "double")] {
        let pages = small_print(duplex);
        let all: String = pages
            .iter()
            .enumerate()
            .map(|(i, p)| format!("% page {i} {:?}\n{}\n", p.kind, content(p)))
            .collect();
        assert_golden(Path::new(&format!("tests/golden/{name}.txt")), &all);
    }
}

#[test]
fn a_pdf_with_every_page_at_its_size_is_written() {
    let pages = small_print(true);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("poster.pdf");
    let mut seen = Vec::new();
    PdfPrintWriter
        .write(&pages, &Grey, &path, &mut |done, total| {
            seen.push((done, total));
            Ok(())
        })
        .unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    let text = String::from_utf8_lossy(&bytes);
    assert_eq!(
        text.matches("/MediaBox").count(),
        pages.len(),
        "one page per page"
    );
    assert_eq!(seen.last(), Some(&(pages.len(), pages.len())));
    assert_eq!(seen.len(), pages.len());
}

#[test]
fn backs_are_turned_and_moved_as_asked() {
    let mut page = small_print(true).remove(3);
    page.upside_down = true;
    page.offset.x = 1.5;
    let c = content(&page);
    assert!(c.contains("-1 0 0 -1 "), "{c}");
    assert!(c.contains("1 0 0 1 1.5 0 cm"), "{c}");
}

/// Plain grey or plain red parts.
struct Flat([u8; 3]);

impl PageImages for Flat {
    fn image(&self, map: &MapImage) -> Result<DecodedImage, PartError> {
        let (w, h) = (
            ((map.cells.w * 4.0).ceil() as u32).max(1),
            ((map.cells.h * 4.0).ceil() as u32).max(1),
        );
        let [r, g, b] = self.0;
        Ok(DecodedImage {
            width: w,
            height: h,
            rgba: [r, g, b, 255].repeat((w * h) as usize),
        })
    }
}

#[test]
fn grey_parts_are_grey_images_colour_parts_colour_ones() {
    let pages = small_print(false);
    let dir = tempfile::tempdir().unwrap();
    for (colour, grey) in [([128, 128, 128], true), ([200, 40, 40], false)] {
        let path = dir.path().join("poster.pdf");
        PdfPrintWriter
            .write(&pages, &Flat(colour), &path, &mut |_, _| Ok(()))
            .unwrap();
        let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        assert_eq!(text.contains("/DeviceGray"), grey);
        assert_eq!(text.contains("/DeviceRGB"), !grey);
    }
}
