//! Themes (ADR-0063, ADR-0112): token files in the `tokens.json` format
//! with a `base` and only the tokens they override. Moss Dark is
//! `tokens.json` itself; light themes start from Parchment Light. Built-in
//! ones are in the crate, the user's own in a folder. This reads and checks
//! them for every UI; each sets its own toolkit's colours from them.

use std::{collections::BTreeMap, fs, path::Path};

use serde_json::Value;

/// The default theme's id.
pub const DEFAULT: &str = "moss-dark";
/// The light base's id (what `system` picks on a light system).
const LIGHT: &str = "parchment-light";
/// The setting that follows the system's dark or light mode.
pub const SYSTEM: &str = "system";
/// How "follow the system" is called in menus.
pub const SYSTEM_NAME: &str = "Follow the system";

/// A token's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    /// Red, 0 to 255.
    pub red: u8,
    /// Green, 0 to 255.
    pub green: u8,
    /// Blue, 0 to 255.
    pub blue: u8,
    /// 255 is opaque.
    pub alpha: u8,
}

impl Color {
    /// An opaque colour.
    pub const fn rgb(red: u8, green: u8, blue: u8) -> Self {
        Self::rgba(red, green, blue, 255)
    }

    /// A colour with its opacity.
    pub const fn rgba(red: u8, green: u8, blue: u8, alpha: u8) -> Self {
        Self {
            red,
            green,
            blue,
            alpha,
        }
    }

    /// Reads `#rgb`, `#rrggbb` or `#rrggbbaa`.
    pub fn parse(hex: &str) -> Option<Self> {
        let h = hex.strip_prefix('#')?;
        let n = |i: usize, len: usize| u8::from_str_radix(h.get(i..i + len)?, 16).ok();
        match h.len() {
            3 => Some(Self::rgb(n(0, 1)? * 17, n(1, 1)? * 17, n(2, 1)? * 17)),
            6 => Some(Self::rgb(n(0, 2)?, n(2, 2)?, n(4, 2)?)),
            8 => Some(Self::rgba(n(0, 2)?, n(2, 2)?, n(4, 2)?, n(6, 2)?)),
            _ => None,
        }
    }
}

/// The token families a theme may set.
const FAMILIES: [&str; 5] = ["color", "spacing", "radius", "size", "style"];

/// A theme with every token resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    /// Its file's name without `.json`; the setting names it.
    pub id: String,
    /// What it is called in menus.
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

impl Theme {
    /// The colour of the token `name`.
    pub fn color(&self, name: &str) -> Option<Color> {
        Color::parse(self.tokens.get(name)?)
    }

    /// The length of the token `name`, in logical pixels.
    pub fn length(&self, name: &str) -> Option<f32> {
        length(self.tokens.get(name)?)
    }
}

/// `12px` or `12`.
pub fn length(value: &str) -> Option<f32> {
    value
        .strip_suffix("px")
        .unwrap_or(value)
        .trim()
        .parse()
        .ok()
}

/// The themes to choose from: Moss Dark, the built-in ones, then the
/// user's (by file name), and what was wrong with files that were skipped.
pub fn load(user_dir: Option<&Path>) -> (Vec<Theme>, Vec<String>) {
    let mut problems = Vec::new();
    let (_, _, base) = read(crate::TOKENS).expect("sloth-ui's tokens.json is valid");
    let mut files: Vec<(String, String)> = crate::THEMES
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
                match fs::read_to_string(&p) {
                    Ok(json) => Some((id, json)),
                    Err(e) => {
                        problems.push(format!("Theme {id} can't be read: {e}"));
                        None
                    }
                }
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
                let unknown: Vec<&str> = own
                    .keys()
                    .filter(|k| !base.contains_key(*k))
                    .map(String::as_str)
                    .collect();
                if !unknown.is_empty() {
                    problems.push(format!("Theme {id}: unknown tokens {}", unknown.join(", ")));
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
            Err(e) => problems.push(format!("Theme {id} can't be read: {e}")),
        }
    }
    (themes, problems)
}

/// Whether `token` colours the map's overlays (`canvas-…`), which no theme
/// changes.
fn is_canvas(token: &str) -> bool {
    token.starts_with("canvas-")
}

/// The theme for the setting `choice` (`system`: by the system's mode).
pub fn pick<'a>(themes: &'a [Theme], choice: &str, system_dark: bool) -> &'a Theme {
    let id = match choice {
        SYSTEM if system_dark => DEFAULT,
        SYSTEM => LIGHT,
        id => id,
    };
    themes.iter().find(|t| t.id == id).unwrap_or(&themes[0])
}

/// Compact's density factor (`density-compact` in `tokens.json`).
pub fn compact_factor() -> f32 {
    let v: Value = serde_json::from_str(crate::TOKENS).unwrap_or_default();
    v["scale"]["tokens"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|t| t["name"] == "density-compact")
        .and_then(|t| t["value"].as_str()?.parse().ok())
        .unwrap_or(0.8)
}

/// Relative luminance (WCAG 2) of `c` laid over `under`.
fn luminance(c: Color, under: Color) -> f64 {
    let a = f64::from(c.alpha) / 255.0;
    let mix = |x: u8, y: u8| (f64::from(x) * a + f64::from(y) * (1.0 - a)) / 255.0;
    let lin = |v: f64| {
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(mix(c.red, under.red))
        + 0.7152 * lin(mix(c.green, under.green))
        + 0.0722 * lin(mix(c.blue, under.blue))
}

/// The contrast ratio of `fg` on `bg` (1 to 21).
fn contrast(fg: Color, bg: Color) -> f64 {
    let (a, b) = (luminance(fg, bg), luminance(bg, bg));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// What fails ADR-0063's contrast rules: text 4.5:1 and control borders,
/// accents and icons 3:1 on the surfaces they are used on.
pub fn contrast_problems(theme: &Theme) -> Vec<String> {
    let get = |n: &str| theme.color(n);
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
        let get = |n: &str| t.color(n).unwrap();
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
        let (_, _, own) = read(crate::THEMES[0].1).unwrap();
        for (name, value) in &themes[0].tokens {
            if Color::parse(value).is_some() && !is_canvas(name) {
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
    fn hex_colours_and_lengths_parse() {
        assert_eq!(Color::parse("#fff"), Some(Color::rgb(255, 255, 255)));
        assert_eq!(
            Color::parse("#8fca7a24"),
            Some(Color::rgba(0x8f, 0xca, 0x7a, 0x24))
        );
        assert_eq!(Color::parse("red"), None);
        assert_eq!(length("12px"), Some(12.0));
        assert!((compact_factor() - 0.8).abs() < 1e-6, "from tokens.json");
    }

    #[test]
    fn a_folder_s_themes_are_added_and_their_problems_told() {
        let dir = std::env::temp_dir().join(format!("sloth-ui-themes-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mine = r##"{"name": "Mine", "base": "light", "color": {"tokens": [
            {"name": "moss", "value": "#204010"}, {"name": "gone", "value": "#000"}]}}"##;
        fs::write(dir.join("mine.json"), mine).unwrap();
        fs::write(dir.join("broken.json"), "{").unwrap();
        let (themes, problems) = load(Some(&dir));
        fs::remove_dir_all(&dir).unwrap();
        let theme = pick(&themes, "mine", true);
        assert!(theme.light);
        assert_eq!(theme.color("moss"), Some(Color::rgb(0x20, 0x40, 0x10)));
        let light = pick(&themes, "parchment-light", true);
        assert_eq!(theme.color("ink"), light.color("ink"), "from its base");
        assert_eq!(problems.len(), 2, "{problems:?}");
    }
}
