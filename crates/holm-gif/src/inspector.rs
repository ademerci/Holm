use holm_core::security::SecurityGuards;

/// Result of inspecting and optionally repairing/truncating a GIF stream.
pub type InspectResult<'a> = holm_core::security::GifInspectionResult<'a>;

/// Safe block-by-block GIF87a/GIF89a structural inspector and stream trimmer.
///
/// Enforces hard upper bounds on dimensions (`MAX_SIDE`), frame count (`MAX_FRAMES`),
/// and cumulative pixel work (`MAX_WORK`), repairing truncated or over-limit streams
/// cleanly at the last complete frame with a `0x3B` trailer. The walk itself lives in
/// [`SecurityGuards::inspect_gif`].
pub struct GifInspector;

impl GifInspector {
    pub const MAX_SIDE: u16 = SecurityGuards::GIF_MAX_SIDE;
    pub const MAX_FRAMES: usize = SecurityGuards::GIF_MAX_FRAMES;
    pub const MAX_WORK: u64 = SecurityGuards::GIF_MAX_WORK;

    /// Returns true if `data` starts with a `GIF87a` or `GIF89a` header.
    pub fn is_gif(data: &[u8]) -> bool {
        SecurityGuards::is_gif_header(data)
    }

    /// Walks the GIF block structure and returns normalized dimensions, valid frame
    /// count, and either a zero-copy borrow of `data` or a repaired `0x3B`-terminated copy.
    pub fn check(data: &[u8]) -> Option<InspectResult<'_>> {
        SecurityGuards::inspect_gif(data)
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

        // 0x0 LSD, frame at (1008, 1008) 16x16 -> reaches exactly 1024x1024
        gif[20] = 0xF0;
        gif[21] = 0x03; // left = 1008
        gif[22] = 0xF0;
        gif[23] = 0x03; // top = 1008
        let res = GifInspector::check(&gif).unwrap();
        assert_eq!((res.width, res.height, res.frames), (1024, 1024, 1));

        // One pixel further leaves the limit: no longer clamped, the frame is refused
        gif[20] = 0xF1; // left = 1009
        assert!(GifInspector::check(&gif).is_none());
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
