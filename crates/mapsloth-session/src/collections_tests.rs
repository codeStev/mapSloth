//! Scenarios of map collections (ADR-0119).

use std::path::{Path, PathBuf};

use mapsloth_application::{
    document::{Document, new_scene},
    portals,
    ports::{CollectionStore, RecoveryStore},
    settings::Settings,
};
use mapsloth_domain::{
    geometry::{Point, Rect},
    portal::Target,
};

use super::{tests::Fixture, *};
use crate::files::with_extension;

const FILE: &str = "/maps/campaign.slothcollection";

fn path(name: &str) -> PathBuf {
    PathBuf::from(format!("/maps/{name}.slothmap"))
}

fn view(f: &Fixture) -> CollectionView {
    f.session.collection_view().expect("a collection is open")
}

/// The rows as text: indented, `>` picked, `*` shown, with their meta.
fn rows(f: &Fixture) -> Vec<String> {
    let mark = |on: bool, mark: &str| if on { mark.to_string() } else { String::new() };
    view(f)
        .rows
        .iter()
        .map(|r| {
            format!(
                "{}{}{}{}{}",
                "  ".repeat(r.depth as usize),
                mark(r.picked, ">"),
                mark(r.current, "*"),
                r.name,
                mark(!r.meta.is_empty(), &format!(" ({})", r.meta)),
            )
        })
        .collect()
}

/// Picks the row called `name`.
fn pick(f: &mut Fixture, name: &str) -> Vec<Event> {
    let rows = view(f).rows;
    let row = rows.iter().position(|r| r.name == name).expect(name);
    f.send(Intent::PickCollectionRow(row))
}

pub(crate) fn status(f: &mut Fixture) -> String {
    f.session.take_status().unwrap_or_default()
}

/// A new collection "campaign" with `maps`, none of them shown.
pub(crate) fn campaign(maps: &[&str]) -> Fixture {
    let mut f = Fixture::new();
    for name in maps {
        let mut scene = new_scene(&mut f.ids);
        scene.name = (*name).into();
        f.save_map(&scene, &path(name));
    }
    let asked = f.send(Intent::NewCollection);
    let [Event::AskPath(PathRequest::Save { suggested, .. })] = asked.as_slice() else {
        panic!("asks where to keep it: {asked:?}");
    };
    assert_eq!(suggested, "Campaign.slothcollection");
    f.send(Intent::Answer(Answer::Path(Some("/maps/campaign".into()))));
    if !maps.is_empty() {
        f.send(Intent::AddMapsToCollection);
        let paths = maps.iter().map(|m| path(m)).collect();
        assert_eq!(f.send(Intent::Answer(Answer::Paths(paths))), vec![]);
        f.send(Intent::PickCollectionRow(0));
    }
    f
}

#[test]
fn a_collection_is_stored_with_every_change_and_opens_again() {
    let mut f = campaign(&["gate", "inn"]);
    f.send(Intent::AddCollectionCategory(" City ".into()));
    f.send(Intent::AddCollectionCategory("Sewers".into()));
    f.send(Intent::NewMapInCollection {
        name: "rats".into(),
        size: Point::new(12.0, 9.0),
    });
    let shown = [
        "campaign (3 maps)",
        "  City (1 map)",
        "    Sewers (1 map)",
        "      >*rats",
        "  gate",
        "  inn",
    ];
    assert_eq!(rows(&f), shown);
    assert_eq!(f.stored("/maps/rats.slothmap").size.x, 12.0);
    assert_eq!(f.stored("/maps/rats.slothmap").name, "rats");

    let mut settings = Settings::default();
    f.session.store_settings(&mut settings);
    f.send(Intent::CloseCollection);
    assert_eq!(f.session.collection_view(), None);
    f.session.restore_settings(&settings);
    assert_eq!(rows(&f)[3], "      *rats", "as it was");

    f.send(Intent::CloseCollection);
    let asked = f.send(Intent::OpenCollection);
    let [Event::AskPath(PathRequest::Open { filters })] = asked.as_slice() else {
        panic!("asks for the file: {asked:?}");
    };
    assert_eq!(filters[0].extensions, ["slothcollection"]);
    f.send(Intent::Answer(Answer::Path(Some(FILE.into()))));
    assert_eq!(view(&f).rows.len(), 6);
}

