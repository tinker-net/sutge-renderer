# What Audirvāna requires from a UPnP renderer

The specification sutge-renderer is built against. There is no public document from
Audirvāna, so every statement here comes from observing **Audirvāna 3.5.0 on
Linux** driving a renderer on the target Raspberry Pi. The sources are:

- packet captures of a full session on 2026-12-18 (`~/audirvana-capture` on the Pi):
  SSDP, SOAP, GENA and the HTTP audio requests, plus the payload of two DFF streams;
- Audirvāna's own debug log (Settings → debug logs), including debug-level lines
  from November 2026;
- gmrender-resurrect logs from the same installation (PCM, DSD64/DSD512, radio).

Anything not observed is **out of scope** until a capture shows Audirvāna using it.
Each requirement carries an ID (`A-…`) that a test must cite.

## 1. Discovery and description

- **A-DISC-1** Audirvāna (libupnp 22.4.1) searches with SSDP `M-SEARCH` continuously:
  537 searches in about 20 minutes. Every search must be answered for the root
  device, the device type `urn:schemas-upnp-org:device:MediaRenderer:1` and each
  service type, and the renderer must announce `ssdp:alive` periodically.
- **A-DISC-2** The description is fetched with `GET /description.xml`. Other UPnP
  clients on the LAN (for example Plex Media Server) fetch it too. They must be
  served, but they get nothing special.
- **A-DISC-3** Services used: AVTransport:1, RenderingControl:1 and
  ConnectionManager:1. No OpenHome service is used.

## 2. Control (SOAP)

Requests carry `Content-Type: text/xml; charset="utf-8"` and
`SOAPAction: "urn:schemas-upnp-org:service:<Service>:1#<Action>"`. `InstanceID` is
always `0`, and `Channel` is always `Master`.

| Action | Arguments seen | Count in the session |
|---|---|---|
| ConnectionManager `GetProtocolInfo` | none | 29 |
| AVTransport `SetAVTransportURI` | `CurrentURI`, `CurrentURIMetaData` (DIDL-Lite) | 42 |
| AVTransport `SetNextAVTransportURI` | `NextURI`, `NextURIMetaData`, also both **empty** to clear | 13 |
| AVTransport `Play` | `Speed=1` | 19 |
| AVTransport `Pause` | none | 10 |
| AVTransport `Stop` | none | 14 |
| AVTransport `Seek` | `Unit=REL_TIME`, `Target=H:MM:SS.mmm` | seen 2026-12-18 23:16 |
| AVTransport `SetPlayMode` | `NewPlayMode=NORMAL` | 14 |
| AVTransport `GetPositionInfo` | none | ~1 per second during playback |
| AVTransport `GetTransportInfo` | none | 145 |
| AVTransport `GetMediaInfo` | none | 15 |
| AVTransport `GetCurrentTransportActions` | none | 15 |
| RenderingControl `SetVolume` | `DesiredVolume` 0–100 | 18 |
| RenderingControl `SetVolumeDB` | `DesiredVolume` in 1/256 dB (for example `-3584` = −14 dB) | 25 |
| RenderingControl `SetMute` | `DesiredMute` 0/1 | 2 |
| RenderingControl `GetVolume`, `GetVolumeDB`, `GetVolumeDBRange`, `GetMute` | none | 74 / 72 / 29 / 74 |

Requirements:

