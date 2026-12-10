# 0082. Light animations

- Status: Accepted
- Date: 2026-12-10

## Context and problem statement

Foundry VTT animates lights (a torch's flicker, a pulse, swirling fog, fairy lights, a revolving beam, …): 23 light animations, each with a speed (0–10) and an intensity (1–10). GMs set them by hand on every light after a send. MapSloth's format reserved `animation` on lights (`type`, `speed`) without modelling it. Picking among 23 names without seeing them is guesswork, so the editor has to show them.

## Decision

- A light may have an **animation**: the map format's `animation` (`type`: Foundry's key, `speed` 0–10, `intensity` 1–10, both 5 by default; `none` or left out: steady), the domain's `Light::animation` (`LightAnimation`: `LightAnimationKind`, speed, intensity). The early example names in the spec are read too (`flicker` as Foundry's flickering `torch`, `none` as steady).
- **Foundry export:** `config.animation` with type, speed and intensity (`type: null` for steady lights). Universal VTT has none.
- **Light tool:** an *Animation* menu (*Steady* first) and, for an animated light, *Speed* and *Intensity* side by side (ADR-0071), for new lights and the selected one; kept in the tool settings. **MCP:** `add_light`/`edit_light` take `animation`, `animation_speed`, `animation_intensity`; `list_elements` shows them.
- **Preview:** the editor's light preview animates lights: the light shader gets a time and, per vertex, the animation (kind, speed, intensity, an offset per light so lights don't move in step), and the map is redrawn every frame while the preview shows an animated light. The effects are **MapSloth's own approximations** of what each animation does (flicker, pulse, waves and spirals, colour cycling, rotating beams, sparkles, drifting fog): Foundry's shaders are its own code and aren't copied, so the preview shows an animation's character, not its exact look.

## Consequences

- Lights move in Foundry as set in MapSloth, and the preview helps choose.
- The preview costs a redraw every frame while animated lights show; it stops when the preview is off or no animated light is on the level.
