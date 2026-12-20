// ADL: docs/architecture/hexagonal.adl sha256=ef519e7840df2fdb2dc309b8c53ab0166e525899396f61fb745e9e8cea026e4c
//! Hexagonal dependency rule (ADR-0002, ADR-0098).

use cargo_pup_lint_config::{LintBuilder, ModuleLintExt, Severity};

use crate::{Rules, krate, krates};

const ADAPTERS: &[&str] = &[
    "mapsloth_adapter_file",
    "mapsloth_adapter_assets",
    "mapsloth_render",
    "mapsloth_export_uvtt",
    "mapsloth_export_foundry",
    "mapsloth_export_image",
    "mapsloth_export_pdf",
    "mapsloth_import_dungeondraft",
    "mapsloth_ui_slint",
    "mapsloth_tools",
    "mapsloth_mcp",
];

/// Denies imports of the given crates from all modules of `from`.
fn deny(b: &mut LintBuilder, sev: Severity, name: String, from: &str, denied: Vec<String>) {
    let from = krate(from);
    b.module_lint()
        .lint_named(name)
        .matching(move |m| m.module(from.clone()))
        .with_severity(sev)
        .restrict_imports(None, Some(denied))
        .build();
}

pub fn rules(r: &mut Rules) {
    let sev = r.severity();
    let with = |extra: &[&str]| {
        let mut v = ADAPTERS.to_vec();
        v.extend_from_slice(extra);
        krates(&v)
    };

    r.assert(
        "ASSERT(Domain has NO DEPENDENCY on {Application, PluginApi, Session, Adapters, App, SlothFormat})",
        |b, name| {
            let denied = with(&[
                "mapsloth_application",
                "mapsloth_plugin_api",
                "mapsloth_session",
                "mapsloth_app",
                "sloth_format",
            ]);
            deny(b, sev, name, "mapsloth_domain", denied)
        },
    );
    r.assert(
        "ASSERT(Application has NO DEPENDENCY on {PluginApi, Session, Adapters, App, SlothFormat})",
        |b, name| {
            deny(
                b,
                sev,
                name,
                "mapsloth_application",
                with(&[
                    "mapsloth_plugin_api",
                    "mapsloth_session",
                    "mapsloth_app",
                    "sloth_format",
                ]),
            )
        },
    );
    r.assert(
        "ASSERT(PluginApi has NO DEPENDENCY on {Session, Adapters, App, SlothFormat})",
        |b, name| {
            deny(
                b,
                sev,
                name,
                "mapsloth_plugin_api",
                with(&["mapsloth_session", "mapsloth_app", "sloth_format"]),
            )
        },
    );
    r.assert_each(
        "ASSERT($X has NO DEPENDENCY on other Adapters or App)",
        ADAPTERS,
        |b, name, adapter| {
            let others: Vec<&str> = ADAPTERS
                .iter()
                .copied()
                .filter(|a| *a != adapter)
                .chain(["mapsloth_app"])
                .collect();
            deny(b, sev, name, adapter, krates(&others))
        },
    );
    r.assert(
        "ASSERT(SlothFormat has NO DEPENDENCY on {Domain, Application, PluginApi, Adapters, App})",
        |b, name| {
            let denied = with(&[
                "mapsloth_domain",
                "mapsloth_application",
                "mapsloth_plugin_api",
                "mapsloth_app",
            ]);
            deny(b, sev, name, "sloth_format", denied)
        },
    );
    r.assert(
        "ASSERT(Session has NO DEPENDENCY on {Adapters, App, SlothFormat})",
        |b, name| {
            deny(
                b,
                sev,
                name,
                "mapsloth_session",
                with(&["mapsloth_app", "sloth_format"]),
            )
        },
    );
    r.assert(
        "ASSERT(UiAdapter has NO DEPENDENCY on {Domain, Application, PluginApi})",
        |b, name| {
            deny(
                b,
                sev,
                name,
                "mapsloth_ui_slint",
                krates(&[
                    "mapsloth_domain",
                    "mapsloth_application",
                    "mapsloth_plugin_api",
                ]),
            )
        },
    );
}
