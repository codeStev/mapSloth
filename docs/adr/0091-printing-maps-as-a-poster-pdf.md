# 0091. Printing maps as a poster PDF

- Status: Proposed (agreed with the project owner on 2026-12-16; accepted when merged into `develop`)
- Date: 2026-12-16
- Amends: [0054](0054-where-pixels-may-appear.md) (adds paper millimetres as a unit of their own, like pixels)

## Context and problem statement

Players at the table want the map on paper, under their miniatures: one square per inch, often as large as A0. Home printers print A4 or Letter, so a large map has to be split into sheets that are glued together. The project owner wants to be flexible: pick the **result size** (with a suggestion that fits the map) (the glued poster, e.g. A0) and the **piece size** (what the printer prints, e.g. A4), with room to glue, numbered edges telling which edges belong together, a double-sided print with one map per side, several levels on one side when they fit, a proper preview of how the pieces look joined, and **overlays**: upper levels and roofs printed as lift-off pieces that cover only what they have to.

MapSloth already bakes maps on the CPU ([0027](0027-cpu-baking-and-exporters.md)), but only whole levels, at most 16384 px a side. An A0 poster at 300 dpi is about 9900 × 14000 px (560 MB as RGBA), and a poster of several levels bigger still. MCP close-ups already bake only an area of the map ([0038](0038-mcp-server-plugin.md) follow-up: `framed`/`crop` in `mapsloth-mcp`).

## Considered options

- **Output:** (a) a PDF the user prints from any PDF viewer; (b) printing directly through the system (CUPS/`lp`, the Windows print spooler). Slint and `rfd` have no print dialog, and direct printing differs per platform; every PDF viewer prints reliably and shows the printer's own options (duplex, paper). (a) chosen; direct printing may follow.
- **Scale:** (a) fit the map into the result size; (b) a fixed scale, one square per inch. The poster is for miniatures, so (b) is the rule; the result size is the paper the maps are laid on.
- **Joining:** (a) sheets overlap: the image runs on into a glue strip that the neighbouring sheet covers; (b) sheets meet edge to edge with fold-under glue tabs. (a) is easier to line up (the image itself shows where) and the usual poster method; chosen.

## Decision

### Output and scale
- **File → Print…** writes a **PDF**: one page per sheet at its true paper size, meant to be printed at 100 % ("actual size"). No direct printing for now.
- **One grid cell is 25.4 mm (1 inch)** on paper, always. The bake's pixels per cell are therefore the print resolution in dpi: 150, 200 or **300** (default).
- Paper sizes are in **millimetres**. Millimetres exist only in `application::print`, the print writers (`PrintWriter` implementations) and the print preview in the UI adapter, the way pixels are confined by [0054](0054-where-pixels-may-appear.md); the scene stays in grid units. The pixel/unit rule in `CLAUDE.md` and `docs/architecture/overview.md` says so too.

### What goes on the paper
- **Result size**: **suggested** by default: the smallest size of the piece's family (A5–A0 for A pieces; Letter, Tabloid, ANSI C–E for US pieces) on which the chosen levels fit, both sides; beyond the largest, a custom size rounded up to whole centimetres. A map that doesn't fill A0 isn't printed on A0. The user can choose instead: ISO A0–A5, US Letter, Legal, Tabloid, ANSI C–E, or custom (mm or inches); orientation auto, portrait or landscape. Print mode shows which size was suggested.
- **Which levels**: only the levels ticked for each side are printed.
- **Together or separately**: the chosen levels go **together** on one poster (per side), or **separately**, one poster per level, each with its own suggested size, sheets and cover page (double-sided: the *n*th back level behind the *n*th front one). Sheet labels then start with the poster's number (`2-C3`), and each cover says "poster 2 of 3".
- **Sides**: a front, and optionally a **back** (double-sided printing). Each side holds one or more **levels**: of the open map, or of **another map file**, read for printing only through the `SceneRepository` port (wired in `mapsloth-app`; the UI adapter reads no files itself), so it doesn't become the open document.
- A side's levels are **arranged automatically** on the result area: largest first, in rows, 1 inch apart, turned by 90° when that fits better (can be switched off), each with its name below it. If they don't fit, the dialog says how large the poster would have to be (e.g. "Ground floor is 52 × 40 squares = 1321 × 1016 mm, larger than A0") and offers the next size up. Arranging them by hand comes later.
- Each level is printed as a **clean player copy**: without GM layers, darkness or lighting, notes or editor marks; the grid can be switched on or off (on by default).

