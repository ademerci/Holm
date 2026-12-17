//! Header-first, bounded image decoding and sanitization for peer avatars, stream frames,
//! and media artwork (`Holm.App/ImageSecurity.cs`).

use std::io::Cursor;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use holm_core::sharing::friends::FriendProfile;
use holm_ui::{MediaBitmap, TextureId};
use image::imageops::FilterType;
use image::{ImageFormat, ImageReader};

/// Decoded header metadata from [`ImageSecurity::try_inspect`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SafeImageInfo {
    pub width: u32,
    pub height: u32,
    pub format: ImageFormat,
}

/// Sanitized premultiplied RGBA8888 bitmap decoded within strict size and byte limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba_premul: Vec<u8>,
}

impl DecodedImage {
    pub fn into_media_bitmap(self, texture_id: TextureId) -> MediaBitmap {
        MediaBitmap {
            texture_id,
            width: self.width,
            height: self.height,
            rgba_premul: self.rgba_premul,
        }
    }

    /// Re-encodes decoded pixels to a clean PNG with metadata and trailing bytes stripped.
    pub fn encode_sanitized_png(&self) -> Option<Vec<u8>> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let expected_len = (self.width as usize)
            .checked_mul(self.height as usize)?
            .checked_mul(4)?;
        if self.rgba_premul.len() != expected_len {
            return None;
        }
        let straight = unpremultiply_rgba(&self.rgba_premul);
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&straight).ok()?;
        drop(writer);
        Some(out)
    }
}

/// Header-first, bounded image decoding (`ImageSecurity.cs`).
pub struct ImageSecurity;

impl ImageSecurity {
    pub const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
    pub const MAX_AVATAR_BYTES: usize = FriendProfile::MAX_PICTURE_BYTES;
    /// Local profile pictures saved by ProfileEditor are 64x64 PNGs and can exceed the note limit.
    pub const MAX_LOCAL_AVATAR_BYTES: usize = 64 * 1024;
    pub const MAX_AVATAR_SIDE: u32 = 512;
    pub const MAX_AVATAR_PIXELS: u64 =
        (Self::MAX_AVATAR_SIDE as u64) * (Self::MAX_AVATAR_SIDE as u64);
    /// Faces are drawn at most 84 px wide (the profile card): twice that covers 200 % scaling.
    pub const AVATAR_DECODE_SIDE: u32 = 168;
    pub const MAX_STREAM_SIDE: u32 = 8192;
    pub const MAX_STREAM_PIXELS: u64 = 32 * 1024 * 1024;
    pub const MAX_STREAM_BYTES: usize = 1024 * 1024;
    pub const MAX_COVER_SIDE: u32 = 4096;
    pub const MAX_COVER_PIXELS: u64 = 16 * 1024 * 1024;

    /// Inspects image headers without decoding pixel buffers, rejecting unknown formats
    /// or dimensions exceeding `max_side` / `max_pixels`.
    pub fn try_inspect(bytes: &[u8], max_side: u32, max_pixels: u64) -> Option<SafeImageInfo> {
        if bytes.is_empty() || bytes.len() > Self::MAX_IMAGE_BYTES || max_side == 0 || max_pixels == 0
        {
            return None;
        }
        let reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let format = reader.format()?;
        if !matches!(
            format,
            ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
        ) {
            return None;
        }
        let (width, height) = reader.into_dimensions().ok()?;
        if width == 0
            || height == 0
            || width > max_side
            || height > max_side
            || (width as u64).checked_mul(height as u64)? > max_pixels
        {
            return None;
        }
        Some(SafeImageInfo {
            width,
            height,
            format,
        })
    }

    /// Decodes at `target_width` (never upscaling above the source width) after verifying
    /// header bounds and decoder memory limits.
    pub fn decode_scaled(
        bytes: &[u8],
        max_side: u32,
        max_pixels: u64,
        target_width: Option<u32>,
    ) -> Option<DecodedImage> {
        let info = Self::try_inspect(bytes, max_side, max_pixels)?;

        let scale = match target_width {
            Some(tw) if tw > 0 => (f64::from(tw) / f64::from(info.width)).min(1.0),
            _ => 1.0,
        };
        let out_w = ((f64::from(info.width) * scale).round() as u32).max(1);
        let out_h = ((f64::from(info.height) * scale).round() as u32).max(1);

        let mut limits = image::Limits::default();
        limits.max_image_width = Some(max_side);
        limits.max_image_height = Some(max_side);
        limits.max_alloc = Some(max_pixels.saturating_mul(16).max(1024 * 1024));

        let mut reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        reader.limits(limits);
        let dyn_img = reader.decode().ok()?;
        let rgba_img = dyn_img.into_rgba8();
        let (dw, dh) = rgba_img.dimensions();
        if dw == 0
            || dh == 0
            || dw > max_side
            || dh > max_side
            || (dw as u64).checked_mul(dh as u64)? > max_pixels
        {
            return None;
        }

        let final_img = if dw == out_w && dh == out_h {
            rgba_img
        } else {
            image::imageops::resize(&rgba_img, out_w, out_h, FilterType::Triangle)
        };
        let (fw, fh) = final_img.dimensions();
        Some(DecodedImage {
            width: fw,
            height: fh,
            rgba_premul: premultiply_rgba(final_img.as_raw()),
        })
    }

