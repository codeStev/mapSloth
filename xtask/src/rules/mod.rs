//! cargo-pup rules, one file per ADL file (ADR-0017): `docs/architecture/<name>.adl`
//! ↔ `xtask/src/rules/<name with - replaced by _>.rs`.

mod external_libraries;
mod hexagonal;
mod naming;
mod suite_ui;

use cargo_pup_lint_config::{LintBuilder, ModuleLintExt, Severity};

use crate::{Rules, krates};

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

/// All MapSloth crates except `allowed` may not import any of `libraries`.
pub fn only(
    b: &mut LintBuilder,
    sev: Severity,
    name: String,
    allowed: &[&str],
    libraries: &[&str],
) {
    let allowed = krates(allowed);
    b.module_lint()
        .lint_named(name)
        .matching(move |m| {
            let mut node = m.module("^(mapsloth_|sloth_format)");
            for a in &allowed {
                node = node.and(m.module(a.clone()).not());
            }
            node
        })
        .with_severity(sev)
        .restrict_imports(None, Some(krates(libraries)))
        .build();
}
