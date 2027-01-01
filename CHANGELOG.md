# Changelog

All notable changes to MapSloth. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow [Semantic Versioning](https://semver.org/). Details on every feature are in the [user guide](docs/user-guide.md).

## [Unreleased]

### Added
- **Saving a stamp in the Stamp tool**: a selection is kept when you switch to it, and its panel saves it as a stamp, ready to be placed.
- Android: **Add to selection** (Select tool) and **Remove copies** (Scatter tool) are switches on the map, for what so far needed the pen's button.
- A **locked layer** says so on the map before you draw, with **Unlock** beside it.
- The command search (Ctrl+K, Android: **⋮ › Find a command…**) finds every menu entry: **Print…**, **Import packs…**, **Import images…**, **Install mods…**, **Export all maps…** and **Remove this level's terrain…** were missing.
- Android: imports, exports and sending **go on while the app is left or the screen is off**, with a notification that shows how far they are and, if you are elsewhere, how they went.
- Closing the desktop app while something runs **asks first**, cancels it and closes once nothing is half-written.
- **Activity**: imports, exports, prints, pack writing, mod installs and sending to Foundry show what they do, how far they are and how they went in a place of their own (the status bar; the top bar on Android). A click lists them, with **Cancel**, **Try again**, **Show in folder** (Android: **Share…**, **Print…**). Failures no longer open a dialog while you draw, and hints and results no longer wipe each other in the status line.
- **Mods**: *Mods › Installed mods…* (Android: **⋮ › Mods…**) installs `.slothmod` files that add tools, commands and map formats, from any folder, on Android also with the file picker or from a network share; they are copied into a mods folder of MapSloth's own (`Documents/MapSloth/Mods`). Mods run sandboxed, without files or internet, and may only do what you allow when installing; each can be switched off or removed. How to make one: [docs/modding.md](docs/modding.md).
- A **Cave** mod: drag over an area and it fills with caverns, passages and pillars. The user guide lists it with the other mods to download.
- Mods can put down **water and other liquids, paint the ground and make portals** (interface 1.1; mods made for 1.0 run unchanged). The new example mod **Landscape** makes a pond with all three.
- The **Dungeon rooms** mod is now also a tool and builds dungeons that look the part: rooms of different sizes and shapes with rock between them, joined by corridors with loops and dead ends, a hall, fallen-in rooms, archways, portcullises, locked and secret doors. **Themes** make them a crypt, a prison, a mine, a stronghold or a temple with a pool of water, with matching rooms, doors and lights, and furniture from your own library (the mod asks to read it), and numbered **notes for the GM** say what each room is for.
- **Better textured walls**: a wall's free ends get the pack's end piece where it has one (`…_end`), walls can cast a **soft shadow** (Wall tool, for new and selected walls; Dungeondraft maps keep theirs), and new walls look like the textured walls already on their level. The assistant can set shadows too (MCP `draw_wall`, `edit_wall`).
- Wall, path, floor and terrain textures are sharper in the editor when zoomed in.
- **A map collection as a Foundry module** (**Export… › Maps › All maps of …**): one zip with all maps, their images and an adventure to import, in folders like the collection's categories; portals between its maps move tokens.
- **Printing** (File › Print…, Ctrl+P): the map as a poster PDF at one square per inch, split into sheets your printer prints (e.g. A0 from A4) with glue strips, cut lines and numbered seams, so the sheets fit together and nothing but the map is left once glued. The poster size is suggested to fit the map (or chosen), the chosen levels go together on one poster or one each (laid out and turned to need the fewest sheets), a second map or level can go on the back (double-sided, with a duplex test page), upper levels and roofs can be printed as lift-off overlays cut to their shape (pieces of all overlays share sheets, turned when that fits better), and greyscale or ink-saving greyscale keep the map readable in black and white; walls can be printed as lines. A preview shows the joined poster and every sheet before saving.
- Stamp variants: recolour colourable assets of the picked stamp (click one in *In this stamp*, then a palette colour) or take assets out, and stamp the result without changing the saved stamp; **Save as a new stamp** keeps a variant, **Save over “…”** replaces the stamp with it, **Back to the saved stamp** drops it.
- The library's Stamps tab has a search by name and the colour palette.
- Where an asset is stored: right-click an asset in the library, or select objects of one asset (the inspector's **File** row; with the Place tool, the picked asset), to see its pack, the file on disk and its path inside a pack file, copy them, or open the folder in your file manager (**Show in folder**). The assistant can ask too (MCP `asset_location`).
- Plugin API: pointer events say what the pointer is (`PointerEvent::kind`: mouse, finger, pen or a pen's eraser end) and how hard a pen presses (`pressure`, 0 to 1). The built-in brushes use them on tablets: Terrain paints with the pen's pressure (its Strength slider is the most), and the eraser end erases with Terrain and Liquid and removes with Scatter. Plugins that build `PointerEvent`s need the two new fields.
- Plugin API: tools can word their texts for touch UIs (`ToolView::touch`, `ToolView::says`, `Tool::touch_hint`); the built-in tools do ("Tap", Done, Undo point, Cancel, the pen's button), so the Android app no longer asks for clicks, keys or the wheel. Plugins that build `ToolView`s or `ToolContext`s need the new `touch` field.
- A Foundry VTT export puts a copy of the map (`<name>.slothmap`) into its folder, next to the scene's JSON and images, so each exported scene keeps the map it was made from.
- Android: **exporting**. **Export…** in the app bar offers the desktop's formats and resolutions and says what gets written; each export gets a folder of its own in `Documents/MapSloth/Exports`, and **Share…** hands its files to other apps.
- Android: **levels and layers**. The button with the level's name in the app bar opens them: switch, add, remove, rename and reorder them, set a level's floor and height, a layer's role, opacity and tiles, move the selection there, and remove a level's terrain.
- Android: **map settings and view switches**. **⋮ › Map settings…** adds or removes cells at a side and sets grid and darkness; **View** switches the light, vision and levels-below previews, the marks, the legend, Wall check and snapping to objects.
- Android: **Ready for the VTT?** (**⋮**) lists what needs a look before exporting, with **Show** and **Fix**; the export dialog says how many things do. **Wall check** marks overlapping walls and narrow doors, goes through them and fixes overlaps.
- Android: **sending to Foundry VTT**. **⋮ › VTT connections…** sets up and checks relays (API keys are kept encrypted on the tablet), **Send to Foundry VTT…** picks the world and the folder or scene, **Update in Foundry VTT** sends again where the map went last.
- Android: **printing**. **⋮ › Print…** is the desktop's print mode with its preview; the PDF goes to `Documents/MapSloth/Exports`, and **Print…** hands it to a printer, **Share…** to another app.
- Android: **portals** show on the map with their names and links; with one selected, **Go to** follows it and **Link map…** links it to a portal in another map.
- Android: the library's **Stamps** tab (search, pictures, a tap picks one for the Stamp tool), **Browse** (categories, packs, tag sets, tags) and **Import images…** for a folder of images in `Documents/MapSloth`.
- Android: **⋮ › Find a command…** is the desktop's command palette (tools, commands, stamps and assets by name). With a **keyboard** attached the desktop's shortcuts work, with a **mouse** the wheel zooms (Shift or Alt with it turns what is put down) and the other buttons move the view.
- **Printing at another scale**: besides one inch a square, a map can be fitted onto one sheet or the chosen poster size, or printed with squares of your own size.
- **Arranging a print by hand**: drag the levels in the *Joined* print preview, or turn them; they are drawn onto sheet edges and into line with each other. **Arrange automatically** goes back.
- **Print** in print mode prints directly: on Linux on the printer you choose, at actual size and on the right paper; elsewhere it opens the PDF viewer. On Android it opens the print dialog with paper and duplex set.
- Double-sided prints with overlays keep each overlay sheet on its own paper (blank backs).
- The assistant can write the map as a poster PDF (MCP `print_map`); printing it stays up to you.
- **Locked layers**: the lock beside a layer's eye keeps what is on it from being picked or changed; clicks go through to what lies below. Saved with the map, on the desktop and Android; the assistant can lock layers too (MCP `edit_layer`).
- **Paths and liquids on layers**: the Path and Liquid tools have a **Layer** menu, so a road can cross a river as a bridge, a carpet runner lie on a floor or a pool on a roof. New ones still go on the ground unless you pick a layer; a selected path can be moved to another layer.
- **Turned floor textures**: the Fill tool's **Turn texture** turns planks or roof tiles; a selected floor can also be made darker (**Shade**) without losing its colours.
- **Dungeondraft roofs** keep their colours on the shaded side, have their tiles turned along the ridge and get their ridge and edge strips.
- **Tool wheel**: the mouse's Back button (**View › Tool wheel button** picks another), or the S Pen's side button while hovering on Android, opens a wheel around the pointer with the six tools used last, undo and redo.
- Android: releases come with a signed **APK**; **About** on the start screen shows the version and the licences.
- Android: test builds install as an app of their own, **MapSloth Test** with a red icon, beside the released one; both use the maps and packs in `Documents/MapSloth`.
- Android: **Versions** on the start screen lists the releases, the newest builds of `develop` and those of pull requests, each in a tab of its own, downloads one and hands it to Android's installer.
- Android: **▶ Play the sound** in the Door tool plays the door's sound, fetched from your Foundry as on the desktop.
- Android: **Choose packs…** in the library imports asset packs from anywhere Android's file picker reaches (SD card, other apps' storage), without copying them.
- Exports: choose how the images are written: **PNG**, **WebP** (smaller, no loss) or **JPEG** (smallest). It applies to the Foundry VTT, Universal VTT and image exports.
- **Map collections**: keep the maps of a campaign together in nested categories (**File › New collection…**; on Android **⋮ › Map collection…**) and switch between them with a click. Unsaved changes and undo steps stay with each map, and **Save all** saves them together. The maps remain ordinary files.
- **Share as one file…** writes a collection with all its maps as one file, to share or back up a campaign (assets are not in it). Opening such a file unpacks it into a folder of its own.
- Android: **Network share…** in the library imports asset packs from a Windows (SMB) share: enter the server, then go through its shares and tick folders and `.dungeondraft_pack` files, as many as you like. Images already used stay on the tablet; when the server is off, the app says so.
- Images of a pack that was missing appear after importing it again, without restarting the app.
- Android: **themes**. **View** offers the desktop's themes (Moss Dark, Parchment Light, Islands Dark, High Contrast or the system's dark or light mode) and your own from `Documents/MapSloth/Themes`.
- Android: the start screen shows a picture of each map, and **New map** asks for its size.
- Android: **notes** show on the map with their keys.
- Android: lists in the tools' settings can be changed as on the desktop: **×** takes out a terrain texture, a Scatter asset, a part of a stamp or a portal's image, and **Replace…** (**Choose from the library…** while empty) puts another asset into the chosen entry.
- Android, as on the desktop: hold an asset in the library to see where it is stored (the inspector's **File** row says it for the selection); **To front** and **To back** for selected objects; a slider for the size of the library's thumbnails; the send dialog says what gets sent and what needs a look first; the legend folds; Ctrl+V pastes where the mouse or pen is. A tap on the tool's hint or the status line shows all of a long one, and the start screen says how to fill an empty library.
- **Pack builder** (File › Pack builder…; Android: **⋮ › Pack builder…**): make asset packs from your own images and folders, with names, categories, tags, tag sets, *Colorable*, *Hangs on walls* and a licence. Saved as `.slothpack`, which comes straight into your library and can be opened again to go on, or as `.dungeondraft_pack` for Dungeondraft. `.slothpack` files import like Dungeondraft packs, also from network shares.

### Changed
- Print mode on the desktop hides the library and the map dock, so the preview has their room.
- Android: the **⋮** menu is grouped into **File**, **Map**, **Foundry VTT** and **Mods**.
- One export dialog for **this map** and for **all maps of the collection**, with the same settings and a summary of what gets written (**File › Export all maps…**; on Android also at the bottom of the collection panel).
- Desktop: without a collection, the right dock says what one is for, with **New collection…** and **Open collection…**.
- **Esc closes every dialog**, also the mods, the pack builder and the VTT connections; removing a mod asks first.
- Android: an empty library names all ways to import packs, not only the `Documents/MapSloth` folder.
- Importing asset packs over a network is up to several times faster: neighbouring images are read together instead of one by one, so the import no longer waits for the server at each image.
- New assets go exactly where you put them (Place, Stamp, dragging from the library); hold **Ctrl** to snap them to the grid. Moving objects and drawing still snap as set.
- Stamps are saved from the Select tool (**Save as a stamp** in the inspector, with objects selected); the Stamp tool places them and makes variants.
- The Stamp tool's panel no longer lists every stamp: stamps are picked in the library's **Stamps** tab, so the panel keeps to saving, the picked stamp and turning.
- The Stamp tool turns stamps like the Place tool turns objects: a **Turn** slider and **Don't turn** instead of the ↺ / ↻ / 0° buttons, and the turn stays when you pick another stamp or press Esc.

### Fixed
- **Sending to Foundry**: while **Send** can't be pressed, a line beside it says why (no world picked, the world isn't open, an export is running).
- Android: the **library on a tablet** has room for its assets: importing is one menu, and the filters, colours and size share a line.
- Android: a **panel opening over what you just touched** moves the map aside, so it stays in view.
- Android: **print settings on a phone** use the whole height, and the **⋮ menu** always opens at its top.
- Android: labels of tiles in the tools' settings are no longer cut off, and a tool's hint no longer shows twice.
- Android: Terrain and Liquid say how to erase **without a pen**.
- **Share as one file…** is listed under Activity when done, with **Share…** (desktop: **Show in folder**); on Android the panel says beforehand that unsaved maps go in as last saved.
- A **portal's target** drawn over its own entrance is refused with the reason, instead of making a portal that leads nowhere; on the level it leads to, a portal says where it comes from.
- **Scatter** puts nothing beside the map, and is as dense at its edge as in the middle.
- The **palette marks the colour of what a click there changes**: the chosen terrain slot, Scatter asset or stamp part, not always the colour for new objects.
- **New map…** in a collection asks for the map's name, instead of quietly starting a map outside it.
- The **pictures of maps** (Android's start screen) show the levels below an upper one.
- Small **broken pieces** no longer vanish when zoomed out.
- The assistant's tools take the kinds of elements in the singular and the plural (MCP `list_elements`, `select_element`, …).
- **Esc** closes the *Map size*, *New map*, *Export map* and *Ready for the VTT?* boxes too, and **drop-down lists** take the arrow keys, Enter and Esc.
- The **inspector** shows its settings before the levels below it take the room (*Save the selection as a stamp*, *Its layer*), and its **Colour** row shows every swatch.
- The buttons of the *Export map* and *VTT connections* boxes **stay put** while messages come and go, and the status bar's second line is no longer cut off in the *Compact* density.
- **Stamps at hand:** the Stamp tool opens the library on its **Stamps** tab (tools that use assets on **Assets**), the picked stamp is marked there, and a stamp saved with the Select tool is picked when you switch to the Stamp tool. A name typed for a new stamp is saved by the button only: leaving the field used to save a stamp of its own.
- **Plainer messages:** opening a map says how many of its assets are missing from the library; a relay, server or network share that can't be reached is told in plain words instead of system errors; a print that doesn't fit says what to change.
- The **View menu** says which of your own theme files can't be read, and why; they used to be left out without a word.
- The **command search** (Ctrl+K, on Android *Find a command…*) finds the themes, on the desktop also the density, and *Add a level below*.
- A note **without a title** is listed as “Untitled” instead of as an empty row.
- The **print preview** draws the grid as thin as it is on paper.
- Android phones: **Cancel**, **Undo point** and **Done** lie at the bottom while you draw, so the top of the map stays free; the first point no longer vanishes under them.
- Android tablets: a map opened while a side panel was showing fills the map area, instead of being small and off-centre.
- **Importing a folder of images** sorts them by folders called like a category (`walls`, `terrain`, `patterns`, …), so *For this tool* finds them; they all came in as objects.
- An **empty library** says what narrows it: the search, *For this tool*, *Recent* or Browse.
- A new map takes the **name of the file** it is saved to, so Foundry, prints and exports no longer call it “Untitled map”.
- **Scatter** leaves no gaps in a fast drag.
- The **Portal tool** selects a portal you click.
- Selection handles stay on the selection when a dock is resized.
- A **new category** of a collection is named right away; its name used to go to the tools as shortcuts.
- **Enter** creates the map in the New map dialog.
- Android: the library no longer stalls the screen while many thumbnails arrive.
- Android tablets: **Back** closes the panel at the right before it leaves the map.
- **Small objects move** when you drag them; the drag used to grab a corner handle and shrink them. Inside a small selection the handles now give way.
- **Clicking a room's first point again always closes it**, also where that point had snapped away from the click; the same goes for floors and paths.
- A terrain sheet moved down under all objects is still shown as the one being painted (it said *The ground*).
- Switching to another tool **finishes the wall, path or floor being drawn** (one undo step) instead of dropping it.
- Recolourable textures without a colour look the same on the map as in the export: floors, walls, paths and terrain showed them grey, but were exported red.
- With **Lights** on, a dark level without any lights is shown dark, too.
- Android: **Choose packs…** and **Choose mods…** no longer close the app on a device without a file picker; they say so and name the other way.
- A new collection named like a map (`….slothmap`) no longer **overwrites that map**. File names get the right ending, and a name that turns out to be taken asks before replacing.
- **Esc in a text field** leaves the field and keeps what was typed; it used to throw a note's text away and left the shortcuts dead. In the library's search, too, the tools' keys work again after Esc.
- **Delete stamp…** asks first.
- Settings are stored while you work, not only when MapSloth is closed, so a crash no longer loses them.
- Android: the start screen says which **map is still open** and whether it has unsaved changes, with **Back to the map**; tapping its card shows it again as you left it instead of offering to drop the changes.
- Android 11 and older: the map no longer hides the app bar and the tools around it.
- Android: the map keeps being drawn when the window changes between the phone's and the tablet's layout (foldables, split screen); it used to freeze.
- Android: the open legend no longer covers the selection's buttons on a phone; where it has no room, it scrolls.
- Android: **fingers draw again after a pen was used**. They move the map only while the pen is in use; **View › Only the pen draws** keeps fingers from drawing altogether.
- Android: the *New map* dialog uses the whole screen on phones; there it kept laying itself out without end.
- Android: the library keeps its tab, **For this tool** and **Recent** between runs, **New map** suggests the open map's size (40 × 30 at first), and the Brush radius slider no longer names keys.
- Android: a new search in the library shows its results from the top, and importing waits until a running import is done.
- Android: the map's title, the status line and other texts and icons were black on the dark background; they are light now.
- Android: saving a new map asks for its name and suggests one no other map has. Every new map used to be saved as “Untitled map” without asking, replacing the one before. A map already there is only replaced by pressing **Replace**, and **Save as…** saves a copy under another name.
- Changing the role of the layer new objects go on (e.g. making the Objects layer a GM layer) before ever picking a layer no longer leaves the map without one: it stays the layer new objects go on.
- Android: on small screens such as a phone held sideways, the card with the tool's hint no longer covers the map, and its snapping switch and **Fit** can be reached. The hint is behind a **?** there.
- Android: going through a network share has the whole screen on a phone (a large window on a tablet); there was room for a single row before, so packs below it went unseen. Files that are no Dungeondraft packs show too, greyed out.
- Android: **Versions** has the whole screen on a phone, where only one version fit before, and says why a tab is empty: a pull request's build goes once the feature is part of **Develop**.
- Android: the library has the whole screen on a phone and shows its assets; search, filters and colours took all of it before. The ways to import are behind **Import** there.
- Android: on a phone, a tool's settings, the inspector and the levels lie over the map, one at a time, and a touch of the map folds the settings away; beside the map they left almost nothing of it.
- Android: lower bars on a phone: the tools without their names, **View**, **Save** and **Export…** under **⋮**, and the status on the map for a few seconds instead of a line of its own.
- Android: exporting, map settings, sending to Foundry, VTT connections, lists to pick from and printing have the whole screen on a phone; the print settings fold away from the preview.
- The library shows how far an import is, with a bar, and on Android what came in; before, only the status line told, which the library covers there. Progress moves for packs on a slow network share too, and the app no longer stands still while it looks at the packs first.
- Android: importing a folder from a network share no longer fails with "can't be reached" for all its packs: the app looked at the packs on the main thread, where Android refuses the network, and gave up on the whole folder when the server missed a single answer. Packs whose authors ask other software not to read them are now asked about for shares too.
- Android phones: a pen (or mouse) hovering over a tool's icon shows the tool's name.
- A button that is only an icon (undo, fit, a layer's eye and lock, …) shows its name while the pointer or a pen hovers over it, on the desktop and on Android.

## [0.2.0] - 2026-12-12
The workbench release: a new desktop layout with docks, a menu bar, a command palette, themes and a checklist before exporting, and maps sent straight into a running Foundry VTT world, with doors, lights, walls and tiles that Foundry plays.

### Changed
- The MCP server refuses parameters a tool doesn't know (e.g. `x`/`y` where it takes `position`) instead of ignoring them and reporting a change that didn't happen.
- Every wall type and door kind has a colour of its own on the map (windows no longer look like invisible walls, secret doors like ethereal walls, gates like portcullises), and walls and doors have a dark edge, so they stay visible on light floors. The map's other marks keep their colours whatever the theme.
- The Terrain brush's Edge and Strength sliders sit side by side, so the panel is shorter.
- The Terrain tool's panel is reworked: Paint | Erase on top, then the brush, then the textures as named tiles with the background in a row of its own; where it paints (ground or a sheet) stays at the bottom. A library click adds a texture instead of replacing the chosen one (drop on a texture to replace it). Removing a level's terrain moved to **Map › Remove this level's terrain…**.
- A calmer, consistent look, the first step of the new workbench layout: the suite's typefaces (Inter, Space Grotesk, JetBrains Mono) come with the app, one dark palette where colour means something (green: active, amber: selected, blue: drafts and hints, red: errors), and new buttons, menus, sliders, fields, checkboxes and thin scrollbars.
- The package's third-party licences now also list the bundled fonts.
- A menu bar replaces the two toolbar rows: File, Edit (new: undo, redo, cut, copy, paste, delete, select all), View and Map (grid, darkness, export resolution); Export is a button on its right.
- Levels and layers are a tree in the right dock: levels top first with their floor height, the current level's layers under it with an eye to show or hide them and how many objects and floors they hold; click to switch levels or pick the layer for new objects, **+** adds levels and layers, their settings are below the tree.
- Map size moved to **Map › Map size…**.
- A selected object's position, turn and scale can be typed or dragged in the inspector (Select tool).
- Library filters: **For this tool** (the kind of asset the active tool uses) and **Recent** (assets picked lately, kept across starts).
- The asset library has its own dock under the map: as many assets per row as fit, a size slider for the thumbnails, a thin scrollbar; search, Browse, import and the colour palette on its left. It folds to its header and keeps its height.
- In narrow windows the map keeps its room: the right dock gets narrower or shows only its strip, and opening it folds the tools dock first.
- What is selected is changed in the new inspector at the top of the right dock (its *Selected …* section), in the tool that made it as well as in the Select tool; the left dock keeps the settings for new things.
- The tools and the current tool's settings share the left dock: the tools in labelled groups, their settings below. The map's levels and layers are in the right dock, the assets in the library under the map. Both docks fold away (the left one into a column of the tools) and can be made wider or narrower; they keep their layout for the next start.
- Snapping, darkness, light preview, editor marks, Wall check and the MCP server switch are in the status bar: a click switches them.
- Prefabs are called stamps everywhere in the app, after the tool that places them.
- The docks' headers lost their ⋮ button: it did nothing, and panels stay in their docks.

### Added
- **Objects as Foundry tiles:** a layer's **Send as tiles (Foundry)** sends its objects to Foundry as tiles of their own (move or hide them in play) instead of baking them into the image. GM layers do this by default, as **hidden** tiles you reveal during the session (their objects used to be baked in, where players saw them). Re-sends keep what you did with a tile in Foundry until its object changes. The layer tree marks tile layers, hidden tiles are dimmed on the map, and the export summary says where tile layers go; MCP `add_layer`/`edit_layer` take `tiles`.
- One-way and proximity walls: a selected wall can **block from one side** (an arrow on the map shows which; **Block from the other side** flips it) and let sight and light **pass up close** (windows, arrow slits) or **from afar**, with a distance; the light and vision previews follow it, Foundry exports take it along. MCP's `edit_wall` takes `one_way` and `proximity`.
- Light animations: the Light tool's **Animation** (torch, flickering light, pulse, swirling fog, fairy light, revolving light, … 23 in all) with **Speed** and **Intensity**, for new lights and the selected one; the light preview shows them moving (MapSloth's own approximation), Foundry exports take them along. MCP's `add_light`/`edit_light` take `animation`.
- Door sounds: the Door tool's **Sound** sets the sound a door makes opening and closing in Foundry (wood, stone, metal, jail, magic, futuristic, …), for new doors and the selected one, and **▶ Play the sound** plays it as Foundry does (fetched through your VTT connection); Foundry exports take it along. MCP's `add_door`/`edit_door` take `sound`.
- **Send to Foundry**: the export dialog can send the map straight into a running Foundry v14 world through the Foundry REST API module and its relay (no files to copy, no *Import Data*); sending again updates the scene and keeps tokens, notes and walls drawn in Foundry. Also from **File › Send to Foundry VTT…** and the command palette; **Forget** removes the kept API key. The dialog's **Scene name** names the scene in Foundry (it renames the map), **Where** shows the world's scene folders with their scenes: a folder takes the scene, a picked scene is updated with the map (also one imported by hand), and **New folder…** creates folders, also nested. **VTT connections** (File menu) holds the relays with their API keys, by name, and checks them (**Check connection**); the export dialog only picks one. API keys are kept in the system's password store (KWallet, GNOME Keyring, Windows Credential Manager), in an owner-only file only where none runs; removing a connection removes its key. **File › Update in Foundry VTT** (Ctrl+Shift+U) sends the map again to the scene it went to, without the dialog. Re-sending keeps the scene's folder, permissions and other settings from Foundry. Images go into the world (`worlds/<world>/scenes/<scene>/`) as lossless WebP (or opaque levels as JPEG with **Smaller images**); only changed ones are uploaded again, and they show without reloading Foundry. Sent scenes get a thumbnail, and the dialog's **Show** options put them in the scene navigation, activate them for the players or start them at the map's current view. MCP's `send_map` sends to the world you last sent to, and nowhere else.
- The command palette (Ctrl+K) selects objects in ways without a button: **Select objects on this layer**, **Select the same asset** (e.g. every copy of a barrel), **Invert the selection**, **Select nothing**.
- The map shows the current level and the layer new objects go on at its top left (a click opens the levels and layers); the status bar draws the keys its hints name (Enter, Esc, Shift, …) as key caps; a hint too long for the bar ends in “…”, and hovering it shows all of it.
- **High Contrast** theme (View › Theme): black and white with bright accents, every text and accent at 7:1 or more.
- A legend on the map says what the colours of walls and doors mean (only what the current level has); it folds to a button, **View › Legend** switches it off.
- Paths can be drawn freehand: drag with the Path tool and the stroke becomes a path (a few points, editable like any path).
- The Door tool previews how a door opens in Foundry: **Preview opening** in *Selected door* (also when you pick another way of opening) plays it on the map. Swinging and sliding doors can be turned round: **Hinge at the other end**, **Swing to the other side**, **Slide to the other end**, taken along to Foundry.
- The Break tool breaks walls, doors and windows: a click on a door breaks it as if kicked in, a click on a window smashes it in; either stays open for good (a broken window still keeps tokens out), a click or drag on a wall breaks a breach into it: the wall crumbles there, rubble lies in the opening; exports leave a gap. The Door tool repairs them. MCP's `edit_door` takes `broken`.
- Path ends connect: with the Path tool, click or drag from a path's end to make it longer, end on another path's end to join them (same texture and width: one path), or end where you started to close a loop.
- Directional lights: a light's **Beam** (360° = all around) and its **Direction** (also Shift/Alt + mouse wheel) in the Light tool, shown in the light preview and kept in the Foundry export; Universal VTT exports them all around (the export summary says so). MCP's `add_light`/`edit_light` take `angle` and `rotation`.
- Doors and portals can have an image: the Door tool's image (a library click, category *portals*) is drawn in the wall's gap; in Foundry such doors are animated doors that swing, slide, rise, sink or swivel open (single or double), elsewhere the image is drawn in closed. A portal's entrance and target take an image each (stairs, ladders, trapdoors). Dungeondraft maps' door images become the doors' images.
- The Terrain brush shows what it does: the chosen texture at its ring, or a dashed ring with a minus while it erases (Shift too).
- The Terrain tool can erase only some textures: **What to erase › Chosen**; the other textures fill in, else the background shows.
- **View › Density**: Comfortable or Compact (smaller gaps, rows and controls; text and icons unchanged).
- Themes (**View › Theme**): Moss Dark, Parchment Light, Islands Dark (the docks as rounded cards) and Follow the system; switched right away and kept for the next start. Your own themes are JSON files in `~/.config/mapsloth/themes`.
- A command palette (**Ctrl+K**, or *Find a tool, command or asset* in the menu bar): tools, menu commands, view switches, grid, darkness, levels, stamps and assets by name.
- **Export…** shows a summary first: format and resolution, the images it writes, the walls, doors, lights and stairs that reach the VTT (and what the format leaves out), missing assets and the checklist's findings.
- **Ready for the VTT?** in the menu bar: a checklist of what an export needs on every level (overlapping walls with Fix, narrow doors and portals leading nowhere with Show, stairs, lights against the darkness, missing assets), with the number of things that need a look.
- Adding slots by drag is easier to see: Terrain's **New slot** and the end of Scatter's list are **+** entries to drop an asset on (Scatter's *Add picked asset* button became that entry), and while an asset is dragged from the library, the lists that take it are outlined.
- A **Colour** row in the inspector: the selected objects' colour, a click recolours only them (the library's palette stays the colour for new objects).
- A **Stamps** tab in the library: your saved stamps as pictures; a click picks one in the Stamp tool, ready to place.
- The picked stamp's name can be edited right in the Stamp tool's panel (applies on Enter or when you leave the field).
- Cells can be added or removed at any side of the map (**Map › Map size…**); at the left and top everything moves along. Removing cells asks first if something would end up outside, and deletes nothing.

### Fixed
- In smaller windows (e.g. 1280 px wide), the map dock on the right no longer gets cut off at the window's edge: its rows fit a narrow dock (the layer's role and opacity on rows of their own, **Remove layer** next to ▲ ▼, **Move selection here** below), and where the library under the map needs the room, the dock folds to its strip.
- A door sound, light animation or wall setting from the file that MapSloth doesn't know shows in the menu as "… (from the file)". Picking another one, or none, replaces it for good: it no longer comes back on saving.
- A map with several levels opens on the level it was saved on; older files open on the ground floor instead of the lowest level (e.g. the cellar).
- With **Levels and layers** folded, the window couldn't grow taller than about 560 px: a maximized window drew only its top part and left the rest empty.
- In the export dialog, **Ready for the VTT?** (shown when something needs a look) opens the checklist: it did nothing.
- Foundry export: levels are ordered by their height in Foundry's level list, also when a level's *Floor at* was changed after it was added (the ground could appear above the roofs).
- Wall art no longer disappears from a whole side of a wall after a sharp corner (e.g. in a narrow triangle); paths with sharp corners were affected too.
- An asset dropped on a tool's slot is taken again after the panel changed (e.g. after the Door tool's **No image**, a dropped image did nothing; only *Use picked asset* worked).
- MCP close-up screenshots (`screenshot` with an `area`) of large maps keep their detail: only the area is baked, instead of the whole map at a lower resolution.
- Double doors with an image are drawn as Foundry draws them: the image in each half of the door, the right one mirrored (it was one image across the door), in the editor and in exports that draw doors in.
- Paths no longer fold their texture over itself in tight bends (darker, crumpled slivers), and curves are smooth instead of turning in visible corners.
- The Map menu's grid, darkness and export resolution entries work again (picking one did nothing).
- With the vision preview on, walls being drawn no longer get a blue block over the area seen from the cursor.
- Placed objects are no longer selected (Place tool and assets dropped onto the map), so picking a colour for the next object doesn't recolour the one just placed.
- Stamped copies are no longer selected, like placed objects: picking a colour afterwards doesn't recolour them.
- The Place tool's preview shows colorable assets in the picked palette colour (and tinted textures tinted), as they will be placed; it showed their red mask.
- Colorable textures placed as objects (e.g. Dungeondraft's *Colorable* patterns with a red base) take the picked colour in the editor and in exports, like floors do; the colour was mixed with their red.
- Textures from *colorable* folders (tinted, e.g. patterns) can be recoloured after placing them; picking a colour changed only colorable assets.

## [0.1.2] - 2026-12-02

### Fixed
- On Linux with Wayland (seen with NVIDIA drivers), MapSloth no longer freezes after the screen was locked and the display turned off.

## [0.1.1] - 2026-12-01
The first published version: 0.1.0 was tagged, but its Linux package failed to build, so it has no downloads. Everything it brings is listed under [0.1.0](https://github.com/codeStev/mapSloth/blob/main/CHANGELOG.md#010---2026-12-01) in the changelog.

### Fixed
- The Linux AppImage builds again (the release build lacked the tool that checks the desktop file).
- MapSloth appears once in application menus, under Graphics (it was also listed under Games).

## [0.1.0] - 2026-12-01
The first release: a native battlemap editor for Linux and Windows that stays fast with huge asset packs and exports to Foundry VTT and Universal VTT.

### Added
- **Asset library**
  - Dungeondraft packs (`.dungeondraft_pack`) and folders of images are indexed where they are; nothing is copied.
  - Search ranked by relevance, and browsing by category, pack, tag set and tag.
  - Pack authors' wishes about other tools reading their packs are shown before importing.
  - Assets missing from the library show as placeholders and come back once their pack is imported.
- **Maps**
  - The `.slothmap` format: assets are referenced, never bundled.
  - Levels with their own art; walls, doors, lights, notes and portals belong to the level they were drawn on.
  - Free layers with roles (Floor, Objects, Overhead, GM), opacity and visibility.
  - Square and hex grids, map resizing, undo and redo for every change, copy and paste between maps.
  - Autosave every 30 seconds, with recovery after a crash.
- **Tools**
  - Objects: Select, Place, Scatter, Stamp (prefabs) and Break.
  - Ground: Fill, Terrain (texture or colour slots, paint sheets on layers), Liquid (water, lava, swamp, acid) and Path.
  - Structure: Wall (textured walls, Wall check for overlaps and narrow doors), Door and Portal (stairs between levels, links to other maps).
  - Light and Note.
- **View**
  - Light and vision previews, the levels below the current one, and editor marks that can be hidden to see the map as it will look.
- **Dungeondraft maps**
  - `.dungeondraft_map` files open with their levels, layers, objects, floors, walls, doors, roofs, terrain, water and lights.
- **Export**
  - Foundry VTT v14 scenes with Scene Levels, foregrounds, surfaces and stairs.
  - Universal VTT (`.dd2vtt`, also for Roll20) and PNG, one file per level.
  - 50 to 256 px per cell; exports ask once before replacing any file they write.
- **AI assistants**
  - An MCP server (opt-in, local only) that lets assistants such as Claude read and edit the whole map, with guided prompts for whole tasks.
  - `--mcp-stdio` bridges clients that only start programs.
  - Never drops unsaved work or replaces files without an explicit option; values beyond the editor's limits are refused.
- **Packages**
  - Linux AppImage and Windows zip, with the licenses of all dependencies.
- **License**
  - The app is GPL-3.0-or-later; the map format (`sloth-format`, the format spec) and the plugin API are MIT.

### Known limitations
- Dungeondraft maps open without their caves, texts and paths, and without Dungeondraft's built-in assets; MapSloth doesn't write `.dungeondraft_map` files.
- The Windows build is built and tested in CI but hasn't been tried on real Windows machines yet.
- There is no About screen yet.

[Unreleased]: https://github.com/codeStev/mapSloth/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/codeStev/mapSloth/compare/v0.1.2...v0.2.0
[0.1.2]: https://github.com/codeStev/mapSloth/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/codeStev/mapSloth/releases/tag/v0.1.1
[0.1.0]: https://github.com/codeStev/mapSloth/tree/v0.1.0
