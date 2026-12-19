# 0101. UniFFI for the Kotlin bridge

- Status: Accepted (by the project owner on 2026-12-19)
- Date: 2026-12-19

## Context
The Compose UI ([0097](0097-android-tablets-with-a-native-compose-ui.md)) calls the Rust session ([0098](0098-a-session-layer-shared-by-the-uis.md)) across JNI. Hand-written JNI is error-prone and would be a second API that can drift from the session's ([0099](0099-ui-parity-through-the-session-contract.md)).

## Considered Options
1. Hand-written JNI with the `jni` crate (pre-1.0).
2. **UniFFI** (Mozilla, pre-1.0): Kotlin bindings generated from annotated Rust types. Firefox for Android and iOS use it, and it's widely used beyond.
3. A C ABI with our own Kotlin wrapper.

## Decision
Option 2 (ADR-0018: a pre-1.0, de-facto-standard library, with this ADR).
- The session's API types carry UniFFI's derive macros behind a `uniffi` feature, on in `mapsloth-android` only:
  - `Intent` and `Event` as enums, sealed classes in Kotlin;
  - view state as records;
  - the session as an object.
- Kotlin code is generated at build time and never edited.
- Callbacks into Kotlin (for example the change signal) use UniFFI callback interfaces.

## Consequences
- One API definition. Kotlin's sealed classes make missing cases a compile error in Kotlin, which the parity check uses.
- Session types must stay FFI-friendly: plain data, no references or generics in the public contract.
- A UniFFI version bump regenerates the bindings. Major changes may need small adjustments.
