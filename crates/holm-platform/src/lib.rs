//! `holm-platform`: the platform traits of architecture 6.1, the capabilities of 6.2 and the two fakes of 6.4
//! (`EmptyPlatform`, `ScriptedPlatform`). Names follow `platform-windows.md` and `platform-linux.md` (*Inputs and outputs*).

mod event;
mod fakes;
mod traits;
mod types;

pub use event::*;
pub use fakes::{Call, EmptyPlatform, ScriptedPlatform};
pub use traits::*;
pub use types::*;

#[cfg(test)]
mod tests;
