# Follow-up: DSD512 "SDM filter has diverged" and the end-of-queue sequence, tested with my new renderer

Tests from 18 to 21 December 2026, Audirvāna 3.5.0 (Linux) to a UPnP renderer on a
Raspberry Pi.

## 1. Summary

Since my first report I have written a new UPnP renderer, **Sutge Renderer**, built for
Audirvāna. It logs every SOAP action, every audio request and every end of stream to the
millisecond. With it I repeated two series of tests and looked again at the podcast problems.

1. **DSD512: micro-dropouts preceded by "SDM filter has diverged".** I played the same track,
   upsampled to DSD512, through three different renderers. The warning and the dropout show up
   with all three, and none of them reports an underrun or a network interruption. **The
   dropout comes from Audirvāna's sigma-delta modulator:** it is already in the DSD data sent
   to the renderer.
2. **End of album: the last track plays in full.** This repeats the "complete album" test from
   my first report. The last track reached its natural end (`2:02.253 of 2:02.253`), and
   Audirvāna sent `Stop` **38 ms later**, followed by an empty `NextURI` and then an empty
   `CurrentURI`. That sequence is the **normal end-of-queue cleanup**, not a sign of
   truncation. The early-stop hypothesis (H2) was not reproduced.
3. **Podcasts: the problems were on Audirvāna's side too** (§6). On 19 December an episode was
   cut at 8:35 because Audirvāna did not resume an interrupted download. On 20 December its
   loading of the source slowed down while the renderer kept receiving audio at exactly the
   playback rate.

The appendix (§8) covers two things unrelated to Audirvāna that help read the logs: a harmless
kernel USB message at the end of every queue, and how the Topping E30 II Lite DAC behaves when
it wakes up.

## 2. Setup

| Item | Details |
|---|---|
| Server | Audirvāna 3.5.0 on Debian 13 (Intel i7-7700T). Test 2: Universal Gapless off |
| Renderer | Sutge Renderer 0.1.0 on a Raspberry Pi 4 (1 GB), DietPi / Debian 13 |
| DAC | Topping E30 II Lite over USB: PCM up to 768 kHz, native DSD up to DSD512 (`DSD_U32_BE`) |
| Remote | Test 2: my own Audirvāna Remote client, **not** the official Android app (see §7) |
| Clock | The Pi was not NTP-synced, so renderer and Audirvāna times can differ by a few seconds. This does not affect the conclusions |

## 3. The renderer as a measuring instrument

Sutge Renderer is written in Rust from scratch, with no inherited code. It implements only
what Audirvāna uses, following a specification I wrote from captures of Audirvāna 3.5.0. What
makes its logs reliable for this report:

- **Bit-perfect.** Direct ALSA `hw:` output, with no conversion, resampling, mixing or software
  volume. DSD stays native DSD. Samples are only placed in the container the DAC accepts (for
  example 16-bit samples in the top of a 32-bit word).
- **Logs with millisecond timestamps:**
  - every SOAP action received (`SetAVTransportURI`, `SetNextAVTransportURI`, `Stop`, etc.);
  - every HTTP audio request, with its byte range and how it ended (`complete`, dropped,
    resumed);
  - every underrun, with how much downloaded audio was still waiting;
  - the **exact position in the track** at every `Stop`, pause or seek, for example
    `stop at 7:28.912 of 7:29.000`;
  - the natural end, for example `played to the end (2:02.253 of 2:02.253)`.
- **Resume at the exact byte** if Audirvāna drops an audio connection.
- **42 end-to-end tests** with a simulated DAC, which check byte for byte that what is "heard"
  is what was sent (PCM, DSD64, gapless, seek, resume, pause).

So it is a reliable witness. If audio is cut or truncated, the log shows it. If the log shows
nothing, the renderer received and played everything Audirvāna sent.

## 4. Test 1: DSD512 and "SDM filter has diverged"

Night of 18 to 19 December 2026.

### 4.1 Symptom

In DSD512 I heard micro-dropouts, each one preceded about a minute earlier by this warning in
Audirvāna's log:

```
[warning]: SDM filter has diverged on channel 1 => resetting it
```

### 4.2 Method: the same track through three renderers

Track: "césped falso" by Aiko el grupo (album "Señales Brutales"), 2:46. In DSD512, Audirvāna
serves it as a DFF file of **938,366,850 bytes**. The same size in every per-track run confirms
that it was the same track each time. Only one renderer used the DAC at a time.

| Renderer | Mode used by Audirvāna | SDM warning | Dropout heard | Renderer underruns |
|---|---|---|---|---|
| Sutge Renderer (Rust) | per track (`audio_f_N.dff`) | yes | yes | none |
| Sutge Renderer with Sutge-Render's identity | per track | yes | not noted | none |
| Sutge-Render 0.3.0 (C++) | continuous gapless stream (`gaplessAudio_f_0.dff`) | yes | yes | none |
| gmrender-resurrect (GStreamer) | per track | yes | yes (probably) | none |

