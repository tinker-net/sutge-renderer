//! One audio resource being fetched into a bounded buffer by its own thread.
//!
//! - The buffer bounds how far ahead the renderer reads (A-HTTP-2).
//! - A response that ends before its length, or a stall, is continued with a
//!   `Range` request at the exact next byte, at once (A-HTTP-4).
//! - Lengths of about INT64_MAX mean "live/unknown" (A-HTTP-3).
//! - `200 OK` with no body is an error, whatever the status says (A-HTTP-6).

use std::collections::VecDeque;
use std::io::{ErrorKind, Read};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::format::UNKNOWN_LENGTH;
use crate::http::{self, Url};

#[derive(Clone, Copy)]
pub struct SourceOptions {
    pub stall: Duration,
    pub retries: u32,
}

struct State {
    buf: VecDeque<u8>,
    capacity: usize,
    /// Resource offset of the first byte in `buf`.
    offset: u64,
    done: bool,
    error: Option<String>,
    cancelled: bool,
    socket: Option<std::net::TcpStream>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

pub enum Chunk {
    Data,
    Pending,
    End,
    Failed(String),
}

pub struct Source {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl Source {
    /// Fetch `uri` from byte `start`, keeping at most `capacity` bytes ahead.
    pub fn open(uri: &str, start: u64, capacity: usize, options: SourceOptions) -> Source {
        let shared = Arc::new(Shared {
            state: Mutex::new(State { buf: VecDeque::with_capacity(capacity.max(64 * 1024)), capacity: capacity.max(64 * 1024), offset: start, done: false, error: None, cancelled: false, socket: None }),
            changed: Condvar::new(),
        });
        let worker_shared = Arc::clone(&shared);
        let target = uri.to_string();
        let worker = thread::Builder::new()
            .name("source".into())
            .spawn(move || fetch(&worker_shared, &target, start, options))
            .expect("spawning source thread");
        Source { shared, worker: Some(worker) }
    }

    pub fn set_capacity(&self, capacity: usize) {
        let mut s = self.shared.state.lock().unwrap();
        s.capacity = capacity.max(64 * 1024);
        // Allocate the whole buffer once: growing by doubling would overshoot to the
        // next power of two (16 MiB for 3 s of 352.8 kHz/32-bit).
        let more = s.capacity.saturating_sub(s.buf.len());
        s.buf.reserve_exact(more);
        self.shared.changed.notify_all();
    }

    /// Move up to `max` bytes into `out`.
    pub fn read(&self, out: &mut Vec<u8>, max: usize) -> Chunk {
        let mut s = self.shared.state.lock().unwrap();
        if !s.buf.is_empty() {
            let n = max.min(s.buf.len());
            out.extend(s.buf.drain(..n));
            s.offset += n as u64;
            self.shared.changed.notify_all();
            return Chunk::Data;
        }
        if let Some(e) = &s.error {
            return Chunk::Failed(e.clone());
        }
        if s.done { Chunk::End } else { Chunk::Pending }
    }

    /// Copy of the first `n` buffered bytes (fewer if not yet received).
    pub fn peek(&self, n: usize) -> Vec<u8> {
        let s = self.shared.state.lock().unwrap();
        s.buf.iter().take(n).copied().collect()
    }

    pub fn buffered(&self) -> usize {
        self.shared.state.lock().unwrap().buf.len()
    }

    /// The whole response has arrived (or failed): the next resource may open (A-HTTP-1).
    pub fn finished(&self) -> bool {
        let s = self.shared.state.lock().unwrap();
        s.done || s.error.is_some()
    }

