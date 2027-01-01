//! C.2 (the X11 way) and C.4 of `platform-linux.md`: `GetImage` of one screen, and the stream picture with the pointer.

use super::*;
use crate::pure::capture;

impl X {
    fn screen(&self, id: &ScreenId) -> Option<Screen> {
        self.screens().into_iter().find(|s| &s.id == id)
    }

    /// `GetImage` of a root rectangle as top-down BGRA, alpha 255.
    // shortcut: plain GetImage, not MIT-SHM; take SHM when grabbing shows up in the footprint measurements.
    fn image(&self, r: Rect) -> Option<Picture> {
        let (w, h) = (u16::try_from(r.width).ok()?, u16::try_from(r.height).ok()?);
        if w == 0 || h == 0 {
            return None;
        }
        let setup = self.conn.setup();
        let reply = self
            .conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                self.root,
                r.x as i16,
                r.y as i16,
                w,
                h,
                !0,
            )
            .ok()?
            .reply();
        self.wake();
        let reply = reply.ok()?;
        let bpp = setup
            .pixmap_formats
            .iter()
            .find(|f| f.depth == reply.depth)?
            .bits_per_pixel;
        // Only the 32-bit little-endian layout (blue first) of every common X server; others read as a failed grab.
        if bpp != 32 || setup.image_byte_order != ImageOrder::LSB_FIRST {
            return None;
        }
        let mut bgra = reply.data;
        if bgra.len() != w as usize * h as usize * 4 {
            return None;
        }
        bgra.as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|p| p[3] = 255);
        Some(Picture {
            width: w as u32,
            height: h as u32,
            bgra,
        })
    }

    /// C.2 on X11: the whole screen, its rectangle in device pixels and the picture's pixels per view unit.
    pub fn grab_screen(&self, id: &ScreenId) -> Option<(Picture, Rect, f32)> {
        let s = self.screen(id)?;
        let r = Rect {
            x: s.x,
            y: s.y,
            width: s.width,
            height: s.height,
        };
        let p = self.image(r)?;
        let scale = capture::picture_scale(p.width, s.width, s.scaling) as f32;
        Some((p, r, scale))
    }

    /// C.4: the screen scaled to the stream size, with the pointer drawn on it.
    pub fn grab_frame(&self, id: &ScreenId) -> Option<Picture> {
        let s = self.screen(id)?;
        let full = self.image(Rect {
            x: s.x,
            y: s.y,
            width: s.width,
            height: s.height,
        })?;
        let (w, h) = capture::stream_size(full.width, full.height);
        let mut p = shrink(&full, w, h);
        if self.found.xfixes {
            let c = xfixes::get_cursor_image(&self.conn).ok().map(|c| c.reply());
            self.wake();
            if let Some(Ok(c)) = c {
                let f = capture::pointer_factor(w as f64 / full.width as f64);
                let k = w as f64 / full.width as f64;
                let at = (
                    ((c.x as i32 - c.xhot as i32 - s.x) as f64 * k) as i32,
                    ((c.y as i32 - c.yhot as i32 - s.y) as f64 * k) as i32,
                );
                draw_pointer(
                    &mut p,
                    &c.cursor_image,
                    c.width as u32,
                    c.height as u32,
                    at,
                    f,
                );
            }
        }
        Some(p)
    }
}

/// Box average down to `w` × `h` (never enlarges: the stream size is at most the picture's).
fn shrink(src: &Picture, w: u32, h: u32) -> Picture {
    if (w, h) == (src.width, src.height) {
        return src.clone();
    }
    let mut out = vec![0u8; w as usize * h as usize * 4];
    for y in 0..h {
        let (y0, y1) = span(y, h, src.height);
        for x in 0..w {
            let (x0, x1) = span(x, w, src.width);
            let mut sum = [0u32; 4];
            for sy in y0..y1 {
                let row = sy as usize * src.width as usize * 4;
                for sx in x0..x1 {
                    let i = row + sx as usize * 4;
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += src.bgra[i + c] as u32;
                    }
                }
            }
            let n = (y1 - y0) * (x1 - x0);
            let o = (y as usize * w as usize + x as usize) * 4;
            for c in 0..4 {
                out[o + c] = ((sum[c] + n / 2) / n) as u8;
            }
        }
    }
    Picture {
        width: w,
        height: h,
        bgra: out,
    }
}

fn span(i: u32, n: u32, src: u32) -> (u32, u32) {
    let a = (i as u64 * src as u64 / n as u64) as u32;
    let b = ((i as u64 + 1) * src as u64 / n as u64) as u32;
    (a, b.max(a + 1).min(src))
}

/// The XFixes pointer (premultiplied ARGB words) drawn over `p` at `at` with factor `f`; skipped if broken, empty or
/// above 256 × 256 (C.4).
fn draw_pointer(p: &mut Picture, img: &[u32], cw: u32, ch: u32, at: (i32, i32), f: f64) {
    if !capture::pointer_ok(cw, ch) || img.len() != (cw * ch) as usize {
        return;
    }
    let (dw, dh) = (
        ((cw as f64 * f).round() as i32).max(1),
        ((ch as f64 * f).round() as i32).max(1),
    );
    for dy in 0..dh {
        for dx in 0..dw {
            let (x, y) = (at.0 + dx, at.1 + dy);
            if x < 0 || y < 0 || x >= p.width as i32 || y >= p.height as i32 {
                continue;
            }
            let sx = ((dx as f64 / f) as u32).min(cw - 1);
            let sy = ((dy as f64 / f) as u32).min(ch - 1);
            let v = img[(sy * cw + sx) as usize];
            let a = v >> 24;
            let src = [v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff];
            let o = (y as usize * p.width as usize + x as usize) * 4;
            for c in 0..3 {
                let d = p.bgra[o + c] as u32;
                p.bgra[o + c] = (src[c] + d * (255 - a) / 255).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrink_averages_and_keeps_size() {
        let src = Picture {
            width: 2,
            height: 1,
            bgra: vec![0, 0, 0, 255, 200, 100, 50, 255],
        };
        assert_eq!(shrink(&src, 2, 1), src);
        assert_eq!(shrink(&src, 1, 1).bgra, vec![100, 50, 25, 255]);
    }

    #[test]
    fn pointer_drawn_clipped_and_refused() {
        let mut p = Picture {
            width: 4,
            height: 4,
            bgra: vec![10; 64],
        };
        // One opaque red pixel at (-1, -1) doubled: only (0, 0) is inside.
        draw_pointer(&mut p, &[0xffff_0000], 1, 1, (-1, -1), 2.0);
        assert_eq!(&p.bgra[0..4], &[0, 0, 255, 10]);
        assert_eq!(&p.bgra[4..8], &[10, 10, 10, 10]);
        let before = p.clone();
        draw_pointer(&mut p, &[], 0, 0, (0, 0), 1.0);
        draw_pointer(&mut p, &[0; 257], 257, 1, (0, 0), 1.0);
        draw_pointer(&mut p, &[0; 3], 2, 2, (0, 0), 1.0);
        assert_eq!(p, before, "empty, too wide and broken pointers are skipped");
    }
}
