#!/usr/bin/env bash
# Publishes a debug APK of develop or a feature branch on the public
# pre-release `test-builds`, where the Android app finds it (ADR-0115,
# ADR-0121). Kept are develop's newest five, and the newest of each of the
# five feature branches built last, as long as the branch exists. Needs
# `gh` with write access to the repository's contents.
# Usage: publish-test-build.sh <apk> <commit> <branch>
set -euo pipefail
cd "$(dirname "$0")/.."
apk=$1
commit=$2
branch=$3
tag=test-builds
keep=5

# A branch as file names have it: feature/Map_Layers is map-layers; develop
# has none.
slug() {
  [ "$1" = develop ] || printf '%s' "${1#feature/}" | tr '[:upper:]' '[:lower:]' |
    sed -E 's/[^a-z0-9]+/-/g; s/^-+//; s/-+$//' | cut -c1-60
}

version=$(grep -m1 '^version = ' Cargo.toml | cut -d'"' -f2)
name=$(slug "$branch")
# The app reads version, branch and commit from the name (PublishedBuilds.kt).
name="MapSloth-Test-$version-${name:+$name-}${commit:0:7}-android-arm64.apk"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cp "$apk" "$dir/$name"

if ! gh release view "$tag" >/dev/null 2>&1; then
  gh release create "$tag" --target "$commit" --prerelease --latest=false \
    --title "Test builds (Android)" --notes ""
fi
gh release edit "$tag" --notes "Unreleased builds for Android tablets: the newest $keep of \`develop\` and the newest of up to $keep feature branches (the branch is in the file name). They install as **MapSloth Test** beside a release. The commit each was built from is in its file name; the tag stays at the first one. Not tested by hand, and signed with a public key: install them only from here."
gh release upload "$tag" "$dir/$name" --clobber

# What goes, newest first: `seen` counts develop's builds, `branches` holds
# the feature branches that have theirs.
alive=" $(git ls-remote --heads origin 'refs/heads/feature/*' | while read -r _ ref; do slug "${ref#refs/heads/}"; echo; done | tr '\n' ' ') "
seen=0
branches=" "
gh release view "$tag" --json assets \
  --jq '[.assets[] | select(.name | startswith("MapSloth-Test-"))] | sort_by(.createdAt) | reverse | .[].name' |
  while read -r file; do
    of=$(sed -E 's/^MapSloth-Test-[0-9.]+-(.*)[0-9a-f]{7}-android-arm64\.apk$/\1/; s/-$//' <<<"$file")
    if [ -z "$of" ]; then
      seen=$((seen + 1))
      [ "$seen" -gt "$keep" ] || continue
    elif [[ $alive == *" $of "* && $branches != *" $of "* && $(wc -w <<<"$branches") -lt $keep ]]; then
      branches+="$of "
      continue
    fi
    # Another branch's job may have removed it just now.
    gh release delete-asset "$tag" "$file" --yes </dev/null || echo "$file is gone already"
  done
