# 0110. The Compose UI reads the generated data types

- Status: Proposed
- Date: 2026-12-24
- Refines: [0104](0104-the-android-ui-follows-the-same-rules.md) (which package may use the UniFFI bindings, where the rules are written)

## Context
[0104](0104-the-android-ui-follows-the-same-rules.md) says only `bridge` touches the UniFFI-generated bindings and gives `ui` Kotlin types instead. The bindings hold two different things:
- **the live session** (`uniffi.mapsloth_android`: `MapSloth`, its `Listener` and `Dirs`): calls into Rust, with locks and threads;
- **plain data** (`uniffi.mapsloth_session`: intents, events, view state, panel widgets, overlay shapes; from `uniffi.mapsloth_android` the records `Frame` and `LibraryView`): generated from the session's own types ([0099](0099-ui-parity-through-the-session-contract.md), [0101](0101-uniffi-for-the-kotlin-bridge.md)).

Taken literally, the rule needs a Kotlin copy of every data type (more than a hundred), with mappings both ways. Each feature would add to both, and the copies could drift from the session, which 0099 wants to rule out. The parity scan ([0107](0107-a-shrink-only-android-backlog.md)) also reads the generated types' imports.

## Considered Options
1. **Fence the live session, share the data:** only `bridge` uses `MapSloth`, `Listener` and `Dirs`; `ui` reads and sends the generated data types.
2. Copy every type in `bridge`: the literal rule, at the cost above, without a boundary that protects more.
3. No rule about the bindings: any composable could call into Rust.

## Decision
Option 1.
- `ui`, `platform` and `app` don't use the live session; they go through `bridge` (`Core`).
- The data types are the session's contract, the same as for the desktop UI, which reads the session's Rust types directly.
- **The rules** are two ADL files, each with one ArchUnit rules file: `android.adl` (packages) and `android-naming.adl` (names). 0104's "Kotlin part" of `naming.adl` is a file of its own, because each ADL has exactly one rules file and `naming.adl` has its cargo-pup one.

## Consequences
- A new view-state field reaches a composable without mapping code.
- A renamed Rust field breaks the Kotlin code that reads it at compile time, as intended.
- Everything else in 0104 holds as written.
