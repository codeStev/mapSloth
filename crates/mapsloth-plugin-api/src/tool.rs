//! Interactive editing tools (ADR-0036): input in grid units, a preview
//! overlay and a tool panel described as data. The UI routes input to the
//! active tool and draws what it describes; tools change the scene only
//! through commands.

use std::{collections::BTreeMap, fmt, sync::Arc};

use mapsloth_application::{
    camera::Camera,
    editor::SceneEditor,
    ports::{AssetLookup, DecodedImage, IdGenerator},
    selection::{Element, Selection, SelectionColor},
    snap::{SnapMode, SnapSettings, for_placing},
};
use mapsloth_domain::{
    color::{Appearance, Color},
    door::DoorSound,
    geometry::{Point, Rect},
    id::{DoorId, LayerId},
    scene::{ContentHash, Scene},
};

/// A press that moves more than this many logical pixels is a drag.
pub const CLICK_SLOP: f64 = 4.0;

/// How much farther a finger reaches than a mouse or a pen: 8 px become
/// 24, half Material's 48 dp touch target (ADR-0097).
pub const FINGER: f64 = 3.0;

/// A mouse button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// The primary button.
    Left,
    /// The secondary button.
    Right,
    /// The wheel button.
    Middle,
}

/// Modifier keys held during an event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// Shift is held.
    pub shift: bool,
    /// Held Ctrl turns snapping off.
    pub ctrl: bool,
    /// Alt is held.
    pub alt: bool,
}

/// What the pointer is (ADR-0103).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PointerKind {
    /// A mouse (or a platform that doesn't say).
    #[default]
    Mouse,
    /// A finger.
    Touch,
    /// A pen's tip.
    Pen,
    /// A pen's eraser end: brushes erase with it.
    Eraser,
}

/// What the pointer did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerPhase {
    /// A button went down.
    Press,
    /// The pointer moved with the button down.
    Drag,
    /// The button went up.
    Release,
    /// The pointer moved with no button down.
    Hover,
}

/// A pointer event on the map. Tools get the left button only; the host
/// pans with the right and middle buttons (a tool's way to take a point
/// back is [`ToolKey::Delete`], Backspace).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerEvent {
    /// What happened.
    pub phase: PointerPhase,
    /// The button (the pressed one while dragging; `Left` when hovering).
    pub button: Button,
    /// Position in grid units.
    pub world: Point,
    /// Position in logical pixels from the map area's top-left corner.
    pub screen: Point,
    /// Modifier keys held.
    pub modifiers: Modifiers,
    /// How hard a pen presses, 0 to 1 (`None`: the pointer doesn't say,
    /// full strength). Brushes multiply their strength by it (ADR-0103).
    pub pressure: Option<f32>,
    /// What the pointer is.
    pub kind: PointerKind,
}

impl PointerEvent {
    /// The share of a brush's strength this event paints with: the
    /// pressure, or all of it without one.
    pub fn strength(&self) -> f64 {
        self.pressure.map_or(1.0, |p| f64::from(p.clamp(0.0, 1.0)))
    }

    /// Whether a pen's eraser end did this: brushes erase.
    pub fn is_eraser(&self) -> bool {
        self.kind == PointerKind::Eraser
    }
}

/// A key the active tool may handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKey {
    /// Enter: finish what is being drawn.
    Enter,
    /// Esc: cancel what is being drawn.
    Escape,
    /// Delete or Backspace: in a draft, takes the last point back.
    Delete,
    /// A character key without Ctrl.
    Char(char),
}

/// Whether a tool used a key (else the host handles it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handled {
    /// The tool used the key.
    Yes,
    /// The host handles the key.
    No,
}

/// The mouse cursor over the map.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Cursor {
    /// The arrow.
    #[default]
    Default,
    /// Cross hairs, for placing and drawing.
    Crosshair,
    /// An open hand, for moving the view.
    Grab,
}

/// Tells a click from a drag: a press that stays within [`CLICK_SLOP`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Click {
    start: Point,
    dragged: bool,
}

