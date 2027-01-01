//! Streaming screen grabber (`ScreenGrabber`): native Wayland `zwlr_screencopy_manager_v1`
//! or X11 `x11rb` `get_image` with box-averaging downscale (`bounds`) and `xfixes` cursor
//! compositing.

use std::ffi::CString;
use std::os::fd::AsFd;
use std::ptr;

use holm_platform::{ScreenGrabber, ScreenImage};
use rustix::fs::{MemfdFlags, ftruncate, memfd_create};
use wayland_client::protocol::{
    wl_buffer::WlBuffer,
    wl_output::WlOutput,
    wl_registry::WlRegistry,
    wl_shm::{self, WlShm},
    wl_shm_pool::WlShmPool,
};
use wayland_client::{Connection as WlConnection, Dispatch, QueueHandle, WEnum, delegate_noop};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
};
use x11rb::connection::Connection as _;
use x11rb::protocol::xfixes;
use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat, Window as XWindow};
use x11rb::rust_connection::RustConnection;

use crate::x11;

/// Partitions `over` pixels across `count` destination samples (`bounds[i] = i * over / count`).
pub fn bounds(count: usize, over: usize) -> Vec<usize> {
    if count == 0 {
        return vec![0];
    }
    (0..=count)
        .map(|i| ((i as u128 * over as u128) / count as u128) as usize)
        .collect()
}

#[derive(Debug, Clone, Copy)]
pub struct GrabRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Copy)]
pub struct SourceFrame<'a> {
    pub bgra: &'a [u8],
    pub stride: usize,
    pub rect: GrabRect,
}

#[derive(Debug, Clone, Copy)]
pub struct CursorSprite<'a> {
    pub x: i32,
    pub y: i32,
    pub width: u16,
    pub height: u16,
    pub xhot: u16,
    pub yhot: u16,
    pub pixels: &'a [u32],
}

/// Box-averages BGRA pixels from `src` into `dst_w x dst_h` with alpha forced `0xFF`.
pub fn box_average_bgra(
    src: SourceFrame<'_>,
    area: GrabRect,
    dst_w: usize,
    dst_h: usize,
) -> Vec<u8> {
    if dst_w == 0 || dst_h == 0 {
        return Vec::new();
    }
    let Some(total_bytes) = dst_w.checked_mul(dst_h).and_then(|px| px.checked_mul(4)) else {
        return Vec::new();
    };
    let col_start = bounds(dst_w, area.width.max(1) as usize);
    let row_start = bounds(dst_h, area.height.max(1) as usize);
    let mut pixels = vec![0u8; total_bytes];
    let off_x = src.rect.x as i64 - area.x as i64;
    let off_y = src.rect.y as i64 - area.y as i64;
    let src_end_x = off_x + src.rect.width as i64;
    let src_end_y = off_y + src.rect.height as i64;

    for row in 0..dst_h {
        let rs = row_start[row] as i64;
        let re = (row_start[row + 1] as i64).max(rs + 1);
        let cy0 = rs.max(off_y);
        let cy1 = re.min(src_end_y);
        for col in 0..dst_w {
            let cs = col_start[col] as i64;
            let ce = (col_start[col + 1] as i64).max(cs + 1);
            let cx0 = cs.max(off_x);
            let cx1 = ce.min(src_end_x);
            let q = (row * dst_w + col) * 4;
            if cx1 <= cx0 || cy1 <= cy0 {
                pixels[q + 3] = 0xFF;
                continue;
            }
            let n = (cx1 - cx0) as u64 * (cy1 - cy0) as u64;
            let mut b = 0u64;
            let mut g = 0u64;
            let mut r = 0u64;
            for sy in cy0..cy1 {
                let Some(row_off) = usize::try_from(sy - off_y)
                    .ok()
                    .and_then(|y| y.checked_mul(src.stride))
                else {
                    continue;
                };
                if row_off >= src.bgra.len() {
                    continue;
                }
                for sx in cx0..cx1 {
                    let Some(p) = usize::try_from(sx - off_x)
                        .ok()
                        .and_then(|x| x.checked_mul(4))
                        .and_then(|col_off| row_off.checked_add(col_off))
                    else {
                        continue;
                    };
                    if let Some(px) = p.checked_add(3).and_then(|end| src.bgra.get(p..end)) {
                        b += px[0] as u64;
                        g += px[1] as u64;
                        r += px[2] as u64;
                    }
                }
            }
            pixels[q] = (b / n) as u8;
            pixels[q + 1] = (g / n) as u8;
            pixels[q + 2] = (r / n) as u8;
            pixels[q + 3] = 0xFF;
        }
    }
    pixels
}

