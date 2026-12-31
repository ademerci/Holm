//! `holm-platform-linux`: the Linux backend of `docs/design/platform-linux.md`.
//!
//! `pure` is the parsing half (architecture 6.4 point 2): rules on numbers, texts and folders that need no X server, bus or
//! sound server, so its tests run on Windows and Linux. The parts that talk to the system come in later steps of package 1.3
//! (`docs/findings-pkg-1-3.md` lists what is not built yet).

pub mod pure;
