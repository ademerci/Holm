use std::borrow::Cow;

/// Result of inspecting and optionally repairing/truncating a GIF stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectResult<'a> {
    pub width: u16,
    pub height: u16,
    pub frames: usize,
    pub data: Cow<'a, [u8]>,
}

/// Safe block-by-block GIF87a/GIF89a structural inspector and stream trimmer.
///
/// Enforces hard upper bounds on dimensions (`MAX_SIDE`), frame count (`MAX_FRAMES`),
/// and cumulative pixel work (`MAX_WORK`), repairing truncated or over-limit streams
/// cleanly at the last complete frame with a `0x3B` trailer.
pub struct GifInspector;

impl GifInspector {
    pub const MAX_SIDE: u16 = 2048;
    pub const MAX_FRAMES: usize = 1000;
    pub const MAX_WORK: u64 = 120_000_000;

    /// Returns true if `data` starts with a `GIF87a` or `GIF89a` header.
    pub fn is_gif(data: &[u8]) -> bool {
        data.len() >= 6 && (&data[..6] == b"GIF87a" || &data[..6] == b"GIF89a")
    }

    /// Walks the GIF block structure and returns normalized dimensions, valid frame
    /// count, and either a zero-copy borrow of `data` or a repaired `0x3B`-terminated copy.
    pub fn check(data: &[u8]) -> Option<InspectResult<'_>> {
        if !Self::is_gif(data) || data.len() < 13 {
            return None;
        }

        let mut width = u16::from_le_bytes([data[6], data[7]]);
        let mut height = u16::from_le_bytes([data[8], data[9]]);
        let packed = data[10];

        let mut at: usize = 13;
        if (packed & 0x80) != 0 {
            at = at.checked_add(3usize << ((packed & 7) + 1))?;
        }
        if at > data.len() {
            return None;
        }

        let mut frames: usize = 0;
        let mut good_end: Option<usize> = None;
        let mut max_right: u16 = 0;
        let mut max_bottom: u16 = 0;
        let mut clean = false;

        while at < data.len() && frames < Self::MAX_FRAMES {
            let block = data[at];
            if block == 0x3B {
                clean = true;
                break;
            }
            if block == 0x21 {
                if at + 2 > data.len() {
                    break;
                }
                let Some(next) = skip_sub_blocks(data, at + 2) else {
                    break;
                };
                at = next;
                continue;
            }
            if block != 0x2C || at + 10 > data.len() {
                break;
            }

            let left = u16::from_le_bytes([data[at + 1], data[at + 2]]);
            let top = u16::from_le_bytes([data[at + 3], data[at + 4]]);
            let w = u16::from_le_bytes([data[at + 5], data[at + 6]]);
            let h = u16::from_le_bytes([data[at + 7], data[at + 8]]);
            let local = data[at + 9];

            if w == 0 || h == 0 || w > Self::MAX_SIDE || h > Self::MAX_SIDE {
                break;
            }

            at += 10;
            if (local & 0x80) != 0 {
                at = at.saturating_add(3usize << ((local & 7) + 1));
            }
            if at >= data.len() {
                break;
            }

            let code_size = data[at];
            if !(1..=11).contains(&code_size) {
                break;
            }

            let Some(end) = skip_sub_blocks(data, at + 1) else {
                break;
            };
            at = end;
            frames += 1;
            good_end = Some(at);

            max_right = max_right.max(left.saturating_add(w).min(Self::MAX_SIDE));
            max_bottom = max_bottom.max(top.saturating_add(h).min(Self::MAX_SIDE));
            if width == 0 || height == 0 {
                width = max_right;
                height = max_bottom;
            }

            let work = (frames as u64) * (width.max(1) as u64) * (height.max(1) as u64);
            if work >= Self::MAX_WORK {
                break;
            }
        }

        let good_end = good_end?;
        if frames == 0 || width == 0 || height == 0 || width > Self::MAX_SIDE || height > Self::MAX_SIDE
        {
            return None;
        }

