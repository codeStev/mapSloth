# 0055. Tool interaction conventions

- Status: Accepted (agreed with the project owner on 2026-11-13), amended by [0059](0059-workbench-desktop-layout.md) ("Selected …" sections shown in the inspector)
- Date: 2026-11-13
- Amends: [0036](0036-tool-interface.md) (adds to the `Tool` interface)

## Context
The usability review (`ux-review.md`, 2026-11-13) found that the tools agree on the basics (Ctrl toggles snapping, one undo step per action, Esc cancels) but disagree on almost everything else: what a click on an existing element does, whether the panel edits new or selected elements, what Shift means, what clicking an asset does, how a drawn line is corrected. Two of the differences lost work: Backspace while drawing deleted the previously drawn wall (the tool selected it and didn't handle the key), and the Wall panel turned into the selected wall's panel after drawing, so "new wall" settings changed the last wall. [0036](0036-tool-interface.md) gives tools the means (input, keys, a data-described panel) but no rules for using them, and a plugin tool author has nothing to follow either.

## Decision
Every tool follows these rules; new tools (built-in or plugin) too.

- **Click on an element of the tool's kind selects it.** Changing it (opening a door, switching a light) is a key (`O`) or a panel button, never a side effect of selecting.
- **Panels show settings for new elements first, then a "Selected …" section** for the selected element, with every property that element has. Making an element may select it, but never turns the settings for new elements into settings for it. The Select tool shows only the "Selected …" section of the tool that `inspects` the element.
- **Drawing points:** Enter, or clicking the last point again, finishes; clicking the first point closes a shape; Backspace/Delete (`ToolKey::Delete`) takes the last point back while there is a draft; Esc throws the draft away. Tools never see the right or middle button: those pan.
- **Esc** cancels what is in progress; with nothing in progress the host switches to the Select tool and says so ("Esc again leaves the … tool").
- **Shift in a brush** does the other thing for one drag: erase instead of paint, paint instead of erase; Scatter removes copies of its assets.
- **Shift / Alt + wheel** turn what a tool is about to put down (90° steps / freely).
- **Clicking an asset** in the browser puts it into the tool's slot (the texture for new elements, the chosen terrain slot, the Scatter list); tools without a slot leave it to the host, which switches to Place.
- **Layers for new elements:** new objects go on the target layer (the Layers list). New floors go on the first Floor layer unless the Fill tool's Layer menu picks another for this map: floors belong on the ground, and a user who never touches layers gets them there.
- **Text and number fields apply on Enter and when they lose the focus.** Lengths are shown in the grid's unit, with cells next to them.
- **Tool shortcuts follow the toolbar order** of the groups (view, objects, ground, structure, notes): digits first, then letters.

To make these possible, the plugin API gains:

- `Widget::Number`: a slider plus a field for typed values, in the tool's unit (cells for lengths) and shown multiplied by `scale` with a `unit` (feet). Dragging and typing both send `Slider` and `SliderDone`.
- `Panel::selected_from` (with `Panel::new`, `Panel::select`, `Panel::inspected`): where the "Selected …" section starts.
- `Tool::group`: the toolbar group; the host separates groups.
- `Tool::color_target`: what a palette pick does in the tool right now, shown under the palette.
- `TextDone` is also sent when a changed single-line field loses the focus.

## Consequences
- Similar things behave the same in every tool; the user guide has one section ("How every tool works") instead of per-tool exceptions.
- The two work-loss cases are gone: Backspace takes points back while drawing, and settings for new elements are never redirected to the last one.
- Fill, Path and Light gained a "Selected …" section, Light and Portal settings for new elements; Portal's label and trigger moved from the side panel into its tool panel (linking to other maps stays in the side panel, as it needs the file dialog).
- Tool shortcuts changed (e.g. Place 3, Wall W, Door D); users of older versions must relearn them. Settings of the Path tool's old width menu are still read.
- The Break tool's right-click (documented, never reachable) is gone; Backspace does the same as in every drawing tool.
- Objects and floors keep separate layer defaults (the target layer, the first Floor layer); the Fill tool's menu says so.
- Plugin tools written against 0036 keep compiling except where they build `Panel` with a struct literal; `Panel::new` replaces it.
