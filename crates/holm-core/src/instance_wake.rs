use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use aws_lc_rs::digest;

use crate::diag::Diag;
use crate::sharing::crypto::hex_lower;

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};

#[cfg(unix)]
use crate::security::SecurityGuards;

/// Handle returned by [`InstanceWake::listen`]. Dropping it stops the wake listener
/// cleanly and removes the socket / closes OS handles.
pub struct WakeHandle {
    stopped: Arc<AtomicBool>,
    #[cfg(unix)]
    socket_path: PathBuf,
    #[cfg(windows)]
    stop_event: usize,
    #[cfg(windows)]
    wake_event: usize,
    thread: Option<JoinHandle<()>>,
}

impl Drop for WakeHandle {
    fn drop(&mut self) {
        if self.stopped.swap(true, Ordering::AcqRel) {
            return;
        }
        #[cfg(unix)]
        {
            // Connect once so a blocking accept() wakes immediately, then clean up socket file.
            let _ = UnixStream::connect(&self.socket_path);
            let _ = std::fs::remove_file(&self.socket_path);
        }
        #[cfg(windows)]
        {
            if self.stop_event != 0 {
                // SAFETY: `stop_event` is a valid Win32 event handle owned by this `WakeHandle`.
                unsafe {
                    win32::SetEvent(self.stop_event as *mut core::ffi::c_void);
                }
            }
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        #[cfg(windows)]
        {
            // SAFETY: thread has joined, so neither handle is waited on anymore; close both once.
            unsafe {
                if self.wake_event != 0 {
                    win32::CloseHandle(self.wake_event as *mut core::ffi::c_void);
                }
                if self.stop_event != 0 {
                    win32::CloseHandle(self.stop_event as *mut core::ffi::c_void);
                }
            }
        }
    }
}

/// Wakes a running Holm instance when a second instance starts: uses a per-folder
/// named `EventWaitHandle` on Windows and a `0600` Unix domain socket on Unix, blocking with zero idle CPU.
pub struct InstanceWake;

impl InstanceWake {
    /// Signals a running Holm instance listening for `folder`. Returns `true` if delivered.
    pub fn signal(folder: &Path) -> bool {
        #[cfg(windows)]
        {
            Self::signal_windows(folder)
        }
        #[cfg(unix)]
        {
            Self::signal_unix(folder)
        }
        #[cfg(not(any(windows, unix)))]
        {
            let _ = folder;
            false
        }
    }

    /// Starts listening for wake signals targeting `folder` and invokes `on_wake` on each signal.
    /// Returns `None` if binding the listener fails.
    pub fn listen(folder: &Path, on_wake: impl Fn() + Send + Sync + 'static) -> Option<WakeHandle> {
        #[cfg(windows)]
        {
            match Self::listen_windows(folder, Arc::new(on_wake)) {
                Ok(h) => Some(h),
                Err(e) => {
                    Diag::log(&format!("Wake listener: {e}"));
                    None
                }
            }
        }
        #[cfg(unix)]
        {
            match Self::listen_unix(folder, Arc::new(on_wake)) {
                Ok(h) => Some(h),
                Err(e) => {
                    Diag::log(&format!("Wake listener: {e}"));
                    None
                }
            }
        }
        #[cfg(not(any(windows, unix)))]
        {
            let _ = (folder, on_wake);
            None
        }
    }

    /// Stable 16-hex-char identifier derived from the normalized absolute folder path.
    pub fn folder_tag(folder: &Path) -> String {
        let abs = normalize_lexical_abs(folder);
        let s = abs.to_string_lossy();
        let trimmed = s.trim_end_matches(['/', '\\']);
        #[cfg(windows)]
        let normalized = trimmed.to_ascii_lowercase();
        #[cfg(not(windows))]
        let normalized = trimmed.to_string();
        let digest = digest::digest(&digest::SHA256, normalized.as_bytes());
        hex_lower(&digest.as_ref()[..8])
    }