        if clean && at == good_end && frames < Self::MAX_FRAMES {
            return Some(InspectResult {
                width,
                height,
                frames,
                data: Cow::Borrowed(data),
            });
        }

        let mut trimmed = Vec::with_capacity(good_end + 1);
        trimmed.extend_from_slice(&data[..good_end]);
        trimmed.push(0x3B);
        Some(InspectResult {
            width,
            height,
            frames,
            data: Cow::Owned(trimmed),
        })
    }
}

fn skip_sub_blocks(data: &[u8], mut at: usize) -> Option<usize> {
    loop {
        if at >= data.len() {
            return None;
        }
        let size = data[at] as usize;
        at = at.checked_add(1 + size)?;
        if size == 0 {
            return Some(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::GifInspector;

    fn minimal_1x1_gif89a() -> Vec<u8> {
        vec![
            b'G', b'I', b'F', b'8', b'9', b'a', // header
            1, 0, 1, 0, // 1x1
            0x80, 0x00, 0x00, // GCT 2 colors
            0, 0, 0, 255, 255, 255, // colors
            0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0x00, // image desc
            0x02, 0x02, 0x44, 0x01, 0x00, // LZW
            0x3B, // trailer
        ]
    }

    #[test]
    fn zero_lsd_dimensions_fall_back_to_frame_bounds_and_clamp() {
        // 0x0 LSD, frame at (0,0) 16x16
        let mut gif = vec![
            b'G', b'I', b'F', b'8', b'9', b'a', 0, 0, 0, 0, 0x80, 0, 0, 0, 0, 0, 255, 255, 255,
            0x2C, 0, 0, 0, 0, 16, 0, 16, 0, 0, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3B,
        ];
        let res = GifInspector::check(&gif).unwrap();
        assert_eq!((res.width, res.height, res.frames), (16, 16, 1));
        assert!(matches!(res.data, Cow::Borrowed(_)));

        // 0x0 LSD, frame at (2040, 2040) 16x16 -> clamped to 2048x2048
        gif[20] = 0xF8;
        gif[21] = 0x07; // left = 2040
        gif[22] = 0xF8;
        gif[23] = 0x07; // top = 2040
        let res = GifInspector::check(&gif).unwrap();
        assert_eq!((res.width, res.height, res.frames), (2048, 2048, 1));
    }

    #[test]
    fn rejects_invalid_code_sizes_and_dimensions() {
        let mut bad_cs0 = minimal_1x1_gif89a();
        bad_cs0[29] = 0;
        assert!(GifInspector::check(&bad_cs0).is_none());

        let mut bad_cs12 = minimal_1x1_gif89a();
        bad_cs12[29] = 12;
        assert!(GifInspector::check(&bad_cs12).is_none());

        let mut ok_cs1 = minimal_1x1_gif89a();
        ok_cs1[29] = 1;
        assert!(GifInspector::check(&ok_cs1).is_some());

        let mut ok_cs11 = minimal_1x1_gif89a();
        ok_cs11[29] = 11;
        assert!(GifInspector::check(&ok_cs11).is_some());

        // Frame w=0 rejected
        let mut zero_frame = minimal_1x1_gif89a();
        zero_frame[24] = 0;
        assert!(GifInspector::check(&zero_frame).is_none());

        // Frame w=2049 rejected
        let mut wide_frame = minimal_1x1_gif89a();
        wide_frame[24] = 0x01;
        wide_frame[25] = 0x08;
        assert!(GifInspector::check(&wide_frame).is_none());
    }

    #[test]
    fn trims_trailing_incomplete_extension_cleanly() {
        let mut gif = minimal_1x1_gif89a();
        gif.pop(); // remove 0x3B
        gif.extend_from_slice(&[0x21, 0xFE, 0x05, b'h', b'i']); // incomplete comment
        let res = GifInspector::check(&gif).unwrap();
        assert_eq!(res.frames, 1);
        assert!(matches!(res.data, Cow::Owned(_)));
        assert_eq!(res.data.last(), Some(&0x3B));
    }
}
