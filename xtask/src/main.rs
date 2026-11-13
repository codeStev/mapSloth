//! `cargo xtask <command>`: MapSloth dev tooling (ADR-0017).
//!
//! - `check`: fmt, clippy (all targets), tests, then the architecture lints (pup).
//! - `check --full`: `check`, then everything else CI runs: the violating
//!   fixture (`pup --fixture`) and the dependency policy (`cargo deny check`).
//! - `pup`: regenerate `pup.ron` and run `cargo pup` on the workspace.
//! - `pup --fixture`: run the rules on `xtask/fixtures/violating`; succeeds
//!   only if every lint reports a violation there.
//! - `gen`: regenerate `pup.ron` only.

use std::{
    path::Path,
    process::{Command, ExitCode},
};

use cargo_pup_lint_config::Severity;
use xtask::{repo_root, write_pup_config};

/// Toolchain cargo-pup is built against (README of cargo-pup 0.1.9).
const PUP_TOOLCHAIN: &str = "nightly-2026-01-22";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["gen"] => generate().map(|_| ()),
        ["pup"] => pup_workspace(),
        ["pup", "--fixture"] => pup_fixture(),
        ["check"] => check(),
        ["check", "--full"] => check_full(),
        _ => Err("usage: cargo xtask <check [--full] | pup [--fixture] | gen>".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask: {e}");
            ExitCode::FAILURE
        }
    }
}

type Result<T> = std::result::Result<T, String>;

fn generate() -> Result<Vec<String>> {
    let path = repo_root().join("pup.ron");
    let names = write_pup_config(&path, Severity::Error)
        .map_err(|e| format!("writing {}: {e}", path.display()))?;
    println!("xtask: wrote {} ({} lints)", path.display(), names.len());
    Ok(names)
}

fn run(dir: &Path, program: &str, args: &[&str]) -> Result<std::process::Output> {
    println!("xtask: {program} {}", args.join(" "));
    Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| format!("running {program}: {e}"))
}

fn step(dir: &Path, program: &str, args: &[&str]) -> Result<()> {
    println!("xtask: {program} {}", args.join(" "));
    let status = Command::new(program)
        .args(args)
        .current_dir(dir)
        .status()
        .map_err(|e| format!("running {program}: {e}"))?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("`{program} {}` failed", args.join(" ")))
}

fn pup_args() -> Vec<String> {
    vec![format!("+{PUP_TOOLCHAIN}"), "pup".into()]
}

fn pup_workspace() -> Result<()> {
    generate()?;
    let args = pup_args();
    step(
        &repo_root(),
        "cargo",
        &args.iter().map(String::as_str).collect::<Vec<_>>(),
    )
}

/// Every lint must report at least one violation in the fixture workspace.
///
/// The fixture's crates depend on each other, and a lint at `Error` severity
/// stops compilation of everything downstream. So the fixture runs the same
/// rules at `Warn` severity and checks that every lint name is reported.
fn pup_fixture() -> Result<()> {
    let fixture = repo_root().join("xtask/fixtures/violating");
    let config = fixture.join("pup.ron");
    let names = write_pup_config(&config, Severity::Warn).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(fixture.join(".pup"));
    let args = pup_args();
    let out = run(
        &fixture,
        "cargo",
        &args.iter().map(String::as_str).collect::<Vec<_>>(),
    )?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let silent: Vec<&String> = names
        .iter()
        .filter(|n| !text.contains(&format!("'{n}'")))
        .collect();
    if !silent.is_empty() {
        return Err(format!(
            "these lints reported nothing on the violating fixture: {silent:?}\n{text}"
        ));
    }
    println!(
        "xtask: all {} lints fire on the violating fixture",
        names.len()
    );
    Ok(())
}

fn check() -> Result<()> {
    let root = repo_root();
    step(&root, "cargo", &["fmt", "--all", "--check"])?;
    step(
        &root,
        "cargo",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    step(&root, "cargo", &["test", "--workspace"])?;
    pup_workspace()
}

/// Everything CI checks, so a green run here means a green pipeline.
fn check_full() -> Result<()> {
    check()?;
    pup_fixture()?;
    step(&repo_root(), "cargo", &["deny", "check"])
}
