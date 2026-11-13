# Usability review (2026-11-13)

Scope: the editor's tools and panels, with the question *are the tools
intuitive, and do similar things behave the same way?* Checked in the code
of every tool (`mapsloth-tools`), the UI's input routing (`mapsloth-ui-slint`)
and the user guide, then in the running app (release build, a copy of
*example-two-storey-house* with the real asset library, 1600 × 1000 headless
session). All findings are fixed; see *Status* at the end.

Severity: **P1** loses work or blocks a task · **P2** an inconsistency
users trip over · **P3** polish.

## Summary

What already works well and should stay the rule:

- **Ctrl toggles snapping** in every tool that snaps, the same way.
- **Every action is one undo step**, including brush strokes and scaling all lights.
- **Esc cancels what is in progress** (drag, stroke, draft) in every tool.
- **The status bar explains each tool**, and the explanations are good.
- **The three brush tools share** the radius slider, `[` / `]` and the brush circle.
- **Door and Wall panels say what they edit:** "New doors" or "Selected door".

What doesn't, in short: tools disagree on what a **click on an existing
element** does, on whether their panel edits **new or selected** elements,
on what **Shift** means, on what **clicking an asset** does, and on how a
**drawn line is corrected**. Two of these combine into real work loss
(U2, U3). And the window doesn't fit a 1080p screen (U1).

## P1 – loses work or blocks a task

| # | Finding | Evidence |
|---|---|---|
| U1 | **The window can't be smaller than 1570 × 1114 px.** The window manager gets that as the minimum size, from the layout's minimum widths and heights: the toolbar row with 15 tool buttons, and the side panel's stacked sections. On a 1920 × 1080 screen the bottom of the window, with the **status bar where every tool explains itself**, lies below the screen edge; on 1366 × 768 laptops (common for TTRPG use) the window can't be shown properly at all. | `xprop WM_NORMAL_HINTS`: *program specified minimum size: 1570 by 1114*. Screenshots at 1600 × 1000 never show the status bar. |
| U2 | **Backspace while drawing deletes the previous element.** Wall, Fill and Path select what they just made, and don't handle Delete themselves, so Delete/Backspace goes to *delete selection*. Draw a wall, start the next one, press Backspace to take a misplaced point back: the **previous wall** disappears and the draft continues. (Undo brings it back, but nobody expects it.) Only the Break tool uses Delete for "take the last point back". | Reproduced in the app: the first wall vanished, the panel switched from "Selected wall" back to "New walls". Code: `wall.rs` `finish` → `set_wall(Some(id))`; `key` handles only Enter/Escape; `edit.rs` `on_delete_selection`. Fill (`set_fill`) and Path (`set_path`) follow the same pattern. |
| U3 | **"New walls" settings silently change the last wall.** After a wall is finished it stays selected, and the Wall panel switches to *Selected wall blocks / Selected wall's texture / thickness*. A user who then picks "Terrain" or another texture **for the next wall** changes the **wall just drawn**, and the next wall is drawn with the old settings. Inside the Wall tool there is no way back to "new walls" except deleting; Esc (without a draft) leaves the tool. | Screenshot after finishing a wall: caption "Selected wall blocks". Code: `wall.rs` panel picks `selected` whenever `selection.wall()` is set. |
| U4 | **Right-click in the Break tool does nothing**, although the user guide promises "Right-click … takes the last point back". The UI turns every right or middle press into panning and sends tools only left-button events. | `hosted.rs::pointer` builds every `PointerEvent` with `button: Button::Left`; `input.rs::press` routes Right/Middle to `Gesture::Pan`. The `Button::Right` branch in `breaking.rs` is unreachable. |

## P2 – similar things behave differently

### P2.1 Clicking an existing element

| Tool | Click on an element of its kind |
|---|---|
| Light, Note | selects it (drag moves it) |
| Door | selects it **and opens/closes it**: an undo step and a changed map just to select a door to change its kind |
| Wall, Fill, Path | starts a new drawing there (selecting is the Select tool's job) |
| Portal | starts a new entrance |

**U5:** in the Door tool, selecting and toggling are one click. Light and
Note select on click; Door should too, with toggling on `O` (as now) or a
double-click.

### P2.2 Does the tool panel edit new or selected elements?

| Tool | Settings for new ones | Edits the selected one |
|---|---|---|
| Wall | blocks, texture, thickness | the same, **instead** of the new settings (U3) |
| Door | kind | kind (labelled "Selected door") |
| Light | – (new lights are always a torch) | bright/dim radius; colour only via the palette, on/off only via `O` |
| Note | – | all fields |
| Fill | texture, layer | **nothing**: a laid floor's texture, layer or tint can't be changed in the UI (only by MCP) |
| Path | texture, width | **nothing**: a path's width can't be changed after drawing |
| Portal | – | in the **side panel on the right**, not in the tool panel |

**U6:** one rule would make this predictable: the panel shows **"New …"
settings at the top**, and **a "Selected …" section below** when one is
selected (in the tool and in the Select tool), with every property that
exists. Making something doesn't switch the panel into editing it (this
also solves U3). Fill and Path get a selected section; Light gets defaults
for new lights, colour and on/off; Portal's properties move to the tool
panel.

