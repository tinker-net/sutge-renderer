//! Lay source samples out in the device's ALSA format without changing any of
//! them (rules 1 and 2). PCM may move into a wider container (zero padding below
//! the sample, so every value is identical); DSD bytes are only regrouped into
//! the device's word size and byte order.

use crate::format::{Encoding, Format};

pub mod alsa_format {
    pub const S16_LE: i32 = 2;
    pub const S24_LE: i32 = 6;
    pub const S32_LE: i32 = 10;
    pub const S24_3LE: i32 = 32;
    pub const DSD_U8: i32 = 48;
    pub const DSD_U16_LE: i32 = 49;
    pub const DSD_U32_LE: i32 = 50;
    pub const DSD_U16_BE: i32 = 51;
    pub const DSD_U32_BE: i32 = 52;

    pub fn name(format: i32) -> &'static str {
        match format {
            S16_LE => "S16_LE",
            S24_LE => "S24_LE",
            S32_LE => "S32_LE",
            S24_3LE => "S24_3LE",
            DSD_U8 => "DSD_U8",
            DSD_U16_LE => "DSD_U16_LE",
            DSD_U32_LE => "DSD_U32_LE",
            DSD_U16_BE => "DSD_U16_BE",
            DSD_U32_BE => "DSD_U32_BE",
            _ => "?",
        }
    }
}
use alsa_format::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Copy source containers unchanged.
    Same,
    /// Move `from`-byte samples into the top of `to`-byte containers.
    Widen { from: u8, to: u8 },
    /// 24-bit samples into the low three bytes of a 32-bit container (S24_LE).
    SignExtend24,
    /// Group `width` DSD bytes per channel into one word, MSB first when `big`.
    DsdWords { width: u8, big: bool },
}

/// One way the device can take a source format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceFormat {
    pub alsa: i32,
    /// Device frames per second.
    pub rate: u32,
    pub channels: u16,
    pub layout: Layout,
    /// Source frames per device frame (DSD word width; 1 for PCM).
    pub group: u64,
    /// Bytes of one device frame.
    pub frame_bytes: u64,
}

/// Every exact device format for `source`, most direct first.
pub fn candidates(source: &Format) -> Vec<DeviceFormat> {
    let ch = source.channels;
    let make = |alsa, rate, layout, group: u64, sample_bytes: u64| DeviceFormat {
        alsa,
        rate,
        channels: ch,
        layout,
        group,
        frame_bytes: sample_bytes * u64::from(ch),
    };
    match source.encoding {
        Encoding::Pcm { container, .. } => {
            let r = source.rate;
            match container {
                2 => vec![make(S16_LE, r, Layout::Same, 1, 2), make(S32_LE, r, Layout::Widen { from: 2, to: 4 }, 1, 4)],
                3 => vec![
                    make(S24_3LE, r, Layout::Same, 1, 3),
                    make(S32_LE, r, Layout::Widen { from: 3, to: 4 }, 1, 4),
                    make(S24_LE, r, Layout::SignExtend24, 1, 4),
                ],
                _ => vec![make(S32_LE, r, Layout::Same, 1, 4)],
            }
        }
        Encoding::Dsd => {
            let bytes_per_s = source.rate / 8;
            vec![
                make(DSD_U32_BE, bytes_per_s / 4, Layout::DsdWords { width: 4, big: true }, 4, 4),
                make(DSD_U32_LE, bytes_per_s / 4, Layout::DsdWords { width: 4, big: false }, 4, 4),
                make(DSD_U16_BE, bytes_per_s / 2, Layout::DsdWords { width: 2, big: true }, 2, 2),
                make(DSD_U16_LE, bytes_per_s / 2, Layout::DsdWords { width: 2, big: false }, 2, 2),
                make(DSD_U8, bytes_per_s, Layout::Same, 1, 1),
            ]
        }
    }
}

/// Append `input` (whole groups of source frames) to `out` in device layout.
pub fn pack(input: &[u8], source: &Format, device: &DeviceFormat, out: &mut Vec<u8>) {
    let ch = usize::from(source.channels);
    match device.layout {
        Layout::Same => out.extend_from_slice(input),
        Layout::Widen { from, to } => {
            let (from, to) = (usize::from(from), usize::from(to));
            out.reserve(input.len() / from * to);
            for sample in input.chunks_exact(from) {
                out.extend(std::iter::repeat_n(0u8, to - from));
                out.extend_from_slice(sample);
            }
        }
        Layout::SignExtend24 => {
            out.reserve(input.len() / 3 * 4);
            for s in input.chunks_exact(3) {
                out.extend_from_slice(s);
                out.push(if s[2] & 0x80 != 0 { 0xff } else { 0 });
            }
        }
        Layout::DsdWords { width, big } => {
            let w = usize::from(width);
            out.reserve(input.len());
            for group in input.chunks_exact(w * ch) {
                for c in 0..ch {
                    for i in 0..w {
                        let k = if big { i } else { w - 1 - i };
                        out.push(group[k * ch + c]);
                    }
                }
            }
        }
    }
}

