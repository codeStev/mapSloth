//! A tool panel's widgets (described as data, ADR-0036) as the window's
//! rows, and which of them an asset is dropped on.

use mapsloth_session::domain::{
    color::Color,
    geometry::{Point, Rect},
    scene::ContentHash,
};
use mapsloth_session::plugin_api::{AssetItem, Drops, Panel, Picture, SWATCH_COLUMNS, Widget};
use slint::{Model, ModelRc, SharedString, VecModel};

use crate::generated::{PanelAsset, PanelCell, PanelItem, PanelWidget, WidgetKind};

/// A panel widget (row) that takes dropped assets, and the entry on it.
pub(super) type DropSpot = (usize, Option<usize>);

/// [`PanelWidget::drop_hover`] while nothing is dragged over the widget.
pub(super) const NO_DROP: i32 = -2;

/// `color` for the window (transparent for none).
fn dot(color: Option<Color>) -> slint::Color {
    color.map_or_else(Default::default, |c| {
        slint::Color::from_argb_u8(c.a, c.r, c.g, c.b)
    })
}

/// What panel rows show besides the widget itself: asset thumbnails and
/// names, and pictures as window images (the state; fakes in tests).
pub(super) trait RowImages {
    /// The asset's thumbnail, and whether it was ready (else a placeholder).
    fn thumbnail(&self, hash: &ContentHash) -> (slint::Image, bool);
    /// The asset's name.
    fn name(&self, hash: &ContentHash) -> String;
    /// `picture` as a window image.
    fn picture(&self, picture: &Picture) -> slint::Image;
}

/// The panel row for `w`, and whether all its thumbnails were ready.
pub(super) fn widget_row(s: &impl RowImages, w: &Widget) -> (PanelWidget, bool) {
    let strings = |v: &[String]| -> ModelRc<SharedString> {
        ModelRc::new(VecModel::from(
            v.iter()
                .map(|s| SharedString::from(s.as_str()))
                .collect::<Vec<_>>(),
        ))
    };
    let mut row = PanelWidget {
        max: 1.0,
        enabled: true,
        drop_hover: NO_DROP,
        ..PanelWidget::default()
    };
    let mut ready = true;
    match w {
        // Sliders side by side (other rows are unpacked, `unpack_rows`).
        Widget::Row(widgets) => {
            row.kind = WidgetKind::SliderRow;
            let cells: Vec<PanelCell> = widgets
                .iter()
                .filter_map(|w| match w {
                    Widget::Slider {
                        id,
                        label,
                        min,
                        max,
                        value,
                    } => Some(PanelCell {
                        id: id.into(),
                        label: label.into(),
                        min: *min as f32,
                        max: *max as f32,
                        value: *value as f32,
                    }),
                    _ => None,
                })
                .collect();
            row.cells = ModelRc::new(VecModel::from(cells));
        }
        Widget::Caption(text) => {
            row.kind = WidgetKind::Caption;
            row.label = text.into();
        }
        Widget::Hint(text) => {
            row.kind = WidgetKind::Hint;
            row.label = text.into();
        }
        Widget::Menu {
            id,
            options,
            selected,
        } => {
            row.kind = WidgetKind::Menu;
            row.id = id.into();
            row.options = strings(options);
            row.selected = *selected as i32;
        }
        Widget::Slider {
            id,
            label,
            min,
            max,
            value,
        } => {
            row.kind = WidgetKind::Slider;
            row.id = id.into();
            row.label = label.into();
            (row.min, row.max, row.value) = (*min as f32, *max as f32, *value as f32);
        }
        Widget::Number {
            id,
            label,
            min,
            max,
            value,
            scale,
            unit,
            ..
        } => {
            row.kind = WidgetKind::Number;
            row.id = id.into();
            row.label = label.into();
            row.text = number(*value * *scale).into();
            row.placeholder = unit.into();
            (row.min, row.max) = (*min as f32, *max as f32);
            row.value = value.clamp(*min, *max) as f32;
        }
        Widget::Button { id, label, enabled } => {
            row.kind = WidgetKind::Button;
            row.id = id.into();
            row.label = label.into();
            row.enabled = *enabled;
        }
        Widget::TextField {
            id,
            label,
            value,
            placeholder,
            multiline,
        } => {
            row.kind = if *multiline {
                WidgetKind::TextArea
            } else {
                WidgetKind::TextField
            };
            row.id = id.into();
            row.label = label.into();
            row.text = value.into();
            row.placeholder = placeholder.into();
        }
        Widget::Assets {
            id,
            items,
            empty,
            removable,
            ..
        } => {
            row.kind = WidgetKind::Assets;
            row.id = id.into();
            row.placeholder = empty.into();
            row.removable = *removable;
            row.assets = asset_entries(s, items, &mut ready);
        }
        Widget::Swatches {
            id,
            items,
            removable,
            ..
        } => {
            row.kind = WidgetKind::Swatches;
            row.id = id.into();
            row.removable = *removable;
            row.assets = asset_entries(s, items, &mut ready);
        }
        Widget::Choice {
            id,
            label,
            options,
            selected,
        } => {
            row.kind = WidgetKind::Choice;
            row.id = id.into();
            row.label = label.into();
            row.options = strings(options);
            row.selected = *selected as i32;
        }
        Widget::Image { picture, rotation } => {
            row.kind = WidgetKind::Image;
            row.picture = s.picture(picture);
            row.rotation = *rotation as f32;
        }
        Widget::List { id, rows, empty } => {
            row.kind = WidgetKind::List;
            row.id = id.into();
            row.placeholder = empty.into();
            row.rows = ModelRc::new(VecModel::from(
                rows.iter()
                    .map(|r| PanelItem {
                        key: r.key.as_str().into(),
                        label: r.label.as_str().into(),
                        selected: r.selected,
                    })
                    .collect::<Vec<_>>(),
            ));
        }
    }
    (row, ready)
}

