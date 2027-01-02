//! `holm-media`: pictures of streams and calls. Package 2.6 of `docs/waves.md` adds the picture check of
//! `formats-streams.md` 6.3: the JPEG size is read from the header before any pixel memory is taken.

/// Who reads the picture (6.3 table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Receiver {
    StreamViewer,
    CallSide,
}

impl Receiver {
    /// Largest side and largest pixel count.
    pub const fn limits(self) -> (u32, u64) {
        match self {
            Receiver::StreamViewer => (2560, 4_194_304),
            Receiver::CallSide => (4096, 33_554_432),
        }
    }
}

/// Why a picture is skipped. Skipping is never an error (6.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    NotJpeg,
    Damaged,
    TooLarge,
}

/// Width and height from a JPEG header: the first start-of-frame segment. Reads no pixels.
pub fn jpeg_size(data: &[u8]) -> Result<(u32, u32), Skip> {
    if data.len() < 2 || data[0] != 0xFF || data[1] != 0xD8 {
        return Err(Skip::NotJpeg);
    }
    let mut i = 2;
    loop {
        // Fill bytes 0xFF may repeat before a marker.
        while data.get(i) == Some(&0xFF) && data.get(i + 1) == Some(&0xFF) {
            i += 1;
        }
        let (Some(&0xFF), Some(&marker)) = (data.get(i), data.get(i + 1)) else {
            return Err(Skip::Damaged);
        };
        i += 2;
        match marker {
            0xD8 | 0x01 | 0xD0..=0xD7 => continue,
            0xD9 | 0xDA => return Err(Skip::Damaged),
            _ => {}
        }
        let len = match (data.get(i), data.get(i + 1)) {
            (Some(&a), Some(&b)) => usize::from(a) << 8 | usize::from(b),
            _ => return Err(Skip::Damaged),
        };
        if len < 2 || i + len > data.len() {
            return Err(Skip::Damaged);
        }
        let is_sof = matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
        if is_sof {
            if len < 7 {
                return Err(Skip::Damaged);
            }
            let h = u32::from(data[i + 3]) << 8 | u32::from(data[i + 4]);
            let w = u32::from(data[i + 5]) << 8 | u32::from(data[i + 6]);
            if w == 0 || h == 0 {
                return Err(Skip::Damaged);
            }
            return Ok((w, h));
        }
        i += len;
    }
}

/// The check of 6.3 before decoding: JPEG only, header size within the receiver's limits.
pub fn check_picture(payload: &[u8], receiver: Receiver) -> Result<(u32, u32), Skip> {
    let (w, h) = jpeg_size(payload)?;
    let (side, pixels) = receiver.limits();
    if w > side || h > side || u64::from(w) * u64::from(h) > pixels {
        return Err(Skip::TooLarge);
    }
    Ok((w, h))
}

/// A decoded picture: top-down BGRA, four bytes a pixel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bgra {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Decodes a received picture (6.3): the header check first, so no pixel memory is taken for a picture over the
/// receiver's limits; a picture that does not decode, or decodes to another size than its header said, is skipped.
pub fn decode_picture(payload: &[u8], receiver: Receiver) -> Result<Bgra, Skip> {
    use zune_jpeg::zune_core::{
        bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions,
    };
    let (width, height) = check_picture(payload, receiver)?;
    let (side, _) = receiver.limits();
    let options = DecoderOptions::default()
        .set_max_width(side as usize)
        .set_max_height(side as usize)
        .jpeg_set_out_colorspace(ColorSpace::BGRA);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(payload), options);
    let pixels = decoder.decode().map_err(|_| Skip::Damaged)?;
    if pixels.len() as u64 != u64::from(width) * u64::from(height) * 4 {
        return Err(Skip::Damaged);
    }
    Ok(Bgra {
        width,
        height,
        pixels,
    })
}

/// G.5: an encoded stream picture of this many bytes or more is not sent.
pub const MAX_FRAME_BYTES: usize = 1_048_576;

