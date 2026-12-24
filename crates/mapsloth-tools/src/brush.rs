//! What the brush tools (Terrain, Scatter, Liquid) share: the brush size
//! ([ and ], a slider), its outline at the cursor, and dabs along a stroke.

use mapsloth_application::settings::{MAX_BRUSH, MIN_BRUSH};
use mapsloth_domain::geometry::Point;
use mapsloth_plugin_api::{Handled, Shape, Style, ToolKey, ToolSettings, ToolView, Widget};

/// A brush's size and where its outline is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BrushSize {
    /// Radius in grid cells.
    pub radius: f64,
    /// The cursor over the map (grid units), if it is there.
    pub cursor: Option<Point>,
}

impl Default for BrushSize {
    fn default() -> Self {
        Self {
            radius: 2.0,
            cursor: None,
        }
    }
}

impl BrushSize {
    /// [ shrinks and ] grows the brush by 20 %.
    pub fn key(&mut self, key: ToolKey) -> Handled {
        let factor = match key {
            ToolKey::Char('[') => 0.8,
            ToolKey::Char(']') => 1.25,
            _ => return Handled::No,
        };
        self.radius = (self.radius * factor).clamp(MIN_BRUSH, MAX_BRUSH);
        Handled::Yes
    }

    /// The size widget for the tool panel (id `radius`), in the grid's unit.
    pub fn slider(&self, view: &ToolView) -> Widget {
        Widget::Number {
            id: "radius".into(),
            label: view.says("Brush radius ([ and ])", "Brush radius").into(),
            min: MIN_BRUSH,
            max: MAX_BRUSH,
            limit: MAX_BRUSH,
            value: self.radius,
            scale: view.scene.grid.cell_size,
            unit: format!("{} · {:.2} cells", crate::unit(view.scene), self.radius),
        }
    }

    /// Takes a slider value; `true` if it was the size slider.
    pub fn slid(&mut self, id: &str, value: f64) -> bool {
        if id != "radius" {
            return false;
        }
        self.radius = value.clamp(MIN_BRUSH, MAX_BRUSH);
        true
    }

    /// The outline at the cursor, or (e.g. while the slider is dragged)
    /// in the middle of the view.
    pub fn outline(&self, view: &ToolView) -> Shape {
        Shape::Circle {
            center: self.cursor.unwrap_or(view.camera.center),
            radius: self.radius,
            style: Style::Brush,
        }
    }

    /// Kept in the settings as `radius`.
    pub fn save(&self, settings: &mut ToolSettings) {
        settings.insert("radius".into(), self.radius.to_string());
    }

    /// Takes `radius` from the settings.
    pub fn restore(&mut self, settings: &ToolSettings) {
        if let Some(r) = settings
            .get("radius")
            .and_then(|r| r.parse::<f64>().ok())
            .filter(|r| r.is_finite())
        {
            self.radius = r.clamp(MIN_BRUSH, MAX_BRUSH);
        }
    }
}

/// Points from `from` (excluded) to `to`, at most `spacing` apart.
pub fn along(from: Point, to: Point, spacing: f64) -> Vec<Point> {
    let length = to.distance(from);
    let steps = (length / spacing).ceil().max(1.0) as usize;
    (1..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t)
        })
        .collect()
}

/// Entry `index` of `options`, if in range.
pub fn option<T: Copy>(options: &[T], settings: &ToolSettings, key: &str) -> Option<usize> {
    settings
        .get(key)
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|i| *i < options.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brackets_change_the_size_within_limits() {
        let mut b = BrushSize::default();
        assert_eq!(b.key(ToolKey::Char(']')), Handled::Yes);
        assert_eq!(b.radius, 2.5);
        for _ in 0..40 {
            b.key(ToolKey::Char('['));
        }
        assert_eq!(b.radius, MIN_BRUSH);
        assert_eq!(b.key(ToolKey::Char('x')), Handled::No);
    }

    #[test]
    fn a_stroke_gets_evenly_spaced_dabs_up_to_its_end() {
        let points = along(Point::new(0.0, 0.0), Point::new(1.0, 0.0), 0.25);
        assert_eq!(points.len(), 4);
        assert_eq!(points[3], Point::new(1.0, 0.0));
    }
}