/// The entries of an assets or swatches widget; `ready` turns false while
/// a thumbnail decodes.
fn asset_entries(s: &impl RowImages, items: &[AssetItem], ready: &mut bool) -> ModelRc<PanelAsset> {
    let assets: Vec<PanelAsset> = items
        .iter()
        .map(|item| match &item.asset {
            Some(hash) => {
                let (image, done) = s.thumbnail(hash);
                *ready &= done;
                PanelAsset {
                    image,
                    name: s.name(hash).into(),
                    caption: item.caption.as_str().into(),
                    filled: true,
                    selected: item.selected,
                    has_dot: item.color.is_some(),
                    dot: dot(item.color),
                    adds: item.adds,
                }
            }
            None => PanelAsset {
                image: Default::default(),
                name: item.empty.as_str().into(),
                caption: item.caption.as_str().into(),
                filled: false,
                selected: item.selected,
                has_dot: item.color.is_some(),
                dot: dot(item.color),
                adds: item.adds,
            },
        })
        .collect();
    ModelRc::new(VecModel::from(assets))
}

/// `v` with at most two decimals and none needless (`2.5`, `40`).
pub(super) fn number(v: f64) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    format!("{}", rounded + 0.0)
}

/// The id of a widget, if it has one.
pub(super) fn widget_id(w: &Widget) -> Option<&str> {
    match w {
        Widget::Caption(_) | Widget::Hint(_) | Widget::Image { .. } | Widget::Row(_) => None,
        Widget::Menu { id, .. }
        | Widget::Slider { id, .. }
        | Widget::Number { id, .. }
        | Widget::Button { id, .. }
        | Widget::TextField { id, .. }
        | Widget::Assets { id, .. }
        | Widget::Swatches { id, .. }
        | Widget::Choice { id, .. }
        | Widget::List { id, .. } => Some(id),
    }
}

/// Updates a shown row of sliders (`old`) in place for `new`, so a slider
/// being dragged stays (a new cell model would make new sliders and end
/// the drag).
pub(super) fn keep_cells(old: Option<PanelWidget>, new: &mut PanelWidget) {
    let Some(old) = old.filter(|o| [o.kind, new.kind] == [WidgetKind::SliderRow; 2]) else {
        return;
    };
    if old.cells.row_count() != new.cells.row_count() {
        return;
    }
    for i in 0..new.cells.row_count() {
        if let Some(cell) = new.cells.row_data(i)
            && old.cells.row_data(i).as_ref() != Some(&cell)
        {
            old.cells.set_row_data(i, cell);
        }
    }
    new.cells = old.cells;
}

