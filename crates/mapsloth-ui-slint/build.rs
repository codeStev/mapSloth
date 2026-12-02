//! Compiles the Slint UI definition, with the suite's components and tokens
//! as library `@sloth-ui` (ADR-0060): `sloth-ui`'s build script hands their
//! folder over as `DEP_SLOTH_UI_UI`.

use std::{collections::HashMap, env, path::PathBuf};

fn main() {
    let sloth_ui =
        PathBuf::from(env::var("DEP_SLOTH_UI_UI").expect("sloth-ui sets DEP_SLOTH_UI_UI"));
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(HashMap::from([("sloth-ui".to_string(), sloth_ui)]));
    slint_build::compile_with_config("ui/main.slint", config).expect("compiling ui/main.slint");
}
