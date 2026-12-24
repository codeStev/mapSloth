# 0116. Packs read through an address

- Status: Proposed
- Date: 2026-12-24
- Refines: [0023](0023-asset-store-indexes-packs-in-place.md) (where packs are read from), [0097](0097-android-tablets-with-a-native-compose-ui.md) (packs in `Documents/MapSloth`)

## Context
The library indexes packs in place, by their path. On Android, packs can also be in other apps' storage (a cloud drive, a file manager's server). Android's file picker reaches those, but gives a `content://` address that only the app that provides it can open. Packs from a network share have the same problem.

## Considered Options
1. **Read by address:** the library reads parts of a file through a port when its location is an address, else from the file system.
2. Copy picked packs into `Documents/MapSloth`: a second copy of often many gigabytes, which 0023 set out to avoid.
3. Hand open file descriptors to Rust: works only where a file stands behind the address, and needs `unsafe`.

## Decision
Option 1.
- **The port:** `RemoteFiles` in `mapsloth-adapter-assets` (`size`, `read` of a part), handed to the library and the decoder as `Files` through `wire`. Without one, only the file system is read, as on the desktop.
- **The address** stands where the path stood, in the index too: it has a scheme (`content://`) and ends in `#/` and the file's name, so it shows like a path. The index's schema is unchanged.
- **A pack's file table** is read in large blocks, since each call has its price.
- **Android:** `Device` gets `file_size` and `read_file`; the Kotlin port is `PackFiles`, for the picker `ContentPackFiles`. It keeps the permission to read across restarts, and gives a real path for files on the tablet and its SD card, which all files access already covers.
- **The app:** *Choose packs…* in the library, beside *Import packs* for `Documents/MapSloth`.

## Consequences
- Nothing is copied; a picked pack stays where it is.
- When the providing app is removed, or takes the permission back, its assets count as missing, like a pack that was moved.
- A provider that only streams (some cloud drives) can't be read in parts; importing such a pack fails with a message.
- Folders of images still come from `Documents/MapSloth` only.
- A network share needs only another `PackFiles`, plus a cache.
