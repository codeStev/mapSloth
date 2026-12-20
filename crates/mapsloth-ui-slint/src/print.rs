//! Print mode (ADR-0093): the print settings in the left dock, the
//! preview in the map area, the PDF written in the background. Laying out
//! and baking happen on worker threads; what the preview shows comes from
//! the same layout and baker as the PDF, only smaller.

mod preview;

use std::{
    collections::{BTreeMap, HashMap},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use mapsloth_application::{
    bake::LibraryLookup,
    ports::{AssetImages, AssetLookup},
    print::{
        bake::{PageImages, PrintBaker, PrintLook},
        job::{self, LevelChoice, Prepared, Role, Source},
        layout::{Flip, Grouping, PrintPlan, PrintSettings, ResultSize, plan},
        model::{CellRect, MapImage, PageKind, PointMm},
        paper::{Orientation, Paper, PaperSize, RectMm},
        sheets::SheetSettings,
        tone::ColourMode,
    },
};
use mapsloth_domain::{id::LevelId, scene::Scene};
use rfd::FileDialog;
use slint::{
    ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel,
};

use self::preview::{Composed, LevelImage};
use crate::{
    MainWindow, Shared, State, action,
    files::error_dialog,
    generated::{PreviewPage, PreviewStroke, PreviewText, PrintLevelRow, PrintState},
    refresh, settings, with_state,
};

/// Poster sizes to choose from after *Suggested*, before *Custom*.
const RESULT_SIZES: [PaperSize; 10] = [
    PaperSize::A0,
    PaperSize::A1,
    PaperSize::A2,
    PaperSize::A3,
    PaperSize::A4,
    PaperSize::Letter,
    PaperSize::Tabloid,
    PaperSize::AnsiC,
    PaperSize::AnsiD,
    PaperSize::AnsiE,
];
/// Piece sizes to choose from, before *Custom*.
const PIECES: [PaperSize; 6] = [
    PaperSize::A4,
    PaperSize::A3,
    PaperSize::A5,
    PaperSize::Letter,
    PaperSize::Legal,
    PaperSize::Tabloid,
];
const DPI: [u32; 3] = [150, 200, 300];
const TURNS: [Orientation; 3] = [
    Orientation::Auto,
    Orientation::Portrait,
    Orientation::Landscape,
];
/// The preview's levels: at most this many pixels per cell, and this many
/// on their longest side.
const PREVIEW_PPC: f64 = 24.0;
const PREVIEW_SIDE: f64 = 2400.0;

/// A level listed in the print panel.
#[derive(Debug, Clone)]
struct Row {
    source: Source,
    level: LevelId,
    name: String,
    role: Role,
    roof: bool,
    has_roof: bool,
    /// The level an overlay of it would lie on.
    below: Option<String>,
}

/// Print mode's own state.
#[derive(Default)]
pub struct PrintMode {
    /// Bumped on every new layout; older results are dropped.
    generation: Arc<AtomicU64>,
    /// Another map whose levels may be printed too, and its name.
    other: Option<(Scene, String)>,
    rows: Vec<Row>,
}

fn rows_of(scene: &Scene, source: Source, suffix: &str) -> Vec<Row> {
    let levels = scene.levels();
    levels
        .iter()
        .enumerate()
        .map(|(i, l)| Row {
            source,
            level: l.id,
            name: format!("{}{suffix}", l.name),
            role: Role::Off,
            roof: false,
            has_roof: job::has_roof(scene, l.id),
            below: i.checked_sub(1).map(|j| levels[j].name.clone()),
        })
        .collect()
}

/// The panel's level list again, keeping earlier choices.
fn rebuild_rows(s: &mut State) {
    let scene = s.session.document().scene();
    let mut rows = rows_of(scene, Source::Open, "");
    if let Some((other, name)) = &s.print.other {
        rows.extend(rows_of(other, Source::Other, &format!(" ({name})")));
    }
    for row in &mut rows {
        if let Some(old) = s
            .print
            .rows
            .iter()
            .find(|o| o.source == row.source && o.level == row.level)
        {
            row.role = old.role;
            row.roof = old.roof;
        }
    }
    // Nothing chosen yet: the level being edited goes on the front.
    if rows.iter().all(|r| r.role == Role::Off) {
        let current = scene.level.id;
        if let Some(r) = rows
            .iter_mut()
            .find(|r| r.source == Source::Open && r.level == current)
        {
            r.role = Role::Front;
        }
    }
    s.print.rows = rows;
}

fn role_index(role: Role) -> i32 {
    match role {
        Role::Off => 0,
        Role::Front => 1,
        Role::Back => 2,
        Role::Overlay => 3,
    }
}

fn show_rows(ui: &MainWindow, s: &State) {
    let rows: Vec<PrintLevelRow> = s
        .print
        .rows
        .iter()
        .map(|r| {
            let mut roles: Vec<SharedString> =
                vec!["Not printed".into(), "Front".into(), "Back".into()];
            if let Some(below) = &r.below {
                roles.push(format!("Overlay on {below}").into());
            }
            PrintLevelRow {
                name: r.name.clone().into(),
                role: role_index(r.role),
                roles: ModelRc::new(VecModel::from(roles)),
                roof: r.roof,
                has_roof: r.has_roof,
            }
        })
        .collect();
    let p = ui.global::<PrintState>();
    p.set_levels(ModelRc::new(VecModel::from(rows)));
    p.set_other_map(
        s.print
            .other
            .as_ref()
            .map(|(_, n)| n.clone())
            .unwrap_or_default()
            .into(),
    );
}

fn number(text: &str, default: f64, min: f64, max: f64) -> f64 {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map_or(default, |v| v.clamp(min, max))
}

fn pick<T: Copy>(list: &[T], i: i32, default: T) -> T {
    usize::try_from(i)
        .ok()
        .and_then(|i| list.get(i).copied())
        .unwrap_or(default)
}

/// What the panel asks for.
#[derive(Clone)]
struct Asked {
    settings: PrintSettings,
    look: PrintLook,
    grouping: Grouping,
    piece_name: String,
}

fn asked(ui: &MainWindow) -> Asked {
    let p = ui.global::<PrintState>();
    let result_turn = pick(&TURNS, p.get_result_turn(), Orientation::Auto);
    let result = match p.get_result() {
        0 => ResultSize::Suggested(result_turn),
        i if (1..=RESULT_SIZES.len() as i32).contains(&i) => {
            ResultSize::Paper(RESULT_SIZES[(i - 1) as usize], result_turn)
        }
        _ => ResultSize::Paper(
            PaperSize::Custom(Paper::new(
                number(&p.get_result_width(), 841.0, 50.0, 10_000.0),
                number(&p.get_result_height(), 1189.0, 50.0, 10_000.0),
            )),
            result_turn,
        ),
    };
    let piece = match usize::try_from(p.get_piece())
        .ok()
        .and_then(|i| PIECES.get(i))
    {
        Some(size) => *size,
        None => PaperSize::Custom(Paper::new(
            number(&p.get_piece_width(), 210.0, 60.0, 2000.0),
            number(&p.get_piece_height(), 297.0, 60.0, 2000.0),
        )),
    };
    let colour = pick(
        &[
            ColourMode::Colour,
            ColourMode::Greyscale,
            ColourMode::InkSaving,
        ],
        p.get_colour(),
        ColourMode::Colour,
    );
    Asked {
        settings: PrintSettings {
            result,
            sheets: SheetSettings {
                piece: piece.paper(),
                orientation: pick(&TURNS, p.get_piece_turn(), Orientation::Auto),
                margin: number(&p.get_margin(), 5.0, 0.0, 25.0),
                overlap: number(&p.get_overlap(), 10.0, 3.0, 40.0),
                ..SheetSettings::default()
            },
            flip: if p.get_flip() == 1 {
                Flip::ShortEdge
            } else {
                Flip::LongEdge
            },
            back_offset: PointMm::new(
                number(&p.get_offset_x(), 0.0, -10.0, 10.0),
                number(&p.get_offset_y(), 0.0, -10.0, 10.0),
            ),
            turn_levels: p.get_turn_levels(),
            names: p.get_names(),
        },
        look: PrintLook {
            dpi: pick(&DPI, p.get_dpi(), 300),
            grid: p.get_grid(),
            colour,
            wall_lines: p.get_walls(),
        },
        grouping: if p.get_grouping() == 1 {
            Grouping::Separately
        } else {
            Grouping::Together
        },
        piece_name: piece.name(),
    }
}

/// What a worker needs to lay the print out.
struct Work {
    open: Scene,
    other: Option<(Scene, String)>,
    choices: Vec<LevelChoice>,
    asked: Asked,
    open_library: crate::OpenLibrary,
    images: Arc<dyn AssetImages>,
}

impl Work {
    fn of(ui: &MainWindow, s: &State) -> Self {
        Self {
            open: s.session.document().scene().clone(),
            other: s.print.other.clone(),
            choices: s
                .print
                .rows
                .iter()
                .map(|r| LevelChoice {
                    source: r.source,
                    level: r.level,
                    role: r.role,
                    roof: r.roof,
                })
                .collect(),
            asked: asked(ui),
            open_library: s.services.open_library.clone(),
            images: Arc::clone(&s.services.images),
        }
    }

    /// Runs `f` with the laid-out print and its baker's inputs.
    fn lay_out<T>(
        &self,
        f: impl FnOnce(&Prepared, &PrintPlan, &dyn AssetLookup, &dyn AssetImages) -> Result<T, String>,
    ) -> Result<T, String> {
        let library = (self.open_library)().map_err(|e| e.to_string())?;
        let lookup = LibraryLookup::new(library.as_ref());
        let other = self.other.as_ref().map(|(s, n)| (s, n.as_str()));
        let prepared = job::prepare(
            &self.open,
            other,
            &self.choices,
            self.asked.grouping,
            &lookup,
            self.images.as_ref(),
        );
        let plan = plan(&prepared.job, &self.asked.settings).map_err(|e| e.to_string())?;
        f(&prepared, &plan, &lookup, self.images.as_ref())
    }
}

fn summary(plan: &PrintPlan, asked: &Asked) -> Vec<String> {
    let mut lines = Vec::new();
    let several = plan.posters.len() > 1;
    for (i, p) in plan.posters.iter().enumerate() {
        let n = p.grid.sheets.len();
        lines.push(format!(
            "{}{} poster ({:.0} × {:.0} mm): {n} sheet{}{}",
            if several {
                format!("{}. ", i + 1)
            } else {
                String::new()
            },
            p.result_name,
            p.result.width,
            p.result.height,
            if n == 1 { "" } else { "s" },
            if p.duplex() { ", both sides" } else { "" },
        ));
    }
    let overlay_sheets = plan
        .overlays
        .iter()
        .filter(|p| matches!(p.kind, PageKind::Overlay(_)))
        .count();
    if overlay_sheets > 0 {
        lines.push(format!(
            "Overlays: {overlay_sheets} sheet{}",
            if overlay_sheets == 1 { "" } else { "s" }
        ));
    }
    lines.push(format!(
        "{} pages of {} in the PDF",
        plan.pages().len(),
        asked.piece_name
    ));
    lines
}

/// The preview, made on a worker.
struct Preview {
    summary: Vec<String>,
    duplex: bool,
    joined: Vec<Composed>,
    joined_back: Vec<Composed>,
    sheets: Vec<Composed>,
}

fn whole(key: usize, scene: &Scene) -> MapImage {
    let rect = RectMm::new(0.0, 0.0, 1.0, 1.0);
    MapImage {
        level: key,
        cells: CellRect {
            x: 0.0,
            y: 0.0,
            w: scene.size.x,
            h: scene.size.y,
        },
        turned: false,
        rect,
        clip: rect,
    }
}

fn make_preview(work: &Work) -> Result<Preview, String> {
    work.lay_out(|prepared, plan, lookup, images| {
        let longest = prepared
            .levels
            .iter()
            .map(|l| l.scene.size.x.max(l.scene.size.y))
            .fold(1.0, f64::max);
        let ppc = PREVIEW_PPC.min(PREVIEW_SIDE / longest).max(2.0);
        let look = PrintLook {
            dpi: ppc as u32,
            ..work.asked.look
        };
        let mut baker = PrintBaker::new(lookup, images, look);
        for l in &prepared.levels {
            if l.overlay {
                baker.add_overlay(l.key, l.scene.clone());
            } else {
                baker.add_level(l.key, l.scene.clone());
            }
        }
        let mut levels = HashMap::new();
        for l in &prepared.levels {
            let image = baker
                .image(&whole(l.key, &l.scene))
                .map_err(|e| e.to_string())?;
            levels.insert(
                l.key,
                LevelImage {
                    image,
                    ppc: f64::from(look.dpi),
                },
            );
        }
        let fit = |paper: Paper| (1400.0 / paper.width.max(paper.height)).min(1.2);
        let several = plan.posters.len() > 1;
        let mut joined = Vec::new();
        let mut joined_back = Vec::new();
        let mut sheets = Vec::new();
        for (i, poster) in plan.posters.iter().enumerate() {
            let name = if several {
                format!("Poster {}: {}", i + 1, poster.result_name)
            } else {
                format!("Poster: {}", poster.result_name)
            };
            let front = preview::joined(poster, false);
            joined.push(preview::compose(
                &front,
                name.clone(),
                &levels,
                fit(poster.result),
            ));
            if poster.duplex() {
                let back = preview::joined(poster, true);
                joined_back.push(preview::compose(&back, name, &levels, fit(poster.result)));
            }
            let labels: Vec<String> = poster.grid.sheets.iter().map(|s| s.label.clone()).collect();
            for page in &poster.pages {
                let title = preview::title(page, &labels);
                sheets.push(preview::compose(page, title, &levels, 1.0));
            }
        }
        for o in &prepared.job.overlays {
            let page = preview::overlay_on_base(o);
            let title = format!("Overlay: {} on {}", o.name, o.over);
            joined.push(preview::compose(&page, title, &levels, fit(page.paper)));
        }
        for page in &plan.overlays {
            sheets.push(preview::compose(
                page,
                preview::title(page, &[]),
                &levels,
                1.0,
            ));
        }
        Ok(Preview {
            summary: summary(plan, &work.asked),
            duplex: plan.posters.iter().any(|p| p.duplex()),
            joined,
            joined_back,
            sheets,
        })
    })
}

fn slint_page(c: Composed) -> PreviewPage {
    let image = Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &c.image.rgba,
        c.image.width,
        c.image.height,
    ));
    let strokes: Vec<PreviewStroke> = c
        .strokes
        .into_iter()
        .map(|(commands, width, gray)| PreviewStroke {
            commands: commands.into(),
            width: width as f32,
            gray,
        })
        .collect();
    let texts: Vec<PreviewText> = c
        .texts
        .into_iter()
        .map(|t| PreviewText {
            x: t.center.x as f32,
            y: t.center.y as f32,
            size: t.size as f32,
            text: t.text.into(),
            bold: t.bold,
            gray: t.gray,
        })
        .collect();
    PreviewPage {
        title: c.title.into(),
        image,
        width: c.paper.width as f32,
        height: c.paper.height as f32,
        strokes: ModelRc::new(VecModel::from(strokes)),
        texts: ModelRc::new(VecModel::from(texts)),
    }
}

