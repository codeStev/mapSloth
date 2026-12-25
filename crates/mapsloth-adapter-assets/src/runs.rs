//! Assets that lie next to each other in a pack, read together (ADR-0136):
//! over a network each request has its price, and a hard disk reads fastest
//! in order.

use std::{io::Result, path::Path};

use crate::{
    files::{AT_ONCE, Files},
    sources::{Location, SourceAsset},
};

/// Assets read at once, in the file's order; never empty.
pub struct Run {
    assets: Vec<SourceAsset>,
    /// What to read.
    span: Location,
}

fn start(l: &Location) -> u64 {
    l.offset.unwrap_or(0)
}

/// Sorts `assets` by where they are and puts neighbours together.
pub fn runs(mut assets: Vec<SourceAsset>) -> Vec<Run> {
    assets.sort_by(|a, b| {
        let (a, b) = (&a.location, &b.location);
        (&a.file, start(a)).cmp(&(&b.file, start(b)))
    });
    let mut runs: Vec<Run> = Vec::new();
    for asset in assets {
        match runs
            .last_mut()
            .and_then(|run| Some((run.with(&asset)?, run)))
        {
            Some((size, run)) => {
                run.span.size = size;
                run.assets.push(asset);
            }
            None => runs.push(Run {
                span: asset.location.clone(),
                assets: vec![asset],
            }),
        }
    }
    runs
}

impl Run {
    /// How much there is to read with `asset` too; `None` if it doesn't
    /// belong to this run. Sizes come from the pack and may be nonsense.
    fn with(&self, asset: &SourceAsset) -> Option<u64> {
        let (span, new) = (&self.span, &asset.location);
        if span.offset.is_none() || new.offset.is_none() || span.file != new.file {
            return None;
        }
        let end = start(new).checked_add(new.size)?;
        let size = span.size.max(end - start(span));
        (size <= AT_ONCE).then_some(size)
    }

    /// The file it is in.
    pub fn file(&self) -> &Path {
        &self.span.file
    }

    /// Reads all of it.
    pub fn read(&self, files: &Files) -> Result<Vec<u8>> {
        self.span.read(files)
    }

    /// The assets with their part of `bytes`, which [`Run::read`] gave.
    pub fn parts<'a>(
        &'a self,
        bytes: &'a [u8],
    ) -> impl Iterator<Item = (&'a SourceAsset, &'a [u8])> {
        self.assets.iter().map(|asset| {
            let from = (start(&asset.location) - start(&self.span)) as usize;
            (asset, &bytes[from..from + asset.location.size as usize])
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn asset(file: &str, offset: Option<u64>, size: u64) -> SourceAsset {
        SourceAsset {
            path: format!("{offset:?}"),
            name: String::new(),
            category: String::new(),
            tags: Vec::new(),
            location: Location {
                file: PathBuf::from(file),
                offset,
                size,
            },
        }
    }

    /// Start, length and number of assets of each run.
    fn spans(assets: Vec<SourceAsset>) -> Vec<(u64, u64, usize)> {
        let span = |r: &Run| (start(&r.span), r.span.size, r.assets.len());
        runs(assets).iter().map(span).collect()
    }

    #[test]
    fn neighbours_are_read_together_in_the_file_s_order() {
        let assets = [(500, 100), (0, 100), (120, 80), (AT_ONCE, 10)];
        let assets = assets.map(|(at, size)| asset("a", Some(at), size));
        assert_eq!(spans(assets.into()), [(0, 600, 3), (AT_ONCE, 10, 1)]);
    }

    #[test]
    fn large_assets_other_files_and_nonsense_stay_alone() {
        let large = AT_ONCE + 1;
        let assets = vec![
            asset("a", Some(0), 10),
            asset("a", Some(10), large),
            asset("a", Some(20), u64::MAX),
            asset("b", Some(0), 10),
            asset("c", None, 10),
            asset("d", None, 10),
        ];
        let alone = [
            (0, 10),
            (10, large),
            (20, u64::MAX),
            (0, 10),
            (0, 10),
            (0, 10),
        ];
        assert_eq!(spans(assets), alone.map(|(at, size)| (at, size, 1)));
    }

    #[test]
    fn each_asset_gets_its_bytes_also_where_they_overlap() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pack");
        std::fs::write(&file, "0123456789").unwrap();
        let name = file.to_str().unwrap();
        let assets = [(2, 6), (3, 2), (8, 2)].map(|(at, size)| asset(name, Some(at), size));
        let runs = runs(assets.into());
        let bytes = runs[0].read(&Files::default()).unwrap();
        let parts: Vec<_> = runs[0].parts(&bytes).map(|(_, part)| part).collect();
        assert_eq!(parts, [&b"234567"[..], b"34", b"89"]);
    }
}
