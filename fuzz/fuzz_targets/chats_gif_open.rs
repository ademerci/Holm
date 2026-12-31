#![no_main]
use libfuzzer_sys::fuzz_target;

thread_local!(static ID: holm_crypto::Identity = holm_crypto::Identity::generate().unwrap());
fuzz_target!(|b: &[u8]| { ID.with(|id| {
    let _ = holm_crypto::open_chats(id.chat_file_key(), b);
    let _ = holm_crypto::open_gif(&holm_crypto::gif_key(id.chat_file_key()), "a.gif", b);
}); });
