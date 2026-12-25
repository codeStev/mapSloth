//! Paper sizes in millimetres (ADR-0091). Millimetres exist only in
//! `print`, the print writers and the print preview.

/// Millimetres on paper.
pub type Mm = f64;

/// An inch.
pub const MM_PER_INCH: Mm = 25.4;

/// One grid cell on paper unless the settings ask for another size: one
/// inch, so miniatures fit (ADR-0091).
pub const MM_PER_CELL: Mm = MM_PER_INCH;

/// A rectangle on paper, `x`/`y` its top left corner.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RectMm {
    /// Left edge.
    pub x: Mm,
    /// Top edge.
    pub y: Mm,
    /// Width.
    pub w: Mm,
    /// Height.
    pub h: Mm,
}

impl RectMm {
    /// A rectangle from its corner and size.
    pub const fn new(x: Mm, y: Mm, w: Mm, h: Mm) -> Self {
        Self { x, y, w, h }
    }

    /// The right edge.
    pub fn right(&self) -> Mm {
        self.x + self.w
    }

    /// The bottom edge.
    pub fn bottom(&self) -> Mm {
        self.y + self.h
    }

    /// Whether the two share an area (touching edges don't count).
    pub fn overlaps(&self, other: &RectMm) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    /// Whether `other` lies completely inside (edges included, with a
    /// little tolerance for rounding).
    pub fn contains(&self, other: &RectMm) -> bool {
        const EPS: Mm = 1e-6;
        other.x >= self.x - EPS
            && other.y >= self.y - EPS
            && other.right() <= self.right() + EPS
            && other.bottom() <= self.bottom() + EPS
    }
}

/// A sheet of paper, `width` × `height`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paper {
    /// Width.
    pub width: Mm,
    /// Height.
    pub height: Mm,
}

impl Paper {
    /// A paper of `width` × `height`.
    pub const fn new(width: Mm, height: Mm) -> Self {
        Self { width, height }
    }

    /// The same paper standing upright (the shorter side across).
    pub fn portrait(self) -> Self {
        Self::new(self.width.min(self.height), self.width.max(self.height))
    }

    /// The same paper lying on its side (the longer side across).
    pub fn landscape(self) -> Self {
        Self::new(self.width.max(self.height), self.width.min(self.height))
    }

    /// The paper turned as `orientation` asks; [`Orientation::Auto`] keeps
    /// it as it is.
    pub fn oriented(self, orientation: Orientation) -> Self {
        match orientation {
            Orientation::Auto => self,
            Orientation::Portrait => self.portrait(),
            Orientation::Landscape => self.landscape(),
        }
    }

    /// Whether its width is larger than its height.
    pub fn is_landscape(&self) -> bool {
        self.width > self.height
    }

    /// Its area in mm².
    pub fn area(&self) -> Mm {
        self.width * self.height
    }
}

/// How a paper is turned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Orientation {
    /// Whichever works better (fewer sheets, or a fit).
    #[default]
    Auto,
    /// Upright.
    Portrait,
    /// On its side.
    Landscape,
}

/// Paper sizes to choose from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PaperSize {
    /// ISO A0, 841 × 1189 mm.
    A0,
    /// ISO A1, 594 × 841 mm.
    A1,
    /// ISO A2, 420 × 594 mm.
    A2,
    /// ISO A3, 297 × 420 mm.
    A3,
    /// ISO A4, 210 × 297 mm.
    A4,
    /// ISO A5, 148 × 210 mm.
    A5,
    /// US Letter, 8.5 × 11 in.
    Letter,
    /// US Legal, 8.5 × 14 in.
    Legal,
    /// US Tabloid, 11 × 17 in.
    Tabloid,
    /// ANSI C, 17 × 22 in.
    AnsiC,
    /// ANSI D, 22 × 34 in.
    AnsiD,
    /// ANSI E, 34 × 44 in.
    AnsiE,
    /// Any size.
    Custom(Paper),
}

impl PaperSize {
    /// Every named size, smallest first within each family.
    pub const PRESETS: [PaperSize; 12] = [
        PaperSize::A5,
        PaperSize::A4,
        PaperSize::A3,
        PaperSize::A2,
        PaperSize::A1,
        PaperSize::A0,
        PaperSize::Letter,
        PaperSize::Legal,
        PaperSize::Tabloid,
        PaperSize::AnsiC,
        PaperSize::AnsiD,
        PaperSize::AnsiE,
    ];

    /// The paper, upright.
    pub fn paper(self) -> Paper {
        const IN: Mm = 25.4;
        match self {
            PaperSize::A0 => Paper::new(841.0, 1189.0),
            PaperSize::A1 => Paper::new(594.0, 841.0),
            PaperSize::A2 => Paper::new(420.0, 594.0),
            PaperSize::A3 => Paper::new(297.0, 420.0),
            PaperSize::A4 => Paper::new(210.0, 297.0),
            PaperSize::A5 => Paper::new(148.0, 210.0),
            PaperSize::Letter => Paper::new(8.5 * IN, 11.0 * IN),
            PaperSize::Legal => Paper::new(8.5 * IN, 14.0 * IN),
            PaperSize::Tabloid => Paper::new(11.0 * IN, 17.0 * IN),
            PaperSize::AnsiC => Paper::new(17.0 * IN, 22.0 * IN),
            PaperSize::AnsiD => Paper::new(22.0 * IN, 34.0 * IN),
            PaperSize::AnsiE => Paper::new(34.0 * IN, 44.0 * IN),
            PaperSize::Custom(p) => p.portrait(),
        }
    }

    /// Its name, e.g. `A4` or `Letter`; custom sizes give their size.
    pub fn name(self) -> String {
        match self {
            PaperSize::A0 => "A0".into(),
            PaperSize::A1 => "A1".into(),
            PaperSize::A2 => "A2".into(),
            PaperSize::A3 => "A3".into(),
            PaperSize::A4 => "A4".into(),
            PaperSize::A5 => "A5".into(),
            PaperSize::Letter => "Letter".into(),
            PaperSize::Legal => "Legal".into(),
            PaperSize::Tabloid => "Tabloid".into(),
            PaperSize::AnsiC => "ANSI C".into(),
            PaperSize::AnsiD => "ANSI D".into(),
            PaperSize::AnsiE => "ANSI E".into(),
            PaperSize::Custom(p) => format!("{:.0} × {:.0} mm", p.width, p.height),
        }
    }
}

/// The length of `cells` grid cells at [`MM_PER_CELL`].
pub fn cells_to_mm(cells: f64) -> Mm {
    cells * MM_PER_CELL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_is_an_inch() {
        assert_eq!(cells_to_mm(2.0), 50.8);
    }

    #[test]
    fn custom_papers_stand_upright() {
        let p = PaperSize::Custom(Paper::new(300.0, 200.0)).paper();
        assert_eq!((p.width, p.height), (200.0, 300.0));
        assert!(Paper::new(300.0, 200.0).is_landscape());
        assert_eq!(p.oriented(Orientation::Landscape), Paper::new(300.0, 200.0));
    }

    #[test]
    fn a0_is_sixteen_a4() {
        let ratio = PaperSize::A0.paper().area() / PaperSize::A4.paper().area();
        assert!((ratio - 16.0).abs() < 0.1, "{ratio}");
    }
}