fn pages_model(pages: Vec<Composed>) -> ModelRc<PreviewPage> {
    ModelRc::new(VecModel::from(
        pages.into_iter().map(slint_page).collect::<Vec<_>>(),
    ))
}

/// Lays the print out again and remakes the preview in the background.
fn relayout(ui: &MainWindow, s: &State) {
    let p = ui.global::<PrintState>();
    if !p.get_active() {
        return;
    }
    let generation = s.print.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let latest = Arc::clone(&s.print.generation);
    let work = Work::of(ui, s);
    p.set_busy(true);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = make_preview(&work);
        if latest.load(Ordering::SeqCst) != generation {
            return;
        }
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if latest.load(Ordering::SeqCst) != generation {
                return;
            }
            let p = ui.global::<PrintState>();
            p.set_busy(false);
            match result {
                Ok(preview) => {
                    p.set_error(SharedString::new());
                    p.set_summary(ModelRc::new(VecModel::from(
                        preview
                            .summary
                            .into_iter()
                            .map(SharedString::from)
                            .collect::<Vec<_>>(),
                    )));
                    p.set_duplex(preview.duplex);
                    if !preview.duplex {
                        p.set_side(0);
                    }
                    p.set_assembled(pages_model(preview.joined));
                    p.set_assembled_back(pages_model(preview.joined_back));
                    p.set_sheets(pages_model(preview.sheets));
                }
                Err(e) => {
                    p.set_error(e.into());
                    p.set_summary(ModelRc::default());
                }
            }
        });
    });
}