impl Click {
    /// A press at screen point `start`.
    pub fn press(start: Point) -> Self {
        Self {
            start,
            dragged: false,
        }
    }

    /// The pointer moved to screen point `p`; returns whether it is a drag now.
    pub fn moved(&mut self, p: Point) -> bool {
        self.dragged |= p.distance(self.start) > CLICK_SLOP;
        self.dragged
    }

    /// Whether the press moved beyond the slop.
    pub fn dragged(&self) -> bool {
        self.dragged
    }

    /// Screen point of the press.
    pub fn start(&self) -> Point {
        self.start
    }
}

/// What a tool sees: the scene, the selection, the view and the view settings
/// settings. Given to the read-only calls ([`Tool::overlay`], [`Tool::panel`]).
#[derive(Clone, Copy)]
pub struct ToolView<'a> {
    /// The scene being edited.
    pub scene: &'a Scene,
    /// Selected objects and element.
    pub selection: &'a Selection,
    /// The current view.
    pub camera: Camera,
    /// Map area size in logical pixels.
    pub view_size: Point,
    /// Snapping as set in the status bar (see [`ToolView::snap`]).
    pub snap: SnapSettings,
    /// Asset sizes and properties.
    pub assets: &'a dyn AssetLookup,
    /// The asset picked in the asset browser.
    pub picked_asset: Option<&'a ContentHash>,
    /// The palette color; `None` keeps assets' own colors.
    pub color: Option<Color>,
    /// The layer new objects go on (`None`: the map has no object layer).
    pub target_layer: Option<LayerId>,
    /// The pointer is a finger (touch): pick distances grow to a finger's
    /// size ([`ToolView::reach`], [`ToolView::pixels`]).
    pub finger: bool,
    /// The UI is used by touch and pen (Android), not mouse and keyboard:
    /// texts say so ([`ToolView::says`], ADR-0109).
    pub touch: bool,
}

impl ToolView<'_> {
    /// How a new object of `asset` looks: the palette color on colorable
    /// assets' red mask, or as a tint on grey textures meant to be tinted.
    pub fn appearance(&self, asset: &ContentHash) -> Appearance {
        self.appearance_in(asset, self.color)
    }

    /// How a new object of `asset` looks in `color` (`None`: its own colors).
    pub fn appearance_in(&self, asset: &ContentHash, color: Option<Color>) -> Appearance {
        Appearance {
            mask_color: color.filter(|_| self.assets.colorable(asset)),
            tint: color.filter(|_| self.assets.tintable(asset)),
        }
    }

    /// A pick distance of `pixels` logical pixels in grid units at the
    /// current zoom; a finger's is [`FINGER`] times as far.
    pub fn reach(&self, pixels: f64) -> f64 {
        self.pixels(pixels) / self.camera.zoom
    }

    /// The text for the UI in use (ADR-0109): `mouse` for mouse and
    /// keyboard, `touch` for touch and pen (Tap, Done, Cancel, the Snap
    /// switch, the pen's button, the Library).
    pub fn says<'t>(&self, mouse: &'t str, touch: &'t str) -> &'t str {
        if self.touch { touch } else { mouse }
    }

    /// A pick distance of `pixels` logical pixels on the screen, for the
    /// pointer in use: a finger's is [`FINGER`] times as far (a fingertip
    /// covers what a mouse or a pen points at exactly).
    pub fn pixels(&self, pixels: f64) -> f64 {
        if self.finger { pixels * FINGER } else { pixels }
    }

    /// Grid point `p` in screen coordinates.
    pub fn to_screen(&self, p: Point) -> Point {
        self.camera.world_to_screen(p, self.view_size)
    }

    /// The snapping for putting a new asset down with `modifiers`
    /// ([`snap::for_placing`](mapsloth_application::snap::for_placing)):
    /// where it is put, Ctrl snaps it to the grid.
    pub fn placing_snap(&self, modifiers: Modifiers) -> SnapSettings {
        for_placing(self.snap, modifiers.ctrl)
    }

    /// The snapping that applies with `modifiers`: holding Ctrl toggles it,
    /// off when snapping is on, to grid cells and objects when it is off.
    pub fn snap(&self, modifiers: Modifiers) -> SnapSettings {
        if !modifiers.ctrl {
            return self.snap;
        }
        if self.snap.mode == SnapMode::Off && !self.snap.objects {
            SnapSettings {
                mode: SnapMode::Cells,
                objects: true,
                threshold: self.snap.threshold,
            }
        } else {
            SnapSettings {
                mode: SnapMode::Off,
                objects: false,
                threshold: 0.0,
            }
        }
    }
}

