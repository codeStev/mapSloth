# 0132. Map collections as Foundry modules

- Status: Proposed
- Date: 2026-12-25
- Extends: [0027](0027-cpu-baking-and-exporters.md), [0044](0044-foundry-scene-levels-in-full.md), [0119](0119-map-collections.md)

## Context
A campaign's maps can be exported one by one or sent through a relay ([0073](0073-direct-foundry-export.md)). Neither gives one file to hand to another GM, and in single exports portals between two maps are dead ends, since neither knows whether the other is there.

## Considered Options
1. **A module (zip) with a compendium that holds one Adventure.** Importing it makes all scenes with their folders at once, under their own ids.
2. A module with a compendium of scenes: scenes are dragged out one by one and get new ids, so teleporters between them break.
3. A folder with one scene JSON per map: no new format, but each has to be imported by hand.

Foundry keeps a compendium as a LevelDB database, so the file needs one:
1. **Write it ourselves:** a new database needs only its log and a manifest; Foundry's own LevelDB sorts it into tables when it opens it. About 200 lines.
2. A crate (`rusty-leveldb`, `leveldb-sys`): the first is pre-1.0 and little used, the second builds C++ for every platform.
3. Foundry's older `.db` text format: no longer read by the versions with scene levels.

## Decision
Option 1 for both.
- **Plugin API:** `MapPackager` starts a `MapPackage`, takes baked maps one at a time and finishes it, so a big collection needs the memory of one map. `PackageJob` loads and bakes them, as `ExportJob` does for a single map.
- **Maps go in as they are now:** open ones and those set aside with their unsaved changes, the others from their files. Maps that are missing are left out and counted.
- **Ids:** the module's folder and id come from the collection's name (`mapsloth-<name>`), scenes keep the ids they have when sent or exported. A map that is in twice (a copied file) gets an id of its own.
- **Categories become scene folders** below one named like the collection. Foundry nests four deep; what is deeper goes into the last one.
- **Portals to another map of the package** become teleporters to its region. Others stay marks, as before.
- **`zip`** ([0020](0020-file-format-libraries.md)) is used by `mapsloth-export-foundry` too.

## Consequences
- One file for a campaign, made on every platform, without a relay or network.
- Images are baked in; the asset packs' licences decide whether the module may be passed on. MapSloth doesn't check that.
- The database is checked against LevelDB itself, not in CI. The module has not been installed in a running Foundry yet.
- Only Foundry v14 and later, like the exports with scene levels.
