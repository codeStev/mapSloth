//! The map's legend (ADR-0072): what the colours of the wall and door
//! marks mean, for what the current level has.

use mapsloth_session::app::Swatch;
use slint::{Color, ComponentHandle, Model, ModelRc, VecModel};

use crate::{
    MainWindow, State,
    generated::{LegendRow, MapState},
};

/// The legend's rows: each section's heading, then its entries.
fn rows(state: &State) -> Vec<LegendRow> {
    let mut out = Vec::new();
    for section in state.session.legend() {
        out.push(LegendRow {
            heading: true,
            label: section.heading.into(),
            color: Color::from_argb_u8(0, 0, 0, 0),
            bar: false,
            faded: false,
        });
        for e in section.entries {
            let c = e.color;
            out.push(LegendRow {
                heading: false,
                label: e.label.into(),
                color: Color::from_argb_u8(c.a, c.r, c.g, c.b),
                bar: e.swatch == Swatch::Bar,
                faded: e.faded,
            });
        }
    }
    out
}

/// Shows the legend for the current level (only when it changed, so the
/// card isn't rebuilt on every refresh).
pub fn show(ui: &MainWindow, state: &State) {
    let new = rows(state);
    let old = ui.global::<MapState>().get_legend_rows();
    let same = old.row_count() == new.len()
        && new
            .iter()
            .enumerate()
            .all(|(i, r)| old.row_data(i).as_ref() == Some(r));
    if !same {
        ui.global::<MapState>()
            .set_legend_rows(ModelRc::new(VecModel::from(new)));
    }
}
