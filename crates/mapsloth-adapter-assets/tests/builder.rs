//! `FilePackBuilder`: packs built from images, read back and imported.

use std::path::Path;

use image::{Rgba, RgbaImage};
use mapsloth_adapter_assets::{FilePackBuilder, SqliteAssetLibrary};
use mapsloth_application::{
    pack_builder::{PackBuilder, PackDraft, PackFormat, WALL_MOUNTED_TAG},
    ports::{AssetError, AssetLibrary, AssetQuery},
    progress::unwatched,
};

fn all() -> AssetQuery {
    AssetQuery {
        limit: 100,
        ..AssetQuery::default()
    }
}

fn png(path: &Path, w: u32, h: u32, shade: u8) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    RgbaImage::from_pixel(w, h, Rgba([shade, 80, 40, 255]))
        .save(path)
        .unwrap();
}

/// A pack from a folder of images: two barrels of one name, a wall with
/// its end, a pattern taking a colour.
fn draft(dir: &Path) -> PackDraft {
    let art = dir.join("My Art");
    png(&art.join("town/old_wood/Barrel.png"), 256, 512, 1);
    png(&art.join("cellar/Barrel.png"), 64, 64, 2);
    png(&art.join("textures/walls/Stone.png"), 128, 32, 3);
    png(&art.join("textures/walls/Stone_end.png"), 32, 32, 4);
    png(&art.join("Patterns/colorable/Tiles.png"), 16, 16, 5);
    std::fs::write(art.join("notes.txt"), "no image").unwrap();
    let mut draft = PackDraft::new(12345);
    draft.name = "Ruins".into();
    draft.author = "Me".into();
    assert_eq!(draft.add(FilePackBuilder.images(&art).unwrap()), 5);
    draft
        .tag_sets
        .insert("Places".into(), vec!["cellar".into()]);
    draft
}

fn tags_of(draft: &PackDraft, n: usize) -> (&str, &str, String) {
    let a = &draft.assets[n];
    (&a.name, &a.category, a.tags.join(","))
}

#[test]
fn folders_tell_categories_and_tags() {
    let dir = tempfile::tempdir().unwrap();
    let draft = draft(dir.path());
    assert_eq!(
        tags_of(&draft, 0),
        ("Tiles", "patterns", "Colorable".into())
    );
    assert_eq!(tags_of(&draft, 1), ("Barrel", "objects", "cellar".into()));
    assert_eq!(tags_of(&draft, 2), ("Stone", "walls", String::new()));
    assert_eq!(
        tags_of(&draft, 4),
        ("Barrel", "objects", "town,old wood".into())
    );
    // One image, and a picked folder that is called like a category.
    let walls = dir.path().join("My Art/textures/walls");
    assert_eq!(FilePackBuilder.images(&walls).unwrap()[0].category, "walls");
    let one = FilePackBuilder.images(&walls.join("Stone.png")).unwrap();
    assert_eq!((one.len(), one[0].name.as_str()), (1, "Stone"));
    let text = dir.path().join("My Art/notes.txt");
    assert!(FilePackBuilder.images(&text).is_err());
}