#[test]
fn switching_keeps_changes_undo_and_view_without_asking() {
    let mut f = campaign(&["gate", "inn"]);
    pick(&mut f, "gate");
    f.edit();
    f.send(Intent::Zoom {
        at: Point::new(0.0, 0.0),
        factor: 2.0,
    });
    let camera = f.session.camera();
    let generation = f.session.document().generation();
    assert_eq!(pick(&mut f, "inn"), vec![], "asks nothing");
    assert_eq!(f.objects(), 0);
    assert_eq!(rows(&f)[1..], ["  gate (unsaved)", "  >*inn"]);
    assert_eq!(view(&f).unsaved, 1);
    assert_eq!(
        f.recovery.list().unwrap().len(),
        1,
        "the map left has its recovery copy at once"
    );
    assert_eq!(pick(&mut f, "gate"), vec![]);
    assert_eq!(f.objects(), 1);
    assert_eq!(f.session.document().generation(), generation, "kept warm");
    assert_eq!(f.session.camera(), camera);
    f.send(Intent::Undo);
    assert_eq!(f.objects(), 0, "with its undo steps");
}

#[test]
fn save_all_saves_the_maps_set_aside_too() {
    let mut f = campaign(&["gate", "inn"]);
    for name in ["gate", "inn"] {
        pick(&mut f, name);
        f.edit();
    }
    f.send(Intent::SaveAllMaps);
    assert_eq!(status(&mut f), "Saved 2 maps");
    assert_eq!(view(&f).unsaved, 0);
    assert_eq!(f.stored("/maps/gate.slothmap").objects.len(), 1);
    assert_eq!(f.stored("/maps/inn.slothmap").objects.len(), 1);
    assert!(f.recovery.list().unwrap().is_empty());

    f.edit();
    f.break_storage();
    let failed = f.send(Intent::SaveAllMaps);
    assert!(
        matches!(failed.as_slice(), [Event::Error { message, .. }] if message.contains("inn: ")),
        "{failed:?}"
    );
    assert_eq!(view(&f).unsaved, 1, "still there");
}

#[test]
fn closing_asks_about_every_map_with_unsaved_changes() {
    let mut f = campaign(&["gate", "inn", "keep"]);
    for name in ["gate", "inn", "keep"] {
        pick(&mut f, name);
        f.edit();
    }
    let ask = |map: &str| vec![Event::AskSaveChanges { map: map.into() }];
    let choose = |choice| Intent::Answer(Answer::SaveChanges(choice));
    assert_eq!(f.send(Intent::Close), ask("keep"));
    assert_eq!(f.send(choose(SaveChoice::Save)), ask("gate"));
    assert!(!f.session.take_close_allowed());
    assert_eq!(f.send(choose(SaveChoice::Discard)), ask("inn"));
    assert_eq!(f.send(choose(SaveChoice::Cancel)), vec![]);
    assert!(!f.session.take_close_allowed(), "cancelled");
    assert_eq!(f.objects(), 1, "that map stays open with its changes");
    assert_eq!(f.send(Intent::Close), ask("inn"));
    assert_eq!(f.send(choose(SaveChoice::Save)), vec![]);
    assert!(f.session.take_close_allowed());
    assert_eq!(f.stored("/maps/keep.slothmap").objects.len(), 1);
    assert_eq!(f.stored("/maps/gate.slothmap").objects.len(), 0);
    assert_eq!(f.stored("/maps/inn.slothmap").objects.len(), 1);
    assert!(f.recovery.list().unwrap().is_empty());
}

