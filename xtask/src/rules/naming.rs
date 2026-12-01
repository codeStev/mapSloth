// ADL: docs/architecture/naming.adl sha256=f8843be2c9e11aaa50c3212a1f65c72e8d13a3759d600474f902dd2a197a75c7
//! Implementors of core traits are named after the trait (ADR-0006, ADR-0007,
//! ADR-0029, ADR-0034).

use cargo_pup_lint_config::{LintBuilder, Severity, StructLintExt};

use crate::Rules;

/// Structs implementing `trait_path` must be named `*<suffix>`.
fn named_after(b: &mut LintBuilder, sev: Severity, name: String, trait_path: &str, suffix: &str) {
    let trait_re = format!("^{trait_path}$");
    b.struct_lint()
        .lint_named(name)
        .matching(move |m| m.implements_trait(trait_re.clone()))
        .with_severity(sev)
        .must_be_named(format!("^.*{suffix}$"))
        .build();
}

pub fn rules(r: &mut Rules) {
    let sev = r.severity();
    r.assert(
        "ASSERT(CLASSES that implement Command are named *Command)",
        |b, n| named_after(b, sev, n, "mapsloth_domain::command::Command", "Command"),
    );
    r.assert(
        "ASSERT(CLASSES that implement SceneRepository are named *SceneRepository)",
        |b, n| {
            named_after(
                b,
                sev,
                n,
                "mapsloth_application::ports::SceneRepository",
                "SceneRepository",
            )
        },
    );
    r.assert(
        "ASSERT(CLASSES that implement AssetLibrary are named *AssetLibrary)",
        |b, n| {
            named_after(
                b,
                sev,
                n,
                "mapsloth_application::ports::AssetLibrary",
                "AssetLibrary",
            )
        },
    );
    r.assert(
        "ASSERT(CLASSES that implement Tool are named *Tool)",
        // Plugin API traits live in submodules, re-exported at the root.
        |b, n| named_after(b, sev, n, "mapsloth_plugin_api::(.*::)?Tool", "Tool"),
    );
    r.assert(
        "ASSERT(CLASSES that implement Exporter are named *Exporter)",
        |b, n| named_after(b, sev, n, "mapsloth_plugin_api::Exporter", "Exporter"),
    );
    r.assert(
        "ASSERT(CLASSES that implement Importer are named *Importer)",
        |b, n| named_after(b, sev, n, "mapsloth_plugin_api::Importer", "Importer"),
    );
    r.assert(
        "ASSERT(CLASSES that implement Service are named *Service)",
        |b, n| named_after(b, sev, n, "mapsloth_plugin_api::(.*::)?Service", "Service"),
    );
    for (quote, trait_path, suffix) in [
        (
            "ASSERT(CLASSES that implement RecoveryStore are named *RecoveryStore)",
            "mapsloth_application::ports::RecoveryStore",
            "RecoveryStore",
        ),
        (
            "ASSERT(CLASSES that implement PrefabStore are named *PrefabStore)",
            "mapsloth_application::ports::PrefabStore",
            "PrefabStore",
        ),
        (
            "ASSERT(CLASSES that implement SettingsStore are named *SettingsStore)",
            "mapsloth_application::settings::SettingsStore",
            "SettingsStore",
        ),
    ] {
        r.assert(quote, |b, n| named_after(b, sev, n, trait_path, suffix));
    }
}