pub fn can_draw_cursor(width: u16, height: u16, has_pixels: bool) -> bool {
    width > 0 && height > 0 && width <= 256 && height <= 256 && has_pixels
}

pub fn try_capture_bounds(
    x: i32,
    y: i32,
    area_width: i32,
    area_height: i32,
    root_width: u32,
    root_height: u32,
) -> Option<(i32, i32, i32, i32)> {
    let left = x.max(0);
    let top = y.max(0);
    let right = i64::from(root_width).min(i64::from(x) + i64::from(area_width));
    let bottom = i64::from(root_height).min(i64::from(y) + i64::from(area_height));
    let width = (right - i64::from(left)).max(0).min(i64::from(i32::MAX)) as i32;
    let height = (bottom - i64::from(top)).max(0).min(i64::from(i32::MAX)) as i32;
    if width > 0 && height > 0 {
        Some((left, top, width, height))
    } else {
        None
    }
}

/// Alpha-composites a premultiplied ARGB cursor (`u32` pixels) onto BGRA target buffer.
pub fn composite_premultiplied_cursor(
    target: &mut [u8],
    target_w: i32,
    target_h: i32,
    area: GrabRect,
    cursor: CursorSprite<'_>,
) {
    if target_w <= 0
        || target_h <= 0
        || !can_draw_cursor(cursor.width, cursor.height, !cursor.pixels.is_empty())
        || area.width <= 0
    {
        return;
    }
    let Some(needed) = (target_w as usize)
        .checked_mul(target_h as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        return;
    };
    if target.len() < needed {
        return;
    }
    let scale = (target_w as f64) / (area.width as f64);
    let size = if scale < 1.0 {
        (32.0 * scale).max(12.0) / 32.0
    } else {
        1.0
    };
    let w = ((cursor.width as f64 * size).round() as i32).max(1);
    let h = ((cursor.height as f64 * size).round() as i32).max(1);
    let left =
        (((cursor.x as f64 - area.x as f64) * scale) - (cursor.xhot as f64) * size).round() as i128;
    let top =
        (((cursor.y as f64 - area.y as f64) * scale) - (cursor.yhot as f64) * size).round() as i128;

    for py in 0..h {
        let ty = top + py as i128;
        if ty < 0 || ty >= target_h as i128 {
            continue;
        }
        let sy = ((py as f64 / size) as usize).min((cursor.height as usize) - 1);
        for px in 0..w {
            let tx = left + px as i128;
            if tx < 0 || tx >= target_w as i128 {
                continue;
            }
            let sx = ((px as f64 / size) as usize).min((cursor.width as usize) - 1);
            let idx = sy * (cursor.width as usize) + sx;
            let Some(&argb) = cursor.pixels.get(idx) else {
                continue;
            };
            let a = argb >> 24;
            if a == 0 {
                continue;
            }
            let q = ((ty as usize) * (target_w as usize) + (tx as usize)) * 4;
            let keep = 255 - a;
            target[q] = ((argb & 0xFF) + (target[q] as u32) * keep / 255).min(255) as u8;
            target[q + 1] =
                (((argb >> 8) & 0xFF) + (target[q + 1] as u32) * keep / 255).min(255) as u8;
            target[q + 2] =
                (((argb >> 16) & 0xFF) + (target[q + 2] as u32) * keep / 255).min(255) as u8;
        }
    }
}

struct ScreencopyState {
    shm: Option<WlShm>,
    output: Option<WlOutput>,
    manager: Option<ZwlrScreencopyManagerV1>,
    manager_version: u32,

    buffer_format: Option<wl_shm::Format>,
    buf_w: u32,
    buf_h: u32,
    buf_stride: u32,
    y_invert: bool,
    ready: bool,
    failed: bool,
    copy_sent: bool,
    mapped_buf: Option<(*mut u8, usize, WlBuffer, WlShmPool)>,
}

delegate_noop!(ScreencopyState: ignore WlShm);
delegate_noop!(ScreencopyState: ignore WlShmPool);
delegate_noop!(ScreencopyState: ignore WlBuffer);
delegate_noop!(ScreencopyState: ignore WlOutput);
delegate_noop!(ScreencopyState: ignore ZwlrScreencopyManagerV1);

