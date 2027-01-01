//! Linux system half of N.5 (logo files), C.1 (camera holders) and C.3 (text with `tesseract`) of `platform-linux.md`.
//! What of N and C is not built yet is listed in `docs/findings-pkg-1-3-g4.md`.

use std::collections::HashMap;
use std::ffi::CString;
use std::fs::File;
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use holm_base::msg::Wall;
use holm_platform::InUse;

use crate::pure::{files, sound};

pub const PNG_MAX: u64 = 1 << 20;
pub const DESKTOP_MAX: u64 = 64 << 10;
const PNG_SIG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Reads a file of N.5: opened `O_NOFOLLOW | O_NONBLOCK`, regular by `fstat`, at most `max` bytes. With `link_roots`
/// empty no link is followed; else a final link is opened with `openat2` and `RESOLVE_NO_MAGICLINKS`, and the path of the
/// opened handle (`/proc/self/fd`) must lie below one of `link_roots`, so the link cannot change in between.
pub fn read_checked(path: &Path, max: u64, link_roots: &[PathBuf]) -> Option<Vec<u8>> {
    let c = CString::new(path.as_os_str().as_bytes()).ok()?;
    let flags = libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC;
    // SAFETY: c is a valid C string; the returned fd is owned by File below.
    let fd = unsafe { libc::open(c.as_ptr(), flags | libc::O_NOFOLLOW) };
    let fd = if fd >= 0 {
        fd
    } else if std::io::Error::last_os_error().raw_os_error() == Some(libc::ELOOP)
        && !link_roots.is_empty()
    {
        openat2_no_magic(&c, flags)?
    } else {
        return None;
    };
    // SAFETY: fd is a fresh descriptor we own.
    let f = unsafe { File::from_raw_fd(fd) };
    if !link_roots.is_empty() {
        let real = std::fs::read_link(format!("/proc/self/fd/{}", f.as_raw_fd())).ok()?;
        if !link_roots.iter().any(|r| real.starts_with(r)) {
            return None;
        }
    }
    let m = f.metadata().ok()?;
    if !m.file_type().is_file() || m.len() > max {
        return None;
    }
    let mut out = Vec::new();
    f.take(max + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 <= max).then_some(out)
}

/// `openat2` with `RESOLVE_NO_MAGICLINKS`; a kernel without it follows no link (`None`).
fn openat2_no_magic(path: &CString, flags: libc::c_int) -> Option<libc::c_int> {
    let mut how: libc::open_how = unsafe { std::mem::zeroed() };
    how.flags = flags as u64;
    how.resolve = libc::RESOLVE_NO_MAGICLINKS;
    // SAFETY: how and path outlive the call; size is the struct's size.
    let r = unsafe {
        libc::syscall(
            libc::SYS_openat2,
            libc::AT_FDCWD,
            path.as_ptr(),
            &how as *const libc::open_how,
            std::mem::size_of::<libc::open_how>(),
        )
    };
    (r >= 0).then_some(r as libc::c_int)
}

fn png(path: &Path, link_roots: &[PathBuf]) -> Option<Vec<u8>> {
    read_checked(path, PNG_MAX, link_roots).filter(|b| b.starts_with(PNG_SIG))
}

/// The folders N.5 searches, in order.
pub struct LogoPlaces {
    pub desktop_dirs: Vec<PathBuf>,
    pub icon_roots: Vec<PathBuf>,
    pub flat_dirs: Vec<PathBuf>,
    pub link_roots: Vec<PathBuf>,
}

impl LogoPlaces {
    pub fn system(home: &Path) -> Self {
        let local = home.join(".local/share");
        LogoPlaces {
            desktop_dirs: vec![
                "/usr/share/applications".into(),
                "/var/lib/flatpak/exports/share/applications".into(),
                local.join("applications"),
            ],
            icon_roots: vec![
                local.join("icons"),
                "/usr/share/icons".into(),
                "/usr/local/share/icons".into(),
                "/var/lib/flatpak/exports/share/icons".into(),
            ],
            flat_dirs: vec![
                "/var/lib/snapd/desktop/icons".into(),
                "/usr/share/pixmaps".into(),
            ],
            link_roots: vec!["/usr/share".into(), "/var/lib/flatpak".into(), local],
        }
    }

    fn icon(&self, name: &str) -> Option<Vec<u8>> {
        if !files::icon_name_ok(name) {
            return None;
        }
        self.icon_roots
            .iter()
            .flat_map(|r| files::hicolor_candidates(r, name))
            .chain(self.flat_dirs.iter().map(|d| d.join(format!("{name}.png"))))
            .find_map(|p| png(&p, &self.link_roots))
    }