/// Encodes a taken picture as baseline JPEG at `quality` (clamped to 1..100), the encoder of D1 (`jpeg-encoder`).
pub fn encode_picture(picture: &Bgra, quality: i32) -> Result<Vec<u8>, Skip> {
    let (Ok(w), Ok(h)) = (u16::try_from(picture.width), u16::try_from(picture.height)) else {
        return Err(Skip::TooLarge);
    };
    if picture.pixels.len() as u64 != u64::from(w) * u64::from(h) * 4 {
        return Err(Skip::Damaged);
    }
    let mut out = Vec::new();
    let q = quality.clamp(1, 100) as u8;
    jpeg_encoder::Encoder::new(&mut out, q)
        .encode(&picture.pixels, w, h, jpeg_encoder::ColorType::Bgra)
        .map_err(|_| Skip::Damaged)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A header-only baseline JPEG: SOI, APP0, SOF0 with the given size, EOI.
    fn jpeg(w: u16, h: u16) -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46];
        v.extend([0xFF, 0xC0, 0x00, 0x11, 8]);
        v.extend(h.to_be_bytes());
        v.extend(w.to_be_bytes());
        v.extend([3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
        v.extend([0xFF, 0xD9]);
        v
    }

    #[test]
    fn x26_x27_stream_limits() {
        let r = Receiver::StreamViewer;
        assert_eq!(check_picture(&jpeg(2561, 1), r), Err(Skip::TooLarge));
        assert_eq!(check_picture(&jpeg(2049, 2048), r), Err(Skip::TooLarge));
        assert_eq!(check_picture(&jpeg(2048, 2048), r), Ok((2048, 2048)));
    }

    #[test]
    fn x28_call_limit() {
        assert_eq!(
            check_picture(&jpeg(4097, 1), Receiver::CallSide),
            Err(Skip::TooLarge)
        );
        assert_eq!(
            check_picture(&jpeg(4096, 4096), Receiver::CallSide),
            Ok((4096, 4096))
        );
    }

    #[test]
    fn x29_png_and_damaged_skipped() {
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0];
        for r in [Receiver::StreamViewer, Receiver::CallSide] {
            assert_eq!(check_picture(&png, r), Err(Skip::NotJpeg));
        }
        assert_eq!(jpeg_size(&[0xFF, 0xD8, 0xFF, 0xD9]), Err(Skip::Damaged));
        let mut cut = jpeg(10, 10);
        cut.truncate(12);
        assert_eq!(jpeg_size(&cut), Err(Skip::Damaged));
        assert_eq!(jpeg_size(&[]), Err(Skip::NotJpeg));
    }

    // Written once by jpeg-encoder 0.7.1 (quality 75, 4:2:0) from 64x48 of BGRA (200, 100, 50, 255), and 2600x8
    // black at quality 50; the encoder waits for an L1 row (docs/findings-pkg-2-6.md).
    const PLAIN: &[u8] = include_bytes!("../tests/data/plain-64x48.jpg");
    const WIDE: &[u8] = include_bytes!("../tests/data/wide-2600x8.jpg");

    #[test]
    fn decode_keeps_size_and_colour() {
        let (w, h) = (64u32, 48u32);
        let px: Vec<u8> = (0..w * h).flat_map(|_| [200u8, 100, 50, 255]).collect();
        let jpeg = PLAIN;
        assert_eq!(jpeg_size(jpeg), Ok((w, h)));
        // Baseline start-of-frame, three components, luma 2x2 (4:2:0).
        let sof = jpeg.windows(2).position(|m| m == [0xFF, 0xC0]).unwrap();
        assert_eq!(jpeg[sof + 9], 3);
        assert_eq!(jpeg[sof + 11], 0x22);
        let back = decode_picture(jpeg, Receiver::CallSide).unwrap();
        assert_eq!(
            (back.width, back.height, back.pixels.len()),
            (w, h, px.len())
        );
        for (a, b) in back.pixels.iter().zip(&px) {
            assert!(a.abs_diff(*b) <= 8, "{a} vs {b}");
        }
    }

    #[test]
    fn decode_skips_over_limit_and_truncated() {
        assert_eq!(
            decode_picture(WIDE, Receiver::StreamViewer),
            Err(Skip::TooLarge)
        );
        let wide = decode_picture(WIDE, Receiver::CallSide).unwrap();
        assert_eq!((wide.width, wide.height), (2600, 8));
        assert!(decode_picture(&PLAIN[..PLAIN.len() / 2], Receiver::CallSide).is_err());
    }

    #[test]
    fn encode_round_trip_keeps_size_and_colour() {
        let (w, h) = (64u32, 48u32);
        let mut pixels = Vec::new();
        for _ in 0..w * h {
            pixels.extend([200, 100, 50, 255]);
        }
        let p = Bgra {
            width: w,
            height: h,
            pixels,
        };
        let jpeg = encode_picture(&p, 60).unwrap();
        assert!(jpeg.len() < MAX_FRAME_BYTES);
        assert_eq!(check_picture(&jpeg, Receiver::StreamViewer), Ok((w, h)));
        let back = decode_picture(&jpeg, Receiver::StreamViewer).unwrap();
        assert_eq!((back.width, back.height), (w, h));
        for (a, b) in back.pixels[..3].iter().zip([200u8, 100, 50]) {
            assert!(a.abs_diff(b) <= 4, "{a} vs {b}");
        }
        // Lower quality, smaller file; wrong buffer length is refused.
        assert!(encode_picture(&p, 30).unwrap().len() <= encode_picture(&p, 75).unwrap().len());
        let bad = Bgra {
            width: w,
            height: h,
            pixels: vec![0; 3],
        };
        assert_eq!(encode_picture(&bad, 60), Err(Skip::Damaged));
    }
}
