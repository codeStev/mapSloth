//! `SqliteAssetLibrary` against synthetic packs written by the tests
//! (never purchased packs).

use std::{
    collections::HashMap,
    io::Cursor,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use image::{ImageFormat, Rgba, RgbaImage};
use mapsloth_adapter_assets::{AssetImageDecoder, Files, RemoteFiles, SqliteAssetLibrary};
use mapsloth_application::{
    ports::{AssetError, AssetImages, AssetLibrary, AssetQuery, FacetCount},
    progress::{Cancelled, unwatched},
    testing::asset_library_contract,
};
use mapsloth_domain::scene::ContentHash;
use sha2::{Digest, Sha256};

fn png(w: u32, h: u32, shade: u8) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    RgbaImage::from_pixel(w, h, Rgba([shade, 80, 40, 255]))
        .write_to(&mut bytes, ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

fn hash_of(bytes: &[u8]) -> ContentHash {
    let hex: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    ContentHash::parse(&format!("sha256-{hex}")).unwrap()
}

/// Writes a Godot 3 PCK (format 1) with the given files.
fn write_pck(path: &Path, files: &[(String, Vec<u8>)]) {
    let mut table = Vec::new();
    let header_len = 4 + 4 * 4 + 16 * 4 + 4;
    let table_len: usize = files.iter().map(|(p, _)| 4 + p.len() + 8 + 8 + 16).sum();
    let mut offset = (header_len + table_len) as u64;
    let mut data = Vec::new();
    for (p, bytes) in files {
        table.extend_from_slice(&(p.len() as u32).to_le_bytes());
        table.extend_from_slice(p.as_bytes());
        table.extend_from_slice(&offset.to_le_bytes());
        table.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        table.extend_from_slice(&[0; 16]);
        offset += bytes.len() as u64;
        data.extend_from_slice(bytes);
    }
    let mut out = b"GDPC".to_vec();
    for v in [1u32, 3, 2, 1] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&[0; 64]);
    out.extend_from_slice(&(files.len() as u32).to_le_bytes());
    out.extend(table);
    out.extend(data);
    std::fs::write(path, out).unwrap();
}

/// A Dungeondraft-style pack. Tags use `.png` for a `.webp`-named texture on
/// purpose (real packs do this) and the JSON has trailing commas.
fn dd_pack(
    dir: &Path,
    file: &str,
    id: &str,
    version: &str,
    textures: &[(&str, Vec<u8>)],
) -> PathBuf {
    let prefix = format!("res://packs/{id}");
    let mut files = vec![
        (format!("{prefix}.json"), b"{}".to_vec()),
        (
            format!("{prefix}/pack.json"),
            format!(r#"{{"name": "Test {id}", "id": "{id}", "version": "{version}", "author": "Tester",}}"#).into_bytes(),
        ),
        (
            format!("{prefix}/data/default.dungeondraft_tags"),
            br#"{"tags": {"Barrels": ["textures/objects/Barrel_Oak.png",], "Wood": ["textures/objects/Barrel_Oak.png", "textures/objects/Crate.png",], "Colorable": ["textures/objects/Crate.png",],}, "sets": {"Containers": ["Barrels", "Crates",], "Materials": ["Wood",],},}"#.to_vec(),
        ),
        (format!("{prefix}/preview.png"), png(4, 4, 1)),
    ];
    for (path, bytes) in textures {
        files.push((format!("{prefix}/{path}"), bytes.clone()));
    }
    let path = dir.join(file);
    write_pck(&path, &files);
    path
}

fn query(text: &str) -> AssetQuery {
    AssetQuery {
        text: text.into(),
        limit: 100,
        ..Default::default()
    }
}

#[test]
fn imports_a_dungeondraft_pack() {
    let dir = tempfile::tempdir().unwrap();
    let barrel = png(256, 512, 10);
    let pack = dd_pack(
        dir.path(),
        "a.dungeondraft_pack",
        "TEST0001",
        "1.0",
        &[
            ("textures/objects/Barrel_Oak.webp", barrel.clone()),
            ("textures/objects/Crate.png", png(256, 256, 20)),
            ("textures/terrain/Grass.png", png(512, 512, 30)),
        ],
    );
    let mut lib = SqliteAssetLibrary::open(&dir.path().join("store")).unwrap();
    let mut calls = 0;
    let stopped = lib.import(&pack, &mut |_, _| Err(Cancelled));
    assert_eq!(stopped, Err(AssetError::Cancelled));
    assert!(lib.packs().unwrap().is_empty(), "stopped: nothing is kept");
    let mut count = |_, _| {
        calls += 1;
        Ok(())
    };
    let report = lib.import(&pack, &mut count).unwrap();
    assert!(!report.already_imported);
    assert_eq!(report.new_assets, 3, "preview.png is not an asset");
    assert_eq!(report.pack.name, "Test TEST0001");
    assert!(calls > 0);

    let all = lib.search(&query("")).unwrap();
    let names: Vec<&str> = all.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["Barrel Oak", "Crate", "Grass"]);

    let barrel_summary = &lib.search(&query("barrels")).unwrap()[0];
    assert_eq!(
        barrel_summary.name, "Barrel Oak",
        "tag matched although the tag file says .png"
    );
    assert_eq!((barrel_summary.width, barrel_summary.height), (256, 512));
    assert_eq!(barrel_summary.hash, hash_of(&barrel));
    assert_eq!(lib.read(&barrel_summary.hash).unwrap(), barrel);
    assert!(!barrel_summary.colorable);

    assert_eq!(lib.count(&query("wood")).unwrap(), 2);
    let crate_asset = &lib.search(&query("crate")).unwrap()[0];
    assert!(
        crate_asset.colorable,
        "the Colorable tag marks recolorable assets"
    );
    assert!(lib.asset(&crate_asset.hash).unwrap().unwrap().colorable);
    let terrain = AssetQuery {
        category: Some("terrain".into()),
        limit: 10,
        ..Default::default()
    };
    assert_eq!(lib.search(&terrain).unwrap()[0].name, "Grass");
    assert_eq!(
        lib.count(&query("oak barrel")).unwrap(),
        1,
        "all words must match"
    );
    assert_eq!(
        lib.count(&query("bar")).unwrap(),
        1,
        "words match as prefixes"
    );
    assert_eq!(
        lib.count(&query("\"oak")).unwrap(),
        1,
        "quotes in the input are escaped"
    );
    assert_eq!(lib.count(&query("lantern")).unwrap(), 0);
}

/// Pack files by address, as a platform serves them; `gone` like after the
/// permission was taken back.
#[derive(Default)]
struct Addresses {
    files: Mutex<HashMap<String, Vec<u8>>>,
    /// How often it was asked anything.
    requests: AtomicUsize,
}

impl RemoteFiles for Addresses {
    fn size(&self, address: &str) -> std::io::Result<u64> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        let files = self.files.lock().unwrap();
        let file = files
            .get(address)
            .ok_or(std::io::Error::from(std::io::ErrorKind::NotFound))?;
        Ok(file.len() as u64)
    }

    fn read(&self, address: &str, offset: u64, length: u32) -> std::io::Result<Vec<u8>> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        let files = self.files.lock().unwrap();
        let file = files
            .get(address)
            .ok_or(std::io::Error::from(std::io::ErrorKind::NotFound))?;
        let start = offset as usize;
        file.get(start..start + length as usize)
            .map(<[u8]>::to_vec)
            .ok_or(std::io::Error::from(std::io::ErrorKind::UnexpectedEof))
    }
}

