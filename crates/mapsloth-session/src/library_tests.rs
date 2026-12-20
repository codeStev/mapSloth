//! Scenarios of searching and narrowing the library, picking assets and
//! dragging them onto the map.

use mapsloth_application::{
    document::new_scene,
    ports::{AssetFacets, AssetQuery, AssetSummary, FacetCount, PrefabStore, TagSet},
    testing::EmptyAssetLibrary,
};
use mapsloth_domain::{
    geometry::{Point, Transform},
    id::{LayerId, ObjectId},
    scene::{ContentHash, PlacedObject, Scene},
};
use mapsloth_plugin_api::{Handled, PointerEvent, Tool, ToolContext};

use crate::{Event, FileRow, Intent, PLACE_TOOL, SELECT_TOOL, tests::Fixture};

/// A tool with a library category that may work with picked assets.
struct Kind {
    id: &'static str,
    category: &'static str,
    takes_assets: bool,
}

impl Tool for Kind {
    fn id(&self) -> &str {
        self.id
    }
    fn name(&self) -> &str {
        self.id
    }
    fn hint(&self) -> &str {
        ""
    }
    fn asset_category(&self) -> &str {
        self.category
    }
    fn pointer(&mut self, _: &mut ToolContext, _: &PointerEvent) {}
    fn asset_picked(&mut self, _: &mut ToolContext, _: &ContentHash) -> Handled {
        if self.takes_assets {
            Handled::Yes
        } else {
            Handled::No
        }
    }
}

/// Select, Place, and Terrain (category `terrain`, works with assets).
fn fixture() -> Fixture {
    let tool = |id, category, takes_assets| -> Box<dyn Tool> {
        Box::new(Kind {
            id,
            category,
            takes_assets,
        })
    };
    let mut f = Fixture::with_tools(vec![
        tool(SELECT_TOOL, "", false),
        tool(PLACE_TOOL, "objects", false),
        tool("mapsloth.terrain", "terrain", true),
    ]);
    f.send(Intent::SelectTool(SELECT_TOOL.into()));
    f
}

fn hash(n: char) -> ContentHash {
    ContentHash::parse(&format!("sha256-{}", n.to_string().repeat(64))).unwrap()
}

fn asset(n: char) -> AssetSummary {
    AssetSummary {
        hash: hash(n),
        name: format!("Asset {n}"),
        category: "objects".into(),
        pack: "pack".into(),
        width: 256,
        height: 256,
        colorable: false,
        wall_mounted: false,
        tintable: false,
    }
}

/// The search asked for by `events` (exactly one).
fn search(events: &[Event]) -> (u64, AssetQuery, bool) {
    let found: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::SearchAssets {
                generation,
                query,
                library_changed,
            } => Some((*generation, query.clone(), *library_changed)),
            _ => None,
        })
        .collect();
    let [one] = found.as_slice() else {
        panic!("one search: {events:?}");
    };
    one.clone()
}

fn shown(f: &Fixture) -> Vec<String> {
    f.session
        .assets_shown()
        .iter()
        .map(|a| a.name.clone())
        .collect()
}

#[test]
fn only_the_newest_search_is_shown_from_the_top() {
    let mut f = fixture();
    let (first, query, _) = search(&f.send(Intent::SearchAssets("oak".into())));
    assert_eq!(query.text, "oak");
    let (second, _, _) = search(&f.send(Intent::SearchAssets("oak tree".into())));
    f.send(Intent::AssetsFound {
        generation: first,
        items: vec![asset('a')],
    });
    assert!(shown(&f).is_empty(), "an older search");
    let revision = f.session.assets_revision();
    f.send(Intent::AssetsFound {
        generation: second,
        items: vec![asset('b')],
    });
    assert_eq!(shown(&f), ["Asset b"]);
    assert_ne!(f.session.assets_revision(), revision);
    assert!(f.session.take_scroll_to_top(), "a new search");
    assert!(!f.session.take_scroll_to_top(), "once");
    // After an import the same search runs again, keeping the position.
    f.session.search_assets(true);
    let (third, query, changed) = search(&f.send(Intent::Poll));
    assert!(changed, "cached counts are stale");
    assert_eq!(query.text, "oak tree");
    f.send(Intent::AssetsFound {
        generation: third,
        items: vec![asset('b'), asset('c')],
    });
    assert!(!f.session.take_scroll_to_top());
}

#[test]
fn for_this_tool_follows_the_active_tool() {
    let mut f = fixture();
    let (_, query, _) = search(&f.send(Intent::LibraryForTool(true)));
    assert_eq!(query.category, None, "the Select tool has no assets");
    let (_, query, _) = search(&f.send(Intent::SelectTool("mapsloth.terrain".into())));
    assert_eq!(query.category.as_deref(), Some("terrain"));
    let (_, query, _) = search(&f.send(Intent::LibraryForTool(false)));
    assert_eq!(query.category, None);
    let events = f.send(Intent::SelectTool(PLACE_TOOL.into()));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::SearchAssets { .. })),
        "off: switching tools doesn't search"
    );
}

