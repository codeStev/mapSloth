//! Shows the tools on the plugin API (ADR-0036): the session hosts them
//! (ADR-0098); this draws the active tool's overlay and panel and turns
//! the window's input into intents.

mod overlay;
mod rows;

use std::{cell::RefCell, rc::Rc};

use mapsloth_session::domain::{
    geometry::{Point, Rect},
    scene::ContentHash,
};
use mapsloth_session::plugin_api::{
    Drops, Handled, Modifiers, PanelEvent, Picture, PointerKind, PointerPhase, Shape, ToolKey,
    Widget,
};
use mapsloth_session::{Intent, PointerInput, SELECT_TOOL, ToolInfo, ToolPanel, drops};
use slint::{ComponentHandle, FilterModel, Model, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State,
    assets::{slint_image, thumbnail},
    generated::{
        LayoutState, MapState, PanelWidget, ToolEntry, ToolGroup, ToolLabel, ToolRow, ToolState,
    },
    intents::{look, send},
    stamps, with_state,
};

pub use overlay::overlay_paths;
use rows::{DropSpot, RowImages, drop_spot, keep_cells, unpack_rows, widget_id, widget_row};

/// What the window tracks around the tools the session hosts.
pub struct Hosted {
    /// The tool last shown as active (`intents::show_tool`).
    pub shown_tool: Option<String>,
    /// The text field being typed into (its changes aren't pushed back
    /// until typing ends, so the cursor stays put).
    typing: Option<String>,
    /// The tool and widgets last pushed to the panel; `None` entries are
    /// pushed again on the next refresh.
    shown: RefCell<(Option<usize>, Vec<Option<Widget>>)>,
    model: Rc<VecModel<PanelWidget>>,
    /// Where each panel widget that takes dropped assets is (window
    /// coordinates), by row.
    /// Shared with the window's callback, which may run while the state
    /// is borrowed.
    drop_areas: Rc<RefCell<Vec<(usize, Rect)>>>,
    /// An asset dragged from the browser and the panel widget (row, entry)
    /// it is over.
    dragging: Option<(ContentHash, Option<DropSpot>)>,
    /// Images converted for the window, by picture (most recent last).
    pictures: RefCell<Vec<(Picture, slint::Image)>>,
}

impl Default for Hosted {
    fn default() -> Self {
        Self {
            shown_tool: None,
            typing: None,
            shown: RefCell::new((None, Vec::new())),
            model: Rc::new(VecModel::default()),
            drop_areas: Rc::default(),
            dragging: None,
            pictures: RefCell::new(Vec::new()),
        }
    }
}

/// The tool panel shown (none before the first frame).
fn shown_panel(ui: &MainWindow, s: &State) -> Option<ToolPanel> {
    look(ui, s, |session, cx| session.panel(cx))
}

/// A pointer event on the map for the active tool.
pub fn pointer(
    ui: &MainWindow,
    s: &mut State,
    phase: PointerPhase,
    screen: Point,
    shift: bool,
    ctrl: bool,
) {
    if phase == PointerPhase::Press {
        s.hosted.typing = None;
    }
    // Slint's pointer events say nothing of pens (ADR-0103).
    let input = PointerInput {
        phase,
        screen,
        shift,
        ctrl,
        pressure: None,
        kind: PointerKind::Mouse,
    };
    send(ui, s, Intent::Pointer(input));
}

/// A key for the active tool; `true` if it used it.
pub fn key(ui: &MainWindow, s: &mut State, key: ToolKey) -> bool {
    send(ui, s, Intent::ToolKey(key)) == Handled::Yes
}

/// Lets the tools finish an open edit (typing in a panel, a drag) before
/// undo or panning.
pub fn settle(ui: &MainWindow, s: &mut State) {
    s.hosted.typing = None;
    send(ui, s, Intent::Settle);
}

/// The window's tool changed (a click in the tools dock, a command): the
/// session switches to it. `false` if it was active already.
pub fn switched(ui: &MainWindow, s: &mut State) -> bool {
    s.hosted.typing = None;
    let id = ui.global::<ToolState>().get_current().to_string();
    send(ui, s, Intent::SelectTool(id)) == Handled::Yes
}

