//! Scenarios of searching and narrowing the library, picking assets and
//! dragging them onto the map.

use mapsloth_application::ports::{AssetFacets, AssetQuery, AssetSummary, FacetCount, TagSet};
use mapsloth_domain::{geometry::Point, scene::ContentHash};
use mapsloth_plugin_api::{Handled, PointerEvent, Tool, ToolContext};

use crate::{Event, Intent, PLACE_TOOL, SELECT_TOOL, tests::Fixture};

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
    let (third, query, changed) = search(&f.send(Intent::LibraryChanged));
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
