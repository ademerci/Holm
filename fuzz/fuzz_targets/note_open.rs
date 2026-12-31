#![no_main]
use libfuzzer_sys::fuzz_target;

thread_local!(static ID: holm_crypto::Identity = holm_crypto::Identity::generate().unwrap());
fuzz_target!(|s: &str| { ID.with(|id| { let _ = holm_crypto::open_note(holm_crypto::Suite::Suite1, id, s); }); });
