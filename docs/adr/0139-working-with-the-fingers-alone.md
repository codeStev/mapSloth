# 0139. Working with the fingers alone

- Status: Proposed
- Date: 2026-12-26
- Refines: [0103](0103-pen-pressure-in-the-plugin-api.md) (palm rejection), [0109](0109-texts-worded-for-touch.md) (tools in a touch UI), [0090](0090-stamps-saved-in-select-and-variants-in-the-stamp-tool.md) (where stamps are saved)

## Context
On Android, once a pen had touched the map, fingers only moved the view until the map was closed. Nothing said so, and without the pen at hand nothing could be drawn any more. Some modes also needed the pen: its held button is the only Shift a tablet has, so a finger could neither add a tapped object to the selection nor take scattered objects away.

Stamps were saved in the Select tool only (ADR-0090). People select objects and then switch to the Stamp tool, where the selection was dropped without a word.

## Considered Options
Palm rejection:
1. **Fingers move the view only while the pen is in use, with a switch for people who want only the pen to draw.**
2. Fingers never draw once a pen was seen (as before): safe for a resting hand, but unusable without the pen.
3. Fingers always draw: a resting hand draws.

Modes that need Shift or the pen's button:
1. **The tool names what holding it does, and the touch UI shows a switch for it.**
2. A general "Shift" button on the map: says nothing about what it does in this tool.

Saving a stamp:
1. **Also in the Stamp tool, which keeps the selection.**
2. Only a hint there that points back to the Select tool: the selection still has to be made again.

## Decision
Option 1 for each.
- A pen counts as in use while it hovers or draws and for one second after. A finger that comes down then moves the map; later it draws.
- *View › Only the pen draws* (off by default, kept with the settings) makes a single finger always move the map.
- `Tool::touch_switch` names the other mode (`ToolInfo::touch_switch`): Select *Add to selection*, Scatter *Remove copies*. Tools with the mode in their panel (Terrain, Liquid) name none. While it is on, the pointer reports Shift; switching tools turns it off. The desktop has the key and shows no switch (a declared difference).
- The Stamp tool keeps selected objects and a selected light, and its panel starts with *Save as a stamp* while objects are selected. Saving there picks the new stamp, ready to be placed. Picking any stamp clears the selection, so that colours and Delete are about the stamp. The Select tool's inspector still saves stamps; both use the same form (`saving.rs`).

## Consequences
- Good: everything can be done without a pen, and what a finger does is visible and can be chosen.
- Bad: a hand laid down more than a second after the pen was last near can draw. Undo takes it back, and *Only the pen draws* prevents it.
- With *Add to selection* on, handles behave as with Shift held (proportions kept, turns in steps of 15°).
