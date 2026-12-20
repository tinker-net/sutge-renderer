//! End-to-end tests of the playback engine: real HTTP over loopback, a memory
//! "DAC" that takes only what the E30 II Lite takes (S32_LE, DSD_U32_BE) and plays
//! in simulated time. Checks that what is heard is byte for byte what was sent.

use std::collections::HashMap;
use std::io::{BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::alsa::Written;
use crate::format::tests::{audirvana_gapless_dff_header, wav_header};
use crate::format::Format;
use crate::http;
use crate::pack::{self, alsa_format, DeviceFormat};
use crate::player::{self, Command, Output, PlayState, PlayerOptions, Status, Track};
use crate::source::SourceOptions;

// ---------- test server ----------

#[derive(Clone)]
struct Resource {
    data: Vec<u8>,
    /// Announce Audirvāna's placeholder length and close when the data ends.
    live: bool,
    /// Close the first response after this many bytes.
    cut_after: Option<usize>,
    /// Bytes per second; None = as fast as possible.
    pace: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
enum Event {
    Start(String, u64),
    Done(String),
}

struct Server {
    base: String,
    log: Arc<Mutex<Vec<Event>>>,
}

impl Server {
    fn start(resources: Vec<(&str, Resource)>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let map: HashMap<String, Resource> = resources.into_iter().map(|(k, v)| (format!("/{k}"), v)).collect();
        let map = Arc::new(Mutex::new(map));
        let log = Arc::new(Mutex::new(Vec::new()));
        let log2 = Arc::clone(&log);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (map, log) = (Arc::clone(&map), Arc::clone(&log2));
                std::thread::spawn(move || {
                    let _ = serve(stream, &map, &log);
                });
            }
        });
        Server { base, log }
    }
    fn url(&self, name: &str) -> String {
        format!("{}/{name}", self.base)
    }
    fn events(&self) -> Vec<Event> {
        self.log.lock().unwrap().clone()
    }
}

fn serve(mut stream: TcpStream, map: &Mutex<HashMap<String, Resource>>, log: &Mutex<Vec<Event>>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let Some(head) = http::read_head(&mut reader)? else { return Ok(()) };
    let path = head.first_line.split_whitespace().nth(1).unwrap_or("").to_string();
    let from: u64 = head
        .header("range")
        .and_then(|r| r.strip_prefix("bytes="))
        .and_then(|r| r.trim_end_matches('-').parse().ok())
        .unwrap_or(0);
    let res = {
        let mut m = map.lock().unwrap();
        let Some(r) = m.get_mut(&path) else {
            return stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        };
        let copy = r.clone();
        r.cut_after = None; // only the first response is cut
        copy
    };
    log.lock().unwrap().push(Event::Start(path.clone(), from));
    let total = res.data.len() as u64;
    let announced = if res.live { 9_223_372_036_854_759_546 } else { total };
    let from = from.min(total);
    let head = if head.header("range").is_some() {
        format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{announced}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
            announced - from,
            announced.saturating_sub(1)
        )
    } else {
        format!("HTTP/1.1 200 OK\r\nContent-Length: {announced}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n")
    };
    stream.write_all(head.as_bytes())?;
    let mut body = &res.data[from as usize..];
    if let Some(cut) = res.cut_after {
        body = &body[..cut.min(body.len())];
    }
    let started = Instant::now();
    let mut sent = 0usize;
    for chunk in body.chunks(16 * 1024) {
        if let Some(rate) = res.pace {
            let due = Duration::from_secs_f64(sent as f64 / rate as f64);
            if let Some(wait) = due.checked_sub(started.elapsed()) {
                std::thread::sleep(wait);
            }
        }
        if stream.write_all(chunk).is_err() {
            return Ok(());
        }
        sent += chunk.len();
    }
    if res.cut_after.is_none() {
        log.lock().unwrap().push(Event::Done(path));
    }
    let _ = stream.flush();
    let _ = stream.shutdown(std::net::Shutdown::Both);
    let mut sink = [0u8; 64];
    let _ = reader.read(&mut sink);
    Ok(())
}

// ---------- memory DAC ----------

