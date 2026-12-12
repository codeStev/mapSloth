// ADL: docs/architecture/suite-ui.adl sha256=82cb0403e0feb81b6111826fae3d541e23442d233400aee77d7c36675fdeacb0
//! The suite's component library depends on nothing of MapSloth, so it can
//! move to a repository of its own unchanged (ADR-0060).

use cargo_pup_lint_config::{ModuleLintExt, Severity};

use crate::{Rules, krate};

pub fn rules(r: &mut Rules) {
    let sev: Severity = r.severity();
    r.assert(
        "ASSERT(SuiteUi has NO DEPENDENCY on {MapSlothCrates, SlothFormat})",
        |b, name| {
            let from = krate("sloth_ui");
            b.module_lint()
                .lint_named(name)
                .matching(move |m| m.module(from.clone()))
                .with_severity(sev)
                .restrict_imports(
                    None,
                    Some(vec!["^mapsloth_".to_string(), krate("sloth_format")]),
                )
                .build();
        },
    );
}
