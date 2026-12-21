//! libasound through its C API: the PCM output and the DAC's hardware mixer.
//! Only `hw:` devices are opened, and ALSA's resampler is disabled (rules 1–3).

use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CStr, CString};
use std::ptr;

use crate::format::Format;
use crate::pack::{self, DeviceFormat};

#[repr(C)]
struct SndPcm {
    _p: [u8; 0],
}
#[repr(C)]
struct HwParams {
    _p: [u8; 0],
}
#[repr(C)]
struct SwParams {
    _p: [u8; 0],
}
#[repr(C)]
struct SndMixer {
    _p: [u8; 0],
}
#[repr(C)]
struct MixerElem {
    _p: [u8; 0],
}
#[repr(C)]
struct SelemId {
    _p: [u8; 0],
}

#[link(name = "asound")]
extern "C" {
    fn snd_strerror(err: c_int) -> *const c_char;
    fn snd_pcm_open(pcm: *mut *mut SndPcm, name: *const c_char, stream: c_int, mode: c_int) -> c_int;
    fn snd_pcm_close(pcm: *mut SndPcm) -> c_int;
    fn snd_pcm_hw_params_malloc(p: *mut *mut HwParams) -> c_int;
    fn snd_pcm_hw_params_free(p: *mut HwParams);
    fn snd_pcm_hw_params_any(pcm: *mut SndPcm, p: *mut HwParams) -> c_int;
    fn snd_pcm_hw_params_set_access(pcm: *mut SndPcm, p: *mut HwParams, access: c_int) -> c_int;
    fn snd_pcm_hw_params_set_format(pcm: *mut SndPcm, p: *mut HwParams, format: c_int) -> c_int;
    fn snd_pcm_hw_params_set_channels(pcm: *mut SndPcm, p: *mut HwParams, channels: c_uint) -> c_int;
    fn snd_pcm_hw_params_set_rate_resample(pcm: *mut SndPcm, p: *mut HwParams, val: c_uint) -> c_int;
    fn snd_pcm_hw_params_set_rate(pcm: *mut SndPcm, p: *mut HwParams, rate: c_uint, dir: c_int) -> c_int;
    fn snd_pcm_hw_params_set_buffer_time_near(pcm: *mut SndPcm, p: *mut HwParams, val: *mut c_uint, dir: *mut c_int) -> c_int;
    fn snd_pcm_hw_params_set_period_time_near(pcm: *mut SndPcm, p: *mut HwParams, val: *mut c_uint, dir: *mut c_int) -> c_int;
    fn snd_pcm_hw_params(pcm: *mut SndPcm, p: *mut HwParams) -> c_int;
    fn snd_pcm_get_params(pcm: *mut SndPcm, buffer: *mut c_ulong, period: *mut c_ulong) -> c_int;
    fn snd_pcm_sw_params_malloc(p: *mut *mut SwParams) -> c_int;
    fn snd_pcm_sw_params_free(p: *mut SwParams);
    fn snd_pcm_sw_params_current(pcm: *mut SndPcm, p: *mut SwParams) -> c_int;
    fn snd_pcm_sw_params_set_start_threshold(pcm: *mut SndPcm, p: *mut SwParams, val: c_ulong) -> c_int;
    fn snd_pcm_sw_params_set_avail_min(pcm: *mut SndPcm, p: *mut SwParams, val: c_ulong) -> c_int;
    fn snd_pcm_sw_params(pcm: *mut SndPcm, p: *mut SwParams) -> c_int;
    fn snd_pcm_prepare(pcm: *mut SndPcm) -> c_int;
    fn snd_pcm_writei(pcm: *mut SndPcm, buf: *const c_void, frames: c_ulong) -> c_long;
    fn snd_pcm_wait(pcm: *mut SndPcm, timeout: c_int) -> c_int;
    fn snd_pcm_drain(pcm: *mut SndPcm) -> c_int;
    fn snd_pcm_drop(pcm: *mut SndPcm) -> c_int;
    fn snd_pcm_pause(pcm: *mut SndPcm, enable: c_int) -> c_int;
    fn snd_pcm_resume(pcm: *mut SndPcm) -> c_int;
    fn snd_pcm_state(pcm: *mut SndPcm) -> c_int;
    fn snd_pcm_delay(pcm: *mut SndPcm, delay: *mut c_long) -> c_int;

    fn snd_mixer_open(m: *mut *mut SndMixer, mode: c_int) -> c_int;
    fn snd_mixer_close(m: *mut SndMixer) -> c_int;
    fn snd_mixer_attach(m: *mut SndMixer, name: *const c_char) -> c_int;
    fn snd_mixer_selem_register(m: *mut SndMixer, options: *mut c_void, classp: *mut c_void) -> c_int;
    fn snd_mixer_load(m: *mut SndMixer) -> c_int;
    fn snd_mixer_selem_id_malloc(id: *mut *mut SelemId) -> c_int;
    fn snd_mixer_selem_id_free(id: *mut SelemId);
    fn snd_mixer_selem_id_set_name(id: *mut SelemId, name: *const c_char);
    fn snd_mixer_selem_id_set_index(id: *mut SelemId, index: c_uint);
    fn snd_mixer_find_selem(m: *mut SndMixer, id: *const SelemId) -> *mut MixerElem;
    fn snd_mixer_first_elem(m: *mut SndMixer) -> *mut MixerElem;
    fn snd_mixer_elem_next(e: *mut MixerElem) -> *mut MixerElem;
    fn snd_mixer_selem_get_name(e: *mut MixerElem) -> *const c_char;
    fn snd_mixer_selem_get_index(e: *mut MixerElem) -> c_uint;
    fn snd_mixer_selem_get_playback_volume_range(e: *mut MixerElem, min: *mut c_long, max: *mut c_long) -> c_int;
    fn snd_mixer_selem_get_playback_volume(e: *mut MixerElem, ch: c_int, v: *mut c_long) -> c_int;
    fn snd_mixer_selem_set_playback_volume_all(e: *mut MixerElem, v: c_long) -> c_int;
    fn snd_mixer_selem_get_playback_dB_range(e: *mut MixerElem, min: *mut c_long, max: *mut c_long) -> c_int;
    fn snd_mixer_selem_get_playback_dB(e: *mut MixerElem, ch: c_int, v: *mut c_long) -> c_int;
    fn snd_mixer_selem_set_playback_dB_all(e: *mut MixerElem, v: c_long, dir: c_int) -> c_int;
    fn snd_mixer_selem_has_playback_switch(e: *mut MixerElem) -> c_int;
    fn snd_mixer_selem_get_playback_switch(e: *mut MixerElem, ch: c_int, v: *mut c_int) -> c_int;
    fn snd_mixer_selem_set_playback_switch_all(e: *mut MixerElem, v: c_int) -> c_int;
}

