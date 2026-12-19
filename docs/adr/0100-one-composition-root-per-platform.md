# 0100. One composition root per platform

- Status: Accepted (by the project owner on 2026-12-19)
- Date: 2026-12-19
- Amends: [0002](0002-hexagonal-architecture.md) ("`mapsloth-app` is the only composition root")

## Context
ADR-0002 makes `mapsloth-app`, the desktop binary, the only crate that sees everything. Android needs its own entry point: a `cdylib` loaded by the Android app ([0097](0097-android-tablets-with-a-native-compose-ui.md)). Its paths, secret store and services differ, but most of the wiring (asset library, exporters, importers, print writer, tools, session) is the same.

## Decision
- **Shared wiring:** a library crate **`mapsloth-wiring`** builds the ports and the session from platform pieces: data and config directories, secret store, which services. Only composition roots may depend on it.
- **Two composition roots**, which call it:
  - `mapsloth-app`: the desktop binary, as now;
  - `mapsloth-android`: a `cdylib` with the UniFFI bridge ([0101](0101-uniffi-for-the-kotlin-bridge.md)).
- **ADL (`hexagonal.adl`):** `App` becomes the set `mapsloth_app, mapsloth_android, mapsloth_wiring`. Nothing outside `App` may depend on it, and the two roots don't depend on each other.

## Consequences
- Each platform wires its own differences in one place.
- `CLAUDE.md`'s "`mapsloth-app` is the only composition root" becomes "one composition root per platform".
