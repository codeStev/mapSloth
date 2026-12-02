# 0060. `sloth-ui`: the suite's component library

- Status: Accepted (decided by the project owner on 2026-12-02)
- Date: 2026-12-02
- Amends: [0057](0057-licensing.md) (one more MIT crate)

## Context
MapSloth is the first tool of a TTRPG suite whose tools stand alone ([0003](0003-file-format-and-crate-naming.md): suite-shared crates are named `sloth-*`). The UI overhaul ([0059](0059-workbench-desktop-layout.md)) needs a set of components (tool button, dock with header and dividers, panel section, number field with slider and unit, menu, slot, asset tile, tabs, filter chips, inspector field, tree row, status bar item, key cap, checklist row, palette row, scrollbar), and the suite's other tools should look and behave the same.

The look is described in the **Sloth Suite** design system (a claude.ai design-system artifact, private to the owner): colour roles, type, spacing, radii, sizes, scrollbars, iconography, its tokens in a `tokens.json`. Today the v0.1 UI writes colours and sizes in place in each `.slint` file.

The project owner wants the component library reusable between projects, possibly in a repository of its own. The roadmap already plans to move shared crates into a suite-wide repository for v1.0.

## Considered Options
1. **Components inside `mapsloth-ui-slint`.** Nothing new, but other tools would copy them.
2. **A crate `sloth-ui` in this workspace, its own repository later.** One change and one pull request while the components still change daily; built so it can be lifted out unchanged.
3. **A repository of its own now**, used as a git dependency pinned to tags. Cleanest separation, but every component change is a pull request and a tag there plus a bump here, in the phase with the most churn.

## Decision
Option 2.
- **`crates/sloth-ui`**: Slint components (`.slint` files) and the tokens, generic for any suite tool: no MapSloth concepts (no levels, walls or tools of MapSloth; a `ToolButton`, not a "wall tool button"). MapSloth's own compositions (its tool palette, inspector contents, library filters) stay in `mapsloth-ui-slint`, which imports `sloth-ui` through Slint's library paths (`@sloth-ui/…`).
- **Depends on nothing of MapSloth**: no `mapsloth-*` crate, no `sloth-format`; only Slint and build tooling. An ADL rule with its cargo-pup rules file comes with the crate ([0011](0011-architecture-rules-as-adl.md), [0017](0017-architecture-checks-with-cargo-pup.md)), so it can be moved out unchanged.
- **The tokens have one source**: `tokens.json` in the crate, in the design system's format; the build generates a Slint `global` from it, and the design system artifact is synced from it, not edited by hand for values. Rules that aren't values (when to use which colour, content, iconography) stay in the design system's guidelines.
- **License MIT** (`LICENSE-MIT`), like `sloth-format`: other suite tools, mods and a possible closed build ([0057](0057-licensing.md)) can use it freely. It contains no MapSloth logic. Slint's own license terms are unchanged by this. `deny.toml` and `about.toml` get the same treatment as for `sloth-format`.
- **Its own repository** once a second suite tool starts, or at v1.0, whichever comes first; it then gets its own version and changelog. Until then it is versioned with the workspace.
- **Fonts** (Inter, Space Grotesk, JetBrains Mono; OFL-1.1) are not decided here: whether `sloth-ui` bundles them and how their license texts ship is settled by the UI spike, with an ADR if it adds a license kind to the packages.
- If the suite gets its own brand ([0003](0003-file-format-and-crate-naming.md), open point), `sloth-ui` is renamed with the other `sloth-*` crates.

## Consequences
- A new crate, an ADL file with its rules file and fixture, and `deny.toml`/`about.toml` entries when the crate is created (with the first implementation step of [0059](0059-workbench-desktop-layout.md)).
- `mapsloth-ui-slint` stops writing colours and sizes in place; it uses the tokens and components.
- Component changes are reviewed with the design system: a component that is added or changed in code gets its guideline there.
- Moving the crate out later is a repository split, not a rewrite.