const STREAM_PLAYBACK: c_int = 0;
const NONBLOCK: c_int = 1;
const ACCESS_RW_INTERLEAVED: c_int = 3;
const STATE_PREPARED: c_int = 2;
const STATE_RUNNING: c_int = 3;
const STATE_DRAINING: c_int = 5;
const STATE_PAUSED: c_int = 6;
const EAGAIN: c_int = 11;
const EPIPE: c_int = 32;
const ESTRPIPE: c_int = 86;
const EINTR: c_int = 4;

fn describe(what: &str, code: c_int) -> String {
    // SAFETY: snd_strerror returns a static NUL-terminated string.
    let text = unsafe { CStr::from_ptr(snd_strerror(code)) }.to_string_lossy();
    format!("{what}: {text}")
}

fn check(what: &str, code: c_int) -> Result<c_int, String> {
    if code < 0 { Err(describe(what, code)) } else { Ok(code) }
}

pub struct PcmSettings {
    pub buffer_ms: u32,
    pub period_ms: u32,
}

pub enum Written {
    Frames(u64),
    Underrun,
}

/// The ALSA PCM, opened non-blocking so the player thread never stalls on it.
pub struct AlsaPcm {
    device: String,
    pcm: *mut SndPcm,
    source: Option<Format>,
    pub device_format: Option<DeviceFormat>,
    pub buffer_frames: u64,
    pub period_frames: u64,
    draining: bool,
}

