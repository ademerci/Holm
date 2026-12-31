#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|b: &[u8]| {
    let k = holm_crypto::LocalKey::from_bytes([7; 32]);
    for p in [holm_crypto::Purpose::FriendsKey, holm_crypto::Purpose::Account, holm_crypto::Purpose::TotpStore] {
        let _ = holm_crypto::open_local(&k, p, b);
    }
});
