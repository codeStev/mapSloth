# 0006. Command-based editing

- Status: Accepted
- Date: 2026-11-09

## Context
The editor needs undo/redo, crash recovery, and later scripting and possibly collaboration. Plugins must be able to modify the scene safely.

## Decision
Every mutation of the scene is an invertible `Command` (apply / invert) executed through the application's command bus. No code mutates the scene directly, including plugins.

## Consequences
- Undo/redo comes for free from the command history.
- An autosave journal can persist the command log for crash recovery.
- Scripting, macros and collaboration can build on the same mechanism.
- Every new edit operation needs a correct inverse; property tests verify that `invert(apply(s)) == s`.
