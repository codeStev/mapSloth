# 0075. Scene folders when sending to a VTT

- Status: Accepted (its dialog part amended by 0076)
- Date: 2026-12-09

## Context and problem statement

Sending a map (ADR-0073) puts its scene at the top level of the world's scene list. GMs sort scenes into folders, often nested (campaign, act, place), and want a sent map to land in the right one, including a folder that doesn't exist yet.

The Foundry REST API relay (3.4.1) lists folders with `GET /structure` (nested by name, each with its id and type), creates them with `POST /create-folder` (`parentFolderId` for nesting), and moves a scene with `PUT /update` (`folder`). `POST /create` with `override` ignores a folder for a scene that exists.

## Decision

- `VttLink` gets `folders` (a world's scene folders, `VttFolder`: id and path of names from the top) and `create_folder` (inside a parent or at the top level). `send` takes `place`, the folder to put the scene in.
- `FoundryVttLink` reads `/structure`, creates folders with `/create-folder`, and after creating or updating the scene sets its folder with `/update`.
- **No folder leaves a sent scene where it is.** Only a chosen folder moves the scene, so a scene the GM moved by hand in the VTT stays there on the next send; a new scene without a folder goes to the top level.
- **Dialog:** a *Folder* row lists the picked world's folders as paths (`Campaign / Act 1`), *No folder* first; *New…* creates one inside the chosen folder (or at the top level), so nesting is picking the parent first. The last folder used is preselected (setting `folder` per link).
- **MCP:** `send_map` takes `folder` as a path (`Campaign/Act 1`); missing parts are created, in the one world it may send to (ADR-0074).

## Consequences

- A sent map lands in the GM's structure without sorting it by hand in the VTT.
- One more request per send when a folder is chosen; listing folders is one request when a world is picked.
- Deleting or renaming folders stays a VTT action.
