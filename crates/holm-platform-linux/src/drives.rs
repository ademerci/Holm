//! Removable drives via `inotify` (`/run/media/$USER`, `/media/$USER`), `/proc/self/mounts`,
//! `rustix::fs::statvfs`, and safe ejection (`gio mount -e` / `udisksctl`).

use std::fs;
use std::mem::MaybeUninit;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use holm_platform::{EventHub, RemovableDrive, RemovableDrivesPlatform, Subscription};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::inotify::{CreateFlags, ReadFlags, Reader, WatchFlags, add_watch, init};
use rustix::fs::statvfs;

pub struct LinuxRemovableDrivesPlatform {
    arrived: EventHub<RemovableDrive>,
    removed: EventHub<String>,
    stopping: Arc<AtomicBool>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl Default for LinuxRemovableDrivesPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxRemovableDrivesPlatform {
    pub fn new() -> Self {
        Self {
            arrived: EventHub::new(),
            removed: EventHub::new(),
            stopping: Arc::new(AtomicBool::new(false)),
            worker: Mutex::new(None),
        }
    }

    fn roots() -> Vec<PathBuf> {
        let user = std::env::var("USER")
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(|| std::env::var("LOGNAME").ok().filter(|s| !s.is_empty()))
            .unwrap_or_default();
        if user.is_empty() {
            return Vec::new();
        }
        [
            Path::new("/run/media").join(&user),
            Path::new("/media").join(&user),
        ]
        .into_iter()
        .filter(|p| p.is_dir())
        .collect()
    }

    pub fn is_mount_point(path: &str, mounts_file: &str) -> bool {
        let Ok(content) = fs::read_to_string(mounts_file) else {
            return false;
        };
        for line in content.lines() {
            let mut fields = line.split(' ');
            let _dev = fields.next();
            if let Some(mp) = fields.next()
                && mp.replace("\\040", " ") == path
            {
                return true;
            }
        }
        false
    }

    fn device_of(path: &str, mounts_file: &str) -> Option<String> {
        let content = fs::read_to_string(mounts_file).ok()?;
        for line in content.lines() {
            let mut fields = line.split(' ');
            let dev = fields.next()?;
            let mp = fields.next()?;
            if mp.replace("\\040", " ") == path {
                return Self::is_safe_block_device(dev).then(|| dev.to_string());
            }
        }
        None
    }

    /// Only a device node under `/dev/` goes to `udisksctl -b`, never an option or another path.
    fn is_safe_block_device(device: &str) -> bool {
        device.len() > 5
            && device.starts_with("/dev/")
            && !device.contains("..")
            && !device.chars().any(|c| c.is_control() || c.is_whitespace())
    }

    fn read_drive(path: &Path) -> Option<RemovableDrive> {
        let path_str = path.to_string_lossy().into_owned();
        if !Self::is_mount_point(&path_str, "/proc/self/mounts") {
            return None;
        }
        let vfs = statvfs(path).ok()?;
        let frsize = if vfs.f_frsize > 0 {
            vfs.f_frsize
        } else {
            vfs.f_bsize
        };
        let total = i64::try_from(vfs.f_blocks.saturating_mul(frsize)).unwrap_or(i64::MAX);
        let free = i64::try_from(vfs.f_bavail.saturating_mul(frsize)).unwrap_or(i64::MAX);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path_str.clone());
        Some(RemovableDrive {
            id: path_str.clone(),
            name,
            root: path_str,
            total,
            free,
        })
    }

    /// Runs `tool` with `args` and a bounded timeout, killing the entire process group if it
    /// hangs even while stdout/stderr pipes remain open.
    pub async fn run_async(
        tool: &str,
        args: &[&str],
        time_limit: Option<Duration>,
    ) -> Option<String> {
        let tool_owned = tool.to_string();
        let args_owned: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        let limit = time_limit.unwrap_or(Duration::from_secs(20));

        tokio::task::spawn_blocking(move || Self::run_blocking(&tool_owned, &args_owned, limit))
            .await
            .unwrap_or_else(|e| Some(e.to_string()))
    }

