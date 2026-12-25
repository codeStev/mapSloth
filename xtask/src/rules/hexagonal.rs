// ADL: docs/architecture/hexagonal.adl sha256=6d318c74a80bf29ebb67feca0dd6a8e4ef31051c6ee8da5170e73700462c98fb
//! Hexagonal dependency rule (ADR-0002, ADR-0005, ADR-0098), one composition root
//! per platform (ADR-0100); the exporters share an encoder (ADR-0118); own asset packs are files of the suite too (ADR-0131); mods run in an adapter (ADR-0134).

use cargo_pup_lint_config::{LintBuilder, ModuleLintExt, Severity};

use crate::{Rules, krate, krates, rules::only};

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
    "mapsloth_mods",
];

/// The composition roots and their shared wiring (ADL `App`).
const APP: &[&str] = &[
    "mapsloth_app",
    "mapsloth_android",
    "mapsloth_wiring",
    "mapsloth_scenarios",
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
        v.extend_from_slice(APP);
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
                with(&["mapsloth_plugin_api", "mapsloth_session", "sloth_format"]),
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
                with(&["mapsloth_session", "sloth_format"]),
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
                .chain(APP.iter().copied())
                .collect();
            deny(b, sev, name, adapter, krates(&others))
        },
    );
    r.assert(
        "ASSERT(ImageEncoding has NO DEPENDENCY on {Session, Adapters, App, SlothFormat})",
        |b, name| {
            deny(
                b,
                sev,
                name,
                "mapsloth_image_encoding",
                with(&["mapsloth_session", "sloth_format"]),
            )
        },
    );
    r.assert(
        "ASSERT(SlothFormat has NO DEPENDENCY on {Domain, Application, PluginApi, Adapters, App})",
        |b, name| {
            let denied = with(&[
                "mapsloth_domain",
                "mapsloth_application",
                "mapsloth_plugin_api",
            ]);
            deny(b, sev, name, "sloth_format", denied)
        },
    );
    r.assert(
        "ASSERT(Session has NO DEPENDENCY on {Adapters, App, SlothFormat})",
        |b, name| deny(b, sev, name, "mapsloth_session", with(&["sloth_format"])),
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
    r.assert(
        "ASSERT(Wiring has NO DEPENDENCY on {DesktopRoot, AndroidRoot, UiAdapter})",
        |b, name| {
            deny(
                b,
                sev,
                name,
                "mapsloth_wiring",
                krates(&["mapsloth_app", "mapsloth_android", "mapsloth_ui_slint"]),
            )
        },
    );
    r.assert(
        "ASSERT(AndroidRoot has NO DEPENDENCY on {DesktopRoot, UiAdapter})",
        |b, name| {
            deny(
                b,
                sev,
                name,
                "mapsloth_android",
                krates(&["mapsloth_app", "mapsloth_ui_slint"]),
            )
        },
    );
    let without_ui: Vec<&str> = ADAPTERS
        .iter()
        .copied()
        .filter(|a| *a != "mapsloth_ui_slint")
        .collect();
    r.assert_each(
        "ASSERT($X has NO DEPENDENCY on Session)",
        &without_ui,
        |b, name, adapter| deny(b, sev, name, adapter, krates(&["mapsloth_session"])),
    );
    r.assert(
        "ASSERT(only {FileAdapter, AssetAdapter} DEPENDS ON SlothFormat)",
        |b, name| {
            only(
                b,
                sev,
                name,
                &["mapsloth_adapter_file", "mapsloth_adapter_assets"],
                &["sloth_format"],
            )
        },
    );
}