#[test]
fn a_pack_known_only_by_an_address_is_read_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let crate_png = png(8, 6, 40);
    let pack = dd_pack(
        dir.path(),
        "a.dungeondraft_pack",
        "AAAA1111",
        "1",
        &[("textures/objects/Crate.png", crate_png.clone())],
    );
    let address = "content://picked/1#/a.dungeondraft_pack";
    let remote = Arc::new(Addresses::default());
    let bytes = std::fs::read(&pack).unwrap();
    remote.files.lock().unwrap().insert(address.into(), bytes);
    std::fs::remove_file(&pack).unwrap();

    let store = dir.path().join("store");
    let files = Files::with_remote(Arc::clone(&remote) as Arc<dyn RemoteFiles>);
    let mut lib = SqliteAssetLibrary::open_with(&store, files.clone()).unwrap();
    let source = Path::new(address);
    assert_eq!(lib.denies_third_party(source).unwrap(), None);
    let before = remote.requests.load(Ordering::SeqCst);
    let report = lib.import(source, &mut unwatched).unwrap();
    assert_eq!(
        (report.pack.name.as_str(), report.new_assets),
        ("Test AAAA1111", 1)
    );
    let requests = remote.requests.load(Ordering::SeqCst) - before;
    // The file's size, its table, pack.json, the tags and the image.
    assert_eq!(requests, 5);
    assert!(lib.import(source, &mut unwatched).unwrap().already_imported);

    let hash = hash_of(&crate_png);
    assert_eq!(lib.read(&hash).unwrap(), crate_png);
    assert_eq!(lib.locations(&hash).unwrap()[0].file, source);
    let decoder = AssetImageDecoder::open_with(&store, files).unwrap();
    assert_eq!(decoder.decode(&hash, 64).unwrap().width, 8);

    // Read once, an image is kept; without it, the pack is missing.
    remote.files.lock().unwrap().clear();
    assert_eq!(lib.read(&hash).unwrap(), crate_png);
    std::fs::remove_dir_all(store.join("cache")).unwrap();
    assert!(matches!(
        lib.read(&hash),
        Err(AssetError::SourceMissing { .. })
    ));
    let elsewhere = SqliteAssetLibrary::open(&store).unwrap();
    assert!(matches!(
        elsewhere.read(&hash),
        Err(AssetError::SourceMissing { .. })
    ));
}

