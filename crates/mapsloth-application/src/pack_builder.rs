//! Building asset packs (ADR-0131): the pack being put together, and the
//! port that finds images for it and writes it.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use crate::{
    ports::{AssetError, DecodedImage},
    progress::Progress,
};

/// The kinds of assets a pack may hold: Dungeondraft's texture folders,
/// also the library's categories, with their names.
pub const CATEGORIES: [(&str, &str); 8] = [
    ("objects", "Objects"),
    ("patterns", "Patterns (floors)"),
    ("terrain", "Terrain"),
    ("walls", "Walls"),
    ("paths", "Paths"),
    ("portals", "Portals (doors, windows)"),
    ("lights", "Lights"),
    ("materials", "Materials"),
];

/// The tag of assets whose red parts take a colour (Dungeondraft's own).
pub const COLORABLE_TAG: &str = "Colorable";

/// The tag of assets that hang on walls.
pub const WALL_MOUNTED_TAG: &str = "Wall Mounted";

/// An image for a pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackAsset {
    /// The image file, or the pack it is in.
    pub file: PathBuf,
    /// Where the image starts in `file`; `None`: it is the whole file.
    pub offset: Option<u64>,
    /// Its length in bytes.
    pub size: u64,
    /// Display name.
    pub name: String,
    /// One of [`CATEGORIES`].
    pub category: String,
    /// Its tags.
    pub tags: Vec<String>,
}

impl PackAsset {
    /// Whether it has `tag`, in any case.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
    }

    /// Gives it `tag`, or takes it.
    pub fn set_tag(&mut self, tag: &str, on: bool) {
        if !on {
            self.tags.retain(|t| !t.eq_ignore_ascii_case(tag));
        } else if !self.has_tag(tag) {
            self.tags.push(tag.into());
        }
    }
}

/// What a pack's license says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackLicense {
    /// Short summary.
    pub text: String,
    /// The full text's page.
    pub url: String,
    /// Maps made with it may be sold.
    pub commercial_maps: bool,
    /// Maps exported to a VTT may show it, baked into the map's image.
    pub vtt_export_baked: bool,
    /// Its images may go into files that are shared, as they are.
    pub embed_in_shared_files: bool,
    /// The pack itself may be passed on.
    pub redistribution: bool,
}

impl Default for PackLicense {
    fn default() -> Self {
        Self {
            text: String::new(),
            url: String::new(),
            commercial_maps: false,
            vtt_export_baked: true,
            embed_in_shared_files: false,
            redistribution: false,
        }
    }
}

/// A pack being put together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackDraft {
    /// Stable id: later versions of the pack keep it.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Its version, e.g. `1.2`.
    pub version: String,
    /// Who made it.
    pub author: String,
    /// Its license.
    pub license: PackLicense,
    /// Its images.
    pub assets: Vec<PackAsset>,
    /// Tag set → its tags.
    pub tag_sets: BTreeMap<String, Vec<String>>,
}

impl PackDraft {
    /// An empty pack; its id is made from `random`: eight letters and
    /// digits, as Dungeondraft's.
    pub fn new(mut random: u128) -> Self {
        const DIGITS: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
        let id = (0..8)
            .map(|_| {
                let digit = DIGITS[(random % 36) as usize];
                random /= 36;
                char::from(digit)
            })
            .collect();
        Self {
            id,
            name: String::new(),
            version: "1".into(),
            author: String::new(),
            license: PackLicense::default(),
            assets: Vec::new(),
            tag_sets: BTreeMap::new(),
        }
    }

    /// Adds `found`, without the images it has already; how many came in.
    pub fn add(&mut self, found: Vec<PackAsset>) -> usize {
        let mut known: BTreeSet<(PathBuf, Option<u64>)> = self
            .assets
            .iter()
            .map(|a| (a.file.clone(), a.offset))
            .collect();
        let before = self.assets.len();
        self.assets.extend(
            found
                .into_iter()
                .filter(|a| known.insert((a.file.clone(), a.offset))),
        );
        self.assets.len() - before
    }
}

/// Tags as typed, separated by commas: trimmed, each once.
pub fn parse_tags(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in text.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        if !tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
            tags.push(tag.into());
        }
    }
    tags
}

/// A kind of pack file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackFormat {
    /// MapSloth's own; opens again for more work.
    Sloth,
    /// Dungeondraft's.
    Dungeondraft,
}

impl PackFormat {
    /// Its file extension.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Sloth => "slothpack",
            Self::Dungeondraft => "dungeondraft_pack",
        }
    }
}

/// Finds images for packs, reads own packs and writes them (implemented by
/// `mapsloth-adapter-assets`).
pub trait PackBuilder: Send + Sync {
    /// The images at `path` (an image, or a folder with its folders), with
    /// names, categories and tags guessed from their files and folders.
    fn images(&self, path: &Path) -> Result<Vec<PackAsset>, AssetError>;

    /// The `.slothpack` at `path`, to work on.
    fn open(&self, path: &Path) -> Result<PackDraft, AssetError>;

    /// Writes `draft` to `path`, which is replaced once the pack is
    /// complete. `progress(done, total)` is called image by image;
    /// stopped by it, what is at `path` stays.
    fn write(
        &self,
        draft: &PackDraft,
        path: &Path,
        format: PackFormat,
        progress: &mut Progress<'_>,
    ) -> Result<(), AssetError>;

    /// The image of `asset`, no side longer than `max_side`.
    fn picture(&self, asset: &PackAsset, max_side: u32) -> Result<DecodedImage, AssetError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(file: &str) -> PackAsset {
        PackAsset {
            file: file.into(),
            offset: None,
            size: 1,
            name: file.into(),
            category: "objects".into(),
            tags: vec!["Stone".into()],
        }
    }

    #[test]
    fn a_new_packs_id_is_one_for_dungeondraft() {
        let id = PackDraft::new(u128::MAX - 5).id;
        assert_eq!(id.len(), 8);
        assert!(
            id.chars()
                .all(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
        );
        assert_ne!(id, PackDraft::new(7).id);
    }

    #[test]
    fn an_image_is_in_a_pack_once() {
        let mut draft = PackDraft::new(1);
        assert_eq!(draft.add(vec![asset("a"), asset("b"), asset("a")]), 2);
        assert_eq!(draft.add(vec![asset("b"), asset("c")]), 1);
    }

    #[test]
    fn tags_are_typed_with_commas_and_kept_once() {
        assert_eq!(
            parse_tags(" Stone, old wood,,stone "),
            ["Stone", "old wood"]
        );
        let mut a = asset("a");
        a.set_tag(COLORABLE_TAG, true);
        a.set_tag("colorable", true);
        assert_eq!(a.tags, ["Stone", "Colorable"]);
        a.set_tag("COLORABLE", false);
        assert_eq!(a.tags, ["Stone"]);
    }
}
