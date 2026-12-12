# 0072. Canvas tokens, mark colours and a legend

- Status: Accepted
- Date: 2026-12-04

## Context and problem statement

ADR-0063 decided that the map doesn't follow the theme and that its overlays get their own *canvas tokens*; until now the overlays used the theme's accents (`torch`, `rune`, `ember`, which change with the theme) and literal colours in `main.slint`. The editor's marks for walls and doors (drawn by the renderer) had one colour per wall type and door kind, hard-coded, and some were hard to tell apart: a window looked like an invisible wall, a secret door like an ethereal wall, and portcullis and gate were the same grey. Nothing on screen said what the colours meant, and white wall lines vanished on light floors.

## Decision

- **Canvas tokens** in `sloth-ui`'s `tokens.json` (`canvas-select`, `canvas-draft`, `canvas-draft-dot`, `canvas-warning`, `canvas-notice` with `-soft`/`-line` for badges, `canvas-brush`, `canvas-brush-edge`, `canvas-portal`, `canvas-label`, `canvas-link-label`, `canvas-card`, `canvas-ink`, `canvas-on-select`, `canvas-casing`): every map overlay in the UI uses them. They are the same in every theme: a theme file that sets one gets a problem reported and the token is ignored (`theme.rs`). They are synced to the design system like the other tokens.
- **Mark colours** are MapSloth's (not the suite's): one source, `application::marks`, gives each wall type (wall, terrain, invisible, ethereal, other blocking) and door kind (door, secret door, window, portcullis, gate) a colour of its own, the red tint of locked or jammed doors and the faded alpha of open or broken ones; the renderer draws with them. Every wall, vertex and door mark lies on a dark **casing** (`marks::CASING`, the `canvas-casing` colour), drawn below all marks, so marks stay visible on light and dark floors.
- **A legend** on the map (bottom left, `marks::legend`): what the colours mean, only for the wall types, door kinds and door states the current level has. It shows while the wall marks show (editor marks, or the Wall and Door tools), its header folds it to a small *Legend* button, and *View › Legend* (also in the command palette) switches it off; both are kept with the layout (`mapLegend`, `mapLegendFolded`). Drawn on the design canvas first (row "Map marks and legend").

## Consequences

- Themes can't make the map's overlays unreadable; a High Contrast theme that wants stronger marks would need a new decision.
- The legend lists only what a level has, so it stays short; an empty level shows none.
- MCP screenshots keep their own overlay colours (walls red, doors yellow), described in the `screenshot` tool.