// SAFETY: the handle is owned by one AlsaPcm and only used from the thread that owns it.
unsafe impl Send for AlsaPcm {}

impl AlsaPcm {
    /// The card of this device is registered (`/proc/asound/<id>` or `card<N>`).
    /// Unknown device names count as present.
    pub fn present(&self) -> bool {
        let Some(rest) = self.device.strip_prefix("hw:") else { return true };
        let card = rest.split(',').next().unwrap_or("");
        let card = card.strip_prefix("CARD=").unwrap_or(card);
        if card.is_empty() {
            return true;
        }
        let path = if card.bytes().all(|b| b.is_ascii_digit()) { format!("/proc/asound/card{card}") } else { format!("/proc/asound/{card}") };
        std::path::Path::new(&path).exists()
    }

    /// The USB device of this card in sysfs (the folder with `authorized` and
    /// `power/`), when the card is a USB one.
    pub fn usb_device(&self) -> Option<std::path::PathBuf> {
        let rest = self.device.strip_prefix("hw:")?;
        let card = rest.split(',').next()?;
        let card = card.strip_prefix("CARD=").unwrap_or(card);
        let index = if card.bytes().all(|b| b.is_ascii_digit()) {
            card.to_string()
        } else {
            // /proc/asound/<id> is a link to card<N>.
            let link = std::fs::read_link(format!("/proc/asound/{card}")).ok()?;
            link.to_str()?.strip_prefix("card")?.to_string()
        };
        // card<N>/device is the USB interface; its parent is the device.
        let interface = std::fs::canonicalize(format!("/sys/class/sound/card{index}/device")).ok()?;
        let usb = interface.parent()?.to_path_buf();
        usb.join("authorized").exists().then_some(usb)
    }

    pub fn new(device: &str) -> Result<Self, String> {
        if !device.starts_with("hw:") {
            return Err(format!("{device}: only direct hw: devices are allowed (bit-perfect output)"));
        }
        Ok(AlsaPcm { device: device.to_string(), pcm: ptr::null_mut(), source: None, device_format: None, buffer_frames: 0, period_frames: 0, draining: false })
    }

    pub fn is_open(&self) -> bool {
        !self.pcm.is_null()
    }

    pub fn configured_for(&self, source: &Format) -> bool {
        self.is_open() && self.source.as_ref() == Some(source)
    }

    /// Open the device for `source` in the first exact format it accepts.
    pub fn configure(&mut self, source: &Format, settings: &PcmSettings) -> Result<DeviceFormat, String> {
        self.close();
        let name = CString::new(self.device.clone()).map_err(|_| "bad device name".to_string())?;
        let mut pcm = ptr::null_mut();
        // SAFETY: valid out-pointer and NUL-terminated name.
        check(&format!("opening {}", self.device), unsafe { snd_pcm_open(&mut pcm, name.as_ptr(), STREAM_PLAYBACK, NONBLOCK) })?;
        self.pcm = pcm;
        let mut last = String::from("no candidate format");
        for candidate in pack::candidates(source) {
            match self.try_format(&candidate, settings) {
                Ok(()) => {
                    self.source = Some(*source);
                    self.device_format = Some(candidate);
                    self.draining = false;
                    return Ok(candidate);
                }
                Err(e) => last = e,
            }
        }
        self.close();
        Err(format!("{} cannot play {source} bit-perfect ({last})", self.device))
    }

