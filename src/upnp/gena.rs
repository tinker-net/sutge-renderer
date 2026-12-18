//! GENA eventing (A-EVT-1, A-EVT-2): subscriptions, renewals and NOTIFY delivery
//! from a thread of its own, so a slow subscriber never delays playback.

use std::io::{BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::description::Service;
use crate::http::{self, xml_escape, Url};

pub type Snapshot = Box<dyn Fn(Service) -> Vec<(&'static str, String)> + Send + Sync>;

struct Subscription {
    sid: String,
    service: Service,
    callback: Url,
    expires: Instant,
    seq: u32,
    initial: bool,
    failures: u32,
}

struct State {
    subs: Vec<Subscription>,
    dirty: [bool; 3],
}

pub struct Events {
    state: Mutex<State>,
    wake: Condvar,
}

const MAX_TIMEOUT: u64 = 1801;

fn index(s: Service) -> usize {
    Service::ALL.iter().position(|x| *x == s).unwrap()
}

pub fn random_uuid() -> String {
    let mut b = [0u8; 16];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b)).is_err() {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        b.copy_from_slice(&t.to_le_bytes());
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format_uuid(&b)
}

pub fn format_uuid(b: &[u8; 16]) -> String {
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

fn parse_timeout(header: Option<&str>) -> u64 {
    header
        .and_then(|t| t.trim().strip_prefix("Second-"))
        .and_then(|s| s.parse().ok())
        .unwrap_or(MAX_TIMEOUT)
        .clamp(60, MAX_TIMEOUT)
}

impl Events {
    pub fn start(snapshot: Snapshot) -> Arc<Events> {
        let events = Arc::new(Events { state: Mutex::new(State { subs: Vec::new(), dirty: [false; 3] }), wake: Condvar::new() });
        let worker = Arc::clone(&events);
        std::thread::Builder::new()
            .name("gena".into())
            .spawn(move || worker.run(snapshot))
            .expect("spawning event thread");
        events
    }

    /// New subscription. Returns the SID and the granted timeout in seconds.
    pub fn subscribe(&self, service: Service, callback: &str, timeout: Option<&str>) -> Option<(String, u64)> {
        let url = callback
            .split('>')
            .filter_map(|part| part.trim().strip_prefix('<'))
            .find_map(|u| Url::parse(u).ok())?;
        let secs = parse_timeout(timeout);
        let sid = format!("uuid:{}", random_uuid());
        let mut s = self.state.lock().unwrap();
        s.subs.push(Subscription { sid: sid.clone(), service, callback: url, expires: Instant::now() + Duration::from_secs(secs), seq: 0, initial: true, failures: 0 });
        self.wake.notify_all();
        Some((sid, secs))
    }

    pub fn renew(&self, service: Service, sid: &str, timeout: Option<&str>) -> Option<u64> {
        let secs = parse_timeout(timeout);
        let mut s = self.state.lock().unwrap();
        let sub = s.subs.iter_mut().find(|x| x.sid == sid && x.service == service)?;
        sub.expires = Instant::now() + Duration::from_secs(secs);
        Some(secs)
    }

    pub fn unsubscribe(&self, service: Service, sid: &str) -> bool {
        let mut s = self.state.lock().unwrap();
        let before = s.subs.len();
        s.subs.retain(|x| !(x.sid == sid && x.service == service));
        s.subs.len() != before
    }

    /// State of `service` changed: event it to every subscriber.
    pub fn changed(&self, service: Service) {
        let mut s = self.state.lock().unwrap();
        s.dirty[index(service)] = true;
        self.wake.notify_all();
    }

    fn run(&self, snapshot: Snapshot) {
        loop {
            let jobs: Vec<(String, Service, Url, u32)> = {
                let mut s = self.state.lock().unwrap();
                s = self
                    .wake
                    .wait_timeout_while(s, Duration::from_secs(5), |s| !s.dirty.iter().any(|d| *d) && !s.subs.iter().any(|x| x.initial))
                    .unwrap()
                    .0;
                let now = Instant::now();
                s.subs.retain(|x| x.expires > now && x.failures < 10);
                drop(s);
                // Coalesce bursts of changes into one event.
                std::thread::sleep(Duration::from_millis(30));
                let mut s = self.state.lock().unwrap();
                let dirty = std::mem::take(&mut s.dirty);
                let mut jobs = Vec::new();
                for sub in s.subs.iter_mut() {
                    if sub.initial || dirty[index(sub.service)] {
                        sub.initial = false;
                        jobs.push((sub.sid.clone(), sub.service, sub.callback.clone(), sub.seq));
                        sub.seq = if sub.seq == u32::MAX { 1 } else { sub.seq + 1 };
                    }
                }
                jobs
            };
            for (sid, service, url, seq) in jobs {
                let body = propertyset(&snapshot(service));
                let ok = notify(&url, &sid, seq, &body).is_ok();
                let mut s = self.state.lock().unwrap();
                if let Some(sub) = s.subs.iter_mut().find(|x| x.sid == sid) {
                    sub.failures = if ok { 0 } else { sub.failures + 1 };
                }
            }
        }
    }
}

pub fn propertyset(props: &[(&str, String)]) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<e:propertyset xmlns:e=\"urn:schemas-upnp-org:event-1-0\">");
    for (name, value) in props {
        out.push_str(&format!("<e:property><{name}>{}</{name}></e:property>", xml_escape(value)));
    }
    out.push_str("</e:propertyset>");
    out
}

fn notify(url: &Url, sid: &str, seq: u32, body: &str) -> std::io::Result<()> {
    let addr = (url.host.as_str(), url.port)
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no address"))?;
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let request = format!(
        "NOTIFY {} HTTP/1.1\r\nHOST: {}\r\nCONTENT-TYPE: text/xml; charset=\"utf-8\"\r\nNT: upnp:event\r\nNTS: upnp:propchange\r\nSID: {sid}\r\nSEQ: {seq}\r\nCONTENT-LENGTH: {}\r\nConnection: close\r\n\r\n{body}",
        url.path,
        url.host_header(),
        body.len()
    );
    (&stream).write_all(request.as_bytes())?;
    let mut reader = BufReader::new(stream);
    http::read_head(&mut reader)?;
    Ok(())
}
