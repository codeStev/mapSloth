# 0120. Packed collections

- Status: Proposed
- Date: 2026-12-24
- Refines: [0119](0119-map-collections.md) (a collection only names its maps)

## Context
A campaign should be shared or backed up as one file. A `.slothcollection` holds only the paths of its maps.

## Considered Options
1. **The same file type with the maps inside,** marked `"packed": true`, unpacked when opened.
2. A file type of its own. One more extension to explain, for the same content.
3. Working in the packed file directly: every save would rewrite the campaign, and the maps would no longer be files of their own (0119).

## Decision
Option 1.
- **Packing** writes a new file and leaves the collection as it is. Maps below the collection's folder keep their relative path, others go to `maps/`; names that aren't possible on every system are changed. Maps go in as last saved; missing ones are left out. The status line says both. The collection's own file can't be the target.
- **Opening** a packed collection always unpacks it: into a new folder beside the file, called like it (numbered if there is one already), so nothing is overwritten. The collection there is an ordinary one and is opened.
- **Untrusted files:** packed files come from other people. Only maps the collection lists are unpacked, only under relative `.slothmap` names without `..`, drive letters or backslashes, and 4 GiB in total at most. If anything fails, the new folder is removed again.
- **Assets** stay references (0008), so the receiver needs the same packs.

## Consequences
- Opening the same packed file twice gives two copies.
- The folder of a packed file must be writable.
- Portals between the maps keep working, as they find their map through the collection.
