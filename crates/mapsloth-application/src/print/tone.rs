//! Black-and-white printing (ADR-0091): greyscale that keeps colours
//! apart, with full contrast, measured once per level so every sheet of
//! it gets the same tones.

use crate::ports::DecodedImage;

/// How map parts are printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColourMode {
    /// As they are.
    #[default]
    Colour,
    /// Greyscale, colours kept apart, full contrast.
    Greyscale,
    /// Greyscale with the darkest tones lightened.
    InkSaving,
}

impl ColourMode {
    /// Whether map parts come out grey.
    pub fn is_grey(self) -> bool {
        self != ColourMode::Colour
    }
}

/// How much of the main colour contrast is added to brightness.
const CHROMA_SHARE: f64 = 0.6;
/// The darkest tone greyscale prints (0 black, 1 paper): lines (grid,
/// walls) are black and must stay visible on it.
const GREY_DARKEST: f64 = 0.25;
/// The darkest tone ink saving prints.
const INK_SAVING_DARKEST: f64 = 0.45;
/// The lightest tone a drawn area gets, so it stays apart from paper.
const LIGHTEST: f64 = 0.97;
/// The most the contrast is raised, so flat levels aren't pushed apart.
const MAX_GAIN: f64 = 2.5;
/// Shares of the image left out at each end when stretching tones.
const CLIP: f64 = 0.01;

/// The grey tones of one level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    /// The main colour axis apart from brightness (unit length).
    axis: [f64; 3],
    /// The tone mapped to black and the one mapped to white.
    low: f64,
    high: f64,
    darkest: f64,
}

fn luma(c: [f64; 3]) -> f64 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn unit(px: &[u8; 4]) -> [f64; 3] {
    [
        f64::from(px[0]) / 255.0,
        f64::from(px[1]) / 255.0,
        f64::from(px[2]) / 255.0,
    ]
}

fn is_paper(px: &[u8; 4]) -> bool {
    px[0] == 255 && px[1] == 255 && px[2] == 255
}

impl Tone {
    /// The tones of a level, from `sample` (the whole level, small, on
    /// white paper); `mode` must be grey.
    pub fn of(sample: &DecodedImage, mode: ColourMode) -> Self {
        let colours: Vec<[f64; 3]> = sample
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|&px| !is_paper(px))
            .map(unit)
            .collect();
        let chroma = |c: [f64; 3]| {
            let l = luma(c);
            [c[0] - l, c[1] - l, c[2] - l]
        };
        // The principal axis of the colours apart from brightness.
        let n = colours.len().max(1) as f64;
        let mean = colours.iter().fold([0.0; 3], |m, c| {
            let d = chroma(*c);
            [m[0] + d[0] / n, m[1] + d[1] / n, m[2] + d[2] / n]
        });
        let mut cov = [[0.0f64; 3]; 3];
        for c in &colours {
            let d = chroma(*c);
            let d = [d[0] - mean[0], d[1] - mean[1], d[2] - mean[2]];
            for (i, row) in cov.iter_mut().enumerate() {
                for (j, v) in row.iter_mut().enumerate() {
                    *v += d[i] * d[j] / n;
                }
            }
        }
        let mut axis = [0.577, 0.577, -0.577];
        for _ in 0..32 {
            let next = [0, 1, 2].map(|i| (0..3).map(|j| cov[i][j] * axis[j]).sum::<f64>());
            let len = next.iter().map(|v| v * v).sum::<f64>().sqrt();
            if len < 1e-12 {
                axis = [0.0; 3];
                break;
            }
            axis = next.map(|v| v / len);
        }
        // Turned so that more of it means lighter, not darker.
        let lum_mean = colours.iter().map(|c| luma(*c)).sum::<f64>() / n;
        let along = |c: [f64; 3]| {
            let d = chroma(c);
            d[0] * axis[0] + d[1] * axis[1] + d[2] * axis[2]
        };
        let a_mean = colours.iter().map(|c| along(*c)).sum::<f64>() / n;
        let corr: f64 = colours
            .iter()
            .map(|c| (luma(*c) - lum_mean) * (along(*c) - a_mean))
            .sum();
        if corr < 0.0 {
            axis = axis.map(|v| -v);
        }
        let mut tone = Self {
            axis,
            low: 0.0,
            high: 1.0,
            darkest: if mode == ColourMode::InkSaving {
                INK_SAVING_DARKEST
            } else {
                GREY_DARKEST
            },
        };
        let mut raw: Vec<f64> = colours.iter().map(|c| tone.raw(*c)).collect();
        if raw.len() >= 2 {
            raw.sort_by(f64::total_cmp);
            let at = |q: f64| raw[((raw.len() - 1) as f64 * q).round() as usize];
            let (low, high) = (at(CLIP), at(1.0 - CLIP));
            // Stretched to the full range, but by at most MAX_GAIN around
            // its middle.
            let mid = (low + high) / 2.0;
            let half = ((high - low) / 2.0).max(0.5 / MAX_GAIN);
            tone.low = mid - half;
            tone.high = mid + half;
        }
        tone
    }

    /// Brightness plus a share of the main colour contrast.
    fn raw(&self, c: [f64; 3]) -> f64 {
        let l = luma(c);
        let d = [c[0] - l, c[1] - l, c[2] - l];
        l + CHROMA_SHARE * (d[0] * self.axis[0] + d[1] * self.axis[1] + d[2] * self.axis[2])
    }

    /// The grey (0 black … 1 paper) of colour `c`.
    fn grey(&self, c: [f64; 3]) -> f64 {
        let t = ((self.raw(c) - self.low) / (self.high - self.low)).clamp(0.0, 1.0);
        self.darkest + (LIGHTEST - self.darkest) * t
    }

    /// `image` (on paper, opaque) turned grey; paper stays white.
    pub fn apply(&self, image: &mut DecodedImage) {
        for px in image.rgba.as_chunks_mut::<4>().0 {
            if is_paper(px) {
                continue;
            }
            let g = (self.grey(unit(px)) * 255.0).round() as u8;
            px[0] = g;
            px[1] = g;
            px[2] = g;
        }
    }
}

