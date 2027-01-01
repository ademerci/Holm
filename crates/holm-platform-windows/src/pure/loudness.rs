//! Loudness (WIN-018, C.7, `media.md` E2): the sample formats loopback accepts, the RMS of each 10 ms block over all
//! channels, and the pace of the retries.

use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fmt {
    F32,
    I16,
}

const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// 32-bit float and 16-bit integer only; `sub` is the first field of an extensible format's sub-format GUID.
pub fn format(tag: u16, bits: u16, sub: Option<u32>) -> Option<Fmt> {
    let tag = match (tag, sub) {
        (WAVE_FORMAT_EXTENSIBLE, Some(s)) => u16::try_from(s).ok()?,
        (WAVE_FORMAT_EXTENSIBLE, None) => return None,
        (t, _) => t,
    };
    match (tag, bits) {
        (WAVE_FORMAT_IEEE_FLOAT, 32) => Some(Fmt::F32),
        (WAVE_FORMAT_PCM, 16) => Some(Fmt::I16),
        _ => None,
    }
}

/// The samples of a packet as numbers from -1 to 1 (little-endian, as Windows hands them).
pub fn samples(fmt: Fmt, bytes: &[u8]) -> impl Iterator<Item = f32> + '_ {
    let size = match fmt {
        Fmt::F32 => 4,
        Fmt::I16 => 2,
    };
    bytes.chunks_exact(size).map(move |c| match fmt {
        Fmt::F32 => f32::from_le_bytes([c[0], c[1], c[2], c[3]]),
        Fmt::I16 => i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0,
    })
}

/// Cuts the stream into blocks of 10 ms (all channels together) and gives the RMS of each full block.
pub struct Blocks {
    per_block: usize,
    sum: f64,
    n: usize,
}

impl Blocks {
    pub fn new(rate: u32, channels: u16) -> Self {
        Blocks {
            per_block: (rate as usize / 100 * channels as usize).max(1),
            sum: 0.0,
            n: 0,
        }
    }

    pub fn feed(&mut self, samples: impl Iterator<Item = f32>, out: &mut impl FnMut(f32)) {
        for s in samples {
            let s = if s.is_finite() { s as f64 } else { 0.0 };
            self.sum += s * s;
            self.n += 1;
            if self.n == self.per_block {
                out((self.sum / self.n as f64).sqrt() as f32);
                self.sum = 0.0;
                self.n = 0;
            }
        }
    }

    /// A silent stretch of `n` samples (a packet flagged silent).
    pub fn silence(&mut self, n: usize, out: &mut impl FnMut(f32)) {
        self.feed(std::iter::repeat_n(0.0, n), out);
    }
}

/// After the `n`-th failure in a row (from 0): 0.5 s, 1 s, 1.5 s and so on, at most 5 s.
pub fn retry_delay(n: u32) -> Duration {
    Duration::from_millis((500 * (n as u64 + 1)).min(5000))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_float_32_and_integer_16() {
        assert_eq!(format(3, 32, None), Some(Fmt::F32));
        assert_eq!(format(1, 16, None), Some(Fmt::I16));
        assert_eq!(format(0xFFFE, 32, Some(3)), Some(Fmt::F32));
        assert_eq!(format(0xFFFE, 16, Some(1)), Some(Fmt::I16));
        assert_eq!(format(0xFFFE, 32, None), None);
        assert_eq!(format(1, 24, None), None);
        assert_eq!(format(1, 32, None), None);
        assert_eq!(format(3, 64, None), None);
        assert_eq!(format(0xFFFE, 24, Some(1)), None);
    }

    #[test]
    fn samples_are_read_little_endian() {
        let f: Vec<f32> = samples(Fmt::F32, &0.25f32.to_le_bytes()).collect();
        assert_eq!(f, [0.25]);
        let i: Vec<f32> = samples(Fmt::I16, &[0x00, 0x80, 0x00, 0x40, 0xFF]).collect();
        assert_eq!(i, [-1.0, 0.5]);
    }

    #[test]
    fn one_rms_per_10_ms_of_all_channels() {
        // 48 kHz stereo: 960 samples per block.
        let mut b = Blocks::new(48_000, 2);
        let mut got = Vec::new();
        b.feed(std::iter::repeat_n(0.5, 959), &mut |v| got.push(v));
        assert!(got.is_empty(), "a part block waits for the rest");
        b.feed(std::iter::repeat_n(0.5, 1), &mut |v| got.push(v));
        assert_eq!(got, [0.5]);
        // +1 and -1 alternating: RMS 1; a NaN counts as 0.
        b.feed([1.0, -1.0].into_iter().cycle().take(960), &mut |v| {
            got.push(v)
        });
        assert_eq!(got[1], 1.0);
        b.silence(960, &mut |v| got.push(v));
        assert_eq!(got[2], 0.0);
        b.feed(
            std::iter::once(f32::NAN).chain(std::iter::repeat_n(0.0, 959)),
            &mut |v| got.push(v),
        );
        assert_eq!(got[3], 0.0);
    }

    #[test]
    fn retries_slow_down_to_5_s() {
        let s: Vec<u64> = (0..12).map(|n| retry_delay(n).as_millis() as u64).collect();
        assert_eq!(
            s,
            [
                500, 1000, 1500, 2000, 2500, 3000, 3500, 4000, 4500, 5000, 5000, 5000
            ]
        );
    }
}