#[test]
fn the_images_of_a_remote_pack_are_read_together() {
    let dir = tempfile::tempdir().unwrap();
    let images: Vec<_> = (1..=200)
        .map(|n| (format!("textures/objects/Crate_{n}.png"), png(n, 3, 7)))
        .collect();
    let textures: Vec<_> = images
        .iter()
        .map(|(path, bytes)| (path.as_str(), bytes.clone()))
        .collect();
    let pack = dd_pack(
        dir.path(),
        "a.dungeondraft_pack",
        "AAAA1111",
        "1",
        &textures,
    );
    let address = "content://picked/1#/a.dungeondraft_pack";
    let remote = Arc::new(Addresses::default());
    let bytes = std::fs::read(&pack).unwrap();
    remote.files.lock().unwrap().insert(address.into(), bytes);

    let files = Files::with_remote(Arc::clone(&remote) as Arc<dyn RemoteFiles>);
    let mut lib = SqliteAssetLibrary::open_with(&dir.path().join("store"), files).unwrap();
    let mut told = Vec::new();
    let report = lib
        .import(Path::new(address), &mut |done, _| {
            told.push(done);
            Ok(())
        })
        .unwrap();
    assert_eq!(report.new_assets, 200);
    assert_eq!(told.last(), Some(&200));
    // As many as for a single image.
    assert_eq!(remote.requests.load(Ordering::SeqCst), 5);
    // Each image is known by its own bytes.
    for (_, bytes) in &images {
        assert_eq!(lib.read(&hash_of(bytes)).unwrap(), *bytes);
    }
}

#[test]
fn reimport_is_a_no_op_and_new_versions_replace_locations() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let v1 = dd_pack(
        dir.path(),
        "v1.dungeondraft_pack",
        "TEST0002",
        "1.0",
        &[
            ("textures/objects/Crate.png", png(8, 8, 1)),
            ("textures/objects/Barrel_Oak.png", png(8, 8, 2)),
        ],
    );
    let mut lib = SqliteAssetLibrary::open(&store).unwrap();
    lib.import(&v1, &mut unwatched).unwrap();
    let again = lib.import(&v1, &mut unwatched).unwrap();
    assert!(again.already_imported);

    let v2 = dd_pack(
        dir.path(),
        "v2.dungeondraft_pack",
        "TEST0002",
        "2.0",
        &[
            ("textures/objects/Crate.png", png(8, 8, 1)),
            ("textures/objects/Lantern.png", png(8, 8, 3)),
        ],
    );
    let report = lib.import(&v2, &mut unwatched).unwrap();
    assert_eq!(report.new_assets, 1, "the unchanged crate keeps its hash");
    let names: Vec<String> = lib
        .search(&query(""))
        .unwrap()
        .into_iter()
        .map(|a| a.name)
        .collect();
    assert_eq!(names, ["Crate", "Lantern"]);
    let packs = lib.packs().unwrap();
    assert_eq!(
        (packs.len(), packs[0].version.as_str(), packs[0].assets),
        (1, "2.0", 2)
    );

    drop(lib);
    let reopened = SqliteAssetLibrary::open(&store).unwrap();
    assert_eq!(reopened.count(&query("")).unwrap(), 2, "the index persists");
}

