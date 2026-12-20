//! Compiles the Slint UI definition, with the suite's components and tokens
//! as library `@sloth-ui` (ADR-0060): `sloth-ui`'s build script hands their
//! folder over as `DEP_SLOTH_UI_UI`.

use std::{collections::HashMap, env, path::PathBuf};

fn main() {
    let sloth_ui =
        PathBuf::from(env::var("DEP_SLOTH_UI_UI").expect("sloth-ui sets DEP_SLOTH_UI_UI"));
    // Window tests find elements by their labels (ADR-0087): that needs
    // the compiler's debug info, kept out of release builds.
    let debug = env::var("PROFILE").is_ok_and(|p| p == "debug");
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(HashMap::from([("sloth-ui".to_string(), sloth_ui)]))
        .with_debug_info(debug);
    slint_build::compile_with_config("ui/main.slint", config).expect("compiling ui/main.slint");
    // UI parity's compile-time module (ADR-0099) is left out of the tests
    // with `cargo xtask check --parity=warn` (never in CI).
    println!("cargo::rustc-check-cfg=cfg(parity_warn)");
    println!("cargo::rerun-if-env-changed=MAPSLOTH_PARITY");
    if env::var("MAPSLOTH_PARITY").is_ok_and(|v| v == "warn") {
        println!("cargo::rustc-cfg=parity_warn");
    }
}
