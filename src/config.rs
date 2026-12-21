//! Settings: a plain `key=value` file. Unknown keys are errors, so typos show.

use std::net::Ipv4Addr;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct Config {
    pub name: String,
    pub device: String,
    pub mixer: Option<String>,
    pub mixer_index: u32,
    pub dsd: bool,
    pub dsd_volume: bool,
    pub port: u16,
    pub address: Option<Ipv4Addr>,
    pub uuid: Option<String>,
    pub buffer_ms: u32,
    pub period_ms: u32,
    pub prebuffer_ms: u64,
    pub http_stall_seconds: u64,
    pub http_retries: u32,
    pub wake_reset_seconds: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            name: "Sutge Renderer".into(),
            device: String::new(),
            mixer: None,
            mixer_index: 0,
            dsd: true,
            dsd_volume: false,
            port: 49200,
            address: None,
            uuid: None,
            buffer_ms: 220,
            period_ms: 20,
            prebuffer_ms: 1000,
            http_stall_seconds: 10,
            http_retries: 5,
            wake_reset_seconds: 0,
        }
    }
}

fn number<T: std::str::FromStr>(key: &str, value: &str) -> Result<T, String> {
    value.parse().map_err(|_| format!("{key}: not a valid number: {value}"))
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        let mut c = Config::default();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| format!("line {}: expected key=value", n + 1))?;
            let (key, value) = (key.trim(), value.trim());
            match key {
                "name" => c.name = value.to_string(),
                "device" => c.device = value.to_string(),
                "mixer" => c.mixer = (!value.is_empty()).then(|| value.to_string()),
                "mixer_index" => c.mixer_index = number(key, value)?,
                "dsd" => {
                    c.dsd = match value {
                        "native" | "on" | "true" | "yes" => true,
                        "off" | "false" | "no" => false,
                        _ => return Err(format!("dsd: use native or off, not {value}")),
                    }
                }
                "dsd_volume" => {
                    c.dsd_volume = match value {
                        "on" | "true" | "yes" => true,
                        "off" | "false" | "no" => false,
                        _ => return Err(format!("dsd_volume: use on or off, not {value}")),
                    }
                }
                "port" => c.port = number(key, value)?,
                "address" => c.address = Some(number(key, value)?),
                "uuid" => c.uuid = (!value.is_empty()).then(|| value.to_string()),
                "buffer_ms" => c.buffer_ms = number(key, value)?,
                "period_ms" => c.period_ms = number(key, value)?,
                "prebuffer_ms" => c.prebuffer_ms = number(key, value)?,
                "http_stall_seconds" => c.http_stall_seconds = number(key, value)?,
                "http_retries" => c.http_retries = number(key, value)?,
                "wake_reset_seconds" => c.wake_reset_seconds = number(key, value)?,
                _ => return Err(format!("line {}: unknown setting '{key}'", n + 1)),
            }
        }
        c.validate()?;
        Ok(c)
    }

    pub fn load(path: &Path) -> Result<Config, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Config::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn validate(&self) -> Result<(), String> {
        if !self.device.starts_with("hw:") {
            return Err("device must be a direct ALSA hw: device (bit-perfect output)".into());
        }
        if self.name.is_empty() {
            return Err("name must not be empty".into());
        }
        if !(5..=200).contains(&self.period_ms) || !(20..=2000).contains(&self.buffer_ms) || self.buffer_ms < 2 * self.period_ms {
            return Err("buffer_ms must be 20–2000 and at least twice period_ms (5–200)".into());
        }
        if self.prebuffer_ms > 2000 {
            return Err("prebuffer_ms must be at most 2000".into());
        }
        if self.http_stall_seconds == 0 {
            return Err("http_stall_seconds must be at least 1".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_pi_settings() {
        let c = Config::parse("name=Sutge Renderer\ndevice=hw:CARD=Lite,DEV=0\nmixer=E30 II Lite\ndsd=native\n").unwrap();
        assert_eq!(c.device, "hw:CARD=Lite,DEV=0");
        assert_eq!(c.mixer.as_deref(), Some("E30 II Lite"));
        assert!(c.dsd);
    }

    #[test]
    fn rejects_non_hw_devices_and_typos() {
        assert!(Config::parse("device=plughw:0,0").is_err());
        assert!(Config::parse("device=default").is_err());
        assert!(Config::parse("device=hw:0\nvolume=50").is_err());
    }
}
