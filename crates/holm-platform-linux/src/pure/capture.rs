//! Picture rules: screen crop (C.2), wanted area (C.4), stream size (`formats-streams.md` 6.1), camera (C.5).

/// A box in desktop device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Box2 {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// What to do with a picture from the portal, `spectacle` or `gnome-screenshot` (C.2).
#[derive(Debug, PartialEq, Eq)]
pub enum Crop {
    /// The screen's own picture: kept as it is.
    Keep,
    /// All screens: cut this area (in picture pixels) out, not scaled down.
    Cut(Box2),
    /// The area cannot be right: try the next way.
    Next,
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.01 * b.abs()
}

/// C.2: `screen` and `desktop` in device pixels, the picture `pw × ph`.
pub fn crop(pw: u32, ph: u32, screen: Box2, desktop: Box2) -> Crop {
    let (pw, ph) = (pw as f64, ph as f64);
    let s_ratio = screen.w as f64 / screen.h as f64;
    let d_ratio = desktop.w as f64 / desktop.h as f64;
    if near(pw / ph, s_ratio)
        && pw >= screen.w as f64
        && ph >= screen.h as f64
        && !near(d_ratio, s_ratio)
    {
        return Crop::Keep;
    }
    let f = pw / desktop.w as f64;
    if !near(ph, desktop.h as f64 * f) {
        return Crop::Next;
    }
    Crop::Cut(Box2 {
        x: ((screen.x - desktop.x) as f64 * f).round() as i32,
        y: ((screen.y - desktop.y) as f64 * f).round() as i32,
        w: (screen.w as f64 * f).round() as i32,
        h: (screen.h as f64 * f).round() as i32,
    })
}

/// C.2: the area `b` cut out of a top-down BGRA picture `w × h`, not scaled; outside the picture is black.
pub fn cut(bgra: &[u8], w: u32, h: u32, b: Box2) -> Vec<u8> {
    let (bw, bh) = (b.w.max(0) as usize, b.h.max(0) as usize);
    let mut out = [0u8, 0, 0, 255].repeat(bw * bh);
    for y in 0..bh {
        let sy = b.y + y as i32;
        if sy < 0 || sy >= h as i32 {
            continue;
        }
        for x in 0..bw {
            let sx = b.x + x as i32;
            if sx >= 0 && sx < w as i32 {
                let s = (sy as usize * w as usize + sx as usize) * 4;
                out[(y * bw + x) * 4..][..4].copy_from_slice(&bgra[s..s + 4]);
            }
        }
    }
    out
}

/// `scale` of C.2: the picture's pixels per view unit.
pub fn picture_scale(picture_w: u32, screen_w: i32, screen_scale: f64) -> f64 {
    picture_w as f64 / (screen_w as f64 / screen_scale)
}

/// The limits of *Limits* on a picture's size, checked on the PNG header before decoding.
pub fn picture_size_ok(bytes: usize, w: u32, h: u32) -> bool {
    bytes <= 32 * 1024 * 1024
        && (1..=16384).contains(&w)
        && (1..=16384).contains(&h)
        && w as u64 * h as u64 <= 64_000_000
}

/// Width and height from a PNG header (signature and `IHDR`), none if it is no PNG.
pub fn png_size(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < 24 || &b[..8] != b"\x89PNG\r\n\x1a\n" || &b[12..16] != b"IHDR" {
        return None;
    }
    let n = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    Some((n(16), n(20)))
}

/// C.4: a wanted area intersected with the screen (screen-relative); none if nothing is left.
pub fn clamp(area: Box2, screen_w: i32, screen_h: i32) -> Option<Box2> {
    let (x0, y0) = (area.x.max(0), area.y.max(0));
    let (x1, y1) = (
        (area.x + area.w).min(screen_w),
        (area.y + area.h).min(screen_h),
    );
    (x1 > x0 && y1 > y0).then_some(Box2 {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    })
}

/// Stream size of `formats-streams.md` 6.1: at most 1280 on the longer side, never enlarged, halves to even.
pub fn stream_size(w: u32, h: u32) -> (u32, u32) {
    let scale = (1280.0 / w.max(h) as f64).min(1.0);
    let r = |v: u32| ((v as f64 * scale).round_ties_even() as u32).max(1);
    (r(w), r(h))
}

/// Pointer drawing factor of C.4: `max(scale, 12/32)`; a pointer picture empty or above 256 × 256 is skipped.
pub fn pointer_factor(scale: f64) -> f64 {
    scale.max(12.0 / 32.0)
}
pub fn pointer_ok(w: u32, h: u32) -> bool {
    (1..=256).contains(&w) && (1..=256).contains(&h)
}

/// The camera size of C.5: the largest listed size that fits 640 × 480, else the smallest; none listed: 640 × 480.
pub fn camera_size(listed: &[(i32, i32)]) -> (u32, u32) {
    let ok: Vec<(u32, u32)> = listed
        .iter()
        .filter(|(w, h)| *w > 0 && *h > 0)
        .map(|&(w, h)| (w as u32, h as u32))
        .collect();
    let area = |s: &(u32, u32)| s.0 as u64 * s.1 as u64;
    ok.iter()
        .filter(|s| s.0 <= 640 && s.1 <= 480)
        .max_by_key(|s| area(s))
        .or_else(|| ok.iter().min_by_key(|s| area(s)))
        .copied()
        .unwrap_or((640, 480))
}

/// A camera picture wider than 4096 is refused (C.5).
pub fn camera_width_ok(w: u32) -> bool {
    w <= 4096
}

