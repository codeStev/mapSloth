# 0065. The Terrain panel reworked

- Status: Accepted (decided by the project owner on 2026-12-04)
- Date: 2026-12-04
- Amends: [0055](0055-tool-interaction-conventions.md) (a clicked asset fills the tool's slot), [0036](0036-tool-interface.md) (panel widgets)

## Context
The Terrain tool's panel felt unintuitive (the project owner's list in `todo.txt`; the findings are on the design canvas): the rarely used *Paint on* came first with three sheet buttons that were mostly disabled; the brush settings were below the fold; "Slot 1 · base" didn't say what the base does; a library click silently replaced the chosen slot's texture; Paint/Erase was a drop-down; and erasing always took every texture away, so one texture could not be rubbed out. A new panel was drawn on the design canvas (row "Terrain painting, reworked") and agreed.

## Decision
- **Panel order:** Paint | Erase, the brush (radius, edge, strength), the textures, then *Painting on* (ground or a sheet) kept in view at the bottom; the sheet controls only show for a sheet. *Remove all terrain* moves to *Map › Remove this level's terrain…* with a confirmation.
- **Textures:** the base slot is shown as **Background · under everything** in a row of its own; the others as named tiles with an Add tile.
- **A library click adds a texture** to the Terrain tool (or picks it if it is there; an empty chosen texture takes it); dropping an asset on a texture replaces it. This amends 0055's "a clicked asset fills the tool's slot" for tools whose slots form a growing palette; tools with one slot (Wall, Fill, Path) keep the convention.
- **Erasing chosen textures:** *What to erase* is **All** (every texture chosen, as before) or **Chosen** (only the textures clicked). The erased share goes to the other textures under the brush, else to the background on the ground (if it isn't erased itself), else the spot gets transparent (`application::terrain::Brush::spare`). Taking one texture out of All makes it Chosen; choosing every one again is All.
- **Plugin API:** `Widget::Choice` (options side by side, optionally beside a section title), `Widget::Swatches` (a grid of named tiles, any number selected) and `Panel::footer` (controls kept at the panel's bottom), usable by every tool.

## Consequences
- Erasing one texture keeps the ground opaque where the background is left, so a level doesn't get holes by accident.
- The panel fits the left dock below the tools on a WQHD screen without scrolling the brush away; on smaller windows the textures scroll, the brush and *Painting on* stay reachable.
- Other brush tools (Liquid, Scatter) can take over Choice and Swatches later.