/// `panel` with the rows this UI can't put side by side (all but rows of
/// sliders) unpacked into their widgets, one below the other; the sections
/// still start at the same widgets.
pub(super) fn unpack_rows(panel: Panel) -> Panel {
    let sliders = |ws: &[Widget]| ws.iter().all(|w| matches!(w, Widget::Slider { .. }));
    let mut widgets = Vec::with_capacity(panel.widgets.len());
    // Where each widget (and the end) went.
    let mut moved = Vec::with_capacity(panel.widgets.len() + 1);
    for w in panel.widgets {
        moved.push(widgets.len());
        match w {
            Widget::Row(ws) if !sliders(&ws) => widgets.extend(ws),
            w => widgets.push(w),
        }
    }
    moved.push(widgets.len());
    let at = |i: usize| moved[i.min(moved.len() - 1)];
    Panel {
        widgets,
        selected_from: panel.selected_from.map(at),
        footer_from: panel.footer_from.map(at),
    }
}

/// Where an asset let go at window point `p` lands on widget `w`, shown
/// as panel row `row` in `rect`: the row and the entry under `p` for
/// widgets taking drops on entries, the row alone for whole widgets.
pub(super) fn drop_spot(w: &Widget, row: usize, rect: Rect, p: Point) -> Option<DropSpot> {
    // Entries are 48 px high, 4 px apart, inside 4 px of padding.
    let entry = |count: usize| {
        let i = ((p.y - rect.min.y - 4.0) / 52.0).floor();
        (i >= 0.0 && (i as usize) < count).then_some(i as usize)
    };
    match w {
        Widget::Assets {
            items,
            drops: Drops::Items,
            ..
        } => entry(items.len()).map(|e| (row, Some(e))),
        Widget::Assets {
            drops: Drops::Widget,
            ..
        }
        | Widget::Swatches {
            drops: Drops::Widget,
            ..
        } => Some((row, None)),
        // Tiles in rows of SWATCH_COLUMNS, as wide as the widget allows.
        Widget::Swatches {
            items,
            drops: Drops::Items,
            ..
        } => {
            let rows = items.len().div_ceil(SWATCH_COLUMNS).max(1);
            let col = ((p.x - rect.min.x) / (rect.max.x - rect.min.x).max(1.0)
                * SWATCH_COLUMNS as f64)
                .floor();
            let line =
                ((p.y - rect.min.y) / (rect.max.y - rect.min.y).max(1.0) * rows as f64).floor();
            let i = line * SWATCH_COLUMNS as f64 + col;
            (col >= 0.0 && line >= 0.0 && (i as usize) < items.len())
                .then_some((row, Some(i as usize)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mapsloth_session::app::DecodedImage;
    use mapsloth_session::plugin_api::ListRow;

    use super::*;

    /// Thumbnails ready or not; names from the hash's first digits.
    struct FakeImages {
        ready: bool,
    }

    impl RowImages for FakeImages {
        fn thumbnail(&self, _: &ContentHash) -> (slint::Image, bool) {
            (slint::Image::default(), self.ready)
        }

        fn name(&self, hash: &ContentHash) -> String {
            format!("asset {}", &hash.as_str()[7..9])
        }

        fn picture(&self, _: &Picture) -> slint::Image {
            slint::Image::default()
        }
    }

    fn hash(n: u8) -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", format!("{n:02x}").repeat(32))).unwrap()
    }

    fn row(w: &Widget) -> PanelWidget {
        widget_row(&FakeImages { ready: true }, w).0
    }

    fn texts(m: &ModelRc<SharedString>) -> Vec<String> {
        m.iter().map(|s| s.to_string()).collect()
    }

    fn number_widget(value: f64) -> Widget {
        Widget::Number {
            id: "width".into(),
            label: "Width".into(),
            min: 0.25,
            max: 4.0,
            limit: 20.0,
            value,
            scale: 5.0,
            unit: "ft".into(),
        }
    }

    #[test]
    fn captions_hints_and_buttons_get_their_kind_and_text() {
        let caption = row(&Widget::Caption("New walls".into()));
        assert_eq!(
            (caption.kind, caption.label.as_str()),
            (WidgetKind::Caption, "New walls")
        );
        let hint = row(&Widget::Hint("Click to place".into()));
        assert_eq!(
            (hint.kind, hint.label.as_str()),
            (WidgetKind::Hint, "Click to place")
        );
        let button = row(&Widget::Button {
            id: "fix".into(),
            label: "Fix overlaps".into(),
            enabled: false,
        });
        assert_eq!(button.kind, WidgetKind::Button);
        assert_eq!(
            (button.id.as_str(), button.label.as_str()),
            ("fix", "Fix overlaps")
        );
        assert!(!button.enabled);
    }

    #[test]
    fn menus_carry_their_options_and_choice() {
        let menu = row(&Widget::Menu {
            id: "blocks".into(),
            options: vec!["Wall".into(), "Terrain".into()],
            selected: 1,
        });
        assert_eq!(
            (menu.kind, menu.id.as_str(), menu.selected),
            (WidgetKind::Menu, "blocks", 1)
        );
        assert_eq!(texts(&menu.options), ["Wall", "Terrain"]);
    }

    #[test]
    fn sliders_carry_their_range_and_value() {
        let slider = row(&Widget::Slider {
            id: "strength".into(),
            label: "Strength".into(),
            min: 0.05,
            max: 1.0,
            value: 0.5,
        });
        assert_eq!(
            (slider.kind, slider.label.as_str()),
            (WidgetKind::Slider, "Strength")
        );
        assert_eq!((slider.min, slider.max, slider.value), (0.05, 1.0, 0.5));
    }

    #[test]
    fn numbers_show_the_scaled_value_and_keep_the_slider_in_range() {
        let n = row(&number_widget(1.5));
        assert_eq!(
            (n.kind, n.id.as_str(), n.label.as_str()),
            (WidgetKind::Number, "width", "Width")
        );
        assert_eq!(n.text.as_str(), "7.5", "1.5 cells at 5 ft per cell");
        assert_eq!(n.placeholder.as_str(), "ft");
        assert_eq!((n.min, n.max, n.value), (0.25, 4.0, 1.5));
        let beyond = row(&number_widget(10.0));
        assert_eq!(
            beyond.text.as_str(),
            "50",
            "the field shows the typed value"
        );
        assert_eq!(beyond.value, 4.0, "the slider stops at its end");
    }

    #[test]
    fn numbers_show_at_most_two_decimals_and_none_needless() {
        assert_eq!(number(2.5), "2.5");
        assert_eq!(number(40.0), "40");
        assert_eq!(number(1.0 / 3.0), "0.33");
        assert_eq!(number(-0.0001), "0", "no negative zero");
    }

    #[test]
    fn text_fields_are_single_or_multi_line() {
        let field = |multiline| {
            row(&Widget::TextField {
                id: "label".into(),
                label: "Label".into(),
                value: "Stairs".into(),
                placeholder: "Name".into(),
                multiline,
            })
        };
        let single = field(false);
        assert_eq!(single.kind, WidgetKind::TextField);
        assert_eq!(
            (single.text.as_str(), single.placeholder.as_str()),
            ("Stairs", "Name")
        );
        assert_eq!(field(true).kind, WidgetKind::TextArea);
    }

    #[test]
    fn asset_entries_show_names_captions_and_colour_dots() {
        let red = Color::rgb(200, 0, 0);
        let widget = Widget::Assets {
            id: "slots".into(),
            items: vec![
                AssetItem {
                    asset: Some(hash(0xab)),
                    caption: "Slot 1 · base".into(),
                    empty: String::new(),
                    selected: true,
                    color: Some(red),
                    adds: false,
                },
                AssetItem {
                    asset: None,
                    caption: "New slot".into(),
                    empty: "Click an asset".into(),
                    selected: false,
                    color: None,
                    adds: true,
                },
            ],
            empty: "No slots".into(),
            removable: true,
            drops: Drops::Items,
        };
        let (assets, ready) = widget_row(&FakeImages { ready: true }, &widget);
        assert!(ready);
        assert_eq!(
            (assets.kind, assets.id.as_str()),
            (WidgetKind::Assets, "slots")
        );
        assert_eq!(assets.placeholder.as_str(), "No slots");
        assert!(assets.removable);
        let items: Vec<PanelAsset> = assets.assets.iter().collect();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name.as_str(), "asset ab");
        assert_eq!(items[0].caption.as_str(), "Slot 1 · base");
        assert!(items[0].filled && items[0].selected && items[0].has_dot);
        assert_eq!(items[0].dot, slint::Color::from_rgb_u8(200, 0, 0));
        assert_eq!(
            items[1].name.as_str(),
            "Click an asset",
            "the empty entry's text"
        );
        assert!(!items[1].filled && !items[1].has_dot);
        assert!(items[1].adds && !items[0].adds, "the entry that adds one");
        assert_eq!(
            items[1].dot,
            slint::Color::default(),
            "no colour: transparent"
        );
    }

    #[test]
    fn asset_rows_are_not_ready_while_a_thumbnail_decodes() {
        let widget = Widget::Assets {
            id: "mix".into(),
            items: vec![AssetItem {
                asset: Some(hash(1)),
                ..AssetItem::default()
            }],
            empty: String::new(),
            removable: false,
            drops: Drops::Widget,
        };
        let (_, ready) = widget_row(&FakeImages { ready: false }, &widget);
        assert!(
            !ready,
            "the row is pushed again once the thumbnail is there"
        );
        let (_, ready) = widget_row(&FakeImages { ready: false }, &Widget::Hint("x".into()));
        assert!(ready, "rows without thumbnails are always ready");
    }

    #[test]
    fn images_and_lists_get_their_kind() {
        let picture = Picture(Arc::new(DecodedImage {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        }));
        let image = row(&Widget::Image {
            picture,
            rotation: 90.0,
        });
        assert_eq!((image.kind, image.rotation), (WidgetKind::Image, 90.0));
        let list = row(&Widget::List {
            id: "notes".into(),
            rows: vec![ListRow {
                key: "1".into(),
                label: "Trap door".into(),
                selected: true,
            }],
            empty: "No notes".into(),
        });
        assert_eq!((list.kind, list.id.as_str()), (WidgetKind::List, "notes"));
        assert_eq!(list.placeholder.as_str(), "No notes");
        let rows: Vec<PanelItem> = list.rows.iter().collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (
                rows[0].key.as_str(),
                rows[0].label.as_str(),
                rows[0].selected
            ),
            ("1", "Trap door", true)
        );
    }

    fn assets_widget(count: usize, drops: Drops) -> Widget {
        Widget::Assets {
            id: "slots".into(),
            items: vec![AssetItem::default(); count],
            empty: String::new(),
            removable: false,
            drops,
        }
    }

    /// Panel row 3 at window y 100..300.
    const AREA: Rect = Rect {
        min: Point { x: 0.0, y: 100.0 },
        max: Point { x: 250.0, y: 300.0 },
    };

    #[test]
    fn drops_on_entries_land_on_the_entry_under_the_cursor() {
        let slots = assets_widget(3, Drops::Items);
        let at = |y| drop_spot(&slots, 3, AREA, Point::new(50.0, y));
        assert_eq!(
            at(104.0),
            Some((3, Some(0))),
            "first entry, below the padding"
        );
        assert_eq!(at(155.0), Some((3, Some(0))), "in the gap after it");
        assert_eq!(at(156.0), Some((3, Some(1))), "48 px entries, 4 px apart");
        assert_eq!(at(230.0), Some((3, Some(2))), "the last entry: 208..256");
        assert_eq!(at(102.0), None, "in the padding above the first entry");
        assert_eq!(at(260.0), None, "below the last entry");
    }

    #[test]
    fn drops_on_whole_widgets_name_only_the_row() {
        let list = assets_widget(0, Drops::Widget);
        assert_eq!(
            drop_spot(&list, 2, AREA, Point::new(5.0, 290.0)),
            Some((2, None))
        );
    }

    #[test]
    fn rows_of_sliders_stay_side_by_side_and_other_rows_are_unpacked() {
        let slider = |id: &str| Widget::Slider {
            id: id.into(),
            label: id.into(),
            min: 0.0,
            max: 1.0,
            value: 0.5,
        };
        let button = Widget::Button {
            id: "b".into(),
            label: "B".into(),
            enabled: true,
        };
        let mut panel = Panel::new(vec![
            Widget::Caption("New".into()),
            Widget::Row(vec![slider("a"), button.clone()]),
            Widget::Row(vec![slider("c"), slider("d")]),
            Widget::Hint("Selected".into()),
        ]);
        panel.selected_from = Some(3);
        panel.footer_from = Some(2);
        let shown = unpack_rows(panel);
        assert_eq!(shown.widgets.len(), 5, "the mixed row unpacked");
        assert_eq!(shown.widgets[1], slider("a"));
        assert_eq!(shown.widgets[2], button);
        assert!(matches!(&shown.widgets[3], Widget::Row(ws) if ws.len() == 2));
        assert_eq!(shown.footer_from, Some(3), "still at the slider row");
        assert_eq!(shown.selected_from, Some(4), "still at the hint");
        let data = row(&shown.widgets[3]);
        assert_eq!(
            (data.kind, data.cells.row_count()),
            (WidgetKind::SliderRow, 2)
        );
    }

    #[test]
    fn other_widgets_take_no_drops() {
        let p = Point::new(50.0, 150.0);
        assert_eq!(drop_spot(&assets_widget(3, Drops::None), 0, AREA, p), None);
        assert_eq!(
            drop_spot(&Widget::Caption("Slots".into()), 0, AREA, p),
            None
        );
    }
}
