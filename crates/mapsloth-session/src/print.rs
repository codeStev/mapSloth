//! Printing (ADR-0091, ADR-0093): the levels chosen for the poster and
//! their roles, another map whose levels may go on the back, what the
//! print panel asks for, the preview laid out and baked on a background
//! job (only the newest counts), and the PDF written on a job with
//! progress.

mod options;
pub mod preview;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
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
        by_hand::{ByHand, MoveError},
        job::{self, LevelChoice, Prepared, Role, Source},
        layout::{
            Flip, Grouping, LARGEST_CELL, PrintPlan, PrintSettings, ResultSize, SMALLEST_CELL,
            Scale, cell_text, plan,
        },
        model::{CellRect, MapImage, PageKind, PointMm},
        paper::{Orientation, Paper, PaperSize, RectMm, cells_to_mm},
        sheets::SheetSettings,
        tone::ColourMode,
    },
};
use mapsloth_domain::{id::LevelId, scene::Scene};

use self::preview::{Composed, LevelImage};
use crate::{Event, FileFilter, OpenLibrary, PathRequest, Pending, Session};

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

/// What the print panel asks for, as entered (menu indices and typed
/// text; the session reads numbers from the text).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PrintForm {
    /// The poster size: 0 suggested, then [`print_result_sizes`], then
    /// custom.
    pub result: usize,
    /// How large the maps are: 0 an inch a square, 1 fitted to the poster
    /// size, 2 `cell`.
    pub scale: usize,
    /// The size of a square in mm, for scale 2.
    pub cell: String,
    /// The poster's orientation: auto, portrait, landscape.
    pub result_turn: usize,
    /// A custom poster's width and height in mm.
    pub result_width: String,
    /// See `result_width`.
    pub result_height: String,
    /// The sheet size: [`print_pieces`], then custom.
    pub piece: usize,
    /// The sheets' orientation.
    pub piece_turn: usize,
    /// A custom sheet's width and height in mm.
    pub piece_width: String,
    /// See `piece_width`.
    pub piece_height: String,
    /// The printer's margin and the glue strips' width in mm.
    pub margin: String,
    /// See `margin`.
    pub overlap: String,
    /// Colour, greyscale or ink-saving greyscale.
    pub colour: usize,
    /// 150, 200 or 300 dpi.
    pub dpi: usize,
    /// Print the grid, walls as lines, level names.
    pub grid: bool,
    /// See `grid`.
    pub walls: bool,
    /// See `grid`.
    pub names: bool,
    /// Levels may turn 90° to need fewer sheets.
    pub turn_levels: bool,
    /// Double-sided: flip on the long (0) or short edge.
    pub flip: usize,
    /// The back's offset in mm.
    pub offset_x: String,
    /// See `offset_x`.
    pub offset_y: String,
    /// The levels together on one poster (0) or one each.
    pub grouping: usize,
}

/// A level listed in the print panel.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PrintRow {
    /// The level's name (with the other map's name for its levels).
    pub name: String,
    /// Its role's index in [`roles`](Self::roles).
    pub role: usize,
    /// "Not printed", "Front", "Back", and "Overlay on …" for upper levels.
    pub roles: Vec<String>,
    /// Whether its roof (Overhead layers) is printed as an overlay.
    pub roof: bool,
    /// Whether it has a roof.
    pub has_roof: bool,
}

/// The print preview.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PrintPreview {
    /// What gets printed: posters, sheets, pages.
    pub summary: Vec<String>,
    /// Whether anything is double-sided.
    pub duplex: bool,
    /// Whether the levels were arranged by hand.
    pub by_hand: bool,
    /// The joined posters (front) and overlays.
    pub joined: Vec<Composed>,
    /// The joined posters' backs.
    pub joined_back: Vec<Composed>,
    /// Every sheet.
    pub sheets: Vec<Composed>,
}

