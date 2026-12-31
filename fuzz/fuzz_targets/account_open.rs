#![no_main]
use libfuzzer_sys::fuzz_target;

use holm_crypto::{Secret, section_open, vault_open};
fuzz_target!(|s: &str| {
    let k = Secret::from_bytes([9; 32]);
    let _ = vault_open(&k, "uid", s);
    let _ = section_open(&k, "uid", "notes", s);
    let _ = holm_crypto::normalize_email(s);
});
