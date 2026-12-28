//! Themes on the desktop (ADR-0063): the files come from
//! `sloth_ui::themes`, the user's own from `<config dir>/themes/*.json`.
//! Picking one sets the window's `Tokens`; Slint redraws with them.

use std::path::Path;

use mapsloth_session::WindowChoice;
use slint::{Color, ComponentHandle, SharedString};
use sloth_ui::themes::{
    Color as TokenColor, DEFAULT, SYSTEM, SYSTEM_NAME, Theme, compact_factor, contrast_problems,
    length, load, pick,
};

use crate::{
    MainWindow, Shared, State, action,
    generated::{Tokens, ViewState},
    with_state,
};

/// The `density` setting's values.
pub const COMPACT: &str = "compact";
const COMFORTABLE: &str = "comfortable";
/// What the palette's commands for them start with.
const THEME_COMMAND: &str = "theme:";
const DENSITY_COMMAND: &str = "density:";

/// The themes to choose from and the choice (a theme id or `system`).
#[derive(Default)]
pub struct Themes {
    list: Vec<Theme>,
    choice: String,
    compact: bool,
}

impl Themes {
    /// The setting: a theme id or `system`.
    pub fn choice(&self) -> &str {
        &self.choice
    }

    /// The density setting.
    pub fn density(&self) -> &str {
        if self.compact { COMPACT } else { COMFORTABLE }
    }
}

/// The themes and densities, for the command palette.
pub fn choices(themes: &Themes) -> Vec<WindowChoice> {
    let system = (SYSTEM, SYSTEM_NAME);
    let list = themes.list.iter().map(|t| (t.id.as_str(), t.name.as_str()));
    let theme = std::iter::once(system)
        .chain(list)
        .map(|(id, name)| WindowChoice {
            id: format!("{THEME_COMMAND}{id}"),
            label: format!("Theme: {name}"),
            current: themes.choice == id,
        });
    let density = [(COMFORTABLE, "Comfortable"), (COMPACT, "Compact")]
        .into_iter()
        .map(|(id, name)| WindowChoice {
            id: format!("{DENSITY_COMMAND}{id}"),
            label: format!("Density: {name}"),
            current: themes.density() == id,
        });
    theme.chain(density).collect()
}

/// Runs command `name` if it is one of [`choices`]; whether it was.
pub fn run(ui: &MainWindow, s: &mut State, name: &str) -> bool {
    if let Some(id) = name.strip_prefix(THEME_COMMAND) {
        choose(ui, s, id);
    } else if let Some(density) = name.strip_prefix(DENSITY_COMMAND) {
        set_density(ui, s, density == COMPACT);
    } else {
        return false;
    }
    true
}

/// Switches between Comfortable and Compact and draws with it.
pub fn set_density(ui: &MainWindow, s: &mut State, compact: bool) {
    s.themes.compact = compact;
    ui.global::<ViewState>().set_compact(compact);
    let choice = s.themes.choice.clone();
    choose(ui, s, &choice);
}

/// Loads the themes (the user's from `user_dir`) and lists them in the
/// View menu; problems with the user's files go to the status bar.
pub fn start(ui: &MainWindow, s: &mut State, user_dir: Option<&Path>) {
    let (list, problems) = load(user_dir);
    let mut names: Vec<SharedString> = vec![SYSTEM_NAME.into()];
    names.extend(list.iter().map(|t| SharedString::from(t.name.as_str())));
    ui.global::<ViewState>()
        .set_theme_names(slint::ModelRc::new(slint::VecModel::from(names)));
    s.themes.list = list;
    if !problems.is_empty() {
        s.status = problems.join("; ");
    }
    choose(ui, s, DEFAULT);
}

/// Picks the theme for `choice` (an id or `system`) and shows it.
pub fn choose(ui: &MainWindow, s: &mut State, choice: &str) {
    let themes = &mut s.themes;
    if themes.list.is_empty() {
        return;
    }
    let known = choice == SYSTEM || themes.list.iter().any(|t| t.id == choice);
    themes.choice = if known { choice } else { DEFAULT }.to_string();
    let theme = pick(&themes.list, &themes.choice, ui.get_system_dark());
    let density = if themes.compact {
        compact_factor()
    } else {
        1.0
    };
    apply(ui, theme, density);
    let index = if themes.choice == SYSTEM {
        0
    } else {
        themes
            .list
            .iter()
            .position(|t| t.id == theme.id)
            .map_or(0, |i| i + 1)
    };
    ui.global::<ViewState>()
        .set_theme_index(i32::try_from(index).unwrap_or(0));
    let problems = contrast_problems(theme);
    if !problems.is_empty() {
        s.status = format!(
            "Theme {} is hard to read in places: {}",
            theme.name,
            problems.join(", ")
        );
    }
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    // Index 0 is "Follow the system", then the themes in order.
    ui.global::<ViewState>()
        .on_theme_picked(with_state(ui, state, |ui, s, index: i32| {
            let choice = match usize::try_from(index) {
                Ok(0) | Err(_) => SYSTEM.to_string(),
                Ok(i) => s
                    .themes
                    .list
                    .get(i - 1)
                    .map_or(DEFAULT.to_string(), |t| t.id.clone()),
            };
            choose(ui, s, &choice);
        }));
    ui.global::<ViewState>()
        .on_density_picked(with_state(ui, state, |ui, s, compact: bool| {
            set_density(ui, s, compact);
        }));
    ui.on_system_scheme_changed(action(ui, state, |ui, s| {
        if s.themes.choice == SYSTEM {
            choose(ui, s, SYSTEM);
        }
    }));
}

