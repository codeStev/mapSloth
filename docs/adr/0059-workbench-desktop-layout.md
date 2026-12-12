# 0059. The workbench desktop layout

- Status: Accepted (decided by the project owner on 2026-12-02)
- Date: 2026-12-02
- Amends: [0055](0055-tool-interaction-conventions.md) (where a tool's "Selected …" section is shown)

## Context
The v0.1 window looks cluttered and isn't well organised (the project owner's words): two toolbar rows mix tools, menus and rarely changed map settings (grid, darkness, export resolution, MCP); a tool panel on the left and a side panel on the right with map settings, levels, layers, assets and a colour palette; guidance in the status bar. Everything is on screen at once and nothing says where things belong. The inventory of what the UI must give access to is [ui-overhaul/feature-inventory.md](../ui-overhaul/feature-inventory.md).

How it is used: built room by room, switching tools often; mostly on a 27" WQHD screen (2560×1440), also on laptops; tablets later (the Android spike on the roadmap).

Four directions were drawn on a design canvas (claude.ai, private to the owner), all with the Sloth Suite tokens ([0060](0060-sloth-ui-component-library.md)):
- **A · Stages:** a workflow stepper (Structure → Ground → Furnish → Light → Check → Export) that shows only the current stage's tools. Fits working in passes; room-by-room work would switch stages all the time.
- **B · Canvas first:** the map fills the window; tools, settings and the library float over it; a command palette. Most map, but floating cards cover it and heavy tools need room.
- **C · Workbench:** fixed docks: tools and their settings left, inspector and levels/layers right, assets at the bottom, view settings in the status bar.
- **D · Calm canvas:** B with one side panel (tool, selection, library), in desktop, laptop and tablet sizes. The library hid behind a tab; on a tablet one layout stays a compromise.

## Decision
The desktop layout is the workbench, **C+** (C with what A, B and D showed):
- **Menu bar** instead of toolbar rows: File, Edit, View, Map, Help; the map's name with a mark for unsaved changes; a field that opens the **command palette** (Ctrl+K: tools, commands, checks, assets and prefabs by name); undo and redo; **Ready for the VTT?** with the number of open issues (a checklist per level: overlapping walls, narrow doors, unlinked stairs and portals, lights on a daylight map, missing assets; each with Fix or Show; then a summary of what an export writes); Export.
- **Left dock: tools and their settings.** The tools in labelled groups (view, structure, ground, objects, light and notes) with their keys; below them the current tool's settings for new things, always in this place. Folded, the dock is an icon rail, so every tool stays one click away.
- **Right dock: inspector, levels and layers.** The inspector shows what is selected and changes only that: the "Selected …" sections of [0055](0055-tool-interaction-conventions.md) move here from the tool panel (the `Panel` API stays; the UI renders a panel's selected sections in the inspector), plus numeric position, turn and scale for objects. Below it a tree of levels and their layers with object counts.
- **Bottom dock: the library, always visible.** Assets and prefabs; filters for what the current tool takes (and a line saying what a click does), recently used and packs; categories with counts; thumbnail size.
- **Status bar:** the current tool's hint, the cursor position in cells, grid, snapping, light preview, editor marks, darkness, zoom and AI access (MCP). Map settings that are not view settings (size, grid type, darkness) also live in the Map menu.
- **Docks are fixed but configurable:** each can be folded and resized; each panel can be moved to another of the three docks through the dock's menu (panels in one dock become tabs); the layout is saved in the settings and can be reset. No floating windows: they would cost the most and behave differently on Wayland, X11 and Windows.
- **Laptops** use the same layout with narrower docks; the right dock starts folded.
- **Tablets get a UI of their own** later, on the same tools and panels (the tools describe their input and panels as data, [0036](0036-tool-interface.md)), designed after the Android spike. This layout is for mouse and keyboard.

## Consequences
- The UI is rebuilt in steps that each leave the app usable: theme (tokens, scrollbars, fonts), frame (menu bar, status bar), docks, inspector and library, the readiness checklist, the command palette, moving panels between docks. A spike on a feature branch first checks what Slint needs for docks with dividers, custom scrollbars and fonts ([0016](0016-spikes-stay-on-feature-branches.md)).
- The components come from `sloth-ui` ([0060](0060-sloth-ui-component-library.md)); MapSloth-specific compositions stay in `mapsloth-ui-slint`.
- The user guide's window and tool sections are rewritten with each step; screenshots compared with the design canvas.
- Shortcuts stay as they are; Ctrl+K is new.
- Directions A, B and D stay on the canvas as alternatives; parts of them (stages as a grouping, floating context bars) can come back as options.