Example with Sutge Renderer:

```
00:05:59.893 GET audio_f_0.dff from byte 0: HTTP 200, length Some(938366850)
00:05:59.910 DSD512 (22579200 Hz) 2 ch -> DSD_U32_BE @ 705600 Hz
00:07:28.789 Pause
```

SDM warning at 00:06:21, dropout at about 00:07. Between the start and the pause there is **not a
single line** in the log: no underrun, no network interruption, no resume. The DAC always had
data.

### 4.3 Hypotheses ruled out

| Hypothesis | Check | Result |
|---|---|---|
| Renderer underrun | timestamped log with the audio still waiting | ruled out: no underrun |
| Network drop or badly joined resume | log of every request and how it ended | ruled out: no drop |
| DSD packing error | byte-for-byte tests, DSD64 and DSD512 as `DSD_U32_BE` | ruled out: that would be continuous noise, not an isolated dropout |
| Different per-device settings in Audirvāna | Sutge Renderer run with Sutge-Render's UUID and name | ruled out: same warning |
| Per-track mode versus continuous stream | Sutge-Render 0.3.0 gets a continuous stream | ruled out: same warning in both modes |
| A renderer problem regardless of format | same renderer, upsampling to PCM 352.8 kHz | ruled out: no warning in PCM (no SDM involved) |
| **Audirvāna's SDM diverges on this track in DSD512** | three renderers, two modes, no underruns | **confirmed** |

### 4.4 Explanation

