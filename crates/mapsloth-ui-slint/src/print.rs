//! Print mode (ADR-0093): the print settings in the left dock, the
//! preview in the map area. The session lays out, bakes and writes the PDF
//! on background jobs (ADR-0098); this sends what the panel asks for,
//! shows the session's rows and preview, and keeps the panel's values in
//! the settings.

use std::{cell::Cell, collections::BTreeMap};

use mapsloth_session::{Composed, Intent, PrintForm, print_pieces, print_result_sizes};
use slint::{
    ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel,
};

use crate::{
    MainWindow, Shared, State, action,
    generated::{PreviewPage, PreviewStroke, PreviewText, PrintLevelRow, PrintState},
    intents::send,
    settings, with_state,
};

/// What print mode last showed.
#[derive(Default)]
pub struct PrintMode {
    /// The session's print revision shown.
    shown: Cell<Option<u64>>,
}

/// What the print panel asks for.
fn form(ui: &MainWindow) -> PrintForm {
    let p = ui.global::<PrintState>();
    let index = |i: i32| usize::try_from(i).unwrap_or(0);
    PrintForm {
        result: index(p.get_result()),
        result_turn: index(p.get_result_turn()),
        result_width: p.get_result_width().into(),
        result_height: p.get_result_height().into(),
        piece: index(p.get_piece()),
        piece_turn: index(p.get_piece_turn()),
        piece_width: p.get_piece_width().into(),
        piece_height: p.get_piece_height().into(),
        margin: p.get_margin().into(),
        overlap: p.get_overlap().into(),
        colour: index(p.get_colour()),
        dpi: index(p.get_dpi()),
        grid: p.get_grid(),
        walls: p.get_walls(),
        names: p.get_names(),
        turn_levels: p.get_turn_levels(),
        flip: index(p.get_flip()),
        offset_x: p.get_offset_x().into(),
        offset_y: p.get_offset_y().into(),
        grouping: index(p.get_grouping()),
    }
}

fn slint_page(c: &Composed) -> PreviewPage {
    let image = Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &c.image.rgba,
        c.image.width,
        c.image.height,
    ));
    let strokes: Vec<PreviewStroke> = c
        .strokes
        .iter()
        .map(|(commands, width, gray)| PreviewStroke {
            commands: commands.as_str().into(),
            width: *width as f32,
            gray: *gray,
        })
        .collect();
    let texts: Vec<PreviewText> = c
        .texts
        .iter()
        .map(|t| PreviewText {
            x: t.center.x as f32,
            y: t.center.y as f32,
            size: t.size as f32,
            text: t.text.as_str().into(),
            bold: t.bold,
            gray: t.gray,
        })
        .collect();
    PreviewPage {
        title: c.title.as_str().into(),
        image,
        width: c.paper.width as f32,
        height: c.paper.height as f32,
        strokes: ModelRc::new(VecModel::from(strokes)),
        texts: ModelRc::new(VecModel::from(texts)),
    }
}

fn pages_model(pages: &[Composed]) -> ModelRc<PreviewPage> {
    ModelRc::new(VecModel::from(
        pages.iter().map(slint_page).collect::<Vec<_>>(),
    ))
}

/// Shows print mode as the session has it, when it changed.
pub fn show(ui: &MainWindow, s: &State) {
    let revision = s.session.print_revision();
    if s.print.shown.replace(Some(revision)) == Some(revision) {
        return;
    }
    let p = ui.global::<PrintState>();
    p.set_active(s.session.print_active());
    p.set_busy(s.session.print_busy());
    p.set_saving(s.session.print_saving());
    let rows: Vec<PrintLevelRow> = s
        .session
        .print_rows()
        .into_iter()
        .map(|r| PrintLevelRow {
            name: r.name.into(),
            role: i32::try_from(r.role).unwrap_or(0),
            roles: ModelRc::new(VecModel::from(
                r.roles
                    .into_iter()
                    .map(SharedString::from)
                    .collect::<Vec<_>>(),
            )),
            roof: r.roof,
            has_roof: r.has_roof,
        })
        .collect();
    p.set_levels(ModelRc::new(VecModel::from(rows)));
    p.set_other_map(s.session.print_other_map().unwrap_or_default().into());
    match s.session.print_preview() {
        Some(Ok(preview)) => {
            p.set_error(SharedString::new());
            p.set_summary(ModelRc::new(VecModel::from(
                preview
                    .summary
                    .iter()
                    .map(|l| SharedString::from(l.as_str()))
                    .collect::<Vec<_>>(),
            )));
            p.set_duplex(preview.duplex);
            if !preview.duplex {
                p.set_side(0);
            }
            p.set_assembled(pages_model(&preview.joined));
            p.set_assembled_back(pages_model(&preview.joined_back));
            p.set_sheets(pages_model(&preview.sheets));
        }
        Some(Err(e)) => {
            p.set_error(e.as_str().into());
            p.set_summary(ModelRc::default());
        }
        None => {}
    }
}

/// Wires print mode's callbacks.
pub fn connect(ui: &MainWindow, state: &Shared) {
    let p = ui.global::<PrintState>();
    let mut results: Vec<SharedString> = vec!["Suggested".into()];
    results.extend(print_result_sizes().into_iter().map(SharedString::from));
    results.push("Custom".into());
    p.set_results(ModelRc::new(VecModel::from(results)));
    let mut pieces: Vec<SharedString> =
        print_pieces().into_iter().map(SharedString::from).collect();
    pieces.push("Custom".into());
    p.set_pieces(ModelRc::new(VecModel::from(pieces)));

    p.on_enter(action(ui, state, |ui, s| {
        ui.set_tool_panel_open(true);
        send(ui, s, Intent::EnterPrint(form(ui)));
    }));
    p.on_leave(action(ui, state, |ui, s| {
        send(ui, s, Intent::LeavePrint);
        settings::save(ui, s);
    }));
    p.on_changed(action(ui, state, |ui, s| {
        send(ui, s, Intent::PrintChanged(form(ui)));
    }));
    let role = with_state(ui, state, |ui, s, (row, role): (i32, i32)| {
        if let (Ok(row), Ok(role)) = (usize::try_from(row), usize::try_from(role)) {
            send(ui, s, Intent::SetPrintRole { row, role });
        }
    });
    p.on_role(move |i, r| role((i, r)));
    let roof = with_state(ui, state, |ui, s, (row, roof): (i32, bool)| {
        if let Ok(row) = usize::try_from(row) {
            send(ui, s, Intent::SetPrintRoof { row, roof });
        }
    });
    p.on_roof(move |i, r| roof((i, r)));
    p.on_pick_other(action(ui, state, |ui, s| {
        send(ui, s, Intent::PickPrintMap);
    }));
    p.on_drop_other(action(ui, state, |ui, s| {
        send(ui, s, Intent::DropPrintMap);
    }));
    p.on_save(action(ui, state, |ui, s| {
        send(ui, s, Intent::SavePrint(form(ui)));
    }));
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
