# 0031. Pack authors' reading wishes are shown, not enforced

- Status: Accepted (decided by the project owner on 2026-11-10)
- Date: 2026-11-10

## Context
Dungeondraft packs can carry `allow_3rd_party_mapping_software_to_read` in their `pack.json`. Dungeondraft also writes this key into each map's asset manifest, with `false` as its default when a pack doesn't set it (Forgotten Adventures' packs, for example, don't set it at all). MapSloth indexes packs the user owns, in place, for private use ([0023](0023-asset-store-indexes-packs-in-place.md)).

## Decision
- MapSloth reads the flag from `pack.json` only (not from map manifests, where `false` is just Dungeondraft's default).
- When packs that explicitly set it to `false` are about to be imported, **one** dialog lists all of them; "Import anyway" imports, "Cancel" stops this import. Imports are never refused because of the flag.
- `AssetLibrary::denies_third_party` exposes the information; nothing else depends on it.

## Consequences
- The user decides about their own purchased packs; authors' wishes stay visible.
- Distributing assets or derived content is a separate question for any public release (MapSloth's license is still open, see the roadmap); MapSloth never bundles assets ([0008](0008-no-asset-bundling.md)).