    fn run_blocking(tool: &str, args: &[String], limit: Duration) -> Option<String> {
        let mut cmd = Command::new(tool);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Some(format!("{tool} isn't installed"));
            }
            Err(_) => return Some(format!("Couldn't start {tool}")),
        };

        let pgid = child.id() as i32;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let out_thread = std::thread::spawn(move || {
            if let Some(mut s) = stdout {
                let _ = std::io::copy(&mut s, &mut std::io::sink());
            }
        });
        let err_thread = std::thread::spawn(move || {
            let mut buf = String::new();
            if let Some(mut s) = stderr {
                let _ = std::io::Read::read_to_string(&mut s, &mut buf);
            }
            buf
        });

        let deadline = Instant::now() + limit;
        let status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break Some(st),
                Ok(None) => {
                    if Instant::now() >= deadline {
                        unsafe {
                            libc::killpg(pgid, libc::SIGKILL);
                        }
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = out_thread.join();
                        let _ = err_thread.join();
                        return Some(format!("{tool} timed out"));
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => break None,
            }
        };

        let _ = out_thread.join();
        let err_text = err_thread.join().unwrap_or_default();
        if status.is_some_and(|s| s.success()) {
            return None;
        }
        let first = err_text
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("");
        if first.to_ascii_lowercase().contains("busy") {
            Some("An app still uses it".to_string())
        } else if !first.is_empty() {
            Some(first.to_string())
        } else {
            Some("It didn't let go".to_string())
        }
    }

    async fn eject_async(id: &str) -> Option<String> {
        if id.trim().is_empty() || id.chars().any(char::is_control) || !id.starts_with('/') {
            return Some("Invalid drive path".to_string());
        }
        let _ = Self::run_async("gio", &["mount", "-e", "--", id], None).await?;
        let Some(device) = Self::device_of(id, "/proc/self/mounts") else {
            return Some("It's no longer mounted".to_string());
        };
        if let Some(problem) = Self::run_async("udisksctl", &["unmount", "-b", &device], None).await {
            return Some(problem);
        }
        if let Some(power_problem) =
            Self::run_async("udisksctl", &["power-off", "-b", &device], None).await
        {
            return Some(format!(
                "The drive was unmounted. Power off failed. {power_problem}"
            ));
        }
        None
    }
}

impl Drop for LinuxRemovableDrivesPlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

impl RemovableDrivesPlatform for LinuxRemovableDrivesPlatform {
    fn subscribe_arrived(&self, cb: Arc<dyn Fn(&RemovableDrive) + Send + Sync>) -> Subscription {
        self.arrived.subscribe(cb)
    }

    fn subscribe_removed(&self, cb: Arc<dyn Fn(&str) + Send + Sync>) -> Subscription {
        self.removed.subscribe(Arc::new(move |s: &String| cb(s)))
    }

    fn start(&self) {
        let mut guard = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            return;
        }
        let roots = Self::roots();
        if roots.is_empty() {
            return;
        }
        let Ok(ino) = init(CreateFlags::CLOEXEC) else {
            return;
        };
        let mut watches: Vec<(i32, PathBuf)> = Vec::new();
        for root in roots {
            if let Ok(wd) = add_watch(
                &ino,
                &root,
                WatchFlags::CREATE | WatchFlags::DELETE | WatchFlags::ONLYDIR,
            ) {
                watches.push((wd, root));
            }
        }
        if watches.is_empty() {
            return;
        }

        self.stopping.store(false, Ordering::SeqCst);
        let stopping = Arc::clone(&self.stopping);
        let arrived = self.arrived.clone();
        let removed = self.removed.clone();

