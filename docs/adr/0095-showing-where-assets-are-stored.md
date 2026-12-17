# 0095. Showing where assets are stored

- Status: Accepted
- Date: 2026-12-17

## Context
Packs are indexed in place ([0023](0023-asset-store-indexes-packs-in-place.md)): MapSloth copies nothing, so an asset's image stays where the user put it, often in one of many pack files. The project owner needs to find the file behind an asset: which pack it came from, where that pack lies, and where the image is inside it. The index already stores this per pack (`locations`: file, offset, path in the pack). But nothing shows it, and the app can't copy text to the system clipboard or open the file manager.

## Decision
- **Port:** `AssetLibrary::locations(hash)` lists where an asset is stored, one `AssetLocation` per pack it is in:
  - the pack's id and name;
  - the file on disk, made absolute where it resolves (for a folder of images, the image itself; for a pack file, the pack);
  - for an asset inside a pack file, its path in there (`inside`).
- **Where it is shown:**
  - the library: right-click an asset tile for a popup;
  - the inspector: a **File** row while the selected objects all show one asset (`selection::selection_asset`);
  - MCP: the `asset_location` tool.
- **The rows:** each place shows the pack's name, the file and the path inside the pack, as selectable read-only fields. **Copy** copies a field and **Show in folder** opens the file manager.
- **Copying** goes through Slint's own text field clipboard (`TextInput::select-all()` + `copy()`), so no clipboard crate is added.
- **Opening the file manager** uses system commands from the UI adapter, so no crate is added:
  - **Linux:** the freedesktop file manager interface (`org.freedesktop.FileManager1.ShowItems` through `dbus-send`), which opens the folder with the file selected. If no file manager answers, the folder is opened with `xdg-open`.
  - **Windows:** `explorer /select,"<file>"`.

  The commands run without a shell, with the path as one argument. They wait on a background thread, so the UI never blocks. A file that is gone is reported in the status bar instead of being opened.

## Consequences
- Every `AssetLibrary` implementation (the SQLite adapter and test fakes) implements `locations`. The library contract test checks it for a folder of images.
- An asset inside a pack file can't be selected on its own in the file manager. The pack file is shown, and its path inside is given to copy.
- The file manager integration depends on the desktop: without `dbus-send` and a file manager on the session bus, only the folder opens. Without `xdg-open` too, nothing happens. The path can still be copied.
- The inspector's File row asks the library only when the selected asset changes. It isn't refreshed when a pack is moved while the same object stays selected.
