//! Group 3 of the Linux capabilities (rows 17 to 24 of *Windows and Linux*): the helper runner of S.4, eject (F.3),
//! text recognition (C.3) and the start checks of `DiskEject`, `TextRecognition` and `CaptureExclusion`. What is not built
//! (sticks, camera, screen pictures, screen share, file chooser) is listed in `docs/findings-pkg-1-3-g3.md`.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use holm_platform::{Cap, Capabilities, TextFailure};

use crate::pure::{caps, files, sys};

/// Where the helpers and the mount list come from, and their deadlines (tests shorten them).
pub struct Helpers {
    pub path: String,
    pub mounts: PathBuf,
    pub eject_deadline: Duration,
    pub text_deadline: Duration,
}

impl Helpers {
    pub fn from_env() -> Self {
        Helpers {
            path: std::env::var("PATH").unwrap_or_default(),
            mounts: PathBuf::from("/proc/self/mounts"),
            eject_deadline: Duration::from_secs(20),
            text_deadline: Duration::from_secs(15),
        }
    }
}

/// How a helper ended (S.4).
#[derive(Debug)]
pub enum RunEnd {
    NotFound,
    NotStarted,
    TimedOut,
    /// Standard output went over its limit; the group was killed.
    TooLong,
    Exited {
        ok: bool,
        out: Vec<u8>,
        err: String,
    },
}

/// Runs a helper by S.4: found on the absolute `PATH` entries, a list of arguments and no shell, its own process group,
/// standard input closed. At the deadline, or when the output passes `out_limit`, the whole group gets `SIGKILL` and is
/// waited for, so no process stays behind.
pub fn run(
    path_var: &str,
    name: &str,
    args: &[&str],
    c_locale: bool,
    deadline: Duration,
    out_limit: usize,
) -> RunEnd {
    let Some(exe) = sys::find_helper(path_var, name) else {
        return RunEnd::NotFound;
    };
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    if c_locale {
        cmd.env("LC_ALL", "C");
    }
    let Ok(mut child) = cmd.spawn() else {
        return RunEnd::NotStarted;
    };
    let group = child.id() as libc::pid_t;
    let read = |r: Option<Box<dyn Read + Send>>, limit: usize| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(r) = r {
                // One byte past the limit means too long: the group is killed at once.
                let _ = r.take(limit as u64 + 1).read_to_end(&mut buf);
                if buf.len() > limit {
                    unsafe { libc::killpg(group, libc::SIGKILL) };
                }
            }
            buf
        })
    };
    let out = read(child.stdout.take().map(|s| Box::new(s) as _), out_limit);
    let err = read(child.stderr.take().map(|s| Box::new(s) as _), 64 * 1024);
    let end = Instant::now() + deadline;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
            _ => break None,
        }
    };
    // The group is killed in every case, so a grandchild that outlives the helper is not left behind either.
    unsafe { libc::killpg(group, libc::SIGKILL) };
    let _ = child.wait();
    let out = out.join().unwrap_or_default();
    let err = err.join().unwrap_or_default();
    match status {
        None => RunEnd::TimedOut,
        Some(_) if out.len() > out_limit => RunEnd::TooLong,
        Some(s) => RunEnd::Exited {
            ok: s.success(),
            out,
            err: String::from_utf8_lossy(&err).into_owned(),
        },
    }
}

fn reason(tool: &str, end: &RunEnd) -> String {
    use files::ToolEnd;
    files::eject_reason(
        tool,
        match end {
            RunEnd::NotFound => ToolEnd::NotFound,
            RunEnd::NotStarted => ToolEnd::NotStarted,
            RunEnd::TimedOut => ToolEnd::TimedOut,
            RunEnd::TooLong => ToolEnd::Exit { stderr: "" },
            RunEnd::Exited { err, .. } => ToolEnd::Exit { stderr: err },
        },
    )
}

fn ok(end: &RunEnd) -> bool {
    matches!(end, RunEnd::Exited { ok: true, .. })
}

/// F.3: `gio mount -e`, else `udisksctl unmount` and `power-off` of the mount's device; the reason texts of F.3.
pub fn eject(h: &Helpers, folder: &str) -> Result<(), String> {
    if !files::eject_path_ok(folder) {
        return Err("Invalid drive path".into());
    }
    let t = h.eject_deadline;
    let max = 64 * 1024;
    if ok(&run(
        &h.path,
        "gio",
        &["mount", "-e", "--", folder],
        true,
        t,
        max,
    )) {
        return Ok(());
    }
    // A failure of gio alone is never shown: udisksctl decides.
    let parent = Path::new(folder)
        .parent()
        .and_then(Path::to_str)
        .unwrap_or("");
    let mounts = std::fs::read_to_string(&h.mounts).unwrap_or_default();
    let Some((device, _)) = files::stick_mounts(&mounts, &[parent])
        .into_iter()
        .find(|(src, dir)| dir == folder && files::device_ok(src))
    else {
        return Err("It's no longer mounted".into());
    };
    let un = run(
        &h.path,
        "udisksctl",
        &["unmount", "-b", &device],
        true,
        t,
        max,
    );
    if !ok(&un) {
        return Err(reason("udisksctl", &un));
    }
    let off = run(
        &h.path,
        "udisksctl",
        &["power-off", "-b", &device],
        true,
        t,
        max,
    );
    if !ok(&off) {
        return Err(files::power_off_reason(&reason("udisksctl", &off)));
    }
    Ok(())
}

