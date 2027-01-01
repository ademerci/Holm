//! W.8 of `platform-linux.md`: the presenter. `present` runs on the main thread over the backend's connection; each
//! window has one shared-memory segment (a `memfd` of box size attached with MIT-SHM `ShmAttachFd`), or, without MIT-SHM
//! 1.2 or when attaching fails, the rectangles go with `PutImage`, cut to the server's largest request.

use std::os::fd::OwnedFd;

use holm_platform::*;
use rustix::fs::{MemfdFlags, memfd_create};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::cookie::Cookie;
use x11rb::protocol::shm;
use x11rb::protocol::xproto::*;

use super::X;

/// What `present` answers (`overlay-window.md` step 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presented {
    Done,
    /// The window does not have the box size yet; the program presents again at the resize event.
    NotYet,
    Failed,
}

/// The pixels of one window: a mapped `memfd` attached to the server, or plain memory for `PutImage`.
struct Pixels {
    ptr: usize,
    len: usize,
    seg: Option<shm::Seg>,
}

impl Pixels {
    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: `ptr` is a live mapping of `len` bytes owned by this value (or a leaked box of `len` bytes).
        unsafe { std::slice::from_raw_parts_mut(self.ptr as *mut u8, self.len) }
    }
}

/// One presenter per window: its box, pixels, last buffer rectangle and the round trip after the last put.
#[derive(Default)]
pub(super) struct Pres {
    /// The size of the last `Place` (the box).
    pub placed: Option<(u16, u16)>,
    pixels: Option<(u16, u16, Pixels)>,
    gc: Option<Gcontext>,
    last: Option<(u16, u16, Rect)>,
    sync: Option<u64>,
    /// A `Show` kept until the first successful present.
    pub show_pending: bool,
    pub done_once: bool,
}

impl X {
    fn free_pixels(&self, p: Pixels) {
        if let Some(seg) = p.seg {
            let _ = shm::detach(&self.conn, seg);
            // SAFETY: the mapping made in `new_pixels`; nothing refers to it after this.
            unsafe {
                let _ = munmap(p.ptr as *mut _, p.len);
            }
        } else {
            // SAFETY: the box leaked in `new_pixels` with this length.
            drop(unsafe {
                Box::from_raw(std::ptr::slice_from_raw_parts_mut(p.ptr as *mut u8, p.len))
            });
        }
    }

    /// `Destroy` and `forget_window`: the segment is freed.
    pub(super) fn drop_presenter(&self, id: WindowId) {
        if let Some(mut p) = self.pres.lock().unwrap().remove(&id) {
            if let Some((_, _, px)) = p.pixels.take() {
                self.free_pixels(px);
            }
            if let Some(gc) = p.gc {
                let _ = self.conn.free_gc(gc);
            }
            let _ = self.conn.flush();
        }
    }

    fn new_pixels(&self, len: usize) -> Option<Pixels> {
        if self.found.shm_fd && !self.shm_off.load(std::sync::atomic::Ordering::Relaxed) {
            let made = (|| {
                let fd: OwnedFd = memfd_create("holm-present", MemfdFlags::CLOEXEC).ok()?;
                rustix::fs::ftruncate(&fd, len as u64).ok()?;
                // SAFETY: a fresh shared mapping of the memfd; freed in `free_pixels`.
                let ptr = unsafe {
                    mmap(
                        std::ptr::null_mut(),
                        len,
                        ProtFlags::READ | ProtFlags::WRITE,
                        MapFlags::SHARED,
                        &fd,
                        0,
                    )
                }
                .ok()?;
                let seg = self.conn.generate_id().ok()?;
                let ok = shm::attach_fd(&self.conn, seg, fd, false)
                    .ok()
                    .and_then(|c| c.check().ok())
                    .is_some();
                if !ok {
                    // SAFETY: the mapping just made.
                    unsafe {
                        let _ = munmap(ptr, len);
                    }
                    return None;
                }
                Some(Pixels {
                    ptr: ptr as usize,
                    len,
                    seg: Some(seg),
                })
            })();
            if made.is_some() {
                return made;
            }
        }
        let b: Box<[u8]> = vec![0u8; len].into_boxed_slice();
        Some(Pixels {
            ptr: Box::into_raw(b) as *mut u8 as usize,
            len,
            seg: None,
        })
    }

