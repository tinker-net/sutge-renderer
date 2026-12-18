# sutge-renderer

A UPnP AV renderer built for Audirvāna, and only for it, written from scratch in Rust.

- Bit-perfect PCM (WAV) and native DSD (DFF, DSD64 to DSD512), straight to ALSA `hw:`.
- Volume only through the DAC's hardware mixer.
- Implements exactly what Audirvāna uses: see [the specification](docs/audirvana-spec.md),
  which was written from captures of Audirvāna 3.5.0 driving a renderer.

Status: in development. The live renderer on the target Pi is still Sutge-Render 0.3.0.

```sh
cargo build --release
cargo test
```
