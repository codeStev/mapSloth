# 0081. Door sounds

- Status: Accepted
- Date: 2026-12-10

## Context and problem statement

Foundry VTT plays a sound when a door opens and closes, chosen per door wall from a fixed list (`doorSound`, `CONFIG.Wall.doorSounds`: 21 presets such as wood, stone, metal, jail, magic, futuristic). GMs set it by hand on every door after a send. MapSloth's format reserves `sounds` on doors for custom audio (`open`, `close` as assets), which isn't modelled yet.

## Decision

- A door may name a **sound preset**: `sounds.preset` in the map format, the domain's `Door::sound` (`DoorSound`, 21 variants, `None` = the VTT's default). The names are Foundry's keys, so a preset means the same in every tool; other `sounds` keys stay untouched (kept losslessly).
- **Foundry export:** door walls get `doorSound`. Windows are walls in Foundry, not doors, so they get none. Universal VTT has no door sounds.
- **Door tool:** a *Sound* menu for new doors and for the selected door (*the VTT's default* first); kept in the tool settings. **MCP:** `add_door`/`edit_door` take `sound` (a preset name, `default` to clear), `list_elements` shows it.

## Consequences

- Doors sound right in Foundry without editing them there.
- Custom door audio (`sounds.open`/`close`) remains a later step; a preset and custom audio can coexist in the format.
