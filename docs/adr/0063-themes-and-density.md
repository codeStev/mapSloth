# 0063. Themes and density

- Status: Accepted (decided by the project owner on 2026-12-02)
- Date: 2026-12-02

## Context
`sloth-ui` ([0060](0060-sloth-ui-component-library.md)) generates its tokens from `tokens.json` into a Slint `global Tokens` whose values are compiled in: one dark look, changeable only by editing the file and rebuilding. The project owner wants dark and light themes, and themes that change the look and feel, as IntelliJ's do: there a theme sets colours and also shapes and panel style (e.g. "Islands": tool windows as rounded cards with gaps), and a separate "compact mode" sets the density for every theme.

What can change, and what must not:
- The chrome's colours, radii, borders and shadows, the panel style, typeface choice and sizes are all tokens or can become tokens.
- The map is the user's work and must look as it will in a VTT; it can't follow the UI theme. Overlays drawn on it (selection, drafts, Wall check, markers) must stay legible on light themes too.
- Colours carry meaning (`moss` active, `torch` selected, `rune` drafts and guides, `ember` errors). A theme may change their hue, not their roles.

## Decision
- **Two independent settings:** a **theme** (colours, shapes, panel style, type) and a **density** (Comfortable, Compact: control heights, spacing). Both apply to every suite tool through `sloth-ui`.
- **A theme is a token file** in the `tokens.json` format with `name`, `base` (`dark` or `light`) and only the tokens it overrides; unset tokens come from its base. Built-in themes ship in `sloth-ui` (`themes/*.json`); users add their own as `<config dir>/themes/*.json` (Linux `~/.config/mapsloth/themes`), which other suite tools read too.
- **What a theme may set:** every colour token; radii; the shadow of floating UI; the **panel style** (`flush`: docks edge to edge with dividers; `islands`: docks as rounded cards on `ground` with gaps); the UI and heading typeface among the bundled ones ([0061](0061-bundled-fonts.md)); the base text size. Icons stay line icons.
- **Roles stay fixed.** Themes recolour the roles, they don't add or remove them. Components never reuse a surface colour for something else: e.g. text on the accent is its own token (`on-moss`), because it is dark on Moss Dark and light on Parchment Light.
- **Runtime switching:** `Tokens` properties become settable; the app sets them from the chosen theme and density at startup and when they change, without a restart (Slint re-evaluates the bindings). The choice is saved in `settings.json`; *View › Theme* lists the themes and "Follow the system" (dark/light by the desktop's setting).
- **The map doesn't follow the theme.** Its overlay colours become their own small set of **canvas tokens** (selection, draft, warning, marker, outline), tuned for legibility on the map and the same for every theme.
- **Contrast is checked.** A test checks every built-in theme: text 4.5:1 and control borders 3:1 on the surfaces they're used on, in both densities. A user's theme that fails only gets a warning in the status bar; it is still used.
- **Built-in themes**, first: **Moss Dark** (today's look, the default) and **Parchment Light** (warm, paper-like); then **Islands Dark** (Moss Dark's colours, islands panel style, larger radii) and **High Contrast**. Each is drawn in the Sloth Suite design system before it is built.

## Consequences
- The token generator writes settable properties and the theme files; a small theme loader in `mapsloth-ui-slint` reads them (serde for its own format, [0053](0053-serde-in-adapters-for-their-own-formats.md)).
- Components must draw both panel styles and read every size from tokens (control heights and spacing included), so density works everywhere.
- Literal colours left in `mapsloth-ui-slint` (map overlays) move to canvas tokens.
- The design system gets a light theme and the theme variants; contrast notes per theme.
- Arbitrary single colours aren't a setting; a user who wants them writes a theme file.
