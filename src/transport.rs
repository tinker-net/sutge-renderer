//! AVTransport, RenderingControl and ConnectionManager, as Audirvāna uses them
//! (docs/audirvana-spec.md §2 and §6).

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};

use crate::alsa::Mixer;
use crate::player::{Command, PlayState, Status, Track};
use crate::upnp::description::Service;
use crate::upnp::gena::Events;
use crate::upnp::soap::Action;

pub struct MixerConfig {
    pub device: String,
    pub control: Option<String>,
    pub index: u32,
    /// The user's level while DSD plays (A-CTL-10): shown instead of the mixer's,
    /// and volume changes are ignored until the player puts it back.
    pub held: Arc<Mutex<Option<crate::alsa::MixerLevel>>>,
}

#[derive(Default)]
struct State {
    uri: String,
    metadata: String,
    next_uri: String,
    next_metadata: String,
    /// Audirvāna's test URI (A-CTL-7): accepted, never fetched.
    parked: bool,
    /// The last error belongs to the current URI.
    error: bool,
    seen_advanced: u64,
    seen_error: Option<String>,
    start_ms: u64,
    /// The mixer step the last SetVolume left and the percentage it asked for,
    /// so GetVolume answers the same number back (A-CTL-9).
    volume: Option<(i64, i64)>,
}

pub struct Renderer {
    player: Mutex<Sender<Command>>,
    status: Arc<Mutex<Status>>,
    state: Mutex<State>,
    mixer: MixerConfig,
    events: OnceLock<Arc<Events>>,
    dsd: bool,
}

