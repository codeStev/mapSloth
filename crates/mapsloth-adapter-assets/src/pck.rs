//! Reader for Godot 3 PCK archives (`.dungeondraft_pack`): the file table
//! only. File contents are read later, directly at their offsets.

use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
};

use mapsloth_application::ports::AssetError;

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

/// Layout: magic `GDPC`, format version (1 = Godot 3), engine version
/// (3 × u32), 16 reserved u32, file count, then per file: path length, path
/// (zero-padded), offset (u64), size (u64), MD5 (16 bytes).
pub fn read_entries(path: &Path) -> Result<Vec<Entry>, AssetError> {
    let io = |e: std::io::Error| AssetError::Io(format!("{}: {e}", path.display()));
    let mut r = BufReader::new(File::open(path).map_err(io)?);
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
    r.seek(SeekFrom::Current(3 * 4 + 16 * 4)).map_err(io)?;
    let count = u32(&mut r).map_err(io)?;
    let mut entries = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let len = u32(&mut r).map_err(io)? as usize;
        let mut name = vec![0; len];
        r.read_exact(&mut name).map_err(io)?;
        let offset = u64(&mut r).map_err(io)?;
        let size = u64(&mut r).map_err(io)?;
        r.seek(SeekFrom::Current(16)).map_err(io)?;
        let path = String::from_utf8_lossy(&name)
            .trim_end_matches('\0')
            .to_string();
        entries.push(Entry { path, offset, size });
    }
    Ok(entries)
}
