//! Reader for Godot 3 PCK archives (`.dungeondraft_pack`): the file table
//! only. File contents are read later, directly at their offsets.

use std::{
    io::{BufReader, Read},
    path::Path,
};

use mapsloth_application::ports::AssetError;

use crate::files::Files;

/// One file inside a PCK.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Full path, e.g. `res://packs/FA30DD01/pack.json`.
    pub path: String,
    /// Byte offset of the content in the PCK file.
    pub offset: u64,
    /// Content length in bytes.
    pub size: u64,
}

fn u32(r: &mut impl Read) -> std::io::Result<u32> {
    let mut b = [0; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn u64(r: &mut impl Read) -> std::io::Result<u64> {
    let mut b = [0; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

fn skip(r: &mut impl Read, bytes: u64) -> std::io::Result<()> {
    std::io::copy(&mut r.take(bytes), &mut std::io::sink()).map(|_| ())
}

/// Bytes of a file table entry besides its path: path length, offset,
/// size, MD5.
const MIN_ENTRY_BYTES: u64 = 4 + 8 + 8 + 16;

/// Layout: magic `GDPC`, format version (1 = Godot 3), engine version
/// (3 × u32), 16 reserved u32, file count, then per file: path length, path
/// (zero-padded), offset (u64), size (u64), MD5 (16 bytes).
pub fn read_entries(files: &Files, path: &Path) -> Result<Vec<Entry>, AssetError> {
    let io = |e: std::io::Error| AssetError::Io(format!("{}: {e}", path.display()));
    let damaged =
        |what: &str| AssetError::Invalid(format!("{} is damaged: {what}", path.display()));
    let (file, file_len) = files.open(path).map_err(io)?;
    let mut r = BufReader::new(file);
    let mut magic = [0; 4];
    r.read_exact(&mut magic).map_err(io)?;
    if &magic != b"GDPC" {
        return Err(AssetError::Invalid(format!(
            "{} is not a Godot pack",
            path.display()
        )));
    }
    let format = u32(&mut r).map_err(io)?;
    if format != 1 {
        return Err(AssetError::Invalid(format!(
            "unsupported pack format {format} (expected Godot 3)"
        )));
    }
    skip(&mut r, 3 * 4 + 16 * 4).map_err(io)?;
    let count = u32(&mut r).map_err(io)?;
    // Counts and lengths come from the file: never reserve more memory than
    // a file of this size can describe.
    if u64::from(count) * MIN_ENTRY_BYTES > file_len {
        return Err(damaged("its file table is longer than the file"));
    }
    let mut entries = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let len = u32(&mut r).map_err(io)?;
        if u64::from(len) > file_len {
            return Err(damaged("a file name is longer than the file"));
        }
        let mut name = vec![0; len as usize];
        r.read_exact(&mut name).map_err(io)?;
        let offset = u64(&mut r).map_err(io)?;
        let size = u64(&mut r).map_err(io)?;
        skip(&mut r, 16).map_err(io)?;
        let path = String::from_utf8_lossy(&name)
            .trim_end_matches('\0')
            .to_string();
        entries.push(Entry { path, offset, size });
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    /// A PCK header announcing `count` files, followed by `table`.
    fn pck(count: u32, table: &[u8]) -> tempfile::NamedTempFile {
        let mut bytes = b"GDPC".to_vec();
        for v in [1u32, 3, 2, 1] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        bytes.extend_from_slice(&[0; 64]);
        bytes.extend_from_slice(&count.to_le_bytes());
        bytes.extend_from_slice(table);
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(&bytes).unwrap();
        file
    }

    fn entry(path: &str, offset: u64, size: u64) -> Vec<u8> {
        let mut bytes = (path.len() as u32).to_le_bytes().to_vec();
        bytes.extend_from_slice(path.as_bytes());
        bytes.extend_from_slice(&offset.to_le_bytes());
        bytes.extend_from_slice(&size.to_le_bytes());
        bytes.extend_from_slice(&[0; 16]);
        bytes
    }

    #[test]
    fn reads_the_file_table() {
        let file = pck(1, &entry("res://a.png\0", 7, 9));
        let entries = read_entries(&Files::default(), file.path()).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, "res://a.png");
        assert_eq!((entries[0].offset, entries[0].size), (7, 9));
    }

    #[test]
    fn a_file_count_larger_than_the_file_is_rejected() {
        let file = pck(u32::MAX, &entry("res://a.png", 0, 0));
        assert!(matches!(
            read_entries(&Files::default(), file.path()),
            Err(AssetError::Invalid(_))
        ));
    }

    #[test]
    fn a_name_longer_than_the_file_is_rejected() {
        let mut table = u32::MAX.to_le_bytes().to_vec();
        table.extend_from_slice(&[0; 64]);
        let file = pck(1, &table);
        assert!(matches!(
            read_entries(&Files::default(), file.path()),
            Err(AssetError::Invalid(_))
        ));
    }
}
