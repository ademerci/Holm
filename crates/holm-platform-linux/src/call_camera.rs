//! V4L2 camera capture (`V4l2Camera`) and `LinuxCallMediaPlatform` (`LinuxCallCamera.cs`).

use std::ffi::CString;
use std::path::Path;
use std::ptr;
use std::sync::Mutex;

use holm_core::diag::Diag;
use holm_platform::{
    BoxFuture, CallDevice, CallDeviceProblem, CallMediaPlatform, CallSamples, CameraCapture,
    CameraFrame, MicrophoneCapture, SpeakerOutput,
};

use crate::call_audio::PulseCallStream;

// Kernel ABI for 64-bit systems (`videodev2.h`).
pub const CAPABILITY_SIZE: usize = 104;
pub const FORMAT_DESC_SIZE: usize = 64;
pub const FORMAT_SIZE: usize = 208;
pub const REQUEST_BUFFERS_SIZE: usize = 20;
pub const BUFFER_SIZE: usize = 88;
pub const FRAME_SIZE_ENUM_SIZE: usize = 44;
pub const STREAM_PARM_SIZE: usize = 204;

pub const fn io(direction: u32, number: usize, size: usize) -> usize {
    ((direction as usize) << 30) | (size << 16) | (('V' as usize) << 8) | number
}
pub const fn io_r(number: usize, size: usize) -> usize {
    io(2, number, size)
}
pub const fn io_w(number: usize, size: usize) -> usize {
    io(1, number, size)
}
pub const fn io_rw(number: usize, size: usize) -> usize {
    io(3, number, size)
}

pub const QUERY_CAP: usize = io_r(0, CAPABILITY_SIZE);
pub const ENUM_FORMAT: usize = io_rw(2, FORMAT_DESC_SIZE);
pub const SET_FORMAT: usize = io_rw(5, FORMAT_SIZE);
pub const REQUEST_BUFFERS: usize = io_rw(8, REQUEST_BUFFERS_SIZE);
pub const QUERY_BUFFER: usize = io_rw(9, BUFFER_SIZE);
pub const QUEUE_BUFFER: usize = io_rw(15, BUFFER_SIZE);
pub const DEQUEUE_BUFFER: usize = io_rw(17, BUFFER_SIZE);
pub const STREAM_ON: usize = io_w(18, std::mem::size_of::<i32>());
pub const STREAM_OFF: usize = io_w(19, std::mem::size_of::<i32>());
pub const SET_PARM: usize = io_rw(22, STREAM_PARM_SIZE);
pub const ENUM_FRAME_SIZES: usize = io_rw(74, FRAME_SIZE_ENUM_SIZE);

const CAP_VIDEO_CAPTURE: u32 = 0x1;
const CAP_STREAMING: u32 = 0x0400_0000;
const CAP_DEVICE_CAPS: u32 = 0x8000_0000;
const TYPE_VIDEO_CAPTURE: i32 = 1;
const MEMORY_MMAP: i32 = 1;
const FRAME_SIZE_DISCRETE: i32 = 1;
pub const YUYV: u32 = 0x5659_5559; // 'YUYV'
pub const MJPEG: u32 = 0x4750_4A4D; // 'MJPG'
const BUFFERS: i32 = 4;
const FRAMES_PER_SECOND: i32 = 15;
const MAX_FRAME_DIM: usize = 4096;

struct V4l2Inner {
    fd: i32,
    width: i32,
    height: i32,
    stride: usize,
    format: u32,
    maps: Vec<(*mut libc::c_void, usize)>,
    disposed: bool,
    dead: bool,
}

unsafe impl Send for V4l2Inner {}

impl V4l2Inner {
    fn cleanup_buffers(&mut self) {
        let mut kind = TYPE_VIDEO_CAPTURE;
        unsafe {
            libc::ioctl(self.fd, STREAM_OFF as libc::Ioctl, &mut kind);
        }
        for (addr, len) in self.maps.drain(..) {
            unsafe {
                libc::munmap(addr, len);
            }
        }
        release_buffers(self.fd);
    }
}

impl Drop for V4l2Inner {
    fn drop(&mut self) {
        if !self.disposed {
            self.disposed = true;
            self.cleanup_buffers();
            unsafe {
                libc::close(self.fd);
            }
        }
    }
}

/// V4L2 camera capture handle (`V4l2Camera`).
pub struct V4l2Camera {
    inner: Mutex<V4l2Inner>,
}

impl V4l2Camera {
    pub fn open(max_width: i32, max_height: i32) -> CallDevice<Box<dyn CameraCapture>> {
        if max_width <= 0 || max_height <= 0 {
            return CallDevice::fail(CallDeviceProblem::Failed);
        }
        let mut any = false;
        let mut denied = false;
        let mut busy = false;

        for i in 0..64 {
            let path = format!("/dev/video{i}");
            if !Path::new(&path).exists() {
                continue;
            }
            any = true;
            let Ok(c_path) = CString::new(path.as_str()) else {
                continue;
            };
            let fd = unsafe {
                libc::open(
                    c_path.as_ptr(),
                    libc::O_RDWR | libc::O_NONBLOCK | libc::O_CLOEXEC,
                )
            };
            if fd < 0 {
                let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
                denied |= err == libc::EACCES;
                busy |= err == libc::EBUSY;
                continue;
            }
            match Self::start(fd, max_width, max_height, &mut busy) {
                Ok(cam) => {
                    let guard = cam.inner.lock().unwrap_or_else(|e| e.into_inner());
                    let fmt_name = if guard.format == YUYV { "YUYV" } else { "MJPG" };
                    Diag::log(&format!(
                        "Call camera: {path}, {}×{} {fmt_name}",
                        guard.width, guard.height
                    ));
                    drop(guard);
                    return CallDevice::ok(Box::new(cam) as Box<dyn CameraCapture>);
                }
                Err(msg) => {
                    if let Some(m) = msg {
                        Diag::log(&format!("Call camera {path}: {m}"));
                    }
                    unsafe {
                        libc::close(fd);
                    }
                }
            }
        }

        let problem = if busy {
            CallDeviceProblem::InUse
        } else if denied {
            CallDeviceProblem::Blocked
        } else if any {
            CallDeviceProblem::Failed
        } else {
            CallDeviceProblem::Missing
        };
        CallDevice::fail(problem)
    }