/// Refuses DSD that is not audio (A-FMT-4). Valid DSD never holds a channel at
/// 0x00 for long (digital silence is 0x69/0x96); Audirvāna's broken radio
/// conversion sends long runs of 0x00. Only reads the bytes.
pub struct DsdGuard {
    channels: usize,
    runs: Vec<u64>,
    limit: u64,
    position: usize,
}

impl DsdGuard {
    /// `limit_bytes`: run of 0x00 bytes on one channel that marks invalid data.
    pub fn new(channels: u16, limit_bytes: u64) -> Self {
        let channels = usize::from(channels.max(1));
        DsdGuard { channels, runs: vec![0; channels], limit: limit_bytes.max(1), position: 0 }
    }

    pub fn check(&mut self, bytes: &[u8]) -> Result<(), usize> {
        for &b in bytes {
            let c = self.position;
            self.position = (self.position + 1) % self.channels;
            if b == 0 {
                self.runs[c] += 1;
                if self.runs[c] >= self.limit {
                    return Err(c);
                }
            } else {
                self.runs[c] = 0;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm(container: u16) -> Format {
        Format { encoding: Encoding::Pcm { bits: container * 8, container }, rate: 44_100, channels: 2 }
    }
    const DSD64: Format = Format { encoding: Encoding::Dsd, rate: 2_822_400, channels: 2 };

    #[test]
    fn dsd512_rate_on_the_e30() {
        let dsd512 = Format { rate: 22_579_200, ..DSD64 };
        let u32be = candidates(&dsd512)[0];
        assert_eq!((u32be.alsa, u32be.rate), (DSD_U32_BE, 705_600));
    }

    #[test]
    fn widen_16_to_32_keeps_values() {
        let device = candidates(&pcm(2))[1];
        let mut out = Vec::new();
        pack(&[0x34, 0x12, 0xcd, 0xab], &pcm(2), &device, &mut out);
        assert_eq!(out, [0, 0, 0x34, 0x12, 0, 0, 0xcd, 0xab]);
        let back: Vec<i32> = out.chunks(4).map(|c| i32::from_le_bytes(c.try_into().unwrap()) >> 16).collect();
        assert_eq!(back, [0x1234, 0xabcdu16 as i16 as i32]);
    }

    #[test]
    fn widen_24_to_32_and_sign_extend() {
        let src = [0x01, 0x02, 0x83];
        let mut a = Vec::new();
        pack(&src, &pcm(3), &candidates(&pcm(3))[1], &mut a);
        assert_eq!(a, [0, 0x01, 0x02, 0x83]);
        let mut b = Vec::new();
        pack(&src, &pcm(3), &candidates(&pcm(3))[2], &mut b);
        assert_eq!(b, [0x01, 0x02, 0x83, 0xff]);
    }

    #[test]
    fn dsd_u32_be_groups_four_bytes_per_channel() {
        // Interleaved L0 R0 L1 R1 L2 R2 L3 R3.
        let src = [0xa0, 0xb0, 0xa1, 0xb1, 0xa2, 0xb2, 0xa3, 0xb3];
        let mut be = Vec::new();
        pack(&src, &DSD64, &candidates(&DSD64)[0], &mut be);
        assert_eq!(be, [0xa0, 0xa1, 0xa2, 0xa3, 0xb0, 0xb1, 0xb2, 0xb3]);
        let mut le = Vec::new();
        pack(&src, &DSD64, &candidates(&DSD64)[1], &mut le);
        assert_eq!(le, [0xa3, 0xa2, 0xa1, 0xa0, 0xb3, 0xb2, 0xb1, 0xb0]);
    }

    #[test]
    fn guard_accepts_silence_and_music() {
        let mut g = DsdGuard::new(2, 1000);
        assert!(g.check(&[0x69; 100_000]).is_ok());
        let music: Vec<u8> = (0..100_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        assert!(g.check(&music).is_ok());
    }

    #[test]
    fn guard_rejects_audirvana_radio_pattern() {
        // 00 00 00 69 ...: the left channel is always 0x00 (captured 2026-12-18).
        let radio: Vec<u8> = (0..8000).map(|i| if i % 4 == 3 { 0x69 } else { 0 }).collect();
        assert_eq!(DsdGuard::new(2, 1000).check(&radio), Err(0));
    }
}
