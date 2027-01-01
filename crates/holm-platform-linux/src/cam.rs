//! C.5 (LNX-030): the camera for calls through V4L2, with `rustix::ioctl` and buffers mapped by `rustix::mm`.

use std::os::fd::OwnedFd;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use holm_platform::{CallDeviceResult, Picture};
use rustix::io::Errno;
use rustix::ioctl::{Opcode, Updater, ioctl};

use crate::pure::capture;

// `linux/videodev2.h`: the structs on 64-bit Linux, and their ioctl numbers ('V', n).
#[repr(C)]
#[derive(Default)]
struct Capability {
    driver: [u8; 16],
    card: [u8; 32],
    bus_info: [u8; 32],
    version: u32,
    capabilities: u32,
    device_caps: u32,
    reserved: [u32; 3],
}
#[repr(C)]
#[derive(Default)]
struct FmtDesc {
    index: u32,
    typ: u32,
    flags: u32,
    description: [u8; 32],
    pixelformat: u32,
    mbus_code: u32,
    reserved: [u32; 3],
}
#[repr(C)]
#[derive(Default)]
struct FrmSizeEnum {
    index: u32,
    pixel_format: u32,
    typ: u32,
    /// `discrete` is the first two; `stepwise` uses all six.
    size: [u32; 6],
    reserved: [u32; 2],
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct PixFormat {
    width: u32,
    height: u32,
    pixelformat: u32,
    field: u32,
    bytesperline: u32,
    sizeimage: u32,
    colorspace: u32,
    priv_: u32,
    flags: u32,
    ycbcr_enc: u32,
    quantization: u32,
    xfer_func: u32,
}
#[repr(C, align(8))]
struct Format {
    typ: u32,
    /// The kernel's union is 8-aligned (`v4l2_window` holds pointers).
    pad: u32,
    pix: PixFormat,
    rest: [u8; 152],
}
#[repr(C)]
#[derive(Default)]
struct RequestBuffers {
    count: u32,
    typ: u32,
    memory: u32,
    capabilities: u32,
    flags: u8,
    reserved: [u8; 3],
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Buffer {
    index: u32,
    typ: u32,
    bytesused: u32,
    flags: u32,
    field: u32,
    timestamp: [i64; 2],
    timecode: [u32; 4],
    sequence: u32,
    memory: u32,
    /// `m.offset` in its low half.
    m: u64,
    length: u32,
    reserved2: u32,
    request_fd: u32,
}
#[repr(C)]
struct StreamParm {
    typ: u32,
    capability: u32,
    capturemode: u32,
    timeperframe: [u32; 2],
    extendedmode: u32,
    readbuffers: u32,
    reserved: [u32; 4],
    rest: [u8; 160],
}

const QUERYCAP: Opcode = 0x8068_5600;
const ENUM_FMT: Opcode = 0xc040_5602;
const S_FMT: Opcode = 0xc0d0_5605;
const REQBUFS: Opcode = 0xc014_5608;
const QUERYBUF: Opcode = 0xc058_5609;
const QBUF: Opcode = 0xc058_560f;
const DQBUF: Opcode = 0xc058_5611;
const STREAMON: Opcode = 0x4004_5612;
const STREAMOFF: Opcode = 0x4004_5613;
const S_PARM: Opcode = 0xc0cc_5616;
const ENUM_FRAMESIZES: Opcode = 0xc02c_564a;

const CAPTURE: u32 = 1;
const MMAP: u32 = 1;
const CAP_VIDEO_CAPTURE: u32 = 0x1;
const CAP_STREAMING: u32 = 0x0400_0000;
const CAP_DEVICE_CAPS: u32 = 0x8000_0000;
const YUYV: u32 = u32::from_le_bytes(*b"YUYV");
const MJPG: u32 = u32::from_le_bytes(*b"MJPG");

/// `ioctl` with a struct the kernel reads and writes.
fn call<const OP: Opcode, T>(fd: &OwnedFd, v: &mut T) -> Result<(), Errno> {
    // SAFETY: OP is one of the numbers above, each checked against its struct's size (test), and T is that struct.
    unsafe { ioctl(fd, Updater::<OP, T>::new(v)) }
}

/// `decode_jpeg` handed in by `holm` (`crates.md` rule 5): top-down BGRA.
pub type DecodeJpeg = fn(&[u8]) -> Option<Picture>;

struct Mapped {
    ptr: *mut std::ffi::c_void,
    len: usize,
}

/// One opened camera, streaming.
pub struct Camera {
    fd: OwnedFd,
    maps: Vec<Mapped>,
    width: u32,
    height: u32,
    stride: u32,
    format: u32,
}

// SAFETY: the mapped buffers belong to this value alone and are only read on its session thread.
unsafe impl Send for Camera {}

impl Drop for Camera {
    fn drop(&mut self) {
        let mut t = CAPTURE as i32;
        let _ = call::<STREAMOFF, _>(&self.fd, &mut t);
        for m in &self.maps {
            // SAFETY: each map came from mmap with this length and is not used after this.
            let _ = unsafe { rustix::mm::munmap(m.ptr, m.len) };
        }
    }
}

enum Try {
    Open(Camera),
    Busy,
    Blocked,
    Failed,
    Missing,
}

fn setup(fd: OwnedFd) -> Result<Camera, Try> {
    let fail = |e: Errno| {
        if e == Errno::BUSY {
            Try::Busy
        } else {
            Try::Failed
        }
    };
    let mut cap = Capability::default();
    call::<QUERYCAP, _>(&fd, &mut cap).map_err(fail)?;
    let c = if cap.capabilities & CAP_DEVICE_CAPS != 0 {
        cap.device_caps
    } else {
        cap.capabilities
    };
    if c & CAP_VIDEO_CAPTURE == 0 || c & CAP_STREAMING == 0 {
        return Err(Try::Failed);
    }
    let mut formats = Vec::new();
    for index in 0..64 {
        let mut d = FmtDesc {
            index,
            typ: CAPTURE,
            ..FmtDesc::default()
        };
        if call::<ENUM_FMT, _>(&fd, &mut d).is_err() {
            break;
        }
        formats.push(d.pixelformat);
    }
    let format = [YUYV, MJPG]
        .into_iter()
        .find(|f| formats.contains(f))
        .ok_or(Try::Failed)?;
    let mut listed = Vec::new();
    for index in 0..256 {
        let mut s = FrmSizeEnum {
            index,
            pixel_format: format,
            ..FrmSizeEnum::default()
        };
        if call::<ENUM_FRAMESIZES, _>(&fd, &mut s).is_err() {
            break;
        }
        if s.typ == 1 {
            listed.push((s.size[0] as i32, s.size[1] as i32));
        }
    }
    let (w, h) = capture::camera_size(&listed);
    let mut f = Format {
        typ: CAPTURE,
        pad: 0,
        pix: PixFormat {
            width: w,
            height: h,
            pixelformat: format,
            ..PixFormat::default()
        },
        rest: [0; 152],
    };
    call::<S_FMT, _>(&fd, &mut f).map_err(fail)?;
    if f.pix.pixelformat != format
        || !capture::camera_width_ok(f.pix.width)
        || f.pix.width == 0
        || f.pix.height == 0
    {
        return Err(Try::Failed);
    }
    let mut p = StreamParm {
        typ: CAPTURE,
        capability: 0,
        capturemode: 0,
        timeperframe: [1, 15],
        extendedmode: 0,
        readbuffers: 0,
        reserved: [0; 4],
        rest: [0; 160],
    };
    let _ = call::<S_PARM, _>(&fd, &mut p); // a camera without frame rate control keeps its own
    let mut rb = RequestBuffers {
        count: 4,
        typ: CAPTURE,
        memory: MMAP,
        ..RequestBuffers::default()
    };
    call::<REQBUFS, _>(&fd, &mut rb).map_err(fail)?;
    let mut cam = Camera {
        maps: Vec::new(),
        width: f.pix.width,
        height: f.pix.height,
        stride: f.pix.bytesperline.max(f.pix.width * 2),
        format,
        fd,
    };
    for index in 0..rb.count.min(4) {
        let mut b = Buffer {
            index,
            typ: CAPTURE,
            memory: MMAP,
            ..Buffer::default()
        };
        call::<QUERYBUF, _>(&cam.fd, &mut b).map_err(fail)?;
        use rustix::mm::{MapFlags, ProtFlags, mmap};
        // SAFETY: a fresh shared read-only mapping of the driver's buffer, unmapped in Drop.
        let ptr = unsafe {
            mmap(
                std::ptr::null_mut(),
                b.length as usize,
                ProtFlags::READ,
                MapFlags::SHARED,
                &cam.fd,
                b.m & 0xffff_ffff,
            )
        }
        .map_err(|_| Try::Failed)?;
        cam.maps.push(Mapped {
            ptr,
            len: b.length as usize,
        });
        call::<QBUF, _>(&cam.fd, &mut b).map_err(fail)?;
    }
    if cam.maps.is_empty() {
        return Err(Try::Failed);
    }
    let mut t = CAPTURE as i32;
    // SAFETY: STREAMON takes a pointer to the int buffer type.
    call::<STREAMON, _>(&cam.fd, &mut t).map_err(fail)?;
    Ok(cam)
}

/// C.5: `<dev>/video0` to `video63`, the first that streams YUYV or MJPEG. The errors, in order: in use (only if no
/// other opened), blocked, failed, missing.
pub fn open(dev: &Path) -> Result<Camera, CallDeviceResult> {
    let (mut busy, mut blocked, mut failed) = (false, false, false);
    for n in 0..64 {
        let path = dev.join(format!("video{n}"));
        use rustix::fs::{Mode, OFlags};
        let r = rustix::fs::open(
            &path,
            OFlags::RDWR | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        );
        let t = match r {
            Err(Errno::NOENT) => Try::Missing,
            Err(Errno::ACCESS | Errno::PERM) => Try::Blocked,
            Err(Errno::BUSY) => Try::Busy,
            Err(_) => Try::Failed,
            Ok(fd) => setup(fd).map_or_else(|t| t, Try::Open),
        };
        match t {
            Try::Open(c) => return Ok(c),
            Try::Busy => busy = true,
            Try::Blocked => blocked = true,
            Try::Failed => failed = true,
            Try::Missing => {}
        }
    }
    Err(if busy {
        CallDeviceResult::InUse
    } else if blocked {
        CallDeviceResult::Blocked
    } else if failed {
        CallDeviceResult::Failed
    } else {
        CallDeviceResult::Missing
    })
}

/// The session loop: the newest frame at most every 66 ms to `sink`, until `stop`. `Err(Missing)` when the camera
/// went away (unplugged), which ends the picture, not the call.
pub fn stream(
    cam: Camera,
    stop: &AtomicBool,
    jpeg: Option<DecodeJpeg>,
    sink: &(dyn Fn(Picture) + Send + Sync),
) -> Result<(), CallDeviceResult> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let mut last = Instant::now() - Duration::from_secs(1);
    let wait = Timespec {
        tv_sec: 0,
        tv_nsec: 100_000_000,
    };
    while !stop.load(Ordering::Relaxed) {
        let mut p = [PollFd::new(&cam.fd, PollFlags::IN)];
        match poll(&mut p, Some(&wait)) {
            Ok(0) | Err(Errno::INTR) => continue,
            Ok(_) if p[0].revents().intersects(PollFlags::ERR | PollFlags::HUP) => {
                return Err(CallDeviceResult::Missing);
            }
            Ok(_) => {}
            Err(_) => return Err(CallDeviceResult::Missing),
        }
        let mut b = Buffer {
            typ: CAPTURE,
            memory: MMAP,
            ..Buffer::default()
        };
        match call::<DQBUF, _>(&cam.fd, &mut b) {
            Ok(()) => {}
            Err(Errno::AGAIN) => continue,
            Err(_) => return Err(CallDeviceResult::Missing),
        }
        if last.elapsed() >= Duration::from_millis(66)
            && let Some(m) = cam.maps.get(b.index as usize)
        {
            let used = (b.bytesused as usize).min(m.len);
            // SAFETY: the buffer is dequeued, so the driver does not write it until QBUF below.
            let bytes = unsafe { std::slice::from_raw_parts(m.ptr as *const u8, used) };
            let pic = if cam.format == YUYV {
                capture::yuyv_to_bgra(bytes, cam.width, cam.height, cam.stride).map(|bgra| {
                    Picture {
                        width: cam.width,
                        height: cam.height,
                        bgra,
                    }
                })
            } else {
                jpeg.and_then(|d| d(bytes))
                    .filter(|p| capture::camera_width_ok(p.width))
            };
            if let Some(p) = pic {
                last = Instant::now();
                sink(p);
            }
        }
        if call::<QBUF, _>(&cam.fd, &mut b).is_err() {
            return Err(CallDeviceResult::Missing);
        }
    }
    Ok(())
}

/// A running camera session: dropping it stops the thread.
pub struct Session {
    pub stop: Arc<AtomicBool>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::ioctl::opcode;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn lnx_030_struct_sizes_match_the_ioctl_numbers() {
        assert_eq!(QUERYCAP, opcode::read::<Capability>(b'V', 0));
        assert_eq!(ENUM_FMT, opcode::read_write::<FmtDesc>(b'V', 2));
        assert_eq!(S_FMT, opcode::read_write::<Format>(b'V', 5));
        assert_eq!(REQBUFS, opcode::read_write::<RequestBuffers>(b'V', 8));
        assert_eq!(QUERYBUF, opcode::read_write::<Buffer>(b'V', 9));
        assert_eq!(QBUF, opcode::read_write::<Buffer>(b'V', 15));
        assert_eq!(DQBUF, opcode::read_write::<Buffer>(b'V', 17));
        assert_eq!(STREAMON, opcode::write::<i32>(b'V', 18));
        assert_eq!(STREAMOFF, opcode::write::<i32>(b'V', 19));
        assert_eq!(S_PARM, opcode::read_write::<StreamParm>(b'V', 22));
        assert_eq!(ENUM_FRAMESIZES, opcode::read_write::<FrmSizeEnum>(b'V', 74));
        // The size field of each number is the struct's size.
        for (op, size) in [
            (S_FMT, std::mem::size_of::<Format>()),
            (QBUF, std::mem::size_of::<Buffer>()),
            (S_PARM, std::mem::size_of::<StreamParm>()),
        ] {
            assert_eq!((op >> 16) as usize & 0x3fff, size);
        }
        assert_eq!(std::mem::size_of::<Format>(), 208);
        assert_eq!(std::mem::size_of::<Buffer>(), 88);
    }

    #[test]
    fn lnx_030_no_camera_blocked_and_not_a_camera() {
        let d = std::env::temp_dir().join(format!("holm-g4-cam-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(matches!(open(&d), Err(CallDeviceResult::Missing)));
        // A plain file answers no V4L2 ioctl: failed, not missing.
        std::fs::write(d.join("video0"), b"").unwrap();
        assert!(matches!(open(&d), Err(CallDeviceResult::Failed)));
        // An unreadable one is blocked (as a normal user; root reads everything).
        if rustix::process::geteuid().as_raw() != 0 {
            std::fs::set_permissions(d.join("video0"), std::fs::Permissions::from_mode(0o000))
                .unwrap();
            assert!(matches!(open(&d), Err(CallDeviceResult::Blocked)));
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