#[test]
fn duplicates_across_packs_are_one_asset() {
    let dir = tempfile::tempdir().unwrap();
    let same = png(16, 16, 9);
    let a = dd_pack(
        dir.path(),
        "a.dungeondraft_pack",
        "PACKAAAA",
        "1",
        &[("textures/objects/Crate.png", same.clone())],
    );
    let b = dd_pack(
        dir.path(),
        "b.dungeondraft_pack",
        "PACKBBBB",
        "1",
        &[("textures/objects/Box.png", same.clone())],
    );
    let mut lib = SqliteAssetLibrary::open(&dir.path().join("store")).unwrap();
    assert_eq!(lib.import(&a, &mut unwatched).unwrap().new_assets, 1);
    assert_eq!(lib.import(&b, &mut unwatched).unwrap().new_assets, 0);
    assert_eq!(lib.count(&query("")).unwrap(), 1);

    // Where it is stored: in both packs, by pack name.
    let places: Vec<(String, PathBuf, Option<String>)> = lib
        .locations(&hash_of(&same))
        .unwrap()
        .into_iter()
        .map(|l| (l.pack, l.file, l.inside))
        .collect();
    assert_eq!(
        places,
        vec![
            (
                "PACKAAAA".to_string(),
                std::fs::canonicalize(&a).unwrap(),
                Some("textures/objects/Crate.png".to_string())
            ),
            (
                "PACKBBBB".to_string(),
                std::fs::canonicalize(&b).unwrap(),
                Some("textures/objects/Box.png".to_string())
            ),
        ]
    );

    std::fs::remove_file(&a).unwrap();
    assert_eq!(
        lib.read(&hash_of(&same)).unwrap(),
        same,
        "served from the other pack"
    );
}

#[test]
fn imports_a_folder_of_images() {
    let dir = tempfile::tempdir().unwrap();
    let images = dir.path().join("My_Images");
    std::fs::create_dir_all(images.join("Trees")).unwrap();
    std::fs::write(images.join("Trees/Big_Oak.png"), png(32, 32, 5)).unwrap();
    std::fs::write(images.join("rock.png"), png(16, 16, 6)).unwrap();
    std::fs::create_dir_all(images.join("Walls/Old")).unwrap();
    std::fs::write(images.join("Walls/Old/brick.png"), png(32, 8, 7)).unwrap();
    std::fs::write(images.join("notes.txt"), b"not an image").unwrap();
    let mut lib = SqliteAssetLibrary::open(&dir.path().join("store")).unwrap();
    let report = lib.import(&images, &mut unwatched).unwrap();
    assert_eq!(
        (report.pack.name.as_str(), report.new_assets),
        ("My_Images", 3)
    );
    assert_eq!(
        lib.search(&query("trees")).unwrap()[0].name,
        "Big Oak",
        "folders become tags"
    );
    let category = |name: &str| lib.search(&query(name)).unwrap()[0].category.clone();
    assert_eq!(
        category("brick"),
        "walls",
        "a folder called like a category"
    );
    assert_eq!(category("rock"), "objects");
}

