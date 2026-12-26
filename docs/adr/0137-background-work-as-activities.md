# 0137. Background work is shown as activities

- Status: Proposed
- Date: 2026-12-26
- Refines: [0098](0098-a-session-layer-shared-by-the-uis.md) (view state and events), [0059](0059-workbench-desktop-layout.md) (what the status bar holds), [0130](0130-android-phones-in-landscape.md) (the bar on phones)

## Context
Imports, exports, prints, pack writing, mod installs and sending to Foundry run in the background. They told their progress and result in the status line, the place the tools use too: the next tool hint wiped "Exported to …", and a tool's hint was wiped by progress. On a phone the status shows for six seconds. Nothing but an import showed how far it was, nothing could be stopped, and a failure opened a dialog in the middle of whatever the user was doing, with no way to try again but to start over.

## Considered Options
1. **A place of its own for running work, fed by the session.**
2. Notes that pop up over the map (toasts, snackbars): they cover the map, go away by themselves, and need rules for several at once.
3. A progress dialog: honest, but blocks drawing for work that doesn't need it.
4. Only fix the status line (results stay until the next click): hints and results still fight for one line, and there is no room for progress or buttons.

## Decision
Option 1.
- The session keeps a list of `Activity`: title ("Export: Old mill"), text, share, state (`Running`, `Stopping`, `Done`, `Failed`, `Stopped`), the files written, and whether it can be stopped or tried again. Every job goes through `Session::begin` and its `Task`; a `Task` dropped without a result counts as failed, so a crashed job doesn't run forever. The last six finished ones stay, for the session only.
- `ActivitySummary` is the one line for it: what runs with its percentage, "2 running", else how the last one went. A result is `fresh` until the list was opened.
- The desktop shows it in the status bar with the list above it, Android in the top bar (a phone only as a mark: a ring, a tick, a warning sign). Both offer *Cancel*, *Try again*, *Clear*, and pass the files on: *Show in folder* on the desktop, *Share…* and *Print…* on Android.
- The status line belongs to the tools: hints and what an edit did.
- A failed job is a red activity, no dialog. Dialogs stay where one is open in front of the work anyway: the pack builder and the mod manager. Android's *Exported* dialog and `Event::Exported` are gone.
- Stopping is cooperative: progress callbacks return `Result<(), Cancelled>` (`application::progress`), through the ports and plugin traits (`AssetLibrary::import`, `PackBuilder`, `PrintWriter`, `VttLink::send`, `PackageJob`, `ExportJob`). Between those calls work goes on, so *Cancel* shows "Stopping" until it ends.
- What a stopped job leaves: an import keeps the packs already in; a pack, print or export isn't there. Sending can be stopped while drawing and uploading, not once the scene is being changed, so no half-changed scene is left in Foundry.
- *Try again* repeats the job with the same settings; an import only what is missing; an export or a send only while the same map is open.

## Consequences
- Good: what runs, how far it is and how it went are in one place, and stay there. New background work gets it by using `begin`.
- Good: failures don't interrupt drawing.
- Bad: a failure is easier to overlook than a dialog; the red, bold line has to do.
- Bad: exporters and links of other authors have to pass the `Cancelled` on; one that ignores it can't be stopped early.
