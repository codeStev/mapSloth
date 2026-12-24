#!/usr/bin/env bash
# Writes the licence notices of everything the Android app contains, the
# Rust crates and the Gradle dependencies, to
# android/app/build/notices/licenses.txt (ADR-0057, ADR-0102). The app
# packs that file and shows it under About; release builds fail without
# it. Needs cargo-about (see about.toml) and the Android SDK.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
out=android/app/build/notices
mkdir -p "$out"
crates=$(mktemp)
trap 'rm -f "$crates"' EXIT
cargo about generate --locked --fail --target aarch64-linux-android \
  -c about.toml -m crates/mapsloth-android/Cargo.toml \
  -o "$crates" about-android.hbs
(cd android && ./gradlew -q :app:generateLicenseReport)
{
  echo "Rust libraries"
  echo
  cat "$crates"
  echo "Android libraries"
  echo
  cat android/app/build/reports/dependency-license/THIRD-PARTY-NOTICES.txt
} > "$out/licenses.txt"
echo "$out/licenses.txt"
