# 0077. Named VTT connections with a connection check

- Status: Accepted (where keys are kept amended by 0078)
- Date: 2026-12-10
- Amends: [0073](0073-direct-foundry-export.md) (where the relay and key are entered, the key file's name)

## Context and problem statement

ADR-0073 asks for the relay address and the API key in the export dialog, one pair per link. The project owner wants them set up apart from exporting, in a settings dialog, then only picks the connection when exporting; and wants to check a connection before sending. More than one relay (e.g. an own server and a friend's) should be possible.

## Decision

- **Connections:** a connection is a link (its kind, e.g. Foundry VTT) with a name, a relay address and an API key. The export dialog's *Send to* lists *File* and the connections by name; the relay and key rows leave it.
- **VTT connections dialog** (*File › VTT connections…*, the palette, and *Connections…* beside *Send to*, which returns to the export dialog on closing): pick a connection, *Add* (a Foundry VTT connection; the only link so far), *Remove* (with its key), edit its name and relay (applied as typed), type a new key (applied on Enter, *Check* or *Close*; a kept key is never shown, *Forget* removes it).
- **Check connection** asks the relay for its worlds (`VttLink::worlds`) and says whether it answered and which worlds it reaches (open or not), or why not (address, refused key); the worlds found serve the export dialog too.
- **Settings:** the `links` settings keep one entry per connection, keyed by the connection's id, with `link` (its kind), `name`, `url`, the last world and folder and the scenes maps went to; an entry without `link` is of the link with its id, so the settings ADR-0073 wrote become the first connection as they are. Each connection's key is kept apart from the settings, under the connection's id (ADR-0073's `foundry-key` is the first connection's).
- Services and *Update in Foundry* (ADR-0074, ADR-0076) send with the connection sent with last (`last`).

## Consequences

- Relay and key are entered once, in one place, and checked there; exporting only picks.
- Several relays can be used side by side.
- Existing settings and the key file keep working without a migration step.
