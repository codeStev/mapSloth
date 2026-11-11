// ADL: docs/architecture/naming.adl sha256=61ee4dad20f4343c60fc7eea6d18ce2a039a227483fc4e8f73e0d68a7ba4358e
//! Implementors of core traits are named after the trait (ADR-0006, ADR-0007).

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
}