pub enum Reply {
    Ok(Vec<(&'static str, String)>),
    Fault(u16, &'static str),
}

const AVT: &str = "urn:schemas-upnp-org:metadata-1-0/AVT/";
const RCS: &str = "urn:schemas-upnp-org:metadata-1-0/RCS/";

pub fn format_time(ms: u64) -> String {
    format!("{}:{:02}:{:02}.{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// H+:MM:SS[.F+] or H+:MM:SS[.F0/F1]; negative or absurd values are rejected.
pub fn parse_time(text: &str) -> Option<u64> {
    let text = text.trim();
    if text.starts_with('-') {
        return None;
    }
    let mut parts = text.split(':');
    let (h, m, s) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let h: u64 = h.parse().ok()?;
    let m: u64 = m.parse().ok()?;
    let (sec, frac) = s.split_once('.').unwrap_or((s, ""));
    let sec: u64 = sec.parse().ok()?;
    if m >= 60 || sec >= 60 {
        return None;
    }
    let ms = if frac.is_empty() || frac.contains('/') {
        0
    } else {
        let digits: String = frac.chars().take(3).collect();
        digits.parse::<u64>().ok()? * 10u64.pow(3 - digits.len() as u32)
    };
    Some(((h * 60 + m) * 60 + sec) * 1000 + ms)
}

/// Duration attribute of the first <res>, if it is a real duration (A-HTTP-3).
pub fn didl_duration(metadata: &str) -> Option<u64> {
    let res = metadata.find("<res")?;
    let tag_end = metadata[res..].find('>')? + res;
    let tag = &metadata[res..tag_end];
    let d = tag.find("duration=\"")? + "duration=\"".len();
    let value = &tag[d..d + tag[d..].find('"')?];
    parse_time(value).filter(|&ms| ms > 0 && ms < 48 * 3_600_000)
}

fn is_parked(uri: &str, metadata: &str) -> bool {
    uri.ends_with("/audioTest.pcm") || metadata.contains("audio/L16")
}

impl Renderer {
    pub fn new(player: Sender<Command>, status: Arc<Mutex<Status>>, mixer: MixerConfig, dsd: bool) -> Arc<Renderer> {
        Arc::new(Renderer { player: Mutex::new(player), status, state: Mutex::new(State::default()), mixer, events: OnceLock::new(), dsd })
    }

    pub fn attach_events(&self, events: Arc<Events>) {
        let _ = self.events.set(events);
    }

    fn changed(&self, service: Service) {
        if let Some(e) = self.events.get() {
            e.changed(service);
        }
    }

    fn send(&self, command: Command) {
        let _ = self.player.lock().unwrap().send(command);
    }

    /// Called by the player whenever its state changes.
    pub fn player_changed(&self) {
        self.sync();
        self.changed(Service::AvTransport);
    }

    /// Follow gapless advances and errors reported by the player.
    fn sync(&self) -> Status {
        let status = self.status.lock().unwrap().clone();
        let mut st = self.state.lock().unwrap();
        if status.advanced != st.seen_advanced {
            st.seen_advanced = status.advanced;
            if let Some(t) = &status.track {
                if t.uri == st.next_uri {
                    st.uri = std::mem::take(&mut st.next_uri);
                    st.metadata = std::mem::take(&mut st.next_metadata);
                } else if t.uri != st.uri {
                    st.uri = t.uri.clone();
                    st.metadata = t.metadata.clone();
                }
            }
        }
        if status.error != st.seen_error {
            st.seen_error = status.error.clone();
            st.error = status.error.is_some();
        }
        status
    }

    fn transport_state(&self, status: &Status, st: &State) -> &'static str {
        if st.uri.is_empty() {
            return "NO_MEDIA_PRESENT";
        }
        if st.parked {
            return "STOPPED";
        }
        match status.state {
            PlayState::Stopped => "STOPPED",
            PlayState::Transitioning => "TRANSITIONING",
            PlayState::Playing => "PLAYING",
            PlayState::Paused => "PAUSED_PLAYBACK",
        }
    }

    fn actions(&self, state: &str, st: &State) -> String {
        let mut a: Vec<&str> = match state {
            "PLAYING" | "TRANSITIONING" => vec!["Pause", "Stop", "Seek"],
            "PAUSED_PLAYBACK" => vec!["Play", "Stop", "Seek"],
            "STOPPED" => vec!["Play", "Seek"],
            _ => vec!["Stop"], // never empty (A-CTL-1)
        };
        if !st.next_uri.is_empty() {
            a.push("Next");
        }
        a.join(",")
    }

    fn track(uri: &str, metadata: &str) -> Track {
        Track { uri: uri.to_string(), metadata: metadata.to_string(), duration_hint_ms: didl_duration(metadata) }
    }

    pub fn sink_protocols(&self) -> String {
        let mut p = vec!["http-get:*:audio/wav:*", "http-get:*:audio/x-wav:*"];
        if self.dsd {
            p.push("http-get:*:audio/dff:*");
            p.push("http-get:*:audio/x-dff:*");
        }
        p.join(",")
    }

    pub fn handle(&self, service: Service, a: &Action) -> Reply {
        if let Some(id) = a.arg("InstanceID") {
            if id.trim() != "0" {
                return Reply::Fault(718, "Invalid InstanceID");
            }
        }
        match service {
            Service::AvTransport => self.avtransport(a),
            Service::RenderingControl => self.rendering(a),
            Service::ConnectionManager => self.connection(a),
        }
    }

    fn avtransport(&self, a: &Action) -> Reply {
        let status = self.sync();
        match a.name.as_str() {
            "SetAVTransportURI" => {
                let uri = a.arg("CurrentURI").unwrap_or("").trim().to_string();
                let metadata = a.arg("CurrentURIMetaData").unwrap_or("").to_string();
                let was_playing = matches!(status.state, PlayState::Playing | PlayState::Transitioning);
                let mut st = self.state.lock().unwrap();
                st.error = false;
                st.start_ms = 0;
                if uri.is_empty() {
                    *st = State { seen_advanced: st.seen_advanced, seen_error: st.seen_error.clone(), ..State::default() };
                    drop(st);
                    self.send(Command::Stop);
                } else if is_parked(&uri, &metadata) {
                    st.uri = uri;
                    st.metadata = metadata;
                    st.parked = true;
                    drop(st);
                    self.send(Command::Stop);
                } else if !uri.starts_with("http://") {
                    return Reply::Fault(714, "Illegal MIME-type or unsupported URI");
                } else {
                    st.parked = false;
                    st.uri = uri.clone();
                    st.metadata = metadata.clone();
                    // A-CTL-8: a new current track drops the queued one, which
                    // belonged to the old queue.
                    let had_next = !st.next_uri.is_empty();
                    st.next_uri.clear();
                    st.next_metadata.clear();
                    drop(st);
                    if had_next {
                        self.send(Command::SetNext(None));
                    }
                    if was_playing {
                        self.send(Command::Play { track: Self::track(&uri, &metadata), start_ms: 0 });
                    } else {
                        self.send(Command::Stop);
                    }
                }
                self.changed(Service::AvTransport);
                Reply::Ok(vec![])
            }
            "SetNextAVTransportURI" => {
                let uri = a.arg("NextURI").unwrap_or("").trim().to_string();
                let metadata = a.arg("NextURIMetaData").unwrap_or("").to_string();
                if !uri.is_empty() && !uri.starts_with("http://") {
                    return Reply::Fault(714, "Illegal MIME-type or unsupported URI");
                }
                let mut st = self.state.lock().unwrap();
                st.next_uri = uri.clone();
                st.next_metadata = metadata.clone();
                drop(st);
                // Empty clears the queued track (A-CTL-4).
                self.send(Command::SetNext((!uri.is_empty()).then(|| Self::track(&uri, &metadata))));
                self.changed(Service::AvTransport);
                Reply::Ok(vec![])
            }
            "Play" => {
                let st = self.state.lock().unwrap();
                if st.uri.is_empty() {
                    return Reply::Fault(701, "No media to play");
                }
                if st.parked {
                    return Reply::Ok(vec![]); // A-CTL-7: the test URI is never played
                }
                let (uri, metadata, start) = (st.uri.clone(), st.metadata.clone(), st.start_ms);
                drop(st);
                match status.state {
                    PlayState::Paused => self.send(Command::Resume),
                    PlayState::Playing | PlayState::Transitioning => {}
                    PlayState::Stopped => {
                        self.state.lock().unwrap().start_ms = 0;
                        self.state.lock().unwrap().error = false;
                        self.send(Command::Play { track: Self::track(&uri, &metadata), start_ms: start });
                    }
                }
                Reply::Ok(vec![])
            }
            "Pause" => {
                // Accepted in every state (A-CTL-2).
                if matches!(status.state, PlayState::Playing | PlayState::Transitioning) {
                    self.send(Command::Pause);
                }
                Reply::Ok(vec![])
            }
            "Stop" => {
                self.state.lock().unwrap().start_ms = 0;
                self.send(Command::Stop);
                Reply::Ok(vec![])
            }
            "Seek" => {
                let unit = a.arg("Unit").unwrap_or("");
                if unit != "REL_TIME" && unit != "ABS_TIME" {
                    return Reply::Fault(710, "Seek mode not supported");
                }
                let Some(ms) = parse_time(a.arg("Target").unwrap_or("")) else {
                    return Reply::Fault(711, "Illegal seek target");
                };
                match status.state {
                    PlayState::Stopped => self.state.lock().unwrap().start_ms = ms,
                    _ => self.send(Command::Seek(ms)),
                }
                Reply::Ok(vec![])
            }
            "Next" => {
                let has_next = !self.state.lock().unwrap().next_uri.is_empty();
                if !has_next {
                    return Reply::Fault(711, "No next track");
                }
                if status.state == PlayState::Stopped {
                    let mut st = self.state.lock().unwrap();
                    st.uri = std::mem::take(&mut st.next_uri);
                    st.metadata = std::mem::take(&mut st.next_metadata);
                    drop(st);
                    self.send(Command::SetNext(None));
                    self.changed(Service::AvTransport);
                } else {
                    self.send(Command::Skip);
                }
                Reply::Ok(vec![])
            }
            "Previous" => Reply::Fault(711, "Audirvana owns the queue"),
            "SetPlayMode" => match a.arg("NewPlayMode").unwrap_or("") {
                "NORMAL" => Reply::Ok(vec![]),
                _ => Reply::Fault(712, "Play mode not supported"),
            },
            "GetTransportInfo" => {
                let st = self.state.lock().unwrap();
                Reply::Ok(vec![
                    ("CurrentTransportState", self.transport_state(&status, &st).into()),
                    ("CurrentTransportStatus", if st.error { "ERROR_OCCURRED" } else { "OK" }.into()),
                    ("CurrentSpeed", "1".into()),
                ])
            }
            "GetPositionInfo" => {
                let st = self.state.lock().unwrap();
                let playing_this = status.track.as_ref().is_some_and(|t| t.uri == st.uri) && status.state != PlayState::Stopped;
                let (rel, duration) = if playing_this { (status.position_ms, status.duration_ms) } else { (0, didl_duration(&st.metadata)) };
                Reply::Ok(vec![
                    ("Track", if st.uri.is_empty() { "0" } else { "1" }.into()),
                    ("TrackDuration", duration.map_or_else(|| "0:00:00".into(), format_time)),
                    ("TrackMetaData", st.metadata.clone()),
                    ("TrackURI", st.uri.clone()),
                    ("RelTime", format_time(rel)),
                    ("AbsTime", format_time(rel)),
                    ("RelCount", "2147483647".into()),
                    ("AbsCount", "2147483647".into()),
                ])
            }
            "GetMediaInfo" => {
                let st = self.state.lock().unwrap();
                Reply::Ok(vec![
                    ("NrTracks", if st.uri.is_empty() { "0" } else { "1" }.into()),
                    ("MediaDuration", didl_duration(&st.metadata).map_or_else(|| "0:00:00".into(), format_time)),
                    ("CurrentURI", st.uri.clone()),
                    ("CurrentURIMetaData", st.metadata.clone()),
                    ("NextURI", st.next_uri.clone()),
                    ("NextURIMetaData", st.next_metadata.clone()),
                    ("PlayMedium", if st.uri.is_empty() { "NONE" } else { "NETWORK" }.into()),
                    ("RecordMedium", "NOT_IMPLEMENTED".into()),
                    ("WriteStatus", "NOT_IMPLEMENTED".into()),
                ])
            }
            "GetCurrentTransportActions" => {
                let st = self.state.lock().unwrap();
                let state = self.transport_state(&status, &st);
                Reply::Ok(vec![("Actions", self.actions(state, &st))])
            }
            "GetDeviceCapabilities" => Reply::Ok(vec![
                ("PlayMedia", "NETWORK".into()),
                ("RecMedia", "NOT_IMPLEMENTED".into()),
                ("RecQualityModes", "NOT_IMPLEMENTED".into()),
            ]),
            "GetTransportSettings" => Reply::Ok(vec![("PlayMode", "NORMAL".into()), ("RecQualityMode", "NOT_IMPLEMENTED".into())]),
            _ => Reply::Fault(401, "Invalid Action"),
        }
    }

    fn mixer(&self) -> Result<Mixer, Reply> {
        let Some(control) = &self.mixer.control else { return Err(Reply::Fault(501, "No hardware volume control configured")) };
        Mixer::open(&self.mixer.device, control, self.mixer.index).map_err(|e| {
            log!("{e}");
            Reply::Fault(501, "Hardware volume control unavailable")
        })
    }

    /// A-CTL-9: the percentage follows loudness when the control has a dB scale.
    fn volume_percent(&self, level: &crate::alsa::MixerLevel) -> u64 {
        if let Some((raw, percent)) = self.state.lock().unwrap().volume {
            if raw == level.raw {
                return percent as u64;
            }
        }
        if let Some((db, min, max)) = level.centidb {
            return centidb_to_percent(db, min, max) as u64;
        }
        let span = (level.raw_max - level.raw_min).max(1);
        (((level.raw - level.raw_min) * 100 + span / 2) / span).clamp(0, 100) as u64
    }

    /// A-CTL-10: while DSD plays, the level shown is the one kept for PCM.
    fn shown(&self, real: crate::alsa::MixerLevel) -> crate::alsa::MixerLevel {
        self.mixer.held.lock().unwrap().unwrap_or(real)
    }

    fn rendering(&self, a: &Action) -> Reply {
        if let Some(ch) = a.arg("Channel") {
            if ch != "Master" {
                return Reply::Fault(402, "Invalid channel");
            }
        }
        if matches!(a.name.as_str(), "SetVolume" | "SetVolumeDB") && self.mixer.held.lock().unwrap().is_some() {
            log!("{}: ignored, DSD is playing (dsd_volume=off)", a.name);
            return Reply::Ok(vec![]);
        }
        let result = match a.name.as_str() {
            "ListPresets" => return Reply::Ok(vec![("CurrentPresetNameList", "FactoryDefaults".into())]),
            "SelectPreset" => return Reply::Ok(vec![]),
            name => (|| -> Result<Reply, Reply> {
                let mixer = self.mixer()?;
                let level = self.shown(mixer.level().map_err(|_| Reply::Fault(501, "Cannot read the volume"))?);
                let failed = |_| Reply::Fault(501, "Cannot set the volume");
                Ok(match name {
                    "GetVolume" => Reply::Ok(vec![("CurrentVolume", self.volume_percent(&level).to_string())]),
                    "SetVolume" => {
                        let v: i64 = a.arg("DesiredVolume").and_then(|v| v.trim().parse().ok()).filter(|v| (0..=100).contains(v)).ok_or(Reply::Fault(402, "Invalid volume"))?;
                        if let Some((_, min, max)) = level.centidb {
                            mixer.set_centidb(percent_to_centidb(v, min, max)).map_err(failed)?;
                        } else {
                            mixer.set_raw(level.raw_min + (v * (level.raw_max - level.raw_min) + 50) / 100).map_err(failed)?;
                        }
                        let now = mixer.level().map_err(failed)?;
                        self.state.lock().unwrap().volume = Some((now.raw, v));
                        self.changed(Service::RenderingControl);
                        Reply::Ok(vec![])
                    }
                    "GetVolumeDB" => {
                        let (db, _, _) = level.centidb.ok_or(Reply::Fault(501, "No dB scale"))?;
                        Reply::Ok(vec![("CurrentVolume", to_256(db).to_string())])
                    }
                    "SetVolumeDB" => {
                        let (_, min, max) = level.centidb.ok_or(Reply::Fault(501, "No dB scale"))?;
                        let v: i64 = a.arg("DesiredVolume").and_then(|v| v.trim().parse().ok()).ok_or(Reply::Fault(402, "Invalid volume"))?;
                        let centidb = (v * 100 / 256).clamp(min.max(-32_767 * 100 / 256), max);
                        mixer.set_centidb(centidb).map_err(failed)?;
                        self.changed(Service::RenderingControl);
                        Reply::Ok(vec![])
                    }
                    "GetVolumeDBRange" => {
                        let (_, min, max) = level.centidb.ok_or(Reply::Fault(501, "No dB scale"))?;
                        Reply::Ok(vec![("MinValue", to_256(min).to_string()), ("MaxValue", to_256(max).to_string())])
                    }
                    "GetMute" => Reply::Ok(vec![("CurrentMute", if level.muted == Some(true) { "1" } else { "0" }.into())]),
                    "SetMute" => {
                        let m = matches!(a.arg("DesiredMute").map(str::trim), Some("1") | Some("true") | Some("yes"));
                        if !mixer.set_muted(m).map_err(failed)? && m {
                            return Err(Reply::Fault(501, "No hardware mute"));
                        }
                        self.changed(Service::RenderingControl);
                        Reply::Ok(vec![])
                    }
                    _ => Reply::Fault(401, "Invalid Action"),
                })
            })(),
        };
        result.unwrap_or_else(|r| r)
    }

    fn connection(&self, a: &Action) -> Reply {
        match a.name.as_str() {
            "GetProtocolInfo" => Reply::Ok(vec![("Source", String::new()), ("Sink", self.sink_protocols())]),
            "GetCurrentConnectionIDs" => Reply::Ok(vec![("ConnectionIDs", "0".into())]),
            "GetCurrentConnectionInfo" => {
                if a.arg("ConnectionID").map(str::trim) != Some("0") {
                    return Reply::Fault(706, "Invalid connection reference");
                }
                Reply::Ok(vec![
                    ("RcsID", "0".into()),
                    ("AVTransportID", "0".into()),
                    ("ProtocolInfo", String::new()),
                    ("PeerConnectionManager", String::new()),
                    ("PeerConnectionID", "-1".into()),
                    ("Direction", "Input".into()),
                    ("Status", "OK".into()),
                ])
            }
            _ => Reply::Fault(401, "Invalid Action"),
        }
    }

    /// Evented variables of `service` (A-EVT-2).
    pub fn snapshot(&self, service: Service) -> Vec<(&'static str, String)> {
        match service {
            Service::AvTransport => {
                let status = self.sync();
                let st = self.state.lock().unwrap();
                let state = self.transport_state(&status, &st);
                let duration = status.duration_ms.or_else(|| didl_duration(&st.metadata)).map_or_else(|| "0:00:00".into(), format_time);
                let vars = [
                    ("TransportState", state.to_string()),
                    ("TransportStatus", if st.error { "ERROR_OCCURRED" } else { "OK" }.to_string()),
                    ("CurrentPlayMode", "NORMAL".into()),
                    ("TransportPlaySpeed", "1".into()),
                    ("NumberOfTracks", if st.uri.is_empty() { "0" } else { "1" }.into()),
                    ("CurrentTrack", if st.uri.is_empty() { "0" } else { "1" }.into()),
                    ("CurrentTrackDuration", duration.clone()),
                    ("CurrentMediaDuration", duration),
                    ("AVTransportURI", st.uri.clone()),
                    ("AVTransportURIMetaData", st.metadata.clone()),
                    ("CurrentTrackURI", st.uri.clone()),
                    ("CurrentTrackMetaData", st.metadata.clone()),
                    ("NextAVTransportURI", st.next_uri.clone()),
                    ("NextAVTransportURIMetaData", st.next_metadata.clone()),
                    ("CurrentTransportActions", self.actions(state, &st)),
                    ("PlaybackStorageMedium", if st.uri.is_empty() { "NONE" } else { "NETWORK" }.into()),
                ];
                vec![("LastChange", last_change(AVT, &vars, &[]))]
            }
            Service::RenderingControl => {
                let level = self.mixer.control.as_ref().and_then(|c| Mixer::open(&self.mixer.device, c, self.mixer.index).ok()).and_then(|m| m.level().ok()).map(|l| self.shown(l));
                let mut vars = vec![("PresetNameList", "FactoryDefaults".to_string())];
                let mut channel = Vec::new();
                if let Some(l) = level {
                    channel.push(("Volume", self.volume_percent(&l).to_string()));
                    if let Some((db, _, _)) = l.centidb {
                        channel.push(("VolumeDB", to_256(db).to_string()));
                    }
                    channel.push(("Mute", if l.muted == Some(true) { "1" } else { "0" }.to_string()));
                } else {
                    vars.push(("Mute", "0".into()));
                }
                vec![("LastChange", last_change(RCS, &vars, &channel))]
            }
            Service::ConnectionManager => vec![
                ("SourceProtocolInfo", String::new()),
                ("SinkProtocolInfo", self.sink_protocols()),
                ("CurrentConnectionIDs", "0".into()),
            ],
        }
    }
}

/// Percentage to hundredths of a dB, as alsamixer maps volumes: 60 dB per decade
/// of the slider, so 50 % is about -18 dB, 25 % about -35 dB and 10 % about -58 dB,
/// instead of spreading the steps evenly (with a 127 dB range that left only the
/// top 20 % audible).
fn percent_to_centidb(percent: i64, min: i64, max: i64) -> i64 {
    if percent <= 0 || max <= min {
        return if percent <= 0 { min } else { max };
    }
    if percent >= 100 {
        return max;
    }
    let floor = 10f64.powf((min - max) as f64 / 6000.0);
    let norm = percent as f64 / 100.0 * (1.0 - floor) + floor;
    ((max as f64 + 6000.0 * norm.log10()).round() as i64).clamp(min, max)
}

fn centidb_to_percent(centidb: i64, min: i64, max: i64) -> i64 {
    if max <= min {
        return 100;
    }
    let floor = 10f64.powf((min - max) as f64 / 6000.0);
    let norm = (10f64.powf((centidb - max) as f64 / 6000.0) - floor) / (1.0 - floor);
    (norm * 100.0).round().clamp(0.0, 100.0) as i64
}

fn to_256(centidb: i64) -> i64 {
    (centidb * 256 / 100).clamp(-32_768, 32_767)
}

fn last_change(ns: &str, vars: &[(&str, String)], master: &[(&str, String)]) -> String {
    use crate::http::xml_escape;
    let mut out = format!("<Event xmlns=\"{ns}\"><InstanceID val=\"0\">");
    for (k, v) in vars {
        out.push_str(&format!("<{k} val=\"{}\"/>", xml_escape(v)));
    }
    for (k, v) in master {
        out.push_str(&format!("<{k} channel=\"Master\" val=\"{}\"/>", xml_escape(v)));
    }
    out.push_str("</InstanceID></Event>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(parse_time("0:00:30.000"), Some(30_000));
        assert_eq!(parse_time("0:12:40.000"), Some(760_000));
        assert_eq!(parse_time("1:02:03.5"), Some(3_723_500));
        assert_eq!(parse_time("-132885:-21:-28.000"), None);
        assert_eq!(format_time(3_723_500), "1:02:03.500");
    }

    #[test]
    fn didl_durations_from_audirvana() {
        let real = r#"<DIDL-Lite><item><res duration="0:03:22.000" size="1144690306">x</res></item></DIDL-Lite>"#;
        assert_eq!(didl_duration(real), Some(202_000));
        let gapless = r#"<DIDL-Lite><item><res duration="129963:36:39.000">x</res></item></DIDL-Lite>"#;
        assert_eq!(didl_duration(gapless), None);
        let negative = r#"<DIDL-Lite><item><res duration="-132885:-21:-28.000">x</res></item></DIDL-Lite>"#;
        assert_eq!(didl_duration(negative), None);
    }

    #[test]
    fn new_current_uri_drops_the_queued_track() {
        use std::sync::mpsc::channel;
        let (tx, rx) = channel();
        let mixer = MixerConfig { device: String::new(), control: None, index: 0, held: Arc::default() };
        let r = Renderer::new(tx, Arc::new(Mutex::new(Status::default())), mixer, true);
        let act = |name: &str, args: &[(&str, &str)]| Action {
            name: name.into(),
            args: args.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        };
        let base = "http://192.168.0.232:21871/audirvana/z2/";
        r.handle(Service::AvTransport, &act("SetAVTransportURI", &[("CurrentURI", &format!("{base}audio_f_279.dff"))]));
        r.handle(Service::AvTransport, &act("SetNextAVTransportURI", &[("NextURI", &format!("{base}audio_f_280.dff"))]));
        while rx.try_recv().is_ok() {}
        // 2026-12-21 23:37:25: Stop, then the radio, with no empty NextURI in between.
        r.handle(Service::AvTransport, &act("SetAVTransportURI", &[("CurrentURI", &format!("{base}audio_r_281.dff"))]));
        assert!(rx.try_iter().any(|c| matches!(c, Command::SetNext(None))));
        assert!(r.state.lock().unwrap().next_uri.is_empty());
        assert_eq!(r.state.lock().unwrap().uri, format!("{base}audio_r_281.dff"));
    }

    #[test]
    fn volume_percent_follows_loudness() {
        let (min, max) = (-12_700, 0); // E30 II Lite and D10s: -127 to 0 dB
        assert_eq!(percent_to_centidb(0, min, max), min);
        assert_eq!(percent_to_centidb(100, min, max), max);
        assert!((-1_850..=-1_750).contains(&percent_to_centidb(50, min, max)));
        assert!((-5_900..=-5_750).contains(&percent_to_centidb(10, min, max)));
        for p in 0..=100 {
            let db = percent_to_centidb(p, min, max);
            assert_eq!(centidb_to_percent(db, min, max), p, "{p} %");
        }
        assert!((0..=100).all(|p| percent_to_centidb(p, min, max) <= percent_to_centidb(p + 1, min, max)));
    }

    #[test]
    fn volume_is_left_alone_while_dsd_plays() {
        use std::sync::mpsc::channel;
        let (tx, _rx) = channel();
        let held: Arc<Mutex<Option<crate::alsa::MixerLevel>>> = Arc::default();
        // No mixer configured: a volume change that got through would fail with 501.
        let mixer = MixerConfig { device: String::new(), control: None, index: 0, held: Arc::clone(&held) };
        let r = Renderer::new(tx, Arc::new(Mutex::new(Status::default())), mixer, true);
        let set = Action { name: "SetVolume".into(), args: vec![("Channel".into(), "Master".into()), ("DesiredVolume".into(), "50".into())] };
        assert!(matches!(r.handle(Service::RenderingControl, &set), Reply::Fault(501, _)));
        let user = crate::alsa::MixerLevel { raw: 104, raw_min: 0, raw_max: 127, centidb: Some((-2_300, -12_700, 0)), muted: Some(false) };
        *held.lock().unwrap() = Some(user);
        assert!(matches!(r.handle(Service::RenderingControl, &set), Reply::Ok(_)));
        let mut full = user;
        full.raw = 127;
        full.centidb = Some((0, -12_700, 0));
        assert_eq!(r.shown(full).raw, 104, "the level kept for PCM is the one shown");
        *held.lock().unwrap() = None;
        assert!(matches!(r.handle(Service::RenderingControl, &set), Reply::Fault(501, _)));
    }

    #[test]
    fn park_uri() {
        assert!(is_parked("http://192.168.0.232:21871/audirvana/z10/audioTest.pcm", ""));
        assert!(!is_parked("http://h/audirvana/z9/gaplessAudio_r_4.wav", "<res protocolInfo=\"http-get:*:audio/wav:*\">"));
    }
}