#[test]
fn a_map_outside_the_collection_is_asked_about_before_switching() {
    let mut f = campaign(&["gate"]);
    f.edit();
    let asked = pick(&mut f, "gate");
    assert!(matches!(asked.as_slice(), [Event::AskSaveChanges { .. }]));
    f.send(Intent::Answer(Answer::SaveChanges(SaveChoice::Cancel)));
    assert_eq!(f.objects(), 1);
    pick(&mut f, "gate");
    f.send(Intent::Answer(Answer::SaveChanges(SaveChoice::Discard)));
    assert_eq!(f.session.document().path(), Some(path("gate").as_path()));
}

#[test]
fn the_open_map_is_saved_first_then_added() {
    let mut f = campaign(&[]);
    f.edit();
    f.send(Intent::AddCollectionCategory("City".into()));
    let asked = f.send(Intent::AddOpenMapToCollection);
    assert!(matches!(
        asked.as_slice(),
        [Event::AskPath(PathRequest::Save { .. })]
    ));
    f.send(Intent::Answer(Answer::Path(Some("/maps/hall".into()))));
    assert_eq!(rows(&f)[1..], ["  City (1 map)", "    >*hall"]);
    f.send(Intent::AddOpenMapToCollection);
    assert_eq!(status(&mut f), "That map is in the collection already");
}

#[test]
fn entries_are_renamed_moved_and_taken_out() {
    let mut f = campaign(&["gate", "inn"]);
    f.send(Intent::AddCollectionCategory("City".into()));
    f.send(Intent::AddCollectionCategory("Old town".into()));
    f.send(Intent::RenameCollectionCategory("Docks".into()));
    assert_eq!(view(&f).categories, ["campaign", "City", "City › Docks"]);
    assert_eq!(view(&f).parent, 1);
    pick(&mut f, "gate");
    f.send(Intent::MoveInCollection(2));
    pick(&mut f, "inn");
    f.send(Intent::MoveInCollection(2));
    f.send(Intent::StepInCollection(1));
    let docks = ["    Docks (2 maps)", "      >*inn", "      gate"];
    assert_eq!(rows(&f)[2..], docks);

    pick(&mut f, "City");
    f.send(Intent::FoldCollectionRow(1));
    assert_eq!(rows(&f), ["campaign (2 maps)", "  >City (2 maps)"]);
    f.send(Intent::FoldCollectionRow(1));
    f.send(Intent::RemoveFromCollection);
    assert_eq!(rows(&f)[..2], [">campaign (2 maps)", "  Docks (2 maps)"]);
    assert!(!view(&f).movable, "the collection itself stays");
    f.send(Intent::RemoveFromCollection);
    f.send(Intent::RenameCollectionCategory("The war".into()));
    assert_eq!(view(&f).rows[0].name, "The war");
    pick(&mut f, "gate");
    f.send(Intent::RemoveFromCollection);
    assert!(f.repository_has(&path("gate")), "the file stays");
    let stored = f.collections.load(Path::new(FILE)).unwrap();
    assert_eq!(stored.maps().len(), 1);
}

#[test]
fn a_missing_map_is_marked_and_can_be_located() {
    let mut f = campaign(&["gate"]);
    f.send(Intent::AddMapsToCollection);
    f.send(Intent::Answer(Answer::Paths(vec![path("moved")])));
    assert_eq!(rows(&f)[2], "  >moved (missing)");
    assert_eq!(pick(&mut f, "moved"), vec![]);
    assert!(status(&mut f).contains("isn't there any more"));
    assert!(view(&f).missing);
    let scene = new_scene(&mut f.ids);
    f.save_map(&scene, Path::new("/new/moved.slothmap"));
    f.send(Intent::LocateCollectionMap);
    f.send(Intent::Answer(Answer::Path(Some(
        "/new/moved.slothmap".into(),
    ))));
    assert_eq!(rows(&f)[2], "  >moved");
    pick(&mut f, "moved");
    assert_eq!(rows(&f)[2], "  >*moved");
}

