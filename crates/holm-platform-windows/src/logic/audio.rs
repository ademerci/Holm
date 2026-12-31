//! CoreAudio / WASAPI mix-format parsing, endpoint glyph mapping, and app icon alpha
//! normalization (`VolumeService.cs`, `AudioMeter.cs`, `AppVolumes.cs`, `WindowsAppVolumePlatform.cs`).

pub use holm_core::audio_math::LevelEnvelope;
pub use holm_core::system::app_volume_list::{AppVolume, AppVolumeList, AudioSessionInfo};
use holm_platform::AudioOutput;

/// `KSDATAFORMAT_SUBTYPE_IEEE_FLOAT` (`00000003-0000-0010-8000-00aa00389b71`) in little-endian COM GUID order.
pub const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT_LE: [u8; 16] = [
    0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// `PROPVARIANT` type tags read from `IPropertyStore::GetValue`.
pub const VT_UI4: u16 = 19;
pub const VT_LPWSTR: u16 = 31;
pub const VT_CLSID: u16 = 72;

/// Vtable slot index of `IPolicyConfig::SetDefaultEndpoint` (`3` `IUnknown` + `10` stub methods).
pub const SET_DEFAULT_ENDPOINT_SLOT: usize = 13;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaveFormatDesc {
    pub channels: u16,
    pub bits_per_sample: u16,
    pub is_float: bool,
    pub sample_rate: u32,
}

pub const fn output_device_glyph(form_factor: i32) -> &'static str {
    match form_factor {
        3 => AudioOutput::HEADPHONES,
        5 | 6 => AudioOutput::HEADSET,
        9 => AudioOutput::DISPLAY,
        _ => AudioOutput::SPEAKERS,
    }
}

/// Parses a serialized `WAVEFORMATEX` (18+ bytes) or `WAVEFORMATEXTENSIBLE` (40+ bytes) buffer.
pub fn describe_wave_format(bytes: &[u8]) -> Option<WaveFormatDesc> {
    if bytes.len() < 18 {
        return None;
    }
    let tag = u16::from_le_bytes([bytes[0], bytes[1]]);
    let channels = u16::from_le_bytes([bytes[2], bytes[3]]);
    let sample_rate = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let bits_per_sample = u16::from_le_bytes([bytes[14], bytes[15]]);
    let cb_size = u16::from_le_bytes([bytes[16], bytes[17]]);

    let mut is_float = tag == WAVE_FORMAT_IEEE_FLOAT;
    if tag == WAVE_FORMAT_EXTENSIBLE && cb_size >= 22 {
        if bytes.len() < 40 {
            return None;
        }
        is_float = bytes[24..40] == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT_LE;
    }

    Some(WaveFormatDesc {
        channels,
        bits_per_sample,
        is_float,
        sample_rate,
    })
}

pub const fn is_supported_mix_format(desc: &WaveFormatDesc) -> bool {
    desc.channels > 0
        && desc.sample_rate > 0
        && ((desc.is_float && desc.bits_per_sample == 32)
            || (!desc.is_float && desc.bits_per_sample == 16))
}

/// Computes `sqrt(mean(sample^2)) * 4.0` matching `AudioMeter.cs:126` for interleaved PCM16 or F32.
pub fn compute_pcm_chunk_rms(bytes: &[u8], channels: usize, is_float: bool) -> f32 {
    if channels == 0 {
        return 0.0;
    }
    let sample_bytes = if is_float { 4 } else { 2 };
    let frame_bytes = channels * sample_bytes;
    let frames = bytes.len() / frame_bytes;
    if frames == 0 {
        return 0.0;
    }
    let mut sum = 0.0f64;
    for frame in 0..frames {
        let mut frame_sum = 0.0f64;
        for ch in 0..channels {
            let off = (frame * channels + ch) * sample_bytes;
            let sample = if is_float {
                let raw = f32::from_le_bytes([
                    bytes[off],
                    bytes[off + 1],
                    bytes[off + 2],
                    bytes[off + 3],
                ]);
                if raw.is_finite() { raw as f64 } else { 0.0 }
            } else {
                i16::from_le_bytes([bytes[off], bytes[off + 1]]) as f64 / 32768.0
            };
            frame_sum += sample * sample;
        }
        sum += frame_sum / (channels as f64);
    }
    ((sum / frames as f64).sqrt() as f32) * 4.0
}

pub fn app_display_name(display: Option<&str>, file_desc: Option<&str>) -> String {
    if let Some(d) = display {
        let trimmed = d.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('@') {
            return trimmed.to_string();
        }
    }
    file_desc
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_string()
}

/// Legacy Windows icons have all-zero alpha bytes; force `0xFF` only when every pixel's alpha is `0`.
pub fn fix_bgra_icon_alpha(bgra: &mut [u8]) {
    let has_alpha = bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
    if !has_alpha {
        for px in bgra.as_chunks_mut::<4>().0 {
            px[3] = 0xFF;
        }
    }
}

