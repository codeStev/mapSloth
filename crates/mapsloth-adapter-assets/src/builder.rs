//! Building packs (ADR-0131): finds images, reads own `.slothpack`s for
//! more work, and writes `.slothpack` and `.dungeondraft_pack` files.

use std::{
    collections::{BTreeMap, HashSet},
    io::{BufWriter, Cursor, Write},
    path::Path,
};

use mapsloth_application::{
    pack_builder::{COLORABLE_TAG, PackAsset, PackBuilder, PackDraft, PackFormat, PackLicense},
    ports::{AssetError, DecodedImage},
    progress::{Cancelled, Progress},
};
use serde_json::json;
use sloth_format::{
    FormatError, PackAllowsDto, PackAssetDto, PackAuthorDto, PackDocument, PackLicenseDto,
    PackOriginDto, SCHEMA_VERSION, write_pack_file,
};

use crate::{
    content_hash, decode_image,
    files::Files,
    pck_writer::{PckFile, write_table},
    sources::{self, Location, SourceAsset},
};

/// Builds packs from files on the device.
#[derive(Default)]
pub struct FilePackBuilder;

/// The categories of the format specification (`object`) for the texture
/// folders (`objects`) that name them otherwise.
const FORMAT_CATEGORIES: [(&str, &str); 7] = [
    ("objects", "object"),
    ("patterns", "pattern"),
    ("walls", "wall"),
    ("paths", "path"),
    ("portals", "portal"),
    ("lights", "light"),
    ("materials", "material"),
];

fn format_category(folder: &str) -> &str {
    FORMAT_CATEGORIES
        .iter()
        .find(|(f, _)| *f == folder)
        .map_or(folder, |(_, c)| c)
}

/// The texture folder for a category of the format specification. Doors
/// are portals there.
pub fn folder_of(category: &str) -> &str {
    if category == "door" {
        return "portals";
    }
    FORMAT_CATEGORIES
        .iter()
        .find(|(_, c)| *c == category)
        .map_or(category, |(f, _)| f)
}

fn read(asset: &PackAsset) -> Result<Vec<u8>, AssetError> {
    Location {
        file: asset.file.clone(),
        offset: asset.offset,
        size: asset.size,
    }
    .read(&Files::default())
    .map_err(|e| AssetError::Io(format!("{}: {e}", asset.file.display())))
}

fn draft_asset(asset: SourceAsset) -> PackAsset {
    PackAsset {
        file: asset.location.file,
        offset: asset.location.offset,
        size: asset.location.size,
        name: asset.name,
        category: asset.category,
        tags: asset.tags,
    }
}

/// `name` as a file name: letters, digits, spaces and `-` as they are,
/// spaces as `_`.
fn file_stem(name: &str) -> String {
    let stem: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if stem.is_empty() {
        "asset".into()
    } else {
        stem
    }
}

/// The texture path (without the extension) of each asset, none twice.
/// Patterns taking a colour lie in a `colorable` folder, as Dungeondraft
/// has it.
fn texture_paths(draft: &PackDraft) -> Vec<String> {
    let mut taken = HashSet::new();
    draft
        .assets
        .iter()
        .map(|a| {
            let folder = match a.category.as_str() {
                "patterns" if a.has_tag(COLORABLE_TAG) => "patterns/colorable",
                "patterns" => "patterns/normal",
                other => other,
            };
            let stem = format!("textures/{folder}/{}", file_stem(&a.name));
            let mut path = stem.clone();
            let mut n = 1;
            while !taken.insert(path.to_lowercase()) {
                n += 1;
                path = format!("{stem}_{n}");
            }
            path
        })
        .collect()
}

/// An image's file extension and size in pixels; an error names `asset`.
fn image_info(asset: &PackAsset, bytes: &[u8]) -> Result<(&'static str, u32, u32), AssetError> {
    let invalid = || AssetError::Invalid(format!("{} is not an image", asset.file.display()));
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| invalid())?;
    let format = reader.format().ok_or_else(invalid)?;
    let extension = format
        .extensions_str()
        .first()
        .copied()
        .ok_or_else(invalid)?;
    let (width, height) = reader.into_dimensions().map_err(|_| invalid())?;
    Ok((extension, width, height))
}

/// An asset ready to be written.
struct Ready {
    /// Its texture path with the extension.
    path: String,
    hash: String,
    extension: &'static str,
    width: u32,
    height: u32,
    size: u64,
}