### P2.3 What Shift (and Alt) mean

| Context | Shift | Alt |
|---|---|---|
| Select: click / box | add to the selection | – |
| Select: corner handles / rotate handle | keep proportions / 15° steps | – |
| Arrow keys / PageUp-Down | finer nudge / to front or back | – |
| Terrain brush | paint **slot 1** (the base) | – |
| Liquid brush | **the other mode** (erase ↔ paint) | – |
| Scatter brush | nothing | – |
| Stamp: wheel | turn by 90° | turn freely |
| Place | – (can't turn before placing) | – |

**U7:** the two painting brushes disagree: Shift erases in Liquid but paints
the base in Terrain (whose erase is a menu mode). Painting the base slot is
how Terrain "erases" a texture, so **Shift = erase/undo-the-paint** in every
brush would be the one rule (Terrain: erase to transparent, or to the base;
Scatter: remove scattered copies under the brush).

**U8:** Stamp turns its preview with Shift/Alt + wheel; Place can't turn
anything before placing, and doesn't select what it placed, so the object
must be selected first (Select tool, click) before `R` turns it. Stamp
selects what it stamped, Break selects the pieces; **Place should select the
placed object and take the same wheel turns.**

### P2.4 What clicking an asset in the browser does

| Tool | Clicking an asset |
|---|---|
| Fill, Wall, Path | puts it into the tool's texture slot at once |
| Terrain | keeps it as "picked": "drop it on a slot or press *Use picked asset for the slot*" |
| Scatter | keeps it as "picked": scattered if the list is empty, else *Add picked asset* |
| all others | switches to the Place tool |

**U9:** Terrain and Scatter need a second step that Fill, Wall and Path
don't. With a slot (or list entry) chosen, a click on an asset should put it
there, as in the other three; *Use picked asset* then only matters for an
asset picked before switching tools.

### P2.5 Drawing and correcting points

| Tool | Finish | Close a shape | Take the last point back |
|---|---|---|---|
| Wall | click the last point again, Enter | click the first point | – (Backspace deletes the previous wall, U2) |
| Path | click the last point again, Enter | – | – |
| Fill | Enter | click the first point (or drag a rectangle) | – |
| Break (crack line) | Enter or *Break* | – | Delete (right-click documented, U4) |
| Portal | drag two rectangles; Enter leaves it unlinked | – | – |

**U10:** one rule for every point-drawing tool: **Enter or double-click
finishes, clicking the first point closes, Backspace/Delete takes the last
point back, Esc throws the draft away**. Fill also finishing on a click on
the last point would match Wall and Path.

### P2.6 Text fields

| Field | Applies |
|---|---|
| Note fields, prefab name | while typing |
| Light radii | only on Enter ("Enter applies"): typed and clicked away = lost |
| Side panel: level name, layer name, floor height | on Enter |

**U11:** apply **on Enter and when the field loses focus** everywhere; no
"Enter applies" footnotes needed.

### P2.7 Numbers and units

Light radii are text fields in the grid's unit (ft); wall thickness is a
slider in cells with the unit in brackets; the brush radius is a slider in
cells; the path width is a menu of fixed widths; map size is two spin boxes
in cells; level heights are text fields in ft. **U12:** one control per
kind of value (a slider plus an editable number for sizes) and one unit per
kind (lengths in the grid's unit, with cells in brackets, as the wall
thickness already does).

### P2.8 Where "the layer for new things" is chosen

New objects go on the layer clicked in the side panel's **Layers** list; new
floors go on the layer chosen in the **Fill tool's Layer menu**. **U13:** one
place: the Layers list, with the Fill tool following the target layer when
it's a floor-holding layer (or the Fill menu showing and setting the same
target).

### P2.9 The palette

