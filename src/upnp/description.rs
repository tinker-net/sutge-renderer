//! Device and service descriptions (A-DISC-2, A-DISC-3).

use crate::http::xml_escape;

pub const DEVICE_TYPE: &str = "urn:schemas-upnp-org:device:MediaRenderer:1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    AvTransport,
    RenderingControl,
    ConnectionManager,
}

impl Service {
    pub const ALL: [Service; 3] = [Service::AvTransport, Service::RenderingControl, Service::ConnectionManager];

    pub fn name(self) -> &'static str {
        match self {
            Service::AvTransport => "AVTransport",
            Service::RenderingControl => "RenderingControl",
            Service::ConnectionManager => "ConnectionManager",
        }
    }
    pub fn urn(self) -> String {
        format!("urn:schemas-upnp-org:service:{}:1", self.name())
    }
    pub fn from_path(path: &str) -> Option<Service> {
        let first = path.trim_start_matches('/').split('/').next()?;
        Service::ALL.into_iter().find(|s| s.name() == first)
    }
}

pub fn device(name: &str, uuid: &str) -> String {
    let mut services = String::new();
    for s in Service::ALL {
        let n = s.name();
        services.push_str(&format!(
            "<service><serviceType>{}</serviceType><serviceId>urn:upnp-org:serviceId:{n}</serviceId><SCPDURL>/{n}/scpd.xml</SCPDURL><controlURL>/{n}/control</controlURL><eventSubURL>/{n}/event</eventSubURL></service>",
            s.urn()
        ));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<root xmlns=\"urn:schemas-upnp-org:device-1-0\"><specVersion><major>1</major><minor>0</minor></specVersion><device><deviceType>{DEVICE_TYPE}</deviceType><friendlyName>{}</friendlyName><manufacturer>tinker-net</manufacturer><modelDescription>UPnP renderer for Audirvana</modelDescription><modelName>sutge-renderer</modelName><modelNumber>{}</modelNumber><UDN>uuid:{uuid}</UDN><serviceList>{services}</serviceList></device></root>",
        xml_escape(name),
        env!("CARGO_PKG_VERSION")
    )
}

type Arg = (&'static str, bool, &'static str); // name, is_out, related state variable

fn action(name: &str, args: &[Arg]) -> String {
    let mut out = format!("<action><name>{name}</name><argumentList>");
    for (arg, is_out, var) in args {
        out.push_str(&format!(
            "<argument><name>{arg}</name><direction>{}</direction><relatedStateVariable>{var}</relatedStateVariable></argument>",
            if *is_out { "out" } else { "in" }
        ));
    }
    out.push_str("</argumentList></action>");
    out
}

fn var(name: &str, kind: &str, events: bool, allowed: &[&str]) -> String {
    let mut out = format!("<stateVariable sendEvents=\"{}\"><name>{name}</name><dataType>{kind}</dataType>", if events { "yes" } else { "no" });
    if !allowed.is_empty() {
        out.push_str("<allowedValueList>");
        for a in allowed {
            out.push_str(&format!("<allowedValue>{a}</allowedValue>"));
        }
        out.push_str("</allowedValueList>");
    }
    out.push_str("</stateVariable>");
    out
}

const I: bool = false;
const O: bool = true;