impl Dispatch<WlRegistry, ()> for ScreencopyState {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wayland_client::protocol::wl_registry::Event,
        _: &(),
        _: &WlConnection,
        qh: &QueueHandle<Self>,
    ) {
        if let wayland_client::protocol::wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_shm" if state.shm.is_none() => {
                    state.shm = Some(registry.bind::<WlShm, _, _>(name, version.min(1), qh, ()));
                }
                "wl_output" if state.output.is_none() => {
                    state.output =
                        Some(registry.bind::<WlOutput, _, _>(name, version.min(1), qh, ()));
                }
                "zwlr_screencopy_manager_v1" if state.manager.is_none() => {
                    let v = version.min(3);
                    state.manager_version = v;
                    state.manager =
                        Some(registry.bind::<ZwlrScreencopyManagerV1, _, _>(name, v, qh, ()));
                }
                _ => {}
            }
        }
    }
}

impl ScreencopyState {
    fn issue_copy(&mut self, frame: &ZwlrScreencopyFrameV1, qh: &QueueHandle<Self>) {
        if self.copy_sent {
            return;
        }
        let Some(ref shm) = self.shm else {
            self.failed = true;
            return;
        };
        let Some(fmt) = self.buffer_format else {
            self.failed = true;
            return;
        };
        let size = (self.buf_stride as usize).saturating_mul(self.buf_h as usize);
        if size == 0 {
            self.failed = true;
            return;
        }
        let Ok(name) = CString::new("holm-screencopy") else {
            self.failed = true;
            return;
        };
        let Ok(memfd) = memfd_create(name.as_c_str(), MemfdFlags::CLOEXEC) else {
            self.failed = true;
            return;
        };
        if ftruncate(&memfd, size as u64).is_err() {
            self.failed = true;
            return;
        }
        let ptr = unsafe {
            libc::mmap(
                ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                std::os::fd::AsRawFd::as_raw_fd(&memfd),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            self.failed = true;
            return;
        }
        let pool = shm.create_pool(memfd.as_fd(), size as i32, qh, ());
        let buffer = pool.create_buffer(
            0,
            self.buf_w as i32,
            self.buf_h as i32,
            self.buf_stride as i32,
            fmt,
            qh,
            (),
        );
        frame.copy(&buffer);
        self.mapped_buf = Some((ptr as *mut u8, size, buffer, pool));
        self.copy_sent = true;
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, ()> for ScreencopyState {
    fn event(
        state: &mut Self,
        frame: &ZwlrScreencopyFrameV1,
        event: zwlr_screencopy_frame_v1::Event,
        _: &(),
        _: &WlConnection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_screencopy_frame_v1::Event::Buffer {
                format: WEnum::Value(fmt),
                width,
                height,
                stride,
            } => {
                if matches!(fmt, wl_shm::Format::Argb8888 | wl_shm::Format::Xrgb8888)
                    && state.buffer_format.is_none()
                {
                    state.buffer_format = Some(fmt);
                    state.buf_w = width;
                    state.buf_h = height;
                    state.buf_stride = stride;
                    if state.manager_version < 3 {
                        state.issue_copy(frame, qh);
                    }
                }
            }
            zwlr_screencopy_frame_v1::Event::BufferDone => {
                state.issue_copy(frame, qh);
            }
            zwlr_screencopy_frame_v1::Event::Flags {
                flags: WEnum::Value(flags),
            } => {
                state.y_invert = flags.contains(zwlr_screencopy_frame_v1::Flags::YInvert);
            }
            zwlr_screencopy_frame_v1::Event::Ready { .. } => {
                state.ready = true;
            }
            zwlr_screencopy_frame_v1::Event::Failed => {
                state.failed = true;
            }
            _ => {}
        }
    }
}

/// Captures a region via native Wayland `zwlr_screencopy_manager_v1` if supported by the compositor.
pub fn capture_wayland_screencopy(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    overlay_cursor: i32,
) -> Option<ScreenImage> {
    if width <= 0 || height <= 0 || !x11::is_wayland_session() {
        return None;
    }
    let conn = WlConnection::connect_to_env().ok()?;
    let mut queue = conn.new_event_queue::<ScreencopyState>();
    let qh = queue.handle();
    let mut state = ScreencopyState {
        shm: None,
        output: None,
        manager: None,
        manager_version: 0,
        buffer_format: None,
        buf_w: 0,
        buf_h: 0,
        buf_stride: 0,
        y_invert: false,
        ready: false,
        failed: false,
        copy_sent: false,
        mapped_buf: None,
    };
    let _reg = conn.display().get_registry(&qh, ());
    queue.roundtrip(&mut state).ok()?;
    let manager = state.manager.clone()?;
    let output = state.output.clone()?;

    let frame = manager.capture_output_region(overlay_cursor, &output, x, y, width, height, &qh, ());
    while !state.ready && !state.failed {
        if queue.blocking_dispatch(&mut state).is_err() {
            state.failed = true;
            break;
        }
    }

    let result = if state.ready
        && let Some((ptr, size, _, _)) = state.mapped_buf.as_ref()
    {
        let raw = unsafe { std::slice::from_raw_parts(*ptr, *size) };
        let w = state.buf_w as usize;
        let h = state.buf_h as usize;
        let stride = state.buf_stride as usize;
        let mut bgra = vec![0u8; w * h * 4];
        for row in 0..h {
            let src_row = if state.y_invert { h - 1 - row } else { row };
            let src_off = src_row * stride;
            let dst_off = row * w * 4;
            if src_off + w * 4 <= raw.len() {
                bgra[dst_off..dst_off + w * 4].copy_from_slice(&raw[src_off..src_off + w * 4]);
                for i in (dst_off + 3..dst_off + w * 4).step_by(4) {
                    bgra[i] = 0xFF;
                }
            }
        }
        Some(ScreenImage {
            width: state.buf_w as i32,
            height: state.buf_h as i32,
            bgra,
        })
    } else {
        None
    };

    if let Some((ptr, size, buffer, pool)) = state.mapped_buf.take() {
        unsafe {
            libc::munmap(ptr as *mut libc::c_void, size);
        }
        buffer.destroy();
        pool.destroy();
    }
    frame.destroy();
    let _ = conn.flush();
    result
}

enum GrabBackend {
    Wayland,
    X11 {
        conn: Box<RustConnection>,
        root: XWindow,
        pointer: bool,
    },
}

pub struct LinuxScreenGrabber {
    backend: GrabBackend,
    x: i32,
    y: i32,
    area_width: i32,
    area_height: i32,
    width: i32,
    height: i32,
}

impl LinuxScreenGrabber {
    pub fn open(
        x: i32,
        y: i32,
        area_width: i32,
        area_height: i32,
        width: i32,
        height: i32,
    ) -> Option<Self> {
        if area_width <= 0 || area_height <= 0 || width <= 0 || height <= 0 {
            return None;
        }
        let w = width.min(area_width);
        let h = height.min(area_height);

        if x11::is_wayland_session()
            && capture_wayland_screencopy(x, y, 1, 1, 1).is_some()
        {
            return Some(Self {
                backend: GrabBackend::Wayland,
                x,
                y,
                area_width,
                area_height,
                width: w,
                height: h,
            });
        }

        let (conn, screen_idx) = x11::try_connect()?;
        let root = conn.setup().roots.get(screen_idx)?.root;
        let pointer = xfixes::query_version(&conn, 5, 0)
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some();

        Some(Self {
            backend: GrabBackend::X11 {
                conn: Box::new(conn),
                root,
                pointer,
            },
            x,
            y,
            area_width,
            area_height,
            width: w,
            height: h,
        })
    }
}

impl ScreenGrabber for LinuxScreenGrabber {
    fn grab(&mut self) -> Option<ScreenImage> {
        let area = GrabRect {
            x: self.x,
            y: self.y,
            width: self.area_width,
            height: self.area_height,
        };
        match &self.backend {
            GrabBackend::Wayland => {
                let cap =
                    capture_wayland_screencopy(self.x, self.y, self.area_width, self.area_height, 1)?;
                let pixels = box_average_bgra(
                    SourceFrame {
                        bgra: &cap.bgra,
                        stride: (cap.width as usize) * 4,
                        rect: GrabRect {
                            x: self.x,
                            y: self.y,
                            width: cap.width,
                            height: cap.height,
                        },
                    },
                    area,
                    self.width as usize,
                    self.height as usize,
                );
                Some(ScreenImage {
                    width: self.width,
                    height: self.height,
                    bgra: pixels,
                })
            }
            GrabBackend::X11 {
                conn,
                root,
                pointer,
            } => {
                let geom = conn.get_geometry(*root).ok()?.reply().ok()?;
                let (x0, y0, rw, rh) = try_capture_bounds(
                    self.x,
                    self.y,
                    self.area_width,
                    self.area_height,
                    u32::from(geom.width),
                    u32::from(geom.height),
                )?;
                let img = conn
                    .get_image(
                        ImageFormat::Z_PIXMAP,
                        *root,
                        x0 as i16,
                        y0 as i16,
                        rw as u16,
                        rh as u16,
                        u32::MAX,
                    )
                    .ok()?
                    .reply()
                    .ok()?;
                if img.depth != 24 && img.depth != 32 {
                    return None;
                }
                let stride = (rw as usize) * 4;
                if img.data.len() < stride * (rh as usize) {
                    return None;
                }
                let mut pixels = box_average_bgra(
                    SourceFrame {
                        bgra: &img.data,
                        stride,
                        rect: GrabRect {
                            x: x0,
                            y: y0,
                            width: rw,
                            height: rh,
                        },
                    },
                    area,
                    self.width as usize,
                    self.height as usize,
                );
                if *pointer
                    && let Ok(c) = xfixes::get_cursor_image(conn.as_ref())
                    && let Ok(cur) = c.reply()
                    && can_draw_cursor(cur.width, cur.height, !cur.cursor_image.is_empty())
                {
                    composite_premultiplied_cursor(
                        &mut pixels,
                        self.width,
                        self.height,
                        area,
                        CursorSprite {
                            x: cur.x as i32,
                            y: cur.y as i32,
                            width: cur.width,
                            height: cur.height,
                            xhot: cur.xhot,
                            yhot: cur.yhot,
                            pixels: &cur.cursor_image,
                        },
                    );
                }
                Some(ScreenImage {
                    width: self.width,
                    height: self.height,
                    bgra: pixels,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_partition_and_box_average_downscale() {
        assert_eq!(bounds(4, 8), vec![0, 2, 4, 6, 8]);
        assert_eq!(bounds(3, 10), vec![0, 3, 6, 10]);

        // 4x4 image averaged into 2x2
        let mut src = vec![0u8; 4 * 4 * 4];
        for y in 0..4 {
            for x in 0..4 {
                let idx = (y * 4 + x) * 4;
                let v = if x < 2 && y < 2 { 100 } else { 200 };
                src[idx] = v;
                src[idx + 1] = v;
                src[idx + 2] = v;
                src[idx + 3] = 0x80;
            }
        }
        let rect = GrabRect {
            x: 0,
            y: 0,
            width: 4,
            height: 4,
        };
        let dst = box_average_bgra(
            SourceFrame {
                bgra: &src,
                stride: 16,
                rect,
            },
            rect,
            2,
            2,
        );
        assert_eq!(dst.len(), 2 * 2 * 4);
        // Top-left 2x2 block averages to 100 with alpha 0xFF
        assert_eq!(&dst[0..4], &[100, 100, 100, 0xFF]);
        // Top-right 2x2 block averages to 200 with alpha 0xFF
        assert_eq!(&dst[4..8], &[200, 200, 200, 0xFF]);
    }

    #[test]
    fn premultiplied_cursor_composite_blends_channels() {
        let mut target = vec![100u8, 100, 100, 0xFF];
        // 50% alpha (128) white-ish premultiplied cursor: A=128, R=128, G=0, B=64
        let argb = (128u32 << 24) | (128u32 << 16) | 64u32;
        composite_premultiplied_cursor(
            &mut target,
            1,
            1,
            GrabRect {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
            },
            CursorSprite {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
                xhot: 0,
                yhot: 0,
                pixels: &[argb],
            },
        );
        let keep = 255 - 128;
        assert_eq!(target[0], (64 + 100 * keep / 255) as u8);
        assert_eq!(target[1], (100 * keep / 255) as u8);
        assert_eq!(target[2], (128 + 100 * keep / 255) as u8);
    }

    #[test]
    fn box_average_8k_downscale_avoids_u32_and_i32_overflow() {
        let rect = GrabRect {
            x: 0,
            y: 0,
            width: 7680,
            height: 4320,
        };
        let row = [255u8; 7680 * 4];
        let dst = box_average_bgra(
            SourceFrame {
                bgra: &row,
                stride: 0,
                rect,
            },
            rect,
            1,
            1,
        );
        assert_eq!(dst, vec![255, 255, 255, 255]);
    }

    #[test]
    fn box_average_extreme_coordinates_do_not_overflow() {
        let src_buf = [0xFFu8; 64];
        let dst = box_average_bgra(
            SourceFrame {
                bgra: &src_buf,
                stride: 16,
                rect: GrabRect {
                    x: -1_500_000_000,
                    y: 0,
                    width: 4,
                    height: 4,
                },
            },
            GrabRect {
                x: 1_500_000_000,
                y: 0,
                width: 4,
                height: 4,
            },
            2,
            2,
        );
        assert_eq!(dst.len(), 16);
        assert_eq!(&dst[0..4], &[0, 0, 0, 0xFF]);

        let dst_pos = box_average_bgra(
            SourceFrame {
                bgra: &src_buf,
                stride: 16,
                rect: GrabRect {
                    x: i32::MAX,
                    y: i32::MAX,
                    width: i32::MAX,
                    height: i32::MAX,
                },
            },
            GrabRect {
                x: i32::MIN,
                y: i32::MIN,
                width: 4,
                height: 4,
            },
            2,
            2,
        );
        assert_eq!(dst_pos.len(), 16);

        assert!(
            box_average_bgra(
                SourceFrame {
                    bgra: &src_buf,
                    stride: 16,
                    rect: GrabRect {
                        x: 0,
                        y: 0,
                        width: 4,
                        height: 4,
                    },
                },
                GrabRect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 4,
                },
                0,
                2,
            )
            .is_empty()
        );
    }

    #[test]
    fn composite_premultiplied_cursor_guards_short_buffer_and_extreme_coords() {
        let sprite = CursorSprite {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            xhot: 0,
            yhot: 0,
            pixels: &[0xFFFF_FFFF],
        };
        let area = GrabRect {
            x: 0,
            y: 0,
            width: 2,
            height: 2,
        };

        // Empty and undersized target buffers must not panic or write out of bounds.
        composite_premultiplied_cursor(&mut [], 2, 2, area, sprite);
        let mut short = [42u8; 12];
        composite_premultiplied_cursor(&mut short, 2, 2, area, sprite);
        assert_eq!(short, [42u8; 12]);
        composite_premultiplied_cursor(&mut short, i32::MAX, i32::MAX, area, sprite);
        composite_premultiplied_cursor(&mut short, 0, 2, area, sprite);
        composite_premultiplied_cursor(&mut short, 2, -1, area, sprite);

        // Extreme coordinates (i32::MIN and i32::MAX) must not overflow or panic.
        let mut target = [0u8; 16];
        composite_premultiplied_cursor(
            &mut target,
            2,
            2,
            GrabRect {
                x: 100,
                y: 100,
                width: 200,
                height: 200,
            },
            CursorSprite {
                x: i32::MIN,
                y: i32::MIN,
                ..sprite
            },
        );
        assert_eq!(target, [0u8; 16]);

        composite_premultiplied_cursor(
            &mut target,
            2,
            2,
            GrabRect {
                x: i32::MIN,
                y: i32::MIN,
                width: 200,
                height: 200,
            },
            CursorSprite {
                x: i32::MAX,
                y: i32::MAX,
                width: 2,
                height: 2,
                xhot: 0,
                yhot: 0,
                pixels: &[0xFFFF_FFFF; 4],
            },
        );
        assert_eq!(target, [0u8; 16]);
    }

    #[test]
    fn capture_bounds_are_clamped_to_current_root() {
        assert_eq!(
            try_capture_bounds(-10, 20, 200, 100, 1920, 1080),
            Some((0, 20, 190, 100))
        );
        assert_eq!(
            try_capture_bounds(1900, 1070, 200, 100, 1920, 1080),
            Some((1900, 1070, 20, 10))
        );
        assert_eq!(try_capture_bounds(2000, 10, 100, 100, 1920, 1080), None);
        assert_eq!(
            try_capture_bounds(i32::MAX - 10, 0, 100, 100, u32::MAX, 1080),
            Some((i32::MAX - 10, 0, 100, 100))
        );
    }

    #[test]
    fn empty_or_unbounded_cursors_are_not_read() {
        assert!(!can_draw_cursor(0, 32, false));
        assert!(!can_draw_cursor(32, 0, false));
        assert!(!can_draw_cursor(32, 32, false));
        assert!(!can_draw_cursor(257, 32, true));
        assert!(!can_draw_cursor(u16::MAX, 32, true));
        assert!(can_draw_cursor(32, 32, true));
        assert!(can_draw_cursor(256, 256, true));
    }
}
