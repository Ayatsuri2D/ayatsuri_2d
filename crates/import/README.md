# ayatsuri-import

Foreign formats in, an
[`ayatsuri-format`](https://crates.io/crates/ayatsuri-format) `Model` out.

Always available:

- Live2D `.moc3` (`from_moc3`, `to_moc3`), read through
  [`openmoc3`](https://crates.io/crates/openmoc3)
- the Cubism JSON files: motions, expressions, physics

Behind the `documents` feature (on by default):

- paint documents: Photoshop PSD and PSB, Krita, Clip Studio
- Cubism Editor projects (`.cmo3`), through
  [`ayatsuri-cmo3`](https://crates.io/crates/ayatsuri-cmo3)

```rust
fn load(bytes: &[u8]) -> Result<ayatsuri_format::Model, ayatsuri_import::ImportError> {
    ayatsuri_import::from_moc3(bytes)
}
```

Every file is treated as hostile input: cross-pool indices are validated
here, so the model handed to
[`ayatsuri-core`](https://crates.io/crates/ayatsuri-core) cannot point out of
range.

For a runtime that only plays models, turn the default features off:

```toml
ayatsuri-import = { version = "0.6", default-features = false }
```

## Licence

MIT. The PSD reader in `src/tinypsd` is tinypsd by Matthias Varnholt (MIT)
with additions; its licence and what changed are beside it. Part of
[Ayatsuri2D](https://github.com/Ayatsuri2D/ayatsuri_2d).