    /// Computes the Unix domain socket path for `folder`, falling back to a private temp
    /// directory when `<folder>/holm-wake.sock` would approach Linux's 108-byte `sun_path` limit.
    #[cfg(unix)]
    pub fn unix_socket_path(folder: &Path) -> std::io::Result<PathBuf> {
        let direct = folder.join("holm-wake.sock");
        if direct.to_string_lossy().len() <= 100 {
            return Ok(direct);
        }
        let dir = SecurityGuards::get_private_temp_directory("Wake")?;
        Ok(dir.join(format!("wake-{}.sock", Self::folder_tag(folder))))
    }

    #[cfg(unix)]
    fn signal_unix(folder: &Path) -> bool {
        let Ok(path) = Self::unix_socket_path(folder) else {
            return false;
        };
        UnixStream::connect(&path).is_ok()
    }

    #[cfg(unix)]
    fn listen_unix(
        folder: &Path,
        on_wake: Arc<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<WakeHandle> {
        let path = Self::unix_socket_path(folder)?;
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
        {
            SecurityGuards::ensure_private_directory(dir)?;
        }
        let _ = std::fs::remove_file(&path);

        let listener = match UnixListener::bind(&path) {
            Ok(l) => l,
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                return Err(e);
            }
        };
        SecurityGuards::set_private_permissions(&path);

        let stopped = Arc::new(AtomicBool::new(false));
        let stopped_bg = Arc::clone(&stopped);
        let thread = std::thread::Builder::new()
            .name("Holm wake".to_string())
            .spawn(move || {
                while !stopped_bg.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            drop(stream);
                            if stopped_bg.load(Ordering::Acquire) {
                                break;
                            }
                            on_wake();
                        }
                        Err(_) => {
                            if stopped_bg.load(Ordering::Acquire) {
                                break;
                            }
                        }
                    }
                }
            })?;

        Ok(WakeHandle {
            stopped,
            socket_path: path,
            thread: Some(thread),
        })
    }

    #[cfg(windows)]
    fn windows_event_name(folder: &Path) -> Vec<u16> {
        let name = format!(r"Local\Holm_Wake_{}", Self::folder_tag(folder));
        name.encode_utf16().chain(std::iter::once(0)).collect()
    }

    #[cfg(windows)]
    fn signal_windows(folder: &Path) -> bool {
        let wide = Self::windows_event_name(folder);
        // SAFETY: `wide` is NUL-terminated UTF-16; returned handle is checked non-null and closed before returning.
        unsafe {
            let h = win32::OpenEventW(win32::EVENT_MODIFY_STATE, 0, wide.as_ptr());
            if h.is_null() {
                return false;
            }
            let ok = win32::SetEvent(h) != 0;
            win32::CloseHandle(h);
            ok
        }
    }

    #[cfg(windows)]
    fn listen_windows(
        folder: &Path,
        on_wake: Arc<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<WakeHandle> {
        let wide = Self::windows_event_name(folder);
        // SAFETY: `wide` is NUL-terminated UTF-16. On error, `stop_event` / `wake_event` are cleaned up before returning.
        let (wake_raw, stop_raw) = unsafe {
            let wake_h = win32::CreateEventW(std::ptr::null(), 0, 0, wide.as_ptr());
            if wake_h.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let stop_h = win32::CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
            if stop_h.is_null() {
                let err = std::io::Error::last_os_error();
                win32::CloseHandle(wake_h);
                return Err(err);
            }
            (wake_h as usize, stop_h as usize)
        };

        let stopped = Arc::new(AtomicBool::new(false));
        let stopped_bg = Arc::clone(&stopped);
        let thread = std::thread::Builder::new()
            .name("Holm wake".to_string())
            .spawn(move || {
                let handles = [
                    wake_raw as *mut core::ffi::c_void,
                    stop_raw as *mut core::ffi::c_void,
                ];
                while !stopped_bg.load(Ordering::Acquire) {
                    // SAFETY: both handles remain open until `WakeHandle::drop` joins this thread.
                    let wait = unsafe {
                        win32::WaitForMultipleObjects(2, handles.as_ptr(), 0, win32::INFINITE)
                    };
                    if wait == 0 {
                        if stopped_bg.load(Ordering::Acquire) {
                            break;
                        }
                        on_wake();
                    } else {
                        break;
                    }
                }
            })?;

        Ok(WakeHandle {
            stopped,
            stop_event: stop_raw,
            wake_event: wake_raw,
            thread: Some(thread),
        })
    }
}

