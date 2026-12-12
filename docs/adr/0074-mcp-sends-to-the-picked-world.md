# 0074. MCP sends maps only to the world the user picked

- Status: Accepted
- Date: 2026-12-09

## Context and problem statement

ADR-0073 sends a map into a running Foundry world from the export dialog and names sending from MCP as a follow-up. An assistant building a map through MCP (ADR-0038) should be able to put it into Foundry too. But the relay's API key may reach several worlds, a running campaign among them, and an assistant choosing a world by itself could write into the wrong one. Service plugins also don't know the relay, the key or the worlds: those live in the app (settings, key file).

## Decision

- **The host names the target.** `Documents` (ADR-0041) gets `vtt_target()`: the `VttTarget` the user last sent to from the export dialog (link, connection, the picked world's id), or `None` if they never picked one. It has a default (`None`), so hosts without links need nothing.
- **MCP's `send_map` sends only there.** It has no parameter naming a world or a relay; it refuses when there is no target or the world isn't open. Picking another world stays a user action in the dialog.
- **Updating needs an explicit option.** If the world has the map's scene from an earlier send, `send_map` refuses unless `update: true`, which the assistant is told to ask the user about first (like `overwrite`, ADR-0041). The dialog asks the user itself (ADR-0073).
- The key never leaves the app's process in a tool answer: results name the world's title, the scene's state, image and removal counts and missing assets. `VttTarget`'s debug output hides the key.

## Consequences

- An assistant can finish a map and show it in Foundry without the user exporting by hand, but only in a world the user chose themselves.
- The user has to send once from the dialog (or pick a world there and send) before MCP can send.
- `send_map` blocks its MCP call until the bake and upload finish; progress isn't reported to the assistant.
