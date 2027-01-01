//! What the user's library has for a theme.

use std::collections::BTreeMap;

use crate::{
    furnish::Item,
    mapsloth::mods::assets::{self, Found},
    theme::{Piece, Theme, Words},
};

/// The assets found for a theme's pieces, by their first word.
pub struct Shelf {
    pieces: BTreeMap<&'static str, Vec<Item>>,
    pub lamps: Vec<Item>,
    pub floor: Option<String>,
    pub wall: Option<String>,
    /// What there is nothing for.
    pub missing: Vec<&'static str>,
}

/// Of how many different assets one is chosen.
const CHOICE: usize = 5;

/// A lamp is no larger than this, in cells.
const LAMP: f64 = 0.8;

impl Shelf {
    pub fn of(theme: &'static Theme) -> Self {
        let mut shelf = Self {
            pieces: BTreeMap::new(),
            lamps: Vec::new(),
            floor: first(theme.floor, &["patterns", "terrain"]),
            wall: first(theme.wall, &["walls"]),
            missing: Vec::new(),
        };
        if let Some(lamp) = &theme.lamp {
            shelf.lamps = objects(lamp.words, LAMP);
        }
        for piece in theme.pieces() {
            let name = piece.words[0];
            if !shelf.pieces.contains_key(name) {
                let items = objects(piece.words, piece.largest);
                if items.is_empty() {
                    shelf.missing.push(name);
                }
                shelf.pieces.insert(name, items);
            }
        }
        shelf
    }

    pub fn items(&self, piece: &Piece) -> &[Item] {
        self.pieces.get(piece.words[0]).map_or(&[], Vec::as_slice)
    }
}

/// Objects for the first of `words` that finds any.
fn objects(words: Words, largest: f64) -> Vec<Item> {
    let fits = |found: Found| {
        let size = found.size.x.max(found.size.y);
        // Shrunk to a speck, it is something else.
        let scale = (largest / size).min(1.0);
        (is_named(&found.name, words) && size > 0.1 && scale > 0.3).then_some(Item {
            asset: found.asset,
            size: (found.size.x * scale, found.size.y * scale),
            scale,
            colorable: found.colorable,
        })
    };
    let search = |word: &&str| -> Vec<Item> {
        let found = assets::search(word, Some("objects"), 30);
        found.into_iter().filter_map(fits).take(CHOICE).collect()
    };
    let mut found = words.iter().map(search);
    found.find(|items| !items.is_empty()).unwrap_or_default()
}

/// The best match for the first of `words` that has one.
fn first(words: Words, categories: &[&str]) -> Option<String> {
    words.iter().find_map(|word| {
        categories.iter().find_map(|category| {
            let found = assets::search(word, Some(category), 1);
            found.into_iter().next().map(|f| f.asset)
        })
    })
}

/// Whether an asset's name speaks for it: the search also finds "bedrock"
/// for "bed". Found by its tags alone, it counts as well.
fn is_named(name: &str, words: Words) -> bool {
    let name = spaced(name);
    let parts: Vec<&str> = name.split_whitespace().collect();
    words.iter().flat_map(|w| w.split(' ')).all(|word| {
        let whole = |part: &&&str| {
            part.strip_prefix(word)
                .is_some_and(|rest| matches!(rest, "" | "s" | "es"))
        };
        let begins = parts.iter().any(|p| p.starts_with(word));
        !begins || parts.iter().any(|p| whole(&p))
    })
}

/// `name` in lower case, with spaces between its words: `OakBed_02` is
/// "oak bed".
fn spaced(name: &str) -> String {
    let mut out = String::new();
    let mut small = false;
    for c in name.chars() {
        if c.is_uppercase() && small {
            out.push(' ');
        }
        small = c.is_lowercase();
        out.extend(if c.is_alphabetic() {
            c.to_lowercase().collect::<Vec<_>>()
        } else {
            vec![' ']
        });
    }
    out
}
