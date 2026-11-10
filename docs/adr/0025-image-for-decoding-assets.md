# 0025. `image` for decoding assets

- Status: Accepted
- Date: 2026-11-10

## Context
Assets are PNG, WebP and JPEG files (Forgotten Adventures packs are almost entirely WebP). The asset store needs pixel sizes at import; the asset browser and renderer need decoded pixels and thumbnails. Per [0018](0018-dependency-policy.md), a pre-1.0 library needs its own ADR.

## Decision
Use [`image`](https://crates.io/crates/image) 0.25 with only the `png`, `webp` and `jpeg` formats (no default features), in adapters only (`mapsloth-adapter-assets` now, the renderer later). It's the ecosystem's standard image library, maintained by the `image-rs` organization, with pure-Rust decoders.

## Consequences
- Pure Rust: no system image libraries, the same behaviour everywhere.
- Header-only size reads at import; full decodes only when pixels are needed.
