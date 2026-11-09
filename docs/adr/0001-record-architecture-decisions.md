# 0001. Record architecture decisions

- Status: Accepted
- Date: 2026-11-09

## Context
MapSloth is meant to be maintained over years and to become one tool of a larger TTRPG suite. Decisions about structure, formats and dependencies need to stay traceable, both for human contributors and for AI assistants working on the code.

## Considered Options
1. No formal records (decisions live in commits and chat).
2. A single design document that is edited over time.
3. Architecture Decision Records (one immutable file per decision).

## Decision
Option 3. Every architecturally relevant decision is recorded as an ADR in `docs/adr/`, MADR style, following the rules in [README.md](README.md). Architecture rules derived from ADRs are additionally written in ADL (see [0011](0011-architecture-rules-as-adl.md)).

## Consequences
- Decisions and their reasons survive team and tool changes.
- Small overhead per decision; PRs that change architecture must carry an ADR.
- Superseding instead of editing keeps the history honest.
