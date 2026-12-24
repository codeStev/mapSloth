//! Copies the components and fonts to `OUT_DIR/sloth-ui`, generates
//! `tokens.slint` there from `tokens.json` (the single source, ADR-0060) and
//! hands the folder to dependents as `DEP_SLOTH_UI_UI` for Slint's library
//! paths (`@sloth-ui/…`).

use std::{env, fs, path::Path};

#[path = "src/generate.rs"]
mod generate;

fn main() {
    let manifest = env::var("CARGO_MANIFEST_DIR").expect("set by Cargo");
    let out = Path::new(&env::var("OUT_DIR").expect("set by Cargo")).join("sloth-ui");
    println!("cargo::rerun-if-changed=tokens.json");
    println!("cargo::rerun-if-changed=ui");
    println!("cargo::rerun-if-changed=src/generate.rs");
    copy_dir(&Path::new(&manifest).join("ui"), &out);
    let json =
        fs::read_to_string(Path::new(&manifest).join("tokens.json")).expect("reading tokens.json");
    let tokens = generate::tokens_slint(&json).unwrap_or_else(|e| panic!("{e}"));
    fs::write(out.join("tokens.slint"), tokens).expect("writing tokens.slint");
    // Compile the components here, so an error shows in this crate and not
    // only in a dependent (the generated code isn't included anywhere).
    let components =
        fs::read_to_string(out.join("components.slint")).expect("reading components.slint");
    let names: Vec<&str> = components
        .lines()
        .filter_map(|l| {
            l.strip_prefix("export component ")?
                .split_whitespace()
                .next()
        })
        .collect();
    let check = format!(
        "import {{ {} }} from \"components.slint\";\nexport component SlothUiCheck inherits Window {{}}\n",
        names.join(", ")
    );
    fs::write(out.join("check.slint"), check).expect("writing check.slint");
    #[cfg(feature = "components")]
    slint_build::compile(out.join("check.slint"))
        .unwrap_or_else(|e| panic!("sloth-ui components: {e}"));
    println!("cargo::metadata=ui={}", out.display());
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("creating the output folder");
    for entry in fs::read_dir(from).expect("reading ui/") {
        let entry = entry.expect("reading ui/");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copying a ui file");
        }
    }
}
