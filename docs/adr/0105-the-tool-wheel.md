# 0105. The tool wheel

- Status: Accepted (by the project owner on 2026-12-19)
- Date: 2026-12-19

## Context
The S Pen of the project owner's tablet has a side button. Android reports it while the pen hovers or touches (`BUTTON_STYLUS_PRIMARY`). The owner wants it to open a wheel for switching tools quickly. UI parity ([0099](0099-ui-parity-through-the-session-contract.md)) makes a feature exist in both UIs, so the owner decided the desktop gets the same wheel.

## Decision
- **The tool wheel** is a radial menu around the pointer:
  - the **six tools used last**, plus **undo** and **redo**;
  - in the middle, the current tool.

  Its entries come from the session's command registry ([0098](0098-a-session-layer-shared-by-the-uis.md)) as view state (`ToolWheel`), and opening and picking are intents. Both UIs draw it from that.
- **Picking:** the wheel opens around the pointer. Moving onto a segment highlights it, and a click or tap picks it. Moving far away, Esc, or the same button again closes it without a change.
- **Opening it:**
  - **Android:** clicking the S Pen's side button while hovering.
  - **Desktop:** a mouse button, by default **Back** (mouse button 4). The *Tool wheel button* setting picks *Back*, *Forward* or *Other*. Graphics-tablet pen buttons work through their driver, by mapping one to that mouse button. Left (tools), right and middle (panning) keep their roles.
- **Holding the pen button while drawing** on Android acts as **Shift**, the tools' "other mode" ([0055](0055-tool-interaction-conventions.md)). On desktop, Shift is the key itself. This difference is declared in `ui-parity.toml`.
- **Scenario tests** cover opening, picking and closing the wheel on both UIs.

## Consequences
- One fast way to switch tools without the rail or keyboard, the same on both platforms.
- Recent tools become session state, kept per session (not saved).
- The desktop's Back mouse button no longer does anything else on the map. It never did.
