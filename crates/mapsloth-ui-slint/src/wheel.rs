//! The tool wheel on the map (ADR-0105): the session's, drawn by
//! `wheel.slint`.

use mapsloth_session::ToolWheel;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{
    MainWindow, State,
    generated::{MapState, WheelEntry, WheelView},
};

/// Shows the wheel while it is open (only when it changed).
pub fn show(ui: &MainWindow, s: &State) {
    let wheel = s.session.tool_wheel();
    if *s.wheel_shown.borrow() == wheel {
        return;
    }
    ui.global::<MapState>().set_wheel_open(wheel.is_some());
    if let Some(ToolWheel {
        middle,
        radius,
        tool,
        tool_icon,
        entries,
    }) = &wheel
    {
        let entries: Vec<WheelEntry> = entries
            .iter()
            .map(|e| WheelEntry {
                x: e.at.x as f32,
                y: e.at.y as f32,
                label: e.label.as_str().into(),
                icon: e.icon.as_str().into(),
                enabled: e.enabled,
                chosen: e.chosen,
            })
            .collect();
        ui.global::<MapState>().set_wheel(WheelView {
            x: middle.x as f32,
            y: middle.y as f32,
            radius: *radius as f32,
            tool: tool.as_str().into(),
            icon: tool_icon.as_str().into(),
            entries: ModelRc::new(VecModel::from(entries)),
        });
    }
    s.wheel_shown.replace(wheel);
}
