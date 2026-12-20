//! The session's contract for Kotlin (ADR-0101): UniFFI's view of the
//! domain, application and plugin-API types that the intents, events and
//! view state carry. `remote` declarations mirror a type of another crate
//! field by field; the compiler checks them against it, so they can't drift.
//! Ids, hashes and paths cross as text, indices as `u64`.

use std::path::PathBuf;

use mapsloth_application::{
    arrange::Arrange,
    map_size::Side,
    ports::{AssetFacets, AssetQuery, AssetSummary, FacetCount, TagSet},
};
use mapsloth_domain::{
    color::Color,
    door::DoorSound,
    geometry::Point,
    id::LayerId,
    scene::{ContentHash, GridKind, LayerKind},
};
use mapsloth_plugin_api::{Cursor, Modifiers, PanelEvent, PointerKind, PointerPhase, ToolKey};

/// Why a value from Kotlin isn't one.
#[derive(Debug)]
struct Invalid(String);

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Invalid {}

uniffi::custom_type!(usize, u64, {
    remote,
    lower: |n| n as u64,
    try_lift: |n| Ok(usize::try_from(n)?),
});

uniffi::custom_type!(char, String, {
    remote,
    lower: |c| c.to_string(),
    try_lift: |text| {
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => Ok(c),
            _ => Err(Invalid(format!("not one character: {text:?}")).into()),
        }
    },
});

uniffi::custom_type!(PathBuf, String, {
    remote,
    lower: |path| path.to_string_lossy().into_owned(),
    try_lift: |text| Ok(PathBuf::from(text)),
});

uniffi::custom_type!(ContentHash, String, {
    remote,
    lower: |hash| hash.as_str().to_string(),
    try_lift: |text| {
        ContentHash::parse(&text).ok_or_else(|| Invalid(format!("not a content hash: {text}")).into())
    },
});

uniffi::custom_type!(LayerId, String, {
    remote,
    lower: |id| format!("{:032x}", id.0),
    try_lift: |text| Ok(LayerId(u128::from_str_radix(&text, 16)?)),
});

#[uniffi::remote(Record)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[uniffi::remote(Record)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

#[uniffi::remote(Enum)]
pub enum GridKind {
    Square,
    HexRow,
    HexColumn,
    None,
}

#[uniffi::remote(Enum)]
pub enum LayerKind {
    Raster,
    Vector,
    Objects,
    Overhead,
    Gm,
}

#[uniffi::remote(Enum)]
pub enum DoorSound {
    FuturisticFast,
    FuturisticHydraulic,
    FuturisticForcefield,
    Industrial,
    IndustrialCreaky,
    Jail,
    JailCreaky,
    JailHeavy,
    MagicDoor,
    MagicWall,
    Metal,
    SlidingMetal,
    SlidingMetalHeavy,
    SlidingModern,
    SlidingWood,
    StoneBasic,
    StoneRocky,
    StoneSandy,
    WoodBasic,
    WoodCreaky,
    WoodHeavy,
}

#[uniffi::remote(Enum)]
pub enum Arrange {
    Backward,
    Forward,
    ToBack,
    ToFront,
}

#[uniffi::remote(Enum)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

#[uniffi::remote(Enum)]
pub enum Cursor {
    Default,
    Crosshair,
    Grab,
}

#[uniffi::remote(Enum)]
pub enum PointerKind {
    Mouse,
    Touch,
    Pen,
    Eraser,
}

#[uniffi::remote(Enum)]
pub enum PointerPhase {
    Press,
    Drag,
    Release,
    Hover,
}

#[uniffi::remote(Enum)]
pub enum ToolKey {
    Enter,
    Escape,
    Delete,
    Char(char),
}

#[uniffi::remote(Record)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

#[uniffi::remote(Enum)]
pub enum PanelEvent {
    Menu {
        id: String,
        index: usize,
    },
    Slider {
        id: String,
        value: f64,
    },
    SliderDone {
        id: String,
    },
    Button {
        id: String,
    },
    Text {
        id: String,
        text: String,
    },
    TextDone {
        id: String,
        text: String,
    },
    Remove {
        id: String,
        index: usize,
    },
    Drop {
        id: String,
        index: Option<usize>,
        asset: ContentHash,
    },
    ListPick {
        id: String,
        index: usize,
    },
}

#[uniffi::remote(Record)]
pub struct AssetSummary {
    pub hash: ContentHash,
    pub name: String,
    pub category: String,
    pub pack: String,
    pub width: u32,
    pub height: u32,
    pub colorable: bool,
    pub wall_mounted: bool,
    pub tintable: bool,
}

#[uniffi::remote(Record)]
pub struct AssetQuery {
    pub text: String,
    pub category: Option<String>,
    pub pack: Option<String>,
    pub tags: Vec<String>,
    pub offset: usize,
    pub limit: usize,
}

#[uniffi::remote(Record)]
pub struct FacetCount {
    pub value: String,
    pub label: String,
    pub count: usize,
}

#[uniffi::remote(Record)]
pub struct TagSet {
    pub name: String,
    pub count: usize,
    pub tags: Vec<FacetCount>,
}

#[uniffi::remote(Record)]
pub struct AssetFacets {
    pub categories: Vec<FacetCount>,
    pub packs: Vec<FacetCount>,
    pub tag_sets: Vec<TagSet>,
    pub tags: Vec<FacetCount>,
}