#[test]
fn missing_sources_and_invalid_files_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let crate_png = png(8, 8, 4);
    let pack = dd_pack(
        dir.path(),
        "gone.dungeondraft_pack",
        "GONEGONE",
        "1",
        &[("textures/objects/Crate.png", crate_png.clone())],
    );
    let mut lib = SqliteAssetLibrary::open(&dir.path().join("store")).unwrap();
    lib.import(&pack, &mut unwatched).unwrap();
    std::fs::remove_file(&pack).unwrap();
    assert!(matches!(
        lib.read(&hash_of(&crate_png)).unwrap_err(),
        AssetError::SourceMissing { pack, .. } if pack == "GONEGONE"
    ));
    assert!(matches!(
        lib.read(&hash_of(b"nothing")).unwrap_err(),
        AssetError::UnknownAsset(_)
    ));

    let junk = dir.path().join("junk.dungeondraft_pack");
    std::fs::write(&junk, b"definitely not a pack").unwrap();
    assert!(matches!(
        lib.import(&junk, &mut unwatched).unwrap_err(),
        AssetError::Invalid(_)
    ));
    assert!(matches!(
        lib.import(&dir.path().join("nope"), &mut unwatched)
            .unwrap_err(),
        AssetError::Io(_)
    ));
}

/// Real packs, local only: `PACKS_DIR=… cargo test -p mapsloth-adapter-assets --release -- --ignored --nocapture`
#[test]
#[ignore = "needs real packs in PACKS_DIR"]
fn import_real_packs() {
    let Ok(dir) = std::env::var("PACKS_DIR") else {
        return;
    };
    let store = tempfile::tempdir().unwrap();
    let mut lib = SqliteAssetLibrary::open(store.path()).unwrap();
    let mut packs: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "dungeondraft_pack"))
        .collect();
    packs.sort();
    let start = std::time::Instant::now();
    let mut new = 0;
    for p in &packs {
        new += lib.import(p, &mut unwatched).unwrap().new_assets;
    }
    let import = start.elapsed();
    let t = std::time::Instant::now();
    let found = lib.count(&query("tree")).unwrap();
    let search = t.elapsed();
    let t = std::time::Instant::now();
    let page = lib
        .search(&AssetQuery {
            text: "tree".into(),
            limit: 60,
            ..Default::default()
        })
        .unwrap();
    let page_time = t.elapsed();
    let t = std::time::Instant::now();
    let middle = lib
        .search(&AssetQuery {
            offset: 60_000,
            limit: 120,
            ..Default::default()
        })
        .unwrap();
    let middle_time = t.elapsed();
    let t = std::time::Instant::now();
    let all = lib
        .search(&AssetQuery {
            limit: usize::MAX,
            ..Default::default()
        })
        .unwrap();
    println!(
        "page at offset 60000: {} in {:.0} ms | full listing: {} in {:.0} ms",
        middle.len(),
        middle_time.as_secs_f32() * 1000.0,
        all.len(),
        t.elapsed().as_secs_f32() * 1000.0
    );
    let t = std::time::Instant::now();
    let bytes = lib.read(&page[0].hash).unwrap().len();
    println!(
        "{} packs, {} unique assets ({} total) imported in {:.1} s | count 'tree' = {found} in {:.0} ms | first page in {:.0} ms | read {bytes} B in {:.1} ms",
        packs.len(),
        new,
        lib.count(&query("")).unwrap(),
        import.as_secs_f32(),
        search.as_secs_f32() * 1000.0,
        page_time.as_secs_f32() * 1000.0,
        t.elapsed().as_secs_f32() * 1000.0
    );
}

#[test]
fn decoder_downscales_and_keeps_aspect() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let tall = png(200, 400, 7);
    let pack = dd_pack(
        dir.path(),
        "d.dungeondraft_pack",
        "DECODE01",
        "1",
        &[("textures/objects/Tall.png", tall.clone())],
    );
    let mut lib = SqliteAssetLibrary::open(&store).unwrap();
    lib.import(&pack, &mut unwatched).unwrap();
    let decoder = AssetImageDecoder::open(&store).unwrap();
    let hash = hash_of(&tall);

    let small = decoder.decode(&hash, 100).unwrap();
    assert_eq!((small.width, small.height), (50, 100));
    assert_eq!(small.rgba.len(), 50 * 100 * 4);
    assert_eq!(&small.rgba[..4], &[7, 80, 40, 255]);
    let full = decoder.decode(&hash, 1000).unwrap();
    assert_eq!((full.width, full.height), (200, 400), "never upscaled");
    assert!(matches!(
        decoder.decode(&hash_of(b"x"), 64).unwrap_err(),
        AssetError::UnknownAsset(_)
    ));
}

