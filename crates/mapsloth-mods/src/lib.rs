//! Driven adapter: keeps and runs mods (ADR-0134).
//!
//! A mod is a `.slothmod` file: a zip with a manifest (`mod.json`) and a
//! WebAssembly component (`mod.wasm`) written against the interface in
//! `wit/mods.wit`. Mods see nothing but that interface: no files, no
//! network, no clock. What of it they may use is what the user granted.

mod file;
mod host;
mod live;
mod parts;
mod runtime;

pub use runtime::{NewIds, OpenLibrary, WasmModRuntime};
