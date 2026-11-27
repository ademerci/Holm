pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod audio_math;
pub mod cover_math;
pub mod design;
pub mod diag;
pub mod layout;
pub mod security;
pub mod settings;
pub mod spring;

pub mod notify {}
pub mod system {}
pub mod tools;
pub mod updates {}
