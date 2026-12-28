//! Scenarios of the "Ready for the VTT?" checklist, the command registry
//! and the command palette.

use mapsloth_application::{
    doors::{self, DoorLook},
    lights,
    walls::{self, WallSnap},
};
use mapsloth_domain::{
    color::Appearance,
    door::DoorKind,
    geometry::Point,
    scene::{ContentHash, GridKind},
    wall::Blocking,
};
use mapsloth_plugin_api::{PointerEvent, Tool, ToolContext};

use crate::{CheckState, Event, Intent, SELECT_TOOL, ViewSwitches, WindowChoice, tests::Fixture};

fn status(f: &mut Fixture) -> String {
    f.session.take_status().unwrap_or_default()
}

fn titles(f: &Fixture) -> Vec<String> {
    f.session
        .checklist()
        .iter()
        .map(|r| r.title.clone())
        .collect()
}

fn wall(f: &mut Fixture, from: (f64, f64), to: (f64, f64)) {
    let points = [
        WallSnap::Grid(Point::new(from.0, from.1)),
        WallSnap::Grid(Point::new(to.0, to.1)),
    ];
    let editor = f.session.document_mut().editor_mut();
    walls::add_wall(editor, &mut f.ids, &points, Blocking::default()).unwrap();
}

#[test]
fn a_new_map_is_ready_and_rechecked_only_when_it_changes() {
    let mut f = Fixture::new();
    f.send(Intent::Check { force: false });
    assert_eq!(
        titles(&f),
        [
            "Walls: no overlaps",
            "Doors fit a medium token",
            "No missing assets"
        ]
    );
    assert_eq!(
        f.session.checklist()[2].detail,
        "The map uses no assets yet"
    );
    assert_eq!(f.session.checklist_issues(), 0);
    assert!(
        f.session
            .checklist()
            .iter()
            .all(|r| r.state == CheckState::Ok)
    );
    let asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
    f.session
        .document_mut()
        .place_object(
            &mut f.ids,
            asset,
            Point::new(1.0, 1.0),
            Appearance::default(),
        )
        .unwrap();
    f.send(Intent::Check { force: false });
    let missing = f.session.checklist().last().unwrap().clone();
    assert_eq!(missing.title, "Assets: 1 missing", "the map changed");
    assert_eq!(missing.state, CheckState::Warn);
    assert_eq!(f.session.checklist_issues(), 1);
}

#[test]
fn lights_in_daylight_and_levels_without_stairs_are_pointed_out() {
    let mut f = Fixture::new();
    let editor = f.session.document_mut().editor_mut();
    lights::place_light(editor, &mut f.ids, Point::new(3.0, 3.0), None).unwrap();
    f.send(Intent::AddLevel { below: false });
    f.send(Intent::Check { force: true });
    let rows = f.session.checklist();
    let stairs = rows.iter().find(|r| r.title == "No stairs between levels");
    assert_eq!(stairs.map(|r| r.state), Some(CheckState::Note));
    let light = rows
        .iter()
        .find(|r| r.title == "1 Light, darkness Daylight")
        .expect("a light row");
    assert_eq!(light.state, CheckState::Warn);
    f.send(Intent::SetDarkness(0.7));
    f.send(Intent::Check { force: false });
    assert!(titles(&f).contains(&"1 Light, darkness Night".to_string()));
}

#[test]
fn overlapping_walls_are_fixed_from_the_checklist() {
    let mut f = Fixture::new();
    wall(&mut f, (1.0, 1.0), (6.0, 1.0));
    wall(&mut f, (1.0, 1.0), (6.0, 1.0));
    f.send(Intent::Check { force: true });
    let walls = f.session.checklist()[0].clone();
    assert_eq!(walls.title, "Walls: 1 overlap");
    assert_eq!(walls.action, "Fix");
    f.send(Intent::CheckAction(0));
    assert_eq!(status(&mut f), "Fixed 1 overlap on every level");
    assert_eq!(
        f.session.checklist()[0].title,
        "Walls: no overlaps",
        "checked again"
    );
}

#[test]
fn show_goes_to_a_narrow_door_on_its_level() {
    let mut f = Fixture::new();
    wall(&mut f, (1.0, 1.0), (9.0, 1.0));
    let editor = f.session.document_mut().editor_mut();
    doors::place_door(
        editor,
        &mut f.ids,
        Point::new(5.0, 1.0),
        0.5,
        0.5,
        DoorKind::Door,
        DoorLook::default(),
    )
    .unwrap()
    .unwrap();
    f.send(Intent::AddLevel { below: false });
    f.send(Intent::Check { force: true });
    let doors = f.session.checklist()[1].clone();
    assert_eq!(doors.title, "Doors: 1 narrower than a cell");
    assert_eq!(doors.action, "Show");
    f.send(Intent::CheckAction(1));
    assert_eq!(status(&mut f), "A narrow door on Ground floor");
    assert_eq!(f.session.document().scene().level.name, "Ground floor");
    let camera = f.session.camera().expect("centred on it");
    assert!(
        camera.center.distance(Point::new(5.0, 1.0)) < 0.5,
        "{camera:?}"
    );
    assert!(camera.zoom >= 48.0);
}