/// Switches to the tool that stamps prefabs (unless it is active);
/// `false` if there is none.
pub fn open_prefab_tool(ui: &MainWindow, s: &mut State) -> bool {
    send(ui, s, Intent::OpenPrefabTool) == Handled::Yes
}

/// A stamp was picked in the library: the tool that stamps prefabs gets
/// it (switched to first). `false` if there is none.
pub fn prefab_picked(ui: &MainWindow, s: &mut State, key: &str) -> bool {
    send(ui, s, Intent::PickPrefab(key.into())) == Handled::Yes
}

/// What picking a palette colour does now, for the line under the palette.
pub fn palette_hint(ui: &MainWindow, s: &State) -> String {
    look(ui, s, |session, cx| session.palette_hint(cx))
}

/// Whether the active tool's pointer is a brush.
pub fn is_brush(s: &State) -> bool {
    s.session.active_tool().is_some_and(|t| t.is_brush)
}

/// `picture` as a window image, converted once while it stays in use.
fn image(s: &State, picture: &Picture) -> slint::Image {
    let mut cache = s.hosted.pictures.borrow_mut();
    if let Some((_, image)) = cache.iter().find(|(p, _)| p == picture) {
        return image.clone();
    }
    let image = slint_image(&picture.0);
    cache.push((picture.clone(), image.clone()));
    // The panel preview and the overlay share pictures; keep a few.
    if cache.len() > 4 {
        cache.remove(0);
    }
    image
}

impl RowImages for State {
    fn thumbnail(&self, hash: &ContentHash) -> (slint::Image, bool) {
        thumbnail(&self.assets, hash)
    }

    fn name(&self, hash: &ContentHash) -> String {
        self.assets.name(hash)
    }

    fn picture(&self, picture: &Picture) -> slint::Image {
        image(self, picture)
    }
}

/// Pushes the panel of the tool whose panel shows, changing only rows
/// that changed (so focus and cursors stay).
fn show_panel(ui: &MainWindow, s: &State) {
    let shown_panel = shown_panel(ui, s);
    let target = shown_panel.as_ref().map(|p| (p.tool, p.inspects));
    // The Select tool shows only the part editing the selected element.
    let panel = shown_panel
        .map(|p| {
            if p.inspects {
                p.panel.inspected()
            } else {
                p.panel
            }
        })
        .map(unpack_rows)
        .unwrap_or_default();
    // Rows from here on are the "Selected …" part: the inspector shows them,
    // the tools dock the rest (ADR-0059). An inspected panel is all selected.
    let split = if target.is_some_and(|(_, inspects)| inspects) {
        0
    } else {
        panel.selected_from.unwrap_or(panel.widgets.len())
    };
    // Rows from `footer` to `split` stay at the bottom of the tools dock.
    let footer = panel.footer_from.unwrap_or(split).min(split);
    ui.global::<ToolState>()
        .set_widgets_inspect(target.is_some_and(|(_, inspects)| inspects));
    let hosted = &s.hosted;
    let mut shown = hosted.shown.borrow_mut();
    let same_shape = shown.0 == target.map(|(i, _)| i)
        && shown.1.len() == panel.widgets.len()
        && (0..shown.1.len()).all(|row| {
            hosted.model.row_data(row).is_some_and(|d| {
                d.inspector == (row >= split) && d.footer == (footer..split).contains(&row)
            })
        })
        && shown.1.iter().zip(&panel.widgets).all(|(old, new)| {
            old.as_ref().is_none_or(|old| {
                std::mem::discriminant(old) == std::mem::discriminant(new)
                    && widget_id(old) == widget_id(new)
            })
        });
    // Pushes widget `row`; it stays due (`None`) while thumbnails decode.
    let hover = hosted.dragging.as_ref().and_then(|(_, over)| *over);
    let push = |row: usize, w: &Widget| {
        let (mut data, ready) = widget_row(s, w);
        data.inspector = row >= split;
        data.footer = (footer..split).contains(&row);
        data.drop_ready = hosted.dragging.is_some() && drops(w) != Drops::None;
        if let Some((r, entry)) = hover
            && r == row
        {
            data.drop_hover = entry.map_or(-1, |e| e as i32);
        }
        (data, (ready && hover.is_none()).then(|| w.clone()))
    };
    if !same_shape {
        let (rows, kept): (Vec<_>, Vec<_>) = panel
            .widgets
            .iter()
            .enumerate()
            .map(|(row, w)| push(row, w))
            .unzip();
        // New rows report where they are once they exist. Slint reuses the
        // rows' elements, so a row that neither appears nor moves reports
        // nothing: its area stays, only rows no longer taking drops go.
        hosted.drop_areas.borrow_mut().retain(|(row, _)| {
            panel
                .widgets
                .get(*row)
                .is_some_and(|w| drops(w) != Drops::None)
        });
        hosted.model.set_vec(rows);
        *shown = (target.map(|(i, _)| i), kept);
    } else {
        for (row, new) in panel.widgets.iter().enumerate() {
            let typing = hosted
                .typing
                .as_deref()
                .is_some_and(|t| widget_id(new) == Some(t));
            if typing {
                // The field shows what is typed (two-way binding); remember
                // what the tool made of it, so later changes (undo) show.
                shown.1[row] = Some(new.clone());
            } else if shown.1[row].as_ref() != Some(new) {
                let (mut data, kept) = push(row, new);
                keep_cells(hosted.model.row_data(row), &mut data);
                hosted.model.set_row_data(row, data);
                shown.1[row] = kept;
            }
        }
    }
}