#[derive(Default)]
struct Dac {
    /// Everything that was heard, across all device sessions.
    heard: Vec<u8>,
    /// Bytes written in this session that may still be unheard.
    queued: Vec<u8>,
    configs: Vec<DeviceFormat>,
    source: Option<Format>,
    device: Option<DeviceFormat>,
    clock: Option<Instant>,
    played_base: u64,
    buffer_frames: u64,
    /// The DAC is off the bus until then (a USB DAC reconnecting as it wakes up).
    unplugged_until: Option<Instant>,
    /// The next open finds the DAC stuck silent and has to reconnect it (A-DAC-2).
    stuck: bool,
    wakes: u32,
}

impl Dac {
    fn unplugged(&self) -> bool {
        self.unplugged_until.is_some_and(|t| Instant::now() < t)
    }
    fn frame(&self) -> u64 {
        self.device.map_or(1, |d| d.frame_bytes)
    }
    fn written(&self) -> u64 {
        self.queued.len() as u64 / self.frame()
    }
    fn played(&self, speed: f64) -> u64 {
        let rate = self.device.map_or(0, |d| u64::from(d.rate));
        let running = self.clock.map_or(0, |c| (c.elapsed().as_secs_f64() * rate as f64 * speed) as u64);
        (self.played_base + running).min(self.written())
    }
    /// Move what has been played into `heard`, and drop the rest.
    fn settle(&mut self, speed: f64) {
        let played = (self.played(speed) * self.frame()) as usize;
        self.heard.extend_from_slice(&self.queued[..played]);
        self.queued.clear();
        self.clock = None;
        self.played_base = 0;
    }
}

#[derive(Clone)]
struct MemoryOutput {
    dac: Arc<Mutex<Dac>>,
    speed: f64,
}

impl Output for MemoryOutput {
    fn configured_for(&self, source: &Format) -> bool {
        self.dac.lock().unwrap().source == Some(*source)
    }
    fn configure(&mut self, source: &Format) -> Result<DeviceFormat, String> {
        let mut d = self.dac.lock().unwrap();
        if d.unplugged() {
            return Err("opening hw:CARD=Lite,DEV=0: No such device".into());
        }
        d.settle(self.speed);
        let f = pack::candidates(source)
            .into_iter()
            .find(|c| c.alsa == alsa_format::S32_LE || c.alsa == alsa_format::DSD_U32_BE)
            .ok_or("format not supported by the E30")?;
        d.configs.push(f);
        d.source = Some(*source);
        d.device = Some(f);
        d.buffer_frames = u64::from(f.rate) * 220 / 1000;
        Ok(f)
    }
    fn write(&mut self, bytes: &[u8]) -> Result<Written, String> {
        let mut d = self.dac.lock().unwrap();
        if d.unplugged() {
            // What the device had not played yet is lost with it.
            d.settle(self.speed);
            return Err("recovering from underrun: Input/output error".into());
        }
        let fb = d.frame();
        let delay = d.written() - d.played(self.speed);
        let space = d.buffer_frames.saturating_sub(delay);
        let n = space.min(bytes.len() as u64 / fb);
        d.queued.extend_from_slice(&bytes[..(n * fb) as usize]);
        if d.clock.is_none() && d.written() - d.played_base >= d.buffer_frames {
            d.clock = Some(Instant::now()); // start threshold = full buffer
        }
        Ok(Written::Frames(n))
    }
    fn wait(&mut self, _ms: i32) {
        std::thread::sleep(Duration::from_millis(1));
    }
    fn delay(&mut self) -> u64 {
        let d = self.dac.lock().unwrap();
        d.written() - d.played(self.speed)
    }
    fn pause(&mut self, on: bool) -> Result<bool, String> {
        let mut d = self.dac.lock().unwrap();
        if on {
            d.played_base = d.played(self.speed);
            d.clock = None;
        } else {
            d.clock = Some(Instant::now());
        }
        Ok(true)
    }
    fn drain_step(&mut self) -> Result<bool, String> {
        let mut d = self.dac.lock().unwrap();
        if d.clock.is_none() {
            d.clock = Some(Instant::now());
        }
        if d.played(self.speed) >= d.written() {
            d.settle(self.speed);
            return Ok(true);
        }
        Ok(false)
    }
    fn reset(&mut self) -> Result<(), String> {
        self.dac.lock().unwrap().settle(self.speed);
        Ok(())
    }
    fn close(&mut self) {
        let mut d = self.dac.lock().unwrap();
        d.settle(self.speed);
        d.source = None;
        d.device = None;
    }
    fn present(&self) -> bool {
        !self.dac.lock().unwrap().unplugged()
    }
    fn wake(&mut self) -> bool {
        let mut d = self.dac.lock().unwrap();
        if !std::mem::take(&mut d.stuck) {
            return false;
        }
        d.wakes += 1;
        d.unplugged_until = Some(Instant::now() + Duration::from_millis(500));
        true
    }
}

