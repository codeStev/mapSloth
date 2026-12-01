#!/usr/bin/env bash
# Builds MapSloth-<version>-x86_64.AppImage in target/dist.
#
# The binary links only fontconfig (and glibc); OpenGL, X11, Wayland and
# xkbcommon are loaded from the system at run time, so the AppImage holds
# just the binary, the desktop file, the icon and the license texts
# (LICENSE, LICENSE-MIT and the dependencies' THIRD-PARTY-LICENSES.html from
# target/dist, made by packaging/third-party-licenses.sh if it's missing;
# ADR-0057). Build it on the oldest distribution it should run on (CI:
# Ubuntu 22.04, glibc 2.35).
#
# Usage: packaging/linux/build-appimage.sh [--no-build]
set -euo pipefail

# Pinned tool (static runtime included); its checksum is checked below.
APPIMAGETOOL_VERSION=1.9.0
APPIMAGETOOL_SHA256=46fdd785094c7f6e545b61afcfb0f3d98d8eab243f644b4b17698c01d06083d1

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"

version=$(cargo metadata --no-deps --format-version 1 \
  | python3 -c 'import json,sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"]=="mapsloth-app"))')

if [[ "${1:-}" != "--no-build" ]]; then
  cargo build --release --locked -p mapsloth-app
fi

notices=target/dist/THIRD-PARTY-LICENSES.html
if [[ ! -f "$notices" ]]; then
  packaging/third-party-licenses.sh
fi

tool="target/tools/appimagetool-$APPIMAGETOOL_VERSION-x86_64.AppImage"
if [[ ! -x "$tool" ]]; then
  mkdir -p target/tools
  curl -fsSL -o "$tool" \
    "https://github.com/AppImage/appimagetool/releases/download/$APPIMAGETOOL_VERSION/appimagetool-x86_64.AppImage"
  chmod +x "$tool"
fi
echo "$APPIMAGETOOL_SHA256  $tool" | sha256sum --check --quiet

appdir=target/appimage/MapSloth.AppDir
rm -rf "$appdir"
mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" \
  "$appdir/usr/share/icons/hicolor/256x256/apps" "$appdir/usr/share/icons/hicolor/scalable/apps"
install -m 755 target/release/mapsloth-app "$appdir/usr/bin/mapsloth"
strip "$appdir/usr/bin/mapsloth"
install -m 644 packaging/linux/mapsloth.desktop "$appdir/usr/share/applications/"
install -m 644 packaging/icons/mapsloth-256.png "$appdir/usr/share/icons/hicolor/256x256/apps/mapsloth.png"
install -m 644 packaging/icons/mapsloth.svg "$appdir/usr/share/icons/hicolor/scalable/apps/mapsloth.svg"
install -d "$appdir/usr/share/doc/mapsloth"
install -m 644 LICENSE LICENSE-MIT "$notices" "$appdir/usr/share/doc/mapsloth/"
ln -s usr/share/applications/mapsloth.desktop "$appdir/mapsloth.desktop"
ln -s usr/share/icons/hicolor/256x256/apps/mapsloth.png "$appdir/mapsloth.png"
ln -s usr/bin/mapsloth "$appdir/AppRun"

mkdir -p target/dist
out="target/dist/MapSloth-$version-x86_64.AppImage"
# Extract-and-run: works without FUSE (CI runners, containers).
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream "$appdir" "$out"
echo "$out"
