# UI workbench spike

Branch `feature/ui-spike`, never merged ([ADR-0016](../docs/adr/0016-spikes-stay-on-feature-branches.md)). It checks what Slint 1.18 needs for the workbench desktop layout ([ADR-0059](../docs/adr/0059-workbench-desktop-layout.md)) and for `sloth-ui` ([ADR-0060](../docs/adr/0060-sloth-ui-component-library.md)) before the implementation is planned.

- `sloth-ui-proto/`: a prototype of `sloth-ui` (MIT): `tokens.json` from the Sloth Suite design system, components in `ui/components.slint`, fonts in `ui/fonts` with their OFL texts. Its build script generates `tokens.slint` and hands the folder to dependents as `DEP_SLOTH_UI_UI` (Cargo `links` metadata).
- `ui-workbench/`: the C+ window. It imports `@sloth-ui/components.slint` through Slint's library paths and shows the panels of MapSloth's real tools (`mapsloth_tools::built_in`), with stub assets and prefabs. Interactions on the map and panel events aren't wired (the app already does that).

```sh
cd spikes && cargo run --release -p ui-workbench   # layout saved to ./layout.json (SPIKE_LAYOUT overrides)
```

Checked on 2026-12-02 in the headless test session (virtual KWin, rootful Xwayland, xdotool): 2560×1440 and 1366×768. Screenshots in `ui-workbench/screenshots/`.

## Findings

| Question | Answer |
|---|---|
| Tokens from one `tokens.json`, shared as a library | **Works.** A build script turns `tokens.json` into `export global Tokens` (colours, spacing, radii, sizes, font families); Cargo `links` metadata gives the folder to the app's build script, which passes it to `slint_build` as library path `sloth-ui`. The same works when `sloth-ui` is a git dependency later. |
| Docks with draggable dividers | **Works, exactly.** A divider reports the pointer's offset since the last event; the dock adds it to its size and clamps it (60px drag → +60px). Folding, unfolding and a JSON-saved layout work; the layout is restored on the next start. |
| Moving a panel to another dock | **Works** as data: the window places the library in the bottom or right dock by a property (`library-side`), chosen in the dock's ⋮ menu. A real version keeps a model "panel → dock" in Rust and renders each dock's panels as tabs. |
| Small windows | **Needs rules.** At 1366×768 the docks' minimum widths (tools 360px saved from 27", library header with search, chips and slider, right dock 340px) exceed the window and the right dock is cut off; the library saved at 440px leaves the map 250px. Needed: clamp saved sizes to the window, fold the right dock below ~1600px, let the library header drop chips and slider when narrow, a minimum map size. |
| Custom scrollbars | **Works.** `Flickable` plus an own thumb (4px in an 8px gutter, `edge`, `ink-muted` on hover, draggable) as `ScrollArea`. Over the virtualised `ListView` the std bars are switched off (`vertical-scrollbar-policy: always-off`) and the same thumb follows `content-y`. Slint 1.18 renamed `viewport-*` to `content-*`. |
| Vertical labels on folded docks | **Works:** `transform-rotation: 90deg` on the label. |
| Virtualised library | **Works:** a `ListView` of rows of tiles (columns from the width and the thumbnail slider) with 20 000 tiles; scrolling through all of them kept memory flat (169 → 181 MB) at about 1 s CPU. |
| Data-described tool panels | **Works.** All 15 tools' `Panel`s render through one `PanelRows` component; `selected_from` splits "New …" (tools dock) from "Selected …" (inspector) without API changes. Open: `Image` and `List` widgets weren't drawn; the number field's value column must size to its text ("1.3 ft · 0.25" was cut); the `Assets` widget needs the real slot (thumbnails, drops), which the app already has. |
| Fonts | **Work.** `import "fonts/x.ttf";` embeds them (1.7 MB for five files). Static Inter Regular/Medium/SemiBold are picked by `font-weight` under one family "Inter"; JetBrains Mono works. Space Grotesk was tried as a variable font: headings render heavier, but whether the weight axis or a synthetic bold is used is unclear, so ship a **static** SemiBold. |
| Icons | **Mostly.** `Path` draws the design system's SVG path data (24 grid). Icons made only of dots (zero-length segments, e.g. Scatter) don't render: icons need real shapes. Alternative: SVG files with `colorize`. |
| Popups and menus | **Work:** `PopupWindow` for the select and the dock menu, styled with the tokens. |

## Consequences for the implementation

1. `sloth-ui` as in ADR-0060, with the build-script approach above (generated `tokens.slint`, `links` metadata, library path).
2. Fonts: bundle static Inter (400/500/600), Space Grotesk SemiBold and JetBrains Mono Medium in `sloth-ui`. Their OFL-1.1 texts are not crates, so `cargo-about` doesn't cover them: the packages need a fonts section in `THIRD-PARTY-LICENSES.html` (or a `FONTS-LICENSES.txt`). That adds a license kind to the packages: needs an ADR (as ADR-0060 says).
3. A dock model in Rust (panel → dock, sizes, folded) saved in `settings.json`, with the small-window rules above.
4. Own components replace the std `ComboBox`, `Slider`, `LineEdit` and scrollbars; `ListView` stays for virtualisation with its bars switched off.
5. Icons as shapes (or SVG files), no dot-only paths.
6. Not checked here, to watch in the first milestone: keyboard focus and accessibility of the own components (`accessible-role`, labels, Tab order), the OpenGL map underlay with docks (the app already sizes the map rectangle from the layout), drag and drop of assets onto slots.
