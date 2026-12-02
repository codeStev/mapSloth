//! Spike: prototype of `sloth-ui` (ADR-0060). The components are `.slint`
//! files; the build script copies them with the fonts and a `tokens.slint`
//! generated from `tokens.json` into `OUT_DIR` and hands that folder to
//! dependents' build scripts as `DEP_SLOTH_UI_UI`, for Slint's library paths.