/// What a tool may change: everything in [`ToolView`] plus the editor
/// (every scene change is a command, ADR-0006), the selection, the camera,
/// new ids and the status message.
pub struct ToolContext<'a> {
    /// Executes commands on the scene, with undo and transactions.
    pub editor: &'a mut SceneEditor,
    /// Selected objects and element.
    pub selection: &'a mut Selection,
    /// The view (the Pan tool moves it).
    pub camera: &'a mut Camera,
    /// Source of ids for new elements.
    pub ids: &'a mut dyn IdGenerator,
    /// Map area size in logical pixels.
    pub view_size: Point,
    /// Snapping as set in the status bar (see [`ToolView::snap`]).
    pub snap: SnapSettings,
    /// Asset sizes and properties.
    pub assets: &'a dyn AssetLookup,
    /// The asset picked in the asset browser.
    pub picked_asset: Option<&'a ContentHash>,
    /// The palette color; `None` keeps assets' own colors.
    pub color: Option<Color>,
    /// The layer new objects go on (`None`: the map has no object layer).
    pub target_layer: Option<LayerId>,
    /// The status bar message; tools say what happened or went wrong.
    pub status: &'a mut String,
    /// Set to play a door's opening and closing in the map view (a
    /// preview, the door's state stays; ADR-0069).
    pub preview_door: &'a mut Option<DoorId>,
    /// Set to hear a door sound (ADR-0085), as the VTT plays it.
    pub preview_sound: &'a mut Option<DoorSound>,
    /// Set to the key of a prefab just saved from the selection: the tool
    /// that stamps prefabs gets it ([`Tool::prefab_picked`]) once the user
    /// switches there, unless something else is selected by then.
    pub saved_prefab: &'a mut Option<String>,
    /// The pointer is a finger (touch), as [`ToolView::finger`].
    pub finger: bool,
    /// The UI is used by touch and pen, as [`ToolView::touch`].
    pub touch: bool,
}

impl ToolContext<'_> {
    /// A read-only view of the same state.
    pub fn view(&self) -> ToolView<'_> {
        ToolView {
            scene: self.editor.scene(),
            selection: self.selection,
            camera: *self.camera,
            view_size: self.view_size,
            snap: self.snap,
            assets: self.assets,
            picked_asset: self.picked_asset,
            color: self.color,
            target_layer: self.target_layer,
            finger: self.finger,
            touch: self.touch,
        }
    }

    /// The scene being edited.
    pub fn scene(&self) -> &Scene {
        self.editor.scene()
    }

    /// Shows `message` in the status bar.
    pub fn say(&mut self, message: impl Into<String>) {
        *self.status = message.into();
    }
}

/// How an overlay shape looks. A closed set, so all tools look alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// What is being drawn (wall points, polygon outline).
    Draft,
    /// The segment that the next click would add.
    Next,
    /// A selected element.
    Highlight,
    /// A problem (overlapping walls).
    Warning,
    /// Something to know (a narrow door).
    Notice,
    /// The outline of a brush.
    Brush,
    /// How far a brush's soft edge reaches: drawn fainter than [`Style::Brush`].
    BrushEdge,
    /// A box selecting what is in it.
    Selection,
}

/// An image a tool shows (e.g. a baked preview). Equal when it is the same
/// image, so panels and overlays aren't rebuilt for an unchanged one.
#[derive(Clone)]
pub struct Picture(pub Arc<DecodedImage>);

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Picture({}×{})", self.0.width, self.0.height)
    }
}

