# CLAUDE.md

sutge-renderer: a UPnP AV renderer written from scratch in Rust, made only to be
Audirvāna's companion. It implements exactly what Audirvāna uses, nothing more.
The specification is `docs/audirvana-spec.md`; every behaviour cites a
requirement (`A-…`) and has a test.

## System

- Raspberry Pi 4 (1 GB), DietPi on Debian 13 (Trixie), arm64.
- DAC Topping E30 II Lite, `hw:CARD=Lite,DEV=0`: PCM up to 768 kHz and native DSD
  as `DSD_U32_BE` up to DSD512 (705600 words/s). Hardware mixer `E30 II Lite`, index 0.
- Audirvāna 3.5.0 on Debian 13, i7-7700T, at 192.168.0.232. It serves audio from port 21871.
- Live renderer today (since 2026-12-19): this one, run from the build tree as the
  transient unit `sutge-renderer-test` (`--config ~/sutge-renderer-test.conf`; log:
  `sudo journalctl -u sutge-renderer-test`). Sutge-Render 0.3.0 (C++, `~/Sutge-Render`,
  service `sutge-render`) and gmrender-audirvana are stopped. Only one renderer
  can hold the DAC at a time. The Pi's clock is not NTP-synced: allow for an offset
  when comparing with Audirvāna's log.
- Listening tests and their reports (Spanish, with an English summary for
  Audirvāna) are in `docs/investigations/<date>-<topic>/`.
  Open issues are listed in `docs/pendientes.md`: add new ones there and remove
  them when fixed.
- Work as `dietpi` (group `audio`); `sudo` needs no password.
- Second renderer (since 2026-12-22): Raspberry Pi 3 Model B «HWW-RPiBDRM», 192.168.0.185,
  on Wi-Fi only, DAC Topping D10s (`hw:CARD=D10s,DEV=0`, native DSD up to DSD256, mixer
  `D10s ` with a trailing space). Installed as the real service `sutge-renderer`
  (`/usr/local/bin`, `/etc/sutge-renderer.conf`, UUID kept from the gmediarender it
  replaced); every other optional service there is disabled. Reach it from this Pi with
  `dbclient -i ~/.ssh/id_dropbear dietpi@192.168.0.185` (Dropbear: no OpenSSH, no scp;
  copy files with `dbclient … 'sudo tee <path>' < file`). The same aarch64 binary runs on both.
- Renderer names shown in Audirvāna: `HWW-RPiDSK` (this Pi, UUID pinned in the config so
  Audirvāna keeps its zone) and `HWW-RPiBDRM` (the Pi 3).
- Captures and Audirvāna logs used for the spec are in `~/audirvana-capture`.

## Repository

- `main` is the only branch. Commits use the noreply identity of tinker-net.
- Build and test: `cargo build --release` and `cargo test`. Rust 1.85 (Debian package).
  `tools/upnp_smoke.py target/release/sutge-renderer` checks the UPnP side of the
  real binary on port 49299 without playing audio (no DAC, no mixer).
- Layout: `format` (WAV/DFF headers), `pack` (container layout for the DAC, DSD
  guard), `alsa` (libasound FFI), `http` + `source` (streaming client with exact
  byte resume), `player` (engine thread), `transport` (AVTransport,
  RenderingControl, ConnectionManager), `upnp/` (SSDP, device HTTP, SOAP, GENA),
  `itest` (end-to-end tests with a memory DAC). `dist/` holds the config and unit.
- Dependencies: as few as possible. The UPnP stack (SSDP, HTTP, SOAP, GENA) and
  the WAV/DFF readers are written here, with no inherited code. libasound is
  used through its C API.

## Rules

1. **Bit-perfect.** Samples reach the DAC unchanged: no format conversion,
   dither, mixing or effects. Output goes straight to `hw:`, never `plughw:`,
   `default`, dmix or PulseAudio/PipeWire.
2. **No resampling.** The source rate and bit depth are kept. DSD goes out as
   native DSD (no DoP, no conversion to PCM).
3. **No software volume.** Volume is only the DAC's hardware mixer.
4. **Do not touch the live service without asking.** Ask before
   `systemctl start/stop/restart/enable/disable` or opening the DAC directly,
   unless the user has authorised it for the task in hand. Reading state
   (`systemctl status`, `journalctl`, `/proc/asound`) is allowed.