#[test]
fn a_new_map_never_replaces_a_file() {
    let mut f = campaign(&["gate"]);
    let named = |name: &str| Intent::NewMapInCollection {
        name: name.into(),
        size: Point::new(5.0, 5.0),
    };
    f.send(named("gate"));
    // Joined as the session does: with `\` on Windows.
    let gate = Path::new("/maps").join("gate.slothmap");
    let there = format!("There is a map {} already", gate.display());
    assert!(status(&mut f).starts_with(&there));
    f.send(named("../gate"));
    assert!(status(&mut f).contains("can't be a file's name"));
    assert_eq!(f.stored("/maps/gate.slothmap").size, Point::new(40.0, 30.0));
    assert_eq!(view(&f).rows.len(), 2);
}

#[test]
fn a_change_that_cannot_be_stored_is_taken_back() {
    let mut f = campaign(&["gate"]);
    let before = view(&f);
    f.break_storage();
    let failed = f.send(Intent::AddCollectionCategory("City".into()));
    assert!(matches!(
        failed.as_slice(),
        [Event::Error { title, .. }] if title == "Could not save the collection"
    ));
    assert_eq!(view(&f), before);
}

#[test]
fn opening_or_saving_over_a_map_set_aside_minds_its_changes() {
    let mut f = campaign(&["gate", "inn"]);
    pick(&mut f, "gate");
    f.edit();
    pick(&mut f, "inn");
    // Through the file dialog: the changes aren't lost to the file.
    f.send(Intent::OpenMap);
    f.send(Intent::Answer(Answer::Path(Some(path("gate")))));
    assert_eq!(f.objects(), 1);
    // Saving another map over it: that is the file now.
    pick(&mut f, "inn");
    f.send(Intent::SaveMapAs);
    f.send(Intent::Answer(Answer::Path(Some(path("gate")))));
    assert_eq!(f.objects(), 0);
    assert_eq!(view(&f).unsaved, 0);
    assert!(f.recovery.list().unwrap().is_empty());
}

#[test]
fn only_a_few_unchanged_maps_stay_in_memory() {
    let names = ["a", "b", "c", "d", "e", "f"];
    let mut f = campaign(&names);
    pick(&mut f, "a");
    let first = f.session.document().generation();
    for name in &names[1..] {
        pick(&mut f, name);
    }
    pick(&mut f, "a");
    assert_ne!(f.session.document().generation(), first, "read again");
    let again = f.session.document().generation();
    pick(&mut f, "f");
    pick(&mut f, "a");
    assert_eq!(f.session.document().generation(), again);
}

#[test]
fn a_crash_s_copies_of_several_maps_are_all_restored() {
    let mut f = campaign(&["gate", "inn"]);
    for name in ["gate", "inn"] {
        let scene = f.stored(&path(name).to_string_lossy());
        let key = format!("{:032x}", scene.id.0);
        f.recovery.store(&key, Some(&path(name)), &scene).unwrap();
    }
    f.send(Intent::OfferRecoveries);
    let next = f.send(Intent::Answer(Answer::Restore(true)));
    assert!(matches!(next.as_slice(), [Event::AskRestore { .. }]));
    assert_eq!(f.send(Intent::Answer(Answer::Restore(true))), vec![]);
    assert_eq!(view(&f).unsaved, 2);
    f.send(Intent::SaveAllMaps);
    assert!(f.recovery.list().unwrap().is_empty(), "the old copies too");
}

#[test]
fn a_portal_finds_its_map_in_the_collection_after_it_moved() {
    let mut f = campaign(&["gate", "inn"]);
    pick(&mut f, "gate");
    let area = Rect {
        min: Point::new(1.0, 1.0),
        max: Point::new(2.0, 2.0),
    };
    let mut inn = f.stored("/maps/inn.slothmap");
    let anchor = {
        let mut doc = Document::new(inn.clone());
        let level = inn.level.id;
        portals::add_portal(doc.editor_mut(), &mut f.ids, area, level, None).unwrap();
        inn = doc.scene().clone();
        inn.portals[0].anchor.id
    };
    f.save_map(&inn, &path("inn"));
    let level = f.session.document().scene().level.id;
    let editor = f.session.document_mut().editor_mut();
    let door = portals::add_portal(editor, &mut f.ids, area, level, None).unwrap();
    let old = Some("before/inn.slothmap".to_string());
    portals::link_elsewhere(editor, door, &inn, anchor, old).unwrap();
    f.session.selection_mut().set_portal(Some(door));

    assert_eq!(f.send(Intent::PortalFollow), vec![], "asks nothing");
    assert_eq!(f.session.document().path(), Some(path("inn").as_path()));
    assert_eq!(view(&f).unsaved, 1, "the link is kept");
    pick(&mut f, "gate");
    let target = &f.session.document().scene().portal(door).unwrap().target;
    assert!(matches!(target, Target::Elsewhere { .. }));
}

