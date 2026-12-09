// ADL: docs/architecture/external-libraries.adl sha256=07a93c2213ede743937e49b49a531d1cccbc9e61d379a16c14c72136d70cc822
//! Platform libraries stay in their adapters (ADR-0002, ADR-0005, ADR-0014,
//! ADR-0015, ADR-0022, ADR-0025, ADR-0038, ADR-0073).

use cargo_pup_lint_config::{LintBuilder, ModuleLintExt, Severity};

use crate::{Rules, krate, krates};

const CORE: &[&str] = &[
    "mapsloth_domain",
    "mapsloth_application",
    "mapsloth_plugin_api",
    "mapsloth_tools",
];

/// All MapSloth crates except `allowed` may not import any of `libraries`.
fn only(b: &mut LintBuilder, sev: Severity, name: String, allowed: &[&str], libraries: &[&str]) {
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

pub fn rules(r: &mut Rules) {
    let sev = r.severity();
    r.assert_each(
        "ASSERT($X has NO DEPENDENCY on {Slint, Glow, Rusqlite, Serialization})",
        CORE,
        |b, name, core| {
            let core = krate(core);
            b.module_lint()
                .lint_named(name)
                .matching(move |m| m.module(core.clone()))
                .with_severity(sev)
                .restrict_imports(
                    None,
                    Some(krates(&[
                        "slint",
                        "glow",
                        "rusqlite",
                        "serde",
                        "serde_json",
                        "zip",
                    ])),
                )
                .build();
        },
    );
    r.assert("ASSERT(only UiAdapter DEPENDS ON Slint)", |b, name| {
        only(b, sev, name, &["mapsloth_ui_slint"], &["slint"])
    });
    r.assert(
        "ASSERT(only RenderAdapter and UiAdapter DEPEND ON Glow)",
        |b, name| {
            only(
                b,
                sev,
                name,
                &["mapsloth_render", "mapsloth_ui_slint"],
                &["glow"],
            )
        },
    );
    r.assert(
        "ASSERT(only AssetAdapter DEPENDS ON Rusqlite)",
        |b, name| only(b, sev, name, &["mapsloth_adapter_assets"], &["rusqlite"]),
    );
    r.assert(
        "ASSERT(only AssetAdapter, ExportAdapters and McpAdapter DEPEND ON Image)",
        |b, name| {
            only(
                b,
                sev,
                name,
                &[
                    "mapsloth_adapter_assets",
                    "mapsloth_export_uvtt",
                    "mapsloth_export_foundry",
                    "mapsloth_export_image",
                    "mapsloth_mcp",
                ],
                &["image"],
            )
        },
    );
    r.assert("ASSERT(only UiAdapter DEPENDS ON Rfd)", |b, name| {
        only(b, sev, name, &["mapsloth_ui_slint"], &["rfd"])
    });
    r.assert("ASSERT(only McpAdapter DEPENDS ON Mcp)", |b, name| {
        only(b, sev, name, &["mapsloth_mcp"], &["rmcp", "tokio", "axum"])
    });
    r.assert("ASSERT(only FoundryAdapter DEPENDS ON Http)", |b, name| {
        only(
            b,
            sev,
            name,
            &["mapsloth_export_foundry"],
            &["ureq", "rustls"],
        )
    });
}
