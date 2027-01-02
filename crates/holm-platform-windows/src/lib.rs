//! `holm-platform-windows`: the Windows backend of `docs/design/platform-windows.md`.
//!
//! The pure half (`pure`) turns raw Windows answers into the types of `holm-platform`; it builds and is tested on
//! Windows and Linux (architecture 6.4, *Windows and Linux*). The Windows half (`win`) makes the system calls.

pub mod pool;
pub mod pure;

#[cfg(windows)]
mod win;

#[cfg(windows)]
pub use win::{Presented, WindowsPlatform};