fn counts(facets: &[FacetCount]) -> Vec<(&str, usize)> {
    facets.iter().map(|f| (f.value.as_str(), f.count)).collect()
}

fn two_packs(dir: &Path) -> SqliteAssetLibrary {
    let a = dd_pack(
        dir,
        "a.dungeondraft_pack",
        "TEST0001",
        "1.0",
        &[
            ("textures/objects/Barrel_Oak.webp", png(256, 256, 10)),
            ("textures/objects/Crate.png", png(256, 256, 20)),
            ("textures/terrain/Grass.png", png(256, 256, 30)),
        ],
    );
    let b = dd_pack(
        dir,
        "b.dungeondraft_pack",
        "TEST0002",
        "1.0",
        &[("textures/objects/Barrel_Oak.webp", png(256, 256, 40))],
    );
    let mut lib = SqliteAssetLibrary::open(&dir.join("store")).unwrap();
    lib.import(&a, &mut unwatched).unwrap();
    lib.import(&b, &mut unwatched).unwrap();
    lib
}

#[test]
fn facets_count_categories_packs_and_tags() {
    let dir = tempfile::tempdir().unwrap();
    let lib = two_packs(dir.path());
    let f = lib.facets(&query("")).unwrap();
    assert_eq!(counts(&f.categories), [("objects", 3), ("terrain", 1)]);
    assert_eq!(counts(&f.packs), [("TEST0001", 3), ("TEST0002", 1)]);
    assert_eq!(f.packs[0].label, "Test TEST0001");
    assert_eq!(
        counts(&f.tags),
        [("Barrels", 2), ("Colorable", 1), ("Wood", 3)]
    );
    let sets: Vec<(&str, usize)> = f
        .tag_sets
        .iter()
        .map(|s| (s.name.as_str(), s.count))
        .collect();
    assert_eq!(sets, [("Containers", 2), ("Materials", 3)]);
    assert_eq!(
        counts(&f.tag_sets[0].tags),
        [("Barrels", 2)],
        "unused tags are left out"
    );

    // Each dimension ignores its own filter but respects the others.
    let narrowed = lib
        .facets(&AssetQuery {
            category: Some("objects".into()),
            pack: Some("TEST0002".into()),
            ..query("")
        })
        .unwrap();
    assert_eq!(counts(&narrowed.categories), [("objects", 1)]);
    assert_eq!(counts(&narrowed.packs), [("TEST0001", 2), ("TEST0002", 1)]);
}

#[test]
fn pack_and_tag_filters_combine_with_search() {
    let dir = tempfile::tempdir().unwrap();
    let lib = two_packs(dir.path());
    let names = |q: AssetQuery| -> Vec<String> {
        lib.search(&q)
            .unwrap()
            .into_iter()
            .map(|a| a.name)
            .collect()
    };
    assert_eq!(
        names(AssetQuery {
            pack: Some("TEST0001".into()),
            ..query("")
        }),
        ["Barrel Oak", "Crate", "Grass"]
    );
    assert_eq!(
        names(AssetQuery {
            tags: vec!["Barrels".into(), "Colorable".into()],
            ..query("")
        }),
        ["Barrel Oak", "Barrel Oak", "Crate"],
        "any of the tags; the two barrels are different images"
    );
    assert_eq!(
        names(AssetQuery {
            tags: vec!["Wood".into()],
            ..query("crate")
        }),
        ["Crate"]
    );
    assert_eq!(
        lib.count(&AssetQuery {
            tags: vec!["Wood".into()],
            pack: Some("TEST0002".into()),
            ..query("")
        })
        .unwrap(),
        1
    );
}

#[test]
fn a_tag_set_name_filters_by_all_of_its_tags() {
    let dir = tempfile::tempdir().unwrap();
    let lib = two_packs(dir.path());
    let names = |tags: &[&str]| -> Vec<String> {
        lib.search(&AssetQuery {
            tags: tags.iter().map(|t| t.to_string()).collect(),
            ..query("")
        })
        .unwrap()
        .into_iter()
        .map(|a| a.name)
        .collect()
    };
    assert_eq!(names(&["Containers"]), ["Barrel Oak", "Barrel Oak"]);
    assert_eq!(
        names(&["Containers", "Colorable"]),
        ["Barrel Oak", "Barrel Oak", "Crate"],
        "set names and tags mix"
    );
    let facets = lib.facets(&query("")).unwrap();
    for set in &facets.tag_sets {
        let filtered = lib
            .count(&AssetQuery {
                tags: vec![set.name.clone()],
                ..query("")
            })
            .unwrap();
        assert!(
            filtered >= set.count,
            "{}: the filter finds what the overview counts",
            set.name
        );
    }
    assert!(names(&["No such set"]).is_empty());
}

