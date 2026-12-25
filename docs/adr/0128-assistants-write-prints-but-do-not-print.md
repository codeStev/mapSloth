# 0128. Assistants write prints but do not print

- Status: Proposed
- Date: 2026-12-25
- Amends: [0091](0091-printing-maps-as-a-poster-pdf.md) (its follow-up: an MCP `print_map` tool), [0041](0041-file-actions-for-service-plugins.md)

## Context
Print mode is reachable only by hand. An assistant that builds a map can export and send it, but not hand over something to play on at the table. Since [ADR-0127](0127-printing-directly.md) the app can also use the printer itself.

## Decision
- **MCP gets `print_map`**, which writes the poster PDF to an absolute path, with `overwrite` as for the other file tools. It takes the levels and their sides, roofs as overlays, poster size, paper, scale, look and glue strips; without them it does what print mode starts with. It uses the same layout, baker and `PrintWriter` as print mode; the writer comes to the MCP server through its `Ports`.
- **It never prints.** A wrong poster costs dozens of sheets of paper and ink and can't be undone, so the printer stays a user action, like picking the world a map is sent to ([0074](0074-mcp-sends-to-the-picked-world.md)). The result says how many sheets it takes and whether to print on both sides, for the assistant to pass on.
- **Not offered:** levels of another map, arranging by hand, own paper sizes and the back's offset. They need the preview or a measured test print.
- Values that make no sense together are refused with a message, not adjusted silently as in the panel, where the preview shows the outcome.

## Consequences
- Assistants can prepare prints on the desktop; the Android app has no MCP server.
- Like exports, a print blocks its MCP call until it is written, without progress.
