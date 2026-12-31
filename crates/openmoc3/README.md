# openmoc3

A safe reader for Live2D `.moc3` model files, in Rust.

- no dependencies, no `unsafe`, `no_std` with the `std` feature off
- borrows the file: every section is a typed view over the bytes you hold
- every offset and count is checked at load; a malformed file is a typed
  error, never a panic or an out-of-bounds read
- reads every moc3 version from 3.00 to v6

```rust
use openmoc3::{slot, Moc3};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read("model.moc3")?;
    let moc = Moc3::parse(&bytes)?; // validates everything

    println!("{:?}: {} parameters", moc.version(), moc.counts().parameters);
    for name in moc.ids(slot::PARAMETER_IDS)? {
        println!("{name}");
    }
    Ok(())
}
```

`examples/verify.rs` prints a model's parts and parameters.

This crate only reads the file. It does not evaluate a model; that is
[`ayatsuri-core`](https://crates.io/crates/ayatsuri-core), fed through
[`ayatsuri-import`](https://crates.io/crates/ayatsuri-import).

## Licence and provenance

MIT. Where the format knowledge comes from is recorded in `NOTICE`. Part of
[Ayatsuri2D](https://github.com/Ayatsuri2D/ayatsuri_2d).
