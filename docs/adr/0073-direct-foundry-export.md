# 0073. Direct export to a running Foundry world

- Status: Accepted (where the relay and key are entered amended by 0077, images by 0079)
- Date: 2026-12-09

## Context and problem statement

Getting a map into Foundry today means exporting files (ADR-0027), copying the export folder into Foundry's `Data/mapsloth/`, and running *Import Data* on a scene; every change repeats it, and *Import Data* replaces the whole scene, tokens and notes placed in Foundry included. The project owner decided (2026-11-13) against an own Foundry module and for exporting straight into a running world through the third-party **Foundry REST API** module and its **relay** server (foundry-rest-relay), which the owner runs. The relay speaks HTTP with an API key; a world is reachable while a GM has it open in a browser (the module runs there). The same key may reach several worlds, a campaign among them.

Probing the relay (REST API 3.4.1, Foundry 14.367) showed:

- `POST /upload` writes a file into the user data (`fileData` as a data URL, `overwrite`).
- `POST /create` with `entityType: Scene`, `keepId` creates the scene under our id; embedded documents (levels, walls, lights, regions) keep their ids too. Without `keepId` (`POST /scene`) the scene gets a new id, which breaks the absolute UUIDs of teleport regions (ADR-0033).
- `override` on an existing scene **merges**: embedded documents are added or updated by id, none is removed. Removing takes `DELETE /delete?uuid=Scene.<id>.<Type>.<id>`, one document per call; a scene's last level can't be deleted.
- Custom flags in scope `mapsloth` are kept.
- `GET /clients` lists the worlds (client id, world, Foundry and system version, online); `GET /scene/image` returns a rough screenshot.

## Decision

- **A plugin trait `VttLink`** in `mapsloth-plugin-api` (ADR-0007): a running VTT a map is sent to. It names the `Exporter` whose bake and data it sends (bake options, export summary), lists the worlds a `Connection` (relay URL, API key) reaches, says whether a world already has the map's scene, and sends a scene with its baked levels and door images. It reports progress through a callback.
- **`FoundryVttLink`** implements it in `mapsloth-export-foundry`, next to the scene data it reuses (`foundry()`): the HTTP client lives in the Foundry adapter, no other crate talks to the relay.
- **Sending** a map:
  1. Images (level backgrounds and foregrounds, door images) are uploaded with `overwrite` to `mapsloth/<map>/` under the same names as the file export, so scenes keep pointing at stable paths (a changed image may need a cache refresh in Foundry, nothing else).
  2. Every embedded document MapSloth writes (levels, walls, lights, regions) carries `flags.mapsloth.hash`, a hash of its data; walls and lights, which have no id of their own, get the hash as `_id` (16 hex characters), so an unchanged wall keeps its id from one export to the next. Levels and regions keep their fixed ids (teleport destinations name them).
  3. A new scene is created with `keepId`. For an existing one (the user confirms first): MapSloth's own documents that are gone or changed (hash differs) are deleted, the scene is sent with `override` (merging the rest and adding the new), and then MapSloth's levels that are gone are deleted. Documents without the flag (tokens, notes, walls drawn in Foundry) are never touched.
- **Which world:** the dialog lists the worlds the relay reaches; the user picks one, it is never chosen silently. The last one picked is preselected next time; offline worlds are shown but can't be picked. Every request names the world's client id.
- **Settings:** the relay URL and the last world in `settings.json`; the API key in its own file, `<config dir>/foundry-key` (written owner-only), entered once in the dialog; never in `settings.json`, logs or status texts. The system keyring may replace the file later.
- **HTTP client:** `ureq` 3 (stable, MIT/Apache-2.0, blocking, no async runtime; the send runs on a background thread like exports) with `rustls` and its `ring` provider (no C toolchain and no OpenSSL license, unlike the default `aws-lc-rs`; rustls deprecates ring's provider for lacking post-quantum key exchange, which a relay connection doesn't need) and the system's root certificates (`rustls-platform-verifier`). That brings in `webpki-root-certs` (root certificates as data, CDLA-Permissive-2.0), allowed for that crate alone in `deny.toml` and `about.toml`.
- **Architecture rule:** only the Foundry adapter depends on the HTTP libraries (`external-libraries.adl`: `Http`).
- **UI:** *File › Send to Foundry…* (and the command palette) opens a dialog: relay URL, the key (entered or kept), the world, the export summary, *Send*. The file export stays for working offline.

## Consequences

- Re-sending a map updates the scene in place: tokens, notes and anything else added in Foundry stay, which *Import Data* didn't do.
- A re-export costs one request per changed document, plus uploads; unchanged walls and lights cost nothing.
- MapSloth depends on a third-party module's API (3.x); a breaking change there needs an update here. The file export doesn't depend on it.
- The API key is stored in plain text in the user's config directory (owner-only), like other local credentials; a keyring is a follow-up.
- Follow-ups: sending from MCP (`export_map` to a world), one scene per map in a collection, the keyring.
