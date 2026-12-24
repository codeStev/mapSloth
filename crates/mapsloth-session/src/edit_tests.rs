//! Scenarios of selecting, editing, the clipboard, the palette colour, the
//! map's settings and the view.

use mapsloth_application::{
    camera::Camera,
    doors::{self, DoorLook},
    lights,
    selection::{self, Element, Selection},
    walls::{self, WallSnap},
};
use mapsloth_domain::{
    color::{Appearance, Color},
    door::{DoorKind, DoorState},
    geometry::Point,
    id::{LightId, ObjectId},
    scene::{ContentHash, GridKind},
    wall::Blocking,
};
use mapsloth_plugin_api::Handled;

use crate::{Answer, Event, Intent, Side, darkness_index, tests::Fixture};

fn asset() -> ContentHash {
    ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap()
}

/// Places an object at `(x, y)`.
fn place(f: &mut Fixture, x: f64, y: f64) -> ObjectId {
    f.session
        .document_mut()
        .place_object(&mut f.ids, asset(), Point::new(x, y), Appearance::default())
        .unwrap()
}

fn light(f: &mut Fixture) -> LightId {
    let editor = f.session.document_mut().editor_mut();
    lights::place_light(editor, &mut f.ids, Point::new(3.0, 3.0), None).unwrap()
}

fn status(f: &mut Fixture) -> String {
    f.session.take_status().unwrap_or_default()
}

fn position(f: &Fixture, id: ObjectId) -> Point {
    f.session
        .document()
        .scene()
        .object(id)
        .unwrap()
        .transform
        .position
}

#[test]
fn select_all_then_delete_removes_the_objects_and_undo_brings_them_back() {
    let mut f = Fixture::new();
    place(&mut f, 1.0, 1.0);
    place(&mut f, 2.0, 2.0);
    f.send(Intent::SelectAll);
    assert_eq!(status(&mut f), "2 objects selected");
    f.send(Intent::Delete);
    assert_eq!(status(&mut f), "Deleted 2 objects – Nothing selected");
    assert!(f.session.document().scene().objects.is_empty());
    f.send(Intent::Undo);
    assert!(status(&mut f).starts_with("Undid "));
    assert_eq!(f.session.document().scene().objects.len(), 2);
    f.send(Intent::Redo);
    assert!(status(&mut f).starts_with("Redid "));
    f.send(Intent::Redo);
    assert_eq!(status(&mut f), "Nothing to redo");
}

#[test]
fn undo_forgets_what_it_took_away_from_the_selection() {
    let mut f = Fixture::new();
    let id = place(&mut f, 1.0, 1.0);
    let lamp = light(&mut f);
    f.session.selection_mut().set([id]);
    f.send(Intent::Undo); // the light
    f.session.selection_mut().set_light(Some(lamp));
    assert!(f.session.selection().contains(id), "still there");
    f.send(Intent::Undo); // the object
    assert!(f.session.selection().is_empty());
    assert_eq!(f.session.selection().element(), None, "the light is gone");
}

#[test]
fn the_selected_element_is_deleted_when_no_objects_are_selected() {
    let mut f = Fixture::new();
    let lamp = light(&mut f);
    f.session.selection_mut().set_light(Some(lamp));
    f.send(Intent::Delete);
    assert_eq!(status(&mut f), "Light deleted");
    assert!(f.session.document().scene().light(lamp).is_none());
    assert_eq!(f.session.selection().element(), None);
    f.send(Intent::Delete);
    assert_eq!(status(&mut f), "Nothing selected");
}

#[test]
fn moving_turning_and_scaling_need_a_selection() {
    let mut f = Fixture::new();
    let id = place(&mut f, 1.0, 1.0);
    f.send(Intent::Nudge(Point::new(1.0, 0.0)));
    assert_eq!(status(&mut f), "Nothing selected");
    assert_eq!(position(&f, id), Point::new(1.0, 1.0));
    f.session.selection_mut().set([id]);
    f.send(Intent::Nudge(Point::new(1.0, 0.0)));
    assert_eq!(status(&mut f), "Moved – 1 object selected");
    assert_eq!(position(&f, id), Point::new(2.0, 1.0));
    f.send(Intent::Rotate(90.0));
    assert_eq!(status(&mut f), "Rotated by 90° – 1 object selected");
    f.send(Intent::Scale(0.5));
    assert_eq!(status(&mut f), "Scaled down – 1 object selected");
    let transform = f.session.document().scene().object(id).unwrap().transform;
    assert_eq!(transform.rotation, 90.0);
    assert_eq!(transform.scale, Point::new(0.5, 0.5));
}