/// A print written for a printer: its pages are laid out for the paper,
/// to be printed at their actual size.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PrintFile {
    /// The PDF.
    pub file: PathBuf,
    /// The paper, upright, in mm.
    pub paper: Paper,
    /// Printed on both sides, front and back pages alternating.
    pub two_sided: bool,
    /// Turned over its short edge rather than its long one.
    pub short_edge: bool,
}

/// What a written print says and tells the UI.
struct Written {
    message: String,
    event: Event,
}

/// The poster sizes after *Suggested*, by name.
pub fn print_result_sizes() -> Vec<String> {
    RESULT_SIZES.iter().map(|s| s.name()).collect()
}

/// The sheet sizes, by name.
pub fn print_pieces() -> Vec<String> {
    PIECES.iter().map(|s| s.name()).collect()
}

/// A level listed in the print panel, with what was chosen for it.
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

/// Print mode's state.
#[derive(Default)]
pub(crate) struct PrintMode {
    active: bool,
    /// Bumped on every new layout; older results are dropped.
    generation: Arc<AtomicU64>,
    /// Another map whose levels may be printed too, and its name.
    other: Option<(Scene, String)>,
    rows: Vec<Row>,
    /// What the panel asked for last.
    form: PrintForm,
    busy: bool,
    saving: bool,
    /// The newest preview, or why there is none.
    preview: Option<Result<PrintPreview, String>>,
    /// Where each poster's levels lie; empty while that is unknown.
    laid: Vec<ByHand>,
    /// The levels were arranged by hand: they stay as `laid`.
    by_hand: bool,
    /// Counts up whenever what print mode shows changes.
    revision: u64,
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

fn role_index(role: Role) -> usize {
    match role {
        Role::Off => 0,
        Role::Front => 1,
        Role::Back => 2,
        Role::Overlay => 3,
    }
}

fn number(text: &str, default: f64, min: f64, max: f64) -> f64 {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map_or(default, |v| v.clamp(min, max))
}

fn pick<T: Copy>(list: &[T], i: usize, default: T) -> T {
    list.get(i).copied().unwrap_or(default)
}

/// What the panel asks for, read.
#[derive(Clone)]
struct Asked {
    settings: PrintSettings,
    look: PrintLook,
    grouping: Grouping,
    piece_name: String,
}

fn asked(form: &PrintForm) -> Asked {
    let result_turn = pick(&TURNS, form.result_turn, Orientation::Auto);
    let result = match form.result {
        0 => ResultSize::Suggested(result_turn),
        i if (1..=RESULT_SIZES.len()).contains(&i) => {
            ResultSize::Paper(RESULT_SIZES[i - 1], result_turn)
        }
        _ => ResultSize::Paper(
            PaperSize::Custom(Paper::new(
                number(&form.result_width, 841.0, 50.0, 10_000.0),
                number(&form.result_height, 1189.0, 50.0, 10_000.0),
            )),
            result_turn,
        ),
    };
    let piece = match PIECES.get(form.piece) {
        Some(size) => *size,
        None => PaperSize::Custom(Paper::new(
            number(&form.piece_width, 210.0, 60.0, 2000.0),
            number(&form.piece_height, 297.0, 60.0, 2000.0),
        )),
    };
    let colour = pick(
        &[
            ColourMode::Colour,
            ColourMode::Greyscale,
            ColourMode::InkSaving,
        ],
        form.colour,
        ColourMode::Colour,
    );
    Asked {
        settings: PrintSettings {
            result,
            scale: match form.scale {
                0 => Scale::default(),
                1 => Scale::Fit,
                _ => Scale::Cell(number(&form.cell, 20.0, SMALLEST_CELL, LARGEST_CELL)),
            },
            sheets: SheetSettings {
                piece: piece.paper(),
                orientation: pick(&TURNS, form.piece_turn, Orientation::Auto),
                margin: number(&form.margin, 5.0, 0.0, 25.0),
                overlap: number(&form.overlap, 10.0, 3.0, 40.0),
                ..SheetSettings::default()
            },
            flip: if form.flip == 1 {
                Flip::ShortEdge
            } else {
                Flip::LongEdge
            },
            back_offset: PointMm::new(
                number(&form.offset_x, 0.0, -10.0, 10.0),
                number(&form.offset_y, 0.0, -10.0, 10.0),
            ),
            turn_levels: form.turn_levels,
            names: form.names,
        },
        look: PrintLook {
            dpi: pick(&DPI, form.dpi, 300),
            grid: form.grid,
            colour,
            wall_lines: form.walls,
        },
        grouping: if form.grouping == 1 {
            Grouping::Separately
        } else {
            Grouping::Together
        },
        piece_name: piece.name(),
    }
}

/// What a job needs to lay the print out.
struct Work {
    open: Scene,
    other: Option<(Scene, String)>,
    choices: Vec<LevelChoice>,
    /// The posters as arranged by hand.
    by_hand: Vec<ByHand>,
    asked: Asked,
    open_library: OpenLibrary,
    images: Arc<dyn AssetImages>,
}

impl Work {
    /// Runs `f` with the laid-out print and its baker's inputs.
    fn lay_out<T>(
        &self,
        f: impl FnOnce(&Prepared, &PrintPlan, &dyn AssetLookup, &dyn AssetImages) -> Result<T, String>,
    ) -> Result<T, String> {
        let library = (self.open_library)().map_err(|e| e.to_string())?;
        let lookup = LibraryLookup::new(library.as_ref());
        let other = self.other.as_ref().map(|(s, n)| (s, n.as_str()));
        let mut prepared = job::prepare(
            &self.open,
            other,
            &self.choices,
            self.asked.grouping,
            &lookup,
            self.images.as_ref(),
        );
        prepared.job.by_hand.clone_from(&self.by_hand);
        let plan = plan(&prepared.job, &self.asked.settings).map_err(|e| e.to_string())?;
        f(&prepared, &plan, &lookup, self.images.as_ref())
    }

