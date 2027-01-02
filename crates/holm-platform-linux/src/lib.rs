//! `holm-platform-linux`: the Linux backend of `docs/design/platform-linux.md`.
//!
//! `pure` is the parsing half (architecture 6.4 point 2): rules on numbers, texts and folders that need no X server, bus or
//! sound server, so its tests run on Windows and Linux. `system` (Linux only) talks to the system; what it does not do yet
//! is listed in `docs/findings-pkg-1-3.md`.

#[cfg(target_os = "linux")]
pub mod bus;
#[cfg(target_os = "linux")]
pub mod cam;
#[cfg(target_os = "linux")]
pub mod dbus;
#[cfg(all(test, target_os = "linux"))]
mod dbus_tests;
#[cfg(target_os = "linux")]
pub mod devices;
#[cfg(target_os = "linux")]
pub mod drives;
#[cfg(target_os = "linux")]
pub mod portal;
pub mod pure;
#[cfg(target_os = "linux")]
pub mod sense;
#[cfg(target_os = "linux")]
pub mod shot;
#[cfg(target_os = "linux")]
pub mod sound;
#[cfg(all(test, target_os = "linux"))]
mod sound_tests;
#[cfg(target_os = "linux")]
pub mod system;
#[cfg(target_os = "linux")]
pub mod x11;
