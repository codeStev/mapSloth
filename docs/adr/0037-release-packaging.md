# 0037. Release packages and publishing

- Status: Accepted (accepted by the project owner on 2026-11-13, after it had been implemented)
- Date: 2026-11-11

## Context
M7 needs installable builds for Linux and Windows ([0013](0013-mvp-scope-and-platforms.md)) and a way to publish them. The release binary links only fontconfig and glibc; OpenGL, X11, Wayland and xkbcommon are loaded from the system at run time. Releases follow gitflow ([0012](0012-gitflow-branching.md)): `release/X.Y.Z` is merged into `main` and tagged `vX.Y.Z`.

## Considered Options
- **Linux:** AppImage (one file, runs on most distributions), Flatpak (sandbox, needs a runtime and a repository), distribution packages (one per distribution).
- **Windows:** MSI via WiX (`cargo-wix`; the WiX toolset is no longer on GitHub's Windows images), a zip with the `.exe`.
- **Publishing:** a release workflow on tags using the preinstalled `gh` CLI, or a third-party release action.

## Decision
- **Linux: an AppImage** built by `packaging/linux/build-appimage.sh` with a pinned `appimagetool` (download checked against its SHA-256). It holds the stripped binary, a desktop file and the icon, and no system libraries; it is built on Ubuntu 22.04 so it runs on glibc 2.35 and newer.
- **Windows: a zip** with `MapSloth.exe`, the README and the user guide. Release builds use the Windows GUI subsystem (no console window); startup errors show in a dialog. An MSI and an icon in the `.exe` follow later.
- **Publishing:** `.github/workflows/release.yml` runs on tags `vX.Y.Z`: it checks the tag against the workspace version, builds both packages, and creates the GitHub release with both files and `SHA256SUMS` via `gh` (0.x versions as pre-releases). Started by hand it only builds the packages as workflow artifacts, to try them before tagging.

## Consequences
- No new crate dependencies; `appimagetool` is build tooling, pinned by version and checksum.
- The AppImage relies on the system's fontconfig, OpenGL and X11/Wayland libraries, which every desktop has.
- Windows users unzip and run the `.exe`; without an installer there is no Start menu entry or file association yet.
