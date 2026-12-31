#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|s: &str| {
    let _ = holm_crypto::find_invite_code(s, true);
    let _ = holm_crypto::find_invite_code(s, false);
});
