#!/usr/bin/env bash
# Writes the license texts of every crate the app binary contains to
# target/dist/THIRD-PARTY-LICENSES.html (ADR-0057). Their licenses require
# shipping them with every build. Needs cargo-about (see about.toml).
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
mkdir -p target/dist
cargo about generate --locked --fail -c about.toml -m crates/mapsloth-app/Cargo.toml \
  -o target/dist/THIRD-PARTY-LICENSES.html about.hbs
echo target/dist/THIRD-PARTY-LICENSES.html