/// A preview drawn over the map, in grid units.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// A polyline; `closed` joins the last point to the first.
    Line {
        /// Corner points.
        points: Vec<Point>,
        /// Whether the line returns to the first point.
        closed: bool,
        /// How it looks.
        style: Style,
    },
    /// Dots (handles, polygon points).
    Dots {
        /// Dot centers.
        points: Vec<Point>,
        /// How they look.
        style: Style,
    },
    /// A circle.
    Circle {
        /// Center.
        center: Point,
        /// Radius in grid units.
        radius: f64,
        /// How it looks.
        style: Style,
    },
    /// A rectangle (e.g. an area being dragged).
    Rect {
        /// The area.
        rect: Rect,
        /// How it looks.
        style: Style,
    },
    /// A short text whose top-left corner is at `at` (e.g. naming an area).
    Label {
        /// Top-left corner in grid units.
        at: Point,
        /// The text.
        text: String,
    },
    /// The selection's transform handles around `rect`: corner handles to
    /// scale and a round handle above it to rotate.
    Handles {
        /// The selection's bounding box.
        rect: Rect,
    },
    /// An alignment guide across the whole view: a vertical line at x =
    /// `at` or a horizontal one at y = `at`.
    Guide {
        /// Vertical (else horizontal).
        vertical: bool,
        /// Where it is, in grid units.
        at: f64,
    },
    /// A see-through image (e.g. what a click would stamp).
    Image {
        /// The image.
        picture: Picture,
        /// Where `origin` goes on the map.
        at: Point,
        /// The point of the image placed at `at`, in cells from its top-left.
        origin: Point,
        /// The image's size in cells.
        size: Point,
        /// Clockwise turn around `origin`, in degrees.
        rotation: f64,
    },
}