    fn start(
        fd: i32,
        max_width: i32,
        max_height: i32,
        busy: &mut bool,
    ) -> Result<Self, Option<String>> {
        let mut cap = [0u8; CAPABILITY_SIZE];
        if !control(fd, QUERY_CAP, &mut cap) {
            return Err(None);
        }
        let mut caps = read_u32_le(&cap, 84);
        if (caps & CAP_DEVICE_CAPS) != 0 {
            caps = read_u32_le(&cap, 88);
        }
        if (caps & CAP_VIDEO_CAPTURE) == 0 || (caps & CAP_STREAMING) == 0 {
            return Err(None);
        }

        let mut formats = Vec::new();
        let mut desc = [0u8; FORMAT_DESC_SIZE];
        for index in 0..64i32 {
            desc.fill(0);
            write_i32_le(&mut desc, 0, index);
            write_i32_le(&mut desc, 4, TYPE_VIDEO_CAPTURE);
            if !control(fd, ENUM_FORMAT, &mut desc) {
                break;
            }
            formats.push(read_u32_le(&desc, 44));
        }
        let wanted = if formats.contains(&YUYV) {
            YUYV
        } else if formats.contains(&MJPEG) {
            MJPEG
        } else {
            0
        };
        if wanted == 0 {
            return Err(None);
        }

        let (mut width, mut height) =
            Self::choose_size(&frame_sizes(fd, wanted), max_width, max_height);
        let mut format = [0u8; FORMAT_SIZE];
        write_i32_le(&mut format, 0, TYPE_VIDEO_CAPTURE);
        write_i32_le(&mut format, 8, width);
        write_i32_le(&mut format, 12, height);
        write_u32_le(&mut format, 16, wanted);
        if !control(fd, SET_FORMAT, &mut format) {
            *busy |= last_errno() == libc::EBUSY;
            return Err(None);
        }

        width = read_i32_le(&format, 8);
        height = read_i32_le(&format, 12);
        let got = read_u32_le(&format, 16);
        let mut stride = read_i32_le(&format, 24);
        if (got != YUYV && got != MJPEG)
            || width <= 0
            || height <= 0
            || width as usize > MAX_FRAME_DIM
            || height as usize > MAX_FRAME_DIM
        {
            return Err(None);
        }
        if got == YUYV && stride < width * 2 {
            stride = width * 2;
        }
        let stride_usize = stride.max(0) as usize;

        let mut parm = [0u8; STREAM_PARM_SIZE];
        write_i32_le(&mut parm, 0, TYPE_VIDEO_CAPTURE);
        write_i32_le(&mut parm, 12, 1);
        write_i32_le(&mut parm, 16, FRAMES_PER_SECOND);
        control(fd, SET_PARM, &mut parm);

        let mut request = [0u8; REQUEST_BUFFERS_SIZE];
        write_i32_le(&mut request, 0, BUFFERS);
        write_i32_le(&mut request, 4, TYPE_VIDEO_CAPTURE);
        write_i32_le(&mut request, 8, MEMORY_MMAP);
        if !control(fd, REQUEST_BUFFERS, &mut request) {
            *busy |= last_errno() == libc::EBUSY;
            return Err(None);
        }
        let count = read_i32_le(&request, 0);
        if count < 2 {
            return Err(None);
        }

        let mut maps: Vec<(*mut libc::c_void, usize)> = Vec::new();
        let mut buffer = [0u8; BUFFER_SIZE];
        for index in 0..count {
            describe(&mut buffer, index);
            if !control(fd, QUERY_BUFFER, &mut buffer) {
                unmap_and_release(fd, &mut maps);
                return Err(Some(format!("QUERYBUF {}", last_errno())));
            }
            let offset = read_u32_le(&buffer, 64) as libc::off_t;
            let length = read_u32_le(&buffer, 72) as usize;
            let address = unsafe {
                libc::mmap(
                    ptr::null_mut(),
                    length,
                    libc::PROT_READ,
                    libc::MAP_SHARED,
                    fd,
                    offset,
                )
            };
            if address == libc::MAP_FAILED {
                unmap_and_release(fd, &mut maps);
                return Err(Some(format!("mmap {}", last_errno())));
            }
            maps.push((address, length));
            if !control(fd, QUEUE_BUFFER, &mut buffer) {
                unmap_and_release(fd, &mut maps);
                return Err(Some(format!("QBUF {}", last_errno())));
            }
        }

        let mut stream_type = TYPE_VIDEO_CAPTURE;
        if unsafe { libc::ioctl(fd, STREAM_ON as libc::Ioctl, &mut stream_type) } < 0 {
            let err = last_errno();
            *busy |= err == libc::EBUSY;
            unmap_and_release(fd, &mut maps);
            return Err(Some(format!("STREAMON {err}")));
        }

        Ok(Self {
            inner: Mutex::new(V4l2Inner {
                fd,
                width,
                height,
                stride: stride_usize,
                format: got,
                maps,
                disposed: false,
                dead: false,
            }),
        })
    }

    /// The largest offered size that fits; the smallest when none fits; the call's size when nothing is listed.
    pub fn choose_size(sizes: &[(i32, i32)], max_width: i32, max_height: i32) -> (i32, i32) {
        let mut best: Option<(i32, i32)> = None;
        let mut smallest: Option<(i32, i32)> = None;
        for &(w, h) in sizes {
            if w <= 0 || h <= 0 {
                continue;
            }
            let area = i64::from(w) * i64::from(h);
            if smallest.is_none_or(|(sw, sh)| area < i64::from(sw) * i64::from(sh)) {
                smallest = Some((w, h));
            }
            if w <= max_width
                && h <= max_height
                && best.is_none_or(|(bw, bh)| area > i64::from(bw) * i64::from(bh))
            {
                best = Some((w, h));
            }
        }
        best.or(smallest).unwrap_or((max_width, max_height))
    }

