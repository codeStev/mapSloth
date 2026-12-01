//! Godot's text forms of values inside Dungeondraft maps:
//! `Vector2( x, y )`, `PoolVector2Array( x, y, … )`,
//! `PoolByteArray( b, … )` and `aarrggbb` colors.

use mapsloth_domain::{color::Color, geometry::Point};

/// The numbers inside `Name( … )`.
fn numbers(text: &str) -> Vec<f64> {
    let inner = text
        .split_once('(')
        .and_then(|(_, rest)| rest.rsplit_once(')'))
        .map_or("", |(inside, _)| inside);
    inner
        .split(',')
        .filter_map(|n| n.trim().parse::<f64>().ok())
        .collect()
}

/// `Vector2( x, y )`.
pub fn vector(text: &str) -> Option<Point> {
    match numbers(text)[..] {
        [x, y] => Some(Point::new(x, y)),
        _ => None,
    }
}

/// `PoolVector2Array( x0, y0, x1, y1, … )`.
pub fn points(text: &str) -> Vec<Point> {
    numbers(text)
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[x, y]| Point::new(*x, *y))
        .collect()
}

/// `PoolByteArray( b0, b1, … )`.
pub fn bytes(text: &str) -> Vec<u8> {
    numbers(text)
        .into_iter()
        .map(|v| v.clamp(0.0, 255.0) as u8)
        .collect()
}

/// `aarrggbb` (Dungeondraft's color strings); alpha is kept.
pub fn color(text: &str) -> Option<Color> {
    let hex = text.trim_start_matches('#');
    if hex.len() != 8 || !hex.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some(Color {
        a: byte(0)?,
        r: byte(2)?,
        g: byte(4)?,
        b: byte(6)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn godot_values_parse() {
        assert_eq!(
            vector("Vector2( 3072, 2660.5 )"),
            Some(Point::new(3072.0, 2660.5))
        );
        assert_eq!(vector("Vector2( 1 )"), None);
        assert_eq!(
            points("PoolVector2Array( 0, 0, 256, 0, 256, 512 )"),
            [
                Point::new(0.0, 0.0),
                Point::new(256.0, 0.0),
                Point::new(256.0, 512.0)
            ]
        );
        assert!(points("PoolVector2Array(  )").is_empty());
        assert_eq!(bytes("PoolByteArray( 255, 0, 7 )"), [255, 0, 7]);
        assert_eq!(color("ffeccd8b"), Some(Color::rgb(0xec, 0xcd, 0x8b)));
        assert_eq!(color("7f000000").unwrap().a, 0x7f);
        assert_eq!(color("nope"), None);
    }
}