/// One control in a tool panel. `id`s are the tool's own; events name them.
#[derive(Debug, Clone, PartialEq)]
pub enum Widget {
    /// A heading over the controls below it.
    Caption(String),
    /// Small help text.
    Hint(String),
    /// A drop-down menu.
    Menu {
        /// Names the menu in events.
        id: String,
        /// The entries.
        options: Vec<String>,
        /// Index of the entry shown.
        selected: usize,
    },
    /// A slider; it sends [`PanelEvent::Slider`] while dragged and
    /// [`PanelEvent::SliderDone`] when let go.
    Slider {
        /// Names the slider in events.
        id: String,
        /// Shown above the slider.
        label: String,
        /// Left end.
        min: f64,
        /// Right end.
        max: f64,
        /// Current position.
        value: f64,
    },
    /// A number, e.g. a length: a slider plus a field to type the value.
    /// The value is in the tool's own unit (grid cells for lengths); the
    /// host shows and takes it multiplied by `scale`, followed by `unit`
    /// (e.g. feet: `scale` = the cell size). Dragging sends
    /// [`PanelEvent::Slider`] and [`PanelEvent::SliderDone`]; a typed value
    /// (Enter or leaving the field) sends both at once.
    Number {
        /// Names the number in events.
        id: String,
        /// Shown above it.
        label: String,
        /// The slider's left end.
        min: f64,
        /// The slider's right end (typed values may go beyond it, up to `limit`).
        max: f64,
        /// The largest value that may be typed.
        limit: f64,
        /// Current value.
        value: f64,
        /// Shown value per tool value (1: as it is).
        scale: f64,
        /// Shown after the value, e.g. `ft (0.25 cells)`.
        unit: String,
    },
    /// A push button.
    Button {
        /// Names the button in events.
        id: String,
        /// The button text.
        label: String,
        /// Whether it can be pressed.
        enabled: bool,
    },
    /// A text field. Single-line fields send [`PanelEvent::TextDone`] on
    /// Enter and when they lose the focus after a change; every change
    /// sends [`PanelEvent::Text`].
    TextField {
        /// Names the field in events.
        id: String,
        /// Shown above the field (empty: none).
        label: String,
        /// The text shown.
        value: String,
        /// Shown while the field is empty.
        placeholder: String,
        /// A multi-line text area instead of a single line.
        multiline: bool,
    },
    /// Assets with thumbnails (e.g. texture slots, a list of assets to
    /// mix). Clicking one sends [`PanelEvent::ListPick`]; dropping an asset
    /// from the browser sends [`PanelEvent::Drop`].
    Assets {
        /// Names the widget in events.
        id: String,
        /// The entries, top to bottom.
        items: Vec<AssetItem>,
        /// Shown when there are no entries.
        empty: String,
        /// Entries get a × that sends [`PanelEvent::Remove`].
        removable: bool,
        /// Where assets dragged from the browser may be dropped.
        drops: Drops,
    },
    /// An image (e.g. a preview), turned clockwise by `rotation` degrees.
    Image {
        /// The image.
        picture: Picture,
        /// Clockwise turn in degrees.
        rotation: f64,
    },
    /// Rows to pick from.
    List {
        /// Names the list in events.
        id: String,
        /// The rows, top to bottom.
        rows: Vec<ListRow>,
        /// Shown when there are no rows.
        empty: String,
    },
    /// Options side by side, one of them on (e.g. Paint | Erase); a click
    /// sends [`PanelEvent::Menu`]. With a `label`, it is shown on the left
    /// as a section title and the options compact on the right.
    Choice {
        /// Names the choice in events.
        id: String,
        /// Section title on the left (empty: the options fill the row).
        label: String,
        /// The options, left to right.
        options: Vec<String>,
        /// Index of the option that is on.
        selected: usize,
    },
    /// Assets as a grid of tiles with their names under them (e.g. the
    /// textures a brush paints with); any number may be selected. Clicking
    /// one sends [`PanelEvent::ListPick`], its × (if `removable`)
    /// [`PanelEvent::Remove`], dropping an asset [`PanelEvent::Drop`]. An
    /// entry without an asset shows its colour (if any) and `empty` as its
    /// name.
    Swatches {
        /// Names the widget in events.
        id: String,
        /// The tiles, row by row.
        items: Vec<AssetItem>,
        /// Tiles get a × that sends [`PanelEvent::Remove`].
        removable: bool,
        /// Where assets dragged from the browser may be dropped.
        drops: Drops,
    },
    /// Widgets side by side, sharing the panel's width (e.g. two short
    /// sliders). A UI that can't put them side by side shows them one
    /// below the other; events come from each widget as usual.
    Row(Vec<Widget>),
}

/// Tiles per row of a [`Widget::Swatches`].
pub const SWATCH_COLUMNS: usize = 4;

/// A row of a [`Widget::List`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListRow {
    /// Short highlighted key (e.g. a note's number).
    pub key: String,
    /// The row's text.
    pub label: String,
    /// Shown highlighted.
    pub selected: bool,
}

/// Where a [`Widget::Assets`] takes assets dropped from the browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drops {
    /// Nowhere.
    None,
    /// Anywhere on the widget (e.g. a list to add to).
    Widget,
    /// On the entry under the cursor (e.g. slots).
    Items,
}

/// An entry of a [`Widget::Assets`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AssetItem {
    /// The asset; its name and thumbnail come from the library.
    pub asset: Option<ContentHash>,
    /// Small text above the name (e.g. `Slot 1 · base`).
    pub caption: String,
    /// Shown instead of a name while there is no asset.
    pub empty: String,
    /// Shown highlighted.
    pub selected: bool,
    /// Shown as a dot on the thumbnail (e.g. the colour copies get).
    pub color: Option<Color>,
    /// An entry that adds one (e.g. a new slot): shown as a "+" tile that
    /// takes a click or a dropped asset, never removable; `empty` is its
    /// text.
    pub adds: bool,
}

