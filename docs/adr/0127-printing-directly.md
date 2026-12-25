# 0127. Printing directly

- Status: Proposed
- Date: 2026-12-25
- Amends: [0091](0091-printing-maps-as-a-poster-pdf.md), [0093](0093-print-mode-with-a-preview.md) (its follow-up: direct printing), [0097](0097-android-tablets-with-a-native-compose-ui.md) (printing on Android without saving first)

## Context
Print mode writes a PDF, which then has to be opened and printed elsewhere, at 100 %, on the right paper, with the right duplex setting. Each is easy to get wrong, and each ruins the poster. Android could print a saved PDF through its print dialog; the desktop could not print at all.

## Considered Options (desktop)
- **CUPS' commands** (`lpstat`, `lp`): on practically every Linux desktop, print PDFs as they are, take paper, sides and scaling as options. No dependency.
- **The desktop portal's print dialog**: a real dialog, but it needs a D-Bus library and a window handle, and the user sets scaling and paper again by hand.
- **Windows' printing API**: takes no PDFs; the pages would have to be drawn or sent as large bitmaps through a further dependency. Windows' `print` verb depends on the PDF application and its scaling.
- **Opening the PDF in the system's viewer**: works everywhere, the user prints from there.

## Decision
- **Print** in print mode writes the PDF into a folder of the app's own and hands it over (`Intent::PrintNow`, `Event::PrintReady` with a `PrintFile`: file, paper, sides). *Save PDF…* stays.
- **Desktop:** a menu beside *Print* lists the system's printers, the default one chosen, and *PDF viewer*.
  - A printer gets the PDF through `lp` with `print-scaling=none`, the paper chosen under *Pieces* and the sides as print mode has them.
  - *PDF viewer* opens the PDF. It is the only entry on Windows and where CUPS is missing.
  - The commands run in the background from the UI adapter, as for showing files ([0095](0095-showing-where-assets-are-stored.md)).
- **Android:** *Print…* opens the system's print dialog at once, with the paper and the duplex mode set. Printing a saved PDF stays possible.
- **A double-sided print alternates front and back throughout.** One-sided pages in it (overlays, a poster without a back) get a blank back. Before, printing the whole PDF double-sided put two overlay sheets on one paper.
- The file stays in the folder until the next print of the same map: the printer's queue or the viewer may still read it.

## Consequences
- On Linux a print comes out at its actual size without any setting to remember. A printer that can't print to the edges it says it can is still found by the cover page's calibration bar.
- On Windows the user still sets 100 % in the PDF application; the status line says so.
- Double-sided PDFs with overlays have more pages (blank backs), but need no more paper.
- The print folder can hold large files: `~/.cache/mapsloth/print` on Linux, the user's temporary folder on Windows, the app's own files on Android.
