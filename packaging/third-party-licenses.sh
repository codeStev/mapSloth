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
# The fonts sloth-ui bundles aren't crates: append their OFL texts (ADR-0061).
python3 - target/dist/THIRD-PARTY-LICENSES.html crates/sloth-ui/ui/fonts <<'PY'
import html, pathlib, sys
page, fonts = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
licences = sorted(fonts.glob("*-OFL.txt"))
if not licences:
    sys.exit("no font licences in " + str(fonts))
parts = ['<section id="fonts"><h2>Fonts</h2>',
         "<p>Bundled with the app, unmodified, under the SIL Open Font License 1.1.</p>"]
for lic in licences:
    family = lic.name.removesuffix("-OFL.txt")
    files = ", ".join(sorted(f.name for f in fonts.glob(family + "-*.ttf")))
    parts.append(f'<h3>{html.escape(family)}</h3><p>{html.escape(files)}</p>'
                 f'<pre class="license-text">{html.escape(lic.read_text())}</pre>')
parts.append("</section>")
text = page.read_text()
if "</main>" not in text:
    sys.exit("THIRD-PARTY-LICENSES.html: no </main> to append the fonts to")
page.write_text(text.replace("</main>", "\n".join(parts) + "\n</main>", 1))
PY
echo target/dist/THIRD-PARTY-LICENSES.html
