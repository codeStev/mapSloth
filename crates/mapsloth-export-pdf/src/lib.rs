//! Writes printed posters as PDF (ADR-0091, ADR-0092): one page per page of
//! the print's page model, at its true paper size, drawn exactly as the
//! model says. Map parts are baked on request, one at a time, and embedded
//! as JPEG; marks are vectors; texts use the standard Helvetica font.

mod text;

use std::{fs, io::Write, path::Path};

use flate2::{Compression, write::ZlibEncoder};
use image::{ExtendedColorType, codecs::jpeg::JpegEncoder};
use mapsloth_application::{
    ports::DecodedImage,
    print::{
        bake::PageImages,
        model::{Frame, Hatch, Item, Line, Outline, Page, Text},
        paper::{Mm, RectMm},
        tone::is_grey,
    },
    progress::Progress,
};
use mapsloth_plugin_api::{ExportError, PrintWriter};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str};

/// Points (PDF units) per millimetre.
const PT_PER_MM: f32 = 72.0 / 25.4;
/// JPEG quality of the map parts.
const JPEG_QUALITY: u8 = 90;

const FONT: Name<'static> = Name(b"F1");
const FONT_BOLD: Name<'static> = Name(b"F2");

/// The built-in PDF writer.
#[derive(Debug, Default, Clone, Copy)]
pub struct PdfPrintWriter;

impl PrintWriter for PdfPrintWriter {
    fn name(&self) -> &str {
        "PDF"
    }

    fn extension(&self) -> &str {
        "pdf"
    }

    fn write(
        &self,
        pages: &[Page],
        images: &dyn PageImages,
        path: &Path,
        progress: &mut Progress<'_>,
    ) -> Result<(), ExportError> {
        let bytes = pdf(pages, images, progress)?;
        fs::write(path, bytes).map_err(|e| ExportError::Io(e.to_string()))
    }
}

/// Allocates object ids.
struct Ids(i32);

impl Ids {
    fn next(&mut self) -> Ref {
        self.0 += 1;
        Ref::new(self.0)
    }
}

/// The whole PDF.
fn pdf(
    pages: &[Page],
    images: &dyn PageImages,
    progress: &mut Progress<'_>,
) -> Result<Vec<u8>, ExportError> {
    let mut ids = Ids(0);
    let catalog = ids.next();
    let tree = ids.next();
    let font = ids.next();
    let font_bold = ids.next();
    let mut out = Pdf::new();
    out.catalog(catalog).pages(tree);
    out.type1_font(font)
        .base_font(Name(b"Helvetica"))
        .encoding_predefined(Name(b"WinAnsiEncoding"));
    out.type1_font(font_bold)
        .base_font(Name(b"Helvetica-Bold"))
        .encoding_predefined(Name(b"WinAnsiEncoding"));

    let mut page_ids = Vec::with_capacity(pages.len());
    for (n, page) in pages.iter().enumerate() {
        let page_id = ids.next();
        let content_id = ids.next();
        page_ids.push(page_id);

        // Map parts first: bake, encode, embed, forget.
        let mut parts = Vec::new();
        for item in &page.items {
            if let Item::Map(map) = item {
                let image = images
                    .image(map)
                    .map_err(|e| ExportError::Bake(e.to_string()))?;
                let id = ids.next();
                // Grey parts as grey images: smaller, and printed with
                // black ink only by most printers (ADR-0091).
                let grey = is_grey(&image);
                let jpeg = jpeg(&image, grey)?;
                let mut x = out.image_xobject(id, &jpeg);
                x.filter(Filter::DctDecode);
                x.width(image.width as i32);
                x.height(image.height as i32);
                if grey {
                    x.color_space().device_gray();
                } else {
                    x.color_space().device_rgb();
                }
                x.bits_per_component(8);
                x.finish();
                parts.push(id);
            }
        }

        let content = content(page);
        let compressed = deflate(content.as_bytes())?;
        out.stream(content_id, &compressed)
            .filter(Filter::FlateDecode);

        let (w, h) = (page.paper.width as f32, page.paper.height as f32);
        let mut p = out.page(page_id);
        p.media_box(Rect::new(0.0, 0.0, w * PT_PER_MM, h * PT_PER_MM));
        p.parent(tree);
        p.contents(content_id);
        let mut resources = p.resources();
        let mut fonts = resources.fonts();
        fonts.pair(FONT, font);
        fonts.pair(FONT_BOLD, font_bold);
        fonts.finish();
        let mut xs = resources.x_objects();
        for (i, id) in parts.iter().enumerate() {
            xs.pair(Name(image_name(i).as_bytes()), *id);
        }
        xs.finish();
        resources.finish();
        p.finish();
        progress(n + 1, pages.len())?;
    }
    out.pages(tree)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);
    Ok(out.finish())
}

fn image_name(i: usize) -> String {
    format!("Im{i}")
}

fn jpeg(image: &DecodedImage, grey: bool) -> Result<Vec<u8>, ExportError> {
    let (pixels, kind): (Vec<u8>, _) = if grey {
        let l = image.rgba.as_chunks::<4>().0.iter().map(|p| p[0]).collect();
        (l, ExtendedColorType::L8)
    } else {
        let rgb = image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        (rgb, ExtendedColorType::Rgb8)
    };
    let mut buf = Vec::new();
    JpegEncoder::new_with_quality(&mut buf, JPEG_QUALITY)
        .encode(&pixels, image.width, image.height, kind)
        .map_err(|e| ExportError::Encode(e.to_string()))?;
    Ok(buf)
}