### Black and white
- **Colour**: *colour* (default), *greyscale* or *greyscale, ink saving*. Plain greyscale merges colours of equal brightness (red blood on green grass), so the greyscale modes keep brightness and add a share of each level's main colour contrast (the principal axis of its colours apart from brightness, turned so light stays light), then stretch the tones (by at most 2.5×) between 25 % grey and nearly white, so black lines (grid, walls) stay visible on the darkest tone. Tones are measured once per level from a small whole-level bake, never per sheet, so neighbouring sheets match at their seams. *Ink saving* keeps the darkest tone at 45 % grey, so a dark dungeon isn't a black slab; lines stay black.
- **Walls as lines** (any colour mode): walls that block movement are drawn as clear black lines with a thin white casing over their art, doors and windows as thin lines across their opening; secret doors as wall (players mustn't see them), broken doors and breaches open.
- Greyscale map parts are embedded as grey images (`DeviceGray`): smaller files, and most printers then print them with black ink only.

### Sheets
- **Piece size**: A4, A3, Letter, Legal or custom; orientation auto (whichever needs fewer sheets) or fixed; **printer margin** (default 5 mm) that the printer can't print on; **overlap** (default 10 mm).
- The sheet grid starts at the result's top left corner; columns are lettered, rows numbered (**C2**). Sheets with nothing printed on them are left out (double-sided: only if both sides are empty).
- **Single-sided**: a sheet's right and bottom overlap strips are **glue strips** (image printed, lightly hatched, "glue"); the next sheet covers them. A sheet's left and top edges (from the second column and row on) carry a **dashed cut line** with ✂; the poster's outer edges get cut lines too.
- **Seam numbers**: every edge between two sheets gets its own number; both sheets show it at that edge, so 1 is glued to 1 and 2 to 2. On the sheet with the glue strip the number is printed large inside the strip, which ends up hidden; on the sheet that is cut it is printed in the margin next to the cut line with an arrow towards the edge, and falls away when cut. The user guide says to lay the sheets out by their numbers first, then cut and glue one seam at a time.
- Every sheet shows its **label** (e.g. C2) in a hidden strip. The printer can't print in its margin, so the only paper that is cut off is the **bleed**: it is **6 mm**, and a cut side's marks (seam number, label) are printed there, 1.5 mm clear of the cut line. Neighbour hints, a small position map and alignment ticks were considered but have no hidden place to go; the image itself, the grid, the seam numbers and the cover diagram are what sheets are lined up by.
- **Nothing but the map stays visible on the glued poster.** Every mark (seam numbers, glue hatching, labels, cut lines) lies only where the paper is **cut off** (outside a cut line, 1.5 mm away from it; cut lines themselves lie right outside it) or **covered** (a glue strip and the paper margin beyond it, under the neighbouring sheet). Marks in a glue strip keep **3 mm** from its covered edge, so a sheet glued a little off doesn't uncover them. A test checks this for every mark of every page, single- and double-sided, also as a property test over random sizes, margins and overlaps. Texts are never turned; they shrink to fit their strip.

### Double-sided
- Pages come in pairs (front, back). Seen from behind, columns are mirrored: the back of the sheet in column *c* shows the back's column *N − 1 − c*. A **flip** setting (long edge / short edge, as set in the printer dialog) decides how back pages are turned.
- From behind, the other sheet of each seam lies on top, so **both edges of every seam are cut**; the glue goes between one sheet's front strip and the other's back strip, both hidden, and the seam number goes into each of them.
- Front and back never line up exactly (duplex printers shift by 1–3 mm), so the image has **6 mm bleed** past every cut line on both sides (see above), and the back can be **offset** (x/y in mm) to correct a printer that is always off.
- The cover page's back is a **duplex test** (crosses on both sides, read against the light), which also keeps the pages paired.

### Overlays
- A level can be printed **as an overlay over** another level, and a level's **roof** (its Overhead layers) as an overlay over the level itself; the level under a roof overlay is then printed without its Overhead layers. Overlays lie on the printed poster and are lifted off in play.
- An overlay covers **everything drawn** on it (its drawn area, as for Foundry surfaces: `bake::drawn_shapes`), not only where it differs from the level below. Every separate area becomes its own **piece**, its outline smoothed into a **cut line** that scissors can follow, with 1 mm bleed outside it; small holes are filled, large ones (atrium, stairwell) cut out.
- Pieces smaller than a sheet are **packed** onto as few sheets as possible (turned by 90° when it helps); larger pieces are split like the poster (glue strips, cut lines, seam numbers), printing only the sheets the piece touches.
- Each piece's cut-off margin names it and where it goes ("Upper floor, piece 2, over Ground floor at column 14, row 6"); its grid continues the base level's. The cover page shows the base levels with every overlay's outline, number and stacking order (ground floor, 1st floor, 2nd floor, roof).
- The rule that nothing but the map stays visible holds for overlays too: every mark lies outside the piece's cut line, which runs along its outline (dashed, 0.25 mm). Small pieces carry their name and place above them ("Roof 2" / "on Tavern at 14 right, 6 down": squares from the base level's top left corner); sheets of a split piece are labelled `O1.2-A1` (overlay 1, piece 2), and the overlay's cover explains both. Pieces aren't turned, so their grid lines up with the base level's.
- On overlays the grid is drawn only where they have art, so it doesn't run on across the paper around their pieces.

