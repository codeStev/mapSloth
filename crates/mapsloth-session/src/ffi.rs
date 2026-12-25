//! The session's contract for Kotlin (ADR-0101): UniFFI's view of the
//! domain, application and plugin-API types that the intents, events and
//! view state carry. `remote` declarations mirror a type of another crate
//! field by field; the compiler checks them against it, so they can't drift.
//! Ids, hashes and paths cross as text, indices as `u64`.

use std::{path::PathBuf, sync::Arc};

use mapsloth_application::{
    arrange::Arrange,
    map_size::Side,
    pack_builder::PackFormat,
    ports::{AssetFacets, AssetQuery, AssetSummary, DecodedImage, FacetCount, TagSet},
    print::{model::PointMm, paper::Paper},
    selection::SelectionColor,
    snap::SnapMode,
};
use mapsloth_domain::{
    color::Color,
    door::DoorSound,
    geometry::{Point, Rect},
    id::LayerId,
    scene::{ContentHash, GridKind, LayerKind},
};
use mapsloth_plugin_api::{
    AssetItem, Cursor, Drops, ListRow, Modifiers, Panel, PanelEvent, Picture, PointerKind,
    PointerPhase, Shape, Style, ToolKey, Widget,
};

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

/// A picture's pixels for Kotlin: `width * height * 4` bytes, RGBA.
#[derive(uniffi::Record)]
pub struct Pixels {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels, row by row.
    pub rgba: Vec<u8>,
}

uniffi::custom_type!(Picture, Pixels, {
    remote,
    lower: |picture| Pixels {
        width: picture.0.width,
        height: picture.0.height,
        rgba: picture.0.rgba.clone(),
    },
    try_lift: |p| Ok(Picture(Arc::new(DecodedImage {
        width: p.width,
        height: p.height,
        rgba: p.rgba,
    }))),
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
pub struct PointMm {
    pub x: f64,
    pub y: f64,
}

#[uniffi::remote(Record)]
pub struct Paper {
    pub width: f64,
    pub height: f64,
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

// A tool's panel (ADR-0036), shown by the Compose renderer.

#[uniffi::remote(Record)]
pub struct Panel {
    pub widgets: Vec<Widget>,
    pub selected_from: Option<usize>,
    pub footer_from: Option<usize>,
}

#[uniffi::remote(Enum)]
pub enum Widget {
    Caption(String),
    Hint(String),
    Menu {
        id: String,
        options: Vec<String>,
        selected: usize,
    },
    Slider {
        id: String,
        label: String,
        min: f64,
        max: f64,
        value: f64,
    },
    Number {
        id: String,
        label: String,
        min: f64,
        max: f64,
        limit: f64,
        value: f64,
        scale: f64,
        unit: String,
    },
    Button {
        id: String,
        label: String,
        enabled: bool,
    },
    TextField {
        id: String,
        label: String,
        value: String,
        placeholder: String,
        multiline: bool,
    },
    Assets {
        id: String,
        items: Vec<AssetItem>,
        empty: String,
        removable: bool,
        drops: Drops,
    },
    Image {
        picture: Picture,
        rotation: f64,
    },
    // `List` would hide Kotlin's own `List` inside the sealed class.
    #[uniffi(name = "Rows")]
    List {
        id: String,
        rows: Vec<ListRow>,
        empty: String,
    },
    Choice {
        id: String,
        label: String,
        options: Vec<String>,
        selected: usize,
    },
    Swatches {
        id: String,
        items: Vec<AssetItem>,
        removable: bool,
        drops: Drops,
    },
    Row(Vec<Widget>),
}

#[uniffi::remote(Record)]
pub struct ListRow {
    pub key: String,
    pub label: String,
    pub selected: bool,
}

#[uniffi::remote(Enum)]
pub enum Drops {
    None,
    Widget,
    Items,
}

#[uniffi::remote(Record)]
pub struct AssetItem {
    pub asset: Option<ContentHash>,
    pub caption: String,
    pub empty: String,
    pub selected: bool,
    pub color: Option<Color>,
    pub adds: bool,
}

/// The pack builder's files.
#[uniffi::remote(Enum)]
pub enum PackFormat {
    Sloth,
    Dungeondraft,
}

/// Grid snapping, as the UI sets it (the desktop's status bar, Android's
/// map corner).
#[uniffi::remote(Enum)]
pub enum SnapMode {
    Off,
    Cells,
    HalfCells,
    Centers,
}

// A tool's overlay, drawn by the Compose map (`Session::screen_overlay`).

#[uniffi::remote(Record)]
pub struct Rect {
    pub min: Point,
    pub max: Point,
}

#[uniffi::remote(Enum)]
pub enum Style {
    Draft,
    Next,
    Highlight,
    Warning,
    Notice,
    Brush,
    BrushEdge,
    Selection,
}

#[uniffi::remote(Enum)]
pub enum Shape {
    Line {
        points: Vec<Point>,
        closed: bool,
        style: Style,
    },
    Dots {
        points: Vec<Point>,
        style: Style,
    },
    Circle {
        center: Point,
        radius: f64,
        style: Style,
    },
    Rect {
        rect: Rect,
        style: Style,
    },
    Label {
        at: Point,
        text: String,
    },
    Handles {
        rect: Rect,
    },
    Guide {
        vertical: bool,
        at: f64,
    },
    Image {
        picture: Picture,
        at: Point,
        origin: Point,
        size: Point,
        rotation: f64,
    },
}

/// The selected objects' colour (the inspector's Colour row).
#[uniffi::remote(Enum)]
pub enum SelectionColor {
    Nothing,
    Mixed,
    One(Option<Color>),
}