/// `PlatformEvent::Ejected` carries a `&'static str`: the fixed texts of F.3 keep theirs, a tool's own line becomes
/// "It didn't let go" (gap 3 of `docs/findings-pkg-1-3-g3.md`).
pub fn static_reason(r: &str) -> &'static str {
    const FIXED: [&str; 11] = [
        "Invalid drive path",
        "It's no longer mounted",
        "udisksctl isn't installed",
        "Couldn't start udisksctl",
        "udisksctl timed out",
        "An app still uses it",
        "It didn't let go",
        "The drive was unmounted. Power off failed. An app still uses it",
        "The drive was unmounted. Power off failed. udisksctl timed out",
        "The drive was unmounted. Power off failed. Couldn't start udisksctl",
        "The drive was unmounted. Power off failed. It didn't let go",
    ];
    if let Some(s) = FIXED.iter().find(|s| **s == r) {
        return s;
    }
    if r.starts_with("The drive was unmounted.") {
        FIXED[10]
    } else {
        FIXED[6]
    }
}

/// C.3: the file rule (absolute, regular, not a link, no control character, at most 4096 characters, `lstat` only),
/// then `tesseract <file> stdout`, 15 s, at most 1 MiB of output; lines trimmed, empty ones dropped.
pub fn read_text(h: &Helpers, file: &Path) -> Result<Vec<String>, TextFailure> {
    let Some(s) = file.to_str().filter(|s| files::text_file_ok(s)) else {
        return Err(TextFailure::Unreadable);
    };
    if !std::fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_file()) {
        return Err(TextFailure::Unreadable);
    }
    match run(
        &h.path,
        "tesseract",
        &[s, "stdout"],
        false,
        h.text_deadline,
        1 << 20,
    ) {
        RunEnd::Exited { ok: true, out, .. } => {
            Ok(files::text_lines(&String::from_utf8_lossy(&out)))
        }
        RunEnd::NotFound | RunEnd::NotStarted => Err(TextFailure::NotInstalled),
        _ => Err(TextFailure::Unreadable),
    }
}