fn deflate(data: &[u8]) -> Result<Vec<u8>, ExportError> {
    let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
    z.write_all(data)
        .and_then(|()| z.finish())
        .map_err(|e| ExportError::Encode(e.to_string()))
}

/// A page's drawing instructions, uncompressed (readable, so tests can
/// compare them). Coordinates are millimetres from the top left corner.
pub fn content(page: &Page) -> String {
    let mut c = Content::new();
    let (w, h) = (page.paper.width as f32, page.paper.height as f32);
    // Millimetres, y down, from the top left corner.
    c.transform([PT_PER_MM, 0.0, 0.0, -PT_PER_MM, 0.0, h * PT_PER_MM]);
    if page.upside_down {
        c.transform([-1.0, 0.0, 0.0, -1.0, w, h]);
    }
    if page.offset.x != 0.0 || page.offset.y != 0.0 {
        c.transform([
            1.0,
            0.0,
            0.0,
            1.0,
            page.offset.x as f32,
            page.offset.y as f32,
        ]);
    }
    let mut part = 0;
    for item in &page.items {
        match item {
            Item::Map(map) => {
                c.save_state();
                clip(&mut c, &map.clip);
                let r = map.rect;
                // Images fill the unit square upwards; y runs down here.
                c.transform([
                    r.w as f32,
                    0.0,
                    0.0,
                    -(r.h as f32),
                    r.x as f32,
                    (r.y + r.h) as f32,
                ]);
                c.x_object(Name(image_name(part).as_bytes()));
                c.restore_state();
                part += 1;
            }
            Item::Name(t) | Item::Text(t) => text(&mut c, t),
            Item::Line(l) => line(&mut c, l),
            Item::Hatch(hatch) => hatched(&mut c, hatch),
            Item::Frame(f) => frame(&mut c, f),
            Item::Outline(o) => outline(&mut c, o),
        }
    }
    String::from_utf8_lossy(&c.finish().into_vec()).into_owned()
}

fn clip(c: &mut Content, r: &RectMm) {
    c.rect(r.x as f32, r.y as f32, r.w as f32, r.h as f32);
    c.clip_nonzero();
    c.end_path();
}

fn stroke_style(c: &mut Content, width: Mm, dash: Option<Mm>, gray: f32) {
    c.set_line_width(width as f32);
    c.set_stroke_gray(gray);
    match dash {
        Some(d) => c.set_dash_pattern([d as f32, d as f32], 0.0),
        None => c.set_dash_pattern([], 0.0),
    };
}

fn line(c: &mut Content, l: &Line) {
    c.save_state();
    stroke_style(c, l.width, l.dash, l.gray);
    c.move_to(l.from.x as f32, l.from.y as f32);
    c.line_to(l.to.x as f32, l.to.y as f32);
    c.stroke();
    c.restore_state();
}

fn frame(c: &mut Content, f: &Frame) {
    c.save_state();
    stroke_style(c, f.width, f.dash, f.gray);
    let r = f.rect;
    c.rect(r.x as f32, r.y as f32, r.w as f32, r.h as f32);
    c.stroke();
    c.restore_state();
}

fn outline(c: &mut Content, o: &Outline) {
    c.save_state();
    stroke_style(c, o.width, o.dash, o.gray);
    for ring in &o.rings {
        let Some(first) = ring.first() else { continue };
        c.move_to(first.x as f32, first.y as f32);
        for p in &ring[1..] {
            c.line_to(p.x as f32, p.y as f32);
        }
        c.close_path();
    }
    c.stroke();
    c.restore_state();
}

fn hatched(c: &mut Content, h: &Hatch) {
    c.save_state();
    clip(c, &h.rect);
    stroke_style(c, 0.2, None, h.gray);
    let r = h.rect;
    // Lines at 45°, `spacing` apart, across the whole rectangle.
    let mut t = -r.h;
    while t < r.w {
        c.move_to((r.x + t) as f32, (r.y + r.h) as f32);
        c.line_to((r.x + t + r.h) as f32, r.y as f32);
        t += h.spacing.max(0.5);
    }
    c.stroke();
    c.restore_state();
}

fn text(c: &mut Content, t: &Text) {
    let bytes = text::win_ansi(&t.text);
    let width = text::width(&t.text, t.bold) * t.size;
    c.save_state();
    if let Some(r) = &t.clip {
        clip(c, r);
    }
    c.set_fill_gray(t.gray);
    c.begin_text();
    c.set_font(if t.bold { FONT_BOLD } else { FONT }, t.size as f32);
    // y runs down here; text must not be mirrored. The centre's baseline
    // sits a third of the size below the middle.
    c.set_text_matrix([
        1.0,
        0.0,
        0.0,
        -1.0,
        (t.center.x - width / 2.0) as f32,
        (t.center.y + t.size * 0.35) as f32,
    ]);
    c.show(Str(&bytes));
    c.end_text();
    c.restore_state();
}

#[cfg(test)]
mod tests;