/// Whether every pixel of `image` is grey (red = green = blue).
pub fn is_grey(image: &DecodedImage) -> bool {
    image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| p[0] == p[1] && p[1] == p[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(colours: &[[u8; 3]]) -> DecodedImage {
        DecodedImage {
            width: colours.len() as u32,
            height: 1,
            rgba: colours
                .iter()
                .flat_map(|c| [c[0], c[1], c[2], 255])
                .collect(),
        }
    }

    fn greys(tone: &Tone, colours: &[[u8; 3]]) -> Vec<u8> {
        let mut i = image(colours);
        tone.apply(&mut i);
        assert!(is_grey(&i));
        i.rgba.chunks(4).map(|p| p[0]).collect()
    }

    // Red and green of the same brightness (Rec. 709).
    const RED: [u8; 3] = [200, 40, 40];
    const GREEN: [u8; 3] = [40, 90, 40];

    #[test]
    fn colours_of_equal_brightness_stay_apart() {
        let lum = |c: [u8; 3]| luma(unit(&[c[0], c[1], c[2], 255]));
        assert!(
            (lum(RED) - lum(GREEN)).abs() < 0.02,
            "the test colours match"
        );
        let level = [RED, GREEN, RED, GREEN, [90, 90, 90], [180, 180, 170]];
        let tone = Tone::of(&image(&level), ColourMode::Greyscale);
        let g = greys(&tone, &[RED, GREEN]);
        assert!(g[0].abs_diff(g[1]) > 40, "{g:?}");
    }

    #[test]
    fn light_stays_light_and_the_range_is_used() {
        let level: Vec<[u8; 3]> = (0..50)
            .map(|i| [20 + 4 * i, 25 + 4 * i, 15 + 4 * i])
            .collect();
        let tone = Tone::of(&image(&level), ColourMode::Greyscale);
        let g = greys(&tone, &[level[0], level[25], level[49]]);
        assert!(g[0] < g[1] && g[1] < g[2], "{g:?}");
        let (dark, light) = ((GREY_DARKEST * 255.0) as u8, (LIGHTEST * 255.0) as u8);
        assert!(g[0] <= dark + 25 && g[2] >= light - 25, "stretched: {g:?}");
        assert!(
            g[0] >= dark && g[2] <= light + 1,
            "lines stay visible: {g:?}"
        );
    }

    #[test]
    fn ink_saving_never_prints_dark() {
        let level = [[0, 0, 0], [30, 20, 20], [200, 200, 200]];
        let tone = Tone::of(&image(&level), ColourMode::InkSaving);
        let g = greys(&tone, &level);
        assert!(
            g.iter()
                .all(|&v| f64::from(v) >= INK_SAVING_DARKEST * 255.0 - 1.0),
            "{g:?}"
        );
    }

    #[test]
    fn paper_stays_white_and_flat_levels_are_not_pushed_apart() {
        let level = [[120, 120, 120], [121, 121, 121], [255, 255, 255]];
        let tone = Tone::of(&image(&level), ColourMode::Greyscale);
        let g = greys(&tone, &level);
        assert_eq!(g[2], 255);
        assert!(g[0].abs_diff(g[1]) <= 3, "{g:?}");
    }
}