#[test]
fn a_packed_collection_is_opened_unpacked() {
    let mut f = campaign(&["gate", "inn"]);
    pick(&mut f, "gate");
    f.send(Intent::AddLevel { below: false });
    let pack = |f: &mut Fixture, to: &str| {
        let asked = f.send(Intent::PackCollection);
        let [Event::AskPath(PathRequest::Save { suggested, .. })] = asked.as_slice() else {
            panic!("asks where to: {asked:?}");
        };
        assert_eq!(suggested, "campaign (packed).slothcollection");
        f.send(Intent::Answer(Answer::Path(Some(to.into()))))
    };
    let refused = pack(&mut f, FILE);
    assert!(matches!(refused.as_slice(), [Event::Error { .. }]));
    assert_eq!(pack(&mut f, "/share/trip"), vec![]);
    let told = &f.session.activities()[0];
    assert_eq!(
        told.text,
        "Packed 2 maps into /share/trip.slothcollection – 1 map as last saved"
    );
    assert_eq!(told.files.len(), 1, "can be handed on");

    f.send(Intent::OpenCollection);
    let packed = Some("/share/trip.slothcollection".into());
    assert_eq!(f.send(Intent::Answer(Answer::Path(packed))), vec![]);
    assert_eq!(status(&mut f), "Unpacked the collection into /share/trip");
    assert_eq!(rows(&f).len(), 3);
}

#[test]
fn a_new_collection_never_lands_in_a_map_s_file() {
    let mut f = Fixture::new();
    let mut scene = new_scene(&mut f.ids);
    scene.name = "Crypt".into();
    f.save_map(&scene, &path("Crypt"));
    f.send(Intent::NewCollection);
    f.send(Intent::Answer(Answer::Path(Some(path("Crypt")))));
    assert!(f.repository_has(&path("Crypt")), "the map is still there");
    assert_eq!(
        f.session.collection_path(),
        Some(Path::new("/maps/Crypt.slothcollection"))
    );
}

#[test]
fn a_name_completed_to_a_taken_one_asks_before_replacing() {
    let mut f = campaign(&["Crypt"]);
    f.send(Intent::NewCollection);
    let typed = || Answer::Path(Some("/maps/campaign".into()));
    let asked = f.send(Intent::Answer(typed()));
    let [Event::AskReplaceFiles { files, .. }] = asked.as_slice() else {
        panic!("asks: {asked:?}");
    };
    assert_eq!(files, &["campaign.slothcollection"]);
    f.send(Intent::Answer(Answer::ReplaceFiles(false)));
    assert_eq!(view(&f).rows.len(), 2, "the collection with its map stays");
    f.send(Intent::NewCollection);
    f.send(Intent::Answer(typed()));
    f.send(Intent::Answer(Answer::ReplaceFiles(true)));
    assert_eq!(view(&f).rows.len(), 1, "a new, empty one");
}

#[test]
fn a_file_gets_its_ending_and_keeps_the_dots_of_its_name() {
    let named = |name: &str| {
        with_extension(name.into(), "slothmap")
            .display()
            .to_string()
    };
    assert_eq!(named("/m/Ruins"), "/m/Ruins.slothmap");
    assert_eq!(named("/m/Ruins v1.2"), "/m/Ruins v1.2.slothmap");
    assert_eq!(named("/m/Ruins.SlothMap"), "/m/Ruins.SlothMap");
    assert_eq!(named("/m/Ruins.slothcollection"), "/m/Ruins.slothmap");
}
