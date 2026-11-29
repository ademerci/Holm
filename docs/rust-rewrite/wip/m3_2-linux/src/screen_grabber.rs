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
    (0..=count).map(|i| (i * over) / count).collect()
}

/// Box-averages BGRA pixels from `src` (`src_w x src_h`) into `dst_w x dst_h` with alpha forced `0xFF`.
pub fn box_average_bgra(
    src: &[u8],
    src_stride: usize,
    src_x: i32,
    src_y: i32,
    src_w: i32,
    src_h: i32,
    area_x: i32,
    area_y: i32,
    area_w: i32,
    area_h: i32,
    dst_w: usize,
    dst_h: usize,
) -> Vec<u8> {
    let col_start = bounds(dst_w, area_w.max(1) as usize);
    let row_start = bounds(dst_h, area_h.max(1) as usize);
    let mut pixels = vec![0u8; dst_w * dst_h * 4];
    let off_x = src_x - area_x;
    let off_y = src_y - area_y;

    for row in 0..dst_h {
        let rs = row_start[row] as i32;
        let re = (row_start[row + 1] as i32).max(rs + 1);
        let cy0 = rs.max(off_y);
        let cy1 = re.min(off_y + src_h);
        for col in 0..dst_w {
            let cs = col_start[col] as i32;
            let ce = (col_start[col + 1] as i32).max(cs + 1);
            let cx0 = cs.max(off_x);
            let cx1 = ce.min(off_x + src_w);
            let q = (row * dst_w + col) * 4;
            if cx1 <= cx0 || cy1 <= cy0 {
                pixels[q + 3] = 0xFF;
                continue;
            }
            let n = ((cx1 - cx0) * (cy1 - cy0)) as u32;
            let mut b = 0u32;
            let mut g = 0u32;
            let mut r = 0u32;
            for sy in cy0..cy1 {
                let row_off = (sy - off_y) as usize * src_stride;
                for sx in cx0..cx1 {
                    let p = row_off + (sx - off_x) as usize * 4;
                    if p + 2 < src.len() {
                        b += src[p] as u32;
                        g += src[p + 1] as u32;
                        r += src[p + 2] as u32;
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

/// Alpha-composites a premultiplied ARGB cursor (`u32` pixels) onto BGRA target buffer.
pub fn composite_premultiplied_cursor(
    target: &mut [u8],
    target_w: i32,
    target_h: i32,
    area_x: i32,
    area_y: i32,
    area_w: i32,
    cursor_x: i32,
    cursor_y: i32,
    cursor_w: u16,
    cursor_h: u16,
    xhot: u16,
    yhot: u16,
    cursor_pixels: &[u32],
) {
    if cursor_w == 0 || cursor_h == 0 || area_w <= 0 || cursor_pixels.is_empty() {
        return;
    }
    let scale = (target_w as f64) / (area_w as f64);
    let size = if scale < 1.0 {
        (32.0 * scale).max(12.0) / 32.0
    } else {
        1.0
    };
    let w = ((cursor_w as f64 * size).round() as i32).max(1);
    let h = ((cursor_h as f64 * size).round() as i32).max(1);
    let left = (((cursor_x - area_x) as f64) * scale - (xhot as f64) * size).round() as i32;
    let top = (((cursor_y - area_y) as f64) * scale - (yhot as f64) * size).round() as i32;

    for py in 0..h {
        let ty = top + py;
        if ty < 0 || ty >= target_h {
            continue;
        }
        let sy = ((py as f64 / size) as usize).min((cursor_h as usize) - 1);
        for px in 0..w {
            let tx = left + px;
            if tx < 0 || tx >= target_w {
                continue;
            }
            let sx = ((px as f64 / size) as usize).min((cursor_w as usize) - 1);
            let idx = sy * (cursor_w as usize) + sx;
            let Some(&argb) = cursor_pixels.get(idx) else {
                continue;
            };
            let a = argb >> 24;
            if a == 0 {
                continue;
            }
            let q = ((ty * target_w + tx) as usize) * 4;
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
        conn: RustConnection,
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
                conn,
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
        match &self.backend {
            GrabBackend::Wayland => {
                let cap =
                    capture_wayland_screencopy(self.x, self.y, self.area_width, self.area_height, 1)?;
                let pixels = box_average_bgra(
                    &cap.bgra,
                    (cap.width as usize) * 4,
                    self.x,
                    self.y,
                    cap.width,
                    cap.height,
                    self.x,
                    self.y,
                    self.area_width,
                    self.area_height,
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
                let root_w = geom.width as i32;
                let root_h = geom.height as i32;
                let x0 = self.x.max(0);
                let y0 = self.y.max(0);
                let x1 = (self.x + self.area_width).min(root_w);
                let y1 = (self.y + self.area_height).min(root_h);
                let rw = x1 - x0;
                let rh = y1 - y0;
                if rw <= 0 || rh <= 0 {
                    return None;
                }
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
                    &img.data,
                    stride,
                    x0,
                    y0,
                    rw,
                    rh,
                    self.x,
                    self.y,
                    self.area_width,
                    self.area_height,
                    self.width as usize,
                    self.height as usize,
                );
                if *pointer
                    && let Ok(c) = xfixes::get_cursor_image(conn)
                    && let Ok(cur) = c.reply()
                {
                    composite_premultiplied_cursor(
                        &mut pixels,
                        self.width,
                        self.height,
                        self.x,
                        self.y,
                        self.area_width,
                        cur.x as i32,
                        cur.y as i32,
                        cur.width,
                        cur.height,
                        cur.xhot,
                        cur.yhot,
                        &cur.cursor_image,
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
        let dst = box_average_bgra(&src, 16, 0, 0, 4, 4, 0, 0, 4, 4, 2, 2);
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
        composite_premultiplied_cursor(&mut target, 1, 1, 0, 0, 1, 0, 0, 1, 1, 0, 0, &[argb]);
        let keep = 255 - 128;
        assert_eq!(target[0], (64 + 100 * keep / 255) as u8);
        assert_eq!(target[1], (100 * keep / 255) as u8);
        assert_eq!(target[2], (128 + 100 * keep / 255) as u8);
    }
}
