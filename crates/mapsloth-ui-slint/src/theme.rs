//! Themes (ADR-0063): token files in the `tokens.json` format with a `base`
//! and only the tokens they override. Moss Dark is `tokens.json` itself;
//! light themes start from Parchment Light. Built-in ones come from
//! `sloth-ui`, the user's own from `<config dir>/themes/*.json`. Picking
//! one sets the window's `Tokens`; Slint redraws with them.

use std::{collections::BTreeMap, fs, path::Path};

use serde_json::Value;
use slint::{Color, ComponentHandle, SharedString};

use crate::{MainWindow, Shared, State, action, generated::Tokens, with_state};

/// The default theme's id.
pub const DEFAULT: &str = "moss-dark";
/// The light base's id (what `system` picks on a light desktop).
const LIGHT: &str = "parchment-light";
/// The setting that follows the desktop's dark or light mode.
pub const SYSTEM: &str = "system";
/// The `density` setting's values.
pub const COMPACT: &str = "compact";
const COMFORTABLE: &str = "comfortable";
/// The token families a theme may set.
const FAMILIES: [&str; 5] = ["color", "spacing", "radius", "size", "style"];

/// A theme with every token resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub id: String,
    pub name: String,
    /// Built on the light base.
    pub light: bool,
    /// Token name → value as written (`#rrggbb[aa]`, `12px`, `islands`).
    pub tokens: BTreeMap<String, String>,
}

/// A theme file's own tokens, its name and base.
fn read(json: &str) -> Result<(String, bool, BTreeMap<String, String>), String> {
    let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let first_theme = v["color"]["themes"][0]["id"].as_str().unwrap_or_default();
    let mut tokens = BTreeMap::new();
    for family in FAMILIES {
        for t in v[family]["tokens"].as_array().into_iter().flatten() {
            let Some(name) = t["name"].as_str() else {
                continue;
            };
            // tokens.json may give a value per theme: take the first's.
            let value = t["value"]
                .as_str()
                .or_else(|| t["value"][first_theme].as_str());
            if let Some(value) = value {
                tokens.insert(name.to_string(), value.to_string());
            }
        }
    }
    let name = v["name"].as_str().unwrap_or_default().to_string();
    let light = v["base"].as_str() == Some("light");
    Ok((name, light, tokens))
}

/// The themes to choose from: Moss Dark, the built-in ones, then the
/// user's (by file name), and what was wrong with files that were skipped.
pub fn load(user_dir: Option<&Path>) -> (Vec<Theme>, Vec<String>) {
    let mut problems = Vec::new();
    let (_, _, base) = read(sloth_ui::TOKENS).expect("sloth-ui's tokens.json is valid");
    let mut files: Vec<(String, String)> = sloth_ui::THEMES
        .iter()
        .map(|(id, json)| ((*id).to_string(), (*json).to_string()))
        .collect();
    if let Some(dir) = user_dir {
        let mut own: Vec<(String, String)> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .filter_map(|p| {
                let id = p.file_stem()?.to_string_lossy().into_owned();
                Some((id, fs::read_to_string(&p).ok()?))
            })
            .collect();
        own.sort();
        files.extend(own);
    }
    let mut themes = vec![Theme {
        id: DEFAULT.into(),
        name: "Moss Dark".into(),
        light: false,
        tokens: base.clone(),
    }];
    let mut light_base = base.clone();
    for (id, json) in files {
        if themes.iter().any(|t| t.id == id) || id == SYSTEM {
            problems.push(format!("Theme {id}: the name is taken"));
            continue;
        }
        match read(&json) {
            Ok((name, light, own)) => {
                let mut tokens = if light {
                    light_base.clone()
                } else {
                    base.clone()
                };
                let unknown: Vec<&String> = own.keys().filter(|k| !base.contains_key(*k)).collect();
                if !unknown.is_empty() {
                    problems.push(format!("Theme {id}: unknown tokens {unknown:?}"));
                }
                // The map doesn't follow the theme: its overlays' canvas
                // tokens stay as they are (ADR-0063).
                let canvas: Vec<&String> = own.keys().filter(|k| is_canvas(k)).collect();
                if !canvas.is_empty() {
                    problems.push(format!(
                        "Theme {id}: canvas tokens are the same in every theme, ignored: {canvas:?}"
                    ));
                }
                tokens.extend(
                    own.into_iter()
                        .filter(|(k, _)| base.contains_key(k) && !is_canvas(k)),
                );
                if id == LIGHT {
                    light_base = tokens.clone();
                }
                themes.push(Theme {
                    name: if name.is_empty() { id.clone() } else { name },
                    id,
                    light,
                    tokens,
                });
            }
            Err(e) => problems.push(format!("Theme {id}: {e}")),
        }
    }
    (themes, problems)
}