fn enter(ui: &MainWindow, s: &mut State) {
    let p = ui.global::<PrintState>();
    rebuild_rows(s);
    show_rows(ui, s);
    p.set_active(true);
    ui.set_tool_panel_open(true);
    s.status = "Print: choose the levels and sizes on the left; Esc goes back to the map.".into();
    relayout(ui, s);
}

fn leave(ui: &MainWindow, s: &mut State) {
    // Results still underway are dropped.
    s.print.generation.fetch_add(1, Ordering::SeqCst);
    let p = ui.global::<PrintState>();
    p.set_active(false);
    p.set_busy(false);
    s.status = "Back to the map.".into();
    settings::save(ui, s);
}

fn pick_other(ui: &MainWindow, s: &mut State) {
    let Some(path) = FileDialog::new()
        .set_title("Print levels of another map")
        .add_filter("MapSloth map", &["slothmap"])
        .pick_file()
    else {
        return;
    };
    match s.services.repository.load(&path) {
        Ok(scene) => {
            let name = path
                .file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| scene.name.clone());
            let current = scene.level.id;
            s.print.other = Some((scene, name));
            rebuild_rows(s);
            // Its level being edited goes on the back unless chosen otherwise.
            if let Some(r) = s
                .print
                .rows
                .iter_mut()
                .find(|r| r.source == Source::Other && r.level == current)
                && r.role == Role::Off
            {
                r.role = Role::Back;
            }
            show_rows(ui, s);
            relayout(ui, s);
        }
        Err(e) => error_dialog("Could not open map", &format!("{}: {e}", path.display())),
    }
}

