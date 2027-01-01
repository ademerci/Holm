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
}
