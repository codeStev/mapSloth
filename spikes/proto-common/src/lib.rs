//! Toolkit-independent core of the UI prototypes (GTK4 vs. Slint): asset
//! index, background decoding, map state, OpenGL map renderer, metrics.

pub mod assets;
pub mod glmap;
pub mod map;
pub mod metrics;
pub mod thumbs;

/// Thumbnail size in the asset browser (physical px).
pub const THUMB_PX: u32 = 96;