// ---------- helpers ----------

struct Harness {
    commands: mpsc::Sender<Command>,
    status: Arc<Mutex<Status>>,
    dac: Arc<Mutex<Dac>>,
}

fn harness(speed: f64) -> Harness {
    let dac = Arc::new(Mutex::new(Dac::default()));
    let status = Arc::new(Mutex::new(Status::default()));
    let (commands, rx) = mpsc::channel();
    let options = PlayerOptions { prebuffer_ms: 300, source: SourceOptions { stall: Duration::from_secs(3), retries: 3 }, dac_return: Duration::from_secs(2) };
    player::spawn(MemoryOutput { dac: Arc::clone(&dac), speed }, options, rx, Arc::clone(&status), Box::new(|| {}));
    Harness { commands, status, dac }
}

fn track(url: String) -> Track {
    Track { uri: url, metadata: String::new(), duration_hint_ms: None }
}

impl Harness {
    fn wait(&self, what: &str, timeout_s: u64, done: impl Fn(&Status) -> bool) -> Status {
        let until = Instant::now() + Duration::from_secs(timeout_s);
        loop {
            let s = self.status.lock().unwrap().clone();
            if done(&s) {
                return s;
            }
            assert!(Instant::now() < until, "timed out waiting for {what}: {s:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn wait_end(&self) -> Status {
        self.wait("the end", 60, |s| s.state == PlayState::Stopped && (s.ended || s.error.is_some()))
    }
    fn heard(&self) -> Vec<u8> {
        self.dac.lock().unwrap().heard.clone()
    }
}

/// Deterministic, non-silent test audio.
fn noise(len: usize, seed: u32) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761).max(1);
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 8) as u8
        })
        .collect()
}

fn wav(rate: u32, bits: u16, seconds: f64, seed: u32) -> (Vec<u8>, Vec<u8>) {
    let block = usize::from(bits / 8) * 2;
    let len = (f64::from(rate) * seconds) as usize * block;
    let pcm = noise(len, seed);
    let mut file = wav_header(rate, bits, 2, len as u32);
    file.extend(&pcm);
    (file, pcm)
}

fn widen16(pcm: &[u8]) -> Vec<u8> {
    pcm.chunks_exact(2).flat_map(|s| [0, 0, s[0], s[1]]).collect()
}

fn widen24(pcm: &[u8]) -> Vec<u8> {
    pcm.chunks_exact(3).flat_map(|s| [0, s[0], s[1], s[2]]).collect()
}

/// DSD_U32_BE as the kernel expects it, written independently of pack.rs.
fn dsd_u32_be(dsd: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for group in dsd.chunks_exact(8) {
        out.extend([group[0], group[2], group[4], group[6]]); // left
        out.extend([group[1], group[3], group[5], group[7]]); // right
    }
    out
}

fn plain(data: Vec<u8>) -> Resource {
    Resource { data, live: false, cut_after: None, pace: None }
}

// ---------- tests ----------

#[test]
fn pcm_16bit_is_heard_bit_perfect_in_s32() {
    let (file, pcm) = wav(44_100, 16, 1.5, 1);
    let server = Server::start(vec![("a.wav", plain(file))]);
    let h = harness(20.0);
    h.commands.send(Command::Play { track: track(server.url("a.wav")), start_ms: 0 }).unwrap();
    let s = h.wait_end();
    assert!(s.ended, "{s:?}");
    assert!(h.heard() == widen16(&pcm), "heard {} bytes, expected {}", h.heard().len(), pcm.len() * 2);
}

