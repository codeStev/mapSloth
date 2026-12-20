//! UniFFI's binding generator (ADR-0101), for the Gradle build:
//! `cargo run -p mapsloth-android --features bindgen --bin uniffi-bindgen --
//! generate --library <libmapsloth_android.so> --language kotlin --out-dir <dir>`.

fn main() {
    uniffi::uniffi_bindgen_main();
}