/// Draws the active tool's overlay.
fn show_overlay(ui: &MainWindow, s: &State) {
    let map_state = ui.global::<MapState>();
    let drawn = look(ui, s, |session, cx| {
        session.tool_view(cx).map(|view| {
            let v = &view;
            let shapes = session.overlay(v);
            // The first image of the overlay, at its place on the screen.
            let picture = shapes.iter().find_map(|shape| match shape {
                Shape::Image {
                    picture,
                    at,
                    origin,
                    size,
                    rotation,
                } => Some((picture.clone(), v.to_screen(*at), *origin, *size, *rotation)),
                _ => None,
            });
            let handles = shapes.iter().find_map(|shape| match shape {
                Shape::Handles { rect } => {
                    Some(Rect::spanning(v.to_screen(rect.min), v.to_screen(rect.max)))
                }
                _ => None,
            });
            let labels: Vec<ToolLabel> = shapes
                .iter()
                .filter_map(|shape| match shape {
                    Shape::Label { at, text } => {
                        let p = v.to_screen(*at);
                        Some(ToolLabel {
                            x: p.x as f32,
                            y: p.y as f32,
                            text: text.as_str().into(),
                        })
                    }
                    _ => None,
                })
                .collect();
            (
                overlay_paths(v, &shapes),
                picture,
                v.camera.zoom,
                handles,
                labels,
            )
        })
    });
    let (paths, picture, zoom, handles, labels) = drawn.unwrap_or_default();
    map_state.set_tool_paths(paths);
    map_state.set_tool_labels(ModelRc::new(VecModel::from(labels)));
    map_state.set_handles_visible(handles.is_some());
    if let Some(h) = handles {
        map_state.set_handles_x(h.min.x as f32);
        map_state.set_handles_y(h.min.y as f32);
        map_state.set_handles_width((h.max.x - h.min.x) as f32);
        map_state.set_handles_height((h.max.y - h.min.y) as f32);
    }
    map_state.set_tool_image_visible(picture.is_some());
    if let Some((picture, at, origin, size, rotation)) = picture {
        map_state.set_tool_image(image(s, &picture));
        map_state.set_tool_image_x(at.x as f32);
        map_state.set_tool_image_y(at.y as f32);
        map_state.set_tool_image_origin_x(origin.x as f32);
        map_state.set_tool_image_origin_y(origin.y as f32);
        map_state.set_tool_image_width(size.x as f32);
        map_state.set_tool_image_height(size.y as f32);
        map_state.set_tool_image_turn(rotation as f32);
        map_state.set_tool_image_cell_pixels(zoom as f32);
    }
}

/// Pushes the hosted tools' panel and overlay into the window.
pub fn show(ui: &MainWindow, s: &State) {
    show_panel(ui, s);
    show_overlay(ui, s);
}

