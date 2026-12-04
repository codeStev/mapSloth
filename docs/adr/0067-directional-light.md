# 0067. Directional light

- Status: Accepted (decided by the project owner on 2026-12-04)
- Date: 2026-12-04
- Amends: [0027](0027-cpu-baking-and-exporters.md) (what exporters take along), [0055](0055-tool-interaction-conventions.md) (Light tool)

## Context
Lights shine all around. A shielded lantern on the ground, an oven's mouth or a lighthouse lights only one side. The format spec already lists `angle` and `rotation` on lights, but MapSloth kept them as unknown fields.

Foundry VTT's code (v14.368: `common/documents/ambient-light.mjs`, `common/data/data.mjs`, `client/canvas/geometry/shapes/limited-angle-polygon.mjs`) has the same two values: the light's `rotation` (degrees) and `config.angle` (emission angle, default 360). The lit wedge is centred on `rotation + 90°` in canvas angles (y down), so rotation 0 points straight down and grows clockwise. Universal VTT (`.dd2vtt`) lights have no direction.

## Decision
- **A light has a beam:** `angle`, its width in degrees (1 to 360, 360 = all around, the default), and `rotation`, where its middle points: degrees clockwise from straight down, Foundry's convention, so files and Foundry agree without converting. Format: the light's `angle` and `rotation` (360 and 0 when missing).
- **Editor:** the light preview lights a wedge from the light (still stopped by walls); a directional light's marker has a pointer in its direction; the selected light's outline is the wedge.
- **Light tool:** *Beam* (width) and *Points* (direction, shown when the beam is narrower than 360°) for new lights and under *Selected light*. Shift + wheel turns the selected light (else new lights) by 45°, Alt + wheel finely, like objects; each wheel step is one undo step.
- **Foundry:** `rotation` and `config.angle` are written as they are.
- **Universal VTT:** the format has no directions; directional lights are exported all around and the export summary says so (`VttData::light_directions`).
- **MCP:** `add_light`/`edit_light` take `angle` and `rotation`, `list_elements` shows them.

## Consequences
- Directional lights reach Foundry as they look in MapSloth.
- UVTT exports light more than the map shows; the summary warns.
- Dungeondraft light textures (shaped lights) are not mapped to beams; that would need its own decision once it's clear what its files hold.