#[test]
fn gapless_same_format_is_one_device_session_and_prefetches_after_download() {
    let (f1, p1) = wav(96_000, 24, 1.0, 2);
    let (f2, p2) = wav(96_000, 24, 0.7, 3);
    let server = Server::start(vec![("audio_f_1.wav", plain(f1)), ("audio_f_2.wav", plain(f2))]);
    let h = harness(20.0);
    h.commands.send(Command::Play { track: track(server.url("audio_f_1.wav")), start_ms: 0 }).unwrap();
    h.commands.send(Command::SetNext(Some(track(server.url("audio_f_2.wav"))))).unwrap();
    let s = h.wait_end();
    assert!(s.ended, "{s:?}");
    assert_eq!(s.advanced, 1);
    assert_eq!(s.track.as_ref().unwrap().uri, server.url("audio_f_2.wav"));
    let mut expected = widen24(&p1);
    expected.extend(widen24(&p2));
    assert!(h.heard() == expected, "gapless output differs");
    assert_eq!(h.dac.lock().unwrap().configs.len(), 1, "device reopened between tracks");
    let ev = server.events();
    let done1 = ev.iter().position(|e| *e == Event::Done("/audio_f_1.wav".into())).unwrap();
    let start2 = ev.iter().position(|e| matches!(e, Event::Start(p, _) if p == "/audio_f_2.wav")).unwrap();
    assert!(done1 < start2, "next track requested before the current one finished downloading: {ev:?}");
}

#[test]
fn format_change_reconfigures_and_keeps_both_tracks() {
    let (f1, p1) = wav(44_100, 16, 0.6, 4);
    let (f2, p2) = wav(192_000, 24, 0.4, 5);
    let server = Server::start(vec![("a.wav", plain(f1)), ("b.wav", plain(f2))]);
    let h = harness(20.0);
    h.commands.send(Command::Play { track: track(server.url("a.wav")), start_ms: 0 }).unwrap();
    h.commands.send(Command::SetNext(Some(track(server.url("b.wav"))))).unwrap();
    let s = h.wait_end();
    assert!(s.ended, "{s:?}");
    let mut expected = widen16(&p1);
    expected.extend(widen24(&p2));
    assert!(h.heard() == expected);
    let configs = h.dac.lock().unwrap().configs.clone();
    assert_eq!(configs.iter().map(|c| c.rate).collect::<Vec<_>>(), vec![44_100, 192_000]);
}

#[test]
fn dsd64_gapless_stream_is_native_u32_be() {
    // Audirvāna's continuous stream: placeholder lengths, closed when it ends.
    let dsd = noise(2 * 352_800, 6); // one second of DSD64 stereo
    let mut file = audirvana_gapless_dff_header();
    file.extend(&dsd);
    let server = Server::start(vec![("gaplessAudio_r_0.dff", Resource { data: file, live: true, cut_after: None, pace: None })]);
    let h = harness(20.0);
    h.commands.send(Command::Play { track: track(server.url("gaplessAudio_r_0.dff")), start_ms: 0 }).unwrap();
    let s = h.wait_end();
    assert!(s.ended, "{s:?}");
    let configs = h.dac.lock().unwrap().configs.clone();
    assert_eq!((configs[0].alsa, configs[0].rate), (alsa_format::DSD_U32_BE, 88_200));
    assert!(h.heard() == dsd_u32_be(&dsd), "DSD output differs");
}

#[test]
fn broken_dsd_is_refused() {
    // Audirvāna 3.5.0 radio upsampled to DSD: left channel constant 0x00.
    let mut dsd = noise(2 * 352_800, 7);
    for b in dsd.iter_mut().step_by(2) {
        *b = 0;
    }
    let mut file = audirvana_gapless_dff_header();
    file.extend(&dsd);
    let server = Server::start(vec![("r.dff", Resource { data: file, live: true, cut_after: None, pace: None })]);
    let h = harness(20.0);
    h.commands.send(Command::Play { track: track(server.url("r.dff")), start_ms: 0 }).unwrap();
    let s = h.wait_end();
    assert!(s.error.as_deref().unwrap_or("").contains("invalid DSD"), "{s:?}");
    assert!(h.heard().len() < dsd.len() / 2, "played most of a broken stream");
}

#[test]
fn dropped_connection_resumes_at_the_exact_byte() {
    let (file, pcm) = wav(44_100, 16, 1.0, 8);
    let server = Server::start(vec![("a.wav", Resource { data: file, live: false, cut_after: Some(100_001), pace: None })]);
    let h = harness(20.0);
    h.commands.send(Command::Play { track: track(server.url("a.wav")), start_ms: 0 }).unwrap();
    let s = h.wait_end();
    assert!(s.ended, "{s:?}");
    assert!(h.heard() == widen16(&pcm));
    assert!(server.events().contains(&Event::Start("/a.wav".into(), 100_001)), "{:?}", server.events());
}

