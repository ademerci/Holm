//! Windows platform backend for Holm (`Holm.Platform.Windows` port).
//!
//! Pure-logic modules under [`logic`] compile unconditionally on all targets so unit tests run
//! natively on Linux as well as Windows. All Win32 / COM / WinRT / DPAPI implementations are
//! gated behind `#[cfg(target_os = "windows")]`.

pub mod logic;

pub fn is_supported() -> bool {
    cfg!(target_os = "windows")
}