Picking a palette colour does different things by context: it **recolours
the selected objects or light at once** and becomes the colour of new
objects; in Terrain and Scatter it colours the chosen slot or list entry
instead. **U14:** someone choosing a colour for the next object recolours
whatever is still selected. A visible hint next to the palette ("recolours
2 selected objects") or keeping "colour for new objects" and "recolour
selection" apart would make it predictable.

## P3 – polish

| # | Finding |
|---|---|
| U15 | **Toolbar:** 15 tool buttons in one row, without groups. Shortcuts run 1–9, 0, then letters (L, P, T, K, B): Scatter is `0`, Liquid `L`, although both are brushes like Terrain `9`. Grouping (*select/view*, *objects*: Place, Scatter, Stamp, Break; *ground*: Fill, Terrain, Liquid, Path; *structure*: Wall, Door, Portal; *annotations*: Light, Note) with small separators would make the row readable and shrink the window's minimum width (U1) if the groups can wrap or fold into menus. |
| U16 | **Esc twice leaves the tool.** In a drawing tool, Esc throws the draft away and a second Esc switches to Select. Fine as a rule, but the status bar says so only in the Stamp tool ("Esc again leaves the Stamp tool"). |
| U17 | **The tool panel covers the map's left edge** (deliberately, so the map doesn't jump). In the test the first wall points landed on the panel instead of the map. Folding it or panning helps; a slightly see-through panel edge or a fit-view that leaves room for the panel would make it obvious. |
| U18 | **Hidden gestures:** "click a selected object again selects the one under it", PageUp/PageDown ordering and `O` for doors and lights are only in the guide. A short line in the Select tool's status hint, or a context menu, would surface them. |
| U19 | Place has no panel at all; with U8 it would get one (turn, scale, colour for the next object, target layer). |

## Suggested order

1. **U1** (window size): blocks smaller screens and hides the status bar.
2. **U2, U3, U10** together: one rule for drawing tools and new-vs-selected; removes the work-loss cases.
3. **U4** (right-click in Break): either route right-clicks without a drag to the tool, or drop the promise from the guide and the code.
4. **U5–U9, U11** as one "tool conventions" pass, best written down first as a short section in the user guide or an ADR on interaction rules, so new tools follow it.
5. P3 items as they come up.

## Not covered

No sessions with other users; keyboard-only use and accessibility; the
Windows build; the asset browser's search and filters beyond a glance; the
MCP and export workflows.

## Status (2026-11-13)

All 19 findings are fixed on `feature/ux-review`; the rules behind them are
[ADR-0055](docs/adr/0055-tool-interaction-conventions.md) (accepted) and the
user guide's new section *How every tool works*.

| # | Fix |
|---|---|
| U1 | File and View drop-down menus (in the app's own look, at the start of row 2) hold the file actions and the rarer view toggles; the toolbar rows scroll sideways in a narrow window; the side panel's Map section scrolls. Minimum window size now 311 × 623 px; checked at 1366 × 768 (status bar visible, all 15 tools in row 1). The status line shows the start of long texts. |
| U2 | Wall, Fill and Path take Backspace/Delete while drawing: the last point goes back ("Took a point back – n left"); the previous element stays. |
| U3 | Panels show *New …* settings first and a *Selected …* section below; the new-wall settings never change the selected wall. In the Select tool only the *Selected …* section shows (`Panel::selected_from`). |
| U4 | Break's dead right-click branch is gone; Backspace takes points back, as everywhere; guide corrected. |
| U5 | A click on a door selects it; O or *Open it / Close it* toggles it. |
| U6 | Wall, Door, Light, Fill, Path and Portal follow the New/Selected rule. Fill: selected floor's texture and layer; Path: selected path's texture and width; Light: radii and colour for new lights, on/off button; Portal: trigger for new portals, the selected one's label, trigger and unlink in the tool panel (map links stay in the side panel's *Portal link*: they need the file dialog). |
| U7 | Shift does the other mode in every brush: Terrain erases (paints in erase mode), Liquid as before, Scatter removes copies of the listed assets (`scatter::unscatter`). |
| U8 | Place turns the next object with Shift/Alt + wheel (wall-mounted assets keep the wall's turn) and selects what it placed. |
| U9 | A clicked asset goes into the chosen Terrain slot (New slot: a new one) and onto the Scatter list. |
| U10 | Enter or the last point again finishes (Fill too now), the first point closes, Backspace takes a point back, Esc drops the draft; the same in Portal (Backspace drops the entrance). |
| U11 | Tool-panel fields and the side panel's name and height fields apply on Enter and when they lose the focus. |
| U12 | `Widget::Number`: slider plus a typed value in the grid's unit with cells below, for wall thickness, path width (was a fixed menu), light radii (were text fields) and the brush radius. |
| U13 | One rule, stated in the panel and the guide: new objects go on the Layers list's target layer, new floors on the first Floor layer unless the Fill tool's Layer menu picks another (the project owner chose this default over one shared target layer). |
| U14 | A line under the palette says what a colour pick does now (`Tool::color_target`, else the host's rule). |
| U15 | Tools in groups with dividers (view, objects, ground, structure, notes); shortcuts follow toolbar order: 1–9, 0, then W, D, T, L, N. |
| U16 | After Esc cancels something, the status says "Esc again leaves the … tool"; leaving says so too. |
| U17 | When the tool panel opens, the view moves just enough to keep the map's left edge visible (if the whole width fits). |
| U18 | The Select tool's hint names O for doors and lights; the guide's *How every tool works* lists the gestures. |
| U19 | Place has a panel: the next object, its turn, the target layer, the colour. |

Changed on purpose, worth knowing: the tool shortcuts; *Levels below*
and *Vision* moved into the View menu.

