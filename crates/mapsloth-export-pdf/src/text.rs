//! Text in the standard Helvetica fonts: WinAnsi bytes and widths (from
//! Adobe's Helvetica and Helvetica-Bold font metrics), so texts can be
//! centred without embedding a font.

/// Widths of the characters 32 (space) to 126 (`~`), per 1000 units.
const REGULAR: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278,
    278, // ' '…'/'
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, // '0'…'9'
    278, 278, 584, 584, 584, 556, 1015, // ':'…'@'
    667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, // 'A'…'M'
    722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, // 'N'…'Z'
    278, 278, 278, 469, 556, 333, // '['…'`'
    556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, // 'a'…'m'
    556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, // 'n'…'z'
    334, 260, 334, 584, // '{'…'~'
];

const BOLD: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278,
    278, // ' '…'/'
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, // '0'…'9'
    333, 333, 584, 584, 584, 611, 975, // ':'…'@'
    722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, // 'A'…'M'
    722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, // 'N'…'Z'
    333, 278, 333, 584, 556, 333, // '['…'`'
    556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, // 'a'…'m'
    611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, // 'n'…'z'
    389, 280, 389, 584, // '{'…'~'
];

/// The WinAnsi byte for `c`; characters it lacks become `?`.
fn byte(c: char) -> u8 {
    match c {
        ' '..='~' => c as u8,
        '\u{A0}'..='\u{FF}' => c as u32 as u8,
        '€' => 0x80,
        '…' => 0x85,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        _ => b'?',
    }
}

/// `s` in WinAnsi encoding.
pub fn win_ansi(s: &str) -> Vec<u8> {
    s.chars().map(byte).collect()
}

/// The width of `s` at size 1 (a fraction of the font size).
pub fn width(s: &str, bold: bool) -> f64 {
    let table = if bold { &BOLD } else { &REGULAR };
    s.chars()
        .map(|c| {
            let b = byte(c);
            let units = match b {
                32..=126 => table[(b - 32) as usize],
                0xD7 => 584,         // ×
                0xB7 => 278,         // ·
                0x96 | 0x95 => 556,  // – •
                0x97 | 0x85 => 1000, // — …
                _ => 556,
            };
            f64::from(units) / 1000.0
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_1_and_dashes_are_encoded_the_rest_is_a_question_mark() {
        assert_eq!(
            win_ansi("Ä × – 1"),
            vec![0xC4, b' ', 0xD7, b' ', 0x96, b' ', b'1']
        );
        assert_eq!(win_ansi("✂"), b"?");
    }

    #[test]
    fn widths_follow_helvetica() {
        assert!((width("1", false) - 0.556).abs() < 1e-9);
        assert!((width("MW", true) - (0.833 + 0.944)).abs() < 1e-9);
        assert!(width("iii", false) < width("mmm", false));
    }
}