/// The start checks of this group (S.3): helpers found by S.4. Texts come from the pure table.
pub fn set_capabilities(c: &mut Capabilities, path_var: &str) {
    let found = |n| sys::find_helper(path_var, n).is_some();
    let table = caps::capabilities(&caps::Probe {
        gio_or_udisksctl: found("gio") || found("udisksctl"),
        tesseract: found("tesseract"),
        ..Default::default()
    });
    for k in [Cap::DiskEject, Cap::TextRecognition, Cap::CaptureExclusion] {
        c.set(k, table.get(k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_platform::Capability;
    use std::os::unix::fs::PermissionsExt;

    fn tool(dir: &Path, name: &str, body: &str) {
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn helpers(name: &str, mounts: &str) -> (Helpers, PathBuf) {
        let d = sys::temp(name);
        let bin = d.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let m = d.join("mounts");
        std::fs::write(&m, mounts).unwrap();
        // Only the fake folder is searched; the fake scripts themselves find sh, sleep and head on the inherited PATH.
        let h = Helpers {
            path: format!("{}", bin.display()),
            mounts: m,
            eject_deadline: Duration::from_millis(600),
            text_deadline: Duration::from_millis(600),
        };
        (h, bin)
    }

    const MOUNTS: &str = "/dev/sdb1 /run/media/ann/MY\\040STICK vfat rw 0 0\n";
    const STICK: &str = "/run/media/ann/MY STICK";

    #[test]
    fn lnx_022_gio_ejects() {
        let (h, bin) = helpers("eject-gio", MOUNTS);
        let log = bin.join("args");
        tool(
            &bin,
            "gio",
            &format!("printf '%s|' \"$@\" > '{}'", log.display()),
        );
        assert_eq!(eject(&h, STICK), Ok(()));
        assert_eq!(
            std::fs::read_to_string(&log).unwrap(),
            "mount|-e|--|/run/media/ann/MY STICK|"
        );
    }

    #[test]
    fn lnx_022_busy_in_german_and_power_off() {
        let (h, bin) = helpers("eject-busy", MOUNTS);
        tool(&bin, "gio", "exit 2");
        // Speaks German unless LC_ALL=C reached it.
        tool(
            &bin,
            "udisksctl",
            "if [ \"$LC_ALL\" = C ]; then echo 'umount: /run/media/ann/MY STICK: target is busy.' >&2; \
             else echo 'Ziel ist beschaeftigt' >&2; fi; exit 1",
        );
        assert_eq!(eject(&h, STICK), Err("An app still uses it".into()));
        tool(
            &bin,
            "udisksctl",
            "[ \"$1\" = unmount ] && [ \"$3\" = /dev/sdb1 ] && exit 0; echo '' >&2; echo ' Error powering off ' >&2; exit 1",
        );
        let r = eject(&h, STICK).unwrap_err();
        assert_eq!(
            r,
            "The drive was unmounted. Power off failed. Error powering off"
        );
        assert_eq!(
            static_reason(&r),
            "The drive was unmounted. Power off failed. It didn't let go"
        );
    }

    #[test]
    fn lnx_022_hanging_tool_and_bad_sources() {
        let (h, bin) = helpers("eject-hang", MOUNTS);
        let pid = bin.join("pid");
        // The sleep is a grandchild in the same group: it must be gone after the deadline too.
        tool(
            &bin,
            "udisksctl",
            &format!("sleep 30 & echo $! > '{}'; wait", pid.display()),
        );
        let t = Instant::now();
        assert_eq!(eject(&h, STICK), Err("udisksctl timed out".into()));
        assert!(t.elapsed() < Duration::from_secs(5));
        let p: i32 = std::fs::read_to_string(&pid)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert_ne!(unsafe { libc::kill(p, 0) }, 0, "grandchild killed");

        std::fs::remove_file(bin.join("udisksctl")).unwrap();
        assert_eq!(eject(&h, STICK), Err("udisksctl isn't installed".into()));
        assert_eq!(
            eject(&h, "run/media/ann/x"),
            Err("Invalid drive path".into())
        );
        assert_eq!(
            eject(&h, "/run/media/ann/a\tb"),
            Err("Invalid drive path".into())
        );
        // Bad sources: not under /dev/, or with ".." or a blank, are no longer mounted.
        for m in [
            "tmpfs /run/media/ann/MY\\040STICK tmpfs rw 0 0\n",
            "/dev/../etc/x /run/media/ann/MY\\040STICK vfat rw 0 0\n",
            "",
        ] {
            std::fs::write(&h.mounts, m).unwrap();
            assert_eq!(eject(&h, STICK), Err("It's no longer mounted".into()));
        }
    }

    #[test]
    fn lnx_028_tesseract_lines_and_refusals() {
        let (h, bin) = helpers("text", "");
        let pic = bin.join("a b.png");
        std::fs::write(&pic, b"png").unwrap();
        assert_eq!(
            read_text(&h, &pic),
            Err(TextFailure::NotInstalled),
            "no tesseract"
        );
        tool(
            &bin,
            "tesseract",
            "[ \"$2\" = stdout ] || exit 3; printf '  Hello  \\n\\n\\t\\nworld\\n'",
        );
        assert_eq!(
            read_text(&h, &pic),
            Ok(vec!["Hello".to_string(), "world".to_string()])
        );
        let link = bin.join("link.png");
        std::os::unix::fs::symlink(&pic, &link).unwrap();
        for bad in [
            link.clone(),
            bin.clone(),
            PathBuf::from("rel.png"),
            PathBuf::from("/tmp/a\nb.png"),
            PathBuf::from(format!("/{}", "a".repeat(4096))),
            bin.join("missing.png"),
        ] {
            assert_eq!(read_text(&h, &bad), Err(TextFailure::Unreadable), "{bad:?}");
        }
        tool(&bin, "tesseract", "exit 1");
        assert_eq!(read_text(&h, &pic), Err(TextFailure::Unreadable));
        tool(&bin, "tesseract", "exec sleep 30");
        assert_eq!(read_text(&h, &pic), Err(TextFailure::Unreadable), "hangs");
        tool(&bin, "tesseract", "exec head -c 2000000 /dev/zero");
        assert_eq!(
            read_text(&h, &pic),
            Err(TextFailure::Unreadable),
            "over 1 MiB"
        );
    }

    #[test]
    fn group_3_capabilities_from_path() {
        let (h, bin) = helpers("caps", "");
        let mut c = Capabilities::all(Capability::Available);
        set_capabilities(&mut c, &h.path);
        assert!(matches!(c.get(Cap::DiskEject), Capability::Missing(_)));
        assert!(matches!(
            c.get(Cap::TextRecognition),
            Capability::Missing(_)
        ));
        assert!(matches!(
            c.get(Cap::CaptureExclusion),
            Capability::Missing(_)
        ));
        tool(&bin, "udisksctl", "exit 0");
        tool(&bin, "tesseract", "exit 0");
        // A relative or "." PATH entry is never used (S.4).
        set_capabilities(&mut c, &format!(".:bin:{}", h.path));
        assert_eq!(c.get(Cap::DiskEject), Capability::Available);
        assert_eq!(c.get(Cap::TextRecognition), Capability::Available);
        set_capabilities(&mut c, ".");
        assert!(matches!(c.get(Cap::DiskEject), Capability::Missing(_)));
    }
}