fn save(ui: &MainWindow, s: &mut State) {
    let name = if s.session.document().scene().name.is_empty() {
        "Poster".to_string()
    } else {
        s.session.document().scene().name.clone()
    };
    let Some(mut path) = FileDialog::new()
        .set_title("Save the print as PDF")
        .add_filter("PDF", &["pdf"])
        .set_file_name(format!("{name}.pdf"))
        .save_file()
    else {
        return;
    };
    if path.extension().is_none() {
        path.set_extension(s.services.printer.extension());
    }
    let work = Work::of(ui, s);
    let printer = Arc::clone(&s.services.printer);
    let p = ui.global::<PrintState>();
    p.set_saving(true);
    s.status = format!("Printing to {}…", path.display());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let progress_ui = weak.clone();
        let result = work.lay_out(|prepared, plan, lookup, images| {
            let mut baker = PrintBaker::new(lookup, images, work.asked.look);
            for l in &prepared.levels {
                if l.overlay {
                    baker.add_overlay(l.key, l.scene.clone());
                } else {
                    baker.add_level(l.key, l.scene.clone());
                }
            }
            let pages = plan.pages();
            printer
                .write(
                    &pages,
                    &baker as &dyn PageImages,
                    &path,
                    &mut |done, total| {
                        let message = format!("Printing page {done} of {total}…");
                        let _ = progress_ui.upgrade_in_event_loop(move |ui| {
                            ui.global::<PrintState>().invoke_report(message.into());
                        });
                    },
                )
                .map_err(|e| e.to_string())?;
            Ok(baker.missing().len())
        });
        let message = match &result {
            Ok(0) => format!("Saved the print to {}", path.display()),
            Ok(n) => format!(
                "Saved the print to {} ({n} missing asset{} left out)",
                path.display(),
                if *n == 1 { "" } else { "s" }
            ),
            Err(e) => format!("Printing failed: {e}"),
        };
        let failed = result.err();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if let Some(e) = failed {
                error_dialog("Printing failed", &e);
            }
            let p = ui.global::<PrintState>();
            p.set_saving(false);
            p.invoke_report(message.into());
        });
    });
}

