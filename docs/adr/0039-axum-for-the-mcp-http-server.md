# 0039. `axum` for the MCP HTTP server

- Status: Accepted
- Date: 2026-11-11

## Context
The MCP server ([0038](0038-mcp-server-plugin.md)) serves `rmcp`'s streamable HTTP transport, which is a `tower` service; it needs an HTTP server to mount it on. The dependency policy ([0018](0018-dependency-policy.md)) asks for an ADR for every pre-1.0 dependency.

## Considered Options
- **`axum` 0.8** (tokio project): the HTTP framework `rmcp`'s own examples and tests use; the de-facto standard for tower services, very widely used.
- **`hyper` 1.x directly** with `hyper-util`: stable, but needs our own glue between hyper and tower (`hyper-util` is pre-1.0 too).

## Decision
`axum` 0.8, only in `mapsloth-mcp`, only to mount `rmcp`'s service at `/mcp` and serve it on a localhost listener.

## Consequences
- Upgrades follow `rmcp`'s choice of `axum`; the use is a few lines, so a switch is cheap.