    /// A baker with every chosen level.
    fn baker<'a>(
        prepared: &Prepared,
        lookup: &'a dyn AssetLookup,
        images: &'a dyn AssetImages,
        look: PrintLook,
    ) -> PrintBaker<'a> {
        let mut baker = PrintBaker::new(lookup, images, look);
        for l in &prepared.levels {
            if l.overlay {
                baker.add_overlay(l.key, l.scene.clone());
            } else {
                baker.add_level(l.key, l.scene.clone());
            }
        }
        baker
    }
}

fn summary(plan: &PrintPlan, asked: &Asked) -> Vec<String> {
    let mut lines = Vec::new();
    let several = plan.posters.len() > 1;
    for (i, p) in plan.posters.iter().enumerate() {
        let n = p.grid.sheets.len();
        let mm = format!("{:.0} × {:.0} mm", p.result.width, p.result.height);
        // Custom sizes are named by their millimetres.
        let size = if p.result_name.ends_with("mm") {
            format!("{mm} poster")
        } else {
            format!("{} poster ({mm})", p.result_name)
        };
        lines.push(format!(
            "{}{size}: {n} sheet{}{}, 1 square = {} mm",
            if several {
                format!("{}. ", i + 1)
            } else {
                String::new()
            },
            if n == 1 { "" } else { "s" },
            if p.duplex() { ", both sides" } else { "" },
            cell_text(p.cell()),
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

fn whole(key: usize, scene: &Scene) -> MapImage {
    let (w, h) = (cells_to_mm(scene.size.x), cells_to_mm(scene.size.y));
    let rect = RectMm::new(0.0, 0.0, w, h);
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

/// The preview, and where each poster's levels lie.
fn make_preview(work: &Work) -> Result<(PrintPreview, Vec<ByHand>), String> {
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
        let baker = Work::baker(prepared, lookup, images, look);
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
            joined.push(Composed {
                places: preview::places(&poster.front),
                ..preview::compose(&front, name.clone(), &levels, fit(poster.result))
            });
            if poster.duplex() {
                let back = preview::joined(poster, true);
                joined_back.push(Composed {
                    places: preview::places(&poster.back),
                    ..preview::compose(&back, name, &levels, fit(poster.result))
                });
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
        let preview = PrintPreview {
            summary: summary(plan, &work.asked),
            by_hand: !work.by_hand.is_empty(),
            duplex: plan.posters.iter().any(|p| p.duplex()),
            joined,
            joined_back,
            sheets,
        };
        Ok((preview, plan.posters.iter().map(ByHand::of).collect()))
    })
}

impl Session {
    /// Whether print mode is on (the preview in the map area).
    pub fn print_active(&self) -> bool {
        self.print.active
    }

    /// The levels the print panel lists.
    pub fn print_rows(&self) -> Vec<PrintRow> {
        self.print
            .rows
            .iter()
            .map(|r| {
                let mut roles: Vec<String> =
                    vec!["Not printed".into(), "Front".into(), "Back".into()];
                if let Some(below) = &r.below {
                    roles.push(format!("Overlay on {below}"));
                }
                PrintRow {
                    name: r.name.clone(),
                    role: role_index(r.role),
                    roles,
                    roof: r.roof,
                    has_roof: r.has_roof,
                }
            })
            .collect()
    }

    /// The other map whose levels may be printed, by name.
    pub fn print_other_map(&self) -> Option<&str> {
        self.print.other.as_ref().map(|(_, n)| n.as_str())
    }

    /// Whether the preview is being made.
    pub fn print_busy(&self) -> bool {
        self.print.busy
    }

    /// Whether the PDF is being written.
    pub fn print_saving(&self) -> bool {
        self.print.saving
    }

    /// What the panel asked for last (kept with the settings).
    pub fn print_form(&self) -> &PrintForm {
        &self.print.form
    }

    /// The newest preview, or why there is none.
    pub fn print_preview(&self) -> Option<&Result<PrintPreview, String>> {
        self.print.preview.as_ref()
    }

    /// Counts up whenever what print mode shows changes.
    pub fn print_revision(&self) -> u64 {
        self.print.revision
    }

    /// The panel's level list again, keeping earlier choices.
    fn rebuild_print_rows(&mut self) {
        let scene = self.document.scene();
        let mut rows = rows_of(scene, Source::Open, "");
        if let Some((other, name)) = &self.print.other {
            rows.extend(rows_of(other, Source::Other, &format!(" ({name})")));
        }
        for row in &mut rows {
            if let Some(old) = self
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
        self.print.rows = rows;
        self.forget_print_places();
        self.print.revision += 1;
    }

    pub(crate) fn restore_print_form(&mut self, form: PrintForm) {
        self.print.form = form;
        self.print.revision += 1;
    }

    pub(crate) fn enter_print(&mut self, form: PrintForm) {
        self.rebuild_print_rows();
        self.print.active = true;
        self.set_status(
            if self.touch() {
                "Print: choose the levels and sizes on the left; Back goes back to the map."
            } else {
                "Print: choose the levels and sizes on the left; Esc goes back to the map."
            }
            .into(),
        );
        self.print_changed(form);
    }

    pub(crate) fn leave_print(&mut self) {
        // Results still underway are dropped.
        self.print.generation.fetch_add(1, Ordering::SeqCst);
        self.print.active = false;
        self.print.busy = false;
        self.print.revision += 1;
        self.set_status("Back to the map.".into());
    }

    fn work(&self) -> Work {
        Work {
            open: self.document.scene().clone(),
            other: self.print.other.clone(),
            choices: self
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
            by_hand: if self.print.by_hand {
                self.print.laid.clone()
            } else {
                Vec::new()
            },
            asked: asked(&self.print.form),
            open_library: Arc::clone(&self.ports.open_library),
            images: Arc::clone(&self.ports.images),
        }
    }

    /// The panel changed: lays the print out again.
    pub(crate) fn print_changed(&mut self, form: PrintForm) {
        self.take_print_form(form);
        if self.print.active {
            self.lay_print_out();
        }
    }

    /// Takes what the panel asks for. Another poster size, scale or
    /// grouping arranges the levels anew.
    fn take_print_form(&mut self, form: PrintForm) {
        if !self.print.form.arranges_like(&form) {
            self.forget_print_places();
        }
        self.print.form = form;
    }

    /// The levels are arranged automatically again.
    fn forget_print_places(&mut self) {
        self.print.by_hand = false;
        self.print.laid.clear();
    }

    /// Moves printed level `level` so its top left corner lies at `x`,
    /// `y` (mm on its side of the poster).
    pub(crate) fn move_print_level(&mut self, level: usize, x: f64, y: f64) {
        self.place_print_level(level, |poster| poster.moved(level, x, y));
    }

    /// Turns printed level `level` by 90°.
    pub(crate) fn turn_print_level(&mut self, level: usize) {
        self.place_print_level(level, |poster| poster.turned(level));
    }

    fn place_print_level(
        &mut self,
        level: usize,
        change: impl FnOnce(&ByHand) -> Result<ByHand, MoveError>,
    ) {
        // Nothing is known while another layout is being worked out.
        let Some(poster) = self.print.laid.iter_mut().find(|p| p.has(level)) else {
            return;
        };
        match change(poster) {
            Ok(new) => {
                *poster = new;
                self.print.by_hand = true;
                self.lay_print_out();
            }
            Err(e) => {
                self.set_status(format!("The level stays where it is: {e}."));
                // The UIs put it back.
                self.print.revision += 1;
            }
        }
    }

    /// Arranges the printed levels automatically again.
    pub(crate) fn arrange_print_levels(&mut self) {
        self.forget_print_places();
        self.lay_print_out();
    }

    /// Lays the print out and remakes the preview on a job.
    fn lay_print_out(&mut self) {
        let generation = self.print.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let latest = Arc::clone(&self.print.generation);
        let work = self.work();
        self.print.busy = true;
        self.print.revision += 1;
        self.spawn(move |report| {
            let result = make_preview(&work);
            if latest.load(Ordering::SeqCst) != generation {
                return;
            }
            report.send(move |session| {
                if session.print.generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                session.print.busy = false;
                let (preview, laid) = match result {
                    Ok((preview, laid)) => (Ok(preview), laid),
                    Err(e) => (Err(e), Vec::new()),
                };
                session.print.preview = Some(preview);
                session.print.laid = laid;
                session.print.revision += 1;
            });
        });
    }

    pub(crate) fn set_print_role(&mut self, row: usize, role: usize) {
        if let Some(r) = self.print.rows.get_mut(row) {
            r.role = match role {
                1 => Role::Front,
                2 => Role::Back,
                3 => Role::Overlay,
                _ => Role::Off,
            };
        }
        self.forget_print_places();
        self.print_changed(self.print.form.clone());
    }

    pub(crate) fn set_print_roof(&mut self, row: usize, roof: bool) {
        if let Some(r) = self.print.rows.get_mut(row) {
            r.roof = roof;
        }
        self.forget_print_places();
        self.print_changed(self.print.form.clone());
    }

    /// Asks for another map whose levels may be printed too.
    pub(crate) fn pick_print_map(&mut self) {
        let filters = vec![FileFilter {
            name: "MapSloth map".into(),
            extensions: vec!["slothmap".into()],
        }];
        self.ask(
            Event::AskPath(PathRequest::Open { filters }),
            Pending::PrintMap,
        );
    }

    pub(crate) fn print_map_picked(&mut self, path: PathBuf) {
        match self.ports.repository.load(&path) {
            Ok(scene) => {
                let name = path
                    .file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| scene.name.clone());
                let current = scene.level.id;
                self.print.other = Some((scene, name));
                self.rebuild_print_rows();
                // Its level being edited goes on the back unless chosen otherwise.
                if let Some(r) = self
                    .print
                    .rows
                    .iter_mut()
                    .find(|r| r.source == Source::Other && r.level == current)
                    && r.role == Role::Off
                {
                    r.role = Role::Back;
                }
                self.forget_print_places();
                self.print_changed(self.print.form.clone());
            }
            Err(e) => self.fail("Could not open map", format!("{}: {e}", path.display())),
        }
    }

    pub(crate) fn drop_print_map(&mut self) {
        self.print.other = None;
        self.rebuild_print_rows();
        self.print_changed(self.print.form.clone());
    }

    /// Asks where to save the print, then writes it on a job.
    pub(crate) fn save_print(&mut self, form: PrintForm) {
        self.take_print_form(form);
        let name = match self.document.scene().name.as_str() {
            "" => "Poster",
            name => name,
        };
        let extension = self.ports.printer.extension().to_string();
        let request = PathRequest::Save {
            suggested: format!("{name}.{extension}"),
            filter: FileFilter {
                name: self.ports.printer.name().into(),
                extensions: vec![extension],
            },
        };
        self.ask(Event::AskPath(request), Pending::PrintPath);
    }

    pub(crate) fn print_path_picked(&mut self, mut path: PathBuf) {
        if path.extension().is_none() {
            path.set_extension(self.ports.printer.extension());
        }
        self.write_print(path, |path, _, missing| Written {
            message: format!("Saved the print to {}{missing}", path.display()),
            event: Event::Exported { files: vec![path] },
        });
    }

    /// Writes the print into `folder`, for a printer.
    pub(crate) fn print_now(&mut self, form: PrintForm, folder: &Path) {
        if self.print.saving {
            return;
        }
        self.take_print_form(form);
        if let Err(e) = std::fs::create_dir_all(folder) {
            self.fail("Printing failed", format!("{}: {e}", folder.display()));
            return;
        }
        // The printer's queue shows the file's name.
        let name: String = self
            .document
            .scene()
            .name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || " -_".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .take(80)
            .collect();
        let name = match name.trim() {
            "" => "Poster",
            name => name,
        };
        let path = folder.join(format!("{name}.{}", self.ports.printer.extension()));
        let sheets = asked(&self.print.form).settings;
        self.write_print(path, move |file, two_sided, missing| Written {
            message: format!("The print is ready{missing}"),
            event: Event::PrintReady(PrintFile {
                file,
                paper: sheets.sheets.piece.portrait(),
                two_sided,
                short_edge: sheets.flip == Flip::ShortEdge,
            }),
        });
    }

    /// Writes the print to `path` on a job. `done` gets the path, whether
    /// it is printed on both sides and a note on missing assets.
    fn write_print(
        &mut self,
        path: PathBuf,
        done: impl FnOnce(PathBuf, bool, &str) -> Written + Send + 'static,
    ) {
        let work = self.work();
        let printer = Arc::clone(&self.ports.printer);
        self.print.saving = true;
        self.print.revision += 1;
        self.set_status(format!("Printing to {}…", path.display()));
        self.spawn(move |report| {
            let result = work.lay_out(|prepared, plan, lookup, images| {
                let baker = Work::baker(prepared, lookup, images, work.asked.look);
                let pages = plan.pages();
                printer
                    .write(
                        &pages,
                        &baker as &dyn PageImages,
                        &path,
                        &mut |done, total| {
                            report.status(format!("Printing page {done} of {total}…"));
                        },
                    )
                    .map_err(|e| e.to_string())?;
                Ok((baker.missing().len(), plan.duplex()))
            });
            let result = result.map(|(missing, two_sided)| {
                let missing = match missing {
                    0 => String::new(),
                    1 => " (1 missing asset left out)".into(),
                    n => format!(" ({n} missing assets left out)"),
                };
                done(path, two_sided, &missing)
            });
            report.send(move |session| {
                let message = match result {
                    Ok(written) => {
                        session.events.push_back(written.event);
                        written.message
                    }
                    Err(e) => {
                        let message = format!("Printing failed: {e}");
                        session.fail("Printing failed", e);
                        message
                    }
                };
                session.print.saving = false;
                session.print.revision += 1;
                session.set_status(message);
            });
        });
    }
}