    fn try_format(&mut self, f: &DeviceFormat, settings: &PcmSettings) -> Result<(), String> {
        let pcm = self.pcm;
        let mut hw = ptr::null_mut();
        // SAFETY: all calls get the live handle and a params object allocated here.
        unsafe {
            check("allocating hw params", snd_pcm_hw_params_malloc(&mut hw))?;
            let result = (|| {
                check("reading device capabilities", snd_pcm_hw_params_any(pcm, hw))?;
                check("setting interleaved access", snd_pcm_hw_params_set_access(pcm, hw, ACCESS_RW_INTERLEAVED))?;
                check("disabling ALSA resampling", snd_pcm_hw_params_set_rate_resample(pcm, hw, 0))?;
                check(pack::alsa_format::name(f.alsa), snd_pcm_hw_params_set_format(pcm, hw, f.alsa))?;
                check("setting channels", snd_pcm_hw_params_set_channels(pcm, hw, c_uint::from(f.channels)))?;
                check(&format!("setting exact rate {}", f.rate), snd_pcm_hw_params_set_rate(pcm, hw, f.rate, 0))?;
                let mut buffer_us: c_uint = settings.buffer_ms * 1000;
                let mut period_us: c_uint = settings.period_ms * 1000;
                let mut dir = 0;
                check("setting buffer time", snd_pcm_hw_params_set_buffer_time_near(pcm, hw, &mut buffer_us, &mut dir))?;
                check("setting period time", snd_pcm_hw_params_set_period_time_near(pcm, hw, &mut period_us, &mut dir))?;
                check("applying hw params", snd_pcm_hw_params(pcm, hw))
            })();
            snd_pcm_hw_params_free(hw);
            result?;
            let (mut buffer, mut period): (c_ulong, c_ulong) = (0, 0);
            check("reading buffer size", snd_pcm_get_params(pcm, &mut buffer, &mut period))?;
            self.buffer_frames = buffer as u64;
            self.period_frames = period as u64;
            let mut sw = ptr::null_mut();
            check("allocating sw params", snd_pcm_sw_params_malloc(&mut sw))?;
            let result = (|| {
                check("reading sw params", snd_pcm_sw_params_current(pcm, sw))?;
                // Start only with a full buffer, also after an underrun.
                check("setting start threshold", snd_pcm_sw_params_set_start_threshold(pcm, sw, buffer))?;
                check("setting wake threshold", snd_pcm_sw_params_set_avail_min(pcm, sw, period))?;
                check("applying sw params", snd_pcm_sw_params(pcm, sw))
            })();
            snd_pcm_sw_params_free(sw);
            result?;
            check("preparing device", snd_pcm_prepare(pcm))?;
        }
        Ok(())
    }

    /// Write whole device frames; returns how many the device took.
    pub fn write(&mut self, bytes: &[u8]) -> Result<Written, String> {
        let frame = self.device_format.ok_or("device not configured")?.frame_bytes as usize;
        let frames = bytes.len() / frame;
        if frames == 0 {
            return Ok(Written::Frames(0));
        }
        // SAFETY: the buffer holds `frames` whole frames of the configured format.
        let n = unsafe { snd_pcm_writei(self.pcm, bytes.as_ptr().cast(), frames as c_ulong) };
        if n >= 0 {
            return Ok(Written::Frames(n as u64));
        }
        let code = n as c_int;
        match -code {
            EAGAIN | EINTR => Ok(Written::Frames(0)),
            EPIPE => {
                // SAFETY: live handle.
                check("recovering from underrun", unsafe { snd_pcm_prepare(self.pcm) })?;
                Ok(Written::Underrun)
            }
            ESTRPIPE => {
                loop {
                    // SAFETY: live handle.
                    let r = unsafe { snd_pcm_resume(self.pcm) };
                    if r == -EAGAIN {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        continue;
                    }
                    if r < 0 {
                        // SAFETY: live handle.
                        check("restarting after suspend", unsafe { snd_pcm_prepare(self.pcm) })?;
                    }
                    break;
                }
                Ok(Written::Underrun)
            }
            _ => Err(describe("writing to the device", code)),
        }
    }

    /// Sleep until the device can take a period, or `ms` passes.
    pub fn wait(&mut self, ms: i32) {
        // SAFETY: live handle.
        if unsafe { snd_pcm_state(self.pcm) } == STATE_RUNNING {
            unsafe { snd_pcm_wait(self.pcm, ms) };
        } else {
            std::thread::sleep(std::time::Duration::from_millis(ms.clamp(1, 20) as u64));
        }
    }

