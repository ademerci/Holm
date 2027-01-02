//! C.2 presenter, the pixel half: one bitmap of the box's size, premultiplied BGRA top-down. The changed rectangles of
//! the UI's buffer are copied in, what lay in the last buffer and not in this one is cleared, and alpha 0 becomes 1
//! inside the last `SetHitRect` rectangle (`overlay-window.md` step 3, conflict 2). `win::overlay` hands the result to
//! `UpdateLayeredWindowIndirect`.

use holm_platform::Rect;

/// The box bitmap and what the last present left in it.
#[derive(Default)]
pub struct Bitmap {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u8>,
    /// The buffer rectangle of the last present, in the box.
    last: Option<Rect>,
    /// The rim rectangle whose see-through pixels carry alpha 1 now.
    rim: Option<Rect>,
}

const RIM: [u8; 4] = [0, 0, 0, 1];

impl Bitmap {
    fn at(&mut self, x: i32, y: i32) -> &mut [u8] {
        let i = ((y * self.w + x) * 4) as usize;
        &mut self.px[i..i + 4]
    }

    fn each(&mut self, r: Rect, mut f: impl FnMut(&mut [u8], i32, i32)) {
        for y in r.y..r.y + r.height {
            for x in r.x..r.x + r.width {
                f(self.at(x, y), x, y);
            }
        }
    }