    pub fn avatar(base64_str: Option<&str>) -> Option<DecodedImage> {
        Self::avatar_with_limit(base64_str, Self::MAX_AVATAR_BYTES)
    }

    pub fn avatar_with_limit(base64_str: Option<&str>, max_bytes: usize) -> Option<DecodedImage> {
        let raw = base64_str?;
        if max_bytes == 0 || raw.len() > max_bytes.saturating_mul(2) {
            return None;
        }
        let bytes = STANDARD.decode(raw).ok()?;
        if bytes.len() > max_bytes {
            return None;
        }
        Self::decode_scaled(
            &bytes,
            Self::MAX_AVATAR_SIDE,
            Self::MAX_AVATAR_PIXELS,
            Some(Self::AVATAR_DECODE_SIDE),
        )
    }

    pub fn stream_frame(bytes: Option<&[u8]>) -> Option<DecodedImage> {
        let raw = bytes?;
        if raw.len() > Self::MAX_STREAM_BYTES {
            return None;
        }
        Self::decode_scaled(raw, Self::MAX_STREAM_SIDE, Self::MAX_STREAM_PIXELS, None)
    }
}

fn premultiply_rgba(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        let a = u16::from(px[3]);
        if a == 255 {
            out.extend_from_slice(px);
        } else if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            out.push(((u16::from(px[0]) * a + 127) / 255) as u8);
            out.push(((u16::from(px[1]) * a + 127) / 255) as u8);
            out.push(((u16::from(px[2]) * a + 127) / 255) as u8);
            out.push(px[3]);
        }
    }
    out
}