#[cfg(windows)]
mod win32 {
    pub const EVENT_MODIFY_STATE: u32 = 0x0002;
    pub const INFINITE: u32 = 0xFFFF_FFFF;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn CreateEventW(
            lp_event_attributes: *const core::ffi::c_void,
            b_manual_reset: i32,
            b_initial_state: i32,
            lp_name: *const u16,
        ) -> *mut core::ffi::c_void;
        pub fn OpenEventW(
            dw_desired_access: u32,
            b_inherit_handle: i32,
            lp_name: *const u16,
        ) -> *mut core::ffi::c_void;
        pub fn SetEvent(h_event: *mut core::ffi::c_void) -> i32;
        pub fn WaitForMultipleObjects(
            n_count: u32,
            lp_handles: *const *mut core::ffi::c_void,
            b_wait_all: i32,
            dw_milliseconds: u32,
        ) -> u32;
        pub fn CloseHandle(h_object: *mut core::ffi::c_void) -> i32;
    }
}

fn normalize_lexical_abs(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    let mut out = PathBuf::new();
    let mut has_root = false;
    let mut normal_depth = 0usize;
    for comp in abs.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => {
                out.push(Component::RootDir.as_os_str());
                has_root = true;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if normal_depth > 0 {
                    out.pop();
                    normal_depth -= 1;
                } else if !has_root {
                    out.push(Component::ParentDir.as_os_str());
                }
            }
            Component::Normal(seg) => {
                out.push(seg);
                normal_depth += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Condvar;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    use super::*;

    #[test]
    fn signal_wakes_running_instance_multiple_times_and_stops_after_drop() {
        let dir = std::env::temp_dir().join(format!(
            "holm-wake-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        assert!(!InstanceWake::signal(&dir));

        let count = Arc::new(AtomicUsize::new(0));
        let pair = Arc::new((Mutex::new(0usize), Condvar::new()));

        let c_bg = Arc::clone(&count);
        let p_bg = Arc::clone(&pair);
        let listener = InstanceWake::listen(&dir, move || {
            let n = c_bg.fetch_add(1, Ordering::SeqCst) + 1;
            let (lock, cv) = &*p_bg;
            let mut g = lock.lock().unwrap();
            *g = n;
            cv.notify_all();
        })
        .expect("wake listener should start");

        assert!(InstanceWake::signal(&dir));
        {
            let (lock, cv) = &*pair;
            let g = lock.lock().unwrap();
            let (g, res) = cv
                .wait_timeout_while(g, Duration::from_secs(3), |v| *v < 1)
                .unwrap();
            assert!(!res.timed_out(), "first wake signal was not received");
            assert!(*g >= 1);
        }

        assert!(InstanceWake::signal(&dir));
        {
            let (lock, cv) = &*pair;
            let g = lock.lock().unwrap();
            let (g, res) = cv
                .wait_timeout_while(g, Duration::from_secs(3), |v| *v < 2)
                .unwrap();
            assert!(!res.timed_out(), "second wake signal was not received");
            assert_eq!(*g, 2);
        }

        drop(listener);
        assert_eq!(count.load(Ordering::SeqCst), 2);
        assert!(!InstanceWake::signal(&dir));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_tag_is_stable_and_differs_between_folders() {
        let a = std::env::temp_dir().join("holm-tag-a");
        let a_slash = PathBuf::from(format!("{}/", a.to_string_lossy()));
        let b = std::env::temp_dir().join("holm-tag-b");
        assert_eq!(InstanceWake::folder_tag(&a), InstanceWake::folder_tag(&a_slash));
        assert_ne!(InstanceWake::folder_tag(&a), InstanceWake::folder_tag(&b));
        assert_eq!(InstanceWake::folder_tag(&a).len(), 16);
    }
}
