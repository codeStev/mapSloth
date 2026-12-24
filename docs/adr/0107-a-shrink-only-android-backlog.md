# 0107. A shrink-only Android backlog

- Status: Proposed
- Date: 2026-12-20
- Amends: [0099](0099-ui-parity-through-the-session-contract.md) (no "pending" entries in `ui-parity.toml`)

## Context
[0099](0099-ui-parity-through-the-session-contract.md) makes parity a gate: anything a UI lacks of the session's contract fails `cargo xtask parity`, unless `ui-parity.toml` declares a lasting difference, and there are no "pending" entries. The desktop UI was complete when the gate started. The Android app joins it as a skeleton (start screen, map with pan and pinch, saving). When the Kotlin half of the gate starts, Android lacks 99 intents, 20 events and 98 view-state fields. These get built through phases 3 and 4 of the Android plan.

The gate can't start strict on Android, and it shouldn't wait for phase 4: until then, a new feature could land on the desktop only and widen the gap.

## Considered Options
1. **A frozen backlog that only shrinks:** what Android lacks today, listed once in `ui-parity.toml`. CI fails when an entry is added, so new features still land in both UIs in the same PR.
2. Start the Kotlin gate at the end of phase 4: until then nothing stops the gap from growing.
3. Declare each missing item a difference with a reason: that's 0099's "pending" entries under another name, and nothing tells them from lasting differences.

## Decision
Option 1, chosen by the project owner.
- **The list:** `ui-parity.toml` gets one `[android-backlog]` table, with a reason and `items`: the intents (`Intent::…`), events (`Event::…`) and view-state fields (`Struct.field`) Android lacked when its gate started.
- **It only shrinks:** `cargo xtask parity` reads `ui-parity.toml` on the branch merged into (`GITHUB_BASE_REF` in a pull request, else `develop`; CI fetches it). An entry that branch's backlog doesn't have fails the check. A base without a backlog lets it be set up, once, in the PR that brings the gate.
- **Entries go when done:** an entry whose item Android uses fails the check until it's dropped, as stale differences already do. For a view-state field, "uses" means a read of the field in a Kotlin file that imports its type from the generated bindings (`import uniffi.mapsloth_session.<Type>`): names like `.id` occur everywhere. Gaps are still found by the field's name alone.
- **The scan spans Kotlin:** `xtask parity` reads `android/app/src/main/kotlin` through UniFFI's names (`Intent.FitView`, `Event.AskPath`, `.widthPx`). Events join the contract for both UIs: each UI handles every event.
- **The compile-time half:** `android/app/src/test/kotlin/app/mapsloth/Parity.kt` names every intent and event in a `when` without `else`, with where the app handles it or "backlog". `./gradlew parityCheck` compiles it, in CI's Android job and in `cargo xtask check --full` where `ANDROID_HOME` is set. The scan checks that the "backlog" labels are exactly the backlog's intents and events.
- **The end:** the backlog goes when it's empty, at the end of phase 4. From then on 0099 holds as written.

## Consequences
- A feature built after today lands in both UIs in the same PR, as 0099 wants; only the existing gap is allowed to close step by step.
- Phase 3 and 4 PRs drop the entries they build, so the backlog shows what's left.
- Removing the backlog table resets the bootstrap: a later PR could set up a new one. Reviewers watch for a new `[android-backlog]`.
- View-state fields have no compile-time check on Android (Kotlin data classes can be destructured partially), only the scan.
