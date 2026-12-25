# 0125. Printing at another scale

- Status: Proposed
- Date: 2026-12-24
- Amends: [0091](0091-printing-maps-as-a-poster-pdf.md) (one square is one inch)

## Context
ADR-0091 prints every map at one inch a square, so miniatures fit. Many maps aren't meant for miniatures: a region, a dungeon overview for the GM, a handout. At one inch a square, a 60 × 40 map takes dozens of sheets. Printing the PDF with "fit to page" doesn't help, because the poster is already split.

## Decision
- **`PrintSettings::scale`** says how large a square is printed:
  - `Scale::Cell(mm)`: a fixed size, one inch by default.
  - `Scale::Fit`: as large as the chosen poster size holds, between 1 and 100 mm a square. With the *Suggested* poster size, that is one sheet of the chosen paper within its margins and cut lines.
- **Fitting** searches for the largest square at which the front's and the back's levels are both arranged on the paper, trying the paper upright and on its side unless the user chose. The gap between levels stays an inch, and with names switched on their room is kept free. The result is rounded down to a hundredth of a millimetre.
- **One scale per poster.** Front and back share it, so they still lie on top of each other. With one poster per level, each is fitted on its own.
- **Overlays take the scale of the level they lie on** (`OverlayLevel::base`), also through another overlay. If that level isn't printed, they take the first poster's.
- **The scale is part of the page model**: a map part's cells and millimetres give it (`MapImage::cell`). The baker works out its pixels per square from it, so *Detail* stays dots per inch on paper. Grid and wall lines keep their width in millimetres.
- The panel's foot and the cover page say how large a square is. The cover's calibration bar and inch square stay as they are: they check the printer, not the map.

## Consequences
- A map can be printed on a single sheet, or fill an A1 exactly.
- Cut lines, glue strips and marks don't scale: they are for the hands that cut and glue.
- At a very small scale the grid can cover much of the map; it can be switched off.
- The preview bakes each level once at its own resolution, so its grid and wall lines are only roughly as thick as on paper when the scale isn't an inch.
