//! The playback engine: one thread that owns the DAC.
//!
//! It plays the current track, opens the queued one only after the current
//! response has fully arrived (A-HTTP-1), chains them without a gap when the
//! format is the same, seeks with one ranged request (A-HTTP-5), gathers a margin
//! before the device starts and after an underrun, and reports the position of
//! what has actually been heard (A-STATE-2).

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::alsa::{AlsaPcm, Mixer, MixerLevel, PcmSettings, Written};
use crate::format::{self, Format, Header};
use crate::pack::{self, DeviceFormat, DsdGuard};
use crate::source::{Chunk, Source, SourceOptions};

/// What the player needs from the DAC; ALSA in production, memory in tests.
pub trait Output: Send {
    fn configured_for(&self, source: &Format) -> bool;
    fn configure(&mut self, source: &Format) -> Result<DeviceFormat, String>;
    fn write(&mut self, bytes: &[u8]) -> Result<Written, String>;
    fn wait(&mut self, ms: i32);
    fn delay(&mut self) -> u64;
    fn pause(&mut self, on: bool) -> Result<bool, String>;
    fn drain_step(&mut self) -> Result<bool, String>;
    fn reset(&mut self) -> Result<(), String>;
    fn close(&mut self);
    /// The DAC is on the system (a USB DAC vanishes while it reconnects).
    fn present(&self) -> bool {
        true
    }
    /// Before opening a closed device: if the DAC may be stuck silent (A-DAC-2),
    /// force it to reconnect. True when a reconnect was started.
    fn wake(&mut self) -> bool {
        false
    }
}

/// A-CTL-10: DSD plays with the DAC's mixer at 0 dB, and the level the user had
/// is put back before any PCM plays again. Many DACs (the Topping D10s) play DSD
/// at full level whatever the mixer says, so a low level would only be a trap for
/// the next PCM track.
pub struct DsdVolume {
    pub device: String,
    pub control: String,
    pub index: u32,
    /// The user's level while DSD plays, shared with the transport, which shows it
    /// and ignores changes until it is put back.
    pub held: Arc<Mutex<Option<MixerLevel>>>,
}

impl DsdVolume {
    fn open(&self) -> Option<Mixer> {
        Mixer::open(&self.device, &self.control, self.index).map_err(|e| log!("player: DSD volume: {e}")).ok()
    }

    /// Before DSD: remember the user's level (once) and open the mixer fully.
    fn enter(&self) {
        let mut held = self.held.lock().unwrap();
        let Some(mixer) = self.open() else { return };
        let Ok(level) = mixer.level() else { return };
        if held.is_none() {
            *held = Some(level);
            log!("player: DSD: mixer to its maximum, level {} kept for PCM", show_level(&level));
        }
        if let Err(e) = mixer.set_raw(level.raw_max) {
            log!("player: DSD volume: {e}");
        }
    }

    /// Before PCM or after closing: put the user's level back.
    fn leave(&self) {
        let mut held = self.held.lock().unwrap();
        let Some(saved) = *held else { return };
        let Some(mixer) = self.open() else { return }; // kept: tried again next time
        match mixer.set_raw(saved.raw) {
            Ok(()) => {
                *held = None;
                log!("player: mixer back to {}", show_level(&saved));
            }
            Err(e) => log!("player: DSD volume: {e}"),
        }
    }
}

fn show_level(level: &MixerLevel) -> String {
    match level.centidb {
        Some((db, _, _)) => format!("{:.2} dB", db as f64 / 100.0),
        None => format!("step {}", level.raw),
    }
}

pub struct AlsaOutput {
    pub pcm: AlsaPcm,
    /// `None` with `dsd_volume=on` or without a mixer.
    pub dsd_volume: Option<DsdVolume>,
    pub settings: PcmSettings,
    /// A-DAC-2: force a USB reconnect when the device is opened while suspended
    /// and was closed less than this long ago. `None`: never.
    pub wake_reset: Option<Duration>,
    pub closed_at: Option<Instant>,
}

