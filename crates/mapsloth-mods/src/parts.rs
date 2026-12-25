//! What a mod adds to the app, behind the plugin traits.

use std::{
    ffi::OsStr,
    fs, iter,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use mapsloth_application::{
    bake::LevelBake,
    document::new_scene,
    editor::SceneEditor,
    ports::{AssetLibrary, IdGenerator},
    snap::{self, SnapMode},
};
use mapsloth_domain::{
    geometry::Point,
    scene::{ContentHash, Scene},
};
use mapsloth_image_encoding::encode;
use mapsloth_plugin_api::{
    AssetItem, Button, Drops, ExportError, Exporter, Handled, ImageFormat, ImportError, Imported,
    Importer, MapCommand, ModError, ModInfo, ModParts, Modifiers, Panel, PanelEvent, PointerEvent,
    PointerPhase, Shape, Style, Tool, ToolContext, ToolKey, ToolView, Widget,
};

use crate::{
    host::{
        self,
        exports::mapsloth::mods::{
            commands::{self, Command},
            exporters, importers, tools,
        },
        mapsloth::mods::{canvas, types},
    },
    live::{EVENT, Live, Module, Shared, TASK, Work},
};

/// The most tools, commands or formats of one mod.
const MOST: usize = 50;

/// Starts the mod and asks what it offers.
pub fn of(info: &ModInfo, shared: &Shared) -> Result<ModParts, ModError> {
    let module = &shared.module;
    let failed = |e: wasmtime::Error| module.failed(&e);
    let mut parts = ModParts::default();
    let mut live = module.instantiate()?;
    let full_id = |id: &str| format!("mod:{}:{id}", info.id);
    if let Ok(indices) = commands::GuestIndices::new(&module.pre) {
        let guest = indices
            .load(&mut live.store, &live.instance)
            .map_err(failed)?;
        let listed = guest.call_list_commands(&mut live.store).map_err(failed)?;
        for Command { id, title } in listed.into_iter().take(MOST) {
            parts.commands.push(Box::new(ModMapCommand {
                id: full_id(&id),
                own_id: id,
                title,
                shared: shared.clone(),
            }));
        }
    }
    if let Ok(indices) = tools::GuestIndices::new(&module.pre) {
        let guest = indices
            .load(&mut live.store, &live.instance)
            .map_err(failed)?;
        let listed = guest.call_list_tools(&mut live.store).map_err(failed)?;
        for tool in listed.into_iter().take(MOST) {
            parts
                .tools
                .push(Box::new(ModTool::new(full_id(&tool.id), tool, shared)));
        }
    }
    if let Ok(indices) = exporters::GuestIndices::new(&module.pre) {
        let guest = indices
            .load(&mut live.store, &live.instance)
            .map_err(failed)?;
        let listed = guest.call_list_formats(&mut live.store).map_err(failed)?;
        for format in listed.into_iter().take(MOST) {
            checked_extension(&format.extension)?;
            format
                .also_writes
                .iter()
                .try_for_each(|s| checked_suffix(s))?;
            parts.exporters.push(Arc::new(ModExporter {
                format,
                module: module.clone(),
                running: Mutex::default(),
            }));
        }
    }
    if let Ok(indices) = importers::GuestIndices::new(&module.pre) {
        let guest = indices
            .load(&mut live.store, &live.instance)
            .map_err(failed)?;
        let listed = guest.call_list_formats(&mut live.store).map_err(failed)?;
        for format in listed.into_iter().take(MOST) {
            checked_extension(&format.extension)?;
            parts.importers.push(Arc::new(ModImporter {
                format,
                module: module.clone(),
            }));
        }
    }
    Ok(parts)
}

/// File extensions are letters and digits: they end up in file names.
fn checked_extension(extension: &str) -> Result<(), ModError> {
    let ok = !extension.is_empty()
        && extension.len() <= 20
        && extension.chars().all(|c| c.is_ascii_alphanumeric());
    if ok {
        Ok(())
    } else {
        Err(ModError::Invalid(format!(
            "{extension:?} is no file extension"
        )))
    }
}

/// What ends a further file's name: never a folder, so a mod's export
/// writes only beside its main file.
fn checked_suffix(suffix: &str) -> Result<(), ModError> {
    let ok = !suffix.is_empty()
        && suffix.len() <= 100
        && suffix
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        && !suffix.ends_with('.');
    if ok {
        Ok(())
    } else {
        Err(ModError::Invalid(format!(
            "{suffix:?} can't end a file's name"
        )))
    }
}

/// A mod's entry in the Mods menu.
struct ModMapCommand {
    id: String,
    /// The mod's own name for it.
    own_id: String,
    title: String,
    shared: Shared,
}

impl MapCommand for ModMapCommand {
    fn id(&self) -> &str {
        &self.id
    }

    fn title(&self) -> &str {
        &self.title
    }

    fn run(&mut self, cx: &mut ToolContext) -> Result<String, ModError> {
        cx.editor.commit_transaction();
        cx.editor.begin_transaction("run a mod");
        let id = self.own_id.clone();
        let indices = commands::GuestIndices::new(&self.shared.module.pre);
        let result = self.shared.call(cx, TASK, |live| {
            let guest = indices?.load(&mut live.store, &live.instance)?;
            guest.call_run(&mut live.store, &id)
        });
        match result {
            Ok(Ok(said)) => {
                cx.editor.commit_transaction();
                Ok(said)
            }
            Ok(Err(why)) => {
                undo_all(cx);
                Err(ModError::Failed(why))
            }
            Err(e) => {
                undo_all(cx);
                Err(e)
            }
        }
    }
}

/// Takes back what an unfinished call changed.
fn undo_all(cx: &mut ToolContext) {
    if let Err(e) = cx.editor.rollback_transaction() {
        cx.say(format!("Could not undo the mod's changes: {e}"));
    }
}

/// A mod's tool. What it shows is what the mod last drew ([`canvas`]).
struct ModTool {
    full_id: String,
    tool: tools::Tool,
    shared: Shared,
    shapes: Vec<Shape>,
    widgets: Vec<canvas::Widget>,
    /// Between press and release: one step to undo.
    pressed: bool,
}

impl ModTool {
    fn new(full_id: String, tool: tools::Tool, shared: &Shared) -> Self {
        Self {
            full_id,
            tool,
            shared: shared.clone(),
            shapes: Vec::new(),
            widgets: Vec::new(),
            pressed: false,
        }
    }

    /// Hands `event` to the mod. What it changes is one step to undo, a
    /// drag from press to release too.
    fn send(&mut self, cx: &mut ToolContext, event: &tools::Event) -> Handled {
        cx.editor.begin_transaction("edit with a mod's tool");
        let id = self.tool.id.clone();
        let indices = tools::GuestIndices::new(&self.shared.module.pre);
        let result = self.shared.call(cx, EVENT, |live| {
            let guest = indices?.load(&mut live.store, &live.instance)?;
            let used = guest.call_handle(&mut live.store, &id, event)?;
            let shown = &live.store.data().canvas;
            Ok((used, shown.shapes.clone(), shown.widgets.clone()))
        });
        match result {
            Ok((used, shapes, widgets)) => {
                if !self.pressed {
                    cx.editor.commit_transaction();
                }
                self.shapes = shapes.into_iter().map(shape).collect();
                self.widgets = widgets;
                if used { Handled::Yes } else { Handled::No }
            }
            Err(e) => {
                self.pressed = false;
                undo_all(cx);
                self.shapes.clear();
                cx.say(format!("{}: {e}", self.tool.name));
                Handled::No
            }
        }
    }

    fn change(&mut self, cx: &mut ToolContext, id: &str, change: tools::Change) {
        self.send(cx, &tools::Event::Panel((id.to_owned(), change)));
    }
}

fn point(p: types::Point) -> Point {
    Point::new(p.x, p.y)
}

fn wit(p: Point) -> types::Point {
    types::Point { x: p.x, y: p.y }
}

/// `world`, snapped as set in the status bar and with `modifiers`.
fn snapped(view: &ToolView, world: Point, modifiers: Modifiers) -> Point {
    let mode = view.snap(modifiers).mode;
    if mode == SnapMode::Off {
        world
    } else {
        snap::snap_point_on(view.scene.grid.kind, world, mode)
    }
}

fn shape(shape: canvas::Shape) -> Shape {
    let style = |look| match look {
        canvas::Look::Draft => Style::Draft,
        canvas::Look::Highlight => Style::Highlight,
        canvas::Look::Hint => Style::Notice,
    };
    let points = |ps: Vec<types::Point>| ps.into_iter().map(point).collect();
    match shape {
        canvas::Shape::Line(l) => Shape::Line {
            points: points(l.points),
            closed: l.closed,
            style: style(l.look),
        },
        canvas::Shape::Dots(d) => Shape::Dots {
            points: points(d.points),
            style: style(d.look),
        },
        canvas::Shape::Circle(c) => Shape::Circle {
            center: point(c.center),
            radius: c.radius,
            style: style(c.look),
        },
        canvas::Shape::Text(t) => Shape::Label {
            at: point(t.at),
            text: t.text,
        },
    }
}

fn widget(w: &canvas::Widget, scene: &Scene) -> Vec<Widget> {
    match w {
        canvas::Widget::Caption(text) => vec![Widget::Caption(text.clone())],
        canvas::Widget::Hint(text) => vec![Widget::Hint(text.clone())],
        canvas::Widget::Menu(m) => vec![Widget::Menu {
            id: m.id.clone(),
            options: m.options.clone(),
            selected: m.selected as usize,
        }],
        canvas::Widget::Number(n) => {
            let cells = n.unit == "cells";
            vec![Widget::Number {
                id: n.id.clone(),
                label: n.label.clone(),
                min: n.min,
                max: n.max,
                limit: n.max,
                value: n.value,
                scale: if cells { scene.grid.cell_size } else { 1.0 },
                unit: if cells {
                    host::unit(scene)
                } else {
                    n.unit.clone()
                },
            }]
        }
        canvas::Widget::Button(b) => vec![Widget::Button {
            id: b.id.clone(),
            label: b.label.clone(),
            enabled: b.enabled,
        }],
        canvas::Widget::TextField(t) => vec![Widget::TextField {
            id: t.id.clone(),
            label: t.label.clone(),
            value: t.value.clone(),
            placeholder: String::new(),
            multiline: false,
        }],
        canvas::Widget::Slot(s) => vec![Widget::Assets {
            id: s.id.clone(),
            items: vec![AssetItem {
                asset: s.asset.as_deref().and_then(|a| host::hash(a).ok()),
                caption: s.label.clone(),
                empty: "Drop an asset here".into(),
                ..AssetItem::default()
            }],
            empty: String::new(),
            removable: s.asset.is_some(),
            drops: Drops::Items,
        }],
    }
}

impl Tool for ModTool {
    fn id(&self) -> &str {
        &self.full_id
    }

    fn name(&self) -> &str {
        &self.tool.name
    }

    fn group(&self) -> &str {
        "mods"
    }

    fn icon(&self) -> &str {
        &self.tool.icon
    }

    fn hint(&self) -> &str {
        &self.tool.hint
    }

    fn touch_hint(&self) -> &str {
        if self.tool.touch_hint.is_empty() {
            &self.tool.hint
        } else {
            &self.tool.touch_hint
        }
    }

    fn drafting(&self) -> bool {
        // What it draws as a draft can be finished, taken back, cancelled.
        self.shapes.iter().any(|s| {
            matches!(
                s,
                Shape::Line {
                    style: Style::Draft,
                    ..
                } | Shape::Dots {
                    style: Style::Draft,
                    ..
                } | Shape::Circle {
                    style: Style::Draft,
                    ..
                }
            )
        })
    }

    fn activate(&mut self, cx: &mut ToolContext) {
        self.send(cx, &tools::Event::Start);
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        self.pressed = false;
        self.send(cx, &tools::Event::Stop);
        self.shapes.clear();
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        if event.button != Button::Left {
            return;
        }
        let phase = match event.phase {
            PointerPhase::Press => tools::Phase::Press,
            PointerPhase::Drag => tools::Phase::Drag,
            PointerPhase::Release => tools::Phase::Release,
            PointerPhase::Hover => tools::Phase::Hover,
        };
        match event.phase {
            PointerPhase::Press => self.pressed = true,
            PointerPhase::Release => self.pressed = false,
            PointerPhase::Drag | PointerPhase::Hover => {}
        }
        let snapped = snapped(&cx.view(), event.world, event.modifiers);
        let pointer = tools::Pointer {
            phase,
            at: wit(event.world),
            snapped: wit(snapped),
            shift: event.modifiers.shift,
            ctrl: event.modifiers.ctrl,
            alt: event.modifiers.alt,
            pressure: event.pressure,
        };
        self.send(cx, &tools::Event::Pointer(pointer));
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        let key = match key {
            ToolKey::Enter => tools::Key::Finish,
            ToolKey::Delete => tools::Key::UndoPoint,
            ToolKey::Escape => tools::Key::Cancel,
            ToolKey::Char(_) => return Handled::No,
        };
        self.send(cx, &tools::Event::Key(key))
    }

    fn overlay(&self, _: &ToolView) -> Vec<Shape> {
        self.shapes.clone()
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let widgets = self.widgets.iter();
        Panel::new(widgets.flat_map(|w| widget(w, view.scene)).collect())
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Menu { id, index } => {
                let index = u32::try_from(*index).unwrap_or(0);
                self.change(cx, id, tools::Change::Picked(index));
            }
            // The mod hears of a number when it is let go.
            PanelEvent::Slider { id, value } => {
                for w in &mut self.widgets {
                    if let canvas::Widget::Number(n) = w
                        && n.id == *id
                    {
                        n.value = value.clamp(n.min, n.max);
                    }
                }
            }
            PanelEvent::SliderDone { id } => {
                let value = self.widgets.iter().find_map(|w| match w {
                    canvas::Widget::Number(n) if n.id == *id => Some(n.value),
                    _ => None,
                });
                if let Some(value) = value {
                    self.change(cx, id, tools::Change::Number(value));
                }
            }
            PanelEvent::Button { id } => self.change(cx, id, tools::Change::Pressed),
            PanelEvent::TextDone { id, text } => {
                self.change(cx, id, tools::Change::Text(text.clone()));
            }
            PanelEvent::Drop { id, asset, .. } => {
                let asset = asset.as_str().to_owned();
                self.change(cx, id, tools::Change::Asset(Some(asset)));
            }
            PanelEvent::Remove { id, .. } => self.change(cx, id, tools::Change::Asset(None)),
            PanelEvent::Text { .. } | PanelEvent::ListPick { .. } => {}
        }
    }

    fn asset_picked(&mut self, cx: &mut ToolContext, asset: &ContentHash) -> Handled {
        self.send(cx, &tools::Event::AssetPicked(asset.as_str().into()))
    }
}

