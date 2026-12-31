#![no_main]
use libfuzzer_sys::fuzz_target;

use holm_crypto::{Channel, Role, ShareSecret, channel_keys};
fuzz_target!(|b: &[u8]| {
    let keys = channel_keys(ShareSecret::from_bytes([3; 16]).channel()).unwrap();
    let ch = Channel::new(keys, Role::Responder, b, std::io::sink());
    while ch.receive().is_ok() {}
});