    /// W.8 `present(buffer, offset, changed rectangles)`: `buffer` is premultiplied BGRA of `area`'s size, `area` its
    /// place in the box, `changed` relative to the buffer.
    pub fn present(&self, id: WindowId, buffer: &[u8], area: Rect, changed: &[Rect]) -> Presented {
        let Some((xid, _)) = self.xid(id) else {
            return Presented::Failed;
        };
        let configured = self.state.lock().unwrap().sizes.get(&xid).copied();
        let mut all = self.pres.lock().unwrap();
        let p = all.entry(id).or_default();
        let Some((bw, bh)) = p.placed.or(configured) else {
            return Presented::NotYet;
        };
        if configured != Some((bw, bh)) {
            self.wake();
            return Presented::NotYet;
        }
        let (aw, ah) = (area.width.max(0) as usize, area.height.max(0) as usize);
        if buffer.len() != aw * ah * 4 || bw == 0 || bh == 0 {
            return Presented::Failed;
        }
        let c = &self.conn;
        // The server has read the segment when the round trip after the last put has come back.
        if let Some(seq) = p.sync.take()
            && Cookie::<_, GetInputFocusReply>::new(c, seq)
                .reply()
                .is_err()
        {
            return Presented::Failed;
        }
        let gc = match p.gc {
            Some(g) => g,
            None => {
                let Some(g) = c.generate_id().ok() else {
                    return Presented::Failed;
                };
                if c.create_gc(g, xid, &CreateGCAux::new().graphics_exposures(0))
                    .is_err()
                {
                    return Presented::Failed;
                }
                p.gc = Some(g);
                g
            }
        };
        // A kept `Show` maps the window inside this present, before the picture: pixels put into an unmapped window
        // without backing store are lost.
        if std::mem::take(&mut p.show_pending) && c.map_window(xid).is_err() {
            return Presented::Failed;
        }
        let (w, h) = (usize::from(bw), usize::from(bh));
        let fresh = !matches!(&p.pixels, Some((pw, ph, _)) if (*pw, *ph) == (bw, bh));
        if fresh {
            if let Some((_, _, old)) = p.pixels.take() {
                self.free_pixels(old);
            }
            let Some(px) = self.new_pixels(w * h * 4) else {
                return Presented::Failed;
            };
            p.pixels = Some((bw, bh, px));
        }
        let whole = fresh || p.last != Some((bw, bh, area));
        let Some((_, _, px)) = p.pixels.as_mut() else {
            return Presented::Failed;
        };
        let seg = px.seg;
        let bytes = px.bytes();
        let boxr = Rect {
            x: 0,
            y: 0,
            width: bw.into(),
            height: bh.into(),
        };
        // Changed rectangles in box coordinates, cut to the buffer and the box.
        let rects: Vec<Rect> = if whole {
            // Outside the buffer everything is see-through; the whole box goes to the screen (cleared areas too).
            bytes.fill(0);
            vec![area]
        } else {
            changed
                .iter()
                .map(|r| Rect {
                    x: r.x + area.x,
                    y: r.y + area.y,
                    ..*r
                })
                .collect()
        };
        let cut = |r: &Rect| inter(r, &area).and_then(|r| inter(&r, &boxr));
        for r in rects.iter().filter_map(cut) {
            for row in 0..r.height as usize {
                let (by, bx) = (r.y as usize + row, r.x as usize);
                let src = ((by - area.y as usize) * aw + (bx - area.x as usize)) * 4;
                let dst = (by * w + bx) * 4;
                let n = r.width as usize * 4;
                bytes[dst..dst + n].copy_from_slice(&buffer[src..src + n]);
            }
        }
        let send: Vec<Rect> = if whole {
            vec![boxr]
        } else {
            rects.iter().filter_map(cut).collect()
        };
        let ok = match seg {
            Some(seg) => send.iter().all(|r| {
                shm::put_image(
                    c,
                    xid,
                    gc,
                    bw,
                    bh,
                    r.x as u16,
                    r.y as u16,
                    r.width as u16,
                    r.height as u16,
                    r.x as i16,
                    r.y as i16,
                    32,
                    ImageFormat::Z_PIXMAP.into(),
                    false,
                    seg,
                    0,
                )
                .is_ok()
            }),
            None => {
                let max = c.maximum_request_bytes().saturating_sub(64);
                send.iter().all(|r| {
                    let row = r.width as usize * 4;
                    let per = (max / row.max(1)).max(1);
                    let mut y = 0;
                    while y < r.height as usize {
                        let n = per.min(r.height as usize - y);
                        let mut data = Vec::with_capacity(n * row);
                        for k in 0..n {
                            let s = ((r.y as usize + y + k) * w + r.x as usize) * 4;
                            data.extend_from_slice(&bytes[s..s + row]);
                        }
                        let put = c.put_image(
                            ImageFormat::Z_PIXMAP,
                            xid,
                            gc,
                            r.width as u16,
                            n as u16,
                            r.x as i16,
                            (r.y as usize + y) as i16,
                            0,
                            32,
                            &data,
                        );
                        if put.is_err() {
                            return false;
                        }
                        y += n;
                    }
                    true
                })
            }
        };
        let sync = c.get_input_focus().map(|k| {
            let seq = k.sequence_number();
            // The reply is taken by the next present (`Cookie::new` with this number), not dropped here.
            std::mem::forget(k);
            seq
        });
        let (Ok(seq), true) = (sync, ok) else {
            return Presented::Failed;
        };
        p.sync = Some(seq);
        p.last = Some((bw, bh, area));
        p.done_once = true;
        if c.flush().is_err() {
            return Presented::Failed;
        }
        // The reply read here may have taken events off the socket: the events thread looks at its queue again (T).
        self.wake();
        Presented::Done
    }
}

/// The common part of two rectangles, none when empty.
fn inter(a: &Rect, b: &Rect) -> Option<Rect> {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let r = (a.x + a.width).min(b.x + b.width);
    let btm = (a.y + a.height).min(b.y + b.height);
    (r > x && btm > y).then_some(Rect {
        x,
        y,
        width: r - x,
        height: btm - y,
    })
}
