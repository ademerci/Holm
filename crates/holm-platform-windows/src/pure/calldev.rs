//! Call devices (WIN-045, WIN-046, C.22): the answer to a failed open and the retry waits of a vanished device.

use std::time::Duration;

use holm_platform::{CallDevice, CallDeviceResult};

/// The answer for the error code of a failed open (C.22).
pub fn result_of(device: CallDevice, hr: u32) -> CallDeviceResult {
    match hr {
        0x8007_0005 => CallDeviceResult::Blocked,
        0x8007_0490 => CallDeviceResult::Missing,
        0x8889_000A => CallDeviceResult::InUse,
        0xC00D_3704 | 0xC00D_ABE4 if device == CallDevice::Camera => CallDeviceResult::InUse,
        _ => CallDeviceResult::Failed,
    }
}

/// The wait before try `n` (0-based) to open a vanished device again: microphone 0.3 s doubling to 3 s, speakers at
/// most once a second.
pub fn retry_after(device: CallDevice, n: u32) -> Duration {
    match device {
        CallDevice::Microphone => Duration::from_millis((300u64 << n.min(4)).min(3000)),
        _ => Duration::from_secs(1),
    }
}

/// 240 ms and 60 ms at 16 kHz (S.3).
pub const MAX_WAIT: usize = 3840;
pub const CUSHION: usize = 960;

/// The speakers' rule for one piece, given the samples already waiting (device buffer plus the queue behind it):
/// `None` drops it, `Some(n)` writes `n` samples of silence first (after a gap, nothing waiting).
pub fn place(waiting: usize, piece: usize) -> Option<usize> {
    let lead = if waiting == 0 { CUSHION } else { 0 };
    (waiting + lead + piece <= MAX_WAIT).then_some(lead)
}

/// Joins what the microphone gave into blocks of `size` samples; the rest waits in `carry`.
pub fn blocks(carry: &mut Vec<i16>, data: &[i16], size: usize) -> Vec<Vec<i16>> {
    carry.extend_from_slice(data);
    let n = carry.len() / size * size;
    let out = carry[..n].chunks(size).map(<[i16]>::to_vec).collect();
    carry.drain(..n);
    out
}

/// WIN-046: the largest format within `max`, nearest to 30 pictures a second; if none fits, the smallest with 15 or
/// more. Formats are (width, height, pictures a second); the answer is an index.
pub fn pick_format(formats: &[(u32, u32, f64)], max: (u32, u32)) -> Option<usize> {
    let area = |i: usize| formats[i].0 as u64 * formats[i].1 as u64;
    let near = |i: usize| (formats[i].2 - 30.0).abs();
    let fits: Vec<usize> = (0..formats.len())
        .filter(|&i| formats[i].0 <= max.0 && formats[i].1 <= max.1)
        .collect();
    if !fits.is_empty() {
        return fits
            .into_iter()
            .min_by(|&a, &b| area(b).cmp(&area(a)).then(near(a).total_cmp(&near(b))));
    }
    (0..formats.len())
        .filter(|&i| formats[i].2 >= 15.0)
        .min_by(|&a, &b| area(a).cmp(&area(b)).then(near(a).total_cmp(&near(b))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use CallDevice::*;
    use CallDeviceResult::*;

    #[test]
    fn error_codes() {
        assert_eq!(result_of(Microphone, 0x8007_0005), Blocked);
        assert_eq!(result_of(Speakers, 0x8007_0490), Missing);
        assert_eq!(result_of(Microphone, 0x8889_000A), InUse);
        assert_eq!(result_of(Camera, 0xC00D_3704), InUse);
        assert_eq!(result_of(Camera, 0xC00D_ABE4), InUse);
        assert_eq!(result_of(Camera, 0x8007_0005), Blocked);
        // The Media Foundation codes are the camera's only.
        assert_eq!(result_of(Microphone, 0xC00D_3704), Failed);
        assert_eq!(result_of(Speakers, 0x8000_4005), Failed);
    }

    #[test]
    fn retry_waits() {
        let ms = |d, n| retry_after(d, n).as_millis();
        assert_eq!(
            (0..7).map(|n| ms(Microphone, n)).collect::<Vec<_>>(),
            [300, 600, 1200, 2400, 3000, 3000, 3000]
        );
        assert_eq!(ms(Speakers, 0), 1000);
        assert_eq!(ms(Speakers, 9), 1000);
    }

    #[test]
    fn speakers_drop_over_240_ms_and_cushion_after_a_gap() {
        assert_eq!(place(0, 640), Some(CUSHION));
        assert_eq!(place(640, 640), Some(0));
        assert_eq!(place(MAX_WAIT - 640, 640), Some(0));
        assert_eq!(place(MAX_WAIT - 639, 640), None);
    }

    #[test]
    fn microphone_blocks_are_160_samples() {
        let mut carry = Vec::new();
        assert!(blocks(&mut carry, &[1; 100], 160).is_empty());
        let b = blocks(&mut carry, &[2; 300], 160);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0][..100], [1; 100]);
        assert_eq!(carry.len(), 80);
    }

    #[test]
    fn camera_format_rule() {
        let f = [
            (1280, 720, 30.0),
            (640, 480, 15.0),
            (640, 480, 30.0),
            (320, 240, 30.0),
        ];
        assert_eq!(pick_format(&f, (640, 480)), Some(2));
        let big = [(1920, 1080, 30.0), (1280, 720, 10.0), (1280, 720, 15.0)];
        assert_eq!(pick_format(&big, (640, 480)), Some(2));
        assert_eq!(pick_format(&[(1280, 720, 5.0)], (640, 480)), None);
    }
}