/// Calls a fresh instance of `module` with `scene` at hand; returns what
/// the call returns, and the map as it left it.
fn with_scene<R>(
    module: &Module,
    scene: Scene,
    call: impl FnOnce(&mut Live) -> wasmtime::Result<R>,
) -> Result<(R, Scene), ModError> {
    let mut live = module.instantiate()?;
    live.store.data_mut().work = Some(Work::on(SceneEditor::new(scene)));
    live.store.set_epoch_deadline(TASK);
    let result = call(&mut live).map_err(|e| module.failed(&e))?;
    let work = live.store.data_mut().work.take();
    let work = work.ok_or_else(|| ModError::Failed("the map is gone".into()))?;
    Ok((result, work.editor.scene().clone()))
}

/// A mod's export format.
struct ModExporter {
    format: exporters::Format,
    module: Module,
    /// One export at a time: each may take a lot of memory.
    running: Mutex<()>,
}

/// The file `suffix` belongs to, beside the main one at `path`.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    if suffix.is_empty() {
        return path.to_path_buf();
    }
    let stem = path.file_stem().and_then(OsStr::to_str).unwrap_or("map");
    path.with_file_name(format!("{stem}{suffix}"))
}

impl Exporter for ModExporter {
    fn name(&self) -> &str {
        &self.format.name
    }