/// YUYV (BT.601 limited range) to top-down BGRA, rows read by `bytesperline` (never less than width × 2) (C.5).
pub fn yuyv_to_bgra(src: &[u8], w: u32, h: u32, bytesperline: u32) -> Option<Vec<u8>> {
    let (w, h) = (w as usize, h as usize);
    let stride = (bytesperline as usize).max(w * 2);
    if w % 2 != 0 || src.len() < stride * h.saturating_sub(1) + w * 2 {
        return None;
    }
    let mut out = Vec::with_capacity(w * h * 4);
    let px = |y: i32, d: i32, e: i32, out: &mut Vec<u8>| {
        let c = 298 * (y - 16);
        let cl = |v: i32| (v >> 8).clamp(0, 255) as u8;
        out.extend_from_slice(&[
            cl(c + 516 * d + 128),
            cl(c - 100 * d - 208 * e + 128),
            cl(c + 409 * e + 128),
            255,
        ]);
    };
    for row in 0..h {
        let r = &src[row * stride..row * stride + w * 2];
        for q in r.as_chunks::<4>().0 {
            let (d, e) = (q[1] as i32 - 128, q[3] as i32 - 128);
            px(q[0] as i32, d, e, &mut out);
            px(q[2] as i32, d, e, &mut out);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn b(x: i32, y: i32, w: i32, h: i32) -> Box2 {
        Box2 { x, y, w, h }
    }

    #[test]
    fn two_screen_crop() {
        let desk = b(0, 0, 3840, 1080);
        let right = b(1920, 0, 1920, 1080);
        assert_eq!(crop(1920, 1080, right, desk), Crop::Keep);
        assert_eq!(
            crop(3840, 1080, right, desk),
            Crop::Cut(b(1920, 0, 1920, 1080))
        );
        assert_eq!(
            crop(7680, 2160, right, desk),
            Crop::Cut(b(3840, 0, 3840, 2160))
        );
        assert_eq!(crop(3840, 1500, right, desk), Crop::Next);
        // One screen alone: desktop ratio equals the screen's, so the picture is all screens = the screen.
        let one = b(0, 0, 1920, 1080);
        assert_eq!(crop(1920, 1080, one, one), Crop::Cut(one));
        assert!((picture_scale(3840, 3840, 2.0) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn limits_on_header() {
        let mut h = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        h.extend_from_slice(&16385u32.to_be_bytes());
        h.extend_from_slice(&10u32.to_be_bytes());
        let (w, hh) = png_size(&h).unwrap();
        assert!(!picture_size_ok(h.len(), w, hh));
        assert!(picture_size_ok(100, 8000, 8000) && !picture_size_ok(100, 9000, 9000));
        assert_eq!(png_size(b"GIF89a.................."), None);
    }

    #[test]
    fn clamp_and_stream_size() {
        assert_eq!(
            clamp(b(-10, 20, 200, 100), 1920, 1080),
            Some(b(0, 20, 190, 100))
        );
        assert_eq!(clamp(b(2000, 0, 10, 10), 1920, 1080), None);
        assert_eq!(stream_size(2560, 1440), (1280, 720));
        assert_eq!(stream_size(1024, 768), (1024, 768));
        assert_eq!(stream_size(5120, 1440), (1280, 360));
        assert_eq!(stream_size(1366, 768), (1280, 720));
        assert_eq!(stream_size(2560, 1441), (1280, 720));
        assert_eq!(pointer_factor(0.25), 0.375);
        assert!(pointer_ok(32, 32) && !pointer_ok(0, 5) && !pointer_ok(257, 2));
    }

    #[test]
    fn camera_size_rule() {
        assert_eq!(
            camera_size(&[(1280, 720), (640, 480), (320, 240)]),
            (640, 480)
        );
        assert_eq!(camera_size(&[(1920, 1080), (1280, 720)]), (1280, 720));
        assert_eq!(camera_size(&[(0, 0), (-1, 5)]), (640, 480));
        assert_eq!(camera_size(&[(352, 288), (800, 600)]), (352, 288));
        assert!(camera_width_ok(4096) && !camera_width_ok(4097));
    }

    #[test]
    fn padded_rows_and_colours() {
        // 2 × 2, stride 8 (4 padding bytes): white-ish and black, U = V = 128.
        let src = [235, 128, 16, 128, 9, 9, 9, 9, 16, 128, 235, 128, 9, 9, 9, 9];
        let out = yuyv_to_bgra(&src, 2, 2, 8).unwrap();
        assert_eq!(&out[..8], &[255, 255, 255, 255, 0, 0, 0, 255]);
        assert_eq!(&out[8..], &[0, 0, 0, 255, 255, 255, 255, 255]);
        // bytesperline below width × 2 is raised to width × 2.
        assert_eq!(yuyv_to_bgra(&src[..8], 2, 2, 1).unwrap().len(), 16);
        assert_eq!(yuyv_to_bgra(&src[..3], 2, 2, 4), None);
    }

    #[test]
    fn lnx_027_cut_keeps_pixels_and_blacks_outside() {
        // 2 × 2: red, green / blue, white.
        let p = [
            0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 255, 255, 255, 255,
        ];
        let b = |x, y, w, h| Box2 { x, y, w, h };
        assert_eq!(
            cut(&p, 2, 2, b(1, 0, 1, 2)),
            [0, 255, 0, 255, 255, 255, 255, 255]
        );
        assert_eq!(
            cut(&p, 2, 2, b(1, 1, 2, 1)),
            [255, 255, 255, 255, 0, 0, 0, 255]
        );
        assert_eq!(cut(&p, 2, 2, b(-1, 0, 1, 1)), [0, 0, 0, 255]);
    }
}
