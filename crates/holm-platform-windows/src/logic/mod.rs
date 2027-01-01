//! Pure cross-OS logic ported from `Holm.Platform.Windows` so it compiles and is
//! unit-tested natively on Linux as well as Windows, delegating to shared
//! primitives in `holm-core` and `holm-platform`.

pub mod audio;
pub mod autostart;
pub mod bluetooth;
pub mod call_media;
pub mod clipboard;
pub mod connectivity;
pub mod drives;
pub mod foreground;
pub mod handy;
pub mod identity;
pub mod input;
pub mod location;
pub mod media_aumid;
pub mod notifications;
pub mod ocr;
pub mod power;
pub mod sensors;
pub mod shell;
pub mod store;
pub mod window;
