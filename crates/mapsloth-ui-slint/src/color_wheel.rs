//! The colour wheel next to the palette: pick any colour by hue and
//! saturation on the wheel, brightness on a slider, or as hex. Apply goes
//! through the palette's `pick-color`, so recolouring stays one undo step.

use mapsloth_session::domain::color::Color;
use slint::{ComponentHandle, Image, Model, Rgba8Pixel, SharedPixelBuffer, SharedString};

use crate::{MainWindow, Shared, State, action, edit, generated::PaletteState, intents::look};

/// Side of the wheel image in pixels (drawn at 200 px, sharp on HiDPI).
const SIDE: u32 = 400;

/// The colour of `color` the picker shows when nothing is picked yet.
const FALLBACK: Color = Color::rgb(0x8a, 0x6a, 0x4b);

/// Hue around the circle (0° pointing right, clockwise on screen),
/// saturation from the centre (0) to the rim (1), full value; transparent
/// outside, with a soft rim.
fn wheel_image() -> Image {
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(SIDE, SIDE);
    let r = f64::from(SIDE) / 2.0;
    for (i, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (
            (i as u32 % SIDE) as f64 + 0.5,
            (i as u32 / SIDE) as f64 + 0.5,
        );
        let (dx, dy) = (x - r, y - r);
        let distance = dx.hypot(dy);
        let alpha = (r - distance).clamp(0.0, 1.0);
        let c = Color::from_hsv(dy.atan2(dx).to_degrees(), (distance / r).min(1.0), 1.0);
        *pixel = Rgba8Pixel::new(c.r, c.g, c.b, (alpha * 255.0) as u8);
    }
    Image::from_rgba8(buffer)
}

/// Shows hue `h`, saturation `s` and value `v` in the picker.
fn show(ui: &MainWindow, h: f64, s: f64, v: f64) {
    let palette_state = ui.global::<PaletteState>();
    let c = Color::from_hsv(h, s, v);
    palette_state.set_hue(h as f32);
    palette_state.set_saturation(s as f32);
    palette_state.set_value(v as f32);
    palette_state.set_hex(c.to_hex().into());
    palette_state.set_picked(slint::Color::from_rgb_u8(c.r, c.g, c.b));
}

/// Parses `#rrggbb` or `rrggbb`.
fn parse(text: &str) -> Option<Color> {
    let text = text.trim();
    let hex = if text.starts_with('#') {
        text.to_string()
    } else {
        format!("#{text}")
    };
    Color::from_hex(&hex)
}

/// Marks the wheel when the current colour isn't one of the palette's.
pub fn show_current(ui: &MainWindow, color: Option<Color>) {
    let palette_state = ui.global::<PaletteState>();
    let hex = color.map(Color::to_hex).unwrap_or_default();
    let custom = color.is_some()
        && !palette_state
            .get_colors()
            .iter()
            .any(|p| p.hex == hex.as_str());
    palette_state.set_custom_current(custom);
    if let Some(c) = color.filter(|_| custom) {
        palette_state.set_custom_fill(slint::Color::from_argb_u8(c.a, c.r, c.g, c.b));
    }
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let palette_state = ui.global::<PaletteState>();
    palette_state.set_wheel_image(wheel_image());
    palette_state.on_opened(action(ui, state, |ui, s: &mut State| {
        let color = edit::one(look(ui, s, |session, view| session.palette_color(view)));
        let (h, sat, v) = color.unwrap_or(FALLBACK).to_hsv();
        show(ui, h, sat, v);
    }));
    let weak = ui.as_weak();
    palette_state.on_wheel_moved(move |x, y, size| {
        let Some(ui) = weak.upgrade() else { return };
        let r = f64::from(size) / 2.0;
        let (dx, dy) = (f64::from(x) - r, f64::from(y) - r);
        let hue = dy.atan2(dx).to_degrees().rem_euclid(360.0);
        let saturation = (dx.hypot(dy) / r).min(1.0);
        show(
            &ui,
            hue,
            saturation,
            f64::from(ui.global::<PaletteState>().get_value()),
        );
    });
    let weak = ui.as_weak();
    ui.global::<PaletteState>().on_value_changed(move |v| {
        let Some(ui) = weak.upgrade() else { return };
        let (h, s) = (
            ui.global::<PaletteState>().get_hue(),
            ui.global::<PaletteState>().get_saturation(),
        );
        show(&ui, f64::from(h), f64::from(s), f64::from(v));
    });
    let weak = ui.as_weak();
    ui.global::<PaletteState>()
        .on_hex_entered(move |text: SharedString| {
            let Some(ui) = weak.upgrade() else { return };
            match parse(&text) {
                Some(c) => {
                    let (h, s, v) = c.to_hsv();
                    show(&ui, h, s, v);
                }
                // Back to the colour picked last.
                None => {
                    let (h, s, v) = (
                        ui.global::<PaletteState>().get_hue(),
                        ui.global::<PaletteState>().get_saturation(),
                        ui.global::<PaletteState>().get_value(),
                    );
                    show(&ui, f64::from(h), f64::from(s), f64::from(v));
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parses_with_or_without_the_hash() {
        assert_eq!(parse(" 2f5d8a "), Color::from_hex("#2f5d8a"));
        assert_eq!(parse("#2F5D8A"), Color::from_hex("#2f5d8a"));
        assert_eq!(parse("blue"), None);
    }
}