pub fn scpd(service: Service) -> String {
    let (actions, vars): (Vec<String>, Vec<String>) = match service {
        Service::AvTransport => {
            let id = ("InstanceID", I, "A_ARG_TYPE_InstanceID");
            (
                vec![
                    action("SetAVTransportURI", &[id, ("CurrentURI", I, "AVTransportURI"), ("CurrentURIMetaData", I, "AVTransportURIMetaData")]),
                    action("SetNextAVTransportURI", &[id, ("NextURI", I, "NextAVTransportURI"), ("NextURIMetaData", I, "NextAVTransportURIMetaData")]),
                    action("GetMediaInfo", &[id, ("NrTracks", O, "NumberOfTracks"), ("MediaDuration", O, "CurrentMediaDuration"), ("CurrentURI", O, "AVTransportURI"), ("CurrentURIMetaData", O, "AVTransportURIMetaData"), ("NextURI", O, "NextAVTransportURI"), ("NextURIMetaData", O, "NextAVTransportURIMetaData"), ("PlayMedium", O, "PlaybackStorageMedium"), ("RecordMedium", O, "RecordStorageMedium"), ("WriteStatus", O, "RecordMediumWriteStatus")]),
                    action("GetTransportInfo", &[id, ("CurrentTransportState", O, "TransportState"), ("CurrentTransportStatus", O, "TransportStatus"), ("CurrentSpeed", O, "TransportPlaySpeed")]),
                    action("GetPositionInfo", &[id, ("Track", O, "CurrentTrack"), ("TrackDuration", O, "CurrentTrackDuration"), ("TrackMetaData", O, "CurrentTrackMetaData"), ("TrackURI", O, "CurrentTrackURI"), ("RelTime", O, "RelativeTimePosition"), ("AbsTime", O, "AbsoluteTimePosition"), ("RelCount", O, "RelativeCounterPosition"), ("AbsCount", O, "AbsoluteCounterPosition")]),
                    action("GetDeviceCapabilities", &[id, ("PlayMedia", O, "PossiblePlaybackStorageMedia"), ("RecMedia", O, "PossibleRecordStorageMedia"), ("RecQualityModes", O, "PossibleRecordQualityModes")]),
                    action("GetTransportSettings", &[id, ("PlayMode", O, "CurrentPlayMode"), ("RecQualityMode", O, "CurrentRecordQualityMode")]),
                    action("Stop", &[id]),
                    action("Play", &[id, ("Speed", I, "TransportPlaySpeed")]),
                    action("Pause", &[id]),
                    action("Seek", &[id, ("Unit", I, "A_ARG_TYPE_SeekMode"), ("Target", I, "A_ARG_TYPE_SeekTarget")]),
                    action("Next", &[id]),
                    action("Previous", &[id]),
                    action("SetPlayMode", &[id, ("NewPlayMode", I, "CurrentPlayMode")]),
                    action("GetCurrentTransportActions", &[id, ("Actions", O, "CurrentTransportActions")]),
                ],
                vec![
                    var("TransportState", "string", false, &["STOPPED", "PLAYING", "PAUSED_PLAYBACK", "TRANSITIONING", "NO_MEDIA_PRESENT"]),
                    var("TransportStatus", "string", false, &["OK", "ERROR_OCCURRED"]),
                    var("PlaybackStorageMedium", "string", false, &["NETWORK", "NONE"]),
                    var("RecordStorageMedium", "string", false, &["NOT_IMPLEMENTED"]),
                    var("PossiblePlaybackStorageMedia", "string", false, &[]),
                    var("PossibleRecordStorageMedia", "string", false, &[]),
                    var("CurrentPlayMode", "string", false, &["NORMAL"]),
                    var("TransportPlaySpeed", "string", false, &["1"]),
                    var("RecordMediumWriteStatus", "string", false, &["NOT_IMPLEMENTED"]),
                    var("CurrentRecordQualityMode", "string", false, &["NOT_IMPLEMENTED"]),
                    var("PossibleRecordQualityModes", "string", false, &[]),
                    var("NumberOfTracks", "ui4", false, &[]),
                    var("CurrentTrack", "ui4", false, &[]),
                    var("CurrentTrackDuration", "string", false, &[]),
                    var("CurrentMediaDuration", "string", false, &[]),
                    var("CurrentTrackMetaData", "string", false, &[]),
                    var("CurrentTrackURI", "string", false, &[]),
                    var("AVTransportURI", "string", false, &[]),
                    var("AVTransportURIMetaData", "string", false, &[]),
                    var("NextAVTransportURI", "string", false, &[]),
                    var("NextAVTransportURIMetaData", "string", false, &[]),
                    var("RelativeTimePosition", "string", false, &[]),
                    var("AbsoluteTimePosition", "string", false, &[]),
                    var("RelativeCounterPosition", "i4", false, &[]),
                    var("AbsoluteCounterPosition", "i4", false, &[]),
                    var("CurrentTransportActions", "string", false, &[]),
                    var("LastChange", "string", true, &[]),
                    var("A_ARG_TYPE_SeekMode", "string", false, &["REL_TIME", "ABS_TIME"]),
                    var("A_ARG_TYPE_SeekTarget", "string", false, &[]),
                    var("A_ARG_TYPE_InstanceID", "ui4", false, &[]),
                ],
            )
        }
        Service::RenderingControl => {
            let id = ("InstanceID", I, "A_ARG_TYPE_InstanceID");
            let ch = ("Channel", I, "A_ARG_TYPE_Channel");
            (
                vec![
                    action("ListPresets", &[id, ("CurrentPresetNameList", O, "PresetNameList")]),
                    action("SelectPreset", &[id, ("PresetName", I, "A_ARG_TYPE_PresetName")]),
                    action("GetMute", &[id, ch, ("CurrentMute", O, "Mute")]),
                    action("SetMute", &[id, ch, ("DesiredMute", I, "Mute")]),
                    action("GetVolume", &[id, ch, ("CurrentVolume", O, "Volume")]),
                    action("SetVolume", &[id, ch, ("DesiredVolume", I, "Volume")]),
                    action("GetVolumeDB", &[id, ch, ("CurrentVolume", O, "VolumeDB")]),
                    action("SetVolumeDB", &[id, ch, ("DesiredVolume", I, "VolumeDB")]),
                    action("GetVolumeDBRange", &[id, ch, ("MinValue", O, "VolumeDB"), ("MaxValue", O, "VolumeDB")]),
                ],
                vec![
                    var("PresetNameList", "string", false, &[]),
                    var("Mute", "boolean", false, &[]),
                    var("Volume", "ui2", false, &[]),
                    var("VolumeDB", "i2", false, &[]),
                    var("LastChange", "string", true, &[]),
                    var("A_ARG_TYPE_Channel", "string", false, &["Master"]),
                    var("A_ARG_TYPE_InstanceID", "ui4", false, &[]),
                    var("A_ARG_TYPE_PresetName", "string", false, &["FactoryDefaults"]),
                ],
            )
        }
        Service::ConnectionManager => (
            vec![
                action("GetProtocolInfo", &[("Source", O, "SourceProtocolInfo"), ("Sink", O, "SinkProtocolInfo")]),
                action("GetCurrentConnectionIDs", &[("ConnectionIDs", O, "CurrentConnectionIDs")]),
                action("GetCurrentConnectionInfo", &[("ConnectionID", I, "A_ARG_TYPE_ConnectionID"), ("RcsID", O, "A_ARG_TYPE_RcsID"), ("AVTransportID", O, "A_ARG_TYPE_AVTransportID"), ("ProtocolInfo", O, "A_ARG_TYPE_ProtocolInfo"), ("PeerConnectionManager", O, "A_ARG_TYPE_ConnectionManager"), ("PeerConnectionID", O, "A_ARG_TYPE_ConnectionID"), ("Direction", O, "A_ARG_TYPE_Direction"), ("Status", O, "A_ARG_TYPE_ConnectionStatus")]),
            ],
            vec![
                var("SourceProtocolInfo", "string", true, &[]),
                var("SinkProtocolInfo", "string", true, &[]),
                var("CurrentConnectionIDs", "string", true, &[]),
                var("A_ARG_TYPE_ConnectionStatus", "string", false, &["OK", "ContentFormatMismatch", "InsufficientBandwidth", "UnreliableChannel", "Unknown"]),
                var("A_ARG_TYPE_ConnectionManager", "string", false, &[]),
                var("A_ARG_TYPE_Direction", "string", false, &["Input", "Output"]),
                var("A_ARG_TYPE_ProtocolInfo", "string", false, &[]),
                var("A_ARG_TYPE_ConnectionID", "i4", false, &[]),
                var("A_ARG_TYPE_AVTransportID", "i4", false, &[]),
                var("A_ARG_TYPE_RcsID", "i4", false, &[]),
            ],
        ),
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<scpd xmlns=\"urn:schemas-upnp-org:service-1-0\"><specVersion><major>1</major><minor>0</minor></specVersion><actionList>{}</actionList><serviceStateTable>{}</serviceStateTable></scpd>",
        actions.concat(),
        vars.concat()
    )
}