/// A tool panel: controls from top to bottom. Empty = no panel.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Panel {
    /// The controls.
    pub widgets: Vec<Widget>,
    /// Where the section editing the selected element starts (`None`:
    /// there is none). Panels show settings for new elements first and
    /// this section below them; the Select tool shows only this section
    /// (see [`Tool::inspects`]).
    pub selected_from: Option<usize>,
    /// Where the footer starts (`None`: there is none): controls shown
    /// at the panel's bottom, always in view (e.g. where a brush paints),
    /// before the selection's section.
    pub footer_from: Option<usize>,
}

impl Panel {
    /// A panel of `widgets` without a section for the selection.
    pub fn new(widgets: Vec<Widget>) -> Self {
        Self {
            widgets,
            selected_from: None,
            footer_from: None,
        }
    }

    /// Adds `widgets` as the footer (before [`Panel::select`]).
    pub fn footer(&mut self, widgets: impl IntoIterator<Item = Widget>) {
        self.footer_from = Some(self.widgets.len());
        self.widgets.extend(widgets);
    }

    /// Adds `widgets` as the section editing the selected element.
    pub fn select(&mut self, widgets: impl IntoIterator<Item = Widget>) {
        self.selected_from = Some(self.widgets.len());
        self.widgets.extend(widgets);
    }

    /// What the Select tool shows: the selection's section if there is one.
    pub fn inspected(mut self) -> Self {
        if let Some(from) = self.selected_from.take() {
            self.widgets.drain(..from.min(self.widgets.len()));
            self.footer_from = None;
        }
        self
    }

    /// Whether the panel has no controls.
    pub fn is_empty(&self) -> bool {
        self.widgets.is_empty()
    }
}

/// The user changed a panel control.
#[derive(Debug, Clone, PartialEq)]
pub enum PanelEvent {
    /// Menu `id` now shows option `index`.
    Menu {
        /// The menu.
        id: String,
        /// The entry now shown.
        index: usize,
    },
    /// Slider `id` is being dragged to `value`.
    Slider {
        /// The slider.
        id: String,
        /// Its new position.
        value: f64,
    },
    /// Slider `id` was let go.
    SliderDone {
        /// The slider.
        id: String,
    },
    /// Button `id` was pressed.
    Button {
        /// The button.
        id: String,
    },
    /// The text of field `id` changed.
    Text {
        /// The field.
        id: String,
        /// Its new text.
        text: String,
    },
    /// Enter in single-line field `id`, or it lost the focus after a change.
    TextDone {
        /// The field.
        id: String,
        /// Its text.
        text: String,
    },
    /// The × of entry `index` of assets widget `id` was clicked.
    Remove {
        /// The widget.
        id: String,
        /// The entry.
        index: usize,
    },
    /// `asset` was dropped onto assets widget `id`, on entry `index` if
    /// the widget takes drops on its entries.
    Drop {
        /// The widget.
        id: String,
        /// The entry it landed on.
        index: Option<usize>,
        /// The dropped asset.
        asset: ContentHash,
    },
    /// Row `index` of list (or assets widget) `id` was clicked.
    ListPick {
        /// The list.
        id: String,
        /// The clicked row.
        index: usize,
    },
}

/// A tool's options kept between sessions (in the settings file), by name.
pub type ToolSettings = BTreeMap<String, String>;

/// An interactive editing tool (select, place, wall, …). Named `*Tool`.
pub trait Tool: Send {
    /// Stable id, e.g. `mapsloth.light`.
    fn id(&self) -> &str;

    /// Display name, e.g. `Light`.
    fn name(&self) -> &str;

    /// The key that switches to the tool.
    fn shortcut(&self) -> Option<char> {
        None
    }

    /// The group the tool belongs to (e.g. `ground`); the UI separates
    /// tools of different groups. Empty: no group.
    fn group(&self) -> &str {
        ""
    }

    /// The library category the tool's assets usually come from (e.g.
    /// `walls`): the library's "For this tool" filter shows only it.
    /// Empty: the tool takes no assets, or any.
    fn asset_category(&self) -> &str {
        ""
    }

