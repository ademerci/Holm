//! Pure cross-OS helpers for WASAPI call audio and MediaCapture call camera
//! (`CallAudio.cs`, `CallCamera.cs`).

use holm_platform::{CallDeviceProblem, CameraFrame};

pub const AUDIO_CATEGORY_COMMUNICATIONS: i32 = 3;
pub const AUDCLNT_BUFFERFLAGS_SILENT: u32 = 0x2;
pub const AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM: u32 = 0x8000_0000;
pub const AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY: u32 = 0x0800_0000;

pub const MIC_BUFFER_HNS: i64 = 2_000_000;
pub const SPEAKER_BUFFER_HNS: i64 = 5_000_000;
pub const MIN_CAMERA_FRAME_RATE: f64 = 15.0;

pub const E_ACCESSDENIED: i32 = 0x8007_0005u32 as i32;
pub const E_NOTFOUND: i32 = 0x8007_0490u32 as i32;
pub const AUDCLNT_E_DEVICE_IN_USE: i32 = 0x8889_000Au32 as i32;
pub const MF_E_VIDEO_RECORDING_DEVICE_IN_USE: i32 = 0xC00D_3704u32 as i32;
pub const MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED: i32 = 0xC00D_ABE4u32 as i32;

/// Maps a WASAPI/COM failure HRESULT to [`CallDeviceProblem`] (`CallAudio.ProblemOf`).
pub const fn problem_from_audio_hr(hr: i32) -> CallDeviceProblem {
    match hr {
        E_ACCESSDENIED => CallDeviceProblem::Blocked,
        E_NOTFOUND => CallDeviceProblem::Missing,
        AUDCLNT_E_DEVICE_IN_USE => CallDeviceProblem::InUse,
        _ => CallDeviceProblem::Failed,
    }
}

/// Maps a MediaCapture failure HRESULT to [`CallDeviceProblem`] (`CallCamera.OpenAsync`).
pub const fn problem_from_camera_hr(hr: i32) -> CallDeviceProblem {
    match hr {
        E_ACCESSDENIED => CallDeviceProblem::Blocked,
        MF_E_VIDEO_RECORDING_DEVICE_IN_USE | MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED => {
            CallDeviceProblem::InUse
        }
        _ => CallDeviceProblem::Failed,
    }
}

/// Builds a 16-bit PCM mono `WAVEFORMATEX` header (`CallAudio.Pcm16Mono`).
pub fn pcm16_mono_waveformat(sample_rate: u32) -> [u8; 18] {
    let mut out = [0u8; 18];
    let avg_bytes_per_sec = sample_rate.saturating_mul(2);
    out[0..2].copy_from_slice(&1u16.to_le_bytes()); // WAVE_FORMAT_PCM
    out[2..4].copy_from_slice(&1u16.to_le_bytes()); // nChannels = 1
    out[4..8].copy_from_slice(&sample_rate.to_le_bytes());
    out[8..12].copy_from_slice(&avg_bytes_per_sec.to_le_bytes());
    out[12..14].copy_from_slice(&2u16.to_le_bytes()); // nBlockAlign = 2
    out[14..16].copy_from_slice(&16u16.to_le_bytes()); // wBitsPerSample = 16
    out[16..18].copy_from_slice(&0u16.to_le_bytes()); // cbSize = 0
    out
}

/// Returns how many frames fit into the remaining WASAPI speaker buffer (`CallSpeaker.Write`).
pub fn speaker_room_frames(buffer_frames: u32, padding: u32, sample_count: usize) -> usize {
    let available = buffer_frames.saturating_sub(padding) as usize;
    available.min(sample_count)
}

/// Computes buffered speaker audio duration in milliseconds (`CallSpeaker.BufferedMs`).
pub const fn speaker_buffered_ms(padding: u32, sample_rate: i32) -> i32 {
    if sample_rate <= 0 {
        return 0;
    }
    ((padding as i64 * 1000) / sample_rate as i64) as i32
}

