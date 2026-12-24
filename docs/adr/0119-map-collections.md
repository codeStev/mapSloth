# 0119. Map collections

- Status: Proposed
- Date: 2026-12-24
- Refines: [0003](0003-file-format-and-crate-naming.md) (one more file type), [0029](0029-autosave-with-recovery-copies.md) (what a recovery copy belongs to)

## Context
A campaign has many maps that are edited one after another. Until now every switch goes through the file dialog and the question about unsaved changes. The maps should be grouped, in nested categories, and be one click apart. They must stay ordinary `.slothmap` files that open on their own.

## Considered Options
1. **A collection file that names the maps,** with paths relative to its folder.
2. A folder convention: folders are the categories. No order, no name apart from the folder's, and maps elsewhere on the disk can't take part.
3. One file holding all maps, edited in place. Maps would no longer be files of their own, and every save would rewrite the campaign.

## Decision
Option 1.
- **File:** `.slothcollection`, a zip with a `collection.json` like the other formats (`sloth-format`): categories with an id, a name, categories and maps; a map is `{ "file": "town/gate.slothmap" }`. Paths are relative (with `..` where needed), absolute only on another drive. Unknown fields are kept. A map is in a collection once.
- **Model and port:** `Collection` in the domain, `CollectionStore` in the application, `FileCollectionStore` in `mapsloth-adapter-file`. The collection isn't part of a map, so changes to it are no `Command`s: they are written at once and have no undo. Taking a map out never deletes its file.
- **Switching** (in `mapsloth-session`) asks nothing. The map left is set aside in memory with its undo steps, view and unsaved changes, and its recovery copy is written. Four maps without unsaved changes stay in memory too. **Save all** writes every map with changes; closing the app or the collection asks for each one.
- **Recovery copies** belong to a map's id *and* file, as copies of one map can be open side by side.
- **Missing maps** stay listed, marked, and can be located anew.
- **Portals** whose target file is gone find the map with the same id in the collection.
- **Both UIs:** a section in the desktop's right dock, a panel at the right on Android.
- No shared settings (grid, style, packs) in a collection: nothing needs them yet, and unknown fields leave room for them.

## Consequences
- A campaign folder can be moved or synced as a whole.
- Memory grows with the number of maps that have unsaved changes.
- Files dropped onto the window can't be added: Slint's window backend doesn't pass them on.
- One file with the maps inside, for sharing and backups, follows separately.
