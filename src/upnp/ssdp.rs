//! SSDP discovery (A-DISC-1): answer every M-SEARCH and announce periodically.

use std::ffi::c_int;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::os::fd::FromRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::description::{Service, DEVICE_TYPE};
use crate::http::USER_AGENT;

const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const PORT: u16 = 1900;
const MAX_AGE: u64 = 1800;

extern "C" {
    fn socket(domain: c_int, kind: c_int, protocol: c_int) -> c_int;
    fn setsockopt(fd: c_int, level: c_int, name: c_int, value: *const c_int, len: u32) -> c_int;
    fn bind(fd: c_int, addr: *const SockAddrIn, len: u32) -> c_int;
    fn close(fd: c_int) -> c_int;
}

#[repr(C)]
struct SockAddrIn {
    family: u16,
    port: u16,
    addr: u32,
    zero: [u8; 8],
}

/// UDP socket on port 1900 shared with other UPnP software (SO_REUSEADDR before bind).
fn shared_socket() -> std::io::Result<UdpSocket> {
    const AF_INET: c_int = 2;
    const SOCK_DGRAM: c_int = 2;
    const SOL_SOCKET: c_int = 1;
    const SO_REUSEADDR: c_int = 2;
    // SAFETY: plain socket syscalls; the fd is owned by the returned UdpSocket.
    unsafe {
        let fd = socket(AF_INET, SOCK_DGRAM, 0);
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let one: c_int = 1;
        if setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, 4) < 0 {
            let e = std::io::Error::last_os_error();
            close(fd);
            return Err(e);
        }
        let addr = SockAddrIn { family: AF_INET as u16, port: PORT.to_be(), addr: 0, zero: [0; 8] };
        if bind(fd, &addr, std::mem::size_of::<SockAddrIn>() as u32) < 0 {
            let e = std::io::Error::last_os_error();
            close(fd);
            return Err(e);
        }
        Ok(UdpSocket::from_raw_fd(fd))
    }
}

pub struct Ssdp {
    pub uuid: String,
    pub location: String,
    pub address: Ipv4Addr,
}

impl Ssdp {
    fn targets(&self) -> Vec<(String, String)> {
        let uuid = format!("uuid:{}", self.uuid);
        let mut t = vec![
            ("upnp:rootdevice".to_string(), format!("{uuid}::upnp:rootdevice")),
            (uuid.clone(), uuid.clone()),
            (DEVICE_TYPE.to_string(), format!("{uuid}::{DEVICE_TYPE}")),
        ];
        for s in Service::ALL {
            t.push((s.urn(), format!("{uuid}::{}", s.urn())));
        }
        t
    }

    fn matching(&self, st: &str) -> Vec<(String, String)> {
        let all = self.targets();
        if st == "ssdp:all" {
            return all;
        }
        // Version 1 answers searches for version 1 only (a device answers for
        // the versions it implements, and it only implements version 1).
        let wanted = |t: &str| {
            if t == st {
                return true;
            }
            match (st.rsplit_once(':'), t.rsplit_once(':')) {
                (Some((sb, sv)), Some((tb, "1"))) if sb == tb && sb.starts_with("urn:") => sv.parse::<u32>().is_ok_and(|v| v <= 1),
                _ => false,
            }
        };
        all.into_iter().filter(|(t, _)| wanted(t)).map(|(t, usn)| if t == st { (t, usn) } else { (st.to_string(), usn) }).collect()
    }

    fn notify(&self, socket: &UdpSocket, alive: bool) {
        for (nt, usn) in self.targets() {
            let msg = if alive {
                format!(
                    "NOTIFY * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nCACHE-CONTROL: max-age={MAX_AGE}\r\nLOCATION: {}\r\nNT: {nt}\r\nNTS: ssdp:alive\r\nSERVER: {USER_AGENT}\r\nUSN: {usn}\r\n\r\n",
                    self.location
                )
            } else {
                format!("NOTIFY * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nNT: {nt}\r\nNTS: ssdp:byebye\r\nUSN: {usn}\r\n\r\n")
            };
            let _ = socket.send_to(msg.as_bytes(), SocketAddrV4::new(GROUP, PORT));
        }
    }

    pub fn run(self: Arc<Self>, stop: Arc<AtomicBool>) -> std::io::Result<std::thread::JoinHandle<()>> {
        let listener = shared_socket()?;
        listener.join_multicast_v4(&GROUP, &self.address)?;
        listener.set_read_timeout(Some(Duration::from_millis(500)))?;
        let sender = UdpSocket::bind(SocketAddrV4::new(self.address, 0))?;
        sender.set_multicast_ttl_v4(2)?;
        sender.set_multicast_loop_v4(true)?;
        Ok(std::thread::Builder::new().name("ssdp".into()).spawn(move || {
            self.notify(&sender, true);
            let mut next_notify = Instant::now() + Duration::from_secs(2);
            let mut repeats = 2;
            let mut buf = [0u8; 2048];
            while !stop.load(Ordering::Relaxed) {
                if Instant::now() >= next_notify {
                    self.notify(&sender, true);
                    next_notify = Instant::now() + if repeats > 0 { Duration::from_secs(2) } else { Duration::from_secs(MAX_AGE / 3) };
                    repeats = (repeats - 1).max(0);
                }
                let Ok((n, from)) = listener.recv_from(&mut buf) else { continue };
                let text = String::from_utf8_lossy(&buf[..n]);
                if !text.starts_with("M-SEARCH") {
                    continue;
                }
                let header = |name: &str| {
                    text.lines()
                        .find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()))
                };
                if header("MAN").as_deref().map(|m| m.trim_matches('"')) != Some("ssdp:discover") {
                    continue;
                }
                let Some(st) = header("ST") else { continue };
                for (target, usn) in self.matching(&st) {
                    let msg = format!(
                        "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age={MAX_AGE}\r\nDATE: {}\r\nEXT:\r\nLOCATION: {}\r\nSERVER: {USER_AGENT}\r\nST: {target}\r\nUSN: {usn}\r\n\r\n",
                        http_date(),
                        self.location
                    );
                    let _ = sender.send_to(msg.as_bytes(), from);
                }
            }
            self.notify(&sender, false);
        })?)
    }
}

/// RFC 1123 date for the DATE header.
pub fn http_date() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let days = (secs / 86_400) as i64;
    let (h, m, s) = (secs / 3600 % 24, secs / 60 % 60, secs % 60);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let weekday = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][(days.rem_euclid(7)) as usize];
    let mon = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][(month - 1) as usize];
    format!("{weekday}, {d:02} {mon} {year} {h:02}:{m:02}:{s:02} GMT")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ssdp() -> Ssdp {
        Ssdp { uuid: "abc".into(), location: "http://x/description.xml".into(), address: Ipv4Addr::LOCALHOST }
    }

    #[test]
    fn search_targets() {
        let s = ssdp();
        assert_eq!(s.matching("ssdp:all").len(), 6);
        assert_eq!(s.matching("upnp:rootdevice")[0].1, "uuid:abc::upnp:rootdevice");
        assert_eq!(s.matching("uuid:abc")[0].1, "uuid:abc");
        assert_eq!(s.matching("urn:schemas-upnp-org:device:MediaRenderer:1").len(), 1);
        assert!(s.matching("urn:schemas-upnp-org:service:AVTransport:2").is_empty());
        assert!(s.matching("urn:schemas-upnp-org:device:MediaServer:1").is_empty());
    }

    #[test]
    fn date_format() {
        let d = http_date();
        assert!(d.ends_with(" GMT") && d.len() == 29, "{d}");
    }
}
