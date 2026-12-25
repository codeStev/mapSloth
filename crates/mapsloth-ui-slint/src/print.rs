//! Print mode (ADR-0093): the print settings in the left dock, the
//! preview in the map area. The session lays out, bakes and writes the PDF
//! on background jobs (ADR-0098); this sends what the panel asks for,
//! shows the session's rows and preview, and keeps the panel's values in
//! the settings.

use std::cell::Cell;

use mapsloth_session::{Composed, Intent, PrintForm, print_pieces, print_result_sizes};
use slint::{
    ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel,
};

use crate::{
    MainWindow, Shared, State, action,
    generated::{
        LayoutState, PreviewPage, PreviewPlace, PreviewStroke, PreviewText, PrintLevelRow,
        PrintState,
    },
    intents::send,
    printers, settings, with_state,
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
        scale: index(p.get_scale()),
        cell: p.get_cell().into(),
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
        &c.image.0.rgba,
        c.image.0.width,
        c.image.0.height,
    ));
    let strokes: Vec<PreviewStroke> = c
        .strokes
        .iter()
        .map(|s| PreviewStroke {
            commands: s.commands.as_str().into(),
            width: s.width as f32,
            gray: s.gray,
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
    let places: Vec<PreviewPlace> = c
        .places
        .iter()
        .map(|p| PreviewPlace {
            level: i32::try_from(p.level).unwrap_or(0),
            name: p.name.as_str().into(),
            x: p.corner.x as f32,
            y: p.corner.y as f32,
            width: p.size.width as f32,
            height: p.size.height as f32,
        })
        .collect();
    PreviewPage {
        title: c.title.as_str().into(),
        image,
        width: c.paper.width as f32,
        height: c.paper.height as f32,
        strokes: ModelRc::new(VecModel::from(strokes)),
        texts: ModelRc::new(VecModel::from(texts)),
        places: ModelRc::new(VecModel::from(places)),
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
            p.set_by_hand(preview.by_hand);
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
        ui.global::<LayoutState>().set_tool_panel_open(true);
        printers::look_up(ui);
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
    let move_level = with_state(ui, state, |ui, s, (level, x, y): (i32, f32, f32)| {
        if let Ok(level) = usize::try_from(level) {
            let (x, y) = (f64::from(x), f64::from(y));
            send(ui, s, Intent::MovePrintLevel { level, x, y });
        }
    });
    p.on_move_level(move |l, x, y| move_level((l, x, y)));
    p.on_turn_level(with_state(ui, state, |ui, s, level: i32| {
        if let Ok(level) = usize::try_from(level) {
            send(ui, s, Intent::TurnPrintLevel(level));
        }
    }));
    p.on_arrange(action(ui, state, |ui, s| {
        send(ui, s, Intent::ArrangePrintLevels);
    }));
    p.on_pick_other(action(ui, state, |ui, s| {
        send(ui, s, Intent::PickPrintMap);
    }));
    p.on_drop_other(action(ui, state, |ui, s| {
        send(ui, s, Intent::DropPrintMap);
    }));
    p.on_print(action(ui, state, |ui, s| {
        let (form, folder) = (form(ui), printers::folder());
        send(ui, s, Intent::PrintNow { form, folder });
    }));
    p.on_told(with_state(ui, state, |_, s, message: SharedString| {
        s.status = message.into();
    }));
    p.on_save(action(ui, state, |ui, s| {
        send(ui, s, Intent::SavePrint(form(ui)));
    }));
}

/// Puts the print settings the session keeps into the panel.
pub fn restore_settings(ui: &MainWindow, form: &PrintForm) {
    let p = ui.global::<PrintState>();
    let int = |i: usize| i32::try_from(i).unwrap_or(0);
    p.set_result(int(form.result));
    p.set_scale(int(form.scale));
    p.set_cell(form.cell.as_str().into());
    p.set_result_turn(int(form.result_turn));
    p.set_result_width(form.result_width.as_str().into());
    p.set_result_height(form.result_height.as_str().into());
    p.set_piece(int(form.piece));
    p.set_piece_turn(int(form.piece_turn));
    p.set_piece_width(form.piece_width.as_str().into());
    p.set_piece_height(form.piece_height.as_str().into());
    p.set_margin(form.margin.as_str().into());
    p.set_overlap(form.overlap.as_str().into());
    p.set_colour(int(form.colour));
    p.set_dpi(int(form.dpi));
    p.set_grid(form.grid);
    p.set_walls(form.walls);
    p.set_names(form.names);
    p.set_turn_levels(form.turn_levels);
    p.set_flip(int(form.flip));
    p.set_offset_x(form.offset_x.as_str().into());
    p.set_offset_y(form.offset_y.as_str().into());
    p.set_grouping(int(form.grouping));
}