/// A panel change for the tool whose panel shows.
fn panel_event(ui: &MainWindow, s: &mut State, event: PanelEvent) {
    let id = match &event {
        PanelEvent::Menu { id, .. }
        | PanelEvent::Slider { id, .. }
        | PanelEvent::SliderDone { id }
        | PanelEvent::Button { id }
        | PanelEvent::Text { id, .. }
        | PanelEvent::TextDone { id, .. }
        | PanelEvent::Remove { id, .. }
        | PanelEvent::Drop { id, .. }
        | PanelEvent::ListPick { id, .. } => id.clone(),
    };
    let text = matches!(event, PanelEvent::Text { .. });
    let refreshes_stamps = matches!(
        event,
        PanelEvent::Button { .. } | PanelEvent::TextDone { .. } | PanelEvent::Remove { .. }
    );
    s.hosted.typing = text.then(|| id.clone());
    if send(ui, s, Intent::Panel(event)) == Handled::No {
        return;
    }
    if !text {
        // A stamp may have been saved (Select), renamed or deleted (Stamp):
        // only buttons and fields do that, not slider drags.
        if refreshes_stamps {
            stamps::refresh_if_shown(ui, s);
        }
        // The user may have left the control showing something the tool
        // didn't take (e.g. invalid text): show the tool's state again.
        show_again(s, &id);
    }
}

/// Pushes widget `id` again on the next refresh.
fn show_again(s: &State, id: &str) {
    for w in s.hosted.shown.borrow_mut().1.iter_mut() {
        if w.as_ref().and_then(widget_id) == Some(id) {
            *w = None;
        }
    }
}

/// The panel widget (row, entry) under window point `p` that takes
/// dropped assets.
fn drop_target(ui: &MainWindow, s: &State, p: Point) -> Option<DropSpot> {
    if !ui.global::<LayoutState>().get_tool_panel_open() {
        return None;
    }
    let (row, rect) = s
        .hosted
        .drop_areas
        .borrow()
        .iter()
        .copied()
        .find(|(_, r)| r.contains(p))?;
    let panel = shown_panel(ui, s)?.panel;
    drop_spot(panel.widgets.get(row)?, row, rect, p)
}

/// An asset from the browser is dragged at window point `p`: marks the
/// panel widget it would land on.
pub fn drag_over(ui: &MainWindow, s: &mut State, asset: &ContentHash, p: Point) {
    let over = drop_target(ui, s, p);
    let started = s.hosted.dragging.is_none();
    let before = s.hosted.dragging.as_ref().and_then(|(_, o)| *o);
    s.hosted.dragging = Some((asset.clone(), over));
    if started {
        // Every widget that takes the asset shows it while it is dragged.
        redraw_rows(s);
    } else if before != over {
        let mut shown = s.hosted.shown.borrow_mut();
        for row in [before, over].into_iter().flatten().map(|(r, _)| r) {
            if let Some(w) = shown.1.get_mut(row) {
                *w = None;
            }
        }
    }
}

/// Pushes every panel row again on the next refresh.
fn redraw_rows(s: &State) {
    s.hosted.shown.borrow_mut().1.fill(None);
}

/// The dragged asset was let go: a panel widget under it gets it.
/// Returns whether one did.
pub fn dropped(ui: &MainWindow, s: &mut State) -> bool {
    let Some((asset, over)) = s.hosted.dragging.take() else {
        return false;
    };
    // The drop targets go back to normal.
    redraw_rows(s);
    let Some((row, index)) = over else {
        return false;
    };
    let panel = shown_panel(ui, s).map(|p| p.panel).unwrap_or_default();
    let Some(id) = panel
        .widgets
        .get(row)
        .and_then(widget_id)
        .map(str::to_string)
    else {
        return false;
    };
    panel_event(ui, s, PanelEvent::Drop { id, index, asset });
    true
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    connect_tools(ui, state);
    connect_input(ui, state);
    connect_panel(ui, state);
}

/// Tools in a row of the tools dock.
const TOOLS_PER_ROW: usize = 4;

