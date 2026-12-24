# 0111. API keys and trusted certificates on Android

- Status: Proposed
- Date: 2026-12-24
- Refines: [0073](0073-direct-foundry-export.md) (TLS), [0078](0078-api-keys-in-the-system-password-store.md) (where keys are kept), for the Android app of [0097](0097-android-tablets-with-a-native-compose-ui.md)

## Context
Sending to Foundry needs two things from the system that the desktop's adapters don't find on Android:
- **A place for API keys.** `keyring` has no Android store, so the desktop's `SystemSecretStore` would fall back to a plain file.
- **Trusted certificates.** The Foundry adapter lets `rustls-platform-verifier` check a relay's certificate. On Android that crate panics unless it is initialised with the Java VM and a context, and it needs its own Kotlin library in the app. UniFFI's bindings go through JNA and give Rust neither.

Relays often run at home, with a certificate authority the user installed on the tablet.

## Considered Options
Keys:
1. **The app encrypts them with a key in Android's Keystore**, behind a port.
2. The owner-only file of the desktop's fallback: readable by whoever gets at the app's files.
3. Jetpack's `EncryptedSharedPreferences`: deprecated.

Certificates:
1. **The app hands over Android's certificate list** (`AndroidCAStore`) and `rustls` checks against it.
2. Initialise `rustls-platform-verifier` over JNI: a native entry point with `unsafe` code, the `jni` crate and a Kotlin library outside Maven Central.
3. Mozilla's list compiled in: ages with the app and doesn't know the user's own authority.

## Decision
Option 1 for both. The bridge crate declares one callback interface, `Device` (`secret`, `keep_secret`, `forget_secret`, `trusted_roots`):
- **Kotlin:** ports `Vault` and `Roots` in `bridge`, adapters `KeystoreVault` and `SystemRoots` in `platform`. A secret is sealed with AES-256-GCM, its name authenticated with it, and stored in the app's private preferences; the key never leaves the Keystore.
- **Rust:** `DeviceSecretStore` implements `SecretStore`; the dialogs say "Encrypted on this device" (`Kept::Encrypted`). `FoundryVttLink::with_roots` takes the certificates, passed through `mapsloth_wiring::wire`; without them (desktop) the system's verifier stays.
- The certificates are read for each connection, so one installed or removed counts at once.
- `Device` belongs to the live session: only `bridge` uses it.

## Consequences
- No new dependency and no `unsafe` code.
- Uninstalling the app or losing the Keystore's key (a factory reset, a restored backup) loses the API keys; they are typed again.
- Against a plain list there is no revocation check on Android, which the desktop's verifier may do on some systems.
- The list contains the authorities the user installed; Android apps leave those out by default. This is meant: it is the user's own relay.
