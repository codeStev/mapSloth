//! Light sources: bright and dim radius, color, on or off, all around or
//! in a beam.

use crate::{
    color::Color,
    geometry::Point,
    id::{LevelId, LightId},
    opaque::Opaque,
};

/// A beam this wide (degrees) shines all around.
pub const FULL_CIRCLE: f64 = 360.0;

/// A light source.
#[derive(Debug, Clone, PartialEq)]
pub struct Light {
    /// Stable id.
    pub id: LightId,
    /// Center in grid units.
    pub position: Point,
    /// Radius of bright light, in grid units.
    pub bright: f64,
    /// Radius of dim light (≥ bright), in grid units.
    pub dim: f64,
    /// Light color.
    pub color: Color,
    /// 0.0 to 1.0.
    pub intensity: f64,
    /// Whether it's on.
    pub on: bool,
    /// Width of its beam in degrees, 360 = all around (ADR-0067).
    pub angle: f64,
    /// Where the beam points, in degrees clockwise from straight down (as
    /// Foundry turns lights); meaningless when it shines all around.
    pub rotation: f64,
    /// Levels it is on (empty = every level).
    pub levels: Vec<LevelId>,
    /// How it moves in VTTs that animate lights (ADR-0082); `None`: steady.
    pub animation: Option<LightAnimation>,
    /// File content not modeled by the domain (elevation, …).
    pub opaque: Opaque,
}

/// A light's animation (ADR-0082), as Foundry VTT has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightAnimation {
    /// What it does.
    pub kind: LightAnimationKind,
    /// How fast, 0 to 10.
    pub speed: u8,
    /// How strong, 1 to 10.
    pub intensity: u8,
}

impl LightAnimation {
    /// `kind` at middle speed and intensity (5, 5).
    pub fn new(kind: LightAnimationKind) -> Self {
        Self {
            kind,
            speed: 5,
            intensity: 5,
        }
    }

    /// Speed and intensity in their ranges (0–10, 1–10).
    pub fn clamped(self) -> Self {
        Self {
            speed: self.speed.min(10),
            intensity: self.intensity.clamp(1, 10),
            ..self
        }
    }
}

/// What an animated light does (ADR-0082); Foundry VTT's light animations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightAnimationKind {
    /// Torch.
    Flame,
    /// Flickering light.
    Torch,
    /// Pulse.
    Pulse,
    /// Pulsing wave.
    Wave,
    /// Chroma.
    Chroma,
    /// Swirling fog.
    Fog,
    /// Sunburst.
    Sunburst,
    /// Light dome.
    Dome,
    /// Mysterious emanation.
    Emanation,
    /// Hexa dome.
    Hexa,
    /// Ghostly light.
    Ghost,
    /// Energy field.
    Energy,
    /// Vortex.
    Vortex,
    /// Bewitching wave.
    Witchwave,
    /// Swirling rainbow.
    RainbowSwirl,
    /// Radial rainbow.
    RadialRainbow,
    /// Fairy light.
    Fairy,
    /// Force grid.
    Grid,
    /// Star light.
    Starlight,
    /// Smoke patch.
    SmokePatch,
    /// Revolving light.
    Revolving,
    /// Siren light.
    Siren,
    /// Sound-reactive pulse.
    ReactivePulse,
}

impl LightAnimationKind {
    /// Every kind, as listed for picking.
    pub const ALL: [Self; 23] = [
        Self::Flame,
        Self::Torch,
        Self::Pulse,
        Self::Wave,
        Self::Chroma,
        Self::Fog,
        Self::Sunburst,
        Self::Dome,
        Self::Emanation,
        Self::Hexa,
        Self::Ghost,
        Self::Energy,
        Self::Vortex,
        Self::Witchwave,
        Self::RainbowSwirl,
        Self::RadialRainbow,
        Self::Fairy,
        Self::Grid,
        Self::Starlight,
        Self::SmokePatch,
        Self::Revolving,
        Self::Siren,
        Self::ReactivePulse,
    ];

    /// Its name in the map format (Foundry's key).
    pub fn key(self) -> &'static str {
        match self {
            Self::Flame => "flame",
            Self::Torch => "torch",
            Self::Pulse => "pulse",
            Self::Wave => "wave",
            Self::Chroma => "chroma",
            Self::Fog => "fog",
            Self::Sunburst => "sunburst",
            Self::Dome => "dome",
            Self::Emanation => "emanation",
            Self::Hexa => "hexa",
            Self::Ghost => "ghost",
            Self::Energy => "energy",
            Self::Vortex => "vortex",
            Self::Witchwave => "witchwave",
            Self::RainbowSwirl => "rainbowswirl",
            Self::RadialRainbow => "radialrainbow",
            Self::Fairy => "fairy",
            Self::Grid => "grid",
            Self::Starlight => "starlight",
            Self::SmokePatch => "smokepatch",
            Self::Revolving => "revolving",
            Self::Siren => "siren",
            Self::ReactivePulse => "reactivepulse",
        }
    }

    /// Its name as shown (Foundry's).
    pub fn label(self) -> &'static str {
        match self {
            Self::Flame => "Torch",
            Self::Torch => "Flickering light",
            Self::Pulse => "Pulse",
            Self::Wave => "Pulsing wave",
            Self::Chroma => "Chroma",
            Self::Fog => "Swirling fog",
            Self::Sunburst => "Sunburst",
            Self::Dome => "Light dome",
            Self::Emanation => "Mysterious emanation",
            Self::Hexa => "Hexa dome",
            Self::Ghost => "Ghostly light",
            Self::Energy => "Energy field",
            Self::Vortex => "Vortex",
            Self::Witchwave => "Bewitching wave",
            Self::RainbowSwirl => "Swirling rainbow",
            Self::RadialRainbow => "Radial rainbow",
            Self::Fairy => "Fairy light",
            Self::Grid => "Force grid",
            Self::Starlight => "Star light",
            Self::SmokePatch => "Smoke patch",
            Self::Revolving => "Revolving light",
            Self::Siren => "Siren light",
            Self::ReactivePulse => "Sound-reactive pulse",
        }
    }

    /// The kind named `key` in the map format.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key() == key)
    }
}

impl Light {
    /// Sets its animation, replacing one from the file MapSloth doesn't
    /// know (ADR-0089).
    pub fn set_animation(&mut self, animation: Option<LightAnimation>) {
        self.animation = animation;
        self.opaque.forget(Self::ANIMATION);
    }

    /// The field name of [`Light::animation`] in [`Opaque::unknown`].
    pub const ANIMATION: &'static str = "animation";

    /// Whether it shines in one direction only (a beam narrower than all around).
    pub fn directional(&self) -> bool {
        self.angle < FULL_CIRCLE
    }

    /// The direction its beam's middle points to, as an angle in radians
    /// from the +x axis (y down, like the map).
    pub fn heading(&self) -> f64 {
        (self.rotation + 90.0).to_radians()
    }

    /// A warm torch-like light at `position`: bright 4, dim 8 cells (20 ft / 40 ft on a 5 ft grid).
    pub fn torch(id: LightId, position: Point) -> Self {
        Self {
            id,
            position,
            bright: 4.0,
            dim: 8.0,
            color: Color::rgb(0xff, 0xb0, 0x60),
            intensity: 0.8,
            on: true,
            angle: FULL_CIRCLE,
            rotation: 0.0,
            levels: Vec::new(),
            animation: None,
            opaque: Opaque::default(),
        }
    }
}