/// The tools by group (in order), each group in rows, for the tools dock.
fn tool_groups(tools: &[ToolInfo], entries: &[ToolEntry]) -> Vec<ToolGroup> {
    let mut groups: Vec<(String, Vec<ToolEntry>)> = Vec::new();
    for (tool, entry) in tools.iter().zip(entries) {
        match groups.last_mut() {
            Some((g, list)) if *g == tool.group => list.push(entry.clone()),
            _ => groups.push((tool.group.clone(), vec![entry.clone()])),
        }
    }
    groups
        .into_iter()
        .map(|(group, list)| ToolGroup {
            name: group_title(&group).into(),
            rows: ModelRc::new(VecModel::from(
                list.chunks(TOOLS_PER_ROW)
                    .map(|row| ToolRow {
                        tools: ModelRc::new(VecModel::from(row.to_vec())),
                    })
                    .collect::<Vec<_>>(),
            )),
        })
        .collect()
}

/// A group's title in the tools dock.
fn group_title(group: &str) -> String {
    match group {
        "notes" => "LIGHT AND NOTES".into(),
        "" => "MORE".into(),
        other => other.to_uppercase(),
    }
}

/// Fills the tools column and dock; again when mods add or take tools.
pub fn list_tools(ui: &MainWindow, s: &State) {
    let tool_state = ui.global::<ToolState>();
    let tools = s.session.tools();
    let buttons: Vec<ToolEntry> = tools
        .iter()
        .enumerate()
        .map(|(i, t)| ToolEntry {
            id: t.id.as_str().into(),
            name: t.name.as_str().into(),
            key: t
                .shortcut
                .map(|key| key.to_uppercase().to_string())
                .unwrap_or_default()
                .into(),
            icon: t.icon.as_str().into(),
            letter: t
                .name
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default()
                .into(),
            // A gap before the first tool of each group.
            gap: i > 0 && tools[i - 1].group != t.group,
        })
        .collect();
    tool_state.set_groups(ModelRc::new(VecModel::from(tool_groups(&tools, &buttons))));
    tool_state.set_buttons(ModelRc::new(VecModel::from(buttons)));
}

/// The tools column, the tools dock and the tools' shortcuts.
fn connect_tools(ui: &MainWindow, state: &Shared) {
    let tool_state = ui.global::<ToolState>();
    list_tools(ui, &state.borrow());
    let shortcut = {
        let (weak, state) = (ui.as_weak(), state.clone());
        move |text: SharedString| {
            let (Some(ui), Some(c)) = (weak.upgrade(), text.chars().next()) else {
                return false;
            };
            let mut s = state.borrow_mut();
            let used = send(&ui, &mut s, Intent::ToolShortcut(c)) == Handled::Yes;
            crate::refresh(&ui, &s);
            used
        }
    };
    tool_state.on_shortcut(shortcut);
}

/// Starts in the Select tool.
pub fn start(ui: &MainWindow, s: &mut State) {
    send(ui, s, Intent::SelectTool(SELECT_TOOL.into()));
}

/// Drops, keys and the wheel over the map, for the active tool.
fn connect_input(ui: &MainWindow, state: &Shared) {
    let area = {
        let areas = state.borrow().hosted.drop_areas.clone();
        move |row: i32, x: f32, y: f32, w: f32, h: f32| {
            let Ok(row) = usize::try_from(row) else {
                return;
            };
            let rect = Rect::spanning(
                Point::new(f64::from(x), f64::from(y)),
                Point::new(f64::from(x + w), f64::from(y + h)),
            );
            let mut areas = areas.borrow_mut();
            areas.retain(|(r, _)| *r != row);
            areas.push((row, rect));
        }
    };
    ui.global::<ToolState>().on_drop_area(area);
    let key = {
        let (weak, state) = (ui.as_weak(), state.clone());
        move |text: SharedString| {
            let (Some(ui), Some(c)) = (weak.upgrade(), text.chars().next()) else {
                return false;
            };
            let mut s = state.borrow_mut();
            let used = self::key(&ui, &mut s, ToolKey::Char(c));
            crate::refresh(&ui, &s);
            used
        }
    };
    ui.global::<ToolState>().on_key(key);
    let wheel = {
        let (weak, state) = (ui.as_weak(), state.clone());
        move |delta: f32, shift: bool, alt: bool| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            let mut s = state.borrow_mut();
            let modifiers = Modifiers {
                shift,
                ctrl: false,
                alt,
            };
            let delta = f64::from(delta);
            let used = send(&ui, &mut s, Intent::ToolWheel { delta, modifiers });
            crate::refresh(&ui, &s);
            used == Handled::Yes
        }
    };
    ui.global::<ToolState>().on_wheel(wheel);
}