#[test]
fn seek_uses_one_range_request_and_keeps_the_device_open() {
    let (file, pcm) = wav(44_100, 16, 8.0, 9);
    let server = Server::start(vec![("a.wav", plain(file))]);
    let h = harness(4.0);
    h.commands.send(Command::Play { track: track(server.url("a.wav")), start_ms: 0 }).unwrap();
    h.wait("playing", 10, |s| s.state == PlayState::Playing && s.position_ms > 100);
    let asked = Instant::now();
    h.commands.send(Command::Seek(6_000)).unwrap();
    let s = h.wait("seek", 10, |s| s.state == PlayState::Playing && s.position_ms >= 6_000);
    assert!(asked.elapsed() < Duration::from_millis(800), "seek took {:?}", asked.elapsed());
    assert!(s.position_ms < 6_500, "{s:?}");
    let s = h.wait_end();
    assert!(s.ended, "{s:?}");
    let offset = 44 + 6 * 44_100 * 4;
    assert!(server.events().contains(&Event::Start("/a.wav".into(), offset as u64)), "{:?}", server.events());
    let heard = h.heard();
    let tail = widen16(&pcm[offset - 44..]);
    assert!(heard.ends_with(&tail), "audio after the seek differs");
    let head = &heard[..heard.len() - tail.len()];
    assert!(widen16(&pcm).starts_with(head), "audio before the seek differs");
    assert_eq!(h.dac.lock().unwrap().configs.len(), 1, "device reopened for a seek");
}

#[test]
fn pause_and_resume_lose_nothing() {
    let (file, pcm) = wav(48_000, 16, 3.0, 10);
    let server = Server::start(vec![("a.wav", plain(file))]);
    let h = harness(4.0);
    h.commands.send(Command::Play { track: track(server.url("a.wav")), start_ms: 0 }).unwrap();
    h.wait("playing", 10, |s| s.state == PlayState::Playing && s.position_ms > 300);
    h.commands.send(Command::Pause).unwrap();
    let paused = h.wait("paused", 5, |s| s.state == PlayState::Paused);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(h.status.lock().unwrap().position_ms, paused.position_ms, "position moved while paused");
    h.commands.send(Command::Resume).unwrap();
    let s = h.wait_end();
    assert!(s.ended, "{s:?}");
    assert!(h.heard() == widen16(&pcm));
}

#[test]
fn slow_server_still_plays_everything() {
    // Delivered at 1.5× the real byte rate in a session played at 1×.
    let (file, pcm) = wav(44_100, 16, 1.2, 11);
    let rate = 44_100 * 4 * 3 / 2;
    let server = Server::start(vec![("a.wav", Resource { data: file, live: false, cut_after: None, pace: Some(rate) })]);
    let h = harness(1.0);
    h.commands.send(Command::Play { track: track(server.url("a.wav")), start_ms: 0 }).unwrap();
    let s = h.wait_end();
    assert!(s.ended, "{s:?}");
    assert!(h.heard() == widen16(&pcm));
}

#[test]
fn stop_closes_the_device() {
    let (file, _) = wav(44_100, 16, 5.0, 12);
    let server = Server::start(vec![("a.wav", plain(file))]);
    let h = harness(1.0);
    h.commands.send(Command::Play { track: track(server.url("a.wav")), start_ms: 0 }).unwrap();
    h.wait("playing", 10, |s| s.state == PlayState::Playing);
    h.commands.send(Command::Stop).unwrap();
    h.wait("stopped", 5, |s| s.state == PlayState::Stopped);
    std::thread::sleep(Duration::from_millis(50));
    assert!(h.dac.lock().unwrap().device.is_none());
}

#[test]
fn missing_resource_is_an_error() {
    let server = Server::start(vec![]);
    let h = harness(1.0);
    h.commands.send(Command::Play { track: track(server.url("nope.wav")), start_ms: 0 }).unwrap();
    let s = h.wait_end();
    assert!(s.error.as_deref().unwrap_or("").contains("404"), "{s:?}");
}


