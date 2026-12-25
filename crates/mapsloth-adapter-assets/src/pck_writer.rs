//! Writer for `.dungeondraft_pack` files: Godot 3 PCK archives.

use std::io::{Result, Write};

/// A file for a PCK.
pub struct PckFile {
    /// Full path, e.g. `res://packs/FA30DD01/pack.json`.
    pub path: String,
    /// Content length in bytes.
    pub size: u64,
}

/// Magic, format, engine version, 16 reserved fields, file count.
const HEADER: u64 = 4 + 4 * 4 + 16 * 4 + 4;

/// The path as the file table has it: padded to four bytes.
fn padded(path: &str) -> Vec<u8> {
    let mut bytes = path.as_bytes().to_vec();
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    bytes
}

/// Writes the header and the file table (layout in [`crate::pck`]); the
/// files' contents follow, in order. The MD5
/// sums are left empty.
pub fn write_table(out: &mut impl Write, files: &[PckFile]) -> Result<()> {
    out.write_all(b"GDPC")?;
    // Format 1; the Godot version Dungeondraft is made with.
    for v in [1u32, 3, 1, 0] {
        out.write_all(&v.to_le_bytes())?;
    }
    out.write_all(&[0; 16 * 4])?;
    let count = u32::try_from(files.len()).map_err(std::io::Error::other)?;
    out.write_all(&count.to_le_bytes())?;
    let paths: Vec<Vec<u8>> = files.iter().map(|f| padded(&f.path)).collect();
    let table: u64 = paths.iter().map(|p| 4 + p.len() as u64 + 8 + 8 + 16).sum();
    let mut offset = HEADER + table;
    for (file, path) in files.iter().zip(&paths) {
        out.write_all(&(path.len() as u32).to_le_bytes())?;
        out.write_all(path)?;
        out.write_all(&offset.to_le_bytes())?;
        out.write_all(&file.size.to_le_bytes())?;
        out.write_all(&[0; 16])?;
        offset += file.size;
    }
    Ok(())
}
