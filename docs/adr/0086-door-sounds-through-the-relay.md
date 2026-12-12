# 0086. Door sounds through the relay

- Status: Accepted
- Date: 2026-12-10
- Supersedes: [0085](0085-door-sound-preview.md) in part (where the sounds come from)

## Context and problem statement

ADR-0085 fetched door sounds over HTTP from Foundry's own address (a *Foundry* field in *VTT connections*, else the world's reported `publicUrl`), because the relay's `/download` failed for Foundry's built-in sounds. The project owner doesn't want two ways of reaching Foundry.

Reading the REST API module (3.4.1, `routers/fileSystem.ts`) showed what `/download` does: the module, running in the GM's browser, calls `fetch(foundry.utils.getRoute(path))` and returns the file. That works for Foundry's public files (`sounds/doors/…`) exactly as for world files. "Failed to fetch" is the browser's error for a request that got no answer at all, not for a missing file. And at the time, *every* download failed, world files that had downloaded earlier in a previous GM session included. The cause is in the GM's browser session (most likely Foundry opened at an address whose certificate the browser doesn't trust, e.g. Caddy's `tls internal`), not in the relay or the kind of file.

## Decision

- `VttLink::door_sound(connection, world, sound)` fetches through the relay like everything else: `FoundryVttLink` downloads `sounds/doors/<file>.ogg` with `/download` (`format=raw`) from the world. `Connection` has no VTT address; the *Foundry* field is gone.
- The preview uses the world picked last with the connection sent with last; *Check connection* tries a door sound in the first open world.
- When the GM's browser can't load the file ("Failed to fetch"), the message says so and suggests the likely cause (an address whose certificate the browser doesn't trust).
- Unchanged from ADR-0085: Foundry's preset files, the Door tool's *Play* button through `ToolContext::preview_sound`, `rodio` + `lewton` in the UI adapter.

## Consequences

- One way to reach Foundry: the relay. Door sound previews need an open world, like sending.
- They work as long as downloads work in the GM's browser.
