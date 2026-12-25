//! Names of files the session makes: fit for every system the app runs on
//! and for the memory cards and shares files are copied to.

/// Characters a file's name can't have everywhere.
const NOT_IN_NAMES: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// The longest name, in bytes: room for an extension.
const LONGEST: usize = 200;

fn fits(c: char) -> bool {
    !c.is_control() && !NOT_IN_NAMES.contains(&c)
}

/// `typed` as a file's name (without the extension), if it can be one
/// everywhere.
pub(crate) fn checked(typed: &str) -> Option<&str> {
    let name = typed.trim();
    let fine = !name.is_empty()
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name.len() <= LONGEST
        && name.chars().all(fits);
    fine.then_some(name)
}

/// `text`, e.g. a map's name, made to fit a file's name (without the
/// extension); `None` if nothing of it is left.
pub(crate) fn fitted(text: &str) -> Option<String> {
    let fitting: String = text
        .chars()
        .map(|c| if fits(c) { c } else { '_' })
        .take(LONGEST / char::MAX.len_utf8())
        .collect();
    checked(fitting.trim_matches(|c: char| c == '.' || c.is_whitespace())).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_text_is_fitted_to_a_name() {
        assert_eq!(
            fitted("Der alte Turm (v2)").as_deref(),
            Some("Der alte Turm (v2)")
        );
        assert_eq!(fitted(" ../a:b ").as_deref(), Some("_a_b"));
        assert_eq!(fitted(" .. "), None);
        assert_eq!(fitted(""), None);
        let long = fitted(&"ü".repeat(500)).expect("a name");
        assert!(checked(&long).is_some());
    }

    #[test]
    fn a_map_s_name_has_to_be_a_file_s_on_every_system() {
        assert_eq!(checked(" The gate "), Some("The gate"));
        for bad in ["", "  ", ".hidden", "a/b", "a\\b", "what?", "end.", "a\nb"] {
            assert_eq!(checked(bad), None, "{bad:?}");
        }
    }
}
