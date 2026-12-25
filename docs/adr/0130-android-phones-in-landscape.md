# 0130. Android phones, held sideways

- Status: Proposed
- Date: 2026-12-25
- Extends: [0097](0097-android-tablets-with-a-native-compose-ui.md) (it ruled phones out)

## Context
0097 aims at tablets of 10" and up. The app runs on phones too, and the project owner uses it there. But a phone held sideways is only about 320 dp high (a tablet 800 dp), and the windows and panels have fixed sizes for tablets: the library showed no assets, lists had room for one row or none, and with two panels open 1 % of the screen was left for the map.

## Considered Options
1. **One UI that makes room on low screens:** the same screens, state and semantic ids, laid out differently below a height.
2. A phone UI of its own: a third UI to keep the same as the others ([0099](0099-ui-parity-through-the-session-contract.md)).
3. Upright phones too: the map with rail and panels needs width, so this means option 2.

## Decision
Option 1, in landscape only. Tablets stay the main target and look as before.
- **Low screen:** less than 480 dp high (Material's compact height), asked in one place (`lowScreen()`).
- **What needs room gets the whole screen:** the library, and dialogs with lists (`RoomyWindow`).
- **The map keeps the rest:** panels lie over the map instead of beside it, one at a time, and fold away; the bars are lower and hold only what is needed all the time.
- **The difference is layout only.** Nothing is left out on a phone, and the elements keep their semantic ids (some behind a menu).

## Consequences
- Layout changes have to be looked at in both sizes; tests run the screens at a phone's size too.
- Fingers are the usual input on a phone, a pen is rare.
- Small tablets held sideways (from 480 dp of height) get the tablet layout.
