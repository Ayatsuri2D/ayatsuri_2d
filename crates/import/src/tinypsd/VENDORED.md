# Vendored: tinypsd 0.1.0

This folder is the Rust port of [tinypsd](https://github.com/varnholt/tinypsd)
by Matthias Varnholt, version 0.1.0 as published on crates.io (MIT, its
`LICENSE` kept beside this file). It reads Photoshop documents with no
dependencies and no unsafe code, every read bounds checked. The PSD importer
in `src/psd_doc.rs` runs on it.

It is a module of `ayatsuri-import` (`ayatsuri_import::tinypsd`, behind the
`documents` feature) and no longer a crate of its own: the copy differs from
the published `tinypsd`, and a crate on crates.io cannot depend on a path.
The module keeps upstream's formatting (`#[rustfmt::skip]` where `lib.rs`
declares it) and its own lint choices (the `allow` at the top of `mod.rs`).

Moving it in changed three things and nothing else: `lib.rs` became `mod.rs`,
`crate::` paths became `super::`, and `tests/zlib_vectors.rs` sits next to
the sources.

## What changed

Three things the published crate does not read, added here on 2026-12-01:

- **PSB (file version 2).** `Header.psb` is set; the layer and mask
  information length, the layer info length, each channel's data length
  and the thirteen long tagged block keys (`LMsk`, `Lr16`, `Lr32`, `Layr`,
  `Mt16`, `Mt32`, `Mtrn`, `Alph`, `FMsk`, `lnk2`, `FEid`, `FXid`, `PxSD`)
  read 8 bytes, RLE row sizes read 4, and sides up to 300,000 pixels pass
  (`Reader::length`, `Parser::block_length`, `MAX_DIMENSION_PSB`).
- **Lab colour** (mode 9, 8 and 16 bit): three channels, converted to sRGB
  in `compose` with a D50 white point (`lab_to_rgb`).
- **Fill opacity** (`iOpa`): `Layer.fill_opacity`, 255 when absent.

The `headers_are_checked` test follows (a PSB header is accepted, Lab is a
depth question, multichannel stays unsupported). Nothing else differs from
the published crate; `diff` against `tinypsd-0.1.0/src` from the cargo
registry to see the whole change. Upstreaming it is the plan.