/// A Select and a Wall tool.
fn with_tools() -> Fixture {
    struct Named(&'static str, &'static str, char);
    impl Tool for Named {
        fn id(&self) -> &str {
            self.0
        }
        fn name(&self) -> &str {
            self.1
        }
        fn shortcut(&self) -> Option<char> {
            Some(self.2)
        }
        fn hint(&self) -> &str {
            ""
        }
        fn pointer(&mut self, _: &mut ToolContext, _: &PointerEvent) {}
    }
    let mut f = Fixture::with_tools(vec![
        Box::new(Named(SELECT_TOOL, "Select", '1')),
        Box::new(Named("mapsloth.wall", "Wall", 'w')),
    ]);
    f.send(Intent::SelectTool(SELECT_TOOL.into()));
    f
}

#[test]
fn the_registry_lists_every_command_and_whether_it_can_run() {
    let mut f = with_tools();
    let find = |f: &Fixture, id: &str| {
        f.session
            .commands(&ViewSwitches::default())
            .into_iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("no {id}"))
    };
    let wall = find(&f, "tool:mapsloth.wall");
    assert_eq!(
        (wall.label.as_str(), wall.detail.as_str()),
        ("Wall tool", "W")
    );
    assert!(!find(&f, "undo").enabled, "nothing to undo");
    assert!(!find(&f, "paste").enabled, "nothing copied");
    f.send(Intent::SetGridKind(GridKind::HexRow));
    assert!(find(&f, "undo").enabled);
    assert_eq!(find(&f, "grid:1").detail, "current");
    let switches = ViewSwitches {
        legend: true,
        ..ViewSwitches::default()
    };
    let legend = f
        .session
        .commands(&switches)
        .into_iter()
        .find(|c| c.id == "legend")
        .unwrap();
    assert_eq!(legend.detail, "on – switch off");
    assert_eq!(find(&f, "level:0").detail, "current");
}

#[test]
fn commands_run_in_the_session_or_go_to_the_window() {
    let mut f = with_tools();
    f.send(Intent::RunCommand("tool:mapsloth.wall".into()));
    assert_eq!(f.session.active_tool().unwrap().id, "mapsloth.wall");
    f.send(Intent::RunCommand("grid:2".into()));
    assert_eq!(f.session.document().scene().grid.kind, GridKind::HexColumn);
    f.send(Intent::RunCommand("darkness:3".into()));
    assert_eq!(f.session.document().scene().darkness, 1.0);
    f.send(Intent::RunCommand("select:same-asset".into()));
    assert_eq!(
        status(&mut f),
        "Select an object first; this selects every one like it"
    );
    assert_eq!(
        f.send(Intent::RunCommand("send:1".into())),
        vec![Event::OpenSendDialog(1)]
    );
    assert_eq!(
        f.send(Intent::RunCommand("undo".into())),
        vec![Event::WindowCommand("undo".into())],
        "the window's menus run it"
    );
    f.send(Intent::RunCommand("fix-walls".into()));
    assert_eq!(status(&mut f), "No overlapping walls to fix");
}

#[test]
fn the_palette_finds_commands_stamps_and_assets() {
    let mut f = with_tools();
    f.send(Intent::PaletteOpened {
        switches: ViewSwitches::default(),
        choices: vec![WindowChoice {
            id: "theme:parchment".into(),
            label: "Theme: Parchment".into(),
            current: true,
        }],
    });
    let rows = f.session.palette_rows();
    assert_eq!(rows.len(), 8, "the first commands");
    assert!(rows[0].head && rows[0].group == "Commands");
    f.send(Intent::PaletteSearch("wall".into()));
    let labels: Vec<String> = f
        .session
        .palette_rows()
        .into_iter()
        .map(|r| r.label)
        .collect();
    assert_eq!(labels[0], "Wall tool");
    assert!(labels.contains(&"Fix overlapping walls".to_string()));
    // What the window has to choose is its own to do.
    f.send(Intent::PaletteSearch("parch".into()));
    assert_eq!(f.session.palette_rows()[0].detail, "current");
    assert_eq!(
        f.send(Intent::RunPaletteRow(0)),
        vec![Event::WindowCommand("theme:parchment".into())]
    );
    // Assets follow from the library, looked up in the background.
    let before = f.session.palette_revision();
    f.send(Intent::PaletteSearch("crate".into()));
    for _ in 0..500 {
        f.send(Intent::Poll);
        if f.session.palette_revision() > before + 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let rows = f.session.palette_rows();
    let crate_row = rows.iter().find(|r| r.label == "Crate").expect("found");
    assert!(crate_row.head);
    assert_eq!(
        (crate_row.group.as_str(), crate_row.detail.as_str()),
        ("Assets", "Props")
    );
    // Running the asset's row picks it.
    let index = rows.iter().position(|r| r.label == "Crate").unwrap();
    f.send(Intent::RunPaletteRow(index));
    assert!(f.session.picked_asset().is_some());
}

/// A touch UI (ADR-0109) gets the tools' touch hints and the session's
/// own texts worded for touch.
#[test]
fn a_touch_ui_gets_texts_worded_for_touch() {
    struct Worded;
    impl Tool for Worded {
        fn id(&self) -> &str {
            "worded"
        }
        fn name(&self) -> &str {
            "Worded"
        }
        fn hint(&self) -> &str {
            "Click it"
        }
        fn touch_hint(&self) -> &str {
            "Tap it"
        }
        fn pointer(&mut self, _: &mut ToolContext, _: &PointerEvent) {}
    }
    let mut f = Fixture::with_tools(vec![Box::new(Worded)]);
    assert_eq!(f.session.tools()[0].hint, "Click it");
    f.session.set_touch(true);
    assert_eq!(f.session.tools()[0].hint, "Tap it");
    f.send(Intent::Paste(None));
    let said = status(&mut f);
    assert!(
        said.contains("Duplicate") && !said.contains("Ctrl"),
        "{said}"
    );
}
