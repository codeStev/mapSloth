//! The UI theme (ADR-0063, ADR-0112): the suite's themes from `sloth-ui`
//! with the colours Compose needs of each.

use std::path::Path;

use mapsloth_session::domain::color::Color;
use sloth_ui::themes::{self, DEFAULT, SYSTEM, SYSTEM_NAME, Theme};

/// A theme to choose.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ThemeRow {
    /// Its id (`system`: follow the system).
    pub id: String,
    /// What it is called.
    pub name: String,
    /// It is the chosen one.
    pub chosen: bool,
}

/// A theme's colours (`0xAARRGGBB`), named as its tokens.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ThemeColors {
    /// Built on the light base.
    pub light: bool,
    /// Behind everything.
    pub ground: u32,
    /// Bars and panels.
    pub panel: u32,
    /// Cards and fields on panels.
    pub raised: u32,
    /// Lines between things.
    pub line: u32,
    /// Borders of controls.
    pub edge: u32,
    /// Text.
    pub ink: u32,
    /// Less important text.
    pub ink_muted: u32,
    /// What is active; the main action.
    pub moss: u32,
    /// What is selected or needs a look.
    pub torch: u32,
    /// Drafts, guides, links.
    pub rune: u32,
    /// Errors and deleting.
    pub ember: u32,
    /// Text on moss, torch and ember.
    pub on_accent: u32,
}

/// The themes, the choice and the one shown.
pub(crate) struct Look {
    list: Vec<Theme>,
    choice: String,
    shown: Theme,
    /// What is wrong with the folder's files.
    problems: Vec<String>,
}

impl Look {
    /// The built-in themes and those in `folder`, the default chosen.
    pub(crate) fn new(folder: &Path) -> Self {
        let (list, problems) = themes::load(Some(folder));
        let shown = themes::pick(&list, DEFAULT, true).clone();
        Self {
            list,
            choice: DEFAULT.into(),
            shown,
            problems,
        }
    }

    /// What is wrong with the user's own theme files.
    pub(crate) fn problems(&self) -> &[String] {
        &self.problems
    }

    /// The setting: a theme id or `system`.
    pub(crate) fn choice(&self) -> &str {
        &self.choice
    }

    /// Chooses `id`; an unknown one is the default theme.
    pub(crate) fn choose(&mut self, id: &str) {
        let known = id == SYSTEM || self.list.iter().any(|t| t.id == id);
        self.choice = if known { id } else { DEFAULT }.into();
    }

    /// Where the chosen theme has too little contrast, if anywhere.
    pub(crate) fn hard_to_read(&self) -> Option<String> {
        let theme = self.list.iter().find(|t| t.id == self.choice)?;
        let problems = themes::contrast_problems(theme);
        (!problems.is_empty()).then(|| {
            format!(
                "Theme {} is hard to read in places: {}",
                theme.name,
                problems.join(", ")
            )
        })
    }

    pub(crate) fn rows(&self) -> Vec<ThemeRow> {
        let row = |id: &str, name: &str| ThemeRow {
            id: id.into(),
            name: name.into(),
            chosen: id == self.choice,
        };
        std::iter::once(row(SYSTEM, SYSTEM_NAME))
            .chain(self.list.iter().map(|t| row(&t.id, &t.name)))
            .collect()
    }

    /// The chosen theme's colours, shown from now on.
    pub(crate) fn show(&mut self, system_dark: bool) -> ThemeColors {
        self.shown = themes::pick(&self.list, &self.choice, system_dark).clone();
        let get = |name: &str| {
            self.shown
                .color(name)
                .map_or(0, |c| u32::from_be_bytes([c.alpha, c.red, c.green, c.blue]))
        };
        ThemeColors {
            light: self.shown.light,
            ground: get("ground"),
            panel: get("panel"),
            raised: get("raised"),
            line: get("line"),
            edge: get("edge"),
            ink: get("ink"),
            ink_muted: get("ink-muted"),
            moss: get("moss"),
            torch: get("torch"),
            rune: get("rune"),
            ember: get("ember"),
            on_accent: get("on-accent"),
        }
    }

    /// The colour around the map: the theme's ground, as on the desktop.
    pub(crate) fn backdrop(&self) -> Color {
        self.shown
            .color("ground")
            .map_or(Color::rgb(0, 0, 0), |c| Color::rgb(c.red, c.green, c.blue))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chosen_theme_colours_the_app_and_around_the_map() {
        let mut look = Look::new(Path::new("nowhere"));
        assert!(look.problems().is_empty(), "{:?}", look.problems());
        look.choose("gone");
        assert_eq!(look.choice(), DEFAULT, "unknown themes fall back");
        let dark = look.show(true);
        assert_eq!((dark.light, dark.ground), (false, 0xff10_1214));
        look.choose(SYSTEM);
        assert!(look.rows()[0].chosen);
        assert_eq!(look.show(true), dark);
        let light = look.show(false);
        assert_eq!((light.light, light.ground), (true, 0xffdc_caa4));
        assert_eq!(look.backdrop(), Color::rgb(0xdc, 0xca, 0xa4));
    }
}