    /// The tool's icon: SVG path data on a 24 × 24 grid, drawn as lines
    /// with round caps (the Sloth Suite's line icons). Use real shapes:
    /// zero-length segments (dots) don't render. Empty: the UI shows the
    /// first letter of the name.
    fn icon(&self) -> &str {
        ""
    }

    /// How the tool works, for the status bar.
    fn hint(&self) -> &str;

    /// How the tool works in a touch UI (ADR-0109): taps, Done / Undo point
    /// / Cancel, the Snap switch, the pen's button; by default the hint.
    fn touch_hint(&self) -> &str {
        self.hint()
    }

    /// What holding Shift or the pen's button while drawing does, in two or
    /// three words (e.g. `Add to selection`): a finger can hold neither, so
    /// a touch UI offers it as a switch on the map (ADR-0139). `None`: no
    /// switch, as nothing is missing (e.g. the panel has the mode).
    fn touch_switch(&self) -> Option<&str> {
        None
    }

    /// Whether the tool's panel also edits a selected `element` of this
    /// kind while a tool without a panel (the Select tool) is active, e.g.
    /// the Light tool for lights.
    fn inspects(&self, _element: Element) -> bool {
        false
    }

    /// Whether a selected `element` stays selected when switching to this
    /// tool (by default: the elements it edits).
    fn keeps(&self, element: Element) -> bool {
        self.inspects(element)
    }

    /// Whether selected objects stay selected when switching to this tool.
    fn keeps_objects(&self) -> bool {
        false
    }

    /// The mouse cursor over the map.
    fn cursor(&self) -> Cursor {
        Cursor::Default
    }

    /// Whether the pointer is a brush rather than a token (the vision
    /// preview doesn't follow it).
    fn is_brush(&self) -> bool {
        false
    }

    /// Whether something is being drawn (ADR-0055): [`ToolKey::Enter`]
    /// finishes it, [`ToolKey::Delete`] takes its last point back,
    /// [`ToolKey::Escape`] cancels it. A touch UI shows those as buttons
    /// while it is.
    fn drafting(&self) -> bool {
        false
    }

    /// The tool became active.
    fn activate(&mut self, _cx: &mut ToolContext) {}

    /// The user picks another tool: what is being drawn may be finished,
    /// so it isn't lost ([`Tool::deactivate`] follows).
    fn leave(&mut self, _cx: &mut ToolContext) {}

    /// Another tool becomes active: drop drafts and close open transactions.
    fn deactivate(&mut self, _cx: &mut ToolContext) {}

