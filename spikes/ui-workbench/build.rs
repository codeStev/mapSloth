//! Compiles the window with `@sloth-ui` pointing at the folder
//! sloth-ui-proto's build script prepared (`DEP_SLOTH_UI_UI`).

use std::{collections::HashMap, env, path::PathBuf};

fn main() {
    let ui = PathBuf::from(env::var("DEP_SLOTH_UI_UI").expect("sloth-ui-proto sets DEP_SLOTH_UI_UI"));
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent-dark".into())
        .with_library_paths(HashMap::from([("sloth-ui".to_string(), ui)]));
    slint_build::compile_with_config("ui/main.slint", config).unwrap();
}
