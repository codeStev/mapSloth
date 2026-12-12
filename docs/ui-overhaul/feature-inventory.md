# UI overhaul: feature inventory

Input for redesigning MapSloth's window and workflow. It lists everything the UI has to give access to today (from the [user guide](../user-guide.md), v0.1.2), how it is laid out now, and where the current layout gets in the way. The chosen layout is the workbench ([ADR-0059](../adr/0059-workbench-desktop-layout.md)), built from `sloth-ui` ([ADR-0060](../adr/0060-sloth-ui-component-library.md)).

## Who uses it and how
A game master builds battlemaps for a tabletop session: import asset packs once, then per map: rough out the structure (walls, rooms, levels), lay the ground (terrain, floors, paths, water), furnish (place, scatter, stamp prefabs), light it, check it, export to the VTT. Sessions are long and mouse-heavy with one hand on the keyboard; the map should get as much of the screen as possible. Huge asset libraries (tens of thousands of assets) must stay quick to search and browse. Desktop only (Linux, Windows), mouse + keyboard, dark UI expected for long sessions.

## Features

### Files and app
- New map (width × height in cells), open (`.slothmap`, also Dungeondraft `.dungeondraft_map` import), save, save as.
- Export: Foundry VTT scene (v14, with Scene Levels), Universal VTT (`.dd2vtt`, one per level), PNG (one per level); export resolution 50–256 px per cell; confirmation listing files that would be replaced.
- Autosave every 30 s to recovery copies; restore offered at start.
- Undo/redo for every change.
- MCP server switch (AI assistant access), address shown when on.
- Copy/cut/paste objects, also between maps.

### Asset library
- Import packs (Dungeondraft packs, folders of images); indexed in place; pack authors' reading wishes shown in one confirmation.
- Search (ranked), browse by category, pack, tag set, tag.
- Thumbnails grid; click an asset to fill the current tool's slot or switch to Place; drag an asset onto the map or onto a tool slot.
- Missing assets shown as placeholders.

### Colour
- Palette of swatches, "no colour" (∅), colour wheel (hue/saturation, brightness, hex, Apply).
- A line saying what picking a colour does right now (recolour selection, colour of new lights, a terrain slot, a scatter entry, …).

### Tools (16, each with keys)
| Group | Tool | Key | Settings / actions in the tool panel |
|---|---|---|---|
| View | Select | 1 | selection box, move, scale/rotate handles, reshape walls; "Selected …" sections for any element |
| View | Pan | 2 | – |
| Objects | Place | 3 | turn slider, "Don't turn"; preview under cursor; Shift/Alt+wheel turn |
| Objects | Scatter | 4 | asset mix list (each entry with its own colour), density, brush size; Shift erases |
| Objects | Stamp | 5 | prefabs: save selection as prefab, pick, preview, list its assets/lights, turn |
| Objects | Break | 6 | impact points or crack line, pieces, roughness, new pattern, Break |
| Ground | Fill | 7 | floor texture slot, rectangle/polygon, layer menu, fill whole map, selected fill |
| Ground | Terrain | 8 | paint on ground or a paint sheet on a layer (above a chosen object, up/down), slots (up to 32, texture or plain colour), strength, hardness, brush size, erase mode, remove all, remove sheet |
| Ground | Liquid | 9 | water/lava/swamp/acid, erase mode, brush size, remove all |
| Ground | Path | 0 | texture slot, width, selected path |
| Structure | Wall | W | blocks (wall/terrain/invisible/ethereal), texture slot, thickness, selected wall |
| Structure | Door | D | kind (door, window, secret, portcullis, gate), open/close, resize |
| Structure | Portal | T | trigger (entering, interaction, GM only), link to level/other map, go to, follow |
| Notes | Light | L | bright/dim radius, colour, on/off, scale all lights of the level |
| Notes | Note | N | numbered notes: key, title, read-aloud, GM notes; list of notes (low priority) |

Shared tool conventions: click selects, panel shows "New …" settings then "Selected …"; Enter finishes, Backspace takes a point back, Esc cancels (twice: back to Select); Ctrl toggles snapping; Shift in brushes does the other mode; `[`/`]` brush size; status bar explains the current tool.

### Map structure
- **Levels:** switch, add above/below, remove, rename, floor elevation and height; "levels below" shown as an underlay; move selection to another level.
- **Layers** per level: add, remove, reorder, rename, role (Floor, Objects, Overhead, GM), opacity, visibility; highlighted layer gets new objects; move selection to a layer.
- **Map size** (cells) with Apply; grid type (square, hex rows, hex columns, none); darkness (daylight, dusk, night, pitch dark).
- Object order within a layer (PageUp/PageDown, to front/back).

### View and checks
- Zoom (wheel), pan (right/middle drag), fit map (F).
- Grid snapping mode (off, cells, half cells, centers; G) and snap to objects.
- Light preview (as a VTT shows it), vision preview from the cursor (V), editor marks on/off (H), levels below on/off.
- Wall check: overlapping walls (red, Fix overlaps), doors narrower than a cell (orange badge), ▶ Next issue.
- Status bar: tool hints, results, MCP address, export reports.

## Current layout (v0.1.2)
- **Toolbar row 1:** undo/redo + all 16 tools in five groups.
- **Toolbar row 2:** File and View menus, then global settings that are the same for every tool: fit view, grid, snapping, export resolution, darkness, light preview, Wall check, MCP switch. Both rows scroll sideways in a narrow window.
- **Left: tool panel** (foldable): the current tool's settings, "New …" then "Selected …".
- **Right: side panel:** Map section (level, map size, layers; foldable), Portal link section, asset browser (search, browse tree, thumbnails), colour palette with its explanation line.
- **Centre:** the map (OpenGL underlay).
- **Bottom:** status bar.

## Where it gets in the way (to verify with the user)
- **Everything is on screen at once:** two toolbar rows, two side panels and a palette leave the map a smaller centre, and nothing tells which controls matter for the current step.
- **Global settings mixed with menus** in row 2 (export resolution next to snapping next to the MCP switch); rarely changed map properties (grid, darkness, resolution) take prime space.
- **16 equal tool buttons** without a visible workflow (structure → ground → objects → light → check → export); the groups are there but don't guide.
- **Level and layer management is buried** in the right panel between map size and assets, although switching levels and layers is frequent.
- **The colour palette sits under the asset browser** but acts on very different things depending on the tool, explained by a line of text.
- **Selection editing is split:** "Selected …" sections appear in the left panel per tool, portal links in the right panel.
- **The status bar carries important guidance** (how a tool works, what wasn't exported) where it is easy to miss.
- **Export and checks are separate:** Wall check lives in row 2 and the View menu, export in File; there is no "ready for the VTT?" step.

## Constraints for designs
- Slint 1.x widgets with our own styling; the map is an OpenGL underlay behind the UI, so panels over the map must be opaque or cheap to blend.
- Every tool's panel is described by data (`Panel` with widgets: buttons, menus, numbers with slider and unit, slots, lists) from `mapsloth-tools`; a redesign styles and arranges these, it doesn't hand-build each tool.
- Keyboard shortcuts stay (see the user guide).
- Must work from 1280×720 up to 4K; panels foldable.
- Original look; no imitation of other map editors.