### Cover page
An assembly diagram of the whole poster (both sides when double-sided) with sheet labels and seam numbers, the settings used, "Print at 100 % / actual size, not *fit to page*", a **100 mm bar and a 1-inch square** to check the scale before printing every sheet, and for double-sided posters a paper hint (120–160 g/m², so the back doesn't show through).

### Structure
- **`application::print`** (pure, no UI, no PDF) turns the settings into a **page model**: the arrangement of levels on each side, the sheet grid, the duplex mirroring, the seam numbers, the overlay pieces and their packing, and per page the baked areas to place (where, at what size, clipped to what) plus the marks as vector shapes (lines, dashes, hatching, text).
- **Baking by area**: each sheet bakes only the part of each level it shows (plus a cell around it, cropped), never the whole poster, so memory stays at one sheet and the result size has no limit. The cut-and-crop of MCP close-ups moves from `mapsloth-mcp` into `application::bake` (`bake_area`) and serves both. A test checks that a sheet's bake equals the same part cut from a whole bake (no seams).
- A **`PrintWriter` plugin trait** in `mapsloth-plugin-api` takes the page model, like `Exporter` takes `LevelBake` ([0007](0007-plugin-traits-from-day-one.md): output formats are plugin traits, used by the built-in ones, so the API is tried before it is frozen; a mod could add e.g. an SVG cut file for a cutting plotter). Implementors are named `*PrintWriter` (`naming.adl`). The built-in **`PdfPrintWriter`** lives in the adapter **`mapsloth-export-pdf`** ([0092](0092-pdf-writer-for-print-pdfs.md)) and reaches the UI as an injected `Arc<dyn PrintWriter>` from the composition root, as exporters do. The print preview draws the same page model ([0093](0093-print-mode-with-a-preview.md)), so what is shown is what is printed.
- Text in the PDF uses the standard Helvetica font (no font embedded), so it covers Latin-1 (e.g. umlauts in level names); other characters print as “?”.

## Consequences

- Large posters of any size can be printed on any printer, at true miniature scale, also double-sided with two maps.
- The PDF has to be printed at 100 %; the cover page's calibration bar shows mistakes before every sheet is printed.
- Two adapters draw the page model (PDF, preview); the model stays the single source.
- Maps whose squares aren't meant as 1 inch (e.g. a world map) can't be printed to a chosen size yet; *fit to size* could be added as an option later.
- Architecture rules, each ADL change with its rules file, fixture and `cargo xtask gen` in the same commit:
  - `hexagonal.adl`: `mapsloth_export_pdf` joins `Adapters`.
  - `external-libraries.adl`: it joins `ExportAdapters` (it encodes JPEGs with `image`); a new `LIBRARY Pdf AS pdf_writer` with `ASSERT(only PdfAdapter DEPENDS ON Pdf)`, so the core can't use it.
  - `naming.adl`: `COMPONENT PrintWriter` with `ASSERT(CLASSES that implement PrintWriter are named *PrintWriter)`.
  - `deny.toml`: the crate's licence exception, `mapsloth-export-pdf` wrapped by `mapsloth-app` only, `pdf-writer` by `mapsloth-export-pdf` only.
- Tests: `application::print` unit tests (incl. the visibility rule and duplex alignment), the area-bake seam test, a golden file of a small PDF (`assert_golden`, ADR-0010), window tests of print mode (ADR-0087).
- Docs: `overview.md` (crate, `PrintWriter` in the port table, the unit rule), the user guide (printing, assembling, Ctrl+P).
- Follow-ups: arranging levels by hand in the preview, direct printing, an MCP `print_map` tool, ink saving, fit to size.