/// Whether `token` colours the map's overlays (`canvas-…`), which no theme
/// changes.
fn is_canvas(token: &str) -> bool {
    token.starts_with("canvas-")
}

/// The theme for the setting `choice` (`system`: by the desktop's mode).
pub fn pick<'a>(themes: &'a [Theme], choice: &str, system_dark: bool) -> &'a Theme {
    let id = match choice {
        SYSTEM if system_dark => DEFAULT,
        SYSTEM => LIGHT,
        id => id,
    };
    themes.iter().find(|t| t.id == id).unwrap_or(&themes[0])
}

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

/// Compact's density factor (`density-compact` in `tokens.json`).
fn compact_factor() -> f32 {
    let v: Value = serde_json::from_str(sloth_ui::TOKENS).unwrap_or_default();
    v["scale"]["tokens"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|t| t["name"] == "density-compact")
        .and_then(|t| t["value"].as_str()?.parse().ok())
        .unwrap_or(0.8)
}

/// Switches between Comfortable and Compact and draws with it.
pub fn set_density(ui: &MainWindow, s: &mut State, compact: bool) {
    s.themes.compact = compact;
    ui.set_compact(compact);
    let choice = s.themes.choice.clone();
    choose(ui, s, &choice);
}

/// Loads the themes (the user's from `user_dir`) and lists them in the
/// View menu; problems with the user's files go to the status bar.
pub fn start(ui: &MainWindow, s: &mut State, user_dir: Option<&Path>) {
    let (list, problems) = load(user_dir);
    let mut names: Vec<SharedString> = vec!["Follow the system".into()];
    names.extend(list.iter().map(|t| SharedString::from(t.name.as_str())));
    ui.set_theme_names(slint::ModelRc::new(slint::VecModel::from(names)));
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
    ui.set_theme_index(i32::try_from(index).unwrap_or(0));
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
    ui.on_theme_picked(with_state(ui, state, |ui, s, index: i32| {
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
    ui.on_density_picked(with_state(ui, state, |ui, s, compact: bool| {
        set_density(ui, s, compact);
    }));
    ui.on_system_scheme_changed(action(ui, state, |ui, s| {
        if s.themes.choice == SYSTEM {
            choose(ui, s, SYSTEM);
        }
    }));
}

/// `#rgb`, `#rrggbb` or `#rrggbbaa`.
fn color(hex: &str) -> Option<Color> {
    let h = hex.strip_prefix('#')?;
    let n = |i: usize, len: usize| u8::from_str_radix(h.get(i..i + len)?, 16).ok();
    match h.len() {
        3 => Some(Color::from_rgb_u8(
            n(0, 1)? * 17,
            n(1, 1)? * 17,
            n(2, 1)? * 17,
        )),
        6 => Some(Color::from_rgb_u8(n(0, 2)?, n(2, 2)?, n(4, 2)?)),
        8 => Some(Color::from_argb_u8(n(6, 2)?, n(0, 2)?, n(2, 2)?, n(4, 2)?)),
        _ => None,
    }
}

/// `12px` or `12`.
fn length(value: &str) -> Option<f32> {
    value
        .strip_suffix("px")
        .unwrap_or(value)
        .trim()
        .parse()
        .ok()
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

/// Relative luminance (WCAG 2) of `c` laid over `under`.
fn luminance(c: Color, under: Color) -> f64 {
    let a = f64::from(c.alpha()) / 255.0;
    let mix = |x: u8, y: u8| (f64::from(x) * a + f64::from(y) * (1.0 - a)) / 255.0;
    let lin = |v: f64| {
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(mix(c.red(), under.red()))
        + 0.7152 * lin(mix(c.green(), under.green()))
        + 0.0722 * lin(mix(c.blue(), under.blue()))
}

/// The contrast ratio of `fg` on `bg` (1 to 21).
fn contrast(fg: Color, bg: Color) -> f64 {
    let (a, b) = (luminance(fg, bg), luminance(bg, bg));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// What fails ADR-0063's contrast rules: text 4.5:1 and control borders,
/// accents and icons 3:1 on the surfaces they are used on.
pub fn contrast_problems(theme: &Theme) -> Vec<String> {
    let get = |n: &str| theme.tokens.get(n).and_then(|v| color(v));
    let rules: [(&str, &[&str], f64); 4] = [
        ("ink", &["ground", "panel", "raised"], 4.5),
        ("ink-muted", &["panel", "raised"], 4.5),
        ("edge", &["panel", "raised"], 3.0),
        ("on-accent", &["moss", "torch", "ember"], 4.5),
    ];
    let accents: [(&str, &[&str], f64); 4] = [
        ("moss", &["panel", "raised"], 3.0),
        ("torch", &["panel", "raised"], 3.0),
        ("rune", &["panel", "raised"], 3.0),
        ("ember", &["panel", "raised"], 3.0),
    ];
    let mut out = Vec::new();
    for (fg, bgs, min) in rules.into_iter().chain(accents) {
        for bg in bgs {
            let (Some(f), Some(b)) = (get(fg), get(bg)) else {
                out.push(format!("{fg} on {bg}: not a colour"));
                continue;
            };
            let ratio = contrast(f, b);
            if ratio < min {
                out.push(format!("{fg} on {bg}: {ratio:.1}:1, needs {min}:1"));
            }
        }
    }
    out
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
    fn canvas_tokens_are_the_same_in_every_theme() {
        let (themes, _) = load(None);
        let canvas = |t: &Theme| -> Vec<(String, String)> {
            t.tokens
                .iter()
                .filter(|(k, _)| is_canvas(k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        };
        assert!(!canvas(&themes[0]).is_empty());
        for t in &themes {
            assert_eq!(canvas(t), canvas(&themes[0]), "{}", t.id);
        }
    }

    #[test]
    fn built_in_themes_pass_the_contrast_test() {
        let (themes, _) = load(None);
        assert_eq!(
            themes.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            [
                "moss-dark",
                "parchment-light",
                "islands-dark",
                "high-contrast"
            ]
        );
        for t in &themes {
            assert_eq!(contrast_problems(t), Vec::<String>::new(), "{}", t.id);
        }
    }

    #[test]
    fn high_contrast_reaches_seven_to_one() {
        let (themes, _) = load(None);
        let t = pick(&themes, "high-contrast", true);
        let get = |n: &str| color(&t.tokens[n]).unwrap();
        for fg in ["ink", "ink-muted", "edge", "moss", "torch", "rune", "ember"] {
            for bg in ["ground", "panel", "raised"] {
                let ratio = contrast(get(fg), get(bg));
                assert!(ratio >= 7.0, "{fg} on {bg}: {ratio:.1}:1");
            }
        }
        for bg in ["moss", "torch", "ember"] {
            assert!(
                contrast(get("on-accent"), get(bg)) >= 7.0,
                "on-accent on {bg}"
            );
        }
    }

    #[test]
    fn themes_start_from_their_base() {
        let (themes, _) = load(None);
        let islands = pick(&themes, "islands-dark", true);
        assert_eq!(islands.tokens["ground"], "#0b0c0e");
        assert_eq!(
            islands.tokens["moss"], themes[0].tokens["moss"],
            "from Moss Dark"
        );
        assert_eq!(islands.tokens["panel-style"], "islands");
        let light = pick(&themes, "parchment-light", true);
        assert_eq!(light.tokens["panel-style"], "flush");
        // Parchment Light sets every colour but the map's: nothing dark is
        // left.
        let (_, _, own) = read(sloth_ui::THEMES[0].1).unwrap();
        for (name, value) in &themes[0].tokens {
            if color(value).is_some() && !is_canvas(name) {
                assert!(own.contains_key(name), "Parchment Light lacks {name}");
            }
        }
    }

    #[test]
    fn system_follows_the_desktop_and_unknown_ids_fall_back() {
        let (themes, _) = load(None);
        assert_eq!(pick(&themes, SYSTEM, true).id, "moss-dark");
        assert_eq!(pick(&themes, SYSTEM, false).id, "parchment-light");
        assert_eq!(pick(&themes, "gone", false).id, "moss-dark");
    }

    #[test]
    fn density_scales_gaps_and_controls_only() {
        assert!((compact_factor() - 0.8).abs() < 1e-6, "from tokens.json");
        assert!(dense("space-3") && dense("control-h") && dense("tool-size"));
        assert!(!dense("radius-md") && !dense("panel-w"));
    }

    #[test]
    fn hex_colours_and_lengths_parse() {
        assert_eq!(color("#fff"), Some(Color::from_rgb_u8(255, 255, 255)));
        assert_eq!(
            color("#8fca7a24"),
            Some(Color::from_argb_u8(0x24, 0x8f, 0xca, 0x7a))
        );
        assert_eq!(color("red"), None);
        assert_eq!(length("12px"), Some(12.0));
    }
}
