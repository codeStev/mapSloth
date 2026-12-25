//! Dev tooling for MapSloth (ADR-0017): architecture rules as cargo-pup lints,
//! `pup.ron` generation and ADL traceability.

pub mod adl;
pub mod mods;
pub mod parity;
pub mod rules;
mod traceability;

use std::path::{Path, PathBuf};

use cargo_pup_lint_config::{LintBuilder, Severity};

/// Repository root (parent of the `xtask` crate).
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

/// Records the lints of one ADL file while they're added to the builder, so
/// traceability can compare them with the ADL's `ASSERT`s.
pub struct Rules<'a> {
    builder: &'a mut LintBuilder,
    adl: &'static str,
    severity: Severity,
    asserts: Vec<&'static str>,
    lint_names: Vec<String>,
}

impl<'a> Rules<'a> {
    /// Starts recording the lints of ADL file `adl` into `builder`.
    pub fn new(builder: &'a mut LintBuilder, adl: &'static str, severity: Severity) -> Self {
        Self {
            builder,
            adl,
            severity,
            asserts: Vec::new(),
            lint_names: Vec::new(),
        }
    }

    /// Severity for every lint: `Error` for real checks, `Warn` for the fixture run.
    pub fn severity(&self) -> Severity {
        self.severity
    }

    /// One lint for one `ASSERT`. `quote` is the ADL line, verbatim.
    pub fn assert(&mut self, quote: &'static str, add: impl FnOnce(&mut LintBuilder, String)) {
        self.asserts.push(quote);
        let name = format!("{}::assert_{}", self.adl, self.asserts.len());
        self.lint_names.push(name.clone());
        add(self.builder, name);
    }

    /// One lint per `FOREACH` element for one `ASSERT` inside a `FOREACH`.
    pub fn assert_each(
        &mut self,
        quote: &'static str,
        targets: &[&'static str],
        add: impl Fn(&mut LintBuilder, String, &'static str),
    ) {
        self.asserts.push(quote);
        let n = self.asserts.len();
        for target in targets {
            let name = format!("{}::assert_{n}::{target}", self.adl);
            self.lint_names.push(name.clone());
            add(self.builder, name, target);
        }
    }

    /// The `ASSERT` lines this rules file implements, in order.
    pub fn asserts(&self) -> &[&'static str] {
        &self.asserts
    }

    /// Names of all lints added by this rules file.
    pub fn lint_names(&self) -> &[String] {
        &self.lint_names
    }
}

/// Regex matching a crate's root module and all its submodules / paths.
pub fn krate(name: &str) -> String {
    format!("^{name}(::|$)")
}

/// Regexes for [`krate`] of every name.
pub fn krates(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| krate(n)).collect()
}

/// Builds all rules of all ADL files into one builder; returns every lint name.
pub fn build_all(builder: &mut LintBuilder, severity: Severity) -> Vec<String> {
    let mut names = Vec::new();
    for file in rules::FILES {
        let mut r = Rules::new(builder, file.adl, severity);
        (file.rules)(&mut r);
        names.extend(r.lint_names().iter().cloned());
    }
    names
}

/// Writes the generated pup configuration to `path`.
pub fn write_pup_config(path: &Path, severity: Severity) -> std::io::Result<Vec<String>> {
    let mut builder = LintBuilder::new();
    let names = build_all(&mut builder, severity);
    builder.write_to_file(path)?;
    Ok(names)
}