/// Looks at every image once: they are read again when written, so that a
/// pack of any size needs the memory of one image.
fn look_at_all(
    draft: &PackDraft,
    progress: &mut dyn FnMut(usize) -> Result<(), Cancelled>,
) -> Result<Vec<Ready>, AssetError> {
    let paths = texture_paths(draft);
    let mut out = Vec::with_capacity(paths.len());
    for (n, (asset, path)) in draft.assets.iter().zip(paths).enumerate() {
        progress(n)?;
        let bytes = read(asset)?;
        let (extension, width, height) = image_info(asset, &bytes)?;
        out.push(Ready {
            path: format!("{path}.{extension}"),
            hash: content_hash(&bytes),
            extension,
            width,
            height,
            size: bytes.len() as u64,
        });
    }
    Ok(out)
}

/// Pixels per grid cell (Dungeondraft's convention).
const PX_PER_CELL: u32 = 256;

fn document(draft: &PackDraft, ready: &[Ready]) -> PackDocument {
    let license = &draft.license;
    let assets = draft
        .assets
        .iter()
        .zip(ready)
        .map(|(a, r)| {
            let cells = |px: u32| f64::from(px) / f64::from(PX_PER_CELL);
            let size = json!([cells(r.width), cells(r.height)]);
            PackAssetDto {
                hash: r.hash.clone(),
                file: format!("assets/{}.{}", r.hash, r.extension),
                name: a.name.clone(),
                category: format_category(&a.category).into(),
                tags: a.tags.clone(),
                px_per_cell: Some(PX_PER_CELL),
                origin: Some(PackOriginDto {
                    path: r.path.clone(),
                    extra: Default::default(),
                }),
                extra: std::iter::once(("sizeCells".to_string(), size)).collect(),
            }
        })
        .collect();
    PackDocument {
        schema_version: SCHEMA_VERSION.into(),
        id: draft.id.clone(),
        name: draft.name.clone(),
        version: draft.version.clone(),
        author: PackAuthorDto {
            name: draft.author.clone(),
            ..Default::default()
        },
        license: PackLicenseDto {
            text: license.text.clone(),
            url: (!license.url.is_empty()).then(|| license.url.clone()),
            allows: PackAllowsDto {
                commercial_maps: license.commercial_maps,
                vtt_export_baked: license.vtt_export_baked,
                embed_in_shared_files: license.embed_in_shared_files,
                redistribution: license.redistribution,
                ..Default::default()
            },
            ..Default::default()
        },
        default_px_per_cell: PX_PER_CELL,
        tag_sets: draft.tag_sets.clone(),
        assets,
        extra: Default::default(),
    }
}

fn format_error(e: FormatError) -> AssetError {
    match e {
        FormatError::Io(e) => AssetError::Io(e.to_string()),
        other => AssetError::Invalid(other.to_string()),
    }
}

/// The text files of a Dungeondraft pack: its `pack.json` (in the pack and
/// beside it, as Dungeondraft writes it), the tags, and what each wall
/// texture needs to be a wall.
fn dungeondraft_texts(draft: &PackDraft, ready: &[Ready]) -> Vec<(String, Vec<u8>)> {
    let root = format!("res://packs/{}", draft.id);
    let meta = json!({
        "name": draft.name,
        "id": draft.id,
        "version": draft.version,
        "author": draft.author,
        "keywords": [],
        "allow_3rd_party_mapping_software_to_read": true,
        "custom_color_overrides": {
            "enabled": false, "min_redness": 0.1, "min_saturation": 0, "red_tolerance": 0.04
        }
    });
    let meta = format!("{meta:#}").into_bytes();
    let mut tags: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (asset, r) in draft.assets.iter().zip(ready) {
        // Dungeondraft tags objects only.
        if asset.category == "objects" {
            for tag in &asset.tags {
                tags.entry(tag).or_default().push(&r.path);
            }
        }
    }
    let sets: BTreeMap<&str, &Vec<String>> = draft
        .tag_sets
        .iter()
        .map(|(name, tags)| (name.as_str(), tags))
        .collect();
    let tags = format!("{:#}", json!({ "tags": tags, "sets": sets })).into_bytes();
    let mut out = vec![
        (format!("{root}.json"), meta.clone()),
        (format!("{root}/pack.json"), meta),
        (format!("{root}/data/default.dungeondraft_tags"), tags),
    ];
    for (asset, r) in draft.assets.iter().zip(ready) {
        let stem = sources::without_extension(&r.path);
        if asset.category == "walls"
            && !stem.ends_with("_end")
            && let Some(name) = stem.rsplit('/').next()
        {
            let wall = json!({ "path": r.path, "color": "ffffff" });
            let file = format!("{root}/data/walls/{name}.dungeondraft_wall");
            out.push((file, format!("{wall:#}").into_bytes()));
        }
    }
    out
}