/// Parses `AUDIO_VOLUME_NOTIFICATION_DATA` (`0..16` `guidEventContext`, `16..20` `bMuted` `i32` != 0,
/// `20..24` `fMasterVolume` `f32`), returning `None` if `< 24` bytes, `context == own_context`,
/// or volume is non-finite.
pub fn decode_volume_notification(bytes: &[u8], own_context: &[u8; 16]) -> Option<(f32, bool)> {
    if bytes.len() < 24 {
        return None;
    }
    if &bytes[0..16] == own_context {
        return None;
    }
    let muted = i32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]) != 0;
    let vol = f32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if !vol.is_finite() {
        return None;
    }
    Some((vol.clamp(0.0, 1.0), muted))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_wave(tag: u16, ch: u16, rate: u32, bits: u16, cb: u16, sub: Option<[u8; 16]>) -> Vec<u8> {
        let mut buf = vec![0u8; if sub.is_some() { 40 } else { 18 }];
        buf[0..2].copy_from_slice(&tag.to_le_bytes());
        buf[2..4].copy_from_slice(&ch.to_le_bytes());
        buf[4..8].copy_from_slice(&rate.to_le_bytes());
        buf[14..16].copy_from_slice(&bits.to_le_bytes());
        buf[16..18].copy_from_slice(&cb.to_le_bytes());
        if let Some(guid) = sub {
            buf[24..40].copy_from_slice(&guid);
        }
        buf
    }

    #[test]
    fn glyphs_wave_formats_rms_and_icon_alpha() {
        assert_eq!(output_device_glyph(3), AudioOutput::HEADPHONES);
        assert_eq!(output_device_glyph(5), AudioOutput::HEADSET);
        assert_eq!(output_device_glyph(6), AudioOutput::HEADSET);
        assert_eq!(output_device_glyph(9), AudioOutput::DISPLAY);
        assert_eq!(output_device_glyph(1), AudioOutput::SPEAKERS);
        assert_eq!(output_device_glyph(10), AudioOutput::SPEAKERS);

        let pcm = make_wave(1, 2, 48_000, 16, 0, None);
        let d_pcm = describe_wave_format(&pcm).unwrap();
        assert!(!d_pcm.is_float);
        assert!(is_supported_mix_format(&d_pcm));

        let ieee = make_wave(3, 2, 48_000, 32, 0, None);
        let d_ieee = describe_wave_format(&ieee).unwrap();
        assert!(d_ieee.is_float);
        assert!(is_supported_mix_format(&d_ieee));

        let ext_float = make_wave(0xFFFE, 2, 48_000, 32, 22, Some(KSDATAFORMAT_SUBTYPE_IEEE_FLOAT_LE));
        let d_ext_f = describe_wave_format(&ext_float).unwrap();
        assert!(d_ext_f.is_float);
        assert!(is_supported_mix_format(&d_ext_f));

        let ext_pcm = make_wave(0xFFFE, 2, 44_100, 24, 22, Some([1u8; 16]));
        let d_ext_p = describe_wave_format(&ext_pcm).unwrap();
        assert!(!d_ext_p.is_float);
        assert!(!is_supported_mix_format(&d_ext_p));

        assert_eq!(describe_wave_format(&[0u8; 17]), None);

        // RMS on constant 0.25 float signal -> 0.25 * 4 = 1.0
        let mut samples = Vec::new();
        for _ in 0..4 {
            samples.extend_from_slice(&0.25f32.to_le_bytes());
        }
        let rms = compute_pcm_chunk_rms(&samples, 2, true);
        assert!((rms - 1.0).abs() < 1e-5);

        assert_eq!(
            app_display_name(Some("@%SystemRoot%\\System32\\AudioSrv.Dll,-100"), Some("Spotify")),
            "Spotify"
        );
        assert_eq!(app_display_name(Some("  Firefox  "), Some("Mozilla")), "Firefox");

        let mut all_zero = vec![10, 20, 30, 0, 40, 50, 60, 0];
        fix_bgra_icon_alpha(&mut all_zero);
        assert_eq!(all_zero, vec![10, 20, 30, 0xFF, 40, 50, 60, 0xFF]);

        let mut partial = vec![10, 20, 30, 0, 40, 50, 60, 128];
        fix_bgra_icon_alpha(&mut partial);
        assert_eq!(partial, vec![10, 20, 30, 0, 40, 50, 60, 128]);
    }

    #[test]
    fn volume_notification_decoding_and_propvariant_constants() {
        assert_eq!(VT_UI4, 19);
        assert_eq!(VT_LPWSTR, 31);
        assert_eq!(VT_CLSID, 72);
        assert_eq!(SET_DEFAULT_ENDPOINT_SLOT, 13);

        let own = [1u8; 16];
        let other = [2u8; 16];

        let make_notif = |ctx: &[u8; 16], muted: i32, vol: f32| -> Vec<u8> {
            let mut buf = Vec::with_capacity(28);
            buf.extend_from_slice(ctx);
            buf.extend_from_slice(&muted.to_le_bytes());
            buf.extend_from_slice(&vol.to_le_bytes());
            buf.extend_from_slice(&0u32.to_le_bytes()); // nChannels tail
            buf
        };

        assert_eq!(decode_volume_notification(&[0u8; 23], &own), None);
        assert_eq!(
            decode_volume_notification(&make_notif(&own, 0, 0.5), &own),
            None
        );
        assert_eq!(
            decode_volume_notification(&make_notif(&other, 1, 0.75), &own),
            Some((0.75, true))
        );
        assert_eq!(
            decode_volume_notification(&make_notif(&other, 0, 1.5), &own),
            Some((1.0, false))
        );
        assert_eq!(
            decode_volume_notification(&make_notif(&other, 0, -0.25), &own),
            Some((0.0, false))
        );
        assert_eq!(
            decode_volume_notification(&make_notif(&other, 0, f32::NAN), &own),
            None
        );
        assert_eq!(
            decode_volume_notification(&make_notif(&other, 0, f32::INFINITY), &own),
            None
        );
    }
}
