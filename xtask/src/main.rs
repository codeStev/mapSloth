//! `cargo xtask <command>`: MapSloth dev tooling (ADR-0017).
//!
//! - `check`: fmt, clippy (all targets), tests, then the architecture lints (pup).
//! - `check --full`: `check`, then everything else CI runs: the violating
//!   fixture (`pup --fixture`) and the dependency policy (`cargo deny check`).
//! - `pup`: regenerate `pup.ron` and run `cargo pup` on the workspace.
//! - `pup --fixture`: run the rules on `xtask/fixtures/violating`; succeeds
//!   only if every lint reports a violation there.
//! - `gen`: regenerate `pup.ron` only.
//! - `mods`: builds the example mods into `mods/built` (ADR-0134).
//! - `parity`: the UI parity scan (ADR-0099).
//! - `check --full` also runs `./gradlew checkLicense parityCheck testDebugUnitTest`
//!   where `ANDROID_HOME` is set.
//! - `--parity=warn` (after `check` or `check --full`): UI parity gaps
//!   only warn; refused when `CI` is set, so nothing with gaps merges.

use std::{
    path::Path,
    process::{Command, ExitCode},
};

use cargo_pup_lint_config::Severity;
use xtask::{mods, parity, repo_root, write_pup_config};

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
        ["mods"] => example_mods(),
        ["parity"] => parity(Parity::Strict),
        ["check"] => check(Parity::Strict),
        ["check", "--parity=warn"] => warn_mode().and_then(|()| check(Parity::Warn)),
        ["check", "--full"] => check_full(Parity::Strict),
        ["check", "--full", "--parity=warn"] => warn_mode().and_then(|()| check_full(Parity::Warn)),
        _ => Err(
            "usage: cargo xtask <check [--full] [--parity=warn] | parity | mods | pup [--fixture] | gen>"
                .into(),
        ),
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

fn example_mods() -> Result<()> {
    for name in mods::build(&repo_root())? {
        println!("xtask: wrote mods/built/{name}");
    }
    Ok(())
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

/// Whether UI parity gaps fail the check (ADR-0099).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Parity {
    Strict,
    Warn,
}

/// `--parity=warn` is for trying things locally only.
fn warn_mode() -> Result<()> {
    if std::env::var_os("CI").is_some() {
        return Err("--parity=warn is refused in CI: a feature lands in both UIs".into());
    }
    // The desktop's exhaustiveness module is left out of its tests.
    // SAFETY: set before any other thread runs.
    unsafe { std::env::set_var("MAPSLOTH_PARITY", "warn") };
    Ok(())
}

/// The UI parity scan: fails on gaps, or only warns.
fn parity(mode: Parity) -> Result<()> {
    println!("xtask: UI parity");
    let root = repo_root();
    let base = base_parity_file(&root)?;
    let problems = parity::check(&root, base.as_deref())?;
    if problems.is_empty() {
        println!("xtask: the UIs use the whole session contract");
        return Ok(());
    }
    for p in &problems {
        eprintln!("xtask: parity: {p}");
    }
    match mode {
        Parity::Warn => {
            eprintln!(
                "xtask: {} parity gaps (warnings only: --parity=warn)",
                problems.len()
            );
            Ok(())
        }
        Parity::Strict => Err(format!("{} UI parity gaps (ADR-0099)", problems.len())),
    }
}

/// `ui-parity.toml` on the branch this one merges into (`GITHUB_BASE_REF`
/// in a pull request, else `develop`), for the backlog that only shrinks
/// (ADR-0107). Not readable: an error in CI, a warning locally.
fn base_parity_file(root: &Path) -> Result<Option<String>> {
    let base = std::env::var("GITHUB_BASE_REF")
        .ok()
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "develop".into());
    for rev in [format!("origin/{base}"), base.clone()] {
        let known = Command::new("git")
            .args([
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{rev}^{{commit}}"),
            ])
            .current_dir(root)
            .output()
            .is_ok_and(|o| o.status.success());
        if !known {
            continue;
        }
        let file = Command::new("git")
            .args(["show", &format!("{rev}:ui-parity.toml")])
            .current_dir(root)
            .output()
            .map_err(|e| format!("git show: {e}"))?;
        return Ok(Some(if file.status.success() {
            String::from_utf8_lossy(&file.stdout).into_owned()
        } else {
            String::new()
        }));
    }
    if std::env::var_os("CI").is_some() {
        return Err(format!(
            "can't read ui-parity.toml on {base} to check the Android backlog only shrinks: git fetch origin {base}"
        ));
    }
    eprintln!("xtask: parity: no {base} branch here, the backlog's growth isn't checked");
    Ok(None)
}

fn check(mode: Parity) -> Result<()> {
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
    pup_workspace()?;
    parity(mode)?;
    android_checks(mode)
}

/// Everything CI checks, so a green run here means a green pipeline.
fn check_full(mode: Parity) -> Result<()> {
    check(mode)?;
    pup_fixture()?;
    step(&repo_root(), "cargo", &["deny", "check"])
}

/// The Android app's checks where its SDK is set up (`ANDROID_HOME`; CI
/// runs them in its Android job): `./gradlew check` is detekt, Android
/// Lint, the ArchUnit rules (ADR-0104), the dependencies' licences
/// (ADR-0102), the Kotlin half of the parity gate (ADR-0099) and the
/// scenarios on Compose (ADR-0108; Robolectric needs a Java 21+
/// toolchain). With `--parity=warn` the tests are left out: they compile
/// the exhaustive parity `when`s.
fn android_checks(mode: Parity) -> Result<()> {
    if std::env::var_os("ANDROID_HOME").is_none() {
        println!("xtask: no ANDROID_HOME, the Gradle checks are left to CI");
        return Ok(());
    }
    let gradlew = if cfg!(windows) {
        "gradlew.bat"
    } else {
        "./gradlew"
    };
    let tasks: &[&str] = match mode {
        Parity::Strict => &["-q", "check"],
        Parity::Warn => &["-q", "detekt", "checkLicense", "lintDebug"],
    };
    step(&repo_root().join("android"), gradlew, tasks)
}
