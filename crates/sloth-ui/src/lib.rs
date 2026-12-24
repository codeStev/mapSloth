//! `sloth-ui`: the TTRPG suite's Slint components and design tokens
//! (ADR-0060), with its fonts bundled (ADR-0061).
//!
//! The components are `.slint` files in `ui/`; the build script copies them
//! with the fonts to `OUT_DIR`, generates `tokens.slint` from `tokens.json`
//! (the single source of the Sloth Suite tokens) and hands the folder to
//! dependents' build scripts as `DEP_SLOTH_UI_UI`. A dependent passes it to
//! `slint_build` as library path `sloth-ui` and imports
//! `@sloth-ui/components.slint`. Without the `components` feature only the
//! tokens and [`themes`] are left, for UIs in other toolkits (ADR-0112).
//! Nothing here depends on MapSloth
//! (`suite-ui.adl`), so the crate can move to its own repository unchanged.

#[cfg(test)]
mod generate;
pub mod themes;

/// The Sloth Suite tokens (`tokens.json`): the values of the default
/// theme, Moss Dark, and the names every theme may set.
pub const TOKENS: &str = include_str!("../tokens.json");

/// The built-in themes (ADR-0063): their ids and files, in the
/// `tokens.json` format with `name`, `base` (`dark` or `light`) and only
/// the tokens they override. Moss Dark is `tokens.json` itself.
pub const THEMES: &[(&str, &str)] = &[
    (
        "parchment-light",
        include_str!("../themes/parchment-light.json"),
    ),
    ("islands-dark", include_str!("../themes/islands-dark.json")),
    (
        "high-contrast",
        include_str!("../themes/high-contrast.json"),
    ),
];

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs, path::Path};

    use super::generate::{ident, tokens_slint};

    fn root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
    }

    fn tokens_json() -> String {
        fs::read_to_string(root().join("tokens.json")).unwrap()
    }

    /// Every `ui/*.slint` source with its file name.
    fn ui_sources() -> Vec<(String, String)> {
        fs::read_dir(root().join("ui"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "slint"))
            .map(|p| {
                (
                    p.file_name().unwrap().to_string_lossy().into_owned(),
                    fs::read_to_string(&p).unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn every_colour_length_and_family_becomes_a_property() {
        let json = tokens_json();
        let slint = tokens_slint(&json).unwrap();
        let tokens: serde_json::Value = serde_json::from_str(&json).unwrap();
        for family in ["color", "spacing", "radius", "size", "scale"] {
            for t in tokens[family]["tokens"].as_array().unwrap() {
                let name = ident(t["name"].as_str().unwrap());
                assert!(
                    slint.contains(&format!(" {name}: ")),
                    "{family} token {name} missing"
                );
            }
        }
        for key in tokens["type"]["families"].as_object().unwrap().keys() {
            assert!(
                slint.contains(&format!("font-{key}: ")),
                "family {key} missing"
            );
        }
    }

    #[test]
    fn components_use_only_existing_tokens() {
        let slint = tokens_slint(&tokens_json()).unwrap();
        let mut defined: BTreeSet<&str> = slint
            .lines()
            .filter_map(|l| l.trim().strip_prefix("in-out property <")?.split_once("> "))
            .map(|(_, rest)| rest.split(':').next().unwrap())
            .collect();
        defined.extend(
            slint
                .lines()
                .filter_map(|l| l.trim().strip_prefix("public pure function "))
                .map(|rest| rest.split('(').next().unwrap()),
        );
        for (file, source) in ui_sources() {
            for (i, _) in source.match_indices("Tokens.") {
                let name: String = source[i + 7..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '-')
                    .collect();
                assert!(
                    defined.contains(name.as_str()),
                    "{file}: Tokens.{name} is not in tokens.json"
                );
            }
        }
    }

    #[test]
    fn themes_set_only_tokens_that_exist() {
        let base: serde_json::Value = serde_json::from_str(&tokens_json()).unwrap();
        let names = |v: &serde_json::Value, family: &str| -> BTreeSet<String> {
            v[family]["tokens"]
                .as_array()
                .map(|l| {
                    l.iter()
                        .map(|t| t["name"].as_str().unwrap().to_string())
                        .collect()
                })
                .unwrap_or_default()
        };
        for (id, json) in super::THEMES {
            let theme: serde_json::Value = serde_json::from_str(json).unwrap();
            assert!(theme["name"].is_string(), "{id}: no name");
            assert!(
                ["dark", "light"].contains(&theme["base"].as_str().unwrap_or_default()),
                "{id}: base is dark or light"
            );
            for family in ["color", "spacing", "radius", "size", "style"] {
                for name in names(&theme, family) {
                    assert!(
                        names(&base, family).contains(&name),
                        "{id}: {family} token {name} is not in tokens.json"
                    );
                }
            }
        }
    }

    #[test]
    fn every_bundled_font_is_imported_and_has_its_licence() {
        let imports: String = ui_sources().into_iter().map(|(_, s)| s).collect();
        for entry in fs::read_dir(root().join("ui/fonts")).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            if let Some(stem) = name.strip_suffix(".ttf") {
                assert!(
                    imports.contains(&format!("import \"fonts/{name}\";")),
                    "{name} is bundled but not imported"
                );
                let family = stem.split('-').next().unwrap();
                let licence = root().join(format!("ui/fonts/{family}-OFL.txt"));
                let text = fs::read_to_string(&licence)
                    .unwrap_or_else(|_| panic!("{name}: no {family}-OFL.txt"));
                assert!(
                    text.contains("SIL Open Font License, Version 1.1"),
                    "{family}-OFL.txt is not the OFL 1.1"
                );
            }
        }
    }
}
