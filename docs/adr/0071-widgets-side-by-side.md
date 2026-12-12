# 0071. Widgets side by side

- Status: Accepted
- Date: 2026-12-04

## Context and problem statement

Tool panels are a list of widgets shown one below the other (ADR-0036). The reworked Terrain panel's design (ADR-0065) puts the brush's Edge and Strength sliders side by side; with one widget per line they took two lines, and the panel is long already. The Slint panel draws each widget as one row of a flat model; a Slint struct can't hold a list of itself, so nested widgets can't simply be passed down.

## Decision

- The plugin API gets **`Widget::Row(Vec<Widget>)`**: widgets side by side, sharing the panel's width. A UI that can't put them side by side shows them one below the other; events come from each widget as usual.
- MapSloth's UI puts **rows of sliders** side by side (a panel row of kind 13 with slider cells, `PanelCell`); other rows are unpacked into their widgets before the panel is shown (`unpack_rows`, keeping where the selection's section and the footer start). A row being updated keeps its cell model, so a slider being dragged isn't replaced mid-drag.
- The Terrain tool puts Edge and Strength in one row.

## Consequences

- Tools can ask for compact rows without knowing what the UI supports; more widget kinds can be put side by side later without changing the API.
- Rows don't nest (a row inside a row is unpacked).