#[test]
fn both_kinds_of_packs_import_alike() {
    let dir = tempfile::tempdir().unwrap();
    let mut draft = draft(dir.path());
    draft.assets[1].set_tag(WALL_MOUNTED_TAG, true);
    for format in [PackFormat::Sloth, PackFormat::Dungeondraft] {
        let name = format.extension();
        let path = dir.path().join(format!("ruins.{name}"));
        let mut told = Vec::new();
        FilePackBuilder
            .write(&draft, &path, format, &mut |done, total| {
                told.push((done, total));
                Ok(())
            })
            .unwrap();
        assert_eq!((told[0], *told.last().unwrap()), ((0, 10), (9, 10)));

        let mut library = SqliteAssetLibrary::open(&dir.path().join(name)).unwrap();
        assert_eq!(library.denies_third_party(&path).unwrap(), None);
        let report = library.import(&path, &mut unwatched).unwrap();
        assert_eq!(
            (report.pack.name.as_str(), report.new_assets),
            ("Ruins", 5),
            "{name}"
        );
        assert_eq!(report.pack.id, draft.id);
        // Maps know an asset by this path, whichever pack it came with.
        for texture in [
            "objects/Barrel",
            "objects/Barrel_2",
            "walls/Stone",
            "walls/Stone_end",
        ] {
            let path = format!("textures/{texture}.png");
            let hash = library.find(&draft.id, &path).unwrap();
            let hash = hash.unwrap_or_else(|| panic!("{name}: {path}"));
            assert!(!library.read(&hash).unwrap().is_empty());
        }
        let find = |path: &str| library.find(&draft.id, path).unwrap().unwrap();
        let wall = find("textures/walls/Stone.png");
        let end = find("textures/walls/Stone_end.png");
        assert_eq!(
            library.wall_end(&wall).unwrap(),
            Some(end.clone()),
            "{name}"
        );
        assert_eq!(library.wall_end(&end).unwrap(), None);
        let found = library.search(&all()).unwrap();
        let asset = |category: &str| found.iter().find(|a| a.category == category).unwrap();
        assert!(asset("patterns").tintable, "{name}");
        assert!(found.iter().any(|a| a.wall_mounted), "{name}");
        assert_eq!(library.facets(&all()).unwrap().tag_sets[0].name, "Places");
    }
}

#[test]
fn an_own_pack_opens_for_more_work_and_is_saved_over_itself() {
    let dir = tempfile::tempdir().unwrap();
    let mut draft = draft(dir.path());
    draft.license.text = "Free to use".into();
    draft.license.redistribution = true;
    let path = dir.path().join("ruins.slothpack");
    let save =
        |draft: &PackDraft| FilePackBuilder.write(draft, &path, PackFormat::Sloth, &mut unwatched);
    save(&draft).unwrap();
    // The images are in the pack: the folder isn't needed any more.
    std::fs::remove_dir_all(dir.path().join("My Art")).unwrap();
    let mut library = SqliteAssetLibrary::open(&dir.path().join("lib")).unwrap();
    library.import(&path, &mut unwatched).unwrap();

    let mut again = FilePackBuilder.open(&path).unwrap();
    assert_eq!(
        (&again.id, &again.license, &again.tag_sets),
        (&draft.id, &draft.license, &draft.tag_sets)
    );
    assert_eq!(tags_of(&again, 0), tags_of(&draft, 0));
    let picture = FilePackBuilder.picture(&again.assets[4], 128).unwrap();
    assert_eq!((picture.width, picture.height), (64, 128));

    again.assets.remove(0);
    again.name = "Ruins with a much longer name".into();
    save(&again).unwrap();
    // The same version, but its images have moved.
    let report = library.import(&path, &mut unwatched).unwrap();
    assert!(!report.already_imported);
    let found = library.search(&all()).unwrap();
    assert_eq!(found.len(), 4);
    assert!(found.iter().all(|a| {
        library
            .read(&a.hash)
            .is_ok_and(|b| b.starts_with(b"\x89PNG"))
    }));
}

#[test]
fn a_pack_with_an_image_gone_is_not_written() {
    let dir = tempfile::tempdir().unwrap();
    let draft = draft(dir.path());
    std::fs::remove_file(&draft.assets[2].file).unwrap();
    std::fs::write(&draft.assets[3].file, "no image").unwrap();
    for format in [PackFormat::Sloth, PackFormat::Dungeondraft] {
        let path = dir.path().join(format!("a.{}", format.extension()));
        let failed = FilePackBuilder.write(&draft, &path, format, &mut unwatched);
        assert!(matches!(failed, Err(AssetError::Io(_))), "{failed:?}");
        assert!(!path.exists());
    }
}
