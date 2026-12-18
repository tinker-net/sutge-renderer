//! The device's HTTP server: description, SCPDs, control and event subscription.

use std::io::{BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use super::description::{self, Service};
use super::gena::Events;
use super::soap;
use crate::http::{self, Head};
use crate::transport::{Renderer, Reply};

pub struct Device {
    pub name: String,
    pub uuid: String,
}

pub fn serve(listener: TcpListener, device: Arc<Device>, renderer: Arc<Renderer>, events: Arc<Events>) {
    std::thread::Builder::new()
        .name("http".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let (device, renderer, events) = (Arc::clone(&device), Arc::clone(&renderer), Arc::clone(&events));
                let _ = std::thread::Builder::new().name("http-conn".into()).spawn(move || {
                    if let Err(e) = handle(stream, &device, &renderer, &events) {
                        if e.kind() != std::io::ErrorKind::UnexpectedEof {
                            log!("HTTP request failed: {e}");
                        }
                    }
                });
            }
        })
        .expect("spawning HTTP server");
}

fn reply(stream: &mut TcpStream, status: &str, headers: &[(&str, String)], body: &[u8]) -> std::io::Result<()> {
    let mut head = format!("HTTP/1.1 {status}\r\nSERVER: {}\r\nCONTENT-LENGTH: {}\r\nCONNECTION: close\r\n", http::USER_AGENT, body.len());
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)
}

fn handle(mut stream: TcpStream, device: &Device, renderer: &Renderer, events: &Events) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let Some(head) = http::read_head(&mut reader)? else { return Ok(()) };
    let mut words = head.first_line.split_whitespace();
    let method = words.next().unwrap_or("").to_string();
    let path = words.next().unwrap_or("/").split('?').next().unwrap_or("/").to_string();
    let length: usize = head.header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    if length > 1 << 20 {
        return reply(&mut stream, "413 Payload Too Large", &[], b"");
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body)?;
    let xml = [("CONTENT-TYPE", "text/xml; charset=\"utf-8\"".to_string())];
    let service = Service::from_path(&path);
    match (method.as_str(), path.as_str(), service) {
        ("GET" | "HEAD", "/description.xml", _) => {
            let doc = description::device(&device.name, &device.uuid);
            reply(&mut stream, "200 OK", &xml, if method == "HEAD" { b"" } else { doc.as_bytes() })
        }
        ("GET", p, Some(s)) if p.ends_with("/scpd.xml") => reply(&mut stream, "200 OK", &xml, description::scpd(s).as_bytes()),
        ("POST", p, Some(s)) if p.ends_with("/control") => control(&mut stream, &head, &body, s, renderer),
        ("SUBSCRIBE", p, Some(s)) if p.ends_with("/event") => subscribe(&mut stream, &head, s, events),
        ("UNSUBSCRIBE", p, Some(s)) if p.ends_with("/event") => {
            let ok = head.header("sid").is_some_and(|sid| events.unsubscribe(s, sid));
            reply(&mut stream, if ok { "200 OK" } else { "412 Precondition Failed" }, &[], b"")
        }
        ("GET" | "POST" | "HEAD", _, _) => reply(&mut stream, "404 Not Found", &[], b""),
        _ => reply(&mut stream, "405 Method Not Allowed", &[], b""),
    }
}

fn control(stream: &mut TcpStream, head: &Head, body: &[u8], service: Service, renderer: &Renderer) -> std::io::Result<()> {
    let xml = [("CONTENT-TYPE", "text/xml; charset=\"utf-8\"".to_string()), ("EXT", String::new())];
    let text = String::from_utf8_lossy(body);
    let action = match soap::parse(&text) {
        Ok(a) => a,
        Err(e) => {
            log!("bad SOAP request: {e}");
            return reply(stream, "500 Internal Server Error", &xml, soap::fault(401, "Invalid Action").as_bytes());
        }
    };
    // The SOAPACTION header names the same action as the body.
    if let Some(sa) = head.header("soapaction") {
        let named = sa.trim_matches('"').rsplit('#').next().unwrap_or("");
        if !named.is_empty() && named != action.name {
            return reply(stream, "500 Internal Server Error", &xml, soap::fault(401, "Invalid Action").as_bytes());
        }
    }
    const POLLS: [&str; 9] = [
        "GetPositionInfo", "GetTransportInfo", "GetMediaInfo", "GetCurrentTransportActions",
        "GetVolume", "GetVolumeDB", "GetVolumeDBRange", "GetMute", "GetProtocolInfo",
    ];
    if !POLLS.contains(&action.name.as_str()) {
        let args: Vec<String> = action
            .args
            .iter()
            .filter(|(k, _)| k != "InstanceID" && k != "Channel")
            .map(|(k, v)| if k.ends_with("MetaData") { format!("{k}=<{} bytes>", v.len()) } else { format!("{k}={v}") })
            .collect();
        log!("{} {}", action.name, args.join(" "));
    }
    match renderer.handle(service, &action) {
        Reply::Ok(values) => {
            let pairs: Vec<(&str, String)> = values.into_iter().collect();
            reply(stream, "200 OK", &xml, soap::response(&service.urn(), &action.name, &pairs).as_bytes())
        }
        Reply::Fault(code, text) => {
            if action.name != "GetPositionInfo" {
                log!("{} -> {code} {text}", action.name);
            }
            reply(stream, "500 Internal Server Error", &xml, soap::fault(code, text).as_bytes())
        }
    }
}

fn subscribe(stream: &mut TcpStream, head: &Head, service: Service, events: &Events) -> std::io::Result<()> {
    let timeout = head.header("timeout");
    if let Some(sid) = head.header("sid") {
        if head.header("callback").is_some() || head.header("nt").is_some() {
            return reply(stream, "400 Bad Request", &[], b"");
        }
        return match events.renew(service, sid, timeout) {
            Some(secs) => reply(stream, "200 OK", &[("SID", sid.to_string()), ("TIMEOUT", format!("Second-{secs}"))], b""),
            None => reply(stream, "412 Precondition Failed", &[], b""),
        };
    }
    if head.header("nt") != Some("upnp:event") {
        return reply(stream, "412 Precondition Failed", &[], b"");
    }
    match head.header("callback").and_then(|cb| events.subscribe(service, cb, timeout)) {
        Some((sid, secs)) => reply(stream, "200 OK", &[("SID", sid), ("TIMEOUT", format!("Second-{secs}"))], b""),
        None => reply(stream, "412 Precondition Failed", &[], b""),
    }
}
