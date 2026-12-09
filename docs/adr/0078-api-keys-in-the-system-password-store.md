# 0078. API keys in the system's password store

- Status: Accepted
- Date: 2026-12-10
- Amends: [0073](0073-direct-foundry-export.md), [0077](0077-named-vtt-connections.md) (where a connection's key is kept)

## Context and problem statement

VTT connections' API keys (ADR-0073, ADR-0077) are kept as plain text in owner-only files in the config directory: any program running as the user can read them, and so can backups. The project owner asked for better protection, with a file only as a fallback, and that removing a connection removes its key from wherever it is kept.

## Decision

- **A port:** `application::secrets::SecretStore` (get, set, delete a secret by name; `Kept` says where: the password store or a file). The UI keeps a connection's key under the connection's id. `MemorySecretStore` serves tests and hosts without storage.
- **The adapter** `SystemSecretStore` in `mapsloth-adapter-file` uses the **`keyring`** crate (4.x: stable, MIT OR Apache-2.0, widely used; ADR-0018): the Secret Service on Linux (KWallet, GNOME Keyring; pure Rust through `zbus`, which Slint's accessibility support already brings, with RustCrypto for the session encryption: no C library, no OpenSSL), the Credential Manager on Windows. Entries are named `MapSloth` / `<config dir>/<id>`, so separate configurations (`MAPSLOTH_CONFIG_DIR`) keep separate keys.
- **Fallback:** where no password store answers, the key is written to the owner-only file `<config dir>/<id>-key` as before; such a file (and every file kept before this ADR) is moved into the password store the first time it is read while one answers.
- **Removing** a connection, or *Forget*, deletes the key from the password store and its file.
- The *VTT connections* dialog says where a key is kept (*In the password store* or *In a file (no password store)*).
- **Architecture rule:** only the file adapter depends on `keyring` (`external-libraries.adl`: `SecretsAdapter`, `Keyring`).

## Consequences

- Keys are encrypted at rest and unlocked with the user's login where a password store runs; elsewhere nothing changes.
- The password store may ask to be unlocked the first time MapSloth reads a key.
- About 30 small crates more (the Secret Service client and RustCrypto ciphers).
