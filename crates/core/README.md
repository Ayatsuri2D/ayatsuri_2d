# ayatsuri-core

The Ayatsuri2D runtime: it takes a puppet model and a set of parameter
values and produces the vertex positions, opacities and draw order to render.

- deformation (warp, rotation and bone deformers), keyforms and blend shapes
- physics, clipping masks, draw order, animation playback
- no I/O and no renderer: it consumes
  [`ayatsuri-format`](https://crates.io/crates/ayatsuri-format) types and
  hands back numbers for your renderer to draw
- no `unsafe`; allocation happens at load, the frame loop allocates nothing

```rust
use ayatsuri_core::Puppet;

fn frame(puppet: &mut Puppet) {
    // set parameter values, then:
    puppet.update();
    // read the deformed meshes and the draw order back out
}
```

`Puppet::new` takes an `ayatsuri_format::Model`. Load one from an `.aom`
file with `ayatsuri-format`, or from a Live2D `.moc3` with
[`ayatsuri-import`](https://crates.io/crates/ayatsuri-import).

Other languages reach the same runtime through the C ABI in the
[Ayatsuri2D repository](https://github.com/Ayatsuri2D/ayatsuri_2d).

## Versions

Released in lockstep with the Ayatsuri2D editor. Before 1.0 the Rust API can
change between any two releases; pin an exact version.

## Licence

MIT.
