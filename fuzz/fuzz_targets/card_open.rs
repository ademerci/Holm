#![no_main]
use libfuzzer_sys::fuzz_target;

thread_local!(static K: holm_crypto::InviteKeys = holm_crypto::InviteKeys::derive(&holm_crypto::new_invite_code().unwrap()).unwrap());
fuzz_target!(|s: &str| { K.with(|k| { let _ = holm_crypto::open_card(k, s); }); });