    /// Frames written but not yet heard.
    pub fn delay(&mut self) -> u64 {
        if self.pcm.is_null() {
            return 0;
        }
        let mut d: c_long = 0;
        // SAFETY: live handle, valid out-pointer.
        if unsafe { snd_pcm_delay(self.pcm, &mut d) } < 0 { 0 } else { d.max(0) as u64 }
    }

    /// Hardware pause. Ok(false) when the device cannot pause.
    pub fn pause(&mut self, on: bool) -> Result<bool, String> {
        if self.pcm.is_null() {
            return Ok(false);
        }
        // SAFETY: live handle.
        let state = unsafe { snd_pcm_state(self.pcm) };
        if on && state == STATE_RUNNING {
            return Ok(unsafe { snd_pcm_pause(self.pcm, 1) } == 0);
        }
        if !on && state == STATE_PAUSED {
            check("resuming", unsafe { snd_pcm_pause(self.pcm, 0) })?;
        }
        Ok(true)
    }

    /// Play out what is queued. Returns true once the device has drained.
    pub fn drain_step(&mut self) -> Result<bool, String> {
        if self.pcm.is_null() {
            return Ok(true);
        }
        // SAFETY: live handle.
        unsafe {
            if !self.draining {
                let state = snd_pcm_state(self.pcm);
                if state != STATE_RUNNING && state != STATE_PREPARED {
                    return Ok(true);
                }
                self.draining = true;
                let r = snd_pcm_drain(self.pcm);
                if r == 0 {
                    self.draining = false;
                    return Ok(true);
                }
                if r != -EAGAIN {
                    self.draining = false;
                    return Err(describe("draining", r));
                }
            }
            // Non-blocking: completion is read from the state, not from drain().
            if snd_pcm_state(self.pcm) == STATE_DRAINING {
                return Ok(false);
            }
            self.draining = false;
            check("preparing after drain", snd_pcm_prepare(self.pcm))?;
        }
        Ok(true)
    }

    /// Discard everything queued and get ready for new data.
    pub fn reset(&mut self) -> Result<(), String> {
        if self.pcm.is_null() {
            return Ok(());
        }
        self.draining = false;
        // SAFETY: live handle.
        unsafe {
            snd_pcm_drop(self.pcm);
            check("preparing after reset", snd_pcm_prepare(self.pcm))?;
        }
        Ok(())
    }

    pub fn close(&mut self) {
        if !self.pcm.is_null() {
            // SAFETY: live handle, closed once.
            unsafe {
                snd_pcm_drop(self.pcm);
                snd_pcm_close(self.pcm);
            }
        }
        self.pcm = ptr::null_mut();
        self.source = None;
        self.device_format = None;
        self.draining = false;
    }

}

impl Drop for AlsaPcm {
    fn drop(&mut self) {
        self.close();
    }
}

/// The DAC's hardware volume control, opened per request so a replugged DAC works.
pub struct Mixer {
    handle: *mut SndMixer,
    elem: *mut MixerElem,
}

#[derive(Clone, Copy, Debug)]
pub struct MixerLevel {
    pub raw: i64,
    pub raw_min: i64,
    pub raw_max: i64,
    /// Hundredths of a dB, when the control has a dB scale.
    pub centidb: Option<(i64, i64, i64)>,
    pub muted: Option<bool>,
}

/// Mixer control names compared without the padding some DACs add.
fn same_control(found: &str, wanted: &str) -> bool {
    found.trim() == wanted.trim()
}