To convert PCM to DSD, Audirvāna uses a sigma-delta modulator (SDM). A high-order modulator can
become unstable on passages close to full scale. Audirvāna then resets the filter ("resetting
it"), which creates a discontinuity in the DSD stream: the micro-dropout.

Audirvāna computes the conversion **ahead** of playback. The warning is logged when that part is
computed, and the dropout is heard about 40 to 60 s later, when that passage reaches the DAC. A
bit-perfect renderer can neither cause nor fix this dropout: it is already in the bytes it
receives.

**Update, 21 December (after the forum replies):** the zone used **filter type B 7th order**
(the same as C) with a **-3 dB** safe volume reduction before DSD upsampling, settings I had not
taken into account. Same track, one change at a time: B7 at -3 dB and at -6 dB (two runs) give
the warning at the same instant every time; **A 4th order and B 4th order at -3 dB give no
warning**. The cause is the modulator's high order, not the headroom. Details in
`docs/investigations/2026-12-21-modulador-dsd512/`.

## 5. Test 2: end of album and the Stop / empty-URI sequence

Evening of 20 December 2026.

### 5.1 What the test had to check

My first report (24 November 2026) described a sequence Audirvāna sends when it resets a
renderer: `Stop` → empty `SetNextAVTransportURI` → empty `SetAVTransportURI` → `audioTest.pcm`.

The question was whether this sequence can arrive **before** the real end of an album's last
track, which would explain truncated album endings (hypothesis H2). A November capture with
gmrender already showed the sequence right after a natural end. This test repeats the "complete
album" run with Sutge Renderer, which logs the exact position when `Stop` arrives.

### 5.2 What happened

A 12-track Steven Wilson album, played from start to finish without interruption from 22:17:39
to 23:11:53, in PCM 352.8 kHz / 32-bit. Each track is served as its own URI (`audio_f_N.wav`)
and chained without a gap through `SetNextAVTransportURI`.

| Time | Event (renderer log) |
|---|---|
| 23:09:51.255 | `now playing audio_f_194.wav (gapless) "The Old God Is Buried"` (last track) |
| — | Audirvāna sends no further `SetNextAVTransportURI`: end of the queue |
| 23:11:50.178 | Download of the last track complete (345,047,852 bytes, `complete`). About 3.2 s of audio left in the buffer |
| 23:11:53.424 | `played to the end (2:02.253 of 2:02.253)`: **natural end** |
| 23:11:53.462 | Audirvāna's `Stop` (**+38 ms**) |
| 23:11:53.463 | `SetNextAVTransportURI` with an empty `NextURI` |
| 23:11:53.465 | `SetAVTransportURI` with an empty `CurrentURI` |

### 5.3 Checks

- **Downloads:** all 12 completed, with no resume and no underrun.
- **No audio lost:** the 12 track durations (computed from the file sizes) add up to
  **54:13.59**. The real time from the start to the natural end was **54:13.78**. The 0.19 s
  difference over almost an hour is the time the renderer takes to notice each track change.
- **Audirvāna's log:** no errors during the session. Its only errors that day
  (`Remote: event websocket lost` at 19:00, 19:21 and 21:25, and
  `RemoteServer: received malformed /view/stack request` at 21:10) all came at least 50 minutes
  earlier. No `ended for good` line. No HTTP 401.
- **`audioTest.pcm`:** this time Audirvāna did not assign the test URI after clearing the URIs.
  In November it did so 40 ms later.
- **A harmless oddity:** at the start, Audirvāna announced `audio_f_183.wav` as the next track,
  then replaced it 1.3 s later with `audio_f_184.wav`, with the same title. `audio_f_184.wav` is
  the one that played.

### 5.4 Conclusion of test 2

The `Stop` → empty `NextURI` → empty `CurrentURI` sequence is the **normal end-of-queue
cleanup**, sent a few milliseconds **after** the natural end. Seeing it in a log does not prove a
truncation. Only a `Stop` arriving before the natural end would, and Sutge Renderer now shows
that directly (`stop at … of …`).

The only real case of a track stopping early that I have seen with this renderer was a podcast,
described in §6, and the cause was on Audirvāna's side.

## 6. Podcasts: the errors are on Audirvāna's side

Two podcast sessions (Internet MP3s, upsampled to PCM 352.8 kHz / 32-bit) showed problems. In
both, the renderer log shows that it received and played everything Audirvāna served.

### 6.1 Episode truncated at 8:35 (19 December)

| Time | Source | Event |
|---|---|---|
| 02:27:43.051 | Audirvāna | While preloading the episode from the podcast's CDN: `the connection from byte 0 ended after 8388608 bytes in 0.3 s (24101 kB/s): Stream error in the HTTP/2 framing layer, the download fails` |
| 02:27:46.601 | Audirvāna | `Fatal error reading audio file … aborting loading at frame 181753528` |
| 02:37:31.826 | Audirvāna | `UPnP trackId 36 ended for good at frame 181753528, 245.691267 s before its announced end` |
| 02:37:34 | renderer | Episode starts, chained without a gap |
| 02:46:06 | renderer | Truncated segment received in full (1,454,028,268 bytes), then a **44-byte** segment (WAV header only) |
| 02:46:10 | Audirvāna → renderer | `Stop`, empty `NextURI`, empty `CurrentURI`, instead of moving on to the next queue item, which had already been announced |

- **Audirvāna did not resume the download.** A `Range: bytes=8388608-` request to the same
  server, which accepts ranges, would have been enough.
- **The truncation is silent:** the log reports it, but the interface shows a normal ending.
  About **65 minutes** of the episode (74 min in total) were lost.
- **The CDN error was transient:** a few minutes later the same file downloaded in full from
  the Pi, over both HTTP/2 and HTTP/1.1.
- **The renderer did the right thing:** it read at the normal rate, chained the segments
  without a gap and stopped only when Audirvāna told it to. No underruns or resumes all night.

**Conclusion: this episode's cut is entirely Audirvāna's doing.** It gave up the download after a
transient network error, ended the track silently 65 minutes early, then stopped the whole
queue. The renderer had nothing to do with it: it played every last byte Audirvāna served.

### 6.2 Slow loading (20 December)

At about 23:22, during another episode, Audirvāna's interface showed the source **loading more
slowly**. On the renderer side, at the same time:

- audio was arriving from Audirvāna at exactly the playback rate: **2.83 MB/s measured** for
  2.82 MB/s needed;
- the first 2 GiB segment (2,147,467,300 bytes) arrived in full (`complete`), and the next one
  was chained without a gap;
- no download error, no resume, no truncation.

So the slowdown was in Audirvāna's download of the source from the Internet. This time it did not
interrupt playback. Had it fallen behind playback or broken off, it would have been the §6.1
case again.

The three short dropouts I heard during this podcast did not come from Audirvāna. They were
caused by a build running on the Raspberry Pi while I was listening (the renderer's network
buffer was full at that moment), and are off topic here.

### 6.3 What is not an error

Audirvāna splits a long episode into segments of about 2 GiB (12:40.9 each at 352.8 kHz /
32-bit), each served as its own URI and chained through `SetNextAVTransportURI`. The renderer
plays them without a gap: this splitting is normal.

## 7. Remote and WebSocket errors

During test 2, I controlled Audirvāna with **my own Audirvāna Remote client**, not the official
Android app. My client does not trigger the
`Remote: event websocket lost with error: Connection reset by peer` errors.

**Why my own client.** For more than a year, the Android app has kept losing its WebSocket event
channel (`event websocket lost … Connection reset by peer`) and getting HTTP 401s in bursts, up
to seven or eight error messages in a row on the phone. Yet it is the only way to control
Audirvāna. The Remote protocol (authentication, HTTP API and WebSocket event channel) is not
documented, and support did not provide an answer. So I had to **reverse-engineer** it to write
my own client. With that client, the WebSocket drops and the 401s are gone. The problem
therefore seems to lie in how the Android app handles its session, not in the network or the
server.

**So the absence of Remote errors during the session is down to the client I used.** It says
nothing about the Android app, or about hypothesis H4 (a Remote error triggering a reset of the
UPnP session). To evaluate H4, the test has to be repeated with the official Android app,
checking whether each `event websocket lost` or HTTP 401 is followed by a `Stop`, empty URIs or
`audioTest.pcm` in the renderer log.

## 8. Appendix: observations unrelated to Audirvāna

### 8.1 Kernel USB message at the end of the queue

```
23:11:53.428 xhci_hcd 0000:01:00.0: ERROR Transfer event for disabled endpoint slot 2 ep 1
```

- It appears about 4 ms after every **natural end** of a queue, when the renderer closes the DAC
  after draining it (`snd_pcm_drain`), and before Audirvāna's `Stop`.
- It never appears on a mid-track `Stop` (`snd_pcm_drop`).
- It also appears with gmrender-resurrect, Sutge-Render and MPD.

It is a harmless race in the Raspberry Pi's USB controller when the audio channel is closed,
after all audio has played. It is a **consequence** of closing the device, not the cause of any
dropout. No action is planned.

### 8.2 The Topping E30 II Lite waking up

With Audirvāna, the E30 II Lite did not seem to wake from standby on the first Play. The
measurements of 20 and 21 December show why. This comes from the DAC's firmware, not from
Audirvāna.

- With USB autosuspend (udev rule `power/control=auto`), the kernel suspends the DAC 2 s after
  it is closed, and the DAC goes to standby **60 s later**.
- **Woken from full standby,** the DAC powers on but **reconnects to USB**. It drops off the
  bus 0.18 to 1.22 s after being opened (four measurements) and comes back about 0.7 s later.
  The current stream fails (`Input/output error`), Audirvāna sends `Stop` and clears its queue,
  and you have to press Play a second time.
- **Woken within the minute after the suspend,** the DAC does not reconnect. It accepts the
  stream without any error but **stays silent** until its next full standby. A forced USB
  reconnect brings it back.

Sutge Renderer now handles both cases:
- if the DAC disappears within 5 s of being opened, the renderer keeps the track, waits for the
  DAC to come back (10 s at most) and carries on where it was;
- if the DAC has been suspended for less than 75 s when a track starts, the renderer forces the
  reconnect before sending any audio.

One Play is now enough: sound after about 2.2 s from full standby, and about 0.8 s within the
critical minute. With other renderers, or with Audirvāna's local output, the first Play is still
lost with this DAC.

## 9. Questions for the Audirvāna team

1. **SDM in DSD512:** is any stabilisation of the modulator planned for passages close to full
   scale? For example some headroom before conversion, a lower-order modulator as an option, or
   a reset without an audible discontinuity.
   *Update: headroom before conversion and lower-order modulators already exist as settings
   ("Safe volume reduction" and "DSD Sigma-Delta Modulator Filter Type"); a 4th-order modulator
   removes the warning on this track. The question about a reset without a discontinuity stands.*
2. **End of queue:** can you confirm that `Stop` → empty `NextURI` → empty `CurrentURI` is sent
   only after the renderer reports the end of playback? Under what conditions is `audioTest.pcm`
   assigned afterwards, and why not every time?
3. **Internet sources:** why is an interrupted download not resumed with a `Range` request from
   the last byte received, instead of ending the track silently (`ended for good`)? Could the
   interface at least show an error?
4. **Remote:** can the Android app's `event websocket lost` and HTTP 401 errors trigger a reset
   of an active zone's UPnP session?
5. **Remote protocol:** can you fix how the Android app handles the WebSocket channel and
   authentication, and publish documentation of the protocol (authentication, API, events) for
   third-party clients? I had to rebuild it by reverse engineering.

## 10. Data

The detailed reports and raw logs are in Sutge Renderer's public repository,
[tinker-net/sutge-renderer](https://github.com/tinker-net/sutge-renderer), in
`docs/investigations/`:

- `2026-12-19-sdm-dsd512/`: detailed report of test 1 (in Spanish) and the renderer logs.
- `2026-12-21-modulador-dsd512/`: modulator order and safe volume reduction tests (in Spanish,
  with an English summary), the renderer log, the SDM warnings and the debug info excerpt.
- `2026-12-20-repeticion-disco-completo/`: detailed report of test 2 (in Spanish), the renderer
  log during the album, Audirvāna's errors that day, the kernel USB log and the E30 II Lite
  wake-up measurements.
- `2026-12-19-podcast-descarga-cortada/`: the truncated podcast (`ended for good`), with the
  excerpt from Audirvāna's log.

Audirvāna's full log for the night of test 1 contains links with tokens. I can share it once
they are removed.

*As with my first report, Spanish is my native language. This one was written with the help of
Claude.*
