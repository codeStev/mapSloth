# 0041. File actions for service plugins

- Status: Proposed
- Date: 2026-11-11
- Amends: [0038](0038-mcp-server-plugin.md) (what a service reaches through `Host`)

## Context
Service plugins reach the open map through `Host::call` and a `HostContext` ([0038](0038-mcp-server-plugin.md)): they edit the scene, but can't save it, open another map, start a new one or export. An AI assistant working through the MCP server stops at exactly those steps. `HostContext` borrows the scene editor out of the document, so file actions on the same document can't sit next to it.

## Considered Options
- **A second kind of host job:** `Host::call_documents(|d| …)` runs with a `Documents` handle (file state, save, open, new map), implemented by the UI with the same code as its menu, without dialogs.
- **File actions in `HostContext`:** impossible while it lends out the editor (two mutable borrows of the document).
- **Let services write files themselves:** they would bypass the document (path, unsaved state, title, autosave) and duplicate the repository and importers.

## Decision
- The plugin API gets `Documents` (state: path, title, unsaved changes; `save(path?)`, `open(path)`, `new_map(size)`) and `DocumentState`; `HostJob` becomes an enum of a map job and a document job; `Host::call_documents` runs the latter. The host never asks the user in these calls; services check the state first.
- When a service drops unsaved changes, the host keeps their autosave copy ([0029](0029-autosave-with-recovery-copies.md)), so the work can still be recovered at the next start.
- The MCP server gets what it needs off the main thread from the composition root as `Ports`: the image decoder, its own `FilePrefabStore` on the app's prefab folder ([0034](0034-prefabs.md)) and the app's exporters. Screenshots and exports bake on the server's threads from a copy of the scene ([0027](0027-cpu-baking-and-exporters.md)).
- The MCP file tools never lose work: opening or starting a map with unsaved changes, and saving or exporting over an existing other file, are refused unless the assistant passes `discard_changes`/`overwrite`, which its instructions say to ask the user for. Paths must be absolute; maps are saved as `.slothmap`, exports pick the format by extension.

## Consequences
- Other services (later WASM plugins) get the same file actions; the capability model of v0.4 decides who may use them.
- The menu's open, save and new share their code with services (`files::open_file`, `save_to`, `new_document`).
