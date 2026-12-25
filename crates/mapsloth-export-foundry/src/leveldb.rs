//! Writes a small LevelDB database, the format of Foundry's compendium
//! packs (ADR-0132): one log file with everything, which LevelDB reads in
//! when it opens the folder and tidies into tables itself.

/// Log files are cut into blocks of this size.
const BLOCK: usize = 32 * 1024;
/// Checksum, length and kind before each piece of a record.
const HEADER: usize = 7;

/// The manifest's and the log's file numbers, and the next free one.
const MANIFEST: u64 = 2;
const LOG: u64 = 3;
const NEXT: u64 = 4;

/// The files (name, content) of a database holding `entries` (keys and
/// values); they belong into a folder of their own.
pub fn files(entries: &[(String, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
    let manifest = format!("MANIFEST-{MANIFEST:06}");
    vec![
        ("CURRENT".into(), format!("{manifest}\n").into_bytes()),
        (manifest, log(&version(entries.len() as u64))),
        (format!("{LOG:06}.log"), log(&batch(entries))),
    ]
}

/// A batch of puts, numbered from 1.
fn batch(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = 1u64.to_le_bytes().to_vec();
    out.extend(
        u32::try_from(entries.len())
            .unwrap_or(u32::MAX)
            .to_le_bytes(),
    );
    for (key, value) in entries {
        out.push(1);
        bytes(&mut out, key.as_bytes());
        bytes(&mut out, value);
    }
    out
}

/// The manifest's one record: the key order and which files count.
fn version(last_sequence: u64) -> Vec<u8> {
    let mut out = vec![1];
    bytes(&mut out, b"leveldb.BytewiseComparator");
    // Log, previous log, next file, last sequence (none stored in tables).
    for (tag, number) in [(2, LOG), (9, 0), (3, NEXT), (4, last_sequence)] {
        out.push(tag);
        varint(&mut out, number);
    }
    out
}

fn bytes(out: &mut Vec<u8>, data: &[u8]) {
    varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

fn varint(out: &mut Vec<u8>, mut n: u64) {
    while n >= 0x80 {
        out.push((n & 0x7f) as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

/// `record` as a log file: split over blocks, each piece with a checksum.
fn log(record: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(record.len() + record.len() / BLOCK * HEADER + HEADER);
    let mut rest = record;
    let mut first = true;
    loop {
        let room = BLOCK - out.len() % BLOCK - HEADER;
        let (piece, after) = rest.split_at(rest.len().min(room));
        let last = after.is_empty();
        // Whole, first, middle, last.
        let kind = match (first, last) {
            (true, true) => 1,
            (true, false) => 2,
            (false, false) => 3,
            (false, true) => 4,
        };
        out.extend(checksum(kind, piece).to_le_bytes());
        out.extend(u16::try_from(piece.len()).unwrap_or(u16::MAX).to_le_bytes());
        out.push(kind);
        out.extend_from_slice(piece);
        if last {
            return out;
        }
        rest = after;
        first = false;
    }
}

/// The CRC-32C of a piece, masked as LevelDB stores it.
fn checksum(kind: u8, piece: &[u8]) -> u32 {
    let table = crc_table();
    let crc = [kind].iter().chain(piece).fold(!0u32, |crc, b| {
        (crc >> 8) ^ table[usize::from(crc as u8 ^ b)]
    });
    (!crc).rotate_right(15).wrapping_add(0xa282_ead8)
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0x82f6_3b78
            } else {
                crc >> 1
            };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_are_leveldbs() {
        // From LevelDB's own crc32c test: 32 zero bytes, unmasked 0x8a9136aa.
        let crc = |data: &[u8]| {
            let table = crc_table();
            !data.iter().fold(!0u32, |crc, b| {
                (crc >> 8) ^ table[usize::from(crc as u8 ^ b)]
            })
        };
        assert_eq!(crc(&[0; 32]), 0x8a91_36aa);
        assert_eq!(crc(&[0xff; 32]), 0x62a8_ab43);
    }

    #[test]
    fn a_long_record_goes_over_several_blocks() {
        let out = log(&vec![7; 2 * BLOCK]);
        let kinds = [out[6], out[BLOCK + 6], out[2 * BLOCK + 6]];
        assert_eq!(kinds, [2, 3, 4]);
        assert_eq!(out.len(), 2 * BLOCK + 3 * HEADER);
        // A record that fills its block exactly doesn't start another.
        assert_eq!(log(&vec![7; BLOCK - HEADER]).len(), BLOCK);
    }

    #[test]
    fn the_files_name_each_other() {
        let files = files(&[("!adventures!a".into(), b"{}".to_vec())]);
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["CURRENT", "MANIFEST-000002", "000003.log"]);
        assert_eq!(files[0].1, b"MANIFEST-000002\n");
        // Sequence 1, one put, the key, the value.
        let batch = b"\x01\0\0\0\0\0\0\0\x01\0\0\0\x01\x0d!adventures!a\x02{}";
        assert_eq!(&files[2].1[HEADER..], batch);
    }
}
