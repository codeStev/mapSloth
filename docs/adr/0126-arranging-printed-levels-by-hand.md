# 0126. Arranging printed levels by hand

- Status: Proposed
- Date: 2026-12-25
- Amends: [0093](0093-print-mode-with-a-preview.md) (its follow-up: dragging levels in the *Joined* view), [0094](0094-print-layout-uses-fewer-sheets.md) (automatic arrangement stays the default)

## Context
The print layout arranges levels for the fewest sheets (ADR-0094). Sometimes another arrangement is wanted: a level that starts at a sheet's edge so no seam runs through its main hall, two floors side by side in a set order, free room on the poster for notes.

## Decision
- **Dragging in the *Joined* preview** moves a level on its side of the poster, *Turn* turns it by 90° about its middle. *Arrange automatically* goes back to the automatic layout. Both UIs do this the same way.
- **It starts from the automatic layout.** From the first change on, every level of every poster stays where it is, and the posters keep their size and scale, so nothing else jumps about. The sheets are cut anew for where the levels lie; sheets that show nothing are still left out.
- **`application::print::by_hand`** holds this (`ByHand`: size, scale and places per poster; `PrintJob::by_hand`). It decides where a level may go:
  - It stays on the poster, and off other levels. A move that would lay it on another one is refused and says so.
  - Near a sheet's edge, another level's edge, or an inch beside another level it is drawn onto that line.
- **The session keeps the arrangement** while print mode's levels and poster stay the same. Another choice of levels, poster size, scale or grouping arranges anew. It isn't saved, neither in the map nor in the settings: it belongs to one print.
- The preview's pages carry the places (`Composed::places`, in mm), so the UIs draw handles and send intents (`MovePrintLevel`, `TurnPrintLevel`, `ArrangePrintLevels`) and decide nothing.

## Consequences
- An arrangement by hand may need more sheets than the automatic one; the panel's foot shows how many while arranging.
- Every move makes the preview anew, as any other change of the settings does.
- Overlay pieces are still packed automatically.
