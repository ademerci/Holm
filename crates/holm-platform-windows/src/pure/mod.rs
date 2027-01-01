//! The pure half: no system call, no input or output. Each module names the steps of `platform-windows.md` it serves.

pub mod apps;
pub mod audio;
pub mod autostart;
pub mod badges;
pub mod bluetooth;
pub mod caps;
pub mod clip;
pub mod dialogs;
pub mod drag;
pub mod eject;
pub mod front;
pub mod keys;
pub mod logos;
pub mod loudness;
pub mod net;
pub mod players;
pub mod power;
pub mod privacy;
pub mod procs;
pub mod proxy;
pub mod screens;
pub mod shell;
pub mod sqlite;
pub mod text;
pub mod wait;
pub mod watch;
