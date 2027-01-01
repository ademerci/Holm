#![no_main]
use libfuzzer_sys::fuzz_target;

use holm_crypto::{Nearby, Role};
fuzz_target!(|b: &[u8]| {
    if b.len() >= 2 { let _ = Nearby::peer_length([b[0], b[1]]); }
    let (n, _) = Nearby::start(Role::Initiator).unwrap();
    let _ = n.finish(b);
});