        let handle = std::thread::Builder::new()
            .name("Holm drives watch".to_string())
            .spawn(move || {
                let mut buf = [MaybeUninit::<u8>::uninit(); 4096];
                let timeout = Timespec {
                    tv_sec: 1,
                    tv_nsec: 0,
                };
                while !stopping.load(Ordering::SeqCst) {
                    let mut pfd = [PollFd::new(&ino, PollFlags::IN)];
                    match poll(&mut pfd, Some(&timeout)) {
                        Ok(0) => continue,
                        Ok(_) => {}
                        Err(_) => break,
                    }
                    let mut reader = Reader::new(&ino, &mut buf);
                    while let Ok(ev) = reader.next() {
                        let Some(name) = ev.file_name() else {
                            continue;
                        };
                        let name_str = name.to_string_lossy();
                        let Some((_, root)) = watches.iter().find(|(wd, _)| *wd == ev.wd()) else {
                            continue;
                        };
                        let full = root.join(name_str.as_ref());
                        if ev.events().contains(ReadFlags::CREATE) {
                            let arrived_cb = arrived.clone();
                            let stop_flag = Arc::clone(&stopping);
                            std::thread::spawn(move || {
                                for _ in 0..20 {
                                    if stop_flag.load(Ordering::SeqCst) {
                                        return;
                                    }
                                    std::thread::sleep(Duration::from_millis(250));
                                    if let Some(drive) = Self::read_drive(&full) {
                                        arrived_cb.emit(&drive);
                                        return;
                                    }
                                    if !full.exists() {
                                        return;
                                    }
                                }
                            });
                        } else if ev.events().contains(ReadFlags::DELETE) {
                            removed.emit(&full.to_string_lossy().into_owned());
                        }
                    }
                }
            })
            .ok();
        *guard = handle;
    }

    fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        let handle = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(h) = handle {
            let _ = h.join();
        }
    }

    fn present(&self) -> Vec<RemovableDrive> {
        let mut drives = Vec::new();
        for root in Self::roots() {
            let Ok(entries) = fs::read_dir(root) else {
                continue;
            };
            for entry in entries.flatten() {
                if let Some(drive) = Self::read_drive(&entry.path()) {
                    drives.push(drive);
                }
            }
        }
        drives
    }

    fn eject(&self, id: &str) -> Option<String> {
        crate::block_on(Self::eject_async(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn device_of_requires_dev_prefix_for_block_devices() {
        let file = NamedTempFile::new().unwrap();
        fs::write(
            file.path(),
            "/dev/sdb1 /run/media/me/USB vfat rw 0 0\n\
             --help /run/media/me/EVIL fuse rw 0 0\n\
             tmpfs /run/media/me/TMP tmpfs rw 0 0\n\
             /dev/../etc/passwd /run/media/me/TRAV ext4 rw 0 0\n",
        )
        .unwrap();
        let mounts = file.path().to_str().unwrap();
        let device_of = |path: &str| LinuxRemovableDrivesPlatform::device_of(path, mounts);
        assert_eq!(device_of("/run/media/me/USB").as_deref(), Some("/dev/sdb1"));
        assert_eq!(device_of("/run/media/me/EVIL"), None);
        assert_eq!(device_of("/run/media/me/TMP"), None);
        assert_eq!(device_of("/run/media/me/TRAV"), None);
        assert!(!LinuxRemovableDrivesPlatform::is_safe_block_device("/dev/"));
    }

    #[test]
    fn folder_is_drive_once_it_is_mount_point() {
        let file = NamedTempFile::new().unwrap();
        fs::write(
            file.path(),
            "/dev/sda2 / ext4 rw 0 0\n/dev/sdb1 /run/media/me/MY\\040STICK vfat rw,nosuid 0 0\n",
        )
        .unwrap();
        let mounts = file.path().to_str().unwrap();
        assert!(LinuxRemovableDrivesPlatform::is_mount_point(
            "/run/media/me/MY STICK",
            mounts
        ));
        assert!(!LinuxRemovableDrivesPlatform::is_mount_point(
            "/run/media/me/OTHER",
            mounts
        ));
    }

    #[tokio::test]
    async fn drive_command_times_out_while_output_streams_are_open() {
        let res = tokio::time::timeout(
            Duration::from_secs(5),
            LinuxRemovableDrivesPlatform::run_async(
                "sh",
                &["-c", "sleep 20"],
                Some(Duration::from_secs(1)),
            ),
        )
        .await
        .expect("outer watchdog timed out");
        assert_eq!(res, Some("sh timed out".to_string()));
    }
}