    /// Wait until `bytes` are buffered, the buffer is full or the fetch ended.
    pub fn wait_for(&self, bytes: usize, timeout: Duration) -> bool {
        let s = self.shared.state.lock().unwrap();
        let (s, _) = self
            .shared
            .changed
            .wait_timeout_while(s, timeout, |s| {
                s.buf.len() < bytes.min(s.capacity) && !s.done && s.error.is_none() && !s.cancelled
            })
            .unwrap();
        s.buf.len() >= bytes.min(s.capacity) || s.done || s.error.is_some()
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        {
            let mut s = self.shared.state.lock().unwrap();
            s.cancelled = true;
            if let Some(socket) = s.socket.take() {
                let _ = socket.shutdown(std::net::Shutdown::Both);
            }
            self.shared.changed.notify_all();
        }
        // The worker notices within one stall period at worst; don't wait for it.
        drop(self.worker.take());
    }
}

fn fetch(shared: &Shared, uri: &str, start: u64, options: SourceOptions) {
    let result = fetch_inner(shared, uri, start, options);
    let mut s = shared.state.lock().unwrap();
    match result {
        Ok(()) => s.done = true,
        Err(e) if !s.cancelled => s.error = Some(e),
        Err(_) => s.done = true,
    }
    shared.changed.notify_all();
}

fn fetch_inner(shared: &Shared, uri: &str, start: u64, options: SourceOptions) -> Result<(), String> {
    let url = Url::parse(uri)?;
    let mut next = start; // resource offset of the next byte to receive
    let mut end: Option<u64> = None; // resource length, when real
    let mut failures = 0u32;
    let mut received_any = false;
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        if shared.state.lock().unwrap().cancelled {
            return Ok(());
        }
        let attempt = (|| -> Result<bool, String> {
            let mut response = http::get(&url, (next > 0).then_some(next), options.stall).map_err(|e| format!("{uri}: {e}"))?;
            log!("GET {} from byte {next}: HTTP {}, length {:?}", short(uri), response.status, response.content_length());
            {
                let mut s = shared.state.lock().unwrap();
                if s.cancelled {
                    return Ok(false);
                }
                s.socket = response.body.socket();
            }
            let mut skip = 0u64;
            match response.status {
                206 => {
                    let (from, total) = response.content_range().ok_or("206 without Content-Range")?;
                    if from != next {
                        return Err(format!("server resumed at byte {from}, wanted {next}"));
                    }
                    if let Some(t) = total.filter(|&t| t < UNKNOWN_LENGTH) {
                        end = Some(t);
                    }
                }
                200 => {
                    // Range ignored: the body starts at 0, skip to where we are.
                    skip = next;
                    if let Some(len) = response.content_length().filter(|&l| l < UNKNOWN_LENGTH) {
                        end = Some(len);
                    }
                }
                code => return Err(format!("HTTP {code} for {uri}")),
            }
            let mut got = false;
            loop {
                let n = match response.body.read(&mut chunk) {
                    Ok(0) => return Ok(got),
                    Ok(n) => n,
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                        return Err(format!("no data for {} s", options.stall.as_secs()))
                    }
                    Err(e) => return Err(e.to_string()),
                };
                let mut data = &chunk[..n];
                if skip > 0 {
                    let k = skip.min(n as u64) as usize;
                    skip -= k as u64;
                    data = &data[k..];
                }
                if data.is_empty() {
                    continue;
                }
                got = true;
                let mut s = shared.state.lock().unwrap();
                while !data.is_empty() {
                    s = shared.changed.wait_while(s, |s| s.buf.len() >= s.capacity && !s.cancelled).unwrap();
                    if s.cancelled {
                        return Ok(got);
                    }
                    let room = (s.capacity - s.buf.len()).min(data.len());
                    s.buf.extend(&data[..room]);
                    data = &data[room..];
                    next += room as u64;
                    shared.changed.notify_all();
                }
            }
        })();
        let complete = end.is_some_and(|e| next >= e);
        if !shared.state.lock().unwrap().cancelled {
            match &attempt {
                Ok(_) => log!("{}: response closed at byte {next}{}", short(uri), if complete { " (complete)" } else { "" }),
                Err(e) => log!("{}: response failed at byte {next}: {e}", short(uri)),
            }
        } else {
            log!("{}: dropped at byte {next}", short(uri));
            return Ok(());
        }
        match attempt {
            Ok(_) if complete => return Ok(()),
            Ok(got) => {
                if got {
                    received_any = true;
                    failures = 0;
                }
                if end.is_none() {
                    // A live response that closed: Audirvāna ended it. One immediate
                    // continuation at the exact byte; if it brings nothing, the stream is over.
                    if !got {
                        return if received_any { Ok(()) } else { Err(format!("{uri}: server closed without sending audio")) };
                    }
                    continue;
                }
                failures += 1;
            }
            Err(e) => {
                failures += 1;
                if failures > options.retries {
                    return Err(e);
                }
                log!("{e}; resuming at byte {next}");
            }
        }
        if failures > options.retries {
            return Err(format!("{uri}: response ended at byte {next} of {}", end.unwrap_or(0)));
        }
        thread::sleep(Duration::from_millis(100 * u64::from(failures.saturating_sub(1))));
    }
}

/// The part of an Audirvāna URL that identifies the stream.
fn short(uri: &str) -> &str {
    uri.rsplit_once('/').map_or(uri, |(_, last)| last)
}
