//! COM apartment guard and executor-agnostic `BoxFuture` bridge for blocking WinRT / COM / SQLite work.

use std::ptr;
use std::sync::OnceLock;

use holm_platform::BoxFuture;
use windows_sys::Win32::Foundation::S_FALSE;
use windows_sys::Win32::System::Com::{
    CO_MTA_USAGE_COOKIE, COINIT_MULTITHREADED, CoIncrementMTAUsage, CoInitializeEx, CoUninitialize,
};

/// Pins the process-wide COM Multi-Threaded Apartment (MTA) alive once so transient
/// `ComGuard::enter_mta()` drops never drop process MTA usage to 0 while long-lived
/// COM/WinRT objects remain held across calls.
pub fn ensure_mta_alive() {
    static MTA_PINNED: OnceLock<bool> = OnceLock::new();
    let _ = MTA_PINNED.get_or_init(|| {
        let mut cookie: CO_MTA_USAGE_COOKIE = ptr::null_mut();
        unsafe { CoIncrementMTAUsage(&mut cookie) == 0 }
    });
}

/// Ensures the current OS thread is initialized in a COM apartment (`COINIT_MULTITHREADED`).
pub struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    pub fn enter_mta() -> Self {
        ensure_mta_alive();
        let hr = unsafe { CoInitializeEx(ptr::null(), COINIT_MULTITHREADED as u32) };
        // S_OK (0) or S_FALSE (1) require balanced CoUninitialize; RPC_E_CHANGED_MODE (0x80010106) does not.
        Self {
            should_uninit: hr == 0 || hr == S_FALSE,
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Runs `work` on a dedicated OS thread with an MTA COM apartment and returns an executor-agnostic
/// `BoxFuture` backed by `tokio::sync::oneshot`.
pub fn spawn_mta_future<T, F>(work: F) -> BoxFuture<'static, T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("holm-win32-async".to_string())
        .spawn(move || {
            let _com = ComGuard::enter_mta();
            let result = work();
            let _ = tx.send(result);
        })
        .expect("failed to spawn holm-win32-async worker thread");

    Box::pin(async move {
        rx.await
            .expect("holm-win32-async worker panicked before sending result")
    })
}