#[test]
fn recent_shows_the_picked_assets_newest_first() {
    let mut f = fixture();
    for n in ['a', 'b', 'a'] {
        f.send(Intent::PickAsset(hash(n)));
    }
    assert_eq!(f.session.recent_assets(), [hash('a'), hash('b')]);
    let (generation, _, _) = search(&f.send(Intent::LibraryRecent(true)));
    f.send(Intent::AssetsFound {
        generation,
        items: vec![asset('b'), asset('c'), asset('a')],
    });
    assert_eq!(shown(&f), ["Asset a", "Asset b"], "only the recent ones");
    f.session.restore_recent_assets(vec![hash('c')]);
    assert_eq!(f.session.recent_assets(), [hash('c')]);
}

#[test]
fn a_picked_asset_is_placed_unless_the_tool_works_with_it() {
    let mut f = fixture();
    let (generation, _, _) = search(&f.send(Intent::SearchAssets(String::new())));
    f.send(Intent::AssetsFound {
        generation,
        items: vec![asset('a')],
    });
    assert_eq!(f.dispatch(Intent::PickAsset(hash('a'))).0, Handled::No);
    assert_eq!(f.session.active_tool().unwrap().id, PLACE_TOOL);
    assert_eq!(f.session.picked_asset(), Some(&hash('a')));
    assert_eq!(
        f.session.take_status().as_deref(),
        Some("Placing “Asset a”: click on the map (Esc or Select (1) to stop)")
    );
    f.send(Intent::SelectTool("mapsloth.terrain".into()));
    assert_eq!(f.dispatch(Intent::PickAsset(hash('a'))).0, Handled::Yes);
    assert_eq!(f.session.active_tool().unwrap().id, "mapsloth.terrain");
    assert_eq!(
        f.session.take_status().as_deref(),
        Some("Picked “Asset a” – it's used by this tool's options")
    );
}

fn facets() -> AssetFacets {
    let count = |value: &str, label: &str, count| FacetCount {
        value: value.into(),
        label: label.into(),
        count,
    };
    AssetFacets {
        categories: vec![count("objects", "objects", 3)],
        packs: vec![count("FA01", "FA Assets", 3)],
        tag_sets: vec![TagSet {
            name: "[FA] Decor".into(),
            count: 2,
            tags: vec![count("[FA] Rugs", "[FA] Rugs", 2)],
        }],
        tags: vec![count("[FA] Rugs", "[FA] Rugs", 2)],
    }
}

#[test]
fn browse_filters_narrow_the_search_and_show_in_the_tree() {
    let mut f = fixture();
    let (generation, _, _) = search(&f.send(Intent::SearchAssets(String::new())));
    f.send(Intent::FacetsFound {
        generation: generation - 1,
        facets: facets(),
    });
    assert_eq!(f.session.filter_rows().len(), 4, "old counts: headers only");
    f.send(Intent::FacetsFound {
        generation,
        facets: facets(),
    });
    let keys = |f: &Fixture| -> Vec<String> {
        f.session.filter_rows().into_iter().map(|r| r.key).collect()
    };
    assert_eq!(
        keys(&f),
        ["h:categories", "c:objects", "h:packs", "h:sets", "h:tags"],
        "categories open at first"
    );
    f.send(Intent::PickFilter("h:packs".into()));
    let (_, query, _) = search(&f.send(Intent::PickFilter("p:FA01".into())));
    assert_eq!(query.pack.as_deref(), Some("FA01"));
    assert_eq!(f.session.filters().summary(), "FA Assets");
    let pack = f
        .session
        .filter_rows()
        .into_iter()
        .find(|r| r.key == "p:FA01")
        .unwrap();
    assert!(pack.selected);
    assert_eq!(pack.count, Some(3));
    // A tag set stands for its tags; picking it again drops it.
    f.send(Intent::ToggleFilter("h:sets".into()));
    let (_, query, _) = search(&f.send(Intent::PickFilter("s:[FA] Decor".into())));
    assert_eq!(query.tags, ["[FA] Rugs"]);
    let (_, query, _) = search(&f.send(Intent::PickFilter("s:[FA] Decor".into())));
    assert!(query.tags.is_empty());
    let (_, query, _) = search(&f.send(Intent::ClearFilters));
    assert_eq!(
        query,
        AssetQuery {
            limit: usize::MAX,
            ..AssetQuery::default()
        }
    );
}