#[test]
fn schema_2_indexes_are_migrated_with_tags_and_sets() {
    let dir = tempfile::tempdir().unwrap();
    drop(two_packs(dir.path()));
    // Turn the index back into schema 2: no tag tables, no tag_sets_read.
    let index = dir.path().join("store/index.sqlite");
    {
        let conn = rusqlite::Connection::open(&index).unwrap();
        conn.execute_batch(
            "DROP TABLE asset_tags; DROP TABLE tag_sets;
             ALTER TABLE packs DROP COLUMN tag_sets_read;
             PRAGMA user_version = 2;",
        )
        .unwrap();
    }
    let lib = SqliteAssetLibrary::open(&dir.path().join("store")).unwrap();
    assert_eq!(
        lib.count(&query("")).unwrap(),
        4,
        "assets kept, no re-import"
    );
    let f = lib.facets(&query("")).unwrap();
    assert_eq!(
        counts(&f.tags),
        [("Barrels", 2), ("Colorable", 1), ("Wood", 3)]
    );
    assert_eq!(f.tag_sets.len(), 2, "tag sets read from the pack files");
}

#[test]
fn packs_asking_not_to_be_read_are_reported_but_still_import() {
    let dir = tempfile::tempdir().unwrap();
    let prefix = "res://packs/TEST0009";
    let path = dir.path().join("strict.dungeondraft_pack");
    write_pck(
        &path,
        &[
            (
                format!("{prefix}/pack.json"),
                br#"{"name": "Strict Pack", "id": "TEST0009", "version": "1", "allow_3rd_party_mapping_software_to_read": false,}"#.to_vec(),
            ),
            (format!("{prefix}/textures/objects/Crate.png"), png(256, 256, 9)),
        ],
    );
    let plain = dd_pack(
        dir.path(),
        "plain.dungeondraft_pack",
        "TEST0001",
        "1.0",
        &[],
    );
    let mut lib = SqliteAssetLibrary::open(&dir.path().join("store")).unwrap();
    assert_eq!(
        lib.denies_third_party(&path).unwrap().as_deref(),
        Some("Strict Pack")
    );
    assert_eq!(
        lib.denies_third_party(&plain).unwrap(),
        None,
        "no flag, no wish"
    );
    assert_eq!(
        lib.denies_third_party(dir.path()).unwrap(),
        None,
        "folders have no flag"
    );
    let report = lib.import(&path, &mut unwatched).unwrap();
    assert_eq!(
        report.new_assets, 1,
        "importing is never refused (ADR-0031)"
    );
}

#[test]
fn assets_are_found_by_pack_path_even_with_another_extension() {
    let dir = tempfile::tempdir().unwrap();
    let lib = two_packs(dir.path());
    let barrel = lib
        .find("TEST0001", "textures/objects/Barrel_Oak.webp")
        .unwrap()
        .unwrap();
    assert_eq!(
        lib.find("TEST0001", "textures/objects/Barrel_Oak.png")
            .unwrap(),
        Some(barrel.clone()),
        "maps sometimes name .webp files .png"
    );
    assert_ne!(
        lib.find("TEST0002", "textures/objects/Barrel_Oak.webp")
            .unwrap(),
        Some(barrel),
        "per pack"
    );
    assert_eq!(
        lib.find("TEST0001", "textures/objects/Nope.png").unwrap(),
        None
    );
}