/// Wires print mode's callbacks.
pub fn connect(ui: &MainWindow, state: &Shared) {
    let p = ui.global::<PrintState>();
    let mut results: Vec<SharedString> = vec!["Suggested".into()];
    results.extend(RESULT_SIZES.iter().map(|s| SharedString::from(s.name())));
    results.push("Custom".into());
    p.set_results(ModelRc::new(VecModel::from(results)));
    let mut pieces: Vec<SharedString> = PIECES
        .iter()
        .map(|s| SharedString::from(s.name()))
        .collect();
    pieces.push("Custom".into());
    p.set_pieces(ModelRc::new(VecModel::from(pieces)));

    p.on_enter(action(ui, state, enter));
    p.on_leave(action(ui, state, leave));
    p.on_changed(action(ui, state, |ui, s| relayout(ui, s)));
    let role = with_state(ui, state, |ui, s, (i, role): (i32, i32)| {
        if let Some(r) = usize::try_from(i)
            .ok()
            .and_then(|i| s.print.rows.get_mut(i))
        {
            r.role = match role {
                1 => Role::Front,
                2 => Role::Back,
                3 => Role::Overlay,
                _ => Role::Off,
            };
        }
        show_rows(ui, s);
        relayout(ui, s);
    });
    p.on_role(move |i, r| role((i, r)));
    let roof = with_state(ui, state, |ui, s, (i, roof): (i32, bool)| {
        if let Some(r) = usize::try_from(i)
            .ok()
            .and_then(|i| s.print.rows.get_mut(i))
        {
            r.roof = roof;
        }
        show_rows(ui, s);
        relayout(ui, s);
    });
    p.on_roof(move |i, r| roof((i, r)));
    p.on_pick_other(action(ui, state, pick_other));
    p.on_drop_other(action(ui, state, |ui, s| {
        s.print.other = None;
        rebuild_rows(s);
        show_rows(ui, s);
        relayout(ui, s);
    }));
    p.on_save(action(ui, state, save));
    let (weak, st) = (ui.as_weak(), Rc::clone(state));
    p.on_report(move |message| {
        let Some(ui) = weak.upgrade() else { return };
        let mut s = st.borrow_mut();
        s.status = message.to_string();
        refresh(&ui, &s);
    });
}

