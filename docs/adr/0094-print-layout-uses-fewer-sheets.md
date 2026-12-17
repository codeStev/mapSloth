# 0094. Print layout uses fewer sheets

- Status: Accepted
- Date: 2026-12-17
- Amends: [0091](0091-printing-maps-as-a-poster-pdf.md) (how levels are arranged and how overlay pieces are packed)

## Context
ADR-0091's layout picks the smallest result paper on which the levels fit, then the arrangement with the fewest turns. Paper is spent on **sheets**, not on the nominal result size. The layout never counts sheets:
- Two small levels laid side by side can just cross a cut line and need two sheets where one would do.
- A level's 10 mm name strip counted as part of the level. It could add a whole row of sheets on its own.
- Overlay pieces were packed per overlay, row after row without going back to fill gaps. They were always on upright sheets and never turned. Every overlay had its own cover page.

ADR-0091 also contradicts itself on overlay pieces. It says they are "turned by 90° when it helps" and also "Pieces aren't turned".

## Decision
- **Levels are arranged for the fewest sheets.** For every allowed result paper and turn, each combination of level turns is tried (as before: all of them up to 10 turnable levels) and the printed sheets are counted (`sheets::sheet_count`, the same rule as `sheet_grid` without building seams). The front is chosen first, then the back that adds the fewest sheets behind it.
- **Ties** are broken in this order:
  1. the arrangement that keeps every level's name below it;
  2. fewer turns;
  3. the smaller result paper (upright when equal).

  The suggested result size is therefore no longer simply the smallest paper that fits. A larger paper wins only when it saves sheets.
- **Names don't add to a level's height.** A name lies in the inch-wide gap below its level, or above it when only that shows on a printed sheet (never above the first row). Room below the last row is left only when leaving it out saves no sheet. A name that would only show on a sheet that isn't printed is left off the poster. The cover's assembly diagram still names every level.
- **Overlay pieces:**
  - **Shared sheets:** small pieces of all overlays are packed together onto shared sheets.
  - **Packing:** tallest first, each into the first page and row it fits (first-fit), opening a new row and then a new page only when none holds it.
  - **Turning:** a piece is turned by 90° clockwise where only that fits, including a piece that would otherwise be split. Its label then ends in "(turned)". This supersedes ADR-0091's "Pieces aren't turned". A turned piece's grid still lines up once it is turned back and laid on its level.
  - **Sheet orientation:** with automatic piece orientation, sheets lie on their side when that needs fewer of them.
  - **Large pieces** are split as before.
- **One cover for all overlays:** the instructions once, then each overlay's diagram (title, base level, numbered outlines). One, two or four diagrams go on a page: the fewest cover pages on which each diagram's longer side stays at least 80 mm, then the largest diagrams. `PageKind::OverlayCover(n)` counts cover pages.

## Consequences
- The same maps print on fewer sheets, never on more. A property test checks this against the old choice.
- Choosing a layout counts sheets for every candidate. That is about 12 ms for ten levels on both sides, fast enough to update while typing.
- The suggested size may be larger than the smallest that fits, and a level's name may sit above it or only on the cover.
- Overlay sheets mix pieces of different overlays. Each piece's label names its overlay and where it goes, so they stay told apart.
- Arranging levels by hand (ADR-0093's follow-up) is still to come. It would start from this layout.
