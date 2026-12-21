# 0109. Texts worded for touch

- Status: Proposed
- Date: 2026-12-21
- Refines: [0036](0036-tool-interface.md) (a tool's hint), [0055](0055-tool-interaction-conventions.md) (Enter, Backspace, Esc, Shift, Ctrl, the wheel), [0097](0097-android-tablets-with-a-native-compose-ui.md)

## Context
Tools and the session write the texts the user reads: a tool's hint, the status line while a tool works, panel hints and button labels. They were written for mouse and keyboard: "Click a wall", "press Enter to finish, Backspace takes a point back, Esc cancels", "Shift-drag erases", "Shift + wheel turns by 90°", "Pick an asset on the right", "Open it (O)", "Ctrl+Z takes it back". On the Android tablet there is no Enter, Esc, Ctrl or wheel. Done, Undo point and Cancel sit in the draft bar, the pen's button is Shift ([ADR-0103](0103-pen-pressure-in-the-plugin-api.md)), snapping is a switch, and the library is a sheet behind a button at the top. The texts told Android users to do things they can't.

## Considered Options
1. **The tool words both:** the plugin API tells a tool whether the UI is a touch UI (`ToolView::touch`, `ToolContext::touch`), `ToolView::says(mouse, touch)` picks between two texts, and `Tool::touch_hint` gives the hint for touch (by default the hint). The session words its own texts the same way (`Session::set_touch`).
2. Rewriting the texts on Android: a table of replacements in Kotlin. Brittle (any change to a text breaks it silently), and the texts are built with numbers and names.
3. Neutral texts for both ("select", "finish"). Loses the precise key hints desktop users rely on.

## Decision
Option 1.
- **The switch:** `Session::set_touch(true)` from the Android composition root; the desktop leaves it off. It reaches tools as `ToolView::touch` / `ToolContext::touch`, beside `finger` (a finger is the pointer *now*; `touch` is the UI).
- **Wording for touch:** "Tap" for click; Done, Undo point and Cancel (the draft bar) for Enter, Backspace and Esc; "the pen's button" for Shift; "the Library" for the library on the right; the Snap switch for Ctrl; the Turn slider and the panel's buttons for the wheel and single-key shortcuts (`[ ]`, O, R); Undo and Duplicate for Ctrl+Z and Ctrl+C/V. A touch text names nothing touch can't do.
- **Guard:** a test in `mapsloth-tools` fails when a built-in tool's touch hint names a mouse action or a key; texts said while working are tested per tool where they name keys.
- **Plugins:** a plugin tool that words only for the mouse still works; its texts just stay mouse-worded on Android. The plugin API stays additive (MIT, [0057](0057-licensing.md)).

## Consequences
- Every text in a tool that names a click, a key or the wheel gets its touch twin in the same change; reviewers look for `says(` or `cx.touch`.
- Key caps on Android (showing a hardware keyboard's shortcuts) are a separate matter, for when hardware keyboards are supported.
