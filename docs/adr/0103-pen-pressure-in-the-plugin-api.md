# 0103. Pen pressure in the plugin API

- Status: Accepted (by the project owner on 2026-12-19)
- Date: 2026-12-19

## Context
On a tablet, MapSloth is used with a pen ([0097](0097-android-tablets-with-a-native-compose-ui.md)). Android reports pressure, tilt and whether a touch is a pen, a finger or an eraser. Brushes (Terrain, paint sheets, liquids, freehand paths) could use pressure for strength or width. The plugin API's `PointerEvent` ([0036](0036-tool-interface.md)) has position, button and modifiers only. `mapsloth-plugin-api` is MIT and published to mod authors ([0057](0057-licensing.md)), so changes are additive.

## Decision
- **New fields in `PointerEvent`:**
  - `pressure: Option<f32>`, from 0 to 1;
  - `kind: PointerKind`, one of `Mouse`, `Touch`, `Pen` or `Eraser`.

  The desktop sends `None` and `Mouse` (or `Pen` where the platform reports it).
- **Brushes multiply** their strength by the pressure when there is one. Their slider stays the maximum.
- **Pen versus finger:** a pen's `Eraser` end erases in brush tools. On Android, the session routes finger touches to panning and zooming while a pen is in use (palm rejection), and tools get only the pen.

## Consequences
- Existing tools keep working (`None` = full strength). Brushes gain pressure on Android.
- `PointerEvent` gains fields, so plugin code that builds it in tests needs the new fields: a minor version bump of `mapsloth-plugin-api`.
