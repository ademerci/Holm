# M2b Sharing (`crates/holm-core/src/sharing/`) — WIP Shutdown Backup

Saved at shutdown (`2026-11-29T21:05Z`) because Worker `b0d346ca` was interrupted mid-implementation.

## Contents
- 12 partial `.rs` modules copied from `crates/holm-core/src/sharing/`:
  `mod.rs`, `chat.rs`, `crypto.rs`, `file_transfer.rs`, `friend_invite.rs`, `nearby.rs`, `relay_link.rs`, `screen_stream.rs`, `secure_channel.rs`, `send_later.rs`, `share_code.rs`, `waves.rs`.
- `m2b-cargo-lib.diff`: diff of `crates/holm-core/Cargo.toml` (adding `httparse`, `socket2`, `tokio-rustls`, `unicode-segmentation`, `webpki-root-certs`, `zeroize`) and `crates/holm-core/src/lib.rs` (`pub mod sharing;`).

## Remaining Work on Resume
1. Write the 4 missing modules: `friends.rs`, `friends_service.rs`, `inbox.rs`, `phone_share.rs`.
2. Fix the 14 compile errors present at pause across `secure_channel.rs` / `friend_invite.rs` (`aws_lc_rs::aead::open_in_place_separate_tag` takes `&[u8]` tag and 4 args), `relay_link.rs` / `share_code.rs` (`rand::Rng` trait import + unused `RngExt`), `file_transfer.rs` (`Option<Vec<PathBuf>>` return), and `screen_stream.rs` (`viewer.clone()`).
3. Restore `pub mod sharing;` + Cargo dependencies in `crates/holm-core/`.
4. Run `cargo test -p holm-core --offline`, `cargo clippy -p holm-core --all-targets --offline -- -D warnings`, and run the M2b Verification Wave (Reviewer + Challenger + Auditor), then proceed to M2c (`crates/holm-core/src/account/`).
