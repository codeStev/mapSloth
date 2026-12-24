//! Images read from remote packs, kept by content hash (ADR-0117), so what
//! was used once is there without the network. The least recently used go
//! once they take more than their limit.

use std::{
    fs::{self, File},
    io::Result,
    path::{Path, PathBuf},
    time::SystemTime,
};

use mapsloth_domain::scene::ContentHash;

/// What the kept images may take.
const LIMIT: u64 = 1 << 30;

pub struct ImageStore {
    dir: PathBuf,
    limit: u64,
}

impl ImageStore {
    /// The images kept in `dir` (made with the first one).
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, limit: LIMIT }
    }

    /// Image `hash`, if it is kept.
    pub fn get(&self, hash: &ContentHash) -> Option<Vec<u8>> {
        let path = self.dir.join(hash.as_str());
        let bytes = fs::read(&path).ok()?;
        // The time of the last use, by which the oldest go. If it can't be
        // set, the image only goes earlier.
        let _ = File::options()
            .append(true)
            .open(&path)
            .and_then(|f| f.set_modified(SystemTime::now()));
        Some(bytes)
    }

    /// Keeps image `hash`. Failing costs only reading it again.
    pub fn put(&self, hash: &ContentHash, bytes: &[u8]) {
        let _ = self.write(hash, bytes);
    }

    fn write(&self, hash: &ContentHash, bytes: &[u8]) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        // Renamed when complete: other threads and a crash see all or nothing.
        let mut part = tempfile::NamedTempFile::new_in(&self.dir)?;
        std::io::Write::write_all(&mut part, bytes)?;
        part.persist(self.dir.join(hash.as_str()))
            .map_err(|e| e.error)?;
        self.evict()
    }

    fn evict(&self) -> Result<()> {
        let mut kept = kept(&self.dir)?;
        let mut total: u64 = kept.iter().map(|(_, size, _)| size).sum();
        if total <= self.limit {
            return Ok(());
        }
        kept.sort();
        // Some room, so that not every new image has to make it.
        let goal = self.limit - self.limit / 8;
        for (_, size, path) in kept {
            if total <= goal {
                break;
            }
            // Another thread may have been first.
            let _ = fs::remove_file(path);
            total -= size;
        }
        Ok(())
    }
}

/// The files in `dir`: last use, size, path.
fn kept(dir: &Path) -> Result<Vec<(SystemTime, u64, PathBuf)>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        // Gone since the listing: another thread made room.
        let Ok(meta) = entry.metadata() else { continue };
        files.push((meta.modified()?, meta.len(), entry.path()));
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn hash(n: u8) -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", format!("{n:02x}").repeat(32))).unwrap()
    }

    #[test]
    fn the_least_recently_used_images_go_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = ImageStore {
            dir: dir.path().join("cache"),
            limit: 32,
        };
        assert_eq!(store.get(&hash(1)), None);
        for n in 1..=3 {
            store.put(&hash(n), &[n; 10]);
            let used = SystemTime::now() - Duration::from_secs(100 - u64::from(n));
            File::options()
                .append(true)
                .open(store.dir.join(hash(n).as_str()))
                .unwrap()
                .set_modified(used)
                .unwrap();
        }
        assert_eq!(store.get(&hash(1)), Some(vec![1; 10]), "used again");
        store.put(&hash(4), &[4; 10]);
        assert_eq!(store.get(&hash(2)), None);
        assert_eq!(store.get(&hash(3)), None);
        assert!(store.get(&hash(1)).is_some());
        assert!(store.get(&hash(4)).is_some());
    }
}
