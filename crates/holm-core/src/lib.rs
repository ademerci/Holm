use std::sync::Once;

pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Installs `rustls::crypto::aws_lc_rs::default_provider()` once before building any `reqwest::Client`.
pub fn ensure_rustls_provider() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    });
}

pub mod account;
pub mod audio_math;
pub mod cover_math;
pub mod design;
pub mod diag;
pub mod layout;
pub mod notify;
pub mod security;
pub mod settings;
pub mod sharing;
pub mod spring;
pub mod system;
pub mod tools;
pub mod updates;
