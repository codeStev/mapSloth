# 0015. UI toolkit

- Status: Accepted
- Date: 2026-11-10

## Context
[ADR-0014](0014-own-gpu-renderer-in-native-toolkit.md) settled the map renderer (our own instanced OpenGL renderer) and narrowed the toolkit to GTK4 or Slint, the two mature native options. Both were built as equal UI prototypes ([results](https://github.com/codeStev/mapSloth/blob/feature/ui-prototype/spikes/README.md#ui-prototypes-gtk4-vs-slint-adr-0015), branch `feature/ui-prototype`): toolbar + search, resizable panes, a virtualized asset browser over 126k real thumbnails and the embedded map, measured with the same script on real packs.

| | GTK4 | Slint |
|---|---|---|
| Peak memory | 1.28–1.41 GB | 0.91–0.93 GB |
| First frame | 1.30 s | 1.06 s |
| Scrolling / panning | 120 fps | 120 fps |
| Search + scroll | 92 fps (p95 22 ms) | 118 fps (p95 10 ms) |
| Thumbnail latency p95 | 1.75 s | 80 ms |
| Map embedding | `GLArea` widget; GL loader via libepoxy (per platform) | Underlay via rendering notifier; portable GL loader provided; requires the FemtoVG (OpenGL) backend |
| Widgets | Very rich (paned, grid/list views, popovers, native dialogs) | Good basics; splitter and grid view built ourselves |
| Windows | Works, but packaging GTK's DLLs (MSYS2/gvsbuild) is heavier | Single binary, MSVC toolchain |
| License | LGPL-2.1 | GPLv3, royalty-free (attribution required) or commercial |

## Decision
**Slint** as the UI toolkit, with the map as an OpenGL underlay on the FemtoVG backend.

Rationale: better measured responsiveness and memory, a portable GL hookup, simpler Windows builds, and a declarative UI language that keeps the UI adapter thin. The missing widgets (splitter, grid) proved small to build.

## Consequences
- The UI adapter crate is `mapsloth-ui-slint`. Everything else stays toolkit-independent (ADR-0002, ADR-0014).
- The underlay draws beneath the whole window. UI over the map must be Slint elements; the map itself never draws above UI.
- Licensing: MapSloth's own license is not decided yet and must be chosen before the first public release. If it isn't GPLv3-compatible, the Slint royalty-free license applies; verify its [license text](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md), including the attribution requirement, at that point.
- The GL binding crate is still open (`glow` 0.18 vs. `gl` 0.14); see ADR-0014.
- Windows is covered by CI builds; runtime verification needs a software OpenGL drop-in or a tester with Windows.
