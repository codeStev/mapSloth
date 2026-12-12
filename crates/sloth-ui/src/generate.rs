//! Turns `tokens.json` (the Sloth Suite design system's format) into a Slint
//! `global Tokens`. Used by the build script and by the tests.

use std::fmt::Write as _;

use serde_json::Value;

/// A token name as a Slint identifier (`space-1.5` → `space-1-5`).
pub fn ident(name: &str) -> String {
    name.replace('.', "-")
}

/// The `tokens.slint` source for `json`.
pub fn tokens_slint(json: &str) -> Result<String, String> {
    let tokens: Value = serde_json::from_str(json).map_err(|e| format!("tokens.json: {e}"))?;
    let mut s = String::from(
        "// Generated from tokens.json by sloth-ui's build script (ADR-0060). Do not edit.\n// The values are Moss Dark's; an app sets a theme's at runtime (ADR-0063).\n\nexport global Tokens {\n",
    );
    let theme = tokens["color"]["themes"][0]["id"]
        .as_str()
        .ok_or("tokens.json: no colour theme")?;
    for t in list(&tokens["color"])? {
        let name = str_of(t, "name")?;
        let value = &t["value"];
        let hex = value
            .as_str()
            .or_else(|| value[theme].as_str())
            .ok_or_else(|| format!("colour {name}: no value for {theme}"))?;
        writeln!(s, "    in-out property <color> {}: {hex};", ident(name)).unwrap();
    }
    for family in ["spacing", "radius", "size"] {
        for t in list(&tokens[family])? {
            writeln!(
                s,
                "    in-out property <length> {}: {};",
                ident(str_of(t, "name")?),
                str_of(t, "value")?
            )
            .unwrap();
        }
    }
    for t in list(&tokens["style"])? {
        writeln!(
            s,
            "    in-out property <string> {}: \"{}\";",
            ident(str_of(t, "name")?),
            str_of(t, "value")?
        )
        .unwrap();
    }
    for t in list(&tokens["scale"])? {
        writeln!(
            s,
            "    in-out property <float> {}: {};",
            ident(str_of(t, "name")?),
            str_of(t, "value")?
        )
        .unwrap();
    }
    // A size at the current density, in whole pixels.
    s.push_str(
        "    public pure function dense(size: length) -> length {\n        return round(size * density / 1px) * 1px;\n    }\n",
    );
    let families = tokens["type"]["families"]
        .as_object()
        .ok_or("tokens.json: no type families")?;
    for (key, stack) in families {
        // The first name of each stack is the bundled face (ADR-0061).
        let first = stack
            .as_str()
            .unwrap_or_default()
            .split(',')
            .next()
            .unwrap_or_default()
            .trim()
            .trim_matches('"');
        writeln!(s, "    in-out property <string> font-{key}: \"{first}\";").unwrap();
    }
    s.push_str("}\n");
    Ok(s)
}

fn list(family: &Value) -> Result<&Vec<Value>, String> {
    family["tokens"]
        .as_array()
        .ok_or_else(|| "tokens.json: a family without a tokens list".to_string())
}

fn str_of<'a>(t: &'a Value, key: &str) -> Result<&'a str, String> {
    t[key]
        .as_str()
        .ok_or_else(|| format!("tokens.json: a token without {key}"))
}