/// The colour a token's value is.
fn color(value: &str) -> Option<Color> {
    let c = TokenColor::parse(value)?;
    Some(Color::from_argb_u8(c.alpha, c.red, c.green, c.blue))
}

/// How a token is set on the window.
enum Setter {
    Color(fn(&Tokens<'_>, Color)),
    Length(fn(&Tokens<'_>, f32)),
    Text(fn(&Tokens<'_>, SharedString)),
}

/// The setter of the token `name`.
fn setter(name: &str) -> Option<Setter> {
    use Setter::{Color as C, Length as L, Text as T};
    Some(match name {
        "ground" => C(|t, v| t.set_ground(v)),
        "panel" => C(|t, v| t.set_panel(v)),
        "raised" => C(|t, v| t.set_raised(v)),
        "line" => C(|t, v| t.set_line(v)),
        "edge" => C(|t, v| t.set_edge(v)),
        "ink" => C(|t, v| t.set_ink(v)),
        "ink-muted" => C(|t, v| t.set_ink_muted(v)),
        "moss" => C(|t, v| t.set_moss(v)),
        "moss-wash" => C(|t, v| t.set_moss_wash(v)),
        "torch" => C(|t, v| t.set_torch(v)),
        "rune" => C(|t, v| t.set_rune(v)),
        "ember" => C(|t, v| t.set_ember(v)),
        "on-accent" => C(|t, v| t.set_on_accent(v)),
        "shadow" => C(|t, v| t.set_shadow(v)),
        "canvas-select" => C(|t, v| t.set_canvas_select(v)),
        "canvas-draft" => C(|t, v| t.set_canvas_draft(v)),
        "canvas-draft-dot" => C(|t, v| t.set_canvas_draft_dot(v)),
        "canvas-warning" => C(|t, v| t.set_canvas_warning(v)),
        "canvas-notice" => C(|t, v| t.set_canvas_notice(v)),
        "canvas-notice-soft" => C(|t, v| t.set_canvas_notice_soft(v)),
        "canvas-notice-line" => C(|t, v| t.set_canvas_notice_line(v)),
        "canvas-brush" => C(|t, v| t.set_canvas_brush(v)),
        "canvas-brush-edge" => C(|t, v| t.set_canvas_brush_edge(v)),
        "canvas-portal" => C(|t, v| t.set_canvas_portal(v)),
        "canvas-label" => C(|t, v| t.set_canvas_label(v)),
        "canvas-link-label" => C(|t, v| t.set_canvas_link_label(v)),
        "canvas-card" => C(|t, v| t.set_canvas_card(v)),
        "canvas-ink" => C(|t, v| t.set_canvas_ink(v)),
        "canvas-on-select" => C(|t, v| t.set_canvas_on_select(v)),
        "canvas-casing" => C(|t, v| t.set_canvas_casing(v)),
        "space-1" => L(|t, v| t.set_space_1(v)),
        "space-2" => L(|t, v| t.set_space_2(v)),
        "space-3" => L(|t, v| t.set_space_3(v)),
        "space-4" => L(|t, v| t.set_space_4(v)),
        "space-6" => L(|t, v| t.set_space_6(v)),
        "radius-sm" => L(|t, v| t.set_radius_sm(v)),
        "radius-md" => L(|t, v| t.set_radius_md(v)),
        "radius-lg" => L(|t, v| t.set_radius_lg(v)),
        "control-h" => L(|t, v| t.set_control_h(v)),
        "tool-size" => L(|t, v| t.set_tool_size(v)),
        "panel-w" => L(|t, v| t.set_panel_w(v)),
        "panel-style" => T(|t, v| t.set_panel_style(v)),
        _ => return None,
    })
}

/// Whether a length token follows the density: gaps and control sizes,
/// not radii or panel widths.
fn dense(name: &str) -> bool {
    name.starts_with("space-") || matches!(name, "control-h" | "tool-size")
}

/// Sets `theme`'s tokens on the window, at `density` (1 is Comfortable).
pub fn apply(ui: &MainWindow, theme: &Theme, density: f32) {
    let tokens = ui.global::<Tokens>();
    tokens.set_density(density);
    for (name, value) in &theme.tokens {
        match setter(name) {
            Some(Setter::Color(set)) => {
                if let Some(c) = color(value) {
                    set(&tokens, c);
                }
            }
            Some(Setter::Length(set)) => {
                if let Some(l) = length(value) {
                    set(
                        &tokens,
                        if dense(name) {
                            (l * density).round()
                        } else {
                            l
                        },
                    );
                }
            }
            Some(Setter::Text(set)) => set(&tokens, value.into()),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_token_can_be_set() {
        let (themes, problems) = load(None);
        assert!(problems.is_empty(), "{problems:?}");
        for name in themes[0].tokens.keys() {
            assert!(setter(name).is_some(), "no setter for {name}");
        }
    }

    #[test]
    fn density_scales_gaps_and_controls_only() {
        assert!(dense("space-3") && dense("control-h") && dense("tool-size"));
        assert!(!dense("radius-md") && !dense("panel-w"));
    }
}
