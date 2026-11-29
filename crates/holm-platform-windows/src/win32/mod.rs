//! Windows-only Win32, COM, WinRT, CoreAudio, SetupDi, and DPAPI subsystems.
//! (Checkpoint: foundational modules implemented; remaining Win32 subsystems queued for resume.)

pub mod async_bridge;
pub mod dll_security;
pub mod msg_loop;
pub mod native;
pub mod winrt_abi;