    /// The PNG bytes of an app's logo (N.5): the last notification's picture file, else `app_icon` as icon name, else
    /// `Icon=` of the app's desktop file.
    pub fn find(&self, app_id: &str, app_icon: Option<&str>) -> Option<Vec<u8>> {
        if let Some(icon) = app_icon.filter(|i| !i.is_empty()) {
            if let Some(file) = files::icon_file(icon) {
                if let Some(b) = png(Path::new(&file), &[]) {
                    return Some(b);
                }
            } else if let Some(b) = self.icon(icon) {
                return Some(b);
            }
        }
        if !files::app_id_ok(app_id) {
            return None;
        }
        self.desktop_dirs.iter().find_map(|d| {
            let text = read_checked(
                &d.join(format!("{app_id}.desktop")),
                DESKTOP_MAX,
                &self.link_roots,
            )?;
            self.icon(files::desktop_icon(std::str::from_utf8(&text).ok()?)?)
        })
    }
}

/// C.1: processes of user `uid` (not `own_pid`) holding a `<dev_prefix><digits>` open, with their `comm` names.
pub fn camera_holders(
    proc_root: &Path,
    dev_prefix: &str,
    own_pid: u32,
    uid: u32,
) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    let Ok(dir) = std::fs::read_dir(proc_root) else {
        return out;
    };
    for e in dir.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        if pid == own_pid || e.metadata().ok().map(|m| m.uid()) != Some(uid) {
            continue;
        }
        let Ok(fds) = std::fs::read_dir(e.path().join("fd")) else {
            continue;
        };
        let holds = fds.flatten().any(|fd| {
            std::fs::read_link(fd.path()).ok().is_some_and(|t| {
                t.to_str()
                    .and_then(|t| t.strip_prefix(dev_prefix))
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            })
        });
        if holds {
            let comm = std::fs::read_to_string(e.path().join("comm")).unwrap_or_default();
            out.push((pid, comm.trim_end().to_string()));
        }
    }
    out.sort();
    out
}

/// The `Camera` list of C.1, filled like the microphone list (P.8) with the process name as binary and app name;
/// `seen` keeps when each holder was first seen and forgets the gone ones.
pub fn camera_list(
    holders: &[(u32, String)],
    seen: &mut HashMap<u32, Wall>,
    now: Wall,
) -> Vec<InUse> {
    seen.retain(|pid, _| holders.iter().any(|(p, _)| p == pid));
    holders
        .iter()
        .filter_map(|(pid, name)| {
            let o = sound::SourceOutput {
                pid: Some(*pid),
                binary: Some(name.clone()),
                app_name: Some(name.clone()),
                ..Default::default()
            };
            let (name, key) = sound::recorder(&o, 0)?;
            Some(InUse {
                name,
                key,
                since: *seen.entry(*pid).or_insert(now),
            })
        })
        .collect()
}

/// C.3 answers the core's `TextFailure` directly.
pub use holm_platform::TextFailure as TextError;

/// C.3: `tesseract <file> stdout`, no language option, `limit` (15 s), output at most 1 MiB, lines trimmed, empty dropped.
/// The file rule is checked with `lstat`, so nothing is opened.
pub fn read_text(file: &str, tesseract: &Path, limit: Duration) -> Result<Vec<String>, TextError> {
    const OUT_MAX: u64 = 1 << 20;
    let regular = std::fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_file());
    if !files::text_file_ok(file) || !regular {
        return Err(TextError::Unreadable);
    }
    let mut child = Command::new(tesseract)
        .arg(file)
        .arg("stdout")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => {
                TextError::NotInstalled
            }
            _ => TextError::Unreadable,
        })?;
    let out = child.stdout.take().ok_or(TextError::Unreadable)?;
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = out.take(OUT_MAX + 1).read_to_end(&mut b);
        b
    });
    let end = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    // After a kill the pipe may still be held by a grandchild; the reader ends at 1 MiB + 1 or at close.
    let b = if status.is_some() {
        reader.join().unwrap_or_default()
    } else {
        Vec::new()
    };
    match status {
        Some(s) if s.success() && b.len() as u64 <= OUT_MAX => {
            Ok(files::text_lines(&String::from_utf8_lossy(&b)))
        }
        _ => Err(TextError::Unreadable),
    }
}