    /// YUYV (4:2:2, BT.601, limited range) to BGRA with opaque alpha, rows of `stride` bytes.
    pub fn yuyv_to_bgra(
        source: &[u8],
        width: usize,
        height: usize,
        stride: usize,
        target: &mut [u8],
    ) {
        for y in 0..height {
            let row_start = y * stride;
            let Some(row) = source.get(row_start..row_start + width * 2) else {
                break;
            };
            let out_start = y * width * 4;
            let Some(output) = target.get_mut(out_start..out_start + width * 4) else {
                break;
            };
            let mut x = 0usize;
            while x + 1 < width {
                let i = x * 2;
                let u = i32::from(row[i + 1]) - 128;
                let v = i32::from(row[i + 3]) - 128;
                yuyv_pixel(i32::from(row[i]), u, v, &mut output[x * 4..x * 4 + 4]);
                yuyv_pixel(
                    i32::from(row[i + 2]),
                    u,
                    v,
                    &mut output[(x + 1) * 4..(x + 1) * 4 + 4],
                );
                x += 2;
            }
            if (width & 1) != 0 {
                let i = (width - 1) * 2;
                let out_off = (width - 1) * 4;
                yuyv_pixel(i32::from(row[i]), 0, 0, &mut output[out_off..out_off + 4]);
            }
        }
    }
}

impl CameraCapture for V4l2Camera {
    fn next(&self, timeout_ms: i32) -> Option<CameraFrame> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.disposed || inner.dead {
            return None;
        }
        let mut pfd = libc::pollfd {
            fd: inner.fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let ready = unsafe { libc::poll(&mut pfd, 1, timeout_ms.max(0)) };
        if ready <= 0 {
            return None;
        }

        let mut buffer = [0u8; BUFFER_SIZE];
        describe(&mut buffer, 0);
        if !control(inner.fd, DEQUEUE_BUFFER, &mut buffer) {
            let err = last_errno();
            if err != libc::EAGAIN && err != libc::EINVAL {
                inner.dead = true;
                Diag::log(&format!("Call camera: stopped, error {err}"));
            }
            return None;
        }

        let index = read_i32_le(&buffer, 0);
        let used = read_i32_le(&buffer, 8);
        let frame = if index >= 0 && (index as usize) < inner.maps.len() {
            let (addr, length) = inner.maps[index as usize];
            let byte_len = (used.max(0) as usize).min(length);
            let data = unsafe { std::slice::from_raw_parts(addr.cast::<u8>(), byte_len) };
            if inner.format == YUYV {
                from_yuyv(data, inner.width, inner.height, inner.stride)
            } else {
                from_jpeg(data)
            }
        } else {
            None
        };

        if !control(inner.fd, QUEUE_BUFFER, &mut buffer) && last_errno() == libc::ENODEV {
            inner.dead = true;
        }
        frame
    }
}

fn from_yuyv(data: &[u8], width: i32, height: i32, stride: usize) -> Option<CameraFrame> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let w = width as usize;
    let h = height as usize;
    let needed = stride.checked_mul(h - 1)?.checked_add(w.checked_mul(2)?)?;
    if data.len() < needed {
        return None;
    }
    let bgra_len = w.checked_mul(h)?.checked_mul(4)?;
    let mut bgra = vec![0u8; bgra_len];
    V4l2Camera::yuyv_to_bgra(data, w, h, stride, &mut bgra);
    Some(CameraFrame {
        width,
        height,
        bgra,
    })
}

#[inline]
fn yuyv_pixel(luma: i32, u: i32, v: i32, bgra: &mut [u8]) {
    let c = 298 * (luma - 16);
    bgra[0] = ((c + 516 * u + 128) >> 8).clamp(0, 255) as u8;
    bgra[1] = ((c - 100 * u - 208 * v + 128) >> 8).clamp(0, 255) as u8;
    bgra[2] = ((c + 409 * v + 128) >> 8).clamp(0, 255) as u8;
    bgra[3] = 255;
}

fn frame_sizes(fd: i32, format: u32) -> Vec<(i32, i32)> {
    let mut sizes = Vec::new();
    let mut size = [0u8; FRAME_SIZE_ENUM_SIZE];
    for index in 0..128i32 {
        size.fill(0);
        write_i32_le(&mut size, 0, index);
        write_u32_le(&mut size, 4, format);
        if !control(fd, ENUM_FRAME_SIZES, &mut size) {
            break;
        }
        if read_i32_le(&size, 8) != FRAME_SIZE_DISCRETE {
            break;
        }
        sizes.push((read_i32_le(&size, 12), read_i32_le(&size, 16)));
    }
    sizes
}

fn describe(buffer: &mut [u8; BUFFER_SIZE], index: i32) {
    buffer.fill(0);
    write_i32_le(buffer, 0, index);
    write_i32_le(buffer, 4, TYPE_VIDEO_CAPTURE);
    write_i32_le(buffer, 60, MEMORY_MMAP);
}

fn release_buffers(fd: i32) {
    let mut request = [0u8; REQUEST_BUFFERS_SIZE];
    write_i32_le(&mut request, 4, TYPE_VIDEO_CAPTURE);
    write_i32_le(&mut request, 8, MEMORY_MMAP);
    control(fd, REQUEST_BUFFERS, &mut request);
}

fn unmap_and_release(fd: i32, maps: &mut Vec<(*mut libc::c_void, usize)>) {
    for (addr, len) in maps.drain(..) {
        unsafe {
            libc::munmap(addr, len);
        }
    }
    release_buffers(fd);
}

fn control(fd: i32, request: usize, data: &mut [u8]) -> bool {
    loop {
        if unsafe { libc::ioctl(fd, request as libc::Ioctl, data.as_mut_ptr()) } >= 0 {
            return true;
        }
        if last_errno() != libc::EINTR {
            return false;
        }
    }
}

