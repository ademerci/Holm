# Milestone M2 Handoff Report (`holm-gif` + `holm-core` Sharing & Accounts)

**Type:** Soft (Shutdown Checkpoint)  
**Status:** **IN_PROGRESS** (M2a **DONE / Gate PASS**; M2b **PAUSED with WIP backup**; M2c **PLANNED**)

---

## Sub-Milestone Summary

| Sub-Milestone | Scope | Status | Verification & Notes |
|---|---|---|---|
| **M2a** | `crates/holm-gif/` (`#![forbid(unsafe_code)]`, `ChatGif`, `GifInspector`, `GifDecoder`, `GifCache`, `GifPlaybackState`, `GifSearch`) + `SafeDnsResolver` in `crates/holm-core/src/security.rs` | **DONE (Iter 2 Gate PASS)** | `holm-gif`: **25** unit + **4** `golden_and_adversarial` (**29/29** passed); `holm-core`: **212/212** passed; `0` clippy warnings; `0` `unsafe`; `0` active `ring`; Reviewer `APPROVE`, Challenger `APPROVE`, Auditor `CLEAN`. |
| **M2b** | `crates/holm-core/src/sharing/` (`crypto`, `share_code`, `secure_channel`, `relay_link`, `nearby`, `file_transfer`, `screen_stream`, `friend_invite`, `friends`, `inbox`, `friends_service`, `chat`, `send_later`, `waves`, `phone_share`) | **PAUSED cleanly (WIP backed up)** | Worker `b0d346ca` wrote 12 partial modules (`chat.rs`, `crypto.rs`, `file_transfer.rs`, `friend_invite.rs`, `mod.rs`, `nearby.rs`, `relay_link.rs`, `screen_stream.rs`, `secure_channel.rs`, `send_later.rs`, `share_code.rs`, `waves.rs`) before shutdown. Backed up + Cargo/lib diff in `docs/rust-rewrite/wip/m2b-sharing/` so `holm-core` builds cleanly (`212/212`). |
| **M2c** | `crates/holm-core/src/account/` (`keys`, `vault`, `firebase`, `sync`, `service`) | **PLANNED** | Phase A designs (`docs/rust-rewrite/m2-account-gif-design.md`) and Explorer handoffs ready. |

---

## Resume Instructions

1. Restore `docs/rust-rewrite/wip/m2b-sharing/*.rs` into `crates/holm-core/src/sharing/` and re-apply `docs/rust-rewrite/wip/m2b-sharing/m2b-cargo-lib.diff` (`pub mod sharing;` + `httparse`, `socket2`, `tokio-rustls`, `unicode-segmentation`, `webpki-root-certs`, `zeroize`).
2. Implement the 4 remaining M2b modules: `friends.rs`, `friends_service.rs`, `inbox.rs`, `phone_share.rs`.
3. Fix the 14 compile errors captured at shutdown (`aws_lc_rs::aead::open_in_place_separate_tag` 4-arg `&[u8]` tag in `secure_channel.rs`/`friend_invite.rs`, `rand::Rng` trait import in `relay_link.rs`/`share_code.rs`, `Option<Vec<PathBuf>>` return in `file_transfer.rs`, `viewer.clone()` in `screen_stream.rs`).
4. Run `cargo test -p holm-core -p holm-gif --offline`, `cargo clippy -p holm-core -p holm-gif --all-targets --offline -- -D warnings`, and the M2b Parallel Verification Wave (Reviewer + Challenger + Forensic Auditor).
5. Implement **M2c** (`crates/holm-core/src/account/`) + M2c Verification Wave, then mark **M2 COMPLETE**.
