// ADL: docs/architecture/naming.adl sha256=7a36eb2e407c33ff39f2060d96101fa613555d1d422c92d76e63d68cc46dbfc0
//! Implementors of core traits are named after the trait (ADR-0006, ADR-0007,
//! ADR-0029, ADR-0034, ADR-0073, ADR-0078, ADR-0091, ADR-0119,
//! ADR-0131, ADR-0132).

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
        (
            "ASSERT(CLASSES that implement VttLink are named *VttLink)",
            "mapsloth_plugin_api::VttLink",
            "VttLink",
        ),
        (
            "ASSERT(CLASSES that implement PrintWriter are named *PrintWriter)",
            // Re-exported from a submodule, like Tool and Service.
            "mapsloth_plugin_api::(.*::)?PrintWriter",
            "PrintWriter",
        ),
        (
            "ASSERT(CLASSES that implement CollectionStore are named *CollectionStore)",
            "mapsloth_application::ports::CollectionStore",
            "CollectionStore",
        ),
        (
            "ASSERT(CLASSES that implement SecretStore are named *SecretStore)",
            "mapsloth_application::secrets::SecretStore",
            "SecretStore",
        ),
        (
            "ASSERT(CLASSES that implement PackBuilder are named *PackBuilder)",
            "mapsloth_application::pack_builder::PackBuilder",
            "PackBuilder",
        ),
        (
            "ASSERT(CLASSES that implement MapPackager are named *MapPackager)",
            "mapsloth_plugin_api::(.*::)?MapPackager",
            "MapPackager",
        ),
        (
            "ASSERT(CLASSES that implement MapCommand are named *MapCommand)",
            "mapsloth_plugin_api::(.*::)?MapCommand",
            "MapCommand",
        ),
        (
            "ASSERT(CLASSES that implement ModRuntime are named *ModRuntime)",
            "mapsloth_plugin_api::(.*::)?ModRuntime",
            "ModRuntime",
        ),
    ] {
        r.assert(quote, |b, n| named_after(b, sev, n, trait_path, suffix));
    }
}