// Settings (in the layout map the UI keeps for itself).
const KEYS: [&str; 20] = [
    "print.result",
    "print.resultTurn",
    "print.resultWidth",
    "print.resultHeight",
    "print.piece",
    "print.pieceTurn",
    "print.pieceWidth",
    "print.pieceHeight",
    "print.margin",
    "print.overlap",
    "print.colour",
    "print.dpi",
    "print.grid",
    "print.walls",
    "print.names",
    "print.turnLevels",
    "print.flip",
    "print.offsetX",
    "print.offsetY",
    "print.grouping",
];

/// Print settings for `settings.json` (layout keys `print.*`).
pub fn store_settings(ui: &MainWindow, layout: &mut BTreeMap<String, String>) {
    let p = ui.global::<PrintState>();
    let values = [
        p.get_result().to_string(),
        p.get_result_turn().to_string(),
        p.get_result_width().to_string(),
        p.get_result_height().to_string(),
        p.get_piece().to_string(),
        p.get_piece_turn().to_string(),
        p.get_piece_width().to_string(),
        p.get_piece_height().to_string(),
        p.get_margin().to_string(),
        p.get_overlap().to_string(),
        p.get_colour().to_string(),
        p.get_dpi().to_string(),
        p.get_grid().to_string(),
        p.get_walls().to_string(),
        p.get_names().to_string(),
        p.get_turn_levels().to_string(),
        p.get_flip().to_string(),
        p.get_offset_x().to_string(),
        p.get_offset_y().to_string(),
        p.get_grouping().to_string(),
    ];
    for (key, value) in KEYS.iter().zip(values) {
        layout.insert((*key).to_string(), value);
    }
}

