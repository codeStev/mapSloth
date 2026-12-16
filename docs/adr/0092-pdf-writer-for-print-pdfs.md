# 0092. `pdf-writer` for print PDFs

- Status: Accepted
- Date: 2026-12-16

## Context
Printing writes the page model of [0091](0091-printing-maps-as-a-poster-pdf.md) as a PDF: pages at exact paper sizes, the baked map areas as images, and marks as vector shapes and short texts in a standard font. The dependency policy ([0018](0018-dependency-policy.md)) asks for an ADR for every pre-1.0 dependency.

## Considered Options
- **`pdf-writer`** (0.x, MIT OR Apache-2.0, from the Typst project): a low-level, dependency-free PDF writer; it writes exactly the objects asked for. Used in production by Typst and `krilla`, very widely downloaded.
- **`printpdf`** (0.x, MIT): a higher-level layout API with more dependencies (font parsing and others); we need none of its layout features.
- **`lopdf`** (0.x, MIT): made for reading and editing existing PDFs; writing from scratch is clumsier.
- **Writing PDF by hand**: possible for a small subset, but cross-reference tables, streams and escaping are easy to get subtly wrong.

## Decision
`pdf-writer`, only in `mapsloth-export-pdf`. Images are embedded as JPEG (`DCTDecode`, encoded with the already used `image` crate) or deflate-compressed RGB (`FlateDecode`, with `miniz_oxide`/`flate2`, already in the dependency tree); text uses the standard Helvetica font, nothing embedded.

## Consequences
- No new transitive dependencies besides `pdf-writer` itself.
- The adapter does its own little layout (placing images, drawing marks), which the page model already decides.
- Upgrades may change its API (pre-1.0); the use is confined to one adapter.