fn unpremultiply_rgba(premul: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(premul.len());
    for px in premul.as_chunks::<4>().0 {
        let a = u16::from(px[3]);
        match a {
            255 => out.extend_from_slice(px),
            0 => out.extend_from_slice(&[0, 0, 0, 0]),
            a => {
                let half = a / 2;
                out.push((u16::from(px[0]) * 255 + half).checked_div(a).unwrap_or(0).min(255) as u8);
                out.push((u16::from(px[1]) * 255 + half).checked_div(a).unwrap_or(0).min(255) as u8);
                out.push((u16::from(px[2]) * 255 + half).checked_div(a).unwrap_or(0).min(255) as u8);
                out.push(px[3]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().unwrap();
        writer.write_image_data(rgba).unwrap();
        drop(writer);
        out
    }

    fn fake_png_header(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(33);
        bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes.extend_from_slice(&[0u8; 4]);
        bytes
    }

    #[test]
    fn try_inspect_enforces_byte_dimension_and_pixel_bounds() {
        let ok_png = encode_png(32, 16, &vec![200u8; 32 * 16 * 4]);
        let info = ImageSecurity::try_inspect(
            &ok_png,
            ImageSecurity::MAX_COVER_SIDE,
            ImageSecurity::MAX_COVER_PIXELS,
        )
        .expect("valid png");
        assert_eq!(info.width, 32);
        assert_eq!(info.height, 16);
        assert_eq!(info.format, ImageFormat::Png);

        assert!(ImageSecurity::try_inspect(&[], 512, 512 * 512).is_none());
        assert!(ImageSecurity::try_inspect(&ok_png, 0, 1000).is_none());
        assert!(ImageSecurity::try_inspect(&ok_png, 512, 0).is_none());
        assert!(ImageSecurity::try_inspect(&ok_png, 31, 1000).is_none());
        assert!(ImageSecurity::try_inspect(&ok_png, 512, 32 * 16 - 1).is_none());

        // Over MAX_IMAGE_BYTES
        let too_big = vec![0x89u8; ImageSecurity::MAX_IMAGE_BYTES + 1];
        assert!(ImageSecurity::try_inspect(&too_big, 8192, 64_000_000).is_none());

        // Header-first rejection of pixel bombs without decoding
        let bomb_side = fake_png_header(ImageSecurity::MAX_COVER_SIDE + 1, 1);
        assert!(
            ImageSecurity::try_inspect(
                &bomb_side,
                ImageSecurity::MAX_COVER_SIDE,
                ImageSecurity::MAX_COVER_PIXELS
            )
            .is_none()
        );
        let bomb_pixels = fake_png_header(4096, 4096);
        assert!(
            ImageSecurity::try_inspect(
                &bomb_pixels,
                ImageSecurity::MAX_AVATAR_SIDE,
                ImageSecurity::MAX_AVATAR_PIXELS
            )
            .is_none()
        );
        // 4096 x 4096 = 16,777,216 == MAX_COVER_PIXELS passes, 4096 x 4097 exceeds
        let cover_over = fake_png_header(4096, 4097);
        assert!(
            ImageSecurity::try_inspect(
                &cover_over,
                ImageSecurity::MAX_STREAM_SIDE,
                ImageSecurity::MAX_COVER_PIXELS
            )
            .is_none()
        );
        assert!(ImageSecurity::try_inspect(b"not an image", 512, 512 * 512).is_none());
    }

    #[test]
    fn decode_scaled_downscales_premultiplies_and_sanitizes() {
        let mut rgba = Vec::with_capacity(120 * 60 * 4);
        for _ in 0..(120 * 60) {
            rgba.extend_from_slice(&[200, 100, 50, 128]);
        }
        // Inject an ancillary tEXt chunk to verify re-encoding strips metadata.
        let mut png_with_meta = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_with_meta, 120, 60);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.add_text_chunk("Comment".to_string(), "EXIF_OR_SECRET".to_string())
                .unwrap();
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&rgba).unwrap();
        }

        let decoded = ImageSecurity::decode_scaled(
            &png_with_meta,
            ImageSecurity::MAX_AVATAR_SIDE,
            ImageSecurity::MAX_AVATAR_PIXELS,
            Some(60),
        )
        .expect("scaled decode");
        assert_eq!((decoded.width, decoded.height), (60, 30));
        // Alpha premultiplied: ~ (200 * 128 + 127) / 255 = 100
        assert!(decoded.rgba_premul[0] <= decoded.rgba_premul[3]);

        // Never upscales above original width
        let same = ImageSecurity::decode_scaled(
            &png_with_meta,
            ImageSecurity::MAX_AVATAR_SIDE,
            ImageSecurity::MAX_AVATAR_PIXELS,
            Some(500),
        )
        .unwrap();
        assert_eq!((same.width, same.height), (120, 60));

        // Sanitized PNG strips text chunks
        let clean_png = decoded.encode_sanitized_png().expect("re-encode png");
        assert!(
            !clean_png
                .windows(b"EXIF_OR_SECRET".len())
                .any(|w| w == b"EXIF_OR_SECRET")
        );
        let re_info = ImageSecurity::try_inspect(&clean_png, 512, 512 * 512).unwrap();
        assert_eq!((re_info.width, re_info.height), (60, 30));
    }

    #[test]
    fn avatar_and_stream_frame_enforce_limits() {
        let small_png = encode_png(8, 8, &vec![255u8; 8 * 8 * 4]);
        assert!(small_png.len() <= ImageSecurity::MAX_AVATAR_BYTES);
        let b64 = STANDARD.encode(&small_png);
        let av = ImageSecurity::avatar(Some(&b64)).expect("valid avatar");
        assert_eq!((av.width, av.height), (8, 8));

        // Oversized base64 string (> 2 * max_bytes) rejected immediately
        let huge_b64 = "A".repeat(ImageSecurity::MAX_AVATAR_BYTES * 2 + 4);
        assert!(ImageSecurity::avatar(Some(&huge_b64)).is_none());
        assert!(ImageSecurity::avatar(Some("not-base64!!!")).is_none());
        assert!(ImageSecurity::avatar(None).is_none());

        // Local 64x64 avatar allowed with MAX_LOCAL_AVATAR_BYTES
        let mut noisy_64 = Vec::with_capacity(64 * 64 * 4);
        let mut s = 0x1234_5678_9ABC_DEF0u64;
        for _ in 0..(64 * 64) {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            noisy_64.extend_from_slice(&[(s & 0xFF) as u8, ((s >> 8) & 0xFF) as u8, ((s >> 16) & 0xFF) as u8, 255]);
        }
        let local_png = encode_png(64, 64, &noisy_64);
        assert!(local_png.len() > ImageSecurity::MAX_AVATAR_BYTES);
        assert!(local_png.len() <= ImageSecurity::MAX_LOCAL_AVATAR_BYTES);
        let local_b64 = STANDARD.encode(&local_png);
        assert!(ImageSecurity::avatar(Some(&local_b64)).is_none());
        let local_av = ImageSecurity::avatar_with_limit(
            Some(&local_b64),
            ImageSecurity::MAX_LOCAL_AVATAR_BYTES,
        )
        .expect("local avatar succeeds");
        assert_eq!((local_av.width, local_av.height), (64, 64));

        // Stream frame limits
        let frame = ImageSecurity::stream_frame(Some(&small_png)).expect("valid stream frame");
        assert_eq!((frame.width, frame.height), (8, 8));
        assert!(ImageSecurity::stream_frame(None).is_none());
        let over_stream = vec![0x89u8; ImageSecurity::MAX_STREAM_BYTES + 1];
        assert!(ImageSecurity::stream_frame(Some(&over_stream)).is_none());
        let bad_dims = fake_png_header(ImageSecurity::MAX_STREAM_SIDE + 1, 16);
        assert!(ImageSecurity::stream_frame(Some(&bad_dims)).is_none());
    }
}
