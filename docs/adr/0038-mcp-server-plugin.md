# 0038. MCP server as a service plugin

- Status: Accepted (options chosen by the project owner on 2026-11-11: HTTP in the app, a plugin on the plugin API, tools to inspect, search assets, edit and take screenshots), amended by [0041](0041-file-actions-for-service-plugins.md) (file actions)
- Date: 2026-11-11
- Amends: [0020](0020-file-format-libraries.md) (serde outside the file format), [0007](0007-plugin-traits-from-day-one.md) (a fifth plugin trait)

## Context
The roadmap plans an MCP server as the first official plugin: AI assistants inspect the open map, search assets and edit through MapSloth, live and undoable. The map lives in the running GUI app (main thread, not `Send`). Plugins may only use `mapsloth-plugin-api` ([0007](0007-plugin-traits-from-day-one.md)), which has no way yet to run something in the background or to reach the map outside a tool.

## Considered Options
- **Transport:** MCP over streamable HTTP served by the app on localhost; or a separate stdio bridge program talking to the app over a local socket (two processes, for stdio-only clients).
- **Placement:** a plugin on the plugin API (proves the API for v0.4); or a driving adapter using the application layer directly, moved later.
- **Library:** the official Rust SDK `rmcp` (3.x, stable, broad use); or our own JSON-RPC on `serde_json`.

## Decision
- **Service plugins.** The plugin API gets `Service` (named `*Service`): a background plugin with an id and name, started and stopped by the host, with options kept in the settings like tools'. It reaches the map through a `Host` handle that is `Send`: `host.call(|cx| …)` runs a closure on the app's main thread with a `HostContext` (editor, selection, ids, asset library and lookup, image decoder, target layer, palette colour, status) and returns its result; edits go through commands as everywhere ([0006](0006-command-based-editing.md)), so they show live and are undoable. The UI hosts services: it starts enabled ones, runs their calls between frames and lets the user switch them on and off.
- **`mapsloth-mcp`** implements `McpService` with `rmcp` (streamable HTTP server transport, `#[tool]` macros) on a `tokio` runtime of its own thread, served by `axum` ([0039](0039-axum-for-the-mcp-http-server.md)) on `127.0.0.1:<port>/mcp` (default port 7350). Only `localhost`/`127.0.0.1`/`::1` hosts are accepted (rmcp's DNS-rebinding check). Off by default; enabled in the app, with the port in the settings.
- **Tools, first version:** map info; list objects, walls, doors, lights and notes of the current level; search the asset library; place, move/rotate/scale, recolour and delete objects; draw walls, add doors and lights; undo and redo; a screenshot of the current level (or an area) as a PNG.
- **Libraries in `mapsloth-mcp`:** `rmcp` 3.x, `tokio` 1.x, `schemars` 1.x (tool parameter schemas), `serde`/`serde_json` (MCP messages; amends 0020's "only the file format" rule for this crate), `image` (PNG encoding of screenshots, [0025](0025-image-for-decoding-assets.md)).

## Consequences
- Claude Code connects with `claude mcp add --transport http mapsloth http://127.0.0.1:7350/mcp`; the app must be running with the server switched on.
- A call blocks a server thread until the main thread ran it, between frames; long calls (screenshots) briefly stall the UI.
- Anyone on the machine can reach the port while it is on; there is no authentication. It is opt-in and local only.
- The plugin API gains its fifth trait; `mapsloth-mcp` is an adapter in `hexagonal.adl`, wired only by the composition root.