fn last_errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

fn read_i32_le(buf: &[u8], off: usize) -> i32 {
    i32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
}

fn read_u32_le(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
}

fn write_i32_le(buf: &mut [u8], off: usize, val: i32) {
    buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
}

fn write_u32_le(buf: &mut [u8], off: usize, val: u32) {
    buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
}

/// Video calls on Linux: the camera through V4L2, the microphone and speakers through PulseAudio or PipeWire.
#[derive(Debug, Default)]
pub struct LinuxCallMediaPlatform;

impl LinuxCallMediaPlatform {
    pub fn new() -> Self {
        Self
    }
}

impl CallMediaPlatform for LinuxCallMediaPlatform {
    fn is_supported(&self) -> bool {
        true
    }

    fn open_camera_async(
        &self,
        max_width: i32,
        max_height: i32,
    ) -> BoxFuture<'_, CallDevice<Box<dyn CameraCapture>>> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let spawned = std::thread::Builder::new()
            .name("holm-call-cam-open".to_string())
            .spawn(move || {
                let _ = tx.send(V4l2Camera::open(max_width, max_height));
            });
        if spawned.is_err() {
            return Box::pin(std::future::ready(CallDevice::fail(
                CallDeviceProblem::Failed,
            )));
        }
        Box::pin(async move {
            rx.await
                .unwrap_or_else(|_| CallDevice::fail(CallDeviceProblem::Failed))
        })
    }

    fn open_microphone_async(
        &self,
        sample_rate: i32,
        samples: CallSamples,
    ) -> BoxFuture<'_, CallDevice<Box<dyn MicrophoneCapture>>> {
        PulseCallStream::open_microphone_async(sample_rate, samples)
    }

    fn open_speaker_async(
        &self,
        sample_rate: i32,
    ) -> BoxFuture<'_, CallDevice<Box<dyn SpeakerOutput>>> {
        PulseCallStream::open_speaker_async(sample_rate)
    }
}

// ============================================================================
// Pure-Rust baseline JPEG / MJPEG decoder (SOF0, 8-bit, 1 or 3 components)
// ============================================================================

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27,
    20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58,
    59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

#[derive(Clone)]
struct HuffTable {
    min_code: [i32; 17],
    max_code: [i32; 17],
    val_ptr: [usize; 17],
    values: Vec<u8>,
}

impl HuffTable {
    fn from_bits_and_vals(bits: &[u8; 16], vals: &[u8]) -> Option<Self> {
        let mut total = 0usize;
        for &b in bits {
            total += b as usize;
        }
        if total != vals.len() || total > 256 {
            return None;
        }
        let mut min_code = [0i32; 17];
        let mut max_code = [-1i32; 17];
        let mut val_ptr = [0usize; 17];
        let mut code = 0i32;
        let mut ptr = 0usize;
        for len in 1..=16usize {
            let count = bits[len - 1] as usize;
            val_ptr[len] = ptr;
            if count > 0 {
                min_code[len] = code;
                code += count as i32;
                max_code[len] = code - 1;
                ptr += count;
            }
            code <<= 1;
        }
        Some(Self {
            min_code,
            max_code,
            val_ptr,
            values: vals.to_vec(),
        })
    }
}

struct JpegComponent {
    id: u8,
    h_samp: usize,
    v_samp: usize,
    qt_id: usize,
    dc_table: usize,
    ac_table: usize,
    dc_pred: i32,
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    bits: u8,
    marker: Option<u8>,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], pos: usize) -> Self {
        Self {
            data,
            pos,
            buf: 0,
            bits: 0,
            marker: None,
        }
    }

    fn next_byte(&mut self) -> Option<u8> {
        if self.marker.is_some() || self.pos >= self.data.len() {
            return None;
        }
        let b = self.data[self.pos];
        self.pos += 1;
        if b != 0xFF {
            return Some(b);
        }
        while self.pos < self.data.len() && self.data[self.pos] == 0xFF {
            self.pos += 1;
        }
        if self.pos >= self.data.len() {
            return None;
        }
        let next = self.data[self.pos];
        self.pos += 1;
        if next == 0x00 {
            return Some(0xFF);
        }
        self.marker = Some(next);
        None
    }

    fn fill(&mut self, need: u8) -> bool {
        while self.bits < need {
            let Some(b) = self.next_byte() else {
                return false;
            };
            self.buf = (self.buf << 8) | u32::from(b);
            self.bits += 8;
        }
        true
    }

    fn read_bits(&mut self, n: u8) -> Option<i32> {
        if n == 0 {
            return Some(0);
        }
        if !self.fill(n) {
            return None;
        }
        let shift = self.bits - n;
        let val = (self.buf >> shift) & ((1u32 << n) - 1);
        self.bits -= n;
        Some(val as i32)
    }

    fn read_signed(&mut self, n: u8) -> Option<i32> {
        if n == 0 {
            return Some(0);
        }
        let v = self.read_bits(n)?;
        let half = 1i32 << (n - 1);
        Some(if v < half { v - ((1i32 << n) - 1) } else { v })
    }

    fn decode_huff(&mut self, table: &HuffTable) -> Option<u8> {
        let mut code = 0i32;
        for len in 1..=16usize {
            let bit = self.read_bits(1)?;
            code = (code << 1) | bit;
            if code <= table.max_code[len] {
                let idx = table.val_ptr[len] + (code - table.min_code[len]) as usize;
                return table.values.get(idx).copied();
            }
        }
        None
    }

    fn reset_restart(&mut self) {
        self.buf = 0;
        self.bits = 0;
        if let Some(m) = self.marker
            && (0xD0..=0xD7).contains(&m)
        {
            self.marker = None;
        } else {
            while self.pos + 1 < self.data.len() {
                if self.data[self.pos] == 0xFF && (0xD0..=0xD7).contains(&self.data[self.pos + 1]) {
                    self.pos += 2;
                    break;
                }
                self.pos += 1;
            }
            self.marker = None;
        }
    }
}

