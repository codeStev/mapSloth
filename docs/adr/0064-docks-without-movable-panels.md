# 0064. Docks without movable panels

- Status: Accepted (decided by the project owner on 2026-12-04)
- Date: 2026-12-04
- Amends: [0059](0059-workbench-desktop-layout.md) (docks are fixed but configurable)

## Context
[0059](0059-workbench-desktop-layout.md) lets each panel be moved to another of the three docks through the dock's menu, with panels in one dock becoming tabs, the layout saved in the settings and resettable. It was the last step of the workbench rebuild (UI7 on the roadmap).

Slint can't move an element to another parent at runtime. Movable panels would need each panel (tools and their settings, inspector, levels and layers, library) to read its state from a Slint global instead of the window, so that one component can be shown in any dock: about a hundred properties and callbacks moved out of `MainWindow`, their Rust wiring rewritten, plus dock menus, tabs, folded rails for every dock and a saved layout. One large change across every panel, with a real risk of breaking what works, for a layout the default already gets right.

## Decision
Panels stay in the docks [0059](0059-workbench-desktop-layout.md) puts them in: tools and their settings left, inspector and levels/layers right, the library at the bottom. Docks stay foldable and resizable; their sizes and folds are still saved. There is no dock menu for moving panels, no tabs between panels and no layout reset. The rest of 0059 stands.

## Consequences
- UI7 leaves the roadmap; the workbench rebuild is complete with UI6. If moving panels is missed in daily use, it comes back as a new decision, starting with the panel state in globals.
- Fewer layouts to test and document; the user guide describes one arrangement.
