# Architecture Decision Records

Every architecturally relevant decision is recorded here as an ADR in [MADR](https://adr.github.io/madr/) style.

## Rules
- File name: `NNNN-kebab-case-title.md`, numbered sequentially, never reused.
- Sections: Status, Date, Context, Considered Options, Decision, Consequences.
- Status: `Proposed` → `Accepted` → (`Deprecated` | `Superseded by NNNN`).
- Accepted ADRs are immutable. To change a decision, write a new ADR that supersedes the old one and update the old one's status line only.
- Any PR that changes crate boundaries, ports, the file format, notable dependencies, or an ADL rule must add or reference an ADR.

## Index
| # | Title | Status |
|---|---|---|
| [0001](0001-record-architecture-decisions.md) | Record architecture decisions | Accepted |
| [0002](0002-hexagonal-architecture.md) | Hexagonal architecture (ports & adapters) | Accepted |
| [0003](0003-file-format-and-crate-naming.md) | File format and crate naming | Accepted |
| [0004](0004-gpui-and-render-spike.md) | GPUI as UI framework, rendering decided by spike | Superseded by 0014 |
| [0005](0005-domain-model-separate-from-file-dtos.md) | Domain model separate from file DTOs | Accepted |
| [0006](0006-command-based-editing.md) | Command-based editing | Accepted |
| [0007](0007-plugin-traits-from-day-one.md) | Plugin traits from day one, WASM later | Accepted, amended by 0038 |
| [0008](0008-no-asset-bundling.md) | No asset bundling in map files | Accepted |
| [0009](0009-content-addressed-asset-store.md) | Content-addressed asset store with SQLite index | Accepted, amended by 0023 |
| [0010](0010-testing-strategy.md) | Testing strategy | Accepted, amended by 0035 |
| [0011](0011-architecture-rules-as-adl.md) | Architecture rules as ADL with 1:1 architecture tests | Accepted, amended by 0017 |
| [0012](0012-gitflow-branching.md) | Gitflow branching and release process | Accepted |
| [0013](0013-mvp-scope-and-platforms.md) | MVP scope and target platforms | Accepted |
| [0014](0014-own-gpu-renderer-in-native-toolkit.md) | Own GPU map renderer hosted in a mature native toolkit | Accepted |
| [0015](0015-ui-toolkit.md) | UI toolkit | Accepted |
| [0016](0016-spikes-stay-on-feature-branches.md) | Spikes and prototypes stay on feature branches | Accepted |
| [0017](0017-architecture-checks-with-cargo-pup.md) | Architecture checks with cargo-pup, run like Clippy | Accepted |
| [0018](0018-dependency-policy.md) | Dependency policy | Accepted |
| [0019](0019-sha2-for-adl-hashing.md) | `sha2` for ADL hashing | Accepted |
| [0020](0020-file-format-libraries.md) | Libraries for the map file format | Accepted, amended by 0038 |
| [0021](0021-glow-opengl-bindings.md) | OpenGL via `glow`, and why not Vulkan | Accepted |
| [0022](0022-rfd-native-dialogs.md) | Native file and message dialogs via `rfd` | Accepted |
| [0023](0023-asset-store-indexes-packs-in-place.md) | The asset store indexes packs in place | Accepted |
| [0024](0024-rusqlite-for-the-asset-index.md) | `rusqlite` for the asset index | Accepted |
| [0025](0025-image-for-decoding-assets.md) | `image` for decoding assets | Accepted |
| [0026](0026-floor-fills-in-the-map-format.md) | Floor fills in the map format | Accepted |
| [0027](0027-cpu-baking-and-exporters.md) | Baking on the CPU, exporters as plugin-API adapters | Accepted |
| [0028](0028-painted-terrain-as-splat-map.md) | Painted terrain as a splat map in the map file | Accepted |
| [0029](0029-autosave-with-recovery-copies.md) | Autosave with recovery copies | Accepted |
| [0030](0030-paths-in-the-map-format.md) | Paths in the map format | Accepted |
| [0031](0031-pack-reading-wishes-are-informational.md) | Pack authors' reading wishes are shown, not enforced | Accepted |
| [0032](0032-levels.md) | Levels: per-level art, map-wide VTT elements with level sets | Accepted |
| [0033](0033-portals-between-levels.md) | Portals between levels and their Foundry v14 regions | Accepted |
| [0034](0034-prefabs.md) | Prefabs as small scenes in the map format | Accepted (UI superseded by 0090) |
| [0035](0035-parser-fuzzing-after-v0-1.md) | Parser fuzzing after v0.1 | Accepted |
| [0036](0036-tool-interface.md) | The `Tool` interface: built-in tools as plugins | Accepted |
| [0037](0037-release-packaging.md) | Release packages and publishing | Accepted |
| [0038](0038-mcp-server-plugin.md) | MCP server as a service plugin | Accepted |
| [0039](0039-axum-for-the-mcp-http-server.md) | `axum` for the MCP HTTP server | Accepted |
| [0040](0040-mcp-stdio-bridge.md) | A stdio bridge for MCP clients without HTTP | Accepted |
| [0041](0041-file-actions-for-service-plugins.md) | File actions for service plugins | Accepted |
| [0042](0042-wall-art.md) | Wall art: walls drawn with wall textures | Accepted |
| [0043](0043-layer-system.md) | A full layer system | Accepted |
| [0044](0044-foundry-scene-levels-in-full.md) | Foundry v14 Scene Levels in full | Accepted |
| [0045](0045-transparent-terrain.md) | Transparent terrain | Accepted |
| [0046](0046-levels-below-as-a-baked-underlay.md) | Levels below as a baked underlay in the editor | Accepted |
| [0047](0047-broken-objects-as-clipped-pieces.md) | Broken objects as clipped pieces | Accepted |
| [0048](0048-wall-thickness.md) | Wall thickness | Accepted |
| [0049](0049-any-number-of-terrain-slots.md) | Any number of terrain slots | Accepted |
| [0050](0050-objects-as-terrain-textures.md) | Objects as terrain textures | Accepted |
| [0051](0051-plain-colour-terrain-slots.md) | Plain colour terrain slots | Accepted |
| [0052](0052-looking-down-and-standing-on-upper-levels.md) | Looking down and standing on upper levels | Accepted |
| [0053](0053-serde-in-adapters-for-their-own-formats.md) | serde in adapters for their own formats | Accepted |
| [0054](0054-where-pixels-may-appear.md) | Where pixels may appear | Accepted |
| [0055](0055-tool-interaction-conventions.md) | Tool interaction conventions | Accepted |
| [0056](0056-paint-on-layers.md) | Paint sheets on layers | Accepted |
| [0057](0057-licensing.md) | Licensing: GPL for the app, MIT for the format and plugin API | Accepted |
| [0058](0058-no-vsync-wait-on-wayland.md) | No vsync wait in the buffer swap on Wayland | Accepted |
| [0059](0059-workbench-desktop-layout.md) | The workbench desktop layout | Accepted |
| [0060](0060-sloth-ui-component-library.md) | `sloth-ui`: the suite's component library | Accepted |
| [0061](0061-bundled-fonts.md) | Bundled fonts and their licences | Accepted |
| [0062](0062-space-grotesk-bold.md) | Space Grotesk Bold for headings | Accepted |
| [0063](0063-themes-and-density.md) | Themes and density | Accepted |
| [0064](0064-docks-without-movable-panels.md) | Docks without movable panels | Accepted |
| [0065](0065-terrain-panel-reworked.md) | The Terrain panel reworked | Accepted |
| [0066](0066-door-and-portal-images.md) | Door and portal images | Accepted |
| [0067](0067-directional-light.md) | Directional light | Accepted |
| [0068](0068-freehand-paths-and-smoother-curves.md) | Freehand paths and smoother curves | Accepted |
| [0069](0069-door-animation-preview.md) | Door animation preview and opening direction | Accepted |
| [0070](0070-broken-doors-and-breaches.md) | Broken doors and breaches | Accepted |
| [0071](0071-widgets-side-by-side.md) | Widgets side by side | Accepted |
| [0072](0072-canvas-tokens-mark-colours-and-legend.md) | Canvas tokens, mark colours and a legend | Accepted |
| [0073](0073-direct-foundry-export.md) | Direct export to a running Foundry world | Accepted |
| [0074](0074-mcp-sends-to-the-picked-world.md) | MCP sends maps only to the world the user picked | Accepted |
| [0075](0075-scene-folders-when-sending.md) | Scene folders when sending to a VTT | Accepted |
| [0076](0076-scene-tree-and-updating-any-scene.md) | A scene tree in the send dialog, updating any scene, one-click update | Accepted |
| [0077](0077-named-vtt-connections.md) | Named VTT connections with a connection check | Accepted |
| [0078](0078-api-keys-in-the-system-password-store.md) | API keys in the system's password store | Accepted |
| [0079](0079-images-when-sending.md) | Images when sending: in the world, WebP, only changed ones | Accepted |
| [0080](0080-scene-thumbnail-and-send-options.md) | Scene thumbnail and send options | Accepted |
| [0081](0081-door-sounds.md) | Door sounds | Accepted |
| [0082](0082-light-animations.md) | Light animations | Accepted |
| [0083](0083-one-way-and-proximity-walls.md) | One-way and proximity walls | Accepted |
| [0084](0084-objects-as-foundry-tiles.md) | Objects as Foundry tiles | Accepted |
| [0085](0085-door-sound-preview.md) | Door sound preview | Accepted (in part superseded by 0086) |
| [0086](0086-door-sounds-through-the-relay.md) | Door sounds through the relay | Accepted |
| [0087](0087-window-tests-on-slints-testing-backend.md) | Window tests on Slint's testing backend | Accepted |
| [0088](0088-maps-open-on-the-level-they-were-saved-on.md) | Maps open on the level they were saved on | Accepted |
| [0089](0089-values-from-the-file-mapsloth-does-not-know.md) | Values from the file MapSloth doesn't know | Accepted |
| [0090](0090-stamps-saved-in-select-and-variants-in-the-stamp-tool.md) | Stamps saved in the Select tool, variants in the Stamp tool | Accepted |
| [0091](0091-printing-maps-as-a-poster-pdf.md) | Printing maps as a poster PDF | Accepted |
| [0092](0092-pdf-writer-for-print-pdfs.md) | `pdf-writer` for print PDFs | Accepted |
| [0093](0093-print-mode-with-a-preview.md) | Print mode with a preview | Accepted |
| [0094](0094-print-layout-uses-fewer-sheets.md) | Print layout uses fewer sheets | Accepted |
| [0095](0095-showing-where-assets-are-stored.md) | Showing where assets are stored | Accepted |
| [0096](0096-foundry-exports-keep-the-map-file.md) | Foundry exports keep the map file | Accepted |
| [0097](0097-android-tablets-with-a-native-compose-ui.md) | Android tablets with a native Compose UI | Accepted |
| [0098](0098-a-session-layer-shared-by-the-uis.md) | A session layer shared by the UIs | Accepted |
| [0099](0099-ui-parity-through-the-session-contract.md) | UI parity through the session contract | Accepted |
| [0100](0100-one-composition-root-per-platform.md) | One composition root per platform | Accepted |
| [0101](0101-uniffi-for-the-kotlin-bridge.md) | UniFFI for the Kotlin bridge | Accepted |
| [0102](0102-android-build-and-release.md) | Android build and release | Accepted |
| [0103](0103-pen-pressure-in-the-plugin-api.md) | Pen pressure in the plugin API | Accepted |
| [0104](0104-the-android-ui-follows-the-same-rules.md) | The Android UI follows the same rules | Accepted |
| [0105](0105-the-tool-wheel.md) | The tool wheel | Accepted |
| [0106](0106-the-session-crosses-threads.md) | The session crosses threads | Proposed |
| [0107](0107-a-shrink-only-android-backlog.md) | A shrink-only Android backlog | Proposed |
| [0108](0108-scenario-tests-as-semantic-actions.md) | Scenario tests as semantic actions | Proposed |
| [0109](0109-texts-worded-for-touch.md) | Texts worded for touch | Proposed |
| [0110](0110-the-compose-ui-reads-the-generated-data-types.md) | The Compose UI reads the generated data types | Proposed |
| [0111](0111-api-keys-and-certificates-on-android.md) | API keys and trusted certificates on Android | Proposed |
| [0112](0112-themes-shared-by-both-uis.md) | Themes shared by both UIs | Proposed |
| [0113](0113-parity-covers-panels-queries-and-the-bridge.md) | Parity covers panels, queries and the bridge | Proposed |
| [0114](0114-android-test-builds-are-an-app-of-their-own.md) | Android test builds are an app of their own | Proposed |
| [0115](0115-installing-builds-from-within-the-android-app.md) | Installing builds from within the Android app | Proposed |
| [0116](0116-packs-read-through-an-address.md) | Packs read through an address | Proposed |
| [0117](0117-asset-packs-from-network-shares.md) | Asset packs from network shares on Android | Proposed |
| [0118](0118-image-formats-for-file-exports.md) | Image formats for file exports | Proposed |
| [0119](0119-map-collections.md) | Map collections | Proposed |
| [0120](0120-packed-collections.md) | Packed collections | Proposed |
| [0121](0121-test-builds-of-feature-branches.md) | Test builds of feature branches | Proposed |
| [0122](0122-locked-layers.md) | Locked layers | Proposed |
| [0123](0123-paths-and-liquids-on-layers.md) | Paths and liquids on layers | Proposed |
| [0124](0124-turned-floor-textures-and-roof-strips.md) | Turned floor textures and roof strips | Proposed |
| [0125](0125-printing-at-another-scale.md) | Printing at another scale | Proposed |
| [0126](0126-arranging-printed-levels-by-hand.md) | Arranging printed levels by hand | Proposed |
| [0127](0127-printing-directly.md) | Printing directly | Proposed |
| [0128](0128-assistants-write-prints-but-do-not-print.md) | Assistants write prints but do not print | Proposed |
| [0129](0129-browsing-network-shares.md) | Browsing network shares | Proposed |
| [0130](0130-android-phones-in-landscape.md) | Android phones, held sideways | Proposed |
| [0131](0131-the-pack-builder.md) | The pack builder | Proposed |
| [0132](0132-map-collections-as-foundry-modules.md) | Map collections as Foundry modules | Proposed |
| [0133](0133-wall-ends-shadows-and-detail.md) | Wall ends, shadows and detailed textures | Proposed |
| [0134](0134-mods-as-webassembly-components.md) | Mods as WebAssembly components | Proposed |
| [0135](0135-installing-mods-like-packs.md) | Installing mods from anywhere into a folder of their own | Proposed |
| [0136](0136-packs-read-in-large-pieces.md) | Packs are read in large pieces when importing | Proposed |
| [0137](0137-background-work-as-activities.md) | Background work is shown as activities | Proposed |
| [0138](0138-background-work-outlives-leaving-the-app.md) | Background work outlives leaving the app | Proposed |
| [0139](0139-working-with-the-fingers-alone.md) | Working with the fingers alone | Proposed |
| [0140](0140-liquids-ground-and-portals-for-mods.md) | Liquids, painted ground and portals for mods | Proposed |