#[test]
fn a_copy_pastes_a_cell_off_or_at_the_cursor_and_is_selected() {
    let mut f = Fixture::new();
    f.send(Intent::Paste(None));
    assert_eq!(
        status(&mut f),
        "Nothing to paste – copy objects with Ctrl+C"
    );
    let id = place(&mut f, 4.0, 4.0);
    f.send(Intent::Copy { cut: false });
    assert_eq!(status(&mut f), "Select objects to copy them");
    f.session.selection_mut().set([id]);
    f.send(Intent::Copy { cut: false });
    assert_eq!(
        status(&mut f),
        "Copied 1 object – Ctrl+V pastes at the cursor"
    );
    f.send(Intent::Paste(None));
    assert_eq!(status(&mut f), "Pasted 1 object");
    let pasted = f.session.selection().ids().to_vec();
    assert_eq!(pasted.len(), 1);
    assert_ne!(pasted[0], id, "a new object");
    assert_eq!(position(&f, pasted[0]), Point::new(5.0, 5.0));

    // At the cursor: the view is fitted first, the map's middle is there.
    f.send(Intent::Paste(Some(Point::new(320.0, 240.0))));
    let at = f.session.selection().ids()[0];
    let camera = f.session.camera().expect("fitted for the cursor");
    let world = camera.screen_to_world(Point::new(320.0, 240.0), Point::new(640.0, 480.0));
    assert_eq!(position(&f, at), world);
}

#[test]
fn cutting_removes_the_objects_and_the_copy_outlives_the_map() {
    let mut f = Fixture::new();
    let id = place(&mut f, 4.0, 4.0);
    f.session.selection_mut().set([id]);
    f.send(Intent::Copy { cut: true });
    assert_eq!(status(&mut f), "Cut 1 object – Nothing selected");
    assert!(f.session.document().scene().objects.is_empty());
    f.send(Intent::NewMap(Point::new(10.0, 10.0)));
    f.send(Intent::Answer(Answer::SaveChanges(
        crate::SaveChoice::Discard,
    )));
    f.send(Intent::Paste(None));
    assert_eq!(status(&mut f), "Pasted 1 object");
    assert_eq!(f.session.document().scene().objects.len(), 1);
}

#[test]
fn another_map_forgets_the_selection_and_the_view() {
    let mut f = Fixture::new();
    let id = place(&mut f, 1.0, 1.0);
    f.session.selection_mut().set([id]);
    f.send(Intent::Pan(Point::new(5.0, 0.0)));
    assert!(f.session.camera().is_some());
    f.send(Intent::NewMap(Point::new(10.0, 10.0)));
    f.send(Intent::Answer(Answer::SaveChanges(
        crate::SaveChoice::Discard,
    )));
    assert!(f.session.selection().is_empty());
    assert_eq!(f.session.camera(), None, "fitted again on the next frame");
}

#[test]
fn panning_and_zooming_fit_the_view_first() {
    let mut f = Fixture::new();
    f.send(Intent::Pan(Point::new(10.0, 0.0)));
    let camera = f.session.camera().unwrap();
    let fitted = Camera::fit(f.session.document().scene().size, Point::new(640.0, 480.0));
    assert_eq!(camera.center.x, fitted.center.x - 10.0 / fitted.zoom);
    let at = Point::new(100.0, 100.0);
    let under = camera.screen_to_world(at, Point::new(640.0, 480.0));
    f.send(Intent::Zoom { at, factor: 2.0 });
    let zoomed = f.session.camera().unwrap();
    assert_eq!(zoomed.zoom, camera.zoom * 2.0);
    let still = zoomed.screen_to_world(at, Point::new(640.0, 480.0));
    assert!(
        still.distance(under) < 1e-9,
        "the point under the cursor stays"
    );
    f.send(Intent::FitView);
    assert_eq!(f.session.camera(), None);
}

#[test]
fn esc_cancels_step_by_step() {
    let mut f = Fixture::new();
    let id = place(&mut f, 1.0, 1.0);
    // An open edit is rolled back.
    f.session
        .document_mut()
        .editor_mut()
        .begin_transaction("drag");
    let editor = f.session.document_mut().editor_mut();
    selection::move_selection(
        editor,
        &{
            let mut s = Selection::default();
            s.set([id]);
            s
        },
        Point::new(3.0, 0.0),
    )
    .unwrap();
    f.session.selection_mut().set([id]);
    assert_eq!(f.dispatch(Intent::Cancel).0, Handled::No);
    assert_eq!(status(&mut f), "Cancelled");
    assert_eq!(position(&f, id), Point::new(1.0, 1.0));
    assert!(f.session.selection().contains(id), "the selection stays");
    // Then the selection goes.
    f.send(Intent::Cancel);
    assert_eq!(status(&mut f), "Nothing selected");
    assert!(f.session.selection().is_empty());
}

#[test]
fn a_palette_colour_is_for_new_objects_or_recolours_the_selected_light() {
    let mut f = Fixture::new();
    let red = Color::from_hex("#ff0000");
    f.send(Intent::PickColor(red));
    assert_eq!(status(&mut f), "New colorable objects get #ff0000");
    assert_eq!(f.session.color(), red);
    let lamp = light(&mut f);
    f.session.selection_mut().set_light(Some(lamp));
    let blue = Color::from_hex("#0000ff");
    f.send(Intent::PickColor(blue));
    assert_eq!(status(&mut f), "Light color #0000ff");
    assert_eq!(f.session.color(), red, "new objects keep theirs");
    assert_eq!(
        Some(f.session.document().scene().light(lamp).unwrap().color),
        blue
    );
    // Objects that take no colour (no asset is colourable here).
    let id = place(&mut f, 1.0, 1.0);
    f.session.selection_mut().set([id]);
    f.send(Intent::PickColor(None));
    assert_eq!(status(&mut f), "No colorable object selected");
    assert_eq!(f.session.color(), None);
    f.send(Intent::RecolorSelection(red));
    assert_eq!(status(&mut f), "Nothing to recolour");
}

