#!/usr/bin/env bash
# Publishes a debug APK of develop on the public pre-release `test-builds`,
# where the Android app finds it (ADR-0115), and removes all but the newest
# five. Needs `gh` with write access to the repository's contents.
# Usage: publish-test-build.sh <apk> <commit>
set -euo pipefail
cd "$(dirname "$0")/.."
apk=$1
commit=$2
tag=test-builds
keep=5
version=$(grep -m1 '^version = ' Cargo.toml | cut -d'"' -f2)
# The app reads version and commit from the name (PublishedBuilds.kt).
name="MapSloth-Test-$version-${commit:0:7}-android-arm64.apk"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cp "$apk" "$dir/$name"

if ! gh release view "$tag" >/dev/null 2>&1; then
  gh release create "$tag" --target "$commit" --prerelease --latest=false \
    --title "Test builds (Android)" \
    --notes "Unreleased builds of \`develop\` for Android tablets, the newest $keep. They install as **MapSloth Test** beside a release. The commit each was built from is in its file name; the tag stays at the first one. Not tested by hand, and signed with a public key: install them only from here."
fi
gh release upload "$tag" "$dir/$name" --clobber
gh release view "$tag" --json assets \
  --jq "[.assets[] | select(.name | startswith(\"MapSloth-Test-\"))] | sort_by(.createdAt) | reverse | .[$keep:][].name" |
  while read -r old; do gh release delete-asset "$tag" "$old" --yes; done
