//! cargo-pup rules, one file per ADL file (ADR-0017): `docs/architecture/<name>.adl`
//! ↔ `xtask/src/rules/<name with - replaced by _>.rs`.

mod external_libraries;
mod hexagonal;
mod naming;
mod suite_ui;

use crate::Rules;

/// One ADL file and the rules implementing it.
pub struct RulesFile {
    /// ADL file stem in `docs/architecture/`.
    pub adl: &'static str,
    /// Rules source, relative to the repo root.
    pub source: &'static str,
    /// Adds the lints of this ADL file.
    pub rules: fn(&mut Rules),
}

/// All rules files, one per ADL file.
pub const FILES: &[RulesFile] = &[
    RulesFile {
        adl: "external-libraries",
        source: "xtask/src/rules/external_libraries.rs",
        rules: external_libraries::rules,
    },
    RulesFile {
        adl: "hexagonal",
        source: "xtask/src/rules/hexagonal.rs",
        rules: hexagonal::rules,
    },
    RulesFile {
        adl: "naming",
        source: "xtask/src/rules/naming.rs",
        rules: naming::rules,
    },
    RulesFile {
        adl: "suite-ui",
        source: "xtask/src/rules/suite_ui.rs",
        rules: suite_ui::rules,
    },
];
