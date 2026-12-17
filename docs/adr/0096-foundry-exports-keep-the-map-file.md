# 0096. Foundry exports keep the map file

- Status: Accepted
- Date: 2026-12-17

## Context
A Foundry VTT export goes into a folder of its own (`exports/village/village.json` with its images, ADR-0027). The project owner copies that folder into Foundry's `Data/mapsloth/`. To change the scene later, they need the `.slothmap` it was made from. They keep that file by hand next to the folder, and lose track of which file belongs to which scene.

Sending straight to Foundry (ADR-0073) can't take the map along. Foundry's server accepts uploads only with extensions on its own list (images, audio, video, text, fonts, 3D models: `UPLOADABLE_FILE_EXTENSIONS`). It refuses `.slothmap`, and it never overwrites a non-media file on a re-send.

## Decision
- **`Exporter::map_copy(path) -> Option<PathBuf>`** (default `None`) names where a copy of the map file goes beside an export to `path`. `FoundryExporter` returns the JSON's path with the extension `.slothmap` (`village/village.slothmap`).
- **The exporter doesn't write the copy:** exporters know no map format. Whoever exports saves the scene there through the `SceneRepository` port:
  - the UI's export, on the main thread before baking;
  - MCP's `export_map`, which also reports it as `map_file`.

  The copy is the map as exported, unsaved changes included. The document's own file and its unsaved state stay as they are.
- **`existing_export_files`** includes the copy, so an existing one is replaced only after asking, like the export's other files.
- **Sending to Foundry** takes no copy along. Disguising the file under an allowed extension was ruled out: a later Foundry version could close that gap.

## Consequences
- Every Foundry export folder holds the map it was made from. Copying the folder into Foundry keeps them together.
- A copy that can't be saved fails the export before anything is baked.
- Other formats can opt in by overriding `map_copy`.
- Copies made by an export aren't tracked: editing one doesn't change the original map.