/// Fits `(width, height)` inside `(max_width, max_height)` keeping aspect ratio and even dimensions
/// (`CallCamera.Fit`).
pub fn fit_camera_size(width: i32, height: i32, max_width: i32, max_height: i32) -> (i32, i32) {
    let w = width.max(2) as f64;
    let h = height.max(2) as f64;
    let scale = (max_width as f64 / w)
        .min(max_height as f64 / h)
        .min(1.0);
    let out_w = (((w * scale).round() as i32) & !1).max(2);
    let out_h = (((h * scale).round() as i32) & !1).max(2);
    (out_w, out_h)
}

/// Metadata for a candidate camera stream format used by [`best_camera_format_index`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CameraFormatCandidate {
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
}

impl CameraFormatCandidate {
    pub fn frame_rate(&self) -> f64 {
        if self.fps_den > 0 {
            self.fps_num as f64 / self.fps_den as f64
        } else {
            0.0
        }
    }
}

/// Picks the largest format fitting `(max_width, max_height)` at >=15 fps (closest to 30 fps on ties),
/// or else the smallest format at >=15 fps (`CallCamera.Best`).
pub fn best_camera_format_index(
    formats: &[CameraFormatCandidate],
    max_width: i32,
    max_height: i32,
) -> Option<usize> {
    let valid = formats
        .iter()
        .enumerate()
        .filter(|(_, f)| f.width > 0 && f.height > 0);

    let best_fitting = valid
        .clone()
        .filter(|(_, f)| {
            f.width as i64 <= max_width as i64
                && f.height as i64 <= max_height as i64
                && f.frame_rate() >= MIN_CAMERA_FRAME_RATE
        })
        .min_by(|(idx_a, a), (idx_b, b)| {
            let area_a = u64::from(a.width) * u64::from(a.height);
            let area_b = u64::from(b.width) * u64::from(b.height);
            area_b
                .cmp(&area_a)
                .then_with(|| {
                    let da = (a.frame_rate() - 30.0).abs();
                    let db = (b.frame_rate() - 30.0).abs();
                    da.total_cmp(&db)
                })
                .then_with(|| idx_a.cmp(idx_b))
        })
        .map(|(idx, _)| idx);

    if best_fitting.is_some() {
        return best_fitting;
    }

    valid
        .filter(|(_, f)| f.frame_rate() >= MIN_CAMERA_FRAME_RATE)
        .min_by(|(idx_a, a), (idx_b, b)| {
            let area_a = u64::from(a.width) * u64::from(a.height);
            let area_b = u64::from(b.width) * u64::from(b.height);
            area_a.cmp(&area_b).then_with(|| idx_a.cmp(idx_b))
        })
        .map(|(idx, _)| idx)
}