impl Mixer {
    /// `device` is the PCM name (hw:CARD=X,DEV=0); the mixer is on its card.
    pub fn open(device: &str, control: &str, index: u32) -> Result<Mixer, String> {
        let card = device.split(',').next().unwrap_or(device);
        let card = CString::new(card).map_err(|_| "bad card name")?;
        let name = CString::new(control).map_err(|_| "bad control name")?;
        let mut handle = ptr::null_mut();
        // SAFETY: standard mixer setup; every pointer is checked before use.
        unsafe {
            check("opening mixer", snd_mixer_open(&mut handle, 0))?;
            // Owns the handle from here on, so every early return closes it.
            let mut mixer = Mixer { handle, elem: ptr::null_mut() };
            check("attaching mixer", snd_mixer_attach(handle, card.as_ptr()))?;
            check("registering mixer", snd_mixer_selem_register(handle, ptr::null_mut(), ptr::null_mut()))?;
            check("loading mixer", snd_mixer_load(handle))?;
            let mut id = ptr::null_mut();
            check("allocating mixer id", snd_mixer_selem_id_malloc(&mut id))?;
            snd_mixer_selem_id_set_name(id, name.as_ptr());
            snd_mixer_selem_id_set_index(id, index);
            let mut elem = snd_mixer_find_selem(handle, id);
            snd_mixer_selem_id_free(id);
            if elem.is_null() {
                // Some DACs pad the name: the Topping D10s calls it "D10s ".
                let mut e = snd_mixer_first_elem(handle);
                while !e.is_null() {
                    let n = snd_mixer_selem_get_name(e);
                    if !n.is_null()
                        && snd_mixer_selem_get_index(e) == index
                        && same_control(&std::ffi::CStr::from_ptr(n).to_string_lossy(), control)
                    {
                        elem = e;
                        break;
                    }
                    e = snd_mixer_elem_next(e);
                }
            }
            if elem.is_null() {
                return Err(format!("mixer control '{control}',{index} not found"));
            }
            mixer.elem = elem;
            Ok(mixer)
        }
    }

    pub fn level(&self) -> Result<MixerLevel, String> {
        // SAFETY: elem belongs to the open handle.
        unsafe {
            let (mut min, mut max, mut v): (c_long, c_long, c_long) = (0, 0, 0);
            check("reading volume range", snd_mixer_selem_get_playback_volume_range(self.elem, &mut min, &mut max))?;
            check("reading volume", snd_mixer_selem_get_playback_volume(self.elem, 0, &mut v))?;
            let (mut dmin, mut dmax, mut dv): (c_long, c_long, c_long) = (0, 0, 0);
            let centidb = (snd_mixer_selem_get_playback_dB_range(self.elem, &mut dmin, &mut dmax) == 0
                && snd_mixer_selem_get_playback_dB(self.elem, 0, &mut dv) == 0)
                .then_some((dv as i64, dmin as i64, dmax as i64));
            let muted = if snd_mixer_selem_has_playback_switch(self.elem) != 0 {
                let mut on: c_int = 1;
                check("reading mute", snd_mixer_selem_get_playback_switch(self.elem, 0, &mut on))?;
                Some(on == 0)
            } else {
                None
            };
            Ok(MixerLevel { raw: v as i64, raw_min: min as i64, raw_max: max as i64, centidb, muted })
        }
    }

    pub fn set_raw(&self, raw: i64) -> Result<(), String> {
        // SAFETY: elem belongs to the open handle.
        check("setting volume", unsafe { snd_mixer_selem_set_playback_volume_all(self.elem, raw as c_long) }).map(|_| ())
    }

    /// Set the level in hundredths of a dB, rounding towards the quieter step.
    pub fn set_centidb(&self, centidb: i64) -> Result<(), String> {
        // SAFETY: elem belongs to the open handle.
        check("setting volume in dB", unsafe { snd_mixer_selem_set_playback_dB_all(self.elem, centidb as c_long, -1) }).map(|_| ())
    }

    pub fn set_muted(&self, muted: bool) -> Result<bool, String> {
        // SAFETY: elem belongs to the open handle.
        unsafe {
            if snd_mixer_selem_has_playback_switch(self.elem) == 0 {
                return Ok(false);
            }
            check("setting mute", snd_mixer_selem_set_playback_switch_all(self.elem, c_int::from(!muted)))?;
        }
        Ok(true)
    }
}

impl Drop for Mixer {
    fn drop(&mut self) {
        // SAFETY: handle opened in `open`, closed once.
        unsafe {
            snd_mixer_close(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn padded_control_names_match() {
        assert!(super::same_control("D10s ", "D10s"));
        assert!(super::same_control("E30 II Lite", "E30 II Lite"));
        assert!(!super::same_control("D10s", "D10"));
    }
}
