//! Generates `tokens.slint` from `tokens.json` (the single source, ADR-0060)
//! and copies the components and fonts next to it in `OUT_DIR`.

use std::{env, fmt::Write as _, fs, path::Path};

use serde_json::Value;

fn ident(name: &str) -> String {
    name.replace('.', "-")
}

fn main() {
    let manifest = env::var("CARGO_MANIFEST_DIR").unwrap();
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("sloth-ui");
    let src = Path::new(&manifest).join("ui");
    println!("cargo::rerun-if-changed=tokens.json");
    println!("cargo::rerun-if-changed=ui");
    copy_dir(&src, &out);

    let tokens: Value = serde_json::from_str(&fs::read_to_string(Path::new(&manifest).join("tokens.json")).unwrap()).unwrap();
    let mut s = String::from("// Generated from tokens.json by sloth-ui-proto's build script. Do not edit.\n\nexport global Tokens {\n");
    for t in tokens["color"]["tokens"].as_array().unwrap() {
        let v = &t["value"];
        let hex = v.as_str().map(str::to_owned).unwrap_or_else(|| v["dark"].as_str().unwrap().to_owned());
        writeln!(s, "    out property <color> {}: {};", ident(t["name"].as_str().unwrap()), hex).unwrap();
    }
    for family in ["spacing", "radius", "size"] {
        for t in tokens[family]["tokens"].as_array().unwrap() {
            writeln!(s, "    out property <length> {}: {};", ident(t["name"].as_str().unwrap()), t["value"].as_str().unwrap()).unwrap();
        }
    }
    // Families: the first name of each stack is the bundled face.
    for (key, stack) in tokens["type"]["families"].as_object().unwrap() {
        let first = stack.as_str().unwrap().split(',').next().unwrap().trim().trim_matches('"');
        writeln!(s, "    out property <string> font-{key}: \"{first}\";").unwrap();
    }
    s.push_str("}\n");
    fs::write(out.join("tokens.slint"), s).unwrap();
    println!("cargo::metadata=ui={}", out.display());
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}
