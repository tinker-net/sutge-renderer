//! WAV (RIFF) and DSDIFF headers: exactly what Audirvāna sends (A-FMT-1, A-FMT-2).
//! The parsers work on a growing prefix of the stream: `Ok(None)` means
//! "need more bytes", so a header split across reads is handled.

use std::fmt;

/// Lengths at or above this are placeholders, not sizes: Audirvāna's gapless and
/// live streams announce about INT64_MAX (A-HTTP-3).
pub const UNKNOWN_LENGTH: u64 = 1 << 40;
/// Give up looking for the audio data after this many header bytes.
const MAX_HEADER: usize = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    /// Little-endian signed integer PCM: `bits` valid bits in `container` bytes.
    Pcm { bits: u16, container: u16 },
    /// Byte-interleaved, MSB-first DSD (DSDIFF), 8 one-bit samples per byte.
    Dsd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub encoding: Encoding,
    /// PCM sample rate, or DSD bit rate per channel (2822400 for DSD64).
    pub rate: u32,
    pub channels: u16,
}

impl Format {
    /// Bytes for one frame of the source stream. For DSD a "frame" is one byte
    /// per channel, that is 8 samples.
    pub fn frame_bytes(&self) -> u64 {
        match self.encoding {
            Encoding::Pcm { container, .. } => u64::from(container) * u64::from(self.channels),
            Encoding::Dsd => u64::from(self.channels),
        }
    }
    /// Frames per second, in the unit of `frame_bytes`.
    pub fn frame_rate(&self) -> u64 {
        match self.encoding {
            Encoding::Pcm { .. } => u64::from(self.rate),
            Encoding::Dsd => u64::from(self.rate) / 8,
        }
    }
    pub fn byte_rate(&self) -> u64 {
        self.frame_bytes() * self.frame_rate()
    }
    pub fn is_dsd(&self) -> bool {
        matches!(self.encoding, Encoding::Dsd)
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.encoding {
            Encoding::Pcm { bits, .. } => write!(f, "PCM {} Hz {}-bit {} ch", self.rate, bits, self.channels),
            Encoding::Dsd => write!(f, "DSD{} ({} Hz) {} ch", self.rate / 44100, self.rate, self.channels),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub format: Format,
    /// Offset of the first audio byte in the resource.
    pub data_offset: u64,
    /// Audio bytes, when the stream states a real length.
    pub data_len: Option<u64>,
}

impl Header {
    pub fn duration_ms(&self) -> Option<u64> {
        let frames = self.data_len? / self.format.frame_bytes();
        Some(frames * 1000 / self.format.frame_rate())
    }
    /// Byte offset in the resource where playback at `ms` starts, aligned to
    /// `align_frames` frames so the device word layout is kept (A-HTTP-5).
    pub fn offset_for(&self, ms: u64, align_frames: u64) -> u64 {
        let mut frame = (u128::from(ms) * u128::from(self.format.frame_rate()) / 1000) as u64;
        frame -= frame % align_frames.max(1);
        if let Some(len) = self.data_len {
            let last = len / self.format.frame_bytes();
            frame = frame.min(last - last % align_frames.max(1));
        }
        self.data_offset + frame * self.format.frame_bytes()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct FormatError(pub String);

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn err<T>(message: impl Into<String>) -> Result<T, FormatError> {
    Err(FormatError(message.into()))
}

fn le16(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}
fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}
fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}
fn be64(b: &[u8]) -> u64 {
    u64::from_be_bytes(b[..8].try_into().unwrap())
}

/// Parse whichever header the prefix starts with.
pub fn parse(prefix: &[u8]) -> Result<Option<Header>, FormatError> {
    if prefix.len() < 4 {
        return Ok(None);
    }
    match &prefix[..4] {
        b"RIFF" => parse_wav(prefix),
        b"FRM8" => parse_dff(prefix),
        other => err(format!("not WAV or DFF (starts with {:02x?})", other)),
    }
}

const PCM_SUBFORMAT: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
];

pub fn parse_wav(p: &[u8]) -> Result<Option<Header>, FormatError> {
    if p.len() < 12 {
        return Ok(None);
    }
    if &p[8..12] != b"WAVE" {
        return err("RIFF stream is not WAVE");
    }
    let mut pos = 12usize;
    let mut format = None;
    loop {
        if pos > MAX_HEADER {
            return err("no WAV data chunk in the first MiB");
        }
        if p.len() < pos + 8 {
            return Ok(None);
        }
        let id = &p[pos..pos + 4];
        let size = le32(&p[pos + 4..pos + 8]) as u64;
        let body = pos + 8;
        if id == b"data" {
            let Some(format) = format else { return err("WAV data chunk before fmt") };
            // A size of 0 or 0xFFFFFFFF marks a stream of unknown length.
            let data_len = (size != 0 && size != 0xFFFF_FFFF).then_some(size);
            return Ok(Some(Header { format, data_offset: body as u64, data_len }));
        }
        if id == b"fmt " {
            if p.len() < body + 16 {
                return Ok(None);
            }
            let f = &p[body..];
            let mut tag = le16(&f[0..2]);
            let channels = le16(&f[2..4]);
            let rate = le32(&f[4..8]);
            let block_align = le16(&f[12..14]);
            let container_bits = le16(&f[14..16]);
            let mut valid_bits = container_bits;
            if tag == 0xFFFE {
                if size < 40 {
                    return err("short WAVE_FORMAT_EXTENSIBLE header");
                }
                if p.len() < body + 40 {
                    return Ok(None);
                }
                if f[24..40] != PCM_SUBFORMAT {
                    return err("WAV subformat is not integer PCM");
                }
                let valid = le16(&f[18..20]);
                if valid != 0 {
                    valid_bits = valid;
                }
                tag = 1;
            }
            format = Some(finish_fmt(tag, channels, rate, block_align, valid_bits, container_bits)?);
        }
        pos = body + size as usize + (size as usize & 1);
    }
}

fn finish_fmt(tag: u16, channels: u16, rate: u32, block_align: u16, bits: u16, container_bits: u16) -> Result<Format, FormatError> {
    if tag != 1 {
        return err(format!("WAV format tag {tag} is not integer PCM"));
    }
    if channels == 0 || rate == 0 {
        return err("WAV with no channels or rate");
    }
    let container = container_bits.div_ceil(8);
    if !matches!(container, 2..=4) || !(1..=container * 8).contains(&bits) {
        return err(format!("unsupported WAV sample size {bits}/{container_bits} bits"));
    }
    if u32::from(block_align) != u32::from(container) * u32::from(channels) {
        return err("WAV block alignment does not match channels and sample size");
    }
    Ok(Format { encoding: Encoding::Pcm { bits, container }, rate, channels })
}

pub fn parse_dff(p: &[u8]) -> Result<Option<Header>, FormatError> {
    if p.len() < 16 {
        return Ok(None);
    }
    if &p[12..16] != b"DSD " {
        return err("FRM8 stream is not DSD");
    }
    let mut pos = 16usize;
    let (mut rate, mut channels, mut compression) = (None, None, None);
    loop {
        if pos > MAX_HEADER {
            return err("no DSD data chunk in the first MiB");
        }
        if p.len() < pos + 12 {
            return Ok(None);
        }
        let id = &p[pos..pos + 4];
        let size = be64(&p[pos + 4..pos + 12]);
        let body = pos + 12;
        match id {
            b"DSD " => {
                if compression.as_deref() != Some(&b"DSD "[..]) {
                    return err("DFF is compressed (DST) or has no CMPR");
                }
                let (Some(rate), Some(channels)) = (rate, channels) else {
                    return err("DFF without sample rate or channels");
                };
                let data_len = (size < UNKNOWN_LENGTH).then_some(size);
                let format = Format { encoding: Encoding::Dsd, rate, channels };
                return Ok(Some(Header { format, data_offset: body as u64, data_len }));
            }
            b"DST " => return err("DST-compressed DFF is not supported"),
            b"PROP" => {
                if size >= MAX_HEADER as u64 {
                    return err("DFF property chunk too large");
                }
                let end = body + size as usize;
                if p.len() < end {
                    return Ok(None);
                }
                if &p[body..body + 4] != b"SND " {
                    return err("DFF property chunk is not SND");
                }
                let mut q = body + 4;
                while q + 12 <= end {
                    let sid = &p[q..q + 4];
                    let ssize = be64(&p[q + 4..q + 12]) as usize;
                    let v = q + 12;
                    if v + ssize > end {
                        return err("DFF property overruns its chunk");
                    }
                    match sid {
                        b"FS  " if ssize >= 4 => rate = Some(be32(&p[v..v + 4])),
                        b"CHNL" if ssize >= 2 => channels = Some(u16::from_be_bytes([p[v], p[v + 1]])),
                        b"CMPR" if ssize >= 4 => compression = Some(p[v..v + 4].to_vec()),
                        _ => {}
                    }
                    q = v + ssize + (ssize & 1);
                }
                pos = end + (size as usize & 1);
            }
            _ => {
                if size >= UNKNOWN_LENGTH {
                    return err("DFF chunk with no length before the audio data");
                }
                pos = body + size as usize + (size as usize & 1);
            }
        }
        if let (Some(r), Some(c)) = (rate, channels) {
            if r == 0 || c == 0 || r % 8 != 0 {
                return err("DFF with invalid rate or channels");
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn wav_header(rate: u32, bits: u16, channels: u16, data_len: u32) -> Vec<u8> {
        let container = bits.div_ceil(8);
        let block = container * channels;
        let mut h = b"RIFF".to_vec();
        h.extend(data_len.saturating_add(36).to_le_bytes());
        h.extend(b"WAVEfmt ");
        h.extend(16u32.to_le_bytes());
        h.extend(1u16.to_le_bytes());
        h.extend(channels.to_le_bytes());
        h.extend(rate.to_le_bytes());
        h.extend((rate * u32::from(block)).to_le_bytes());
        h.extend(block.to_le_bytes());
        h.extend((container * 8).to_le_bytes());
        h.extend(b"data");
        h.extend(data_len.to_le_bytes());
        h
    }

    /// The header Audirvāna sends, byte for byte, for a gapless DSD64 stream.
    pub fn audirvana_gapless_dff_header() -> Vec<u8> {
        // Field by field, as captured from Audirvāna 3.5.0 on 2026-12-18.
        let mut h = b"FRM8".to_vec();
        h.extend(0x7fff_ffff_ffff_c06eu64.to_be_bytes());
        h.extend(b"DSD FVER");
        h.extend(4u64.to_be_bytes());
        h.extend([1, 5, 0, 0]);
        h.extend(b"PROP");
        h.extend(74u64.to_be_bytes());
        h.extend(b"SND FS  ");
        h.extend(4u64.to_be_bytes());
        h.extend(2_822_400u32.to_be_bytes());
        h.extend(b"CHNL");
        h.extend(10u64.to_be_bytes());
        h.extend(2u16.to_be_bytes());
        h.extend(b"SLFTSRGT");
        h.extend(b"CMPR");
        h.extend(20u64.to_be_bytes());
        h.extend(b"DSD \x0enot compressed\x00");
        h.extend(b"DSD ");
        h.extend(0x7fff_ffff_ffff_bff8u64.to_be_bytes());
        h
    }

    #[test]
    fn wav_352k8_32bit() {
        let h = parse(&wav_header(352_800, 32, 2, 2_822_400)).unwrap().unwrap();
        assert_eq!(h.format, Format { encoding: Encoding::Pcm { bits: 32, container: 4 }, rate: 352_800, channels: 2 });
        assert_eq!(h.data_offset, 44);
        assert_eq!(h.duration_ms(), Some(1000));
    }

    #[test]
    fn wav_header_split_across_reads() {
        let full = wav_header(44_100, 16, 2, 1000);
        for cut in 0..full.len() {
            assert_eq!(parse(&full[..cut]).unwrap(), None, "cut at {cut}");
        }
        assert!(parse(&full).unwrap().is_some());
    }

    #[test]
    fn wav_unknown_length() {
        let h = parse(&wav_header(96_000, 24, 2, 0xFFFF_FFFF)).unwrap().unwrap();
        assert_eq!(h.data_len, None);
        assert_eq!(h.format.encoding, Encoding::Pcm { bits: 24, container: 3 });
    }

    #[test]
    fn wav_rejects_float() {
        let mut h = wav_header(48_000, 32, 2, 100);
        h[20] = 3;
        assert!(parse(&h).is_err());
    }

    #[test]
    fn dff_audirvana_gapless() {
        let raw = audirvana_gapless_dff_header();
        assert_eq!(raw.len(), 130, "Audirvāna's DSD data starts at offset 0x82");
        let h = parse(&raw).unwrap().unwrap();
        assert_eq!(h.format, Format { encoding: Encoding::Dsd, rate: 2_822_400, channels: 2 });
        assert_eq!(h.data_offset, 130);
        assert_eq!(h.data_len, None, "INT64_MAX-sized chunk is not a length (A-HTTP-3)");
        assert_eq!(h.format.byte_rate(), 705_600);
    }

    #[test]
    fn dff_split_across_reads() {
        let full = audirvana_gapless_dff_header();
        for cut in 0..full.len() {
            assert_eq!(parse(&full[..cut]).unwrap(), None, "cut at {cut}");
        }
    }

    #[test]
    fn dff_rejects_dst() {
        let mut raw = audirvana_gapless_dff_header();
        let at = raw.windows(4).position(|w| w == b"CMPR").unwrap() + 12;
        raw[at..at + 4].copy_from_slice(b"DST ");
        assert!(parse(&raw).is_err());
    }

    #[test]
    fn seek_offsets_are_aligned() {
        let pcm = parse(&wav_header(352_800, 32, 2, 352_800 * 8 * 60)).unwrap().unwrap();
        assert_eq!(pcm.offset_for(1000, 1), 44 + 352_800 * 8);
        let dsd = parse(&audirvana_gapless_dff_header()).unwrap().unwrap();
        // 64 s of DSD64: 352800 bytes per channel per second, aligned to 4-byte words.
        assert_eq!(dsd.offset_for(64_000, 4), 130 + 64 * 352_800 * 2);
        assert_eq!((dsd.offset_for(1_234, 4) - 130) % 8, 0);
    }
}
