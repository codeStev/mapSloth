# 0093. Print mode with a preview

- Status: Proposed (agreed with the project owner on 2026-12-16; accepted when merged into `develop`)
- Date: 2026-12-16
- Amends: [0059](0059-workbench-desktop-layout.md) (in print mode the left dock shows the print settings instead of the tools; still no floating windows)

## Context
Printing a poster ([0091](0091-printing-maps-as-a-poster-pdf.md)) has many settings (result and piece size, sides, levels, margins, overlap, duplex), and their effect — where the cuts run through the maps, how many sheets, what each sheet looks like — is only clear when seen. The project owner wants a proper preview of how the pieces look joined. The workbench layout ([0059](0059-workbench-desktop-layout.md)) has no floating windows, and a dialog is too small to preview an A0 poster.

## Decision
- **File → Print…** (Ctrl+P) switches to a **print mode**: the map area shows the print preview, the left dock shows the print settings in place of the tools, the other docks stay. *Back to map* or Esc leaves it; the print settings are kept in the app's settings (`settings.json`) for the next print.
- The preview has three views:
  - **Assembled**: the finished poster to scale, with the sheet seams drawn faintly, seam numbers, and the sheet's label on hover.
  - **Sheets**: every page as it is printed: margins, cut lines, glue strips, seam numbers, bleed, cover page.
  - **Front / Back** (double-sided): the back seen from behind (what you will see) or as printed (mirrored order).
- The preview shows the print's **colours as printed**: its images come from the same print baker with the same look (colour, greyscale or ink saving, grid, walls as lines), only at a lower resolution, and a level's grey tones are measured on the same small whole-level bake either way, so the preview's greys are the PDF's. Changing the colour mode re-bakes the preview.
- The sheet count, poster size and fit messages update while typing; the preview images are baked in the background at low resolution, the PDF at full resolution, with progress, as exports are.
- The UI adapter draws the **page model** from `application::print` (images, vector marks, texts) with Slint elements; it decides nothing itself. It gets the print writer as an injected `Arc<dyn PrintWriter>` and reads another map file through the `SceneRepository` port, never directly.
- Print settings are saved through the `SettingsStore` (`application::settings`).
- Window tests (ADR-0087): entering and leaving print mode, a changed setting updating the sheet count.

## Consequences
- What is shown is what the PDF holds: both come from one page model.
- The preview's font (Inter) differs slightly from the PDF's Helvetica; sizes and positions are the same.
- Print mode is a new state of the main window, not a tool: tool shortcuts are off while it is shown.
- Later: dragging levels in the *Assembled* view to arrange them by hand.