/// Packs BGRA bitmap rows tightly with zero start offset and exact `width * 4` stride
/// (`CallCamera.Pixels`).
pub fn compact_bgra_pixels(
    width: i32,
    height: i32,
    start: i32,
    stride: i32,
    raw: &[u8],
) -> Option<CameraFrame> {
    if width <= 0 || height <= 0 || start < 0 {
        return None;
    }
    let row = usize::try_from(width).ok()?.checked_mul(4)?;
    let rows = usize::try_from(height).ok()?;
    let stride_us = usize::try_from(stride).ok()?;
    let start_us = start as usize;
    if stride_us < row {
        return None;
    }
    let needed = start_us.checked_add(stride_us.checked_mul(rows)?)?;
    if raw.len() < needed {
        return None;
    }
    if start_us == 0 && stride_us == row {
        return Some(CameraFrame {
            width,
            height,
            bgra: raw[..row * rows].to_vec(),
        });
    }
    let mut pixels = Vec::with_capacity(row * rows);
    for y in 0..rows {
        let offset = start_us + y * stride_us;
        pixels.extend_from_slice(&raw[offset..offset + row]);
    }
    Some(CameraFrame {
        width,
        height,
        bgra: pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::audio::{describe_wave_format, is_supported_mix_format};

    #[test]
    fn audio_and_camera_hr_mapping() {
        assert_eq!(problem_from_audio_hr(E_ACCESSDENIED), CallDeviceProblem::Blocked);
        assert_eq!(problem_from_audio_hr(E_NOTFOUND), CallDeviceProblem::Missing);
        assert_eq!(
            problem_from_audio_hr(AUDCLNT_E_DEVICE_IN_USE),
            CallDeviceProblem::InUse
        );
        assert_eq!(problem_from_audio_hr(-1), CallDeviceProblem::Failed);

        assert_eq!(problem_from_camera_hr(E_ACCESSDENIED), CallDeviceProblem::Blocked);
        assert_eq!(
            problem_from_camera_hr(MF_E_VIDEO_RECORDING_DEVICE_IN_USE),
            CallDeviceProblem::InUse
        );
        assert_eq!(
            problem_from_camera_hr(MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED),
            CallDeviceProblem::InUse
        );
        assert_eq!(problem_from_camera_hr(0x8000_4005u32 as i32), CallDeviceProblem::Failed);
    }

    #[test]
    fn pcm16_mono_waveformat_roundtrips_with_audio_parser() {
        let bytes = pcm16_mono_waveformat(48_000);
        let desc = describe_wave_format(&bytes).expect("valid WAVEFORMATEX");
        assert_eq!(desc.channels, 1);
        assert_eq!(desc.bits_per_sample, 16);
        assert!(!desc.is_float);
        assert_eq!(desc.sample_rate, 48_000);
        assert!(is_supported_mix_format(&desc));
        assert_eq!(u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]), 96_000);
    }

    #[test]
    fn speaker_room_and_buffered_ms() {
        assert_eq!(speaker_room_frames(4800, 1200, 960), 960);
        assert_eq!(speaker_room_frames(4800, 4500, 960), 300);
        assert_eq!(speaker_room_frames(4800, 5000, 960), 0);
        assert_eq!(speaker_buffered_ms(4800, 48_000), 100);
        assert_eq!(speaker_buffered_ms(4800, 0), 0);
    }

    #[test]
    fn fit_camera_size_preserves_aspect_even_bounds() {
        assert_eq!(fit_camera_size(1920, 1080, 640, 480), (640, 360));
        assert_eq!(fit_camera_size(320, 240, 640, 480), (320, 240));
        assert_eq!(fit_camera_size(1279, 719, 640, 480), (640, 360));
        assert_eq!(fit_camera_size(1, 1, 100, 100), (2, 2));
    }

    #[test]
    fn best_camera_format_prefers_largest_fitting_near_30fps_then_smallest() {
        let formats = [
            CameraFormatCandidate {
                width: 1920,
                height: 1080,
                fps_num: 30,
                fps_den: 1,
            },
            CameraFormatCandidate {
                width: 640,
                height: 480,
                fps_num: 15,
                fps_den: 1,
            },
            CameraFormatCandidate {
                width: 640,
                height: 480,
                fps_num: 30,
                fps_den: 1,
            },
            CameraFormatCandidate {
                width: 640,
                height: 360,
                fps_num: 10,
                fps_den: 1,
            },
        ];
        assert_eq!(best_camera_format_index(&formats, 640, 480), Some(2));
        // None fit 320x240 -> smallest with >=15 fps is 640x480
        assert_eq!(best_camera_format_index(&formats, 320, 240), Some(1));
    }

    #[test]
    fn compact_bgra_pixels_handles_packed_and_strided_buffers() {
        let packed = vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
        let frame = compact_bgra_pixels(2, 2, 0, 8, &packed).expect("packed frame");
        assert_eq!(frame.bgra, packed);

        // 2-byte leading start offset, 12-byte stride for 2-pixel (8-byte) rows
        let strided = vec![
            0xAA, 0xBB, 1, 2, 3, 255, 4, 5, 6, 255, 0xCC, 0xCC, 0xCC, 0xCC, 7, 8, 9, 255, 10, 11,
            12, 255, 0xDD, 0xDD, 0xDD, 0xDD,
        ];
        let compacted = compact_bgra_pixels(2, 2, 2, 12, &strided).expect("strided frame");
        assert_eq!(compacted.bgra, packed);

        assert!(compact_bgra_pixels(2, 2, 0, 6, &packed).is_none());
        assert!(compact_bgra_pixels(2, 2, -1, 8, &packed).is_none());
        assert!(compact_bgra_pixels(2, 2, 0, 8, &packed[..10]).is_none());
    }
}
