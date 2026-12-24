# 0112. Themes shared by both UIs

- Status: Proposed
- Date: 2026-12-24
- Refines: [0063](0063-themes-and-density.md) (themes), [0060](0060-sloth-ui-component-library.md) (what `sloth-ui` offers and who uses it), for the Android app of [0097](0097-android-tablets-with-a-native-compose-ui.md)

## Context
The desktop's themes are token files in `sloth-ui`; the code that reads them, fills them up from their base and checks their contrast sat in `mapsloth-ui-slint`. The Android app had Moss Dark's colours typed into Kotlin. It should offer the same themes, from the same files, without a second reader that could drift.

`sloth-ui` compiles Slint components in its build script, which an Android build doesn't need.

## Considered Options
1. **The theme reader moves into `sloth-ui`**, its Slint components behind a feature.
2. A crate of its own for tokens and themes: a clean cut, but `tokens.json` would leave the library whose single source it is, and `sloth-ui` would read another crate's files.
3. Generate Kotlin colours from the theme files in Gradle: a second reader, and no themes of the user's own.
4. Android's Material You colours: not the suite's look, and unrelated to the roles of 0063.

## Decision
Option 1.
- **`sloth_ui::themes`** loads built-in and own themes, picks one, and checks contrast, with a colour type of its own and `serde_json` only. The Slint components are the feature `components` (on by default, off in the workspace's entry); `mapsloth-ui-slint` turns it on, `mapsloth-android` uses the crate without it. `deny.toml` allows these two.
- **On Android** the bridge hands Compose the chosen theme's colours (`ThemeColors`); `Theme.kt` maps the suite's roles to Material's (moss is primary, torch secondary, rune tertiary, ember error). *View* in the app bar lists the themes and "Follow the system"; the choice is the setting the desktop has. The space around the map takes the theme's ground, the map itself doesn't change.
- **Own themes** on Android are files in `Documents/MapSloth/Themes`, because the app's private folder can't be reached.
- **Not on Android:** density (controls keep the size a finger needs) and what a theme says about panel style, radii and typeface (Material's shapes and type stay).
- The canvas tokens stay constants in Kotlin, since no theme changes them; a test compares them and the built-in default with `tokens.json`.

## Consequences
- A theme added to `sloth-ui` shows up in both apps.
- `sloth-ui` has a runtime dependency (`serde_json`) and still none on MapSloth (`suite-ui.adl`).
- Islands Dark differs from Moss Dark only in its colours on Android.
