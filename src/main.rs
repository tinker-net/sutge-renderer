//! sutge-renderer: a UPnP AV MediaRenderer built only for Audirvāna.
//! The behaviour it implements is specified in docs/audirvana-spec.md.

#[macro_use]
mod log;
mod alsa;
mod config;
mod format;
mod http;
mod pack;
mod player;
mod source;
mod transport;
mod upnp;

#[cfg(test)]
mod itest;

use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use config::Config;
use player::{AlsaOutput, PlayerOptions, Status};
use source::SourceOptions;
use transport::{MixerConfig, Renderer};
use upnp::{gena::Events, server::Device, ssdp::Ssdp};

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: std::ffi::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

extern "C" {
    fn signal(sig: std::ffi::c_int, handler: extern "C" fn(std::ffi::c_int)) -> usize;
    fn mallopt(param: std::ffi::c_int, value: std::ffi::c_int) -> std::ffi::c_int;
}

/// Serve every allocation of 256 KiB or more (the audio buffers) with its own mmap,
/// so freeing it gives the memory straight back to the system. Without a fixed value
/// glibc raises the threshold after the first big free, then keeps the buffers of a
/// 352.8 kHz stream (megabytes) in a thread arena that malloc_trim never shrinks.
fn fix_mmap_threshold() {
    const M_MMAP_THRESHOLD: std::ffi::c_int = -3;
    // SAFETY: mallopt only changes allocator tuning; called before any thread starts.
    unsafe { mallopt(M_MMAP_THRESHOLD, 256 * 1024) };
}

/// Stable device identity: the same machine and name always give the same UUID.
fn stable_uuid(name: &str) -> String {
    let machine = std::fs::read_to_string("/etc/machine-id").unwrap_or_default();
    let mut bytes = [0u8; 16];
    for (half, seed) in [0xcbf2_9ce4_8422_2325u64, 0x8422_2325_cbf2_9ce4].into_iter().enumerate() {
        let mut h = seed;
        for b in machine.trim().bytes().chain(b"|sutge-renderer|".iter().copied()).chain(name.bytes()) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        bytes[half * 8..half * 8 + 8].copy_from_slice(&h.to_be_bytes());
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    upnp::gena::format_uuid(&bytes)
}

/// The IPv4 address multicast goes out from.
fn local_address() -> std::io::Result<Ipv4Addr> {
    let probe = UdpSocket::bind("0.0.0.0:0")?;
    probe.connect("239.255.255.250:1900")?;
    match probe.local_addr()?.ip() {
        std::net::IpAddr::V4(a) if !a.is_unspecified() => Ok(a),
        _ => Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no IPv4 address")),
    }
}

fn usage() -> ! {
    eprintln!("usage: sutge-renderer [--config FILE]\n       sutge-renderer --version");
    std::process::exit(2)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut path = PathBuf::from("/etc/sutge-renderer.conf");
    while let Some(a) = args.next() {
        match a.as_str() {
            "--config" => path = args.next().map(PathBuf::from).unwrap_or_else(|| usage()),
            "--version" => {
                println!("sutge-renderer {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            _ => usage(),
        }
    }
    if let Err(e) = run(&path) {
        log!("{e}");
        std::process::exit(1);
    }
}

fn run(path: &std::path::Path) -> Result<(), String> {
    fix_mmap_threshold();
    let config = Config::load(path)?;
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        signal(2, on_signal);
        signal(15, on_signal);
    }
    let address = match config.address {
        Some(a) => a,
        None => local_address().map_err(|e| format!("finding the LAN address: {e}"))?,
    };
    let uuid = config.uuid.clone().unwrap_or_else(|| stable_uuid(&config.name));

    let status = Arc::new(Mutex::new(Status::default()));
    let (commands, receiver) = mpsc::channel();
    let held = Arc::default();
    let renderer = Renderer::new(
        commands,
        Arc::clone(&status),
        MixerConfig { device: config.device.clone(), control: config.mixer.clone(), index: config.mixer_index, held: Arc::clone(&held) },
        config.dsd,
    );
    let output = AlsaOutput {
        pcm: alsa::AlsaPcm::new(&config.device)?,
        dsd_volume: match (&config.mixer, config.dsd_volume) {
            (Some(control), false) => {
                Some(player::DsdVolume { device: config.device.clone(), control: control.clone(), index: config.mixer_index, held })
            }
            _ => None,
        },
        settings: alsa::PcmSettings { buffer_ms: config.buffer_ms, period_ms: config.period_ms },
        wake_reset: (config.wake_reset_seconds > 0).then(|| Duration::from_secs(config.wake_reset_seconds)),
        closed_at: None,
    };
    let options = PlayerOptions {
        prebuffer_ms: config.prebuffer_ms,
        source: SourceOptions { stall: Duration::from_secs(config.http_stall_seconds), retries: config.http_retries },
        dac_return: Duration::from_secs(10),
    };
    let for_player = Arc::clone(&renderer);
    player::spawn(output, options, receiver, status, Box::new(move || for_player.player_changed()));

    let for_events = Arc::clone(&renderer);
    let events = Events::start(Box::new(move |s| for_events.snapshot(s)));
    renderer.attach_events(Arc::clone(&events));

    let listener = TcpListener::bind(SocketAddrV4::new(address, config.port)).map_err(|e| format!("listening on {address}:{}: {e}", config.port))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let device = Arc::new(Device { name: config.name.clone(), uuid: uuid.clone() });
    upnp::server::serve(listener, device, Arc::clone(&renderer), events);

    let location = format!("http://{address}:{port}/description.xml");
    let ssdp = Arc::new(Ssdp { uuid: uuid.clone(), location: location.clone(), address });
    let stop = Arc::new(AtomicBool::new(false));
    let discovery = ssdp.run(Arc::clone(&stop)).map_err(|e| format!("starting SSDP: {e}"))?;
    log!("sutge-renderer {}: '{}' uuid:{uuid} at {location}, output {}", env!("CARGO_PKG_VERSION"), config.name, config.device);

    while !STOP.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(200));
    }
    log!("stopping");
    stop.store(true, Ordering::Relaxed);
    let _ = discovery.join();
    Ok(())
}