/// The tool panel's widgets: lists, menus, sliders, buttons, text fields.
fn connect_panel(ui: &MainWindow, state: &Shared) {
    let tool_state = ui.global::<ToolState>();
    let remove = with_state(ui, state, |ui, s, (id, index): (SharedString, i32)| {
        let index = usize::try_from(index).unwrap_or(0);
        panel_event(
            ui,
            s,
            PanelEvent::Remove {
                id: id.into(),
                index,
            },
        );
    });
    tool_state.on_remove(move |id, index| remove((id, index)));
    let model = state.borrow().hosted.model.clone();
    tool_state.set_widgets(ModelRc::from(model.clone()));
    // The tools dock shows the settings for new things, the inspector the
    // "Selected …" part (rows keep their order, so the inspector's rows
    // start at the dock's count).
    tool_state.set_widgets_new(ModelRc::new(FilterModel::new(
        model.clone(),
        |w: &PanelWidget| !w.inspector && !w.footer,
    )));
    tool_state.set_widgets_footer(ModelRc::new(FilterModel::new(
        model.clone(),
        |w: &PanelWidget| w.footer,
    )));
    tool_state.set_widgets_selected(ModelRc::new(FilterModel::new(model, |w: &PanelWidget| {
        w.inspector
    })));
    let menu = with_state(ui, state, |ui, s, (id, index): (SharedString, i32)| {
        let index = usize::try_from(index).unwrap_or(0);
        panel_event(
            ui,
            s,
            PanelEvent::Menu {
                id: id.into(),
                index,
            },
        );
    });
    tool_state.on_menu(move |id, index| menu((id, index)));
    let slider = with_state(ui, state, |ui, s, (id, value): (SharedString, f32)| {
        let value = f64::from(value);
        panel_event(
            ui,
            s,
            PanelEvent::Slider {
                id: id.into(),
                value,
            },
        );
    });
    tool_state.on_slider(move |id, value| slider((id, value)));
    tool_state.on_slider_done(with_state(ui, state, |ui, s, id: SharedString| {
        panel_event(ui, s, PanelEvent::SliderDone { id: id.into() });
    }));
    tool_state.on_button(with_state(ui, state, |ui, s, id: SharedString| {
        panel_event(ui, s, PanelEvent::Button { id: id.into() });
    }));
    let text = with_state(
        ui,
        state,
        |ui, s, (id, text): (SharedString, SharedString)| {
            panel_event(
                ui,
                s,
                PanelEvent::Text {
                    id: id.into(),
                    text: text.into(),
                },
            );
        },
    );
    tool_state.on_text(move |id, t| text((id, t)));
    let done = with_state(
        ui,
        state,
        |ui, s, (id, text): (SharedString, SharedString)| {
            panel_event(
                ui,
                s,
                PanelEvent::TextDone {
                    id: id.into(),
                    text: text.into(),
                },
            );
        },
    );
    tool_state.on_text_done(move |id, t| done((id, t)));
    let typed = with_state(
        ui,
        state,
        |ui, s, (id, text): (SharedString, SharedString)| {
            let id = id.to_string();
            let typed = Intent::PanelNumber {
                id: id.clone(),
                text: text.into(),
            };
            send(ui, s, typed);
            // The tool's value, or what it made of the number.
            show_again(s, &id);
        },
    );
    tool_state.on_number(move |id, t| typed((id, t)));
    let pick = with_state(ui, state, |ui, s, (id, index): (SharedString, i32)| {
        let index = usize::try_from(index).unwrap_or(0);
        panel_event(
            ui,
            s,
            PanelEvent::ListPick {
                id: id.into(),
                index,
            },
        );
    });
    tool_state.on_list_pick(move |id, index| pick((id, index)));
}