    /// Takes one picture: `buffer` of `area`'s size at `area` in a box of `box_w` by `box_h`, `changed` relative to
    /// the buffer, `hit` the last `SetHitRect` rectangle. Returns the part of the box that changed, or `None` if the
    /// buffer does not fit (the present then fails and the bitmap is unchanged).
    pub fn compose(
        &mut self,
        box_w: i32,
        box_h: i32,
        buffer: &[u8],
        area: Rect,
        changed: &[Rect],
        hit: Option<Rect>,
    ) -> Option<Rect> {
        let bx = Rect {
            x: 0,
            y: 0,
            width: box_w,
            height: box_h,
        };
        if box_w <= 0
            || box_h <= 0
            || area.width < 0
            || area.height < 0
            || area.intersect(bx) != area
            || buffer.len() != (area.width as usize) * (area.height as usize) * 4
        {
            return None;
        }
        let mut dirty = Rect::default();
        if (self.w, self.h) != (box_w, box_h) {
            *self = Bitmap {
                w: box_w,
                h: box_h,
                px: vec![0; (box_w * box_h * 4) as usize],
                last: None,
                rim: None,
            };
            dirty = bx;
        }
        let whole = self.last != Some(area);
        if let Some(old) = self.last.filter(|&o| o != area) {
            self.each(old, |p, x, y| {
                if !area.contains(x, y) {
                    p.fill(0);
                }
            });
            dirty = dirty.union(old);
        }
        let full = Rect {
            x: 0,
            y: 0,
            width: area.width,
            height: area.height,
        };
        let rects: &[Rect] = if whole {
            std::slice::from_ref(&full)
        } else {
            changed
        };
        for r in rects {
            let r = r.intersect(full);
            for y in r.y..r.y + r.height {
                let src = ((y * area.width + r.x) * 4) as usize;
                let dst = (((area.y + y) * box_w + area.x + r.x) * 4) as usize;
                let n = (r.width * 4) as usize;
                self.px[dst..dst + n].copy_from_slice(&buffer[src..src + n]);
            }
            dirty = dirty.union(Rect {
                x: area.x + r.x,
                y: area.y + r.y,
                ..r
            });
        }
        // The rim: alpha 1 on see-through pixels inside the hit rectangle, taken back where it left.
        let new = hit.map(|h| h.intersect(bx)).filter(|h| !h.is_empty());
        let scan = if new != self.rim {
            if let Some(old) = self.rim {
                self.each(old, |p, x, y| {
                    if !new.is_some_and(|n| n.contains(x, y)) && p == RIM {
                        p.fill(0);
                    }
                });
                dirty = dirty.union(old);
            }
            new
        } else {
            new.map(|n| n.intersect(dirty))
        };
        if let Some(s) = scan {
            self.each(s, |p, _, _| {
                if p[3] == 0 {
                    p.copy_from_slice(&RIM);
                }
            });
            dirty = dirty.union(s);
        }
        self.rim = new;
        self.last = Some(area);
        Some(dirty.intersect(bx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(b: &Bitmap, x: i32, y: i32) -> [u8; 4] {
        let i = ((y * b.w + x) * 4) as usize;
        b.px[i..i + 4].try_into().unwrap()
    }

    fn r(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn first_picture_whole_buffer_rest_see_through() {
        let mut b = Bitmap::default();
        let buf = [10u8, 20, 30, 255].repeat(10 * 4);
        let d = b.compose(40, 20, &buf, r(8, 6, 10, 4), &[], None).unwrap();
        assert_eq!(d, r(0, 0, 40, 20));
        assert_eq!(px(&b, 8, 6), [10, 20, 30, 255]);
        assert_eq!(px(&b, 17, 9), [10, 20, 30, 255]);
        assert_eq!(px(&b, 7, 6), [0; 4]);
        assert_eq!(px(&b, 18, 9), [0; 4]);
    }

    #[test]
    fn only_changed_rectangles_are_taken() {
        let mut b = Bitmap::default();
        let a = r(8, 6, 10, 4);
        b.compose(40, 20, &[1u8, 1, 1, 255].repeat(40), a, &[], None)
            .unwrap();
        let d = b
            .compose(
                40,
                20,
                &[2u8, 2, 2, 255].repeat(40),
                a,
                &[r(1, 1, 2, 1)],
                None,
            )
            .unwrap();
        assert_eq!(d, r(9, 7, 2, 1));
        assert_eq!(px(&b, 9, 7), [2, 2, 2, 255]);
        assert_eq!(px(&b, 10, 7), [2, 2, 2, 255]);
        assert_eq!(px(&b, 8, 6), [1, 1, 1, 255]);
        // A changed rectangle reaching out of the buffer is cut to it.
        b.compose(
            40,
            20,
            &[3u8, 3, 3, 255].repeat(40),
            a,
            &[r(8, 2, 50, 50)],
            None,
        )
        .unwrap();
        assert_eq!(px(&b, 17, 9), [3, 3, 3, 255]);
        assert_eq!(px(&b, 18, 9), [0; 4]);
    }

    /// `overlay-window.md` *Tests*: grow the box, move and shrink the buffer with an empty changed list; the pixels
    /// equal the new buffer and are see-through elsewhere.
    #[test]
    fn picture_after_a_box_or_buffer_change() {
        let mut b = Bitmap::default();
        b.compose(
            40,
            20,
            &[9u8, 9, 9, 255].repeat(40),
            r(8, 6, 10, 4),
            &[],
            None,
        )
        .unwrap();
        // The box grows: a fresh bitmap.
        let buf: Vec<u8> = (0..6 * 3).flat_map(|i| [i as u8, 0, 0, 255]).collect();
        let d = b.compose(60, 24, &buf, r(30, 2, 6, 3), &[], None).unwrap();
        assert_eq!(d, r(0, 0, 60, 24));
        for y in 0..24 {
            for x in 0..60 {
                let want = if (30..36).contains(&x) && (2..5).contains(&y) {
                    [((y - 2) * 6 + x - 30) as u8, 0, 0, 255]
                } else {
                    [0; 4]
                };
                assert_eq!(px(&b, x, y), want, "at {x},{y}");
            }
        }
        // Same box, the buffer moves and shrinks: the old area is cleared, the whole new buffer is taken.
        let d = b
            .compose(
                60,
                24,
                &[5u8, 6, 7, 200].repeat(4),
                r(31, 3, 2, 2),
                &[],
                None,
            )
            .unwrap();
        assert_eq!(d, r(30, 2, 6, 3));
        for y in 0..24 {
            for x in 0..60 {
                let want = if (31..33).contains(&x) && (3..5).contains(&y) {
                    [5, 6, 7, 200]
                } else {
                    [0; 4]
                };
                assert_eq!(px(&b, x, y), want, "at {x},{y}");
            }
        }
    }

    /// Conflict 2: alpha 1 inside the hit rectangle where the picture is see-through, and only there.
    #[test]
    fn rim_alpha_follows_the_hit_rectangle() {
        let mut b = Bitmap::default();
        let a = r(10, 0, 4, 2);
        let buf = [50u8, 50, 50, 255].repeat(8);
        b.compose(30, 10, &buf, a, &[], Some(r(5, 0, 14, 6)))
            .unwrap();
        assert_eq!(px(&b, 5, 0), RIM);
        assert_eq!(px(&b, 18, 5), RIM);
        assert_eq!(
            px(&b, 10, 0),
            [50, 50, 50, 255],
            "painted pixels keep their alpha"
        );
        assert_eq!(px(&b, 4, 0), [0; 4]);
        assert_eq!(px(&b, 19, 0), [0; 4]);
        // A transparent changed pixel inside the rim gets alpha 1 too.
        let mut see = buf.clone();
        see[..4].fill(0);
        b.compose(30, 10, &see, a, &[r(0, 0, 1, 1)], Some(r(5, 0, 14, 6)))
            .unwrap();
        assert_eq!(px(&b, 10, 0), RIM);
        // The rectangle shrinks: the rim leaves where it is no longer.
        let d = b
            .compose(30, 10, &buf, a, &[], Some(r(9, 0, 6, 3)))
            .unwrap();
        assert_eq!(d, r(5, 0, 14, 6));
        assert_eq!(px(&b, 5, 0), [0; 4]);
        assert_eq!(px(&b, 9, 2), RIM);
        assert_eq!(px(&b, 9, 3), [0; 4]);
        // No hit rectangle: no rim.
        b.compose(30, 10, &buf, a, &[], None).unwrap();
        assert!(
            b.px.chunks(4)
                .all(|p| p == [0; 4] || p == [50, 50, 50, 255])
        );
    }

    #[test]
    fn a_buffer_that_does_not_fit_fails() {
        let mut b = Bitmap::default();
        assert!(
            b.compose(40, 20, &[0; 12], r(0, 0, 2, 2), &[], None)
                .is_none()
        );
        assert!(
            b.compose(40, 20, &[0; 16], r(39, 0, 2, 2), &[], None)
                .is_none()
        );
        assert!(b.compose(0, 20, &[], r(0, 0, 0, 0), &[], None).is_none());
        assert_eq!(b.w, 0, "nothing kept");
    }
}