- **A-CTL-1** `GetCurrentTransportActions` must never return an empty `Actions`
  list. Audirvāna logs an empty list as an error ("GetCurrentTransportActions
  error => setting default actions").
- **A-CTL-2** `Pause` must succeed in every state; at worst it does nothing.
  Answering 701 makes Audirvāna log "UPnP Error 701 pausing playback".
- **A-CTL-3** `SetPlayMode NORMAL` must succeed. Other modes may answer 712.
- **A-CTL-4** `SetNextAVTransportURI` with an empty URI clears the queued track.
  Audirvāna sends it after every track change and before every Stop.
- **A-CTL-5** `SetVolumeDB` and `GetVolumeDBRange` use the DAC mixer's real dB
  scale, in 1/256 dB units. The percentage and dB interfaces must agree with each other.
- **A-CTL-9** `SetVolume`/`GetVolume` (percent) follow loudness when the mixer has a
  dB scale, as alsamixer maps volumes (60 dB per decade: 50 % ≈ −18 dB). Mapping the
  percentage evenly over the raw steps left only 80–90 % usable with a −127 to 0 dB
  control (user, 2026-12-22). `GetVolume` answers the percentage last set while the
  mixer is still at the step it left.
- **A-CTL-10** With `dsd_volume=off` (the default), DSD plays with the DAC's mixer at
  0 dB: the user's level is kept before the DAC is set up for DSD and put back before it
  is set up for PCM (also in a gapless DSD→PCM change) and when it is closed. While DSD
  plays, `SetVolume`/`SetVolumeDB` are answered OK and ignored, and reads return the kept
  level. The Topping D10s plays DSD at full level whatever its mixer says (2026-12-22).
  The kept level lives in memory: if the renderer dies during DSD the mixer stays at 0 dB.
- **A-CTL-6** `Seek` with `REL_TIME` must resume in well under a second (see A-HTTP-5).
- **A-CTL-7** Audirvāna parks a test URI after each Stop and before each track,
  and never plays it: `audioTest.pcm`, `audio/L16;channels=2;rate=44100`,
  DLNA.ORG_PN=LPCM. Accepting it must not open the DAC or fetch the URI.
- **A-CTL-8** `SetAVTransportURI` with a new track drops the queued track. Audirvāna
  does not always clear it first: on 2026-12-21 at 23:37:25 it sent `Stop` and a radio
  URI with `audio_f_280` still queued, and when the radio ended at once the renderer
  asked for that deleted track (six `404`s).

## 3. Events (GENA)

- **A-EVT-1** Audirvāna subscribes to AVTransport and RenderingControl with
  `CALLBACK: <http://<host>:21871/>` and `TIMEOUT: Second-1801`. It renews and
  unsubscribes: 48 SUBSCRIBE and 13 UNSUBSCRIBE in the session. Every SID it
  renews must stay valid, and an unknown SID answers 412.
- **A-EVT-2** `LastChange` is evented for both services. The callback is the same
  port that serves the audio, so events must be short and must not block playback.

## 4. Audio delivery (HTTP)

Audirvāna serves audio from its own libupnp web server, port 21871 in this
installation:

```
HTTP/1.1 200 OK
Content-Length: <n>
Accept-Ranges: bytes
Content-Type: audio/wav | audio/dff
Server: ... libupnp/22.4.1
X-User-Agent: redsonic
Connection: close
```

There is no ETag, and `Last-Modified` is the time of the request.

- **A-HTTP-1** **One stream at a time.** A new request for a track ends the
  previous response. The next track must be opened only after the current
  response has been fully received.
- **A-HTTP-2** **Measured delivery.** Audirvāna reads its source in 1 MiB blocks
  and logs how far the renderer has read compared with what it is playing ("sending
  audio from 2:27 playing 2:23 loaded to 2:37"). Reading beyond what it has prepared
  is logged as "read past the loaded audio". The renderer must read continuously,
  with a bounded lead.
- **A-HTTP-3** **Two ways of chaining tracks**, and both must work:
  - *Per-track URIs:* `audio_<k>_<n>.wav|dff`, with the true `Content-Length`,
    chained through `SetNextAVTransportURI`.
  - *Continuous "gapless" stream:* `gaplessAudio_<k>_<n>.dff|wav`, one response
    that carries several tracks. Its `Content-Length` is about INT64_MAX
    (`9223372036854759546`), the DFF `FRM8` and `DSD ` chunk sizes are the same,
    the DIDL `duration` is meaningless (`129963:36:39`, or even negative), and the
    title is "Audirvana gapless playback". These sizes must never be trusted as
    lengths.
  
  `<k>` is `f` for library files and `r` for internet radio.
- **A-HTTP-4** **Live streams have an edge.** Radio and gapless streams are "live"
  in Audirvāna. It answers a read only inside the data it has already decoded or
  exactly at the decoded edge, and answers anything else with end of stream ("UPnP
  live read: N is neither decoded nor at the decoded edge, answering end of
  stream"). After a disconnection, the only valid continuation is a `Range`
  request at the exact next byte, made at once. A restart from byte 0 can never succeed.
- **A-HTTP-5** **Seek by range.** `Accept-Ranges: bytes` is advertised. A seek
  must become one `Range` request at the byte computed from the target time:
  - WAV: data offset + frames × block align;
  - DFF: data offset + floor(t × fs / 8) × channels.

  It must not re-download from the start and discard. The current renderer takes
  4.6 s to seek to 1:04 in DSD64 that way. Whether ranges are honoured on gapless
  streams still has to be verified.
- **A-HTTP-6** **The HTTP status is not enough.** On some failures Audirvāna sends
  `200 OK` and closes without a body, or closes in the middle of a "live"
  response. The renderer must check the bytes it actually received.

## 5. Formats

- **A-FMT-1** PCM arrives as `audio/wav` (RIFF, integer PCM). The session used
  352.8 kHz / 32-bit; earlier sessions used 44.1–768 kHz. Advertise `audio/wav`
  and `audio/x-wav`.
- **A-FMT-2** DSD arrives as `audio/dff`: DSDIFF 1.5, `CMPR "DSD "`, stereo
  `SLFT SRGT`, byte-interleaved, MSB first. Rates are DSD64 (2822400) to DSD512
  (22579200). It goes to ALSA as native DSD (`DSD_U32_BE` on the E30 II Lite,
  where DSD512 = 705600 words/s). No DoP, no conversion.
- **A-FMT-3** Audirvāna decodes everything itself, so FLAC, DSF and every other
  container are out of scope.
- **A-FMT-4** **Invalid DSD guard.** Audirvāna 3.5.0 can send DSD payloads that are
  not audio. Radio upsampled to DSD64 arrives with three bytes of `0x00` out of
  every four, then only zeros. Radio upsampled to DSD512 arrives with no data at
  all. Without changing a single byte it passes on, the renderer must refuse to
  start or keep playing a DSD stream whose channel is constant `0x00`, and report
  a clear error instead of sending noise or DC to the amplifier.

## 6. Transport state as Audirvāna sees it

- **A-STATE-1** After the last track ends naturally, the state is STOPPED and the
  finished URI stays the current URI until Audirvāna changes it.
- **A-STATE-2** `GetPositionInfo` keeps `TrackURI`, `RelTime` and `TrackDuration`
  consistent across a gapless change. The position of the new track starts at 0
  when that track's audio reaches the DAC, not when it is downloaded.
- **A-STATE-3** Transport errors set `CurrentTransportStatus=ERROR_OCCURRED` and
  STOPPED. They do not leave the transport in PLAYING.

## 7. Audio path (the rules of this project)

- Bit-perfect: direct `hw:` ALSA output, never `plughw`, dmix or a sound server.
- No resampling and no format change. DSD stays native DSD.
- No software volume: only the DAC's hardware mixer.
- An underrun must refill a margin before restarting, instead of restarting with
  an almost empty buffer.

## 8. The DAC

- **A-DAC-1** **A DAC waking up from standby may reconnect.** With USB autosuspend
  (udev rule `power/control=auto`), the kernel suspends the E30 II Lite 2 s after
  the device is closed and the DAC goes to standby. Opening it resumes it and the
  DAC wakes up, but 0.2 to 1.1 s later it leaves the USB bus and comes back about
  0.8 s after that (measured twice on 2026-12-20), and the
  stream fails with `Input/output error`. Audirvāna then sends `Stop` and clears
  its queue, so the first Play only switches the DAC on. When the device is lost
  within 5 s of being opened, the renderer keeps the track and the transport in
  TRANSITIONING, waits up to 10 s for the card to return, and plays on from the
  position heard (one ranged request). A DAC lost later, or not back in time, is
  an error as in A-STATE-3. The rule is `dist/90-topping-usb-dac.rules`.
- **A-DAC-2** **Woken too soon, the DAC stays silent.** The E30 II Lite goes to
  standby 60 s after the kernel suspends it. Resumed within that minute, it does
  not reconnect: it takes the stream without any error and plays nothing, for
  this track and the next ones, until its next real standby. Forcing a USB
  reconnect (`authorized` 0 then 1) cures it. With `wake_reset_seconds=N`, when a
  track starts, the device is closed and suspended, and it was released less than
  N s ago, the renderer forces that reconnect and plays once the DAC is back
  (as in A-DAC-1), from the requested position. The udev rule lets group `audio`
  write `authorized`. Measured 2026-12-21: back 0.76 s after the reconnect.
  The renderer only knows when it released the DAC since it started.