#[test]
fn a_dragged_asset_previews_on_the_map_and_stays_when_let_go() {
    let mut f = fixture();
    let objects = |f: &Fixture| f.session.document().scene().objects.len();
    let drag = |at: Option<Point>| Intent::DragAsset {
        asset: hash('a'),
        at,
        ctrl: false,
    };
    f.send(drag(None));
    assert_eq!(objects(&f), 0, "not over the map yet");
    assert!(f.session.dragging_asset());
    assert_eq!(f.session.picked_asset(), Some(&hash('a')));
    f.send(drag(Some(Point::new(320.0, 240.0))));
    assert_eq!(objects(&f), 1, "a preview");
    assert!(f.session.document().editor().in_transaction());
    let first = f.session.document().scene().objects[0].transform.position;
    f.send(drag(Some(Point::new(400.0, 240.0))));
    let moved = f.session.document().scene().objects[0].transform.position;
    assert!(moved.x > first.x, "it follows the cursor");
    f.send(drag(None));
    assert_eq!(objects(&f), 0, "leaving the map takes it back");
    f.send(drag(Some(Point::new(320.0, 240.0))));
    f.send(Intent::DropAsset);
    assert_eq!(objects(&f), 1);
    assert!(!f.session.dragging_asset());
    assert!(!f.session.document().editor().in_transaction());
    assert_eq!(
        f.session.take_status().as_deref(),
        Some("Placed – Ctrl+Z takes it back")
    );
    assert!(f.session.selection().is_empty(), "not selected");
    f.send(Intent::Undo);
    assert_eq!(objects(&f), 0, "one undo step");
}

#[test]
fn esc_takes_a_dragged_preview_back_until_the_drag_ends() {
    let mut f = fixture();
    let drag = |at| Intent::DragAsset {
        asset: hash('a'),
        at: Some(at),
        ctrl: false,
    };
    f.send(drag(Point::new(320.0, 240.0)));
    f.send(Intent::Cancel);
    assert!(f.session.dragging_asset(), "the drag goes on");
    assert!(f.session.document().scene().objects.is_empty());
    f.send(drag(Point::new(330.0, 240.0)));
    assert!(
        f.session.document().scene().objects.is_empty(),
        "no new preview"
    );
    f.session.take_status();
    f.send(Intent::DropAsset);
    assert_eq!(f.session.take_status(), None, "nothing placed");
    assert!(f.session.guides().is_empty());
    // The next drag previews again.
    f.send(drag(Point::new(320.0, 240.0)));
    assert_eq!(f.session.document().scene().objects.len(), 1);
}

fn prefab(f: &mut Fixture, name: &str, objects: u64) -> Scene {
    let mut scene = new_scene(&mut f.ids);
    scene.name = name.into();
    for i in 0..objects {
        let x = f64::from(u32::try_from(i).unwrap());
        scene.objects.push(PlacedObject {
            id: ObjectId(100 + u128::from(i)),
            layer: LayerId(1),
            asset: hash('a'),
            transform: Transform::at(Point::new(x, 0.0)),
            appearance: Default::default(),
            clip: None,
            opaque: Default::default(),
        });
    }
    f.prefabs.save(&scene).unwrap();
    scene
}

fn stamps(f: &Fixture) -> Vec<(String, String)> {
    f.session
        .stamps_shown()
        .into_iter()
        .map(|s| (s.name.clone(), s.contents.clone()))
        .collect()
}

#[test]
fn the_stamps_tab_follows_the_store() {
    let mut f = fixture();
    let barrels = prefab(&mut f, "Barrels", 3);
    prefab(&mut f, "Altar", 1);
    assert!(stamps(&f).is_empty(), "read when the tab opens");
    f.send(Intent::RefreshStamps);
    assert_eq!(
        stamps(&f),
        [
            ("Altar".to_string(), "1 object".to_string()),
            ("Barrels".to_string(), "3 objects".to_string())
        ]
    );
    // Renamed and deleted elsewhere (the Stamp tool).
    let mut renamed = barrels;
    renamed.name = "Barrel stack".into();
    f.prefabs.save(&renamed).unwrap();
    let altar = f
        .session
        .stamp_names()
        .into_iter()
        .find(|(_, name)| name == "Altar")
        .unwrap()
        .0;
    f.prefabs.remove(&altar).unwrap();
    let revision = f.session.stamps_revision();
    f.send(Intent::RefreshStamps);
    assert_ne!(f.session.stamps_revision(), revision);
    assert_eq!(
        stamps(&f),
        [("Barrel stack".to_string(), "3 objects".to_string())]
    );
}

