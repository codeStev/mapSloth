//! The status bar's text split into words and key caps: keys a message
//! names (Enter, Esc, Shift, …, single letters in brackets such as "(H)",
//! and "[" "]") are drawn as key caps, in the words the message already has.

/// Key names drawn as key caps.
const KEYS: [&str; 11] = [
    "Enter",
    "Esc",
    "Backspace",
    "Delete",
    "Shift",
    "Ctrl",
    "Alt",
    "Tab",
    "Ctrl+K",
    "Ctrl+Z",
    "Ctrl+Shift+Z",
];

/// A piece of a status text: plain text (with the space after it) or a
/// key cap.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// The text.
    pub text: String,
    /// Drawn as a key cap.
    pub key: bool,
}

fn plain(text: &str) -> Part {
    Part {
        text: text.into(),
        key: false,
    }
}

fn key(text: &str) -> Part {
    Part {
        text: text.into(),
        key: true,
    }
}

/// `text` split into words, each a run of text and key caps ending in its
/// following space: the line wraps between words, never inside one (so
/// "(" stays with the key cap after it).
pub fn words(text: &str) -> Vec<Vec<Part>> {
    let mut out: Vec<Vec<Part>> = Vec::new();
    let words: Vec<&str> = text.split(' ').collect();
    for (i, word) in words.iter().enumerate() {
        let space = if i + 1 < words.len() { " " } else { "" };
        let mut pieces = word_parts(word);
        // The space goes after the word's last piece (after a key cap: on
        // its own, so the cap stays clean).
        match pieces.last_mut() {
            Some(last) if !last.key => last.text.push_str(space),
            Some(_) if !space.is_empty() => pieces.push(plain(space)),
            _ => {}
        }
        pieces.retain(|p| !p.text.is_empty());
        if !pieces.is_empty() {
            out.push(pieces);
        }
    }
    out
}

/// One word's pieces: leading and trailing punctuation plain, keys as caps
/// (also keys joined by "/", e.g. "Shift/Alt").
fn word_parts(word: &str) -> Vec<Part> {
    if word == "[" || word == "]" {
        return vec![key(word)];
    }
    let start = word.len() - word.trim_start_matches(['(', '"']).len();
    let core_end = word
        .trim_end_matches([',', '.', ';', ':', ')', '"', '!', '?'])
        .len();
    if start >= core_end {
        return vec![plain(word)];
    }
    let (lead, core, tail) = (&word[..start], &word[start..core_end], &word[core_end..]);
    // A single capital letter in brackets: "(H)".
    let letter = lead.ends_with('(')
        && tail.starts_with(')')
        && core.len() == 1
        && core
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    let pieces: Vec<&str> = core.split('/').collect();
    let all_keys = pieces.iter().all(|p| KEYS.contains(p));
    if !letter && !all_keys {
        return vec![plain(word)];
    }
    let mut out = Vec::new();
    if !lead.is_empty() {
        out.push(plain(lead));
    }
    for (i, p) in pieces.iter().enumerate() {
        if i > 0 {
            out.push(plain("/"));
        }
        out.push(key(p));
    }
    if !tail.is_empty() {
        out.push(plain(tail));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> String {
        words(text)
            .iter()
            .flatten()
            .map(|p| {
                if p.key {
                    format!("[{}]", p.text)
                } else {
                    p.text.clone()
                }
            })
            .collect()
    }

    #[test]
    fn keys_become_caps_in_the_words_of_the_message() {
        assert_eq!(
            shown("3 points – press Enter to finish, Backspace takes a point back, Esc cancels"),
            "3 points – press [Enter] to finish, [Backspace] takes a point back, [Esc] cancels"
        );
        assert_eq!(
            shown("Editor marks (H) hide walls; Shift/Alt + wheel turns it"),
            "Editor marks ([H]) hide walls; [Shift]/[Alt] + wheel turns it"
        );
        assert_eq!(
            shown("[ and ] change the size"),
            "[[] and []] change the size"
        );
        assert_eq!(shown("Press Ctrl+K."), "Press [Ctrl+K].");
        // Ordinary words stay text, also capitals in brackets that aren't one letter.
        assert_eq!(shown("Enterprise (OK) Escape"), "Enterprise (OK) Escape");
    }

    #[test]
    fn words_keep_their_spaces_so_the_line_wraps_between_them() {
        let w = words("press Enter now");
        assert_eq!(
            w,
            [
                vec![plain("press ")],
                vec![key("Enter"), plain(" ")],
                vec![plain("now")],
            ]
        );
        assert!(words("").is_empty());
    }

    #[test]
    fn brackets_stay_with_their_key_cap() {
        assert_eq!(
            words("nudge (Shift: finer)")[1],
            [plain("("), key("Shift"), plain(": ")]
        );
    }
}
