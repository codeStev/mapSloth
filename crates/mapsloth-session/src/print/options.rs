//! The print settings a user starts with and how they are kept, for both
//! UIs alike.

use std::collections::BTreeMap;

use super::PrintForm;

impl PrintForm {
    /// Whether `other` arranges levels the same way: levels arranged by
    /// hand can stay.
    pub(crate) fn arranges_like(&self, other: &Self) -> bool {
        let poster = |f: &Self| {
            (
                (f.result, f.result_turn),
                (f.result_width.clone(), f.result_height.clone()),
                (f.scale, f.cell.clone()),
                (f.grouping, f.turn_levels),
            )
        };
        let sheet = |f: &Self| {
            (
                (f.piece, f.piece_turn),
                (f.piece_width.clone(), f.piece_height.clone()),
                f.margin.clone(),
            )
        };
        // Fitted to one sheet, the sheet is the poster.
        let one_sheet = self.scale == 1 && self.result == 0;
        poster(self) == poster(other) && (!one_sheet || sheet(self) == sheet(other))
    }

    /// What a user starts with: a suggested poster from A4 at 300 dpi.
    pub fn starting() -> Self {
        Self::restored(&BTreeMap::new())
    }

    /// The settings kept in `layout` (keys `print.*`), else the starting
    /// ones.
    pub fn restored(layout: &BTreeMap<String, String>) -> Self {
        let text = |key: &str, start: &str| {
            layout
                .get(&format!("print.{key}"))
                .map_or(start, String::as_str)
                .to_string()
        };
        let index = |key: &str, start: usize| text(key, "").parse().unwrap_or(start);
        let flag = |key: &str, start: bool| text(key, "").parse().unwrap_or(start);
        Self {
            result: index("result", 0),
            scale: index("scale", 0),
            cell: text("cell", "20"),
            result_turn: index("resultTurn", 0),
            result_width: text("resultWidth", "841"),
            result_height: text("resultHeight", "1189"),
            piece: index("piece", 0),
            piece_turn: index("pieceTurn", 0),
            piece_width: text("pieceWidth", "210"),
            piece_height: text("pieceHeight", "297"),
            margin: text("margin", "5"),
            overlap: text("overlap", "10"),
            colour: index("colour", 0),
            dpi: index("dpi", 2),
            grid: flag("grid", true),
            walls: flag("walls", false),
            names: flag("names", true),
            turn_levels: flag("turnLevels", true),
            flip: index("flip", 0),
            offset_x: text("offsetX", "0"),
            offset_y: text("offsetY", "0"),
            grouping: index("grouping", 0),
        }
    }

    /// Keeps the settings in `layout`.
    pub fn store(&self, layout: &mut BTreeMap<String, String>) {
        let values = [
            ("result", self.result.to_string()),
            ("scale", self.scale.to_string()),
            ("cell", self.cell.clone()),
            ("resultTurn", self.result_turn.to_string()),
            ("resultWidth", self.result_width.clone()),
            ("resultHeight", self.result_height.clone()),
            ("piece", self.piece.to_string()),
            ("pieceTurn", self.piece_turn.to_string()),
            ("pieceWidth", self.piece_width.clone()),
            ("pieceHeight", self.piece_height.clone()),
            ("margin", self.margin.clone()),
            ("overlap", self.overlap.clone()),
            ("colour", self.colour.to_string()),
            ("dpi", self.dpi.to_string()),
            ("grid", self.grid.to_string()),
            ("walls", self.walls.to_string()),
            ("names", self.names.to_string()),
            ("turnLevels", self.turn_levels.to_string()),
            ("flip", self.flip.to_string()),
            ("offsetX", self.offset_x.clone()),
            ("offsetY", self.offset_y.clone()),
            ("grouping", self.grouping.to_string()),
        ];
        for (key, value) in values {
            layout.insert(format!("print.{key}"), value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn print_settings_come_back_as_they_were() {
        let form = PrintForm {
            piece: 3,
            margin: "7,5".into(),
            walls: true,
            grid: false,
            ..PrintForm::starting()
        };
        let mut layout = BTreeMap::new();
        form.store(&mut layout);
        assert_eq!(layout["print.margin"], "7,5");
        assert_eq!(PrintForm::restored(&layout), form);
    }

    #[test]
    fn unreadable_print_settings_start_afresh() {
        let layout = BTreeMap::from([
            ("print.dpi".into(), "-1".into()),
            ("print.names".into(), "maybe".into()),
        ]);
        assert_eq!(PrintForm::restored(&layout), PrintForm::starting());
    }
}