    fn extension(&self) -> &str {
        &self.format.extension
    }

    fn export(&self, scene: &Scene, levels: &[LevelBake], path: &Path) -> Result<(), ExportError> {
        let _one = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        let pictures = levels
            .iter()
            .map(|l| {
                let image = &l.baked.image;
                Ok(exporters::Picture {
                    level: host::id_text(l.info.id.0),
                    width: image.width,
                    height: image.height,
                    png: encode(image, ImageFormat::Png)?,
                })
            })
            .collect::<Result<Vec<_>, ExportError>>()?;
        let name = path.file_stem().and_then(OsStr::to_str).unwrap_or("map");
        let indices = exporters::GuestIndices::new(&self.module.pre);
        let (files, _) = with_scene(&self.module, scene.clone(), |live| {
            let guest = indices?.load(&mut live.store, &live.instance)?;
            guest.call_export(&mut live.store, &self.format.id, name, &pictures)
        })
        .map_err(|e| ExportError::Encode(e.to_string()))?;
        let files = files.map_err(ExportError::Encode)?;
        if !files.iter().any(|f| f.suffix.is_empty()) {
            return Err(ExportError::Encode("the mod gave no main file".into()));
        }
        // Checked first: nothing is written if one of them is a surprise.
        let known = |s: &String| s.is_empty() || self.format.also_writes.contains(s);
        if let Some(f) = files.iter().find(|f| !known(&f.suffix)) {
            return Err(ExportError::Encode(format!(
                "the mod wants to write a file it didn't announce ({:?})",
                f.suffix
            )));
        }
        for file in &files {
            fs::write(beside(path, &file.suffix), &file.bytes)
                .map_err(|e| ExportError::Io(e.to_string()))?;
        }
        Ok(())
    }

