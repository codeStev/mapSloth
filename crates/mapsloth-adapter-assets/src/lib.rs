//! Driven adapter: content-addressed asset store, catalog and pack importers.
//!
//! Packs are indexed in place: the SQLite index records each asset's content
//! hash, size, names, tags and where its bytes are; nothing is copied
//! (ADR-0009, ADR-0023).

mod builder;
mod cache;
mod files;
mod index;
mod pck;
mod pck_writer;
mod runs;
mod sources;

use std::{
    io::Cursor,
    path::Path,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub use builder::FilePackBuilder;
use cache::ImageStore;
pub use files::{Files, RemoteFiles};
use mapsloth_application::{
    ports::{
        AssetError, AssetFacets, AssetImages, AssetLibrary, AssetLocation, AssetQuery,
        AssetSummary, DecodedImage, ImportReport, PackInfo,
    },
    progress::Progress,
};
use mapsloth_domain::scene::ContentHash;
use rusqlite::Connection;
use sha2::{Digest, Sha256};

/// The asset library stored in a directory (`index.sqlite`).
pub struct SqliteAssetLibrary {
    conn: Connection,
    files: Files,
    kept: ImageStore,
}

impl SqliteAssetLibrary {
    /// Opens the library in `dir`, creating it if needed.
    pub fn open(dir: &Path) -> Result<Self, AssetError> {
        Self::open_with(dir, Files::default())
    }

    /// Opens the library in `dir`, whose packs are read from `files`.
    pub fn open_with(dir: &Path, files: Files) -> Result<Self, AssetError> {
        std::fs::create_dir_all(dir)
            .map_err(|e| AssetError::Io(format!("{}: {e}", dir.display())))?;
        let mut conn = index::open(&dir.join("index.sqlite"))?;
        // Indexes made before tag sets were stored: read them from the packs
        // once (a pack that is gone stays without sets until re-imported).
        for (id, source) in index::packs_missing_tag_sets(&conn)? {
            let sets =
                sources::dungeondraft_tag_sets(&files, Path::new(&source)).unwrap_or_default();
            index::store_tag_sets(&mut conn, &id, &sets)?;
        }
        Ok(Self {
            conn,
            files,
            kept: ImageStore::new(dir.join("cache")),
        })
    }
}

/// How often progress is told: packs on a network share are slow to read.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// Hashes and measures every asset on several threads. Assets that aren't
/// decodable images are skipped. `progress(done, total)` runs on the calling
/// thread and may stop it.
fn hash_assets(
    files: &Files,
    assets: Vec<sources::SourceAsset>,
    progress: &mut Progress<'_>,
) -> Result<Vec<index::Row>, AssetError> {
    let total = assets.len();
    let workers = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(4, 16);
    let runs = &runs::runs(assets);
    let next = &AtomicUsize::new(0);
    let (tx, rx) = mpsc::channel::<Result<Option<index::Row>, AssetError>>();
    let mut rows = Vec::with_capacity(total);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let tx = tx.clone();
            scope.spawn(move || {
                // The next run in the file's order, whoever is free.
                while let Some(run) = runs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let bytes = match run.read(files) {
                        Ok(bytes) => bytes,
                        Err(e) => {
                            let failed = format!("{}: {e}", run.file().display());
                            let _ = tx.send(Err(AssetError::Io(failed)));
                            return;
                        }
                    };
                    for (asset, bytes) in run.parts(&bytes) {
                        if tx.send(Ok(measure(asset, bytes))).is_err() {
                            return;
                        }
                    }
                }
            });
        }
        drop(tx);
        progress(0, total)?;
        let mut told = Instant::now();
        let mut done = 0;
        for row in rx {
            done += 1;
            if done == total || told.elapsed() >= PROGRESS_EVERY {
                told = Instant::now();
                progress(done, total)?;
            }
            if let Some(row) = row? {
                rows.push(row);
            }
        }
        Ok::<(), AssetError>(())
    })?;
    rows.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(rows)
}

/// How maps and packs name an image: `sha256-…`.
fn content_hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("sha256-{hex}")
}

