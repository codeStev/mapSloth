//! Colors and an object's appearance (tint, recolor of colorable assets).

/// An sRGB color with alpha, 8 bits per channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Alpha (255 = opaque).
    pub a: u8,
}

impl Color {
    /// An opaque color.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Parses `#rrggbb` or `#rrggbbaa` (case-insensitive).
    pub fn from_hex(text: &str) -> Option<Self> {
        let hex = text.strip_prefix('#')?;
        if !matches!(hex.len(), 6 | 8) || !hex.is_ascii() {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        Some(Self {
            r: byte(0)?,
            g: byte(2)?,
            b: byte(4)?,
            a: if hex.len() == 8 { byte(6)? } else { 255 },
        })
    }

    /// `#rrggbb`, or `#rrggbbaa` if not opaque.
    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }

    /// An opaque color from hue (degrees, any value), saturation and value
    /// (both clamped to 0..=1).
    pub fn from_hsv(hue: f64, saturation: f64, value: f64) -> Self {
        let (s, v) = (saturation.clamp(0.0, 1.0), value.clamp(0.0, 1.0));
        let h = hue.rem_euclid(360.0) / 60.0;
        let c = v * s;
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let (r, g, b) = match h as u8 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = v - c;
        let byte = |f: f64| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Self::rgb(byte(r), byte(g), byte(b))
    }

    /// Hue (degrees, 0..360), saturation and value (0..=1).
    pub fn to_hsv(self) -> (f64, f64, f64) {
        let (r, g, b) = (
            f64::from(self.r) / 255.0,
            f64::from(self.g) / 255.0,
            f64::from(self.b) / 255.0,
        );
        let max = r.max(g).max(b);
        let delta = max - r.min(g).min(b);
        let hue = if delta == 0.0 {
            0.0
        } else if max == r {
            60.0 * ((g - b) / delta).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / delta + 2.0)
        } else {
            60.0 * ((r - g) / delta + 4.0)
        };
        let saturation = if max == 0.0 { 0.0 } else { delta / max };
        (hue, saturation, max)
    }
}

/// How a placed object is colored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Appearance {
    /// Multiplied with the whole image; `None` = unchanged.
    pub tint: Option<Color>,
    /// Replaces the red mask of colorable assets (shading kept); `None` =
    /// the asset's original mask.
    pub mask_color: Option<Color>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_round_trips_and_hits_the_primaries() {
        assert_eq!(Color::from_hsv(0.0, 1.0, 1.0), Color::rgb(255, 0, 0));
        assert_eq!(Color::from_hsv(120.0, 1.0, 1.0), Color::rgb(0, 255, 0));
        assert_eq!(Color::from_hsv(240.0, 1.0, 1.0), Color::rgb(0, 0, 255));
        assert_eq!(
            Color::from_hsv(-120.0, 1.0, 0.5),
            Color::from_hsv(240.0, 1.0, 0.5)
        );
        assert_eq!(Color::from_hsv(77.0, 0.0, 1.0), Color::rgb(255, 255, 255));
        for hex in ["#8a6a4b", "#2f5d8a", "#c9a646", "#3a3a3a", "#000000"] {
            let c = Color::from_hex(hex).unwrap();
            let (h, s, v) = c.to_hsv();
            assert_eq!(Color::from_hsv(h, s, v), c, "{hex}");
        }
    }

    #[test]
    fn hex_round_trip() {
        assert_eq!(
            Color::from_hex("#3A5f2b"),
            Some(Color::rgb(0x3a, 0x5f, 0x2b))
        );
        assert_eq!(Color::from_hex("#11223380").unwrap().a, 0x80);
        assert_eq!(Color::rgb(1, 2, 3).to_hex(), "#010203");
        assert_eq!(Color::from_hex("#11223380").unwrap().to_hex(), "#11223380");
        for bad in ["3a5f2b", "#3a5f2", "#zzzzzz", "#ääää"] {
            assert_eq!(Color::from_hex(bad), None, "{bad}");
        }
    }
}