    fn files(&self, _: &Scene, path: &Path) -> Vec<PathBuf> {
        let also = self.format.also_writes.iter().map(|s| beside(path, s));
        iter::once(path.to_path_buf()).chain(also).collect()
    }
}

/// A map format a mod opens.
struct ModImporter {
    format: importers::Format,
    module: Module,
}

impl Importer for ModImporter {
    fn name(&self) -> &str {
        &self.format.name
    }

    fn extension(&self) -> &str {
        &self.format.extension
    }

    fn import(
        &self,
        path: &Path,
        ids: &mut dyn IdGenerator,
        _library: &dyn AssetLibrary,
    ) -> Result<Imported, ImportError> {
        let bytes = fs::read(path).map_err(|e| ImportError::Io(e.to_string()))?;
        let name = path.file_stem().and_then(OsStr::to_str).unwrap_or("map");
        let mut scene = new_scene(ids);
        scene.name = name.to_owned();
        let indices = importers::GuestIndices::new(&self.module.pre);
        let (warnings, scene) = with_scene(&self.module, scene, |live| {
            let guest = indices?.load(&mut live.store, &live.instance)?;
            guest.call_import(&mut live.store, &self.format.id, name, &bytes)
        })
        .map_err(|e| ImportError::Invalid(e.to_string()))?;
        Ok(Imported {
            scene,
            warnings: warnings.map_err(ImportError::Invalid)?,
        })
    }
}
