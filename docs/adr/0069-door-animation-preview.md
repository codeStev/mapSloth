# 0069. Door animation preview and opening direction

- Status: Accepted
- Date: 2026-12-04

## Context and problem statement

A door with an image opens in Foundry VTT as chosen in the Door tool (swing, slide, rise, sink, swivel; single or double, ADR-0066), but the editor only drew it closed: how it opens could only be seen in Foundry. The editor also drew a double door as one image across the span, while Foundry draws the image in each half, the right one turned round and flipped.

Foundry's code (v14.368, `client/canvas/containers/elements/door-mesh.mjs`, `client/config.mjs` `CONFIG.Wall.animationTypes`, `common/documents/wall.mjs`) says how: a door's image is a sprite anchored at its hinge end (*swing*, *slide*) or its middle (*ascend*, *descend*, *swivel*: `midpoint`); a double door is two sprites, each half the span long with the whole image, the right one pivoting at the other end, rotated half round and flipped upside down, opening the other way. Opening animates, eased (`easeInOutCosine`), over `animation.duration` (750 ms by default, which the export keeps): *swing* and *swivel* turn a quarter clockwise (y down; the right leaf the other way), *slide* retracts towards the hinge end by the span (half of it for a double door's leaf), *ascend* grows by 0.1 of the sprite scale, darkens to `#222222` and fades to 75 %, *descend* shrinks by 0.05 and darkens to `#666666` (and goes below the tiles, which an image on the map can't show).

## Decision

- **The editor previews a door's opening:** *Selected door* in the Door tool has **Preview opening** (a door with an image, not a window: what Foundry animates, `bake::animated`); picking another way of opening or Single/Double plays it too. The door opens as in Foundry, stays open for 0.6 s and closes again; its state doesn't change (no edit, no undo step).
- **Geometry in the application layer:** `art::door_leaves(scene, door, assets, open)` gives a door's leaves `open` (0..=1, in time, eased like Foundry) of the way open as placed objects, following `DoorMesh`; the scale changes are judged at the export's default 100 px per cell and the assets' 256 px per cell. `art::placed` takes an optional `DoorPreview` (door, progress); `art::preview_progress` gives the progress over time.
- **Plumbing:** tools ask for a preview through `ToolContext::preview_door` (plugin API); the UI keeps when it started, gives the progress to the renderer in `ViewportFrame::door_preview` and redraws until it is over; the renderer uploads door and portal images again when the preview changes (not with the rest of the scene).
- **Double doors drawn as in Foundry:** closed, a double door is the image in each half of the span, the right one mirrored, in the editor and in bakes (exports that draw doors in).
- **Opening direction:** the spec's door field `swing` has `hinge` (`start`/`end`) and `side` (`left`/`right`), so far kept unread; the domain models them (`DoorAnimation::hinge`, `DoorAnimation::side`, defaults start/right), read from and written to `swing` (its other keys, such as `arc`, stay as they are; written when not the defaults or `swing` is there anyway). Foundry has only `animation.direction` (Default 1 / Reversed -1) and hinges a door at its wall's first end, so `art::foundry_opening` gives the door's ends from the hinge on and the direction (swing and swivel: 1 when the side is right as seen from the hinge end; slide: always 1, towards the hinge end; a double door ignores the hinge); the Foundry export writes the door wall's `c` that way round and `animation.direction`, and the preview uses the same. *Selected door* has buttons: *Hinge at the other end* and *Swing to the other side* (single swinging door), *Swing to the other side* (double), *Slide to the other end* (single sliding door); each plays the preview. New doors start with the defaults.
- Door images may be tinted (`Appearance::tint`, alpha too) for *rise* and *sink*.

## Consequences

- How a door opens can be checked and turned round while editing; a door hinged at its end is drawn turned half round (closed, too), as Foundry draws it; Foundry's other animation settings (strength, direction, flip, duration) are not modelled and stay at its defaults, so the preview matches an export.
- A double door now looks the same closed in the editor, in baked exports and in Foundry.
- Following a later Foundry change to its door animations means updating `art::door_leaves`.