fn write_dungeondraft(
    draft: &PackDraft,
    path: &Path,
    ready: &[Ready],
    progress: &mut dyn FnMut(usize) -> Result<(), Cancelled>,
) -> Result<(), AssetError> {
    let io = |e: std::io::Error| AssetError::Io(format!("{}: {e}", path.display()));
    let texts = dungeondraft_texts(draft, ready);
    let mut files: Vec<PckFile> = texts
        .iter()
        .map(|(path, bytes)| PckFile {
            path: path.clone(),
            size: bytes.len() as u64,
        })
        .collect();
    files.extend(ready.iter().map(|r| PckFile {
        path: format!("res://packs/{}/{}", draft.id, r.path),
        size: r.size,
    }));
    let folder = path.parent().unwrap_or_else(|| Path::new("."));
    // Gone by itself if something fails.
    let mut file = tempfile::NamedTempFile::new_in(folder).map_err(io)?;
    let mut out = BufWriter::new(file.as_file_mut());
    write_table(&mut out, &files).map_err(io)?;
    for (_, bytes) in &texts {
        out.write_all(bytes).map_err(io)?;
    }
    for (n, (asset, r)) in draft.assets.iter().zip(ready).enumerate() {
        progress(n)?;
        out.write_all(&unchanged(asset, r)?).map_err(io)?;
    }
    out.flush().map_err(io)?;
    drop(out);
    file.as_file().sync_all().map_err(io)?;
    file.persist(path).map_err(|e| io(e.error))?;
    Ok(())
}

/// The bytes of `asset`, if they are still the ones looked at.
fn unchanged(asset: &PackAsset, ready: &Ready) -> Result<Vec<u8>, AssetError> {
    let bytes = read(asset)?;
    if content_hash(&bytes) == ready.hash {
        Ok(bytes)
    } else {
        Err(AssetError::Io(format!(
            "{} changed while the pack was written",
            asset.file.display()
        )))
    }
}

impl PackBuilder for FilePackBuilder {
    fn images(&self, path: &Path) -> Result<Vec<PackAsset>, AssetError> {
        Ok(sources::images_for_pack(path)?
            .into_iter()
            .map(draft_asset)
            .collect())
    }

    fn open(&self, path: &Path) -> Result<PackDraft, AssetError> {
        let (doc, assets) = sources::read_slothpack(&Files::default(), path)?;
        let allows = &doc.license.allows;
        Ok(PackDraft {
            license: PackLicense {
                commercial_maps: allows.commercial_maps,
                vtt_export_baked: allows.vtt_export_baked,
                embed_in_shared_files: allows.embed_in_shared_files,
                redistribution: allows.redistribution,
                text: doc.license.text,
                url: doc.license.url.unwrap_or_default(),
            },
            id: doc.id,
            name: doc.name,
            version: doc.version,
            author: doc.author.name,
            assets: assets.into_iter().map(draft_asset).collect(),
            tag_sets: doc.tag_sets,
        })
    }

    fn write(
        &self,
        draft: &PackDraft,
        path: &Path,
        format: PackFormat,
        progress: &mut Progress<'_>,
    ) -> Result<(), AssetError> {
        let count = draft.assets.len();
        let ready = look_at_all(draft, &mut |n| progress(n, 2 * count))?;
        let mut writing = |n| progress(count + n, 2 * count);
        match format {
            PackFormat::Dungeondraft => write_dungeondraft(draft, path, &ready, &mut writing),
            PackFormat::Sloth => {
                let mut stopped = false;
                let written = write_pack_file(path, &document(draft, &ready), |n| {
                    writing(n).map_err(|e| {
                        stopped = true;
                        FormatError::Io(std::io::Error::other(e))
                    })?;
                    unchanged(&draft.assets[n], &ready[n])
                        .map_err(|e| FormatError::Io(std::io::Error::other(e.to_string())))
                });
                match written {
                    Err(_) if stopped => Err(AssetError::Cancelled),
                    written => written.map_err(format_error),
                }
            }
        }
    }

    fn picture(&self, asset: &PackAsset, max_side: u32) -> Result<DecodedImage, AssetError> {
        decode_image(&read(asset)?, max_side)
    }
}
