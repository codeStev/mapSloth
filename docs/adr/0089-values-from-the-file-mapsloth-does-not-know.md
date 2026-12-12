# 0089. Values from the file MapSloth doesn't know

- Status: Accepted
- Date: 2026-12-12

## Context and problem statement

Door sounds (ADR-0081), light animations (ADR-0082) and walls' one-way side and proximity (ADR-0083) are modelled fields. A file may hold a value MapSloth doesn't know (a later version, a Foundry module): the domain field is then empty (`None`) and the value stays in the element's `Opaque` (ADR-0005), so saving writes it back.

That broke in one case: after picking a known value and then none, in the same session, saving wrote the old unknown value again, since it was still in `Opaque`. The panels also showed such an element as having none, although the VTT would get the unknown value.

## Decision

- `Opaque` also names, per modelled field, the value from the file the domain doesn't know (`with_unknown`, `unknown`, `forget`). The data itself stays where it was: the adapter decides what to write.
- `Door::set_sound`, `Light::set_animation`, `Wall::set_one_way` and `Wall::set_proximity` set the field and forget its unknown value. Every edit made by the user (tools, MCP) goes through them; `walls::set_senses` takes an edit of the wall instead of the two values.
- The file adapter names unknown values when reading (`sounds.preset`, `animation.type`, `oneWay`, `proximity.mode`). When writing, it writes such a value back only while it is still named; otherwise it drops it, and writes the field's own value, if any.
- The selected element's menus show an unknown value as their last entry, "… (from the file)", selected while it is kept. Choosing it changes nothing; choosing any other entry, the default included, replaces it.
- Exports are unchanged: they get no unknown value, as before (the VTT's default).

## Consequences

- Picking none means none; a value MapSloth doesn't know survives until someone picks another, and undo brings it back.
- Users see that an element carries such a value, by its name in the file.
- Another modelled field with open-ended values follows the same pattern: a field name, a setter, the adapter naming and dropping.
