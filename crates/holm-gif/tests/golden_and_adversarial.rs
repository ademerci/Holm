use std::borrow::Cow;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use holm_gif::{
    ChatGif, DecodeOptions, GifCache, GifDecoder, GifInspector, GifPlaybackState, GifSearch,
    PixelFormat,
};
use serde_json::Value;
use weezl::{BitOrder, encode::Encoder};

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "holm-gif-it-{label}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn decode_hex(hex: &str) -> Vec<u8> {
    assert_eq!(hex.len() % 2, 0);
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

fn load_golden_gif_vectors() -> Value {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = manifest_dir.join("../../docs/rust-rewrite/e2e/golden_crypto_vectors.json");
    let text = fs::read_to_string(&path).expect("golden_crypto_vectors.json must exist");
    let root: Value = serde_json::from_str(&text).expect("valid golden json");
    root["gif"].clone()
}

fn lzw_encode_subblocks(min_code_size: u8, pixels: &[u8]) -> Vec<u8> {
    let compressed = Encoder::new(BitOrder::Lsb, min_code_size)
        .encode(pixels)
        .unwrap();
    let mut out = vec![min_code_size];
    for chunk in compressed.chunks(255) {
        out.push(chunk.len() as u8);
        out.extend_from_slice(chunk);
    }
    out.push(0x00);
    out
}

#[test]
fn golden_vectors_limits_and_cases_match_csharp() {
    let gif_vectors = load_golden_gif_vectors();
    let limits = &gif_vectors["limits"];
    assert_eq!(GifInspector::MAX_SIDE as u64, limits["inspector_max_side"].as_u64().unwrap());
    assert_eq!(GifInspector::MAX_FRAMES as u64, limits["inspector_max_frames"].as_u64().unwrap());
    assert_eq!(GifInspector::MAX_WORK, limits["inspector_max_work_pixels"].as_u64().unwrap());
    assert_eq!(GifDecoder::MAX_FRAMES as u64, limits["decoder_max_frames"].as_u64().unwrap());
    assert_eq!(GifDecoder::MAX_BYTES as u64, limits["decoder_max_bytes"].as_u64().unwrap());
    assert_eq!(GifCache::MAX_DOWNLOAD as u64, limits["cache_max_download_bytes"].as_u64().unwrap());
    assert_eq!(
        GifPlaybackState::MIN_FRAME_DELAY_MS as u64,
        limits["player_min_frame_delay_ms"].as_u64().unwrap()
    );

    // Valid cases
    for case in gif_vectors["valid"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let bytes = decode_hex(case["hex"].as_str().unwrap());
        let expected_w = case["width"].as_u64().unwrap() as u16;
        let expected_h = case["height"].as_u64().unwrap() as u16;
        let expected_frames = case["frames"].as_u64().unwrap() as usize;

        let inspected = GifInspector::check(&bytes).unwrap_or_else(|| panic!("{name} failed inspect"));
        assert_eq!(inspected.width, expected_w, "{name}");
        assert_eq!(inspected.height, expected_h, "{name}");
        assert_eq!(inspected.frames, expected_frames, "{name}");
        assert!(matches!(inspected.data, Cow::Borrowed(_)), "{name} should be zero-copy");

        let decoded = GifDecoder::decode(&bytes, 320, 120).unwrap_or_else(|| panic!("{name} failed decode"));
        assert_eq!(decoded.frames.len(), expected_frames, "{name}");
        if name == "gif87a_1x1" {
            assert_eq!(decoded.frames[0].pixels, vec![0, 0, 0, 255]);
            assert_eq!(decoded.delays_ms, vec![100]);
        }
        if let Some(delays) = case["expected_delays_ms"].as_array() {
            let exp: Vec<u32> = delays.iter().map(|v| v.as_u64().unwrap() as u32).collect();
            assert_eq!(decoded.delays_ms, exp, "{name}");
            let mut player = GifPlaybackState::new(Arc::new(decoded), true, false);
            assert_eq!(player.current_delay_ms(), 100);
            assert_eq!(player.advance_if_due(0), None);
            assert_eq!(player.advance_if_due(100), Some(1));
            assert_eq!(player.current_delay_ms(), 50);
            assert_eq!(player.advance_if_due(150), Some(0));
        }
    }

    // Trimmed / capped cases
    for case in gif_vectors["trimmed_or_capped"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let bytes = decode_hex(case["input_hex"].as_str().unwrap());
        let inspected = GifInspector::check(&bytes).unwrap_or_else(|| panic!("{name} failed inspect"));

        if let Some(exp) = case["expected_frames"].as_u64() {
            assert_eq!(inspected.frames, exp as usize, "{name}");
        }
        if let Some(exp) = case["expected_inspector_frames"].as_u64() {
            assert_eq!(inspected.frames, exp as usize, "{name}");
        }
        if case["expected_trimmed_ends_with_3b"].as_bool() == Some(true) {
            assert_eq!(inspected.data.last(), Some(&0x3B), "{name}");
        }

        if name == "pixel_work_bomb_2048x2048x35_caps_at_29_frames" {
            let decoded = GifDecoder::decode(&bytes, 1024, 120).unwrap();
            assert_eq!(decoded.width, 1024);
            assert_eq!(decoded.height, 1024);
            // budget = 16 MiB / 4 MiB = 4 -> step(29, 4) = 8 -> emits i in {0, 8, 16, 24, 28} (5 frames)
            assert_eq!(decoded.frames.len(), 5);
            assert_eq!(decoded.bytes, 5 * 1024 * 1024 * 4);
        } else {
            let decoded = GifDecoder::decode(&bytes, 320, 120).unwrap();
            if let Some(max_dec) = case["expected_decoder_max_frames"].as_u64() {
                assert!(decoded.frames.len() <= max_dec as usize, "{name}");
            }
        }
    }

    // Rejected cases
    for case in gif_vectors["rejected"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let bytes = decode_hex(case["hex"].as_str().unwrap());
        assert!(GifInspector::check(&bytes).is_none(), "{name} should be rejected by inspector");
        assert!(GifDecoder::decode(&bytes, 320, 120).is_none(), "{name} should be rejected by decoder");
    }
}