#[test]
fn the_stamp_search_finds_every_word_of_the_name() {
    let mut f = fixture();
    for name in ["Barrel stack", "Altar", "Broken barrels"] {
        prefab(&mut f, name, 1);
    }
    f.send(Intent::RefreshStamps);
    let found = |f: &Fixture| -> Vec<String> { stamps(f).into_iter().map(|(n, _)| n).collect() };
    f.send(Intent::SearchStamps("BARREL".into()));
    assert_eq!(found(&f), ["Barrel stack", "Broken barrels"]);
    f.send(Intent::SearchStamps("barrel  broken".into()));
    assert_eq!(found(&f), ["Broken barrels"]);
    assert_eq!(
        (f.session.stamps_shown().len(), f.session.stamp_total()),
        (1, 3)
    );
    // Kept when the store is read again.
    prefab(&mut f, "Barrel heap broken", 1);
    f.send(Intent::RefreshStamps);
    assert_eq!(found(&f), ["Barrel heap broken", "Broken barrels"]);
}

#[test]
fn without_a_stamp_tool_picking_a_stamp_says_so() {
    let mut f = fixture();
    assert_eq!(f.dispatch(Intent::PickPrefab("cart".into())).0, Handled::No);
    assert_eq!(
        f.session.take_status().as_deref(),
        Some("No tool stamps prefabs")
    );
    assert_eq!(f.dispatch(Intent::OpenPrefabTool).0, Handled::No);
    assert_eq!(
        f.session.take_status().as_deref(),
        Some("No tool stamps prefabs")
    );
}

#[test]
fn the_file_row_shows_the_selected_asset_or_the_one_being_placed() {
    let mut f = fixture();
    assert_eq!(f.session.file_row(), None);
    f.send(Intent::PickAsset(hash('b')));
    let row = f.session.file_row().expect("the Place tool's asset");
    assert_eq!(
        row,
        FileRow {
            asset: hash('b'),
            picked: true
        }
    );
    assert_eq!(
        f.session.file_row_title(&row, &EmptyAssetLibrary),
        "Picked asset: Missing asset"
    );
    let id = f
        .session
        .document_mut()
        .place_object(
            &mut f.ids,
            hash('a'),
            Point::new(1.0, 1.0),
            Default::default(),
        )
        .unwrap();
    f.session.selection_mut().set([id]);
    let row = f.session.file_row().unwrap();
    assert_eq!(
        row,
        FileRow {
            asset: hash('a'),
            picked: false
        }
    );
    assert_eq!(f.session.file_row_title(&row, &EmptyAssetLibrary), "File");
    f.session.selection_mut().clear();
    f.send(Intent::SelectTool(SELECT_TOOL.into()));
    assert_eq!(f.session.file_row(), None, "not placing any more");
}

#[test]
fn ctrl_turns_snapping_off_while_dragging() {
    let mut f = fixture();
    let drag = |ctrl| Intent::DragAsset {
        asset: hash('a'),
        at: Some(Point::new(333.0, 247.0)),
        ctrl,
    };
    let position = |f: &Fixture| f.session.document().scene().objects[0].transform.position;
    f.send(drag(false));
    let snapped = position(&f);
    // The asset is 1 × 1 cells (placeholder size): edges on cell lines.
    assert_eq!(snapped.x.fract().abs(), 0.5, "snapped: {snapped:?}");
    f.send(drag(true));
    let free = position(&f);
    let camera = f.session.camera().unwrap();
    let cursor = camera.screen_to_world(Point::new(333.0, 247.0), Point::new(640.0, 480.0));
    assert!(free.distance(cursor) < 1e-9, "free: {free:?} at {cursor:?}");
}

#[test]
fn tag_sets_open_and_a_single_tag_or_category_filters() {
    let mut f = fixture();
    let (generation, _, _) = search(&f.send(Intent::SearchAssets(String::new())));
    f.send(Intent::FacetsFound {
        generation,
        facets: facets(),
    });
    f.send(Intent::ToggleFilter("h:sets".into()));
    f.send(Intent::ToggleFilter("h:tags".into()));
    f.send(Intent::ToggleFilter("s:[FA] Decor".into()));
    let rows = f.session.filter_rows();
    let rugs: Vec<_> = rows.iter().filter(|r| r.key == "t:[FA] Rugs").collect();
    assert_eq!(rugs.len(), 2, "under its set and under All tags");
    assert_eq!(rugs[0].depth, 2);
    assert_eq!(rugs[1].depth, 1);
    let (_, query, _) = search(&f.send(Intent::PickFilter("t:[FA] Rugs".into())));
    assert_eq!(query.tags, ["[FA] Rugs"]);
    assert!(
        !f.session
            .filter_rows()
            .iter()
            .any(|r| r.key == "s:[FA] Decor" && r.selected),
        "the tag, not the set"
    );
    let (_, query, _) = search(&f.send(Intent::PickFilter("c:objects".into())));
    assert_eq!(query.category.as_deref(), Some("objects"));
    assert_eq!(f.session.filters().summary(), "objects · [FA] Rugs");
}