    /// The pointer pressed, dragged, released or hovered on the map.
    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent);

    /// The mouse wheel turned by `delta` logical pixels over the map with
    /// `modifiers` held; unhandled wheel turns zoom the view.
    fn wheel(&mut self, _cx: &mut ToolContext, _delta: f64, _modifiers: Modifiers) -> Handled {
        Handled::No
    }

    /// A key while the tool is active; unhandled keys go to the host.
    fn key(&mut self, _cx: &mut ToolContext, _key: ToolKey) -> Handled {
        Handled::No
    }

    /// The preview over the map.
    fn overlay(&self, _view: &ToolView) -> Vec<Shape> {
        Vec::new()
    }

    /// The tool panel's controls.
    fn panel(&self, _view: &ToolView) -> Panel {
        Panel::default()
    }

    /// The user changed a control of the panel.
    fn panel_event(&mut self, _cx: &mut ToolContext, _event: &PanelEvent) {}

    /// A palette colour was picked (`None`: the assets' own colours) while
    /// the tool is active. [`Handled::Yes`]: the tool used it (e.g. for an
    /// entry of its panel); [`Handled::No`]: it recolours the selection and
    /// becomes the colour of new objects.
    fn color_picked(&mut self, _cx: &mut ToolContext, _color: Option<Color>) -> Handled {
        Handled::No
    }

    /// What picking a palette colour does right now, shown next to the
    /// palette (e.g. `Colours slot 2`), if the tool uses picked colours
    /// itself; `None`: the host's rule (recolours the selection, and is
    /// the colour of new objects).
    fn color_target(&self, _view: &ToolView) -> Option<String> {
        None
    }

    /// The colour of what [`Tool::color_target`] speaks of, marked in the
    /// palette; `None`: the host's (the colour of new objects).
    fn color_shown(&self, _view: &ToolView) -> Option<SelectionColor> {
        None
    }

    /// An asset was picked in the asset browser while the tool is active.
    /// [`Handled::Yes`]: the tool works with it and stays active;
    /// [`Handled::No`]: the host switches to placing it.
    fn asset_picked(&mut self, _cx: &mut ToolContext, _asset: &ContentHash) -> Handled {
        Handled::No
    }

    /// Whether the tool stamps prefabs: picking one in the library's
    /// Stamps tab switches to the first tool that does and hands it over
    /// ([`Tool::prefab_picked`]).
    fn takes_prefabs(&self) -> bool {
        false
    }

    /// A prefab was picked in the library (its prefab store key) while
    /// the tool is active.
    fn prefab_picked(&mut self, _cx: &mut ToolContext, _key: &str) {}

    /// The key of the prefab the tool stamps right now, marked in the
    /// library's Stamps tab.
    fn picked_prefab(&self) -> Option<&str> {
        None
    }

    /// Options to keep for the next session (e.g. menu choices).
    fn settings(&self) -> ToolSettings {
        ToolSettings::new()
    }

    /// Takes over options kept from an earlier session; unknown or invalid
    /// entries are ignored.
    fn restore(&mut self, _settings: &ToolSettings) {}
}

#[cfg(test)]
mod tests {
    use mapsloth_application::ports::NoAssets;
    use mapsloth_domain::{
        id::SceneId,
        scene::{Grid, Scene},
    };

    use super::*;

    #[test]
    fn a_press_within_the_slop_stays_a_click() {
        let mut click = Click::press(Point::new(10.0, 10.0));
        assert!(!click.moved(Point::new(12.0, 12.0)));
        assert!(click.moved(Point::new(20.0, 10.0)));
        // Moving back doesn't make it a click again.
        assert!(click.moved(Point::new(10.0, 10.0)));
    }

    #[test]
    fn the_select_tool_sees_only_the_selections_section() {
        let mut panel = Panel::new(vec![Widget::Caption("New walls".into())]);
        assert_eq!(panel.clone().inspected(), panel, "no section: all of it");
        panel.select([Widget::Caption("Selected wall".into())]);
        assert_eq!(
            panel.inspected().widgets,
            vec![Widget::Caption("Selected wall".into())]
        );
    }

    #[test]
    fn ctrl_toggles_snapping() {
        let scene = Scene::new(
            SceneId(1),
            "t",
            Grid::default(),
            Point::new(10.0, 10.0),
            vec![],
        );
        let selection = Selection::default();
        let snap = SnapSettings {
            mode: SnapMode::Cells,
            objects: true,
            threshold: 0.5,
        };
        let view = ToolView {
            scene: &scene,
            selection: &selection,
            camera: Camera::default(),
            view_size: Point::new(100.0, 100.0),
            snap,
            assets: &NoAssets,
            picked_asset: None,
            color: None,
            target_layer: None,
            finger: false,
            touch: false,
        };
        assert_eq!(view.snap(Modifiers::default()), snap);
        let off = view.snap(Modifiers {
            ctrl: true,
            ..Modifiers::default()
        });
        assert_eq!((off.mode, off.objects), (SnapMode::Off, false));
        assert_eq!(view.reach(32.0), 1.0);
        // With snapping off, Ctrl turns it on.
        let free = ToolView {
            snap: SnapSettings {
                mode: SnapMode::Off,
                objects: false,
                threshold: 0.5,
            },
            ..view
        };
        let on = free.snap(Modifiers {
            ctrl: true,
            ..Modifiers::default()
        });
        assert_eq!(
            (on.mode, on.objects, on.threshold),
            (SnapMode::Cells, true, 0.5)
        );
    }
}
