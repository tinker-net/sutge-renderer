# sutge-renderer

A UPnP AV renderer built for Audirvāna, and only for it, written from scratch in Rust.

- Bit-perfect PCM (WAV, 16/24/32-bit) and native DSD (DFF, DSD64 to DSD512),
  straight to ALSA `hw:`. Samples are only moved into the container the DAC
  takes (for example 16-bit into the top of S32_LE); they are never changed.
- Volume only through the DAC's hardware mixer. Audirvāna's percentage follows
  loudness (50 % ≈ −18 dB). With DSD the mixer goes to 0 dB, changes are ignored and
  your level comes back for PCM (`dsd_volume=off`, the default): DACs such as the
  Topping D10s play DSD at full level whatever the mixer says.
- Implements exactly what Audirvāna uses: see [the specification](docs/audirvana-spec.md),
  which was written from captures of Audirvāna 3.5.0 driving a renderer.
- No dependencies besides libasound: discovery (SSDP), control (SOAP), events
  (GENA), the HTTP client and the WAV/DFF readers are all written here.
  About 600 KB of binary, under 3 MB of RAM when idle.

Status: in development, and in daily use on the target Pi since 2026-12-19 (test unit,
not yet installed as `sutge-renderer.service`). Reports of the listening tests are in
[docs/investigations](docs/investigations).

## Build and test

```sh
cargo build --release
cargo test                                         # unit and end-to-end tests
tools/upnp_smoke.py target/release/sutge-renderer  # UPnP over the network, no audio
```

The end-to-end tests (`src/itest.rs`) run the real playback engine against a
local HTTP server and a memory DAC that accepts only what the E30 II Lite
accepts. They check that what is heard is byte for byte what was sent: PCM,
DSD64 as `DSD_U32_BE`, gapless chaining, format changes, seek by Range,
resuming a dropped connection at the exact byte, pause, and refusing invalid DSD.

## Install

```sh
sudo install -m 755 target/release/sutge-renderer /usr/local/bin/
sudo install -m 644 dist/sutge-renderer.conf /etc/
sudo install -m 644 dist/sutge-renderer.service /etc/systemd/system/
sudo systemctl daemon-reload && sudo systemctl enable --now sutge-renderer
```

The unit conflicts with `sutge-render`, `gmrender-audirvana` and DietPi's
`gmediarender`: only one renderer can hold the DAC.

For a Topping USB DAC (E30 II Lite, D10s) that should go to standby when idle and
wake up on Play:

```sh
sudo install -m 644 dist/90-topping-usb-dac.rules /etc/udev/rules.d/
sudo udevadm control --reload && sudo udevadm trigger --action=add --subsystem-match=usb
```

The DAC reconnects to USB as it wakes up; the renderer waits for it and plays on
(requirement A-DAC-1 in the specification). Woken up within a minute of being
suspended it stays silent instead; set `wake_reset_seconds=75` in the config so
the renderer forces it to reconnect first (A-DAC-2).