#[test]
fn frame_stepping_accumulates_skipped_delays_and_respects_max_frames_1() {
    // 1024x1024 10-frame GIF -> each decoded frame is 4 MiB, budget = 4, step = ceil(10/4) = 3
    // Kept frames: 0, 3, 6, 9 (4 frames, total 16 MiB <= MaxBytes)
    let mut gif = Vec::new();
    gif.extend_from_slice(b"GIF89a");
    gif.extend_from_slice(&1024u16.to_le_bytes());
    gif.extend_from_slice(&1024u16.to_le_bytes());
    gif.extend_from_slice(&[0x80, 0x00, 0x00, 10, 20, 30, 0, 0, 0]);

    let pixels = vec![0u8; 1024 * 1024];
    let lzw = lzw_encode_subblocks(2, &pixels);
    for i in 0..10u16 {
        let delay_cs = i + 2; // 20ms, 30ms, ..., 110ms
        gif.extend_from_slice(&[0x21, 0xF9, 0x04, 0x04]);
        gif.extend_from_slice(&delay_cs.to_le_bytes());
        gif.extend_from_slice(&[0x00, 0x00]);
        gif.push(0x2C);
        gif.extend_from_slice(&0u16.to_le_bytes());
        gif.extend_from_slice(&0u16.to_le_bytes());
        gif.extend_from_slice(&1024u16.to_le_bytes());
        gif.extend_from_slice(&1024u16.to_le_bytes());
        gif.push(0x00);
        gif.extend_from_slice(&lzw);
    }
    gif.push(0x3B);

    let anim = GifDecoder::decode(&gif, 1024, 120).unwrap();
    assert_eq!(anim.frames.len(), 4);
    assert_eq!(anim.bytes, 16 * 1024 * 1024);
    // Delays:
    // i=0: 20
    // i=1..=3: 30 + 40 + 50 = 120
    // i=4..=6: 60 + 70 + 80 = 210
    // i=7..=9: 90 + 100 + 110 = 300
    assert_eq!(anim.delays_ms, vec![20, 120, 210, 300]);
    assert_eq!(anim.total_duration_ms, 650);

    // max_frames = 1 decodes only frame 0
    let thumb = GifDecoder::decode(&gif, 48, 1).unwrap();
    assert_eq!(thumb.frames.len(), 1);
    assert_eq!(thumb.width, 48);
    assert_eq!(thumb.height, 48);
}

#[test]
fn truncated_lzw_and_truncated_interlaced_decode_cleanly() {
    // 4x9 frame, missing EOI in LZW stream (NoProgress before all 36 pixels)
    let raw_compressed = Encoder::new(BitOrder::Lsb, 2)
        .encode(&[1u8; 36])
        .unwrap();
    // Drop last byte (EOI) so LZW stream is incomplete
    let partial = &raw_compressed[..raw_compressed.len().saturating_sub(1)];

    let mut gif = vec![
        b'G', b'I', b'F', b'8', b'9', b'a', 4, 0, 9, 0, 0x80, 0, 0, 255, 0, 0, 0, 255, 0,
        0x2C, 0, 0, 0, 0, 4, 0, 9, 0, 0x40, // interlaced
        0x02, partial.len() as u8,
    ];
    gif.extend_from_slice(partial);
    gif.extend_from_slice(&[0x00, 0x3B]);

    let anim = GifDecoder::decode_with_options(
        &gif,
        DecodeOptions {
            max_side: 320,
            max_frames: 120,
            format: PixelFormat::Rgba8Premul,
            cancel: None,
        },
    )
    .unwrap();
    assert_eq!(anim.frames.len(), 1);
    assert_eq!(anim.frames[0].pixels.len(), 4 * 9 * 4);
}

#[tokio::test]
async fn public_cache_and_search_enforce_hardened_boundaries() {
    let dir = TempDirGuard::new("public-hardening");
    let cache = GifCache::with_folder(dir.0.clone());

    for unsafe_url in [
        "http://media.giphy.com/media/1/giphy.gif",
        "https://127.0.0.1/giphy.gif",
        "https://[::1]/giphy.gif",
        "https://evil.example.com/giphy.gif",
        "https://media.giphy.com:8443/media/1/giphy.gif",
    ] {
        assert!(cache.load(unsafe_url, 320, 120).await.is_none());
    }

    assert!(ChatGif::clean(Some("https://media.giphy.com/media/123/giphy.gif")).is_some());
    assert!(GifSearch::parse(r#"{"data":[]}"#).is_empty());
}
