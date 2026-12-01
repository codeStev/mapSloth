# 0029. Autosave with recovery copies

- Status: Accepted (accepted by the project owner on 2026-11-13, after it had been implemented)
- Date: 2026-11-10

## Context
M7 asks for an autosave journal: work must survive a crash or power loss. Overwriting the user's map file automatically would surprise users (and save changes they wanted to throw away). Replaying the command journal ([0006](0006-command-based-editing.md)) after a crash would need every command to be serializable, which isn't the case yet.

## Decision
- **Recovery copies, not the user's file.** Every 30 s, a document with unsaved changes that weren't autosaved yet is written as a complete `.slothmap` to `<data dir>/recovery/<scene id>.slothmap`, with `<scene id>.json` holding the map's name and its original path.
- The `mapsloth-application::autosave` use case decides when (unsaved and changed since the last copy) and when a copy becomes obsolete (saved, or changes deliberately discarded via New, Open or Close). The `RecoveryStore` port hides the storage; `FileRecoveryStore` in `mapsloth-adapter-file` implements it with the same format code as normal saves.
- At startup, leftover copies are offered newest first ("Restore unsaved changes?"). A restored document belongs to its original file and counts as unsaved until saved; declined copies are deleted.
- The data directory is `$XDG_DATA_HOME/mapsloth` (Linux), `%APPDATA%\MapSloth` (Windows), `~/Library/Application Support/MapSloth` (macOS), overridable with `MAPSLOTH_DATA_DIR`.

## Consequences
- At most 30 s of work is lost on a crash; the user's files are only written when they save.
- A full copy per autosave: cheap for typical maps (the format is compact and zipped), larger maps with big terrain take longer; incremental journals remain possible later on top of serializable commands.
- The interval becomes a setting with the settings milestone.
