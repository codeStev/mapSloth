# 0090. Stamps saved in the Select tool, variants in the Stamp tool

- Status: Accepted
- Date: 2026-12-13
- Supersedes: the UI part of [ADR-0034](0034-prefabs.md) (the Stamp tool's Prefabs panel)

## Context and problem statement

ADR-0034 gave the Stamp tool a panel that saved the selection, listed, picked, turned and deleted prefabs (called stamps in the app). Since then the library got a Stamps tab (ADR-0059) that shows them as pictures, so the panel's list was a second, worse way of picking. Saving needs a selection, which is made with the Select tool, so it sat in the wrong tool. And recolouring or taking an asset out of the picked stamp changed the saved stamp, so a quick variant of a stamp (another colour, without the candles) overwrote the original.

## Decision

- **Saving** a stamp lives in the Select tool: with objects selected, its inspector section (ADR-0059) ends with *Save as a stamp* (name, button; a selected light comes along as before). The Select tool gets the prefab store when built (`SelectTool::saving_stamps_in`); without one it offers nothing. One store is shared by the tools (`PrefabStore` for `Arc<T>`).
- **Picking** a stamp happens only in the library's Stamps tab. It has a search (by name, every word) and the colour palette, like the Assets tab.
- The **Stamp tool** places stamps and makes **variants**: turning works like the Place tool's (slider, *Don't turn*, Shift/Alt + wheel; kept across picks). Recolouring an asset of the picked stamp (click it, then a palette colour) or taking one out (×) changes only a working copy, which is what is stamped. The saved stamp stays until the variant is saved as a **new** stamp (new scene id, a name of its own), explicitly **saved over** the stamp it came from (*Save over “…”*: same id and name, e.g. after saving too many objects), or dropped (*Back to the saved stamp*, picking another stamp, Esc). Renaming and deleting still act on the saved stamp.
- The library's Stamps tab is read again after a tool's button, finished field or removal (not after slider drags), whichever tool it was.

## Consequences

- One place per job: Select saves, the library picks, Stamp places and varies. The Stamp tool's panel is shorter.
- Variants can't overwrite a stamp by accident, only by the explicit *Save over* button.
- A variant isn't kept when another stamp is picked: it is a working copy, not a draft store.
- The Stamp tool no longer keeps a selection when switched to (it no longer saves).
