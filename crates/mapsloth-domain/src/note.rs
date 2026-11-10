//! Keyed notes: numbered markers on the map with read-aloud text and GM
//! notes (the room key of an adventure).

use crate::{
    geometry::Point,
    id::{LevelId, NoteId},
    opaque::Opaque,
};

/// A keyed note.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// Stable id.
    pub id: NoteId,
    /// Short label shown on the map, e.g. `12` or `B3`.
    pub key: String,
    /// Marker position in grid units.
    pub position: Point,
    /// Title, e.g. "Flooded Shrine".
    pub title: String,
    /// Text read to the players (Markdown).
    pub read_aloud: String,
    /// Notes for the game master (Markdown).
    pub gm_notes: String,
    /// Levels it is on (empty = every level).
    pub levels: Vec<LevelId>,
    /// File content not modeled by the domain (region, handouts, links, …).
    pub opaque: Opaque,
}

/// The next free numeric key: one more than the highest numeric key.
pub fn next_key<'a>(keys: impl IntoIterator<Item = &'a str>) -> String {
    let highest = keys
        .into_iter()
        .filter_map(|k| k.trim().parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    (highest + 1).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_key_counts_up_from_the_highest_number() {
        assert_eq!(next_key([]), "1");
        assert_eq!(next_key(["1", "7", "B3", "2"]), "8");
    }
}
