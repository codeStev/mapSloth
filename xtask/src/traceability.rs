//! Traceability between ADL files and their rules files (ADR-0011, ADR-0017).
//! The Android app's ADL files have ArchUnit rules files instead (ADR-0104).
//! Runs with a plain `cargo test`; no nightly or cargo-pup needed.

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs};

    use cargo_pup_lint_config::{LintBuilder, Severity};

    use crate::{Rules, adl, repo_root, rules::FILES, write_pup_config};

    /// The ADL files whose rules are ArchUnit's (ADR-0104, ADR-0110).
    const KOTLIN_RULES: &str = "android/app/src/test/kotlin/app/mapsloth/architecture";
    const KOTLIN_FILES: &[(&str, &str)] = &[
        ("android", "AndroidRules.kt"),
        ("android-naming", "AndroidNamingRules.kt"),
    ];

    /// Every rules file with its ADL file's name: cargo-pup's and ArchUnit's.
    fn rules_files() -> Vec<(&'static str, String)> {
        FILES
            .iter()
            .map(|f| (f.adl, f.source.to_string()))
            .chain(
                KOTLIN_FILES
                    .iter()
                    .map(|(adl, file)| (*adl, format!("{KOTLIN_RULES}/{file}"))),
            )
            .collect()
    }

    fn adl_stems() -> BTreeSet<String> {
        fs::read_dir(repo_root().join("docs/architecture"))
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "adl"))
            .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn every_adl_has_exactly_one_rules_file_and_vice_versa() {
        let registered: BTreeSet<String> = rules_files()
            .iter()
            .map(|(adl, _)| adl.to_string())
            .collect();
        assert_eq!(
            adl_stems(),
            registered,
            "ADL files and registered rules files differ"
        );
        assert_eq!(
            registered.len(),
            rules_files().len(),
            "an ADL file is registered twice"
        );

        let on_disk: BTreeSet<String> = fs::read_dir(repo_root().join("xtask/src/rules"))
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
            .filter(|n| n.ends_with(".rs") && n != "mod.rs")
            .map(|n| format!("xtask/src/rules/{n}"))
            .collect();
        let sources: BTreeSet<String> = FILES.iter().map(|f| f.source.to_string()).collect();
        assert_eq!(
            on_disk, sources,
            "rules files on disk and registered rules files differ"
        );
        for f in FILES {
            assert_eq!(
                f.source,
                format!("xtask/src/rules/{}.rs", f.adl.replace('-', "_")),
                "naming of {}",
                f.adl
            );
        }
    }

    #[test]
    fn every_kotlin_rules_file_quotes_its_adl() {
        let on_disk: BTreeSet<String> = fs::read_dir(repo_root().join(KOTLIN_RULES))
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
            .filter(|n| n.ends_with("Rules.kt"))
            .collect();
        let registered: BTreeSet<String> =
            KOTLIN_FILES.iter().map(|(_, f)| f.to_string()).collect();
        assert_eq!(on_disk, registered, "ArchUnit rules files on disk");
        for (adl, file) in KOTLIN_FILES {
            let text = fs::read_to_string(repo_root().join(format!("docs/architecture/{adl}.adl")))
                .unwrap();
            let source =
                fs::read_to_string(repo_root().join(format!("{KOTLIN_RULES}/{file}"))).unwrap();
            assert_eq!(
                adl::quoted_asserts(&source),
                adl::asserts(&text),
                "ASSERTs of {adl}.adl vs {file}"
            );
        }
    }

    #[test]
    fn rules_files_carry_the_current_adl_hash() {
        for (name, source_path) in rules_files() {
            let adl_path = repo_root().join(format!("docs/architecture/{name}.adl"));
            let source = fs::read_to_string(repo_root().join(&source_path)).unwrap();
            let expected = adl::sha256_hex(&adl_path).unwrap();
            assert!(
                source.starts_with(&format!("// ADL: docs/architecture/{name}.adl sha256=")),
                "{source_path} must start with its `// ADL:` header"
            );
            assert_eq!(
                adl::header_hash(&source),
                Some(expected.as_str()),
                "{name}.adl changed: update {source_path} and its header hash"
            );
        }
    }

    #[test]
    fn every_assert_is_implemented_in_order() {
        for f in FILES {
            let text =
                fs::read_to_string(repo_root().join(format!("docs/architecture/{}.adl", f.adl)))
                    .unwrap();
            let mut builder = LintBuilder::new();
            let mut rules = Rules::new(&mut builder, f.adl, Severity::Error);
            (f.rules)(&mut rules);
            assert_eq!(
                rules.asserts(),
                adl::asserts(&text),
                "ASSERTs of {}.adl vs {}",
                f.adl,
                f.source
            );
            assert!(
                !rules.lint_names().is_empty(),
                "{} defines no lints",
                f.source
            );
        }
    }

    #[test]
    fn committed_pup_config_is_up_to_date() {
        let fresh = std::env::temp_dir().join(format!("mapsloth-pup-{}.ron", std::process::id()));
        write_pup_config(&fresh, Severity::Error).unwrap();
        // RON writes CRLF on Windows; compare with normalized line endings.
        let expected = fs::read_to_string(&fresh).unwrap().replace("\r\n", "\n");
        let _ = fs::remove_file(&fresh);
        let committed = fs::read_to_string(repo_root().join("pup.ron"))
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(
            committed == expected,
            "pup.ron is stale: run `cargo xtask gen`"
        );
    }
}
