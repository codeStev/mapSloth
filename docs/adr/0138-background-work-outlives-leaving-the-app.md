# 0138. Background work outlives leaving the app

- Status: Proposed
- Date: 2026-12-26
- Refines: [0137](0137-background-work-as-activities.md) (activities), [0104](0104-the-android-ui-follows-the-same-rules.md) (ports of the Android bridge)

## Context
Importing large packs from a network share takes minutes. On Android the system freezes or ends an app soon after it is left or the screen goes off, so the import stopped halfway without a word. On the desktop, closing the window ended running work the same way: only unsaved changes were asked about, and a half-written export stayed behind.

## Considered Options
For Android:
1. **A foreground service of type `dataSync` with a notification, while something runs.**
2. `WorkManager`: made for work that starts later or repeats. The jobs live in the session, in memory; they would have to be rebuilt as workers with saved input.
3. A user-initiated data transfer job: only from Android 14, only for network transfers, and exports aren't.
4. Keep the screen on while something runs: costs battery, and doesn't help when another app is opened.

For the desktop:
1. **Ask, then stop the work and close once it has stopped.**
2. Close at once and stop nothing: leaves unfinished files, and a scene half changed in Foundry.
3. Hide the window and go on: a program that runs without a window surprises, and there is no tray to show it.

## Decision
Option 1 for both.
- Android: the bridge's port `WorkNotice` is told what runs and how far it is; `SystemWorkNotice` starts `WorkService`, which shows the notification and keeps the processor awake. The work stays on the session's threads; the service only keeps the process alive. The result becomes a notification of its own when the app isn't on the screen.
- The app asks once for the permission to show notifications, when the first work starts. Without it the service runs all the same.
- The service ends with the task (`stopWithTask`): swiping the app away ends the work, as before.
- Desktop: `Intent::Close` asks with `Event::AskStopWork` while something runs. *Yes* cancels all of it (ADR-0137) and closes as soon as the last has stopped; a send that is changing the scene is finished first. Closing again meanwhile offers not to wait. Unsaved changes are asked about after that, as before. Not on Android, where apps aren't quit.

## Consequences
- Good: imports and exports finish with the screen off, and nothing is left half-written by closing.
- Bad: four more permissions in the manifest, and a question about notifications.
- Android allows such services six hours a day; after that, work goes on only while the app is open.
- Devices of some makers end apps in spite of the service.
