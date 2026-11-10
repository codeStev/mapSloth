//! Traceability between ADL files and their rules files (ADR-0011, ADR-0017).
//! Runs with a plain `cargo test`; no nightly or cargo-pup needed.

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs};

    use cargo_pup_lint_config::{LintBuilder, Severity};

    use crate::{Rules, adl, repo_root, rules::FILES, write_pup_config};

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
        let registered: BTreeSet<String> = FILES.iter().map(|f| f.adl.to_string()).collect();
        assert_eq!(
            adl_stems(),
            registered,
            "ADL files and registered rules files differ"
        );
        assert_eq!(
            registered.len(),
            FILES.len(),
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
    fn rules_files_carry_the_current_adl_hash() {
        for f in FILES {
            let adl_path = repo_root().join(format!("docs/architecture/{}.adl", f.adl));
            let source = fs::read_to_string(repo_root().join(f.source)).unwrap();
            let expected = adl::sha256_hex(&adl_path).unwrap();
            assert!(
                source.starts_with(&format!("// ADL: docs/architecture/{}.adl sha256=", f.adl)),
                "{} must start with its `// ADL:` header",
                f.source
            );
            assert_eq!(
                adl::header_hash(&source),
                Some(expected.as_str()),
                "{}.adl changed: update {} and its header hash",
                f.adl,
                f.source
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
