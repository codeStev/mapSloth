# 0062. Space Grotesk Bold for headings

- Status: Accepted (decided by the project owner on 2026-12-02)
- Date: 2026-12-02
- Amends: [0061](0061-bundled-fonts.md) (which Space Grotesk file is bundled)

## Context
[0061](0061-bundled-fonts.md) bundles Space Grotesk **SemiBold** as a static file for headings. Space Grotesk's project ships static files only in Light, Regular, Medium (500) and Bold (700); a SemiBold (600) exists only inside its variable font. Making a static 600 from it would be a modified font under the OFL, which 0061 rules out, and the UI spike couldn't confirm that Slint uses a variable font's weight axis.

## Decision
- `sloth-ui` bundles the official static **Space Grotesk Bold** (700), unmodified, instead of SemiBold.
- The Sloth Suite tokens' `display` and `title` styles use weight 700. Inter's weights (400, 500, 600) and JetBrains Mono Medium stay as in 0061.

## Consequences
- Headings are a little heavier than designed; they stay distinct from section titles (Inter 600, capitals, 11px).
- All other rules of 0061 hold: unmodified static files, their licence texts shipped.