/// Where C.1 looks; `system` uses `/dev`, `/proc`, the own pid and uid, tests a temp folder.
pub struct CameraPlaces {
    pub dev: PathBuf,
    pub proc_root: PathBuf,
    pub own_pid: u32,
    pub uid: u32,
}

/// C.1: the scan runs this long after the last `inotify` event.
pub const CAMERA_SETTLE: Duration = Duration::from_millis(250);

/// C.1 watch half, run on its own thread while `Privacy` is wanted: `inotify` on `dev` (`IN_CREATE`, `IN_DELETE` of
/// `video*`) and on each `video*` (`IN_OPEN`, `IN_CLOSE_WRITE`, `IN_CLOSE_NOWRITE`); `CAMERA_SETTLE` after the last
/// event one scan, sent if it changed. One list goes out at once. Ends when `stop` becomes readable (or closes);
/// no timer runs while nothing happens. `now` gives the wall time of a scan.
pub fn watch_camera(
    at: &CameraPlaces,
    stop: std::os::fd::BorrowedFd<'_>,
    now: impl Fn() -> Wall,
    mut send: impl FnMut(Vec<holm_platform::InUse>),
) -> std::io::Result<()> {
    use std::os::fd::{AsFd, OwnedFd};
    const DEV_MASK: u32 = libc::IN_CREATE | libc::IN_DELETE | libc::IN_ONLYDIR;
    const CAM_MASK: u32 = libc::IN_OPEN | libc::IN_CLOSE_WRITE | libc::IN_CLOSE_NOWRITE;
    let is_cam = |n: &[u8]| {
        n.strip_prefix(b"video")
            .is_some_and(|d| !d.is_empty() && d.iter().all(u8::is_ascii_digit))
    };
    let raw = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
    if raw < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let add = |p: &Path, mask: u32| {
        let c = CString::new(p.as_os_str().as_bytes()).ok()?;
        let w = unsafe { libc::inotify_add_watch(fd.as_raw_fd(), c.as_ptr(), mask) };
        (w >= 0).then_some(w)
    };
    if add(&at.dev, DEV_MASK).is_none() {
        return Err(std::io::Error::last_os_error());
    }
    if let Ok(d) = std::fs::read_dir(&at.dev) {
        for e in d.flatten().filter(|e| is_cam(e.file_name().as_bytes())) {
            add(&e.path(), CAM_MASK);
        }
    }
    let prefix = format!("{}/video", at.dev.display());
    let mut seen = HashMap::new();
    let scan = |seen: &mut HashMap<u32, Wall>| {
        camera_list(
            &camera_holders(&at.proc_root, &prefix, at.own_pid, at.uid),
            seen,
            now(),
        )
    };
    let mut last = scan(&mut seen);
    send(last.clone());
    let mut due: Option<Instant> = None;
    let mut buf = [0u8; 4096];
    loop {
        let wait = due.map_or(-1, |d| {
            d.saturating_duration_since(Instant::now())
                .as_millis()
                .min(i32::MAX as u128) as i32
        });
        let mut p = [
            libc::pollfd {
                fd: fd.as_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: stop.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let n = unsafe { libc::poll(p.as_mut_ptr(), 2, wait) };
        if n < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        if p[1].revents != 0 {
            return Ok(());
        }
        if p[0].revents & libc::POLLIN != 0 {
            let got = unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            let mut i = 0usize;
            let head = std::mem::size_of::<libc::inotify_event>();
            while got > 0 && i + head <= got as usize {
                let ev = unsafe {
                    std::ptr::read_unaligned(buf.as_ptr().add(i).cast::<libc::inotify_event>())
                };
                let name = &buf[i + head..(i + head + ev.len as usize).min(got as usize)];
                let name = &name[..name.iter().position(|b| *b == 0).unwrap_or(name.len())];
                if ev.mask & libc::IN_CREATE != 0 && is_cam(name) {
                    add(&at.dev.join(std::ffi::OsStr::from_bytes(name)), CAM_MASK);
                }
                if ev.mask & (DEV_MASK | CAM_MASK) != 0 && (ev.len == 0 || is_cam(name)) {
                    due = Some(Instant::now() + CAMERA_SETTLE);
                }
                i += head + ev.len as usize;
            }
        } else if due.is_some_and(|d| Instant::now() >= d) {
            due = None;
            let l = scan(&mut seen);
            if l != last {
                last = l;
                send(last.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("holm-g4-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn png_bytes() -> Vec<u8> {
        let mut b = PNG_SIG.to_vec();
        b.extend_from_slice(b"rest");
        b
    }

    fn put(p: &Path, b: &[u8]) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b).unwrap();
    }

    fn places(d: &Path) -> LogoPlaces {
        LogoPlaces {
            desktop_dirs: vec![d.join("share/applications")],
            icon_roots: vec![d.join("share/icons")],
            flat_dirs: vec![d.join("share/pixmaps")],
            link_roots: vec![d.join("share")],
        }
    }

    #[test]
    fn lnx_025_hicolor_png_and_desktop_file() {
        let d = temp("logo");
        let p = places(&d);
        put(
            &d.join("share/icons/hicolor/64x64/apps/mail.png"),
            &png_bytes(),
        );
        put(
            &d.join("share/icons/hicolor/32x32/apps/mail.png"),
            b"not a png",
        );
        put(
            &d.join("share/applications/org.x.Mail.desktop"),
            b"[Desktop Entry]\nIcon=mail\n",
        );
        assert_eq!(p.find("org.x.Mail", None), Some(png_bytes()));
        assert_eq!(p.find("org.x.Mail", Some("mail")), Some(png_bytes()));
        // icon names with ../ and unknown apps give nothing
        assert_eq!(
            p.find("none", Some("../icons/hicolor/64x64/apps/mail")),
            None
        );
        assert_eq!(p.find("../x", None), None);
        // the pixmaps folder last; a big PNG is refused
        put(
            &d.join("share/pixmaps/big.png"),
            &[PNG_SIG, &vec![0u8; PNG_MAX as usize]].concat(),
        );
        assert_eq!(p.find("none", Some("big")), None);
    }

    #[test]
    fn lnx_025_bad_file_address_and_notification_picture() {
        let d = temp("logofile");
        let p = places(&d);
        let pic = d.join("pic.png");
        put(&pic, &png_bytes());
        let addr = format!("file://{}", pic.display());
        assert_eq!(p.find("a", Some(&addr)), Some(png_bytes()));
        assert_eq!(
            p.find("a", Some(&format!("file://host{}", pic.display()))),
            None
        );
        assert_eq!(p.find("a", Some(&format!("{addr}?x"))), None);
        // a link as notification picture is never followed
        symlink(&pic, d.join("link.png")).unwrap();
        assert_eq!(
            p.find("a", Some(d.join("link.png").to_str().unwrap())),
            None
        );
        // a pipe is not regular and does not block
        let fifo = CString::new(d.join("fifo.png").as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        assert_eq!(
            p.find("a", Some(d.join("fifo.png").to_str().unwrap())),
            None
        );
    }

    #[test]
    fn lnx_025_flatpak_link_inside_and_link_to_etc() {
        let d = temp("logolink");
        let p = places(&d);
        let real = d.join("share/flatpak/app/icon.png");
        put(&real, &png_bytes());
        put(&d.join("outside.png"), &png_bytes());
        let apps = d.join("share/icons/hicolor/48x48/apps");
        std::fs::create_dir_all(&apps).unwrap();
        symlink(&real, apps.join("inside.png")).unwrap();
        symlink("/etc/hostname", apps.join("etc.png")).unwrap();
        symlink(d.join("outside.png"), apps.join("out.png")).unwrap();
        let has_openat2 = openat2_no_magic(
            &CString::new("/").unwrap(),
            libc::O_RDONLY | libc::O_CLOEXEC,
        )
        .map(|fd| unsafe { libc::close(fd) })
        .is_some();
        assert_eq!(p.find("x", Some("inside")), has_openat2.then(png_bytes));
        assert_eq!(p.find("x", Some("etc")), None);
        assert_eq!(p.find("x", Some("out")), None);
        // a desktop file that is a link to /etc is refused as well
        let ad = d.join("share/applications");
        std::fs::create_dir_all(&ad).unwrap();
        symlink("/etc/passwd", ad.join("evil.desktop")).unwrap();
        assert_eq!(
            read_checked(&ad.join("evil.desktop"), DESKTOP_MAX, &p.link_roots),
            None
        );
    }

    #[test]
    fn lnx_026_camera_holder_found_and_named() {
        let d = temp("cam");
        put(&d.join("video3"), b"");
        put(&d.join("video3x"), b"");
        let prefix = format!("{}/video", d.display());
        let uid = unsafe { libc::getuid() };
        let me = std::process::id();
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(format!(
                "exec 3<'{}/video3'; exec 4<'{}/video3x'; exec sleep 30",
                d.display(),
                d.display()
            ))
            .spawn()
            .unwrap();
        let cpid = child.id();
        let mut found = Vec::new();
        for _ in 0..100 {
            found = camera_holders(Path::new("/proc"), &prefix, me, uid);
            if found.iter().any(|(p, _)| *p == cpid) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(found, vec![(cpid, "sleep".to_string())]);
        // Holm's own opens are left out
        let _own = File::open(d.join("video3")).unwrap();
        assert!(
            camera_holders(Path::new("/proc"), &prefix, me, uid)
                .iter()
                .all(|(p, _)| *p != me)
        );
        let mut seen = HashMap::new();
        let l = camera_list(&found, &mut seen, Wall(5));
        assert_eq!((l.len(), l[0].since), (1, Wall(5)));
        assert_eq!(camera_list(&found, &mut seen, Wall(9))[0].since, Wall(5));
        let pw = camera_list(&[(1, "pipewire".into())], &mut seen, Wall(9));
        assert_eq!((pw[0].name.as_str(), pw[0].key.as_str()), ("", ""));
        assert!(!seen.contains_key(&cpid));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(camera_holders(Path::new("/proc"), &prefix, me, uid).is_empty());
    }

    fn script(d: &Path, body: &str) -> PathBuf {
        let p = d.join("tesseract");
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[test]
    fn lnx_028_no_tesseract_and_bad_paths() {
        let d = temp("ocr");
        let img = d.join("a.png");
        put(&img, b"x");
        let f = img.to_str().unwrap();
        let t = script(&d, "printf '  one \\n\\n two\\n'; [ \"$2\" = stdout ]");
        let s = Duration::from_secs(15);
        assert_eq!(read_text(f, &t, s), Ok(vec!["one".into(), "two".into()]));
        assert_eq!(
            read_text(f, &d.join("missing"), s),
            Err(TextError::NotInstalled)
        );
        assert_eq!(read_text("a.png", &t, s), Err(TextError::Unreadable));
        assert_eq!(
            read_text(&format!("{f}\n"), &t, s),
            Err(TextError::Unreadable)
        );
        assert_eq!(
            read_text(d.to_str().unwrap(), &t, s),
            Err(TextError::Unreadable)
        );
        symlink(&img, d.join("l.png")).unwrap();
        assert_eq!(
            read_text(d.join("l.png").to_str().unwrap(), &t, s),
            Err(TextError::Unreadable)
        );
        assert_eq!(
            read_text(&format!("/{}", "a".repeat(4096)), &t, s),
            Err(TextError::Unreadable)
        );
        let t = script(&d, "exit 1");
        assert_eq!(read_text(f, &t, s), Err(TextError::Unreadable));
        let t = script(&d, "exec sleep 30");
        let at = Instant::now();
        assert_eq!(
            read_text(f, &t, Duration::from_millis(300)),
            Err(TextError::Unreadable)
        );
        assert!(at.elapsed() < Duration::from_secs(5));
        let t = script(&d, "head -c 1048577 /dev/zero | tr '\\0' a");
        assert_eq!(read_text(f, &t, s), Err(TextError::Unreadable));
    }

    #[test]
    fn lnx_026_watch_sends_on_open_and_close() {
        let d = temp("camwatch");
        let at = CameraPlaces {
            dev: d.clone(),
            proc_root: PathBuf::from("/proc"),
            own_pid: std::process::id(),
            uid: unsafe { libc::getuid() },
        };
        let mut fds = [0; 2];
        assert_eq!(unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) }, 0);
        let (r, w) = unsafe {
            (
                std::os::fd::OwnedFd::from_raw_fd(fds[0]),
                File::from_raw_fd(fds[1]),
            )
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let t = std::thread::spawn(move || {
            use std::os::fd::AsFd;
            watch_camera(&at, r.as_fd(), || Wall(7), |l| tx.send(l).unwrap())
        });
        let get = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(get(), vec![], "one list at the start, empty");
        std::thread::sleep(Duration::from_millis(100));
        // A camera plugged in after the start is watched too; a non-camera name changes nothing.
        put(&d.join("video7"), b"");
        put(&d.join("videox"), b"");
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(format!("exec 3<'{}/video7'; exec sleep 30", d.display()))
            .spawn()
            .unwrap();
        let l = get();
        assert_eq!((l.len(), l[0].since), (1, Wall(7)));
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(get(), vec![], "closed again");
        drop(w);
        t.join().unwrap().unwrap();
        assert!(rx.try_recv().is_err(), "nothing sent without a change");
    }
}
