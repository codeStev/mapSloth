# 0054. Where pixels may appear

- Status: Accepted (agreed with the project owner on 2026-11-13)
- Date: 2026-11-13
- Amends: [0002](0002-hexagonal-architecture.md) (the pixel rule)

## Context
[0002](0002-hexagonal-architecture.md) says: "Coordinates are grid-unit floats everywhere; pixels exist only in `mapsloth-render` and exporters." The code has deliberately moved past that sentence:

- **The CPU bake** lives in `mapsloth-application::bake` ([0027](0027-cpu-baking-and-exporters.md)). It renders at `pixels_per_cell` into pixel images, so that every exporter (and the *Levels below* underlay, [0046](0046-levels-below-as-a-baked-underlay.md)) shares one bake.
- **The `Viewport` port** (`mapsloth-application::ports`) is told the size of the area it draws into: `ViewportFrame` carries the viewport in logical pixels and `rect_px` in physical pixels.
- **The tool interface** (`mapsloth-plugin-api`, [0036](0036-tool-interface.md)) passes the pointer position and the map area size in logical pixels, defines a drag by a pixel distance, and converts pick distances with `ToolView::reach(pixels)`, so handles feel the same size at any zoom.
- **Asset images** are pixels by nature: `AssetImages::decode` returns a `DecodedImage`, `AssetLookup` gives an asset's pixel size, from which its size in cells is derived.

The rule as written is broken in four places, and a reader of 0002 alone learns a rule the code does not follow.

## Decision
- **The scene is in grid units.** Everything stored in the domain (`Scene` and its elements, commands, the map file) is in grid-unit floats. No domain type carries pixels.
- **Use cases and tools compute in grid units.** Pixels enter only at their edges and are converted there, through the camera's zoom or an explicit `pixels_per_cell`.
- **Pixels may appear in:**
  - `mapsloth-render` (drawing),
  - the CPU bake (`mapsloth-application::bake`) and the exporters (output images),
  - the `Viewport` port's frame (where to draw),
  - the plugin API's pointer input, view size and pick distances (`PointerEvent`, `ToolView`), converted to grid units before a tool edits anything,
  - asset images and their sizes (`AssetImages`, `AssetLookup`, `DecodedImage`).
- Anything else that wants pixels outside these places needs a new ADR.

## Consequences
- The written rule matches the code; nothing changes in the code.
- The rule is still not checked automatically: cargo-pup sees crates and imports, not units. Reviews keep it.
- [0002](0002-hexagonal-architecture.md)'s status line names this ADR as an amendment; `overview.md` and `CLAUDE.md` cite it.