#[test]
fn the_selected_light_switches_and_grows() {
    let mut f = Fixture::new();
    f.send(Intent::ToggleSelected);
    assert_eq!(f.session.take_status(), None, "nothing to switch");
    let lamp = light(&mut f);
    f.session
        .selection_mut()
        .select_element(Element::Light(lamp));
    let before = f.session.document().scene().light(lamp).unwrap().clone();
    f.send(Intent::ToggleSelected);
    assert_eq!(status(&mut f), "Light switched");
    assert!(!f.session.document().scene().light(lamp).unwrap().on);
    f.send(Intent::ResizeLight(2.0));
    let after = f.session.document().scene().light(lamp).unwrap();
    assert_eq!(after.dim, before.dim * 2.0);
}

#[test]
fn grid_and_darkness_changes_are_undo_steps_unless_nothing_changes() {
    let mut f = Fixture::new();
    f.send(Intent::SetGridKind(GridKind::Square));
    assert_eq!(f.session.take_status(), None, "already square");
    f.send(Intent::SetGridKind(GridKind::HexRow));
    assert_eq!(status(&mut f), "Grid changed");
    f.send(Intent::SetDarkness(0.7));
    assert_eq!(darkness_index(f.session.document().scene().darkness), 2);
    f.send(Intent::Undo);
    f.send(Intent::Undo);
    assert_eq!(f.session.document().scene().grid.kind, GridKind::Square);
}

#[test]
fn removing_cells_asks_first_when_things_end_up_outside() {
    let mut f = Fixture::new();
    let size = f.session.document().scene().size;
    // Growing never asks; the view moves with the content.
    f.send(Intent::Pan(Point::new(0.0, 0.0)));
    let center = f.session.camera().unwrap().center;
    assert_eq!(
        f.send(Intent::ResizeMap {
            side: Side::Left,
            cells: 2
        }),
        vec![]
    );
    assert_eq!(
        status(&mut f),
        format!(
            "Added 2 columns; the map is {} × {} cells",
            size.x + 2.0,
            size.y
        )
    );
    assert_eq!(f.session.camera().unwrap().center.x, center.x + 2.0);
    // Shrinking past an object asks.
    place(&mut f, 0.5, 0.5);
    let asked = f.send(Intent::ResizeMap {
        side: Side::Left,
        cells: -3,
    });
    let [Event::AskShrinkMap { lost }] = asked.as_slice() else {
        panic!("asks: {asked:?}");
    };
    assert!(lost.contains("object"), "{lost}");
    f.send(Intent::Answer(Answer::ShrinkMap(false)));
    assert_eq!(status(&mut f), "The map keeps its size");
    assert_eq!(f.session.document().scene().size.x, size.x + 2.0);
    f.send(Intent::ResizeMap {
        side: Side::Left,
        cells: -3,
    });
    f.send(Intent::Answer(Answer::ShrinkMap(true)));
    assert_eq!(f.session.document().scene().size.x, size.x - 1.0);
}

#[test]
fn arranging_needs_a_selection() {
    let mut f = Fixture::new();
    f.send(Intent::Arrange(crate::Arrange::ToFront));
    assert_eq!(
        status(&mut f),
        "Select objects to move them back or forward"
    );
    let id = place(&mut f, 1.0, 1.0);
    f.session.selection_mut().set([id]);
    f.send(Intent::Arrange(crate::Arrange::Forward));
    assert_eq!(status(&mut f), "Nothing overlapping to move past");
}

#[test]
fn a_selected_wall_or_door_is_deleted_and_a_door_opens() {
    let mut f = Fixture::new();
    let editor = f.session.document_mut().editor_mut();
    let points = [
        WallSnap::Grid(Point::new(1.0, 1.0)),
        WallSnap::Grid(Point::new(9.0, 1.0)),
    ];
    let wall = walls::add_wall(editor, &mut f.ids, &points, Blocking::default()).unwrap();
    let editor = f.session.document_mut().editor_mut();
    let door = doors::place_door(
        editor,
        &mut f.ids,
        Point::new(5.0, 1.0),
        0.5,
        1.0,
        DoorKind::Door,
        DoorLook::default(),
    )
    .unwrap()
    .unwrap();
    f.session.selection_mut().set_door(Some(door));
    f.send(Intent::ToggleSelected);
    assert_eq!(status(&mut f), "Door opened/closed");
    assert_eq!(
        f.session.document().scene().door(door).unwrap().state,
        DoorState::Open
    );
    f.send(Intent::Delete);
    assert_eq!(status(&mut f), "Door deleted");
    f.session.selection_mut().set_wall(Some(wall));
    f.send(Intent::Delete);
    assert_eq!(status(&mut f), "Wall deleted");
    assert!(f.session.document().scene().walls.is_empty());
}