/// Hash and pixel size of one asset; `None` if it isn't a readable image.
fn measure(asset: &sources::SourceAsset, bytes: &[u8]) -> Option<index::Row> {
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let format = reader.format()?.extensions_str().first()?.to_string();
    let (width, height) = reader.into_dimensions().ok()?;
    let hash = content_hash(bytes);
    Some(index::Row {
        hash,
        format,
        width,
        height,
        path: asset.path.clone(),
        name: asset.name.clone(),
        category: asset.category.clone(),
        tags: asset.tags.clone(),
        location: asset.location.clone(),
    })
}

impl AssetLibrary for SqliteAssetLibrary {
    fn import(
        &mut self,
        source: &Path,
        progress: &mut Progress<'_>,
    ) -> Result<ImportReport, AssetError> {
        let scanned = sources::scan(&self.files, source)?;
        let source_path = source
            .canonicalize()
            .unwrap_or_else(|_| source.to_path_buf());
        let mut pack = PackInfo {
            id: scanned.id.clone(),
            name: scanned.name.clone(),
            version: scanned.version.clone(),
            author: scanned.author.clone(),
            assets: scanned.assets.len(),
            source: source_path.clone(),
        };
        // One's own packs change without a new version, and their images
        // move in the file.
        let own = sources::is_slothpack(source);
        let unchanged = !own
            && index::pack_version(&self.conn, &pack.id)?.is_some_and(|(version, src)| {
                version == pack.version && Path::new(&src) == source_path
            });
        if unchanged {
            return Ok(ImportReport {
                pack,
                new_assets: 0,
                already_imported: true,
            });
        }
        let rows = hash_assets(&self.files, scanned.assets, progress)?;
        pack.assets = rows.len();
        let new_assets = index::store_pack(
            &mut self.conn,
            &pack,
            scanned.kind,
            &rows,
            &scanned.tag_sets,
        )?;
        Ok(ImportReport {
            pack,
            new_assets,
            already_imported: false,
        })
    }

    fn packs(&self) -> Result<Vec<PackInfo>, AssetError> {
        index::packs(&self.conn)
    }

    fn find(&self, pack: &str, path: &str) -> Result<Option<ContentHash>, AssetError> {
        index::find(&self.conn, pack, path)
    }

    fn wall_end(&self, hash: &ContentHash) -> Result<Option<ContentHash>, AssetError> {
        index::wall_end(&self.conn, hash)
    }

    fn denies_third_party(&self, source: &Path) -> Result<Option<String>, AssetError> {
        let single = source.is_file() || files::address(source).is_some();
        if single && !sources::is_slothpack(source) {
            sources::dungeondraft_denies_third_party(&self.files, source)
        } else {
            Ok(None)
        }
    }

    fn search(&self, query: &AssetQuery) -> Result<Vec<AssetSummary>, AssetError> {
        index::search(&self.conn, query)
    }

    fn count(&self, query: &AssetQuery) -> Result<usize, AssetError> {
        index::count(&self.conn, query)
    }

    fn facets(&self, query: &AssetQuery) -> Result<AssetFacets, AssetError> {
        index::facets(&self.conn, query)
    }

    fn asset(&self, hash: &ContentHash) -> Result<Option<AssetSummary>, AssetError> {
        index::asset(&self.conn, hash)
    }

    fn read(&self, hash: &ContentHash) -> Result<Vec<u8>, AssetError> {
        read_asset(
            &self.files,
            &self.kept,
            &index::locations(&self.conn, hash)?,
            hash,
        )
    }

    fn locations(&self, hash: &ContentHash) -> Result<Vec<AssetLocation>, AssetError> {
        index::file_locations(&self.conn, hash)
    }
}