/// Puts stored print settings back into the panel.
pub fn restore_settings(ui: &MainWindow, layout: &BTreeMap<String, String>) {
    let p = ui.global::<PrintState>();
    let get = |key: &str| layout.get(key).map(String::as_str);
    let int = |key: &str| {
        get(key)
            .and_then(|v| v.parse::<i32>().ok())
            .map(|v| v.max(0))
    };
    let text = |key: &str| get(key).map(SharedString::from);
    let flag = |key: &str| get(key).map(|v| v == "true");
    if let Some(v) = int("print.result") {
        p.set_result(v);
    }
    if let Some(v) = int("print.resultTurn") {
        p.set_result_turn(v);
    }
    if let Some(v) = int("print.piece") {
        p.set_piece(v);
    }
    if let Some(v) = int("print.pieceTurn") {
        p.set_piece_turn(v);
    }
    if let Some(v) = int("print.colour") {
        p.set_colour(v);
    }
    if let Some(v) = int("print.dpi") {
        p.set_dpi(v);
    }
    if let Some(v) = int("print.flip") {
        p.set_flip(v);
    }
    if let Some(v) = int("print.grouping") {
        p.set_grouping(v);
    }
    if let Some(v) = text("print.resultWidth") {
        p.set_result_width(v);
    }
    if let Some(v) = text("print.resultHeight") {
        p.set_result_height(v);
    }
    if let Some(v) = text("print.pieceWidth") {
        p.set_piece_width(v);
    }
    if let Some(v) = text("print.pieceHeight") {
        p.set_piece_height(v);
    }
    if let Some(v) = text("print.margin") {
        p.set_margin(v);
    }
    if let Some(v) = text("print.overlap") {
        p.set_overlap(v);
    }
    if let Some(v) = text("print.offsetX") {
        p.set_offset_x(v);
    }
    if let Some(v) = text("print.offsetY") {
        p.set_offset_y(v);
    }
    if let Some(v) = flag("print.grid") {
        p.set_grid(v);
    }
    if let Some(v) = flag("print.walls") {
        p.set_walls(v);
    }
    if let Some(v) = flag("print.names") {
        p.set_names(v);
    }
    if let Some(v) = flag("print.turnLevels") {
        p.set_turn_levels(v);
    }
}
