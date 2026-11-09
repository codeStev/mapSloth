# 0005. Domain model separate from file DTOs

- Status: Accepted
- Date: 2026-11-09

## Context
The file format is versioned, suite-shared and must round-trip unknown fields and extensions losslessly. The editor needs a model optimized for editing (indices, spatial lookups, invariants).

## Considered Options
1. Edit the serde file types directly.
2. Own in-memory domain model, explicit mapping to and from file DTOs.

## Decision
Option 2. `mapsloth-domain` holds the in-memory model. `sloth-format` holds the DTOs. `mapsloth-adapter-file` maps between them. Unknown fields and extensions are preserved by `sloth-format` and carried through the domain as opaque `Extensions` values.

## Consequences
- Format evolution and migrations don't ripple into editor code.
- The domain has no dependency on serde DTOs or zip I/O.
- Mapping code must be written and tested (round-trip tests).