#[test]
fn same_track_queued_twice_counts_as_an_advance() {
    // Very short tracks at high speed: the whole first track can play before any
    // position report, and the URI does not change. The advance must still show.
    let (f, p) = wav(44_100, 16, 0.3, 13);
    let server = Server::start(vec![("a.wav", plain(f))]);
    let h = harness(50.0);
    h.commands.send(Command::Play { track: track(server.url("a.wav")), start_ms: 0 }).unwrap();
    h.commands.send(Command::SetNext(Some(track(server.url("a.wav"))))).unwrap();
    let s = h.wait_end();
    assert!(s.ended, "{s:?}");
    assert_eq!(s.advanced, 1);
    let mut expected = widen16(&p);
    expected.extend(widen16(&p));
    assert!(h.heard() == expected);
}

#[test]
fn dac_waking_up_and_reconnecting_does_not_stop_the_track() {
    // A-DAC-1: the E30 II Lite leaves the USB bus about 1 s after being resumed.
    let (file, pcm) = wav(44_100, 16, 3.0, 14);
    let server = Server::start(vec![("a.wav", plain(file))]);
    let h = harness(1.0);
    h.commands.send(Command::Play { track: track(server.url("a.wav")), start_ms: 0 }).unwrap();
    h.wait("playing", 10, |s| s.state == PlayState::Playing);
    std::thread::sleep(Duration::from_millis(300));
    h.dac.lock().unwrap().unplugged_until = Some(Instant::now() + Duration::from_millis(700));
    let s = h.wait_end();
    assert!(s.ended && s.error.is_none(), "{s:?}");
    // It plays on from what had been heard: the end of the track is all there.
    let expected = widen16(&pcm);
    let heard = h.heard();
    let tail = expected.len() / 2;
    assert!(heard.len() >= tail && heard[heard.len() - tail..] == expected[expected.len() - tail..]);
    // Resumed with a Range request, not restarted from the top.
    let ev = server.events();
    assert!(ev.iter().any(|e| matches!(e, Event::Start(p, from) if p == "/a.wav" && *from > 44)), "{ev:?}");
}

#[test]
fn dac_that_does_not_come_back_is_an_error() {
    let (file, _) = wav(44_100, 16, 3.0, 15);
    let server = Server::start(vec![("a.wav", plain(file))]);
    let h = harness(1.0);
    h.commands.send(Command::Play { track: track(server.url("a.wav")), start_ms: 0 }).unwrap();
    h.wait("playing", 10, |s| s.state == PlayState::Playing);
    h.dac.lock().unwrap().unplugged_until = Some(Instant::now() + Duration::from_secs(60));
    let s = h.wait_end();
    assert!(s.error.as_deref().unwrap_or("").contains("did not come back"), "{s:?}");
}

#[test]
fn dac_lost_long_after_opening_is_an_error_at_once() {
    // Only a fresh device counts as waking up: later, losing it stops playback.
    let (file, _) = wav(44_100, 16, 8.0, 16);
    let server = Server::start(vec![("a.wav", plain(file))]);
    let h = harness(1.0);
    h.commands.send(Command::Play { track: track(server.url("a.wav")), start_ms: 0 }).unwrap();
    h.wait("playing", 10, |s| s.state == PlayState::Playing);
    std::thread::sleep(Duration::from_millis(5500));
    h.dac.lock().unwrap().unplugged_until = Some(Instant::now() + Duration::from_millis(500));
    let s = h.wait_end();
    assert!(s.error.as_deref().unwrap_or("").contains("Input/output error"), "{s:?}");
}

#[test]
fn dac_stuck_silent_is_reconnected_before_playing() {
    // A-DAC-2: the player asks the output to reconnect a stuck DAC, waits for it
    // and then plays the whole track from the start.
    let (file, pcm) = wav(44_100, 16, 1.0, 17);
    let server = Server::start(vec![("a.wav", plain(file))]);
    let h = harness(1.0);
    h.dac.lock().unwrap().stuck = true;
    h.commands.send(Command::Play { track: track(server.url("a.wav")), start_ms: 0 }).unwrap();
    h.wait("transitioning", 5, |s| s.state == PlayState::Transitioning);
    let s = h.wait_end();
    assert!(s.ended && s.error.is_none(), "{s:?}");
    assert_eq!(h.dac.lock().unwrap().wakes, 1);
    assert!(h.heard() == widen16(&pcm));
}
