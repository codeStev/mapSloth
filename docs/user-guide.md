# MapSloth user guide

## The window
- **Toolbar, row 1:** New, Open…, Save, Export…, Undo/Redo, and the tools.
- **Toolbar, row 2:** what stays the same for every tool: fit the view, grid, snapping, export resolution, darkness, previews and Wall check.
- **Tool panel (left):** the options of the current tool (wall type, door kind, lights, terrain slots, brush, prefabs, …) and, in the Select tool, of a selected wall, door or light; tools without options (Select, Place, Pan, Portal) don't show it. **‹** folds it away, **›** opens it again. The map stays where it is when the panel opens or closes; the panel covers its left edge. Switching tools shows how the tool works in the status bar and lets go of what was selected (objects stay selected for Select and Stamp).
- **Side panel (right):** the **Map** section (Level, Map size, Layers; click its header to fold it away and make room for the assets), and the Assets browser with search, Browse (categories, packs, tag sets, tags) and the color palette. Search results come best match first: words in the asset's name count more than in its folder or tags, and shorter names come before longer ones (so "stool" shows plain stools before broken ones); browsing without search words lists assets by name.
- **Map:** scroll to zoom; drag with the right or middle mouse button to pan.

## Tools
| Key | Tool | How it works |
|---|---|---|
| 1 | Select | Click objects, walls, doors, lights, notes or floor fills to select them; drag objects to move them; drag on empty space for a selection box (Shift adds). Corner handles scale (Shift keeps proportions), the round handle rotates (Shift: 15° steps). Drag wall points to reshape walls. |
| 2 | Place | Click to place the asset picked in the Assets panel; a preview of it follows the cursor where a click would put it (clicking an asset switches to Place, except in Fill, Wall, Path, Scatter and Terrain, which use it themselves). Colorable assets take the palette color; textures from Dungeondraft's *colorable* folders are tinted with it (also as floors). You can also drag an asset from the panel onto the map. |
| 3 | Pan | Drag to move the view. |
| 4 | Fill | Drag a rectangle, or click points of a polygon (click the first point or press Enter to close), to cover it with the floor texture in the tool panel's slot: click an asset while the Fill tool is on, drop one onto the slot, or **Use picked asset** (like the Path tool). The **Layer** menu chooses the layer new floors go on (the first Floor layer by default; pick an upper layer for roofs or floors over objects). **Fill the whole map** covers everything. |
| 5 | Wall | Click wall points; click the last point again or press Enter to finish; click the first point to close a room. Walls join existing walls. The menu sets what new walls block (wall, terrain, invisible, ethereal). **Wall texture:** click a wall texture (category *walls*) while the Wall tool is on, drop one onto the slot or **Use picked asset**, and new walls are also drawn with it, as thick as the texture is high, cut at doors, above objects and below Overhead, in the editor and in every export; **No texture** draws logical walls only (they block, but aren't drawn). **Thickness** sets how thick new walls are drawn (in cells, with the map's unit shown); **As thick as the texture** goes back to the texture's own height. With a wall selected, the menu, the slot and the Thickness slider change that wall. With **Wall check** (row 2, on by default, in every tool) walls lying on top of other walls are marked red; **Fix overlaps** cuts the redundant pieces (doors open through them anyway, but they are drawn and exported as extra walls). Overlaps where both walls have a door are left for you. **▶ Next** centers the view on one issue after the other. Wall check also marks doors narrower than a cell in orange, with a badge showing their width: a medium token doesn't fit through them (not an error, just something to know; windows don't count). |
| 6 | Door | Click a wall to put a door into it; drag the dots at a selected door's ends to resize it (also in the Select tool; Ctrl: snapping on/off); click a door to open or close it (try it with the light or vision preview). The menu sets the kind (door, window, secret door, portcullis, gate). |
| 7 | Light | Click to place a light; drag a light to move it (Esc puts it back). The tool panel sets the selected light's bright and dim radius in the grid's unit (ft; Enter applies) and scales every light on the level with a slider (×¼ to ×4 from where they were when you started dragging; one undo step). |
| 8 | Note | Click to add a numbered note; click a note to select it, drag it to move it. The tool panel lists the level's notes (click one to select it and center the view on it) and edits the selected note's key, title, read-aloud text and GM notes. |
| 9 | Terrain | Drag to paint the slot chosen in the tool panel (Shift: slot 1, the base). The panel lists the slots with previews (as many as you like, up to 32): click one to paint with it, drop a texture from the Assets panel onto a slot or press **Use picked asset for the slot** to put it there; drop one onto **New slot** to add a slot, and × removes a slot (what was painted with it goes to slot 1, the base). Any asset works as a terrain texture, not just terrain textures: an object's transparent border is cut off so it tiles without gaps, and where a slot's texture is see-through (e.g. scattered leaves) slot 1 shows through, so the leaves lie on the base ground. **Plain colours:** click a slot (or New slot) and pick a palette colour or use the colour wheel: the slot paints that colour (a texture dropped on it later wins). The **Strength** slider (5–100 %) sets how fast the brush covers. The menu switches to **Erase (transparent)**: the brush takes the terrain away softly, partly at low strength, so it gets see-through; **Remove all terrain on this level** takes it all away (one undo step). Where a level has no terrain and nothing else is drawn, it is transparent: in Foundry the levels below show through (e.g. clouds you can half see through, the ground under a tower's upper floor). |
| 0 | Scatter | Drag to scatter copies with random rotation, size and mirroring. The tool panel holds a list of assets to mix (drop assets from the Assets panel onto it, or **Add picked asset**; × removes one); each copy is a random one of them. Each entry keeps the palette colour it was added with (a dot on its thumbnail): click an entry, then a palette colour or the colour wheel, to change just that entry; the same asset can be in the list in several colours. With an empty list, the picked asset is scattered in the palette colour. **Density** (sparse, medium, dense) sets how close the copies are. |
| L | Liquid | Drag to paint the liquid chosen in the tool panel: water, lava, swamp or acid. Switch the **Mode** menu to **Erase (any liquid)** to take liquid away under the brush, whatever kind it is (Shift-drag does the other mode for one drag). **Remove all liquid on this level** clears it in one undo step. |
| P | Path | Click points of a road or trail (click the last point again or press Enter to finish). The texture comes from the tool panel's slot: click an asset while the Path tool is on, drop one onto the slot, or **Use picked asset**; the width menu sets the width. In the Select tool, click a path to select it and drag its points. |
| T | Portal | Drag the entrance, then drag the target area (switch the level first for stairs), or press Enter to leave it unlinked. With a portal selected, the side panel names it, sets its trigger (**On entering**; **On interaction**: players confirm the move in Foundry; **GM only**: exported switched off, for the GM to turn on), links it to another map (**Link map…**, **Go to**, **Unlink**). |
| K | Stamp | Prefabs: select objects with the Select tool, name them in the tool panel and **Save** (a light selected with the Select tool comes along; lights merely lying on the objects don't). Pick a prefab (the panel shows it, and lists its assets and lights: × takes one out of the prefab) and click the map to place a copy – a see-through preview follows the cursor, snapped and turned as it will land; **Shift + mouse wheel** turns the stamp by 90°, **Alt + mouse wheel** turns it freely (also ↺ / ↻ / 0° in the panel). Esc drops the picked prefab (again: back to Select). Objects keep their layer kind (Overhead, GM). |
| B | Break | Breaks an object into pieces (one undo step). Click the object (or select it before switching to the tool), then either click where it is struck (**Impact points**: cracks radiate from each point and rings join them, small shards near the impact, larger pieces further away) or click points of a crack across it (**Crack line**: it splits along a jagged version of the line, with a few branch cracks). The cracks are previewed as you click; **Pieces** and **Roughness** change them, **New pattern** tries another one. **Enter** or **Break** breaks it: the pieces stay where they are, with dark crack lines between them, and are selected, so you can drag them apart with the Select tool. Right-click or Delete takes the last point back, Esc starts over. Each piece is an ordinary object (the same asset, cut to its shape): move, turn, recolour, put it on another layer, copy it or break it again. |

**Brushes** (Terrain, Scatter, Liquid): the slider in the tool panel sets the radius freely from ¼ to 16 cells, [ and ] change it by 20 %; a circle at the cursor shows the brush. Each brush tool keeps its own size. Esc during a stroke takes it back.

Grid (row 2): square, hex rows (pointy tops), hex columns (flat tops) or none; changing it is undoable. On hex grids, snapping puts things on hex centers ("half cells": centers and corners).

Snapping (row 2): grid snapping (off, cells, half cells, centers; **G** cycles) and snapping to other objects. Hold **Ctrl** to toggle snapping while you place, move or draw: free when snapping is on, snapped to cells and objects when it is off. Objects tagged as wall-mounted (sconces, wall decorations) hang flush on nearby walls.

## Shortcuts
| Keys | Action |
|---|---|
| Ctrl+Z / Ctrl+Y (Ctrl+Shift+Z) | Undo / redo |
| Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Shift+S | New, open, save, save as |
| Ctrl+A | Select everything visible |
| Ctrl+C / Ctrl+X / Ctrl+V | Copy / cut the selected objects; paste them at the cursor (also into another map) |
| Click a selected object again | Select the object under it (again: the next one, round the stack) |
| PageDown / PageUp | Move the selected objects one step back / forward, past the next object they overlap |
| Shift+PageDown / Shift+PageUp | Move them to the back (right above floors and terrain) / to the front |
| Delete / Backspace | Delete the selection |
| R / Shift+R | Rotate the selection by 15° / −15° |
| + / − | Scale the selection up / down |
| Arrow keys (Shift: finer) | Nudge the selection |
| O | Open/close the selected door, switch the selected light on/off |
| [ / ] | Shrink / grow the brush (Terrain, Scatter, Liquid) or the selected light |
| V | Vision preview: darken what can't be seen from the cursor |
| F | Fit the map into view |
| G | Next grid snap mode |
| Enter | Finish the polygon or wall being drawn |
| Esc | Cancel what's being drawn or dragged; leave the current tool |

## Map size
**New** (Ctrl+N) asks for the map's width and height in grid cells. To change it later, set **Map size (cells)** in the side panel and press **Apply** (undoable). The map grows or shrinks to the right and bottom; the top-left corner stays. Terrain is cut off or extended (new areas get the first terrain slot) on every level; objects, walls and other elements outside the new size stay where they are, so you can grow the map again or move them in.

## Levels
The **Level** menu above the layers switches floors; **−** removes the current level (with the walls, lights and notes only on it); **+ Above** adds a level on top of the current one, **+ Below** one under it (a cellar), both as high as the current one. The name field renames the level (Enter); **Floor at** and **Height** set where its floor is and how high it is up to the next floor, in the grid's unit (Enter applies; negative floors are below ground). VTT exports use them: the level with its floor at 0 or the lowest one above 0 is where a Foundry scene opens, and levels below 0 only show themselves. Levels stay in the order of the menu. New levels have no terrain, so they are transparent where nothing is drawn; to make an imported or painted level see-through, remove or erase its terrain with the Terrain tool. **Levels below** (row 2, on by default) shows the levels under an upper level beneath it, as Foundry shows them (from the ground up; underground levels show nothing below them). Untick it to see only what is on the current level. Edits always go to the current level; the levels below are redrawn shortly after they change. Each level has its own art (floors, objects, terrain, liquids, paths); walls, doors, lights, notes and portals belong to the level they were drawn on. **Move selection to … Move** puts the selected objects (any number), floor, path, wall (with its doors) or light on another level, at the same spot and on the layer with the same name (added there if it's missing); you stay on the current level, and it is one undo step. **Stairs:** with the Portal tool, drag the entrance, switch to the other level, then drag the target there; *Follow* jumps between the floors.

## Colors and layers
- Colorable assets (Dungeondraft's "Colorable" tag) use the palette color when placed; with objects selected, picking a color recolors them. ∅ keeps the original colors. The round swatch after ∅ opens a colour wheel for any colour: click or drag on the wheel for hue and saturation, set the brightness with the slider or type a hex code, then **Apply**. A colour that isn't in the palette shows as a dot in the middle of the wheel swatch. With a light selected, the palette recolors the light.
- **Layers:** each level has its own layers, drawn bottom to top as listed (the top one over the others). Any layer holds objects and floors. Click a layer to put new objects on it (highlighted) and edit it below the list: **+** adds a layer above it, **−** removes it (what's on it moves to the layer below), **▲ ▼** move it up or down, the name field renames it (Enter), the menu sets its role, the slider its opacity; the checkbox shows or hides it. **Move selection here** puts the selected objects or floor onto it. Roles: *Floor* layers at the bottom of the list are ground (paths, liquids and the grid lie above them) and get new floors; *Objects* layers get new objects; *Overhead* is drawn above tokens and walls (roofs, tree tops); *GM* is only visible to the game master. To order objects within a layer, use PageDown/PageUp.

## Importing Dungeondraft maps
**Open…** also accepts `.dungeondraft_map` files. They open as a new, unsaved map; save it as a `.slothmap`. Every Dungeondraft level becomes a level (named by its label) with its own art and its walls and lights. Dungeondraft levels have no height: the one named like the ground (*Ground*, *Street*, …; else the first one not named like a cellar) is the ground, levels named like *Underground*, *Cellar* or *Dungeon* go below it, the others above it; an upper level's terrain is left out if it is unpainted or a copy of the ground's. Taken over: Dungeondraft's layers (with their names and order), objects (with their colors) and floor patterns on their layers, walls with their textures, doors (with their images) and windows, roofs (on a *Roofs* layer between "Above Walls" and "Above Roofs", shaded by the sun like in Dungeondraft; ridge and edge strips not yet, and tiles don't turn along vertical ridges), terrain, water and lights. The status bar lists what wasn't: caves, texts, paths, Dungeondraft's built-in assets, and assets whose packs aren't imported yet (import them first, then open the map again).

## Exporting
**Export…** asks for a file; its type picks the format (*Foundry VTT scene* unless you choose another):
- **Universal VTT** (`.dd2vtt`): image, walls, doors (as portals) and lights, for VTTs that import Universal VTT. The format knows fewer kinds than MapSloth: windows become openings in the wall (sight and movement pass), secret doors stay wall (so players don't find them; make them secret doors in the VTT), walls that only block movement are left out, and lights keep their dim radius (importers usually make bright half of it). Doubled walls are written once. A map with several levels writes one file per level (`<name>-<n>-<level>.dd2vtt`), e.g. one Roll20 page each. **Roll20:** *Page Menu → Create Page → Upload Background* and drop the `.dd2vtt` file (walls and lights need a Roll20 subscription); a lower resolution (e.g. 70 px) keeps the file small.
- **Foundry VTT scene** (`.json` plus `.png` files next to it): import the JSON via a scene's *Import Data*, then upload the PNGs to Foundry next to each other and make sure the levels' images point to them. Walls, doors, lights, liquids and portals (as regions) are included: stairs at the same spot become *Change Level* regions, other same-map portals *Teleport Token* regions (if you import into an existing scene with *Import Data*, pick the teleport destinations again). Needs Foundry VTT v14 or later: the map becomes one scene with Scene Levels. Each level gets a background PNG (`<name>-<n>-<level>.png`) and, if it has Overhead art such as roofs or tree tops, a foreground PNG drawn above tokens (`…-foreground.png`); levels above the ground are transparent where nothing is drawn, so the levels below show through, and each level shows the others from the ground up (underground levels only themselves). The floors of upper levels become *Define Surface* regions, so tokens stand on them and can't see or move through them; stairs span both levels. The scene opens on the ground level. Walls, lights and regions are on their levels.
- **Image (PNG)**: one per level, like above.

**Light preview** shows lights the way VTTs do: the map is darkened to its darkness (Daylight previews like night), each light lights its bright radius fully and its dim radius half.

**Lights in VTTs:** Foundry and other VTTs only show lights where the scene is dark. Set the map's darkness in row 2 (*Daylight*, *Dusk*, *Night*, *Pitch dark*); it is saved with the map and exported as Foundry's darkness level and Universal VTT's ambient light. In Daylight, exported lights exist but barely show.

The resolution menu in row 2 sets pixels per grid cell (50–256). Assets missing from the library are left out and reported in the status bar.

## AI assistants (MCP)
MapSloth can let an AI assistant such as Claude look at and edit the open map through the Model Context Protocol. Switch on **MCP server** in the second toolbar row; the status bar shows the address (`http://127.0.0.1:7350/mcp`). It only accepts connections from this computer and stays on across restarts until you switch it off. In Claude Code:

```sh
claude mcp add --transport http mapsloth http://127.0.0.1:7350/mcp
```

Clients that only start servers as programs (such as Claude Desktop) use MapSloth's own executable with `--mcp-stdio`; it passes their requests to the running app, so MapSloth must be open with the MCP server switched on. For Claude Desktop, in `claude_desktop_config.json`:

```json
{ "mcpServers": { "mapsloth": { "command": "/path/to/MapSloth.AppImage", "args": ["--mcp-stdio"] } } }
```

On Windows, use the path to `MapSloth.exe`.

The assistant can read the map (levels, layers, objects, walls, doors, lights, notes, floors, paths, portals), get an overview of your asset library (categories, packs, tags), search it and look at thumbnails of what it finds, place (also on another layer; wall-mounted assets such as sconces hang on the nearest wall like in the app), scatter, move, turn, scale, recolour, break, select and delete objects, resize the map and change its grid and darkness, show or hide layers, draw and reshape walls, add and edit doors, lights, notes and portals (also stairs to another level), lay and edit floors and paths, paint and erase terrain (also in plain colours) and liquids, remove a level's liquid, add, rename, remove and switch levels, add, change, reorder and remove layers and move things between them and between levels, save and stamp prefabs, undo and redo, and take a screenshot of the current level, with walls, doors, lights, notes and portals drawn on top and, if it asks for it, the map's darkness and lights as a VTT shows them. It can also save the map, open another one, start a new one and export it. It never drops unsaved changes or replaces an existing file unless it passes an explicit option, which it is told to ask you about first; if it does drop changes, their autosave copy is kept and offered at the next start. Every change shows at once and is one undo step, so you can undo it like your own. Coordinates are grid cells from the map's top-left corner. The port can be changed in the settings file (`services` → `mapsloth.mcp` → `port`).

## Where files live
| What | Linux | Windows |
|---|---|---|
| Asset library index | `~/.local/share/mapsloth/assets` | `%APPDATA%\MapSloth\assets` |
| Autosave copies | `~/.local/share/mapsloth/recovery` | `%APPDATA%\MapSloth\recovery` |
| Prefabs | `~/.local/share/mapsloth/prefabs` | `%APPDATA%\MapSloth\prefabs` |
| Settings | `~/.config/mapsloth/settings.json` | `%APPDATA%\MapSloth\settings.json` |

`MAPSLOTH_DATA_DIR`, `MAPSLOTH_ASSETS_DIR` and `MAPSLOTH_CONFIG_DIR` override these.

## Autosave
Every 30 seconds (configurable via `autosaveSeconds` in the settings file), unsaved changes are copied to the autosave folder; your map file is only written when you save. After a crash, MapSloth offers to restore the copy at the next start.
