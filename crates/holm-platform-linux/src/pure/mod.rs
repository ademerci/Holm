//! The pure half of the Linux backend; every function here is free of system calls except `helper` and `battery`, which
//! read the folders they are given.

pub mod autostart;
pub mod bus;
pub mod caps;
pub mod capture;
pub mod files;
pub mod keys;
pub mod media;
pub mod net;
pub mod screen;
pub mod sound;
pub mod sys;