/// Reads `hash` from the first of its locations that can be read; from a
/// remote file only once, then from `kept`.
fn read_asset(
    files: &Files,
    kept: &ImageStore,
    locations: &[(String, sources::Location)],
    hash: &ContentHash,
) -> Result<Vec<u8>, AssetError> {
    let remote = |l: &sources::Location| files::address(&l.file).is_some();
    if locations.iter().any(|(_, l)| remote(l))
        && let Some(bytes) = kept.get(hash)
    {
        return Ok(bytes);
    }
    let (mut missing, mut unreadable) = (None, None);
    for (pack, location) in locations {
        match location.read(files) {
            Ok(bytes) => {
                if remote(location) {
                    kept.put(hash, &bytes);
                }
                return Ok(bytes);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                missing.get_or_insert(AssetError::SourceMissing {
                    pack: pack.clone(),
                    path: location.file.clone(),
                });
            }
            // A share may be offline while another copy is at hand.
            Err(e) => {
                unreadable
                    .get_or_insert(AssetError::Io(format!("{}: {e}", location.file.display())));
            }
        }
    }
    Err(unreadable
        .or(missing)
        .unwrap_or_else(|| AssetError::UnknownAsset(hash.clone())))
}

/// Longest side of an asset image that is decoded at all, the bake's
/// limit too (ADR-0027). Pack images are foreign input: the size check
/// happens on the header, before any pixels are allocated.
pub const MAX_IMAGE_SIDE: u32 = 16_384;

/// Decodes `bytes` with strict size limits (the `image` crate's own memory
/// limit is a hint some decoders ignore).
fn decode(bytes: &[u8]) -> image::ImageResult<image::DynamicImage> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    reader.limits(limits);
    reader.decode()
}

/// Decodes assets of the library in `dir`; safe to share between threads.
/// Holds its own index connection, used only to look up locations.
pub struct AssetImageDecoder {
    conn: Mutex<Connection>,
    files: Files,
    kept: ImageStore,
}

impl AssetImageDecoder {
    /// Opens the library in `dir` for decoding.
    pub fn open(dir: &Path) -> Result<Self, AssetError> {
        Self::open_with(dir, Files::default())
    }

    /// Opens the library in `dir`, whose packs are read from `files`.
    pub fn open_with(dir: &Path, files: Files) -> Result<Self, AssetError> {
        Ok(Self {
            files,
            kept: ImageStore::new(dir.join("cache")),
            conn: Mutex::new(index::open(&dir.join("index.sqlite"))?),
        })
    }
}

impl AssetImages for AssetImageDecoder {
    fn decode(&self, hash: &ContentHash, max_side: u32) -> Result<DecodedImage, AssetError> {
        // A decode that panicked on another thread leaves the connection
        // usable (it is only read here): don't fail every later decode.
        let conn = self.conn.lock().unwrap_or_else(PoisonError::into_inner);
        let locations = index::locations(&conn, hash)?;
        drop(conn);
        let bytes = read_asset(&self.files, &self.kept, &locations, hash)?;
        decode_image(&bytes, max_side).map_err(|e| match e {
            AssetError::Invalid(e) => AssetError::Invalid(format!("{}: {e}", hash.as_str())),
            other => other,
        })
    }
}

/// The pixels of an image file, downscaled so neither side exceeds
/// `max_side`.
fn decode_image(bytes: &[u8], max_side: u32) -> Result<DecodedImage, AssetError> {
    let mut image = decode(bytes).map_err(|e| AssetError::Invalid(e.to_string()))?;
    if image.width().max(image.height()) > max_side {
        image = image.thumbnail(max_side, max_side);
    }
    let rgba = image.to_rgba8();
    Ok(DecodedImage {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CRC-32 as PNG chunks use it.
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    /// A 1 × 1 PNG whose header claims `width` × `height`.
    fn png_claiming(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbaImage::new(1, 1)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        // Signature (8), IHDR length (4), "IHDR" (4), then width and height.
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        let crc = crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        bytes
    }

    #[test]
    fn images_beyond_the_size_limit_are_refused_from_their_header() {
        assert!(decode(&png_claiming(1, 1)).is_ok());
        let error = decode(&png_claiming(MAX_IMAGE_SIDE + 1, 4)).unwrap_err();
        assert!(
            matches!(error, image::ImageError::Limits(_)),
            "refused for its size, not as broken data: {error}"
        );
    }
}