/// Stools named and tagged like real packs: matches in the name come first,
/// shorter names before longer ones, path or tag matches last.
fn stools(dir: &Path) -> SqliteAssetLibrary {
    let images = dir.join("Furniture");
    std::fs::create_dir_all(images.join("Stools")).unwrap();
    for (i, name) in [
        "Stools/Stool_Broken_Wood_A.png",
        "Stools/Stool_Wood_A.png",
        "Stools/Bench_Wood_A.png",
        "Stool_Fallen_Wood_Dark_A.png",
        "Table_Wood_A.png",
    ]
    .iter()
    .enumerate()
    {
        std::fs::write(images.join(name), png(8, 8, 10 + i as u8)).unwrap();
    }
    let mut lib = SqliteAssetLibrary::open(&dir.join("store")).unwrap();
    lib.import(&images, &mut unwatched).unwrap();
    lib
}

fn names(lib: &SqliteAssetLibrary, text: &str) -> Vec<String> {
    lib.search(&query(text))
        .unwrap()
        .into_iter()
        .map(|a| a.name)
        .collect()
}

#[test]
fn search_results_are_ranked_by_relevance() {
    let dir = tempfile::tempdir().unwrap();
    let lib = stools(dir.path());
    assert_eq!(
        names(&lib, "stool"),
        [
            "Stool Wood A",
            "Stool Broken Wood A",
            "Stool Fallen Wood Dark A",
            // Only its folder says "Stools".
            "Bench Wood A",
        ]
    );
    assert_eq!(names(&lib, "wood stool")[0], "Stool Wood A");
    assert_eq!(
        names(&lib, ""),
        [
            "Bench Wood A",
            "Stool Broken Wood A",
            "Stool Fallen Wood Dark A",
            "Stool Wood A",
            "Table Wood A",
        ],
        "browsing without words stays alphabetical"
    );
    assert_eq!(
        names(&lib, "s")[..2],
        ["Bench Wood A", "Stool Broken Wood A"],
        "a single letter stays alphabetical too"
    );
}

#[test]
fn schema_3_indexes_get_the_ranked_search_table() {
    let dir = tempfile::tempdir().unwrap();
    drop(stools(dir.path()));
    // Turn the search table back into schema 3's single column.
    let index = dir.path().join("store/index.sqlite");
    {
        let conn = rusqlite::Connection::open(&index).unwrap();
        conn.execute_batch(
            "DROP TABLE locations_fts;
             CREATE VIRTUAL TABLE locations_fts USING fts5(search);
             INSERT INTO locations_fts (rowid, search) SELECT rowid, search FROM locations;
             PRAGMA user_version = 3;",
        )
        .unwrap();
    }
    let lib = SqliteAssetLibrary::open(&dir.path().join("store")).unwrap();
    assert_eq!(names(&lib, "stool")[0], "Stool Wood A", "no re-import");
    assert_eq!(lib.count(&query("stool")).unwrap(), 4);
}

/// The port's contract (docs/testing-strategy.md, "Adapter contracts").
#[test]
fn the_sqlite_asset_library_keeps_the_contract() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = SqliteAssetLibrary::open(&dir.path().join("store")).unwrap();
    let sources = dir.path().join("sources");
    std::fs::create_dir_all(&sources).unwrap();
    asset_library_contract(&mut library, &sources, &png);
}

/// The synthetic pack the UI scenarios import (`scenarios/packs`,
/// ADR-0108): two small objects, a barrel and a table. Kept in the
/// repository so the Compose runner can copy it; `MAPSLOTH_BLESS=1` writes
/// it anew after a deliberate change.
#[test]
fn the_scenario_pack_is_current() {
    let dir = tempfile::tempdir().unwrap();
    let made = dd_pack(
        dir.path(),
        "synthetic.dungeondraft_pack",
        "SCEN0001",
        "1.0",
        &[
            ("textures/objects/Barrel_Oak.png", png(64, 64, 120)),
            ("textures/objects/Table_Long.png", png(128, 64, 160)),
        ],
    );
    let bytes = std::fs::read(made).unwrap();
    let kept = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scenarios/packs/synthetic.dungeondraft_pack");
    if std::env::var_os("MAPSLOTH_BLESS").is_some() {
        std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
        std::fs::write(&kept, &bytes).unwrap();
    }
    assert_eq!(
        std::fs::read(&kept).ok(),
        Some(bytes),
        "{} is out of date: run with MAPSLOTH_BLESS=1",
        kept.display()
    );
}
