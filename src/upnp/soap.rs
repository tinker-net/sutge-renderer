//! SOAP for UPnP control: read an action and its arguments, write responses and faults.

use crate::http::{xml_escape, xml_unescape};

#[derive(Debug, PartialEq, Eq)]
pub struct Action {
    pub name: String,
    pub args: Vec<(String, String)>,
}

impl Action {
    pub fn arg(&self, name: &str) -> Option<&str> {
        self.args.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Parse a SOAP request body. Values are unescaped once, so DIDL-Lite metadata
/// sent as escaped text comes out as XML.
pub fn parse(body: &str) -> Result<Action, String> {
    let lower_body = find_body(body).ok_or("SOAP request without Body")?;
    let rest = &body[lower_body..];
    // First element inside Body is the action.
    let start = rest.find('<').ok_or("empty SOAP Body")?;
    let tag_end = rest[start..].find('>').ok_or("unterminated action tag")? + start;
    let tag = &rest[start + 1..tag_end];
    let self_closing = tag.ends_with('/');
    let qname = tag.trim_end_matches('/').split_whitespace().next().ok_or("empty action tag")?.to_string();
    let name = local(&qname).to_string();
    if self_closing {
        return Ok(Action { name, args: Vec::new() });
    }
    let close = format!("</{qname}");
    let inner_end = rest[tag_end..].find(&close).ok_or("action element not closed")? + tag_end;
    let mut inner = &rest[tag_end + 1..inner_end];
    let mut args = Vec::new();
    while let Some(open) = inner.find('<') {
        let after = &inner[open + 1..];
        let gt = after.find('>').ok_or("unterminated argument tag")?;
        let tag = &after[..gt];
        if tag.starts_with('/') || tag.starts_with('!') || tag.starts_with('?') {
            inner = &after[gt + 1..];
            continue;
        }
        let arg_q = tag.trim_end_matches('/').split_whitespace().next().unwrap_or("").to_string();
        if tag.ends_with('/') {
            args.push((local(&arg_q).to_string(), String::new()));
            inner = &after[gt + 1..];
            continue;
        }
        let content_start = gt + 1;
        let end_tag = format!("</{arg_q}");
        let content_len = after[content_start..].find(&end_tag).ok_or_else(|| format!("argument {arg_q} not closed"))?;
        let raw = &after[content_start..content_start + content_len];
        let value = match raw.trim().strip_prefix("<![CDATA[").and_then(|r| r.strip_suffix("]]>")) {
            Some(cdata) => cdata.to_string(),
            None => xml_unescape(raw),
        };
        args.push((local(&arg_q).to_string(), value));
        let next = content_start + content_len + end_tag.len();
        let close_gt = after[next..].find('>').map_or(after.len(), |i| next + i + 1);
        inner = &after[close_gt..];
    }
    Ok(Action { name, args })
}

fn find_body(xml: &str) -> Option<usize> {
    let mut search = 0;
    while let Some(i) = xml[search..].find('<') {
        let at = search + i;
        let end = xml[at..].find('>')? + at;
        let tag = &xml[at + 1..end];
        let name = tag.split_whitespace().next().unwrap_or("");
        if !name.starts_with('/') && local(name) == "Body" {
            return Some(end + 1);
        }
        search = end + 1;
    }
    None
}

pub fn response(service: &str, action: &str, values: &[(&str, String)]) -> String {
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action}Response xmlns:u=\"{service}\">"
    );
    for (k, v) in values {
        out.push_str(&format!("<{k}>{}</{k}>", xml_escape(v)));
    }
    out.push_str(&format!("</u:{action}Response></s:Body></s:Envelope>"));
    out
}

pub fn fault(code: u16, description: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><s:Fault><faultcode>s:Client</faultcode><faultstring>UPnPError</faultstring><detail><UPnPError xmlns=\"urn:schemas-upnp-org:control-1-0\"><errorCode>{code}</errorCode><errorDescription>{}</errorDescription></UPnPError></detail></s:Fault></s:Body></s:Envelope>",
        xml_escape(description)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SetAVTransportURI as Audirvāna sends it (shortened DIDL).
    const AUDIRVANA_SET_URI: &str = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/">
<s:Body>
<u:SetAVTransportURI xmlns:u="urn:schemas-upnp-org:service:AVTransport:1">
<InstanceID>0</InstanceID>
<CurrentURI>http://192.168.0.232:21871/audirvana/z11/gaplessAudio_r_0.dff</CurrentURI>
<CurrentURIMetaData>&lt;DIDL-Lite xmlns:dc=&quot;http://purl.org/dc/elements/1.1/&quot;&gt;&lt;item id=&quot;0&quot;&gt;&lt;dc:title&gt;Audirvana gapless playback&lt;/dc:title&gt;&lt;res duration=&quot;129963:36:39.000&quot;&gt;x&lt;/res&gt;&lt;/item&gt;&lt;/DIDL-Lite&gt;</CurrentURIMetaData>
</u:SetAVTransportURI>
</s:Body>
</s:Envelope>"#;

    #[test]
    fn parses_audirvana_set_uri() {
        let a = parse(AUDIRVANA_SET_URI).unwrap();
        assert_eq!(a.name, "SetAVTransportURI");
        assert_eq!(a.arg("InstanceID"), Some("0"));
        assert_eq!(a.arg("CurrentURI"), Some("http://192.168.0.232:21871/audirvana/z11/gaplessAudio_r_0.dff"));
        assert!(a.arg("CurrentURIMetaData").unwrap().starts_with("<DIDL-Lite xmlns:dc=\"http://purl.org/dc/elements/1.1/\">"));
    }

    #[test]
    fn parses_empty_and_self_closing_args() {
        let body = r#"<s:Envelope xmlns:s="x"><s:Body><u:SetNextAVTransportURI xmlns:u="y"><InstanceID>0</InstanceID><NextURI></NextURI><NextURIMetaData/></u:SetNextAVTransportURI></s:Body></s:Envelope>"#;
        let a = parse(body).unwrap();
        assert_eq!(a.arg("NextURI"), Some(""));
        assert_eq!(a.arg("NextURIMetaData"), Some(""));
    }

    #[test]
    fn response_escapes_values() {
        let r = response("urn:x", "GetMediaInfo", &[("CurrentURIMetaData", "<DIDL-Lite/>".into())]);
        assert!(r.contains("<CurrentURIMetaData>&lt;DIDL-Lite/&gt;</CurrentURIMetaData>"));
    }
}