impl Output for AlsaOutput {
    fn configured_for(&self, source: &Format) -> bool {
        self.pcm.configured_for(source)
    }
    fn configure(&mut self, source: &Format) -> Result<DeviceFormat, String> {
        if let Some(v) = &self.dsd_volume {
            if matches!(source.encoding, format::Encoding::Dsd) {
                v.enter();
            } else {
                v.leave();
            }
        }
        let f = self.pcm.configure(source, &self.settings)?;
        log!(
            "{source} -> {} @ {} Hz, buffer {} frames, period {}",
            pack::alsa_format::name(f.alsa),
            f.rate,
            self.pcm.buffer_frames,
            self.pcm.period_frames
        );
        Ok(f)
    }
    fn write(&mut self, bytes: &[u8]) -> Result<Written, String> {
        self.pcm.write(bytes)
    }
    fn wait(&mut self, ms: i32) {
        self.pcm.wait(ms)
    }
    fn delay(&mut self) -> u64 {
        self.pcm.delay()
    }
    fn present(&self) -> bool {
        self.pcm.present()
    }
    fn wake(&mut self) -> bool {
        let Some(window) = self.wake_reset else { return false };
        let Some(closed) = self.closed_at else { return false };
        let ago = closed.elapsed();
        if ago >= window {
            return false;
        }
        let Some(usb) = self.pcm.usb_device() else { return false };
        let status = std::fs::read_to_string(usb.join("power/runtime_status")).unwrap_or_default();
        if status.trim() != "suspended" {
            return false;
        }
        log!("player: the DAC was released {:.1} s ago and is suspended: it may be stuck silent, forcing it to reconnect", ago.as_secs_f64());
        let authorized = usb.join("authorized");
        let result = std::fs::write(&authorized, "0").and_then(|_| {
            std::thread::sleep(Duration::from_millis(300));
            std::fs::write(&authorized, "1")
        });
        if let Err(e) = result {
            log!("player: cannot reconnect the DAC through {}: {e}", authorized.display());
            return false;
        }
        self.closed_at = None;
        true
    }
    fn pause(&mut self, on: bool) -> Result<bool, String> {
        self.pcm.pause(on)
    }
    fn drain_step(&mut self) -> Result<bool, String> {
        self.pcm.drain_step()
    }
    fn reset(&mut self) -> Result<(), String> {
        self.pcm.reset()
    }
    fn close(&mut self) {
        if self.pcm.device_format.is_some() {
            self.closed_at = Some(Instant::now());
        }
        self.pcm.close();
        if let Some(v) = &self.dsd_volume {
            v.leave();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub uri: String,
    pub metadata: String,
    /// Duration from the DIDL metadata, used when the stream has no real length.
    pub duration_hint_ms: Option<u64>,
}

pub enum Command {
    Play { track: Track, start_ms: u64 },
    SetNext(Option<Track>),
    Pause,
    Resume,
    Stop,
    Seek(u64),
    Skip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayState {
    Stopped,
    Transitioning,
    Playing,
    Paused,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub state: PlayState,
    pub track: Option<Track>,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub error: Option<String>,
    pub format: Option<Format>,
    pub ended: bool,
    pub underruns: u64,
    /// The queued track has started (gapless or Skip): it is now `track`.
    pub advanced: u64,
}

impl Default for Status {
    fn default() -> Self {
        Status { state: PlayState::Stopped, track: None, position_ms: 0, duration_ms: None, error: None, format: None, ended: false, underruns: 0, advanced: 0 }
    }
}

#[derive(Clone, Copy)]
pub struct PlayerOptions {
    pub prebuffer_ms: u64,
    pub source: SourceOptions,
    /// How long to wait for a DAC that vanished just after being opened (A-DAC-1).
    pub dac_return: Duration,
}

/// A DAC lost this soon after being opened is taken as waking up from standby
/// (the E30 II Lite reconnects to USB 0.2 to 1.1 s after it is resumed).
const WAKE_GRACE: Duration = Duration::from_secs(5);

/// A track waiting for its DAC to come back.
struct Recovery {
    track: Track,
    from_ms: u64,
    deadline: Instant,
    error: String,
}

pub type Notify = Box<dyn Fn() + Send>;

struct Current {
    track: Track,
    source: Source,
    header: Option<Header>,
    /// Resource offset of the next byte read from `source`.
    position: u64,
    start_ms: u64,
}

struct Queued {
    track: Track,
    source: Option<Source>,
}

struct Mark {
    /// Which track session this is; a new one for every track started or chained.
    generation: u64,
    frame: u64,
    track: Track,
    base_ms: u64,
    rate: u64,
    duration_ms: Option<u64>,
    format: Format,
}

enum AfterDrain {
    Stop { error: Option<String> },
    Continue,
}

struct Engine<O: Output> {
    out: O,
    options: PlayerOptions,
    status: Arc<Mutex<Status>>,
    notify: Notify,
    current: Option<Current>,
    queued: Option<Queued>,
    device: Option<DeviceFormat>,
    written: u64,
    marks: VecDeque<Mark>,
    pending: Vec<u8>,
    carry: Vec<u8>,
    packed: Vec<u8>,
    refill: bool,
    paused: bool,
    soft_paused: bool,
    draining: Option<AfterDrain>,
    guard: Option<DsdGuard>,
    last_report: Instant,
    /// Generation of the track last reported as current.
    reported: u64,
    generation: u64,
    /// The current track follows another one in the same session.
    chained: bool,
    /// When the engine last stopped (or played out); `None` while playing or once trimmed.
    idle_since: Option<Instant>,
    trimmed: bool,
    /// When the device was last opened from closed.
    opened_at: Option<Instant>,
    recovering: Option<Recovery>,
}

pub fn spawn<O: Output + 'static>(out: O, options: PlayerOptions, commands: Receiver<Command>, status: Arc<Mutex<Status>>, notify: Notify) {
    std::thread::Builder::new()
        .name("player".into())
        .spawn(move || {
            let mut engine = Engine {
                out,
                options,
                status,
                notify,
                current: None,
                queued: None,
                device: None,
                written: 0,
                marks: VecDeque::new(),
                pending: Vec::new(),
                carry: Vec::new(),
                packed: Vec::new(),
                refill: true,
                paused: false,
                soft_paused: false,
                draining: None,
                guard: None,
                last_report: Instant::now(),
                reported: 0,
                generation: 0,
                chained: false,
                idle_since: None,
                trimmed: false,
                opened_at: None,
                recovering: None,
            };
            engine.run(commands);
        })
        .expect("spawning player thread");
}

extern "C" {
    fn malloc_trim(pad: usize) -> std::ffi::c_int;
}

/// How long the engine stays stopped before giving freed buffers back to the system,
/// so the source threads of the last tracks have exited.
const TRIM_AFTER: Duration = Duration::from_secs(2);

/// m:ss.mmm, as the log shows positions.
fn clock(ms: u64) -> String {
    format!("{}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

/// ` "Title"` from the track's DIDL metadata, or nothing.
fn titled(track: &Track) -> String {
    let m = &track.metadata;
    let Some(start) = m.find("<dc:title>").map(|i| i + "<dc:title>".len()) else { return String::new() };
    let Some(len) = m[start..].find("</dc:title>") else { return String::new() };
    let t = m[start..start + len].replace("&amp;", "&").replace("&apos;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">");
    format!(" \"{t}\"")
}

fn sane_capacity(format: &Format) -> usize {
    (format.byte_rate() * 3).clamp(1 << 20, 32 << 20) as usize
}

impl<O: Output> Engine<O> {
    fn run(&mut self, commands: Receiver<Command>) {
        loop {
            let stopped = self.current.is_none() && self.draining.is_none();
            let idle = stopped || self.paused;
            if !stopped {
                self.idle_since = None;
                self.trimmed = false;
            } else if !self.trimmed && self.idle_since.get_or_insert_with(Instant::now).elapsed() >= TRIM_AFTER {
                self.trim();
            }
            let command = if idle {
                match commands.recv_timeout(Duration::from_millis(200)) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                commands.try_recv().ok()
            };
            if let Some(c) = command {
                self.apply(c);
                continue;
            }
            if self.current.is_none() && self.recovering.is_some() {
                self.retry();
            }
            if !idle {
                if let Err(e) = self.step() {
                    self.fail(e);
                }
            }
            self.report(false);
        }
    }

    /// Give the memory of the last tracks back to the system: the audio buffers of a
    /// 352.8 kHz stream are megabytes, and glibc keeps freed ones in its arenas.
    fn trim(&mut self) {
        self.trimmed = true;
        self.pending.shrink_to_fit();
        self.carry.shrink_to_fit();
        self.packed.shrink_to_fit();
        self.marks.shrink_to_fit();
        // SAFETY: malloc_trim only releases free memory held by the allocator.
        unsafe { malloc_trim(0) };
        log!("player: idle, memory trimmed");
    }

    fn opts(&self) -> SourceOptions {
        self.options.source
    }

    /// Where the current track stands, for the log: "at 7:28.912 of 7:29.000".
    fn where_now(&self) -> String {
        let s = self.status.lock().unwrap();
        if s.track.is_none() || s.state == PlayState::Stopped {
            return String::new();
        }
        format!(" at {} of {}", clock(s.position_ms), s.duration_ms.map_or("?".into(), clock))
    }

    fn apply(&mut self, command: Command) {
        match &command {
            Command::Play { track, start_ms } => log!("player: play {} from {start_ms} ms{}", track.uri, titled(track)),
            Command::SetNext(t) => log!("player: next = {}{}", t.as_ref().map_or("none", |t| t.uri.as_str()), t.as_ref().map_or(String::new(), titled)),
            Command::Pause => log!("player: pause{}", self.where_now()),
            Command::Resume => log!("player: resume{}", self.where_now()),
            Command::Stop => log!("player: stop{}", self.where_now()),
            Command::Seek(ms) => log!("player: seek to {ms} ms{}", self.where_now()),
            Command::Skip => log!("player: skip to next{}", self.where_now()),
        }
        if matches!(command, Command::Play { .. } | Command::Stop | Command::Skip) {
            self.recovering = None;
        }
        match command {
            Command::Play { track, start_ms } => self.start(track, start_ms),
            Command::SetNext(track) => {
                let same = match (&self.queued, &track) {
                    (Some(q), Some(t)) => q.track == *t,
                    (None, None) => true,
                    _ => false,
                };
                if !same {
                    self.queued = track.map(|track| Queued { track, source: None });
                }
            }
            Command::Pause => {
                if self.current.is_some() || self.draining.is_some() {
                    self.paused = true;
                    match self.out.pause(true) {
                        Ok(true) => {}
                        _ => {
                            // No hardware pause: discard the device buffer and refill on resume.
                            let played = self.played();
                            let _ = self.out.reset();
                            self.rebase(played);
                            self.soft_paused = true;
                        }
                    }
                    self.set_state(PlayState::Paused);
                }
            }
            Command::Resume => {
                if self.paused {
                    self.paused = false;
                    if self.soft_paused {
                        self.soft_paused = false;
                        self.refill = true;
                    } else if let Err(e) = self.out.pause(false) {
                        self.fail(e);
                        return;
                    }
                    self.set_state(PlayState::Playing);
                }
            }
            Command::Stop => {
                self.halt();
                let mut s = self.status.lock().unwrap();
                s.state = PlayState::Stopped;
                s.position_ms = 0;
                drop(s);
                (self.notify)();
            }
            Command::Seek(ms) => self.seek(ms),
            Command::Skip => {
                if let Some(q) = self.queued.take() {
                    self.start(q.track, 0);
                    self.status.lock().unwrap().advanced += 1;
                    (self.notify)();
                }
            }
        }
    }

    fn halt(&mut self) {
        self.current = None;
        self.draining = None;
        self.paused = false;
        self.soft_paused = false;
        self.pending.clear();
        self.carry.clear();
        self.marks.clear();
        self.out.close();
        self.device = None;
        self.written = 0;
        self.guard = None;
        self.chained = false;
        if let Some(q) = &mut self.queued {
            q.source = None;
        }
    }

    fn start(&mut self, track: Track, start_ms: u64) {
        self.halt();
        if self.out.wake() {
            // A-DAC-2: the DAC is reconnecting; play once it is back.
            let deadline = Instant::now() + self.options.dac_return;
            let error = "the DAC did not come back after a forced reconnect".to_string();
            self.recovering = Some(Recovery { track: track.clone(), from_ms: start_ms, deadline, error });
            let mut s = self.status.lock().unwrap();
            s.state = PlayState::Transitioning;
            s.track = Some(track);
            s.position_ms = start_ms;
            s.error = None;
            s.ended = false;
            drop(s);
            (self.notify)();
            return;
        }
        let source = Source::open(&track.uri, 0, 1 << 20, self.opts());
        self.current = Some(Current { track: track.clone(), source, header: None, position: 0, start_ms });
        self.refill = true;
        let mut s = self.status.lock().unwrap();
        s.state = PlayState::Transitioning;
        s.track = Some(track);
        s.position_ms = start_ms;
        s.duration_ms = None;
        s.error = None;
        s.ended = false;
        drop(s);
        self.generation += 1;
        self.reported = self.generation;
        (self.notify)();
    }

    fn seek(&mut self, ms: u64) {
        let Some(cur) = &mut self.current else { return };
        let Some(header) = cur.header else {
            cur.start_ms = ms;
            return;
        };
        let group = self.device.map_or(1, |d| d.group);
        let offset = header.offset_for(ms, group);
        let frames = (offset - header.data_offset) / header.format.frame_bytes();
        let actual_ms = frames * 1000 / header.format.frame_rate();
        cur.source = Source::open(&cur.track.uri, offset, sane_capacity(&header.format), self.options.source);
        cur.position = offset;
        let track = cur.track.clone();
        let duration = header.duration_ms().or(track.duration_hint_ms);
        let _ = self.out.reset();
        self.pending.clear();
        self.carry.clear();
        self.written = 0;
        self.marks.clear();
        self.draining = None;
        self.marks.push_back(Mark { generation: self.generation, frame: 0, track, base_ms: actual_ms, rate: self.device.map_or(1, |d| u64::from(d.rate)), duration_ms: duration, format: header.format });
        if let Some(q) = &mut self.queued {
            q.source = None;
        }
        if let Some(g) = &mut self.guard {
            *g = DsdGuard::new(header.format.channels, header.format.frame_rate() / 4);
        }
        self.refill = true;
        if self.paused {
            // Seeking while paused: stay paused at the new position.
            self.soft_paused = true;
        }
        let mut s = self.status.lock().unwrap();
        s.position_ms = actual_ms;
        if !self.paused {
            s.state = PlayState::Transitioning;
        }
        drop(s);
        (self.notify)();
    }

    fn fail(&mut self, error: String) {
        if self.wait_for_dac(&error) {
            return;
        }
        let error = match self.recovering.take() {
            Some(r) if r.error.contains("did not come back") => r.error,
            Some(r) => format!("{} (the DAC did not come back)", r.error),
            None => error,
        };
        log!("playback stopped: {error}");
        self.halt();
        let mut s = self.status.lock().unwrap();
        s.state = PlayState::Stopped;
        s.error = Some(error);
        drop(s);
        (self.notify)();
    }

    /// A DAC that vanishes right after being opened is waking up from standby and
    /// reconnecting (A-DAC-1): keep the track and wait for the DAC, instead of
    /// reporting an error to Audirvāna. True when the error was taken this way.
    fn wait_for_dac(&mut self, error: &str) -> bool {
        let now = Instant::now();
        if let Some(r) = &self.recovering {
            // A retry failed: keep waiting until the deadline.
            if now >= r.deadline {
                return false;
            }
            self.halt();
            return true;
        }
        let Some(cur) = &self.current else { return false };
        let fresh = self.opened_at.is_some_and(|t| now.duration_since(t) < WAKE_GRACE);
        let vanished = !self.out.present() || error.contains("No such device") || error.contains("Input/output error");
        if !fresh || !vanished {
            return false;
        }
        let track = cur.track.clone();
        let from_ms = self.status.lock().unwrap().position_ms;
        log!(
            "player: the DAC went away {} ms after being opened ({error}); waiting up to {} s for it to come back",
            self.opened_at.map_or(0, |t| now.duration_since(t).as_millis()),
            self.options.dac_return.as_secs()
        );
        self.halt();
        self.recovering = Some(Recovery { track, from_ms, deadline: now + self.options.dac_return, error: error.to_string() });
        self.set_state(PlayState::Transitioning);
        true
    }

    /// Start the waiting track again once its DAC is back.
    fn retry(&mut self) {
        let Some(r) = &self.recovering else { return };
        if !self.out.present() {
            if Instant::now() >= r.deadline {
                let error = r.error.clone();
                self.fail(error);
            }
            return;
        }
        let (track, from_ms) = (r.track.clone(), r.from_ms);
        log!("player: the DAC is back; playing again from {}", clock(from_ms));
        self.start(track, from_ms);
    }

    fn set_state(&self, state: PlayState) {
        let mut s = self.status.lock().unwrap();
        if s.state != state {
            s.state = state;
            drop(s);
            (self.notify)();
        }
    }

    fn played(&mut self) -> u64 {
        self.written.saturating_sub(self.out.delay())
    }

    /// After discarding the device buffer, restart the timeline at `played`.
    fn rebase(&mut self, played: u64) {
        // The frames still in the device are gone; the timeline restarts at what was heard.
        if let Some((mark, ms)) = self.position_at(played) {
            self.marks.clear();
            self.marks.push_back(Mark { frame: 0, base_ms: ms, ..mark });
        }
        self.written = 0;
        self.pending.clear();
    }

    fn position_at(&self, played: u64) -> Option<(Mark, u64)> {
        let mark = self.marks.iter().rev().find(|m| m.frame <= played).or(self.marks.front())?;
        let ms = mark.base_ms + played.saturating_sub(mark.frame) * 1000 / mark.rate.max(1);
        Some((Mark { track: mark.track.clone(), ..*mark }, ms))
    }

    fn report(&mut self, force: bool) {
        if !force && self.last_report.elapsed() < Duration::from_millis(100) {
            return;
        }
        self.last_report = Instant::now();
        if self.marks.is_empty() || self.paused {
            return;
        }
        let played = self.played();
        while self.marks.len() > 1 && self.marks[1].frame <= played {
            self.marks.pop_front();
        }
        let Some((mark, ms)) = self.position_at(played) else { return };
        let advanced = mark.generation > self.reported;
        let mut s = self.status.lock().unwrap();
        s.position_ms = ms;
        s.duration_ms = mark.duration_ms;
        s.format = Some(mark.format);
        if advanced {
            log!("player: now playing {} (gapless){}", mark.track.uri, titled(&mark.track));
            s.track = Some(mark.track.clone());
            s.advanced += mark.generation - self.reported;
            self.reported = mark.generation;
        }
        drop(s);
        if advanced {
            (self.notify)();
        }
    }

    /// One unit of work; returns quickly so commands are handled promptly.
    fn step(&mut self) -> Result<(), String> {
        if self.draining.is_some() {
            if !self.out.drain_step()? {
                self.out.wait(10);
                self.report(false);
                return Ok(());
            }
            self.report(true);
            let after = self.draining.take().unwrap();
            self.written = 0;
            self.marks.clear();
            match after {
                AfterDrain::Stop { error } => {
                    let reached = {
                        let s = self.status.lock().unwrap();
                        format!(" ({} of {})", clock(s.position_ms), s.duration_ms.map_or("?".into(), clock))
                    };
                    log!("player: played to the end{reached}{}", error.as_ref().map_or(String::new(), |e| format!(" after an error: {e}")));
                    self.halt();
                    let mut s = self.status.lock().unwrap();
                    s.state = PlayState::Stopped;
                    s.ended = error.is_none();
                    s.error = error;
                    drop(s);
                    (self.notify)();
                }
                AfterDrain::Continue => {}
            }
            return Ok(());
        }

        // Write what is already packed.
        if !self.pending.is_empty() {
            return self.flush();
        }

        let Some(cur) = &mut self.current else { return Ok(()) };

        // Header.
        if cur.header.is_none() {
            let track = cur.track.clone();
            let Some(h) = read_header(cur)? else { return Ok(()) };
            let start_ms = std::mem::take(&mut cur.start_ms);
            self.guard = h.format.is_dsd().then(|| DsdGuard::new(h.format.channels, h.format.frame_rate() / 4));
            if std::mem::take(&mut self.chained) && self.out.configured_for(&h.format) {
                // Same format as the track before: chain without a gap.
                self.marks.push_back(Mark {
                    generation: self.generation,
                    frame: self.written,
                    track: track.clone(),
                    base_ms: 0,
                    rate: self.device.map_or(1, |d| u64::from(d.rate)),
                    duration_ms: h.duration_ms().or(track.duration_hint_ms),
                    format: h.format,
                });
            }
            if start_ms > 0 {
                if !self.out.configured_for(&h.format) {
                    self.device = Some(self.out.configure(&h.format)?);
                }
                self.seek(start_ms);
            }
            return Ok(());
        }
        let header = cur.header.unwrap();

        // Device.
        if !self.out.configured_for(&header.format) {
            if self.written > 0 && self.device.is_some() {
                self.draining = Some(AfterDrain::Continue);
                return Ok(());
            }
            let reopened = self.device.is_none();
            let device = self.out.configure(&header.format)?;
            if reopened {
                self.opened_at = Some(Instant::now());
            }
            self.device = Some(device);
            self.written = 0;
            self.marks.clear();
            self.refill = true;
        }
        let device = self.device.unwrap();
        if self.marks.is_empty() {
            let base = (cur.position - header.data_offset) / header.format.frame_bytes() * 1000 / header.format.frame_rate();
            self.marks.push_back(Mark {
                generation: self.generation,
                frame: 0,
                track: cur.track.clone(),
                base_ms: base,
                rate: u64::from(device.rate),
                duration_ms: header.duration_ms().or(cur.track.duration_hint_ms),
                format: header.format,
            });
        }

        // Margin before (re)starting the device.
        if self.refill {
            let want = (header.format.byte_rate() * self.options.prebuffer_ms / 1000) as usize;
            if !cur.source.wait_for(want, Duration::from_millis(20)) {
                return Ok(());
            }
            self.refill = false;
        }

        // Prefetch: open the queued resource once the current one has fully arrived.
        if cur.source.finished() {
            if let Some(q) = &mut self.queued {
                if q.source.is_none() {
                    q.source = Some(Source::open(&q.track.uri, 0, 1 << 20, self.options.source));
                }
            }
        }

        // Read and pack.
        let group_bytes = (device.group * header.format.frame_bytes()) as usize;
        let limit = header.data_len.map(|l| header.data_offset + l);
        let mut max = (device.rate as usize / 50).max(1) * group_bytes; // about 20 ms
        if let Some(end) = limit {
            max = max.min(end.saturating_sub(cur.position) as usize);
        }
        let before = self.carry.len();
        let chunk = if max == 0 { Chunk::End } else { cur.source.read(&mut self.carry, max) };
        match chunk {
            Chunk::Data => {
                let got = &self.carry[before..];
                cur.position += got.len() as u64;
                if let Some(g) = &mut self.guard {
                    if let Err(ch) = g.check(got) {
                        return Err(format!(
                            "invalid DSD from the server: channel {} is constant 0x00 (not audio); refusing to play it",
                            ch + 1
                        ));
                    }
                }
                let whole = self.carry.len() - self.carry.len() % group_bytes;
                self.packed.clear();
                pack::pack(&self.carry[..whole], &header.format, &device, &mut self.packed);
                self.carry.drain(..whole);
                std::mem::swap(&mut self.pending, &mut self.packed);
                self.flush()
            }
            Chunk::Pending => {
                cur.source.wait_for(group_bytes, Duration::from_millis(10));
                Ok(())
            }
            Chunk::Failed(e) => {
                if self.written > 0 {
                    log!("{e}");
                    self.draining = Some(AfterDrain::Stop { error: Some(e) });
                    Ok(())
                } else {
                    Err(e)
                }
            }
            Chunk::End => self.end_of_track(header, device),
        }
    }

    fn end_of_track(&mut self, header: Header, device: DeviceFormat) -> Result<(), String> {
        // Complete a final DSD word with DSD silence; PCM tails are whole frames.
        if !self.carry.is_empty() {
            if header.format.is_dsd() && self.carry.len() % usize::from(header.format.channels) == 0 {
                let group_bytes = (device.group * header.format.frame_bytes()) as usize;
                self.carry.resize(group_bytes, 0x69);
                self.packed.clear();
                pack::pack(&self.carry, &header.format, &device, &mut self.packed);
                std::mem::swap(&mut self.pending, &mut self.packed);
            }
            self.carry.clear();
            if !self.pending.is_empty() {
                return Ok(());
            }
        }
        let Some(queued) = self.queued.take() else {
            self.current = None;
            self.draining = Some(AfterDrain::Stop { error: None });
            return Ok(());
        };
        let source = queued.source.unwrap_or_else(|| Source::open(&queued.track.uri, 0, 1 << 20, self.options.source));
        self.current = Some(Current { track: queued.track, source, header: None, position: 0, start_ms: 0 });
        self.generation += 1;
        self.chained = true;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), String> {
        let frame = self.device.map_or(1, |d| d.frame_bytes) as usize;
        match self.out.write(&self.pending)? {
            Written::Underrun => {
                self.status.lock().unwrap().underruns += 1;
                let (buffered, done) = self.current.as_ref().map_or((0, true), |c| (c.source.buffered(), c.source.finished()));
                log!(
                    "underrun: {} bytes waiting from the network{}; refilling {} ms before restarting",
                    buffered,
                    if done { " (download finished)" } else { "" },
                    self.options.prebuffer_ms
                );
                self.refill = true;
            }
            Written::Frames(0) => self.out.wait(20),
            Written::Frames(n) => {
                self.pending.drain(..n as usize * frame);
                self.written += n;
                if self.status.lock().unwrap().state == PlayState::Transitioning {
                    self.set_state(PlayState::Playing);
                    self.recovering = None;
                }
            }
        }
        Ok(())
    }
}

/// Parse and consume the current track's header. `Ok(None)`: not complete yet.
fn read_header(cur: &mut Current) -> Result<Option<Header>, String> {
    let prefix = cur.source.peek(1 << 20);
    match format::parse(&prefix).map_err(|e| format!("{}: {e}", cur.track.uri))? {
        Some(h) => {
            let mut skip = Vec::new();
            while (skip.len() as u64) < h.data_offset {
                let want = h.data_offset as usize - skip.len();
                match cur.source.read(&mut skip, want) {
                    Chunk::Data => {}
                    _ => return Err(format!("{}: stream ended inside its header", cur.track.uri)),
                }
            }
            cur.position = h.data_offset;
            cur.header = Some(h);
            cur.source.set_capacity(sane_capacity(&h.format));
            Ok(Some(h))
        }
        None => {
            if cur.source.finished() && cur.source.buffered() == prefix.len() {
                return match cur.source.read(&mut Vec::new(), 1) {
                    Chunk::Failed(e) => Err(e),
                    _ => Err(format!("{}: no WAV or DFF header", cur.track.uri)),
                };
            }
            cur.source.wait_for(prefix.len() + 1, Duration::from_millis(20));
            Ok(None)
        }
    }
}
