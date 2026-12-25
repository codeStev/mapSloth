# 0135. Installing mods from anywhere into a folder of their own

- Status: Proposed
- Date: 2026-12-25
- Refines: [0134](0134-mods-as-webassembly-components.md) (how mods are installed, where they are kept), [0116](0116-packs-read-through-an-address.md) and [0129](0129-browsing-network-shares.md) (what the file picker and the share browser are used for)

## Context
Packs can be imported on Android from `Documents/MapSloth`, with Android's file picker and from network shares, several at once. Mods could only be installed one at a time from `Documents/MapSloth`, and went to the app's private data, where users can't see them.

Packs are read in place because they are large. A mod is small, is loaded at every start and must not change after the user allowed what it does, so reading it from a share or another app each time makes no sense.

## Considered Options
1. **Copy into one folder the user can see**, from every place packs come from.
2. Reference mods where they are, as packs.
3. Move the picked file.

## Decision
Option 1.
- **The folder:** `Documents/MapSloth/Mods` on Android, `<data dir>/mods` on the desktop, shown in the mod manager (the desktop opens it). MapSloth manages it: a file per mod, named by its id. A mod the user puts there gets that name at the next start and is listed switched off, like any mod not allowed yet.
- **Copied, not moved:** the picked file is the user's, and may lie on a share others use.
- **Several at once:** `Event::AskMods` takes any number of files; each mod still has its own question with what it may do. One that is no mod is told, and the others go on.
- **On Android**, *Install mods* offers `Documents/MapSloth`, *Choose mods…* (the file picker) and *Network share…* (the browser of 0129, looking for `.slothmod`, with the same servers and logins). `PackFiles.copy` copies a file as a stream first, so that apps that only stream or allow reading once work too; at most 80 MiB. The session gets ordinary paths.
- **On the desktop** the system's file dialog reaches network drives already.

## Consequences
- Installed mods work without the share or the other app.
- Uninstalling the Android app leaves the mods in `Documents`; reinstalled, they are listed switched off, since what they may do is kept in the app's settings.
- Other apps with access to all files can change a mod there. It then still gets only what the user allowed: wanting more is refused, and it stays in the sandbox.
- Mods installed by a test build before this change stay in the app's private data and have to be installed again.
- Nothing about a mod's origin is kept, so there is no *Refresh* for mods: a newer version is installed by picking it.
