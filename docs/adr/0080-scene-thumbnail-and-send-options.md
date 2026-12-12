# 0080. Scene thumbnail and send options

- Status: Accepted
- Date: 2026-12-10

## Context and problem statement

Sent scenes (ADR-0073) have no preview in Foundry's scene list, and GMs set the same things by hand after every send: whether the scene shows in the navigation, making it the players' scene, and where it opens. Foundry v14 keeps these as scene fields: `thumb` (an image path), `navigation`, `active`, and `initial` (`x`, `y`: the view's center in scene pixels; `scale`: the zoom, 1 = one screen pixel per scene pixel).

## Decision

- **Thumbnail:** every send makes a preview of the level the scene opens on (ADR-0044's initial level), 400 pixels wide at most, as lossless WebP, uploaded next to the scene's images (`<scene>-thumb.webp`, ADR-0079: `?v=<hash>`, not uploaded again while unchanged), and set as the scene's `thumb`.
- **Send options** (`SceneOptions` in `Destination`): *In the scene navigation* (on by default, like Foundry), *Activate for the players*, *Start at the map's current view* (the map view's center and zoom: `x`, `y` = center in cells × pixels per cell, `scale` = screen pixels per cell ÷ pixels per cell). They are check boxes in the export dialog, kept per connection, and used by every send with it, *Update in Foundry* included (the start view is the view at that moment). The scene's own `initial` stays when the start view isn't asked for; navigation and activation are written as chosen.
- **Services** (MCP `send_map`, ADR-0074) use the connection's navigation setting, never set a start view, and activate a scene only with an explicit `activate: true`, which the assistant is told to ask about (it changes what the players see).

## Consequences

- Sent scenes show a preview and open where the GM wants, without editing them in Foundry.
- *Activate for the players* moves everyone to the scene on each send while it is on.
