//! Portals on the map and the portal panel: the session decides
//! (ADR-0098); this draws the areas and links and sends what is picked
//! (the Portal tool is in `mapsloth-tools`).

use mapsloth_session::Intent;
use mapsloth_session::domain::geometry::Point;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State, action,
    generated::{MapState, PortalMarker, PortalState},
    intents::send,
    with_state,
};

/// Pushes portal outlines, same-map link lines and the panel.
pub fn show(ui: &MainWindow, s: &State) {
    let Some(camera) = s.session.camera() else {
        return;
    };
    let screen = |p: Point| camera.world_to_screen(p, s.map_size);
    let view = s.session.portal_view();
    let markers: Vec<PortalMarker> = view
        .markers
        .iter()
        .map(|m| {
            let (a, b) = (screen(m.rect.min), screen(m.rect.max));
            PortalMarker {
                x: a.x as f32,
                y: a.y as f32,
                width: (b.x - a.x) as f32,
                height: (b.y - a.y) as f32,
                label: m.label.as_str().into(),
                selected: m.selected,
            }
        })
        .collect();
    let links: String = view
        .links
        .iter()
        .map(|link| {
            let (from, to) = (screen(link.from), screen(link.to));
            format!("M {:.1} {:.1} L {:.1} {:.1} ", from.x, from.y, to.x, to.y)
        })
        .collect();
    ui.global::<MapState>()
        .set_portal_markers(ModelRc::new(VecModel::from(markers)));
    ui.global::<MapState>().set_portal_links(links.into());
    ui.global::<PortalState>().set_selected(view.selected);
    if view.selected {
        ui.global::<PortalState>().set_target(view.target.into());
    }
    let choices: Vec<SharedString> = view.link_choices.into_iter().map(Into::into).collect();
    ui.global::<PortalState>()
        .set_link_choices(ModelRc::new(VecModel::from(choices)));
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let portal_state = ui.global::<PortalState>();
    portal_state.on_choose_map(action(ui, state, |ui, s| {
        send(ui, s, Intent::PortalChooseMap);
    }));
    portal_state.on_link(with_state(ui, state, |ui, s, index: i32| {
        if let Ok(index) = usize::try_from(index) {
            send(ui, s, Intent::PortalLink(index));
        }
    }));
    portal_state.on_follow(action(ui, state, |ui, s| {
        send(ui, s, Intent::PortalFollow);
    }));
}
