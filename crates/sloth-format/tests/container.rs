//! Round trips through the `.slothmap` container must be lossless (ADR-0020).

use std::io::Cursor;

use serde_json::Value;
use sloth_format::{
    FormatError, MapDocument, read_map, read_map_file,
    testing::{SUNKEN_TEMPLE, normalize},
    write_map, write_map_file,
};
use zip::{ZipWriter, write::SimpleFileOptions};

const FIXTURE: &str = SUNKEN_TEMPLE;

fn container(json: &str) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(&mut buf);
    zip.start_file("map.json", SimpleFileOptions::default())
        .unwrap();
    std::io::Write::write_all(&mut zip, json.as_bytes()).unwrap();
    zip.finish().unwrap();
    buf.into_inner()
}

#[test]
fn round_trip_keeps_every_field() {
    let doc = read_map(Cursor::new(container(FIXTURE))).unwrap();
    assert_eq!(doc.objects.len(), 2);
    assert_eq!(doc.walls.len(), 1, "walls are typed");
    assert!(
        doc.walls[0].extra.contains_key("oneWay"),
        "unknown wall fields kept"
    );
    assert!(doc.objects[0].extra.contains_key("colorMask"));

    let mut out = Cursor::new(Vec::new());
    write_map(&mut out, &doc).unwrap();
    let again = read_map(Cursor::new(out.into_inner())).unwrap();
    assert_eq!(again, doc);

    let original: Value = serde_json::from_str(FIXTURE).unwrap();
    assert_eq!(
        normalize(serde_json::to_value(&again).unwrap()),
        normalize(original)
    );
}

#[test]
fn unknown_keys_keep_their_order() {
    let doc = read_map(Cursor::new(container(FIXTURE))).unwrap();
    let keys: Vec<&str> = doc.extra.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "assetRefs",
            "ambient",
            "states",
            "triggers",
            "extensions",
            "com.example.topLevelFuture"
        ]
    );
}

#[test]
fn rejects_unsupported_major_version() {
    let json = FIXTURE.replace("\"1.2.0\"", "\"2.0.0\"");
    assert!(
        matches!(read_map(Cursor::new(container(&json))), Err(FormatError::UnsupportedVersion(v)) if v == "2.0.0")
    );
}

#[test]
fn rejects_container_without_manifest() {
    let mut buf = Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(&mut buf);
    zip.start_file("other.json", SimpleFileOptions::default())
        .unwrap();
    zip.finish().unwrap();
    assert!(matches!(
        read_map(Cursor::new(buf.into_inner())),
        Err(FormatError::MissingManifest("map.json"))
    ));
}

#[test]
fn rejects_non_zip() {
    assert!(matches!(
        read_map(Cursor::new(b"not a zip".to_vec())),
        Err(FormatError::Container(_))
    ));
}

#[test]
fn file_save_is_atomic_and_readable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("temple.slothmap");
    let doc: MapDocument = serde_json::from_str(FIXTURE).unwrap();
    write_map_file(&path, &doc).unwrap();
    assert_eq!(read_map_file(&path).unwrap(), doc);
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(
        leftovers,
        [std::ffi::OsString::from("temple.slothmap")],
        "no temporary file left behind"
    );
}