/// Decodes a baseline MJPEG/JPEG frame into packed `BGRA` pixels (`<= 4096×4096`).
pub fn from_jpeg(data: &[u8]) -> Option<CameraFrame> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }

    let mut dqt: [Option<[i32; 64]>; 4] = [None, None, None, None];
    let mut dc_huff: [Option<HuffTable>; 4] = [None, None, None, None];
    let mut ac_huff: [Option<HuffTable>; 4] = [None, None, None, None];
    let mut width = 0usize;
    let mut height = 0usize;
    let mut comps: Vec<JpegComponent> = Vec::new();
    let mut restart_interval = 0usize;

    let mut pos = 2usize;
    while pos < data.len() {
        while pos < data.len() && data[pos] != 0xFF {
            pos += 1;
        }
        while pos < data.len() && data[pos] == 0xFF {
            pos += 1;
        }
        if pos >= data.len() {
            return None;
        }
        let marker = data[pos];
        pos += 1;
        if marker == 0xD9 {
            return None;
        }
        if marker == 0x00 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if pos + 2 > data.len() {
            return None;
        }
        let seg_len = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > data.len() {
            return None;
        }
        let seg = &data[pos + 2..pos + seg_len];
        pos += seg_len;

        match marker {
            0xDB => {
                // DQT
                let mut i = 0;
                while i < seg.len() {
                    let info = seg[i];
                    i += 1;
                    let pq = info >> 4;
                    let tq = (info & 0x0F) as usize;
                    if tq >= 4 {
                        return None;
                    }
                    let mut tbl = [0i32; 64];
                    if pq == 0 {
                        if i + 64 > seg.len() {
                            return None;
                        }
                        for (k, &v) in seg[i..i + 64].iter().enumerate() {
                            tbl[ZIGZAG[k]] = i32::from(v);
                        }
                        i += 64;
                    } else if pq == 1 {
                        if i + 128 > seg.len() {
                            return None;
                        }
                        for k in 0..64 {
                            let v = u16::from_be_bytes([seg[i + k * 2], seg[i + k * 2 + 1]]);
                            tbl[ZIGZAG[k]] = i32::from(v);
                        }
                        i += 128;
                    } else {
                        return None;
                    }
                    dqt[tq] = Some(tbl);
                }
            }
            0xC0 => {
                // SOF0 (Baseline DCT)
                if seg.len() < 6 || seg[0] != 8 {
                    return None;
                }
                height = u16::from_be_bytes([seg[1], seg[2]]) as usize;
                width = u16::from_be_bytes([seg[3], seg[4]]) as usize;
                if width == 0 || height == 0 || width > MAX_FRAME_DIM || height > MAX_FRAME_DIM {
                    return None;
                }
                let nc = seg[5] as usize;
                if (nc != 1 && nc != 3) || seg.len() != 6 + nc * 3 {
                    return None;
                }
                comps.clear();
                for c in 0..nc {
                    let id = seg[6 + c * 3];
                    let hv = seg[7 + c * 3];
                    let qt_id = seg[8 + c * 3] as usize;
                    let h_samp = (hv >> 4) as usize;
                    let v_samp = (hv & 0x0F) as usize;
                    if !(1..=4).contains(&h_samp) || !(1..=4).contains(&v_samp) || qt_id >= 4 {
                        return None;
                    }
                    comps.push(JpegComponent {
                        id,
                        h_samp,
                        v_samp,
                        qt_id,
                        dc_table: 0,
                        ac_table: 0,
                        dc_pred: 0,
                    });
                }
            }
            0xC4 => {
                // DHT
                let mut i = 0;
                while i < seg.len() {
                    if i + 17 > seg.len() {
                        return None;
                    }
                    let tc_th = seg[i];
                    let tc = tc_th >> 4;
                    let th = (tc_th & 0x0F) as usize;
                    if th >= 4 || tc > 1 {
                        return None;
                    }
                    let bits: [u8; 16] = seg[i + 1..i + 17].try_into().ok()?;
                    let count: usize = bits.iter().map(|&b| b as usize).sum();
                    if i + 17 + count > seg.len() {
                        return None;
                    }
                    let tbl = HuffTable::from_bits_and_vals(&bits, &seg[i + 17..i + 17 + count])?;
                    if tc == 0 {
                        dc_huff[th] = Some(tbl);
                    } else {
                        ac_huff[th] = Some(tbl);
                    }
                    i += 17 + count;
                }
            }
            0xDD => {
                // DRI
                if seg.len() != 2 {
                    return None;
                }
                restart_interval = u16::from_be_bytes([seg[0], seg[1]]) as usize;
            }
            0xDA => {
                // SOS
                if comps.is_empty() || seg.is_empty() {
                    return None;
                }
                let ns = seg[0] as usize;
                if ns != comps.len() || seg.len() != 1 + ns * 2 + 3 {
                    return None;
                }
                for j in 0..ns {
                    let cid = seg[1 + j * 2];
                    let td_ta = seg[2 + j * 2];
                    let comp = comps.iter_mut().find(|c| c.id == cid)?;
                    comp.dc_table = (td_ta >> 4) as usize;
                    comp.ac_table = (td_ta & 0x0F) as usize;
                    if comp.dc_table >= 4 || comp.ac_table >= 4 {
                        return None;
                    }
                }
                ensure_default_mjpeg_huffman(&mut dc_huff, &mut ac_huff);
                return decode_scan(
                    data,
                    pos,
                    width,
                    height,
                    &mut comps,
                    &dqt,
                    &dc_huff,
                    &ac_huff,
                    restart_interval,
                );
            }
            // Unsupported SOF types (e.g. progressive SOF2)
            0xC1..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => return None,
            _ => {}
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn decode_scan(
    data: &[u8],
    scan_start: usize,
    width: usize,
    height: usize,
    comps: &mut [JpegComponent],
    dqt: &[Option<[i32; 64]>; 4],
    dc_huff: &[Option<HuffTable>; 4],
    ac_huff: &[Option<HuffTable>; 4],
    restart_interval: usize,
) -> Option<CameraFrame> {
    let max_h = comps.iter().map(|c| c.h_samp).max()?;
    let max_v = comps.iter().map(|c| c.v_samp).max()?;
    let mcu_w = max_h * 8;
    let mcu_h = max_v * 8;
    let mcus_x = width.div_ceil(mcu_w);
    let mcus_y = height.div_ceil(mcu_h);

    for c in comps.iter() {
        dqt[c.qt_id].as_ref()?;
        dc_huff[c.dc_table].as_ref()?;
        ac_huff[c.ac_table].as_ref()?;
    }

    let bgra_len = width.checked_mul(height)?.checked_mul(4)?;
    let mut bgra = vec![0u8; bgra_len];
    let mut reader = BitReader::new(data, scan_start);
    let mut mcu_count = 0usize;

    let mut comp_bufs: Vec<Vec<u8>> = comps
        .iter()
        .map(|c| vec![0u8; c.h_samp * c.v_samp * 64])
        .collect();

    for my in 0..mcus_y {
        for mx in 0..mcus_x {
            if restart_interval > 0 && mcu_count > 0 && mcu_count.is_multiple_of(restart_interval) {
                reader.reset_restart();
                for c in comps.iter_mut() {
                    c.dc_pred = 0;
                }
            }
            mcu_count += 1;

            for (ci, comp) in comps.iter_mut().enumerate() {
                let qt = dqt[comp.qt_id].as_ref()?;
                let dc_t = dc_huff[comp.dc_table].as_ref()?;
                let ac_t = ac_huff[comp.ac_table].as_ref()?;
                let buf_w = comp.h_samp * 8;

                for by in 0..comp.v_samp {
                    for bx in 0..comp.h_samp {
                        let mut block = [0i32; 64];
                        let s = reader.decode_huff(dc_t)?;
                        let dc_cat = s & 0x0F;
                        if dc_cat > 11 {
                            return None;
                        }
                        let diff = reader.read_signed(dc_cat)?;
                        comp.dc_pred = comp.dc_pred.wrapping_add(diff);
                        block[0] = comp.dc_pred * qt[0];

                        let mut k = 1usize;
                        while k < 64 {
                            let rs = reader.decode_huff(ac_t)?;
                            if rs == 0 {
                                break;
                            }
                            let run = (rs >> 4) as usize;
                            let size = rs & 0x0F;
                            if size == 0 {
                                if run == 15 {
                                    k += 16;
                                    continue;
                                }
                                break;
                            }
                            k += run;
                            if k >= 64 || size > 11 {
                                return None;
                            }
                            let ac = reader.read_signed(size)?;
                            let zz = ZIGZAG[k];
                            block[zz] = ac * qt[zz];
                            k += 1;
                        }

                        let pixels = idct_8x8(&block);
                        for py in 0..8 {
                            let dst_off = (by * 8 + py) * buf_w + bx * 8;
                            comp_bufs[ci][dst_off..dst_off + 8]
                                .copy_from_slice(&pixels[py * 8..py * 8 + 8]);
                        }
                    }
                }
            }

            let base_x = mx * mcu_w;
            let base_y = my * mcu_h;
            let copy_w = (width - base_x).min(mcu_w);
            let copy_h = (height - base_y).min(mcu_h);

            if comps.len() == 1 {
                let c0 = &comps[0];
                let w0 = c0.h_samp * 8;
                for py in 0..copy_h {
                    let sy = (py * c0.v_samp) / max_v;
                    let row_off = ((base_y + py) * width + base_x) * 4;
                    for px in 0..copy_w {
                        let sx = (px * c0.h_samp) / max_h;
                        let y = comp_bufs[0][sy * w0 + sx];
                        let q = row_off + px * 4;
                        bgra[q] = y;
                        bgra[q + 1] = y;
                        bgra[q + 2] = y;
                        bgra[q + 3] = 255;
                    }
                }
            } else {
                let (h0, v0) = (comps[0].h_samp, comps[0].v_samp);
                let (h1, v1) = (comps[1].h_samp, comps[1].v_samp);
                let (h2, v2) = (comps[2].h_samp, comps[2].v_samp);
                let (w0, w1, w2) = (h0 * 8, h1 * 8, h2 * 8);
                for py in 0..copy_h {
                    let sy0 = (py * v0) / max_v;
                    let sy1 = (py * v1) / max_v;
                    let sy2 = (py * v2) / max_v;
                    let row_off = ((base_y + py) * width + base_x) * 4;
                    for px in 0..copy_w {
                        let sx0 = (px * h0) / max_h;
                        let sx1 = (px * h1) / max_h;
                        let sx2 = (px * h2) / max_h;
                        let y = i32::from(comp_bufs[0][sy0 * w0 + sx0]);
                        let cb = i32::from(comp_bufs[1][sy1 * w1 + sx1]) - 128;
                        let cr = i32::from(comp_bufs[2][sy2 * w2 + sx2]) - 128;
                        let r = (y + ((91881 * cr + 32768) >> 16)).clamp(0, 255) as u8;
                        let g = (y - ((22554 * cb + 46802 * cr - 32768) >> 16)).clamp(0, 255)
                            as u8;
                        let b = (y + ((116130 * cb + 32768) >> 16)).clamp(0, 255) as u8;
                        let q = row_off + px * 4;
                        bgra[q] = b;
                        bgra[q + 1] = g;
                        bgra[q + 2] = r;
                        bgra[q + 3] = 255;
                    }
                }
            }
        }
    }

    Some(CameraFrame {
        width: width as i32,
        height: height as i32,
        bgra,
    })
}

fn idct_8x8(coeff: &[i32; 64]) -> [u8; 64] {
    // Integer scaled 1D IDCT (AAN / LLM-style fixed-point, 12-bit precision).
    const W1: i32 = 2841; // 2048 * sqrt(2) * cos(1*pi/16)
    const W2: i32 = 2676; // 2048 * sqrt(2) * cos(2*pi/16)
    const W3: i32 = 2408; // 2048 * sqrt(2) * cos(3*pi/16)
    const W5: i32 = 1609; // 2048 * sqrt(2) * cos(5*pi/16)
    const W6: i32 = 1108; // 2048 * sqrt(2) * cos(6*pi/16)
    const W7: i32 = 565; // 2048 * sqrt(2) * cos(7*pi/16)

    let mut tmp = [0i32; 64];
    for i in 0..8 {
        let s0 = coeff[i * 8];
        let s1 = coeff[i * 8 + 1];
        let s2 = coeff[i * 8 + 2];
        let s3 = coeff[i * 8 + 3];
        let s4 = coeff[i * 8 + 4];
        let s5 = coeff[i * 8 + 5];
        let s6 = coeff[i * 8 + 6];
        let s7 = coeff[i * 8 + 7];

        if (s1 | s2 | s3 | s4 | s5 | s6 | s7) == 0 {
            let dc = s0 << 3;
            tmp[i * 8..i * 8 + 8].fill(dc);
            continue;
        }

        let mut x0 = (s0 << 11) + 128;
        let mut x1 = s4 << 11;
        let x2 = s6;
        let x3 = s2;
        let mut x4 = s1;
        let mut x5 = s7;
        let mut x6 = s5;
        let mut x7 = s3;

        let x8 = W7 * (x4 + x5);
        x4 = x8 + (W1 - W7) * x4;
        x5 = x8 - (W1 + W7) * x5;
        let x8 = W3 * (x6 + x7);
        x6 = x8 - (W3 - W5) * x6;
        x7 = x8 - (W3 + W5) * x7;

        let x8 = x0 + x1;
        x0 -= x1;
        x1 = W6 * (x3 + x2);
        let x2_new = x1 - (W2 + W6) * x2;
        let x3_new = x1 + (W2 - W6) * x3;
        x1 = x4 + x6;
        x4 -= x6;
        x6 = x5 + x7;
        x5 -= x7;

        x7 = x8 + x3_new;
        let x8_new = x8 - x3_new;
        let x3 = x0 + x2_new;
        let x0_new = x0 - x2_new;
        let x2 = (181 * (x4 + x5) + 128) >> 8;
        x4 = (181 * (x4 - x5) + 128) >> 8;

        tmp[i * 8] = (x7 + x1) >> 8;
        tmp[i * 8 + 1] = (x3 + x2) >> 8;
        tmp[i * 8 + 2] = (x0_new + x4) >> 8;
        tmp[i * 8 + 3] = (x8_new + x6) >> 8;
        tmp[i * 8 + 4] = (x8_new - x6) >> 8;
        tmp[i * 8 + 5] = (x0_new - x4) >> 8;
        tmp[i * 8 + 6] = (x3 - x2) >> 8;
        tmp[i * 8 + 7] = (x7 - x1) >> 8;
    }

    let mut out = [0u8; 64];
    for c in 0..8 {
        let s0 = tmp[c];
        let s1 = tmp[8 + c];
        let s2 = tmp[16 + c];
        let s3 = tmp[24 + c];
        let s4 = tmp[32 + c];
        let s5 = tmp[40 + c];
        let s6 = tmp[48 + c];
        let s7 = tmp[56 + c];

        let mut x0 = (s0 << 8) + 8192;
        let mut x1 = s4 << 8;
        let x2 = s6;
        let x3 = s2;
        let mut x4 = s1;
        let mut x5 = s7;
        let mut x6 = s5;
        let mut x7 = s3;

        let x8 = W7 * (x4 + x5) + 4;
        x4 = (x8 + (W1 - W7) * x4) >> 3;
        x5 = (x8 - (W1 + W7) * x5) >> 3;
        let x8 = W3 * (x6 + x7) + 4;
        x6 = (x8 - (W3 - W5) * x6) >> 3;
        x7 = (x8 - (W3 + W5) * x7) >> 3;

        let x8 = x0 + x1;
        x0 -= x1;
        x1 = W6 * (x3 + x2) + 4;
        let x2_new = (x1 - (W2 + W6) * x2) >> 3;
        let x3_new = (x1 + (W2 - W6) * x3) >> 3;
        x1 = x4 + x6;
        x4 -= x6;
        x6 = x5 + x7;
        x5 -= x7;

        x7 = x8 + x3_new;
        let x8_new = x8 - x3_new;
        let x3 = x0 + x2_new;
        let x0_new = x0 - x2_new;
        let x2 = (181 * (x4 + x5) + 128) >> 8;
        x4 = (181 * (x4 - x5) + 128) >> 8;

        out[c] = (((x7 + x1) >> 14) + 128).clamp(0, 255) as u8;
        out[8 + c] = (((x3 + x2) >> 14) + 128).clamp(0, 255) as u8;
        out[16 + c] = (((x0_new + x4) >> 14) + 128).clamp(0, 255) as u8;
        out[24 + c] = (((x8_new + x6) >> 14) + 128).clamp(0, 255) as u8;
        out[32 + c] = (((x8_new - x6) >> 14) + 128).clamp(0, 255) as u8;
        out[40 + c] = (((x0_new - x4) >> 14) + 128).clamp(0, 255) as u8;
        out[48 + c] = (((x3 - x2) >> 14) + 128).clamp(0, 255) as u8;
        out[56 + c] = (((x7 - x1) >> 14) + 128).clamp(0, 255) as u8;
    }
    out
}

/// Fills missing DHT entries with standard ITU-T T.81 Annex K tables (UVC MJPEG frames omit DHT).
fn ensure_default_mjpeg_huffman(
    dc: &mut [Option<HuffTable>; 4],
    ac: &mut [Option<HuffTable>; 4],
) {
    if dc[0].is_some() || dc[1].is_some() || ac[0].is_some() || ac[1].is_some() {
        return;
    }
    const DC_LUM_BITS: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
    const DC_LUM_VALS: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
    const DC_CHR_BITS: [u8; 16] = [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0];
    const DC_CHR_VALS: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
    const AC_LUM_BITS: [u8; 16] = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d];
    const AC_LUM_VALS: [u8; 162] = [
        0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61,
        0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52,
        0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25,
        0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45,
        0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64,
        0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83,
        0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99,
        0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6,
        0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3,
        0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8,
        0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
    ];
    const AC_CHR_BITS: [u8; 16] = [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77];
    const AC_CHR_VALS: [u8; 162] = [
        0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61,
        0x71, 0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33,
        0x52, 0xf0, 0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18,
        0x19, 0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44,
        0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63,
        0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a,
        0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97,
        0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4,
        0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca,
        0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7,
        0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
    ];
    dc[0] = HuffTable::from_bits_and_vals(&DC_LUM_BITS, &DC_LUM_VALS);
    dc[1] = HuffTable::from_bits_and_vals(&DC_CHR_BITS, &DC_CHR_VALS);
    ac[0] = HuffTable::from_bits_and_vals(&AC_LUM_BITS, &AC_LUM_VALS);
    ac[1] = HuffTable::from_bits_and_vals(&AC_CHR_BITS, &AC_CHR_VALS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioctl_numbers_match_the_kernels() {
        // From videodev2.h on x86_64 and arm64.
        assert_eq!(QUERY_CAP, 0x8068_5600);
        assert_eq!(ENUM_FORMAT, 0xC040_5602);
        assert_eq!(SET_FORMAT, 0xC0D0_5605);
        assert_eq!(REQUEST_BUFFERS, 0xC014_5608);
        assert_eq!(QUERY_BUFFER, 0xC058_5609);
        assert_eq!(QUEUE_BUFFER, 0xC058_560F);
        assert_eq!(DEQUEUE_BUFFER, 0xC058_5611);
        assert_eq!(STREAM_ON, 0x4004_5612);
        assert_eq!(STREAM_OFF, 0x4004_5613);
        assert_eq!(SET_PARM, 0xC0CC_5616);
        assert_eq!(ENUM_FRAME_SIZES, 0xC02C_564A);
    }

    #[test]
    fn the_largest_size_that_fits_is_chosen() {
        let sizes = [
            (1280, 720),
            (640, 480),
            (320, 240),
            (640, 360),
            (1920, 1080),
        ];

        assert_eq!(V4l2Camera::choose_size(&sizes, 640, 480), (640, 480));
        assert_eq!(V4l2Camera::choose_size(&sizes, 400, 300), (320, 240));
        assert_eq!(V4l2Camera::choose_size(&sizes, 100, 100), (320, 240));
        assert_eq!(V4l2Camera::choose_size(&[], 640, 480), (640, 480));
    }

    #[test]
    fn yuyv_becomes_the_right_colours() {
        // White, black; then a red pair (Y 81, U 90, V 240 in BT.601).
        let yuyv = [235u8, 128, 16, 128, 81, 90, 81, 240];
        let mut bgra = [0u8; 4 * 4];

        V4l2Camera::yuyv_to_bgra(&yuyv, 4, 1, 8, &mut bgra);

        assert_eq!(&bgra[0..4], &[255, 255, 255, 255]);
        assert_eq!(&bgra[4..8], &[0, 0, 0, 255]);
        assert!((0..=5).contains(&bgra[8]), "blue={}", bgra[8]);
        assert!((0..=5).contains(&bgra[9]), "green={}", bgra[9]);
        assert!((250..=255).contains(&bgra[10]), "red={}", bgra[10]);
        assert_eq!(bgra[11], 255);
    }

    #[test]
    fn yuyv_rows_with_padding_are_read_by_their_stride() {
        let yuyv = [
            235u8, 128, 235, 128, 0, 0, 16, 128, 16, 128, 0, 0,
        ];
        let mut bgra = [0u8; 2 * 2 * 4];

        V4l2Camera::yuyv_to_bgra(&yuyv, 2, 2, 6, &mut bgra);

        for (i, &b) in bgra[0..8].iter().enumerate() {
            if i % 4 != 3 {
                assert_eq!(b, 255);
            }
        }
        for (i, &b) in bgra[8..16].iter().enumerate() {
            if i % 4 != 3 {
                assert_eq!(b, 0);
            }
        }
    }

    #[test]
    fn mjpeg_decoder_decodes_gray_and_rejects_oversize_or_corrupt() {
        // Minimal 1x1 grayscale JPEG with default Annex K Huffman tables (no DHT marker, UVC MJPEG style).
        let mut mjpeg: Vec<u8> = vec![
            0xFF, 0xD8, // SOI
            0xFF, 0xDB, 0x00, 0x43, 0x00, // DQT id=0, 8-bit
        ];
        mjpeg.extend(std::iter::repeat_n(1u8, 64));
        mjpeg.extend_from_slice(&[
            0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01, 0x01, 0x11, 0x00, // SOF0 1x1 gray
            0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, // SOS
            // DC=0 (2 bits '00' in DC_LUM), EOB (4 bits '1010' in AC_LUM) -> 0010_1011 = 0x2B
            0x2B,
            0xFF, 0xD9, // EOI
        ]);
        let frame = from_jpeg(&mjpeg).expect("minimal MJPEG must decode");
        assert_eq!(frame.width, 1);
        assert_eq!(frame.height, 1);
        assert_eq!(frame.bgra.len(), 4);
        assert_eq!(frame.bgra[3], 255);
        assert!((126..=130).contains(&frame.bgra[0]), "luma={}", frame.bgra[0]);

        // Rejects corrupt / non-JPEG / oversize (>4096)
        assert!(from_jpeg(&[0, 1, 2, 3]).is_none());
        let mut too_wide = mjpeg.clone();
        too_wide[75] = 0x10; // width = 0x1001 = 4097
        assert!(from_jpeg(&too_wide).is_none());
    }
}
