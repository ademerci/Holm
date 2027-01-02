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
}
