# 0040. A stdio bridge for MCP clients without HTTP

- Status: Proposed
- Date: 2026-11-11

## Context
The MCP server ([0038](0038-mcp-server-plugin.md)) runs inside the app and speaks streamable HTTP on localhost. Some MCP clients (e.g. Claude Desktop's local servers) only start servers as processes and talk to them on stdin/stdout. Such a process can't hold the map: the map lives in the running app. The dependency policy ([0018](0018-dependency-policy.md)) asks for an ADR for every pre-1.0 dependency.

## Considered Options
- **`mapsloth-app --mcp-stdio`**: the app's own executable, started with a flag, runs a bridge instead of the window: an MCP server on stdio that forwards tool calls to the app's HTTP server with `rmcp`'s client. Ships with every package (also inside the AppImage), no second binary.
- **A separate `mapsloth-mcp-bridge` binary**: same code, but one more file to package, sign and find.
- **A generic proxy** (e.g. `mcp-remote` via npx): needs Node.js; not ours to ship.
- **A hand-written HTTP client** to avoid `reqwest`: more code to get right (SSE, sessions) for no gain.

## Decision
`mapsloth-app --mcp-stdio` runs `mapsloth_mcp::run_stdio_bridge`, on the port from the settings (`services` → `mapsloth.mcp` → `port`).
- The bridge lists the tools itself (they are compiled into the same code), so a client sees them even before the app runs.
- Each call is forwarded to `http://127.0.0.1:<port>/mcp`; the bridge connects on first use and reconnects once when a call fails (the app was restarted). Without a reachable app, a call answers with an error result that tells the user to start MapSloth and switch on the MCP server.
- `rmcp`'s features `client`, `transport-io` and `transport-streamable-http-client-reqwest` are enabled in `mapsloth-mcp`. This brings in **`reqwest` 0.13** (pre-1.0, the de-facto standard HTTP client, built on `hyper` which is already in the tree) without TLS, transitively and only for this bridge.

The server also ends client sessions and stops within half a second when it is switched off or the app closes; before, an open client stream could keep the app from exiting.

## Consequences
- Stdio-only clients configure `mapsloth-app --mcp-stdio` (or the AppImage with that flag) as a command.
- The bridge needs the app running with its MCP server on; it never opens a map itself.
- `reqwest` upgrades follow `rmcp`.
