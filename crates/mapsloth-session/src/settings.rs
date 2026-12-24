//! The session's share of the user's settings (ADR-0098): what it keeps
//! itself — the tools' options, the palette colour, the assets picked
//! lately, the VTT connections, the print settings — restored and stored the same way by both
//! UIs. The UIs add their own (view switches, theme, layout).

use mapsloth_application::settings::Settings;
use mapsloth_domain::{color::Color, scene::ContentHash};

use crate::{PrintForm, Session};

/// Where the assets picked lately are kept in the settings' layout.
pub const RECENT_ASSETS: &str = "libraryRecentAssets";

impl Session {
    /// Takes over the session's share of `settings`.
    pub fn restore_settings(&mut self, settings: &Settings) {
        self.restore_tool_settings(&settings.tools);
        self.restore_color(Color::from_hex(&settings.color));
        if let Some(recent) = settings.layout.get(RECENT_ASSETS) {
            let recent = recent.split(' ').filter_map(ContentHash::parse).collect();
            self.restore_recent_assets(recent);
        }
        self.restore_vtt_settings(settings.links.clone());
        self.restore_print_form(PrintForm::restored(&settings.layout));
    }

    /// Writes the session's share into `settings` (the rest stays).
    pub fn store_settings(&self, settings: &mut Settings) {
        settings.tools = self.tool_settings();
        settings.color = self.color().map(Color::to_hex).unwrap_or_default();
        let recent: Vec<&str> = self
            .recent_assets()
            .iter()
            .map(ContentHash::as_str)
            .collect();
        settings
            .layout
            .insert(RECENT_ASSETS.to_string(), recent.join(" "));
        settings.links = self.vtt_settings();
        self.print_form().store(&mut settings.layout);
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_application::settings::Settings;
    use mapsloth_domain::color::Color;

    use crate::tests::Fixture;

    #[test]
    fn the_session_s_settings_come_back_as_they_were() {
        let mut f = Fixture::new();
        let red = Color::from_hex("#aa2211");
        f.session.restore_color(red);
        let mut stored = Settings::default();
        f.session.store_settings(&mut stored);
        assert_eq!(stored.color, "#aa2211");
        let mut g = Fixture::new();
        g.session.restore_settings(&stored);
        assert_eq!(g.session.color(), red);
    }
}
