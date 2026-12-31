# Findings of package 0.4 (cryptography, `holm-crypto`)

Gaps and choices met while building `crypto.md` with the vectors of `formats-identity.md`, `formats-channel.md`,
`formats-notes.md` 7, `formats-files.md` 12, `formats-account.md` 2 and 3 and `formats-neighbours.md` 5.2; for the planner.

1. **Library run done (conflict 8).** Every computed vector listed below passes with `aws-lc-rs` 1.20.0
   (`prebuilt-nasm` on Windows, the system C compiler on Linux): identity K1 to K13, P1 to P13, R1 to R3, R7, N1, H1,
   S1 to S4, Y1 to Y6, invite V1, V2, V6 to V8, V10 to V12, V15, V16, I1 to I17; notes V1, V2, R1, R2, R4 and both
   replay ids; files C1, C2, G2, S1, S2, T1, F3; channel S1 to S13, C1 to C11 with C9a and C9b, F1 to F13, N1 to N14;
   account K1 to K9, S1, S2, R1 to R6; TOTP TO1 to TO6; FIPS 180-4 `abc`. The 138-byte key is read and written, a
   compressed point and a point off the curve are refused after our byte check. The RustCrypto fallback of
   `architecture.md` 8.4 is not needed.
2. **`zeroize` with `derive` (settled by the planner, `crates.md` now has no `derive`).** `holm-crypto` names
   `zeroize = "1.9.2"` without features; it used no derive macro (only `Zeroizing`), so no code changed. `syn` 2 and
   `zeroize_derive` left `Cargo.lock`; `cargo deny check` and `xtask edges` pass locally.
3. **Email lower-case table (E.1).** No copy of `UnicodeData.txt` 15.0.0 was at hand. The table was made from Rust's
   single-character lower case of every code point, without U+0130 and without the letters Unicode added after 15.0
   (U+1C89, U+A7CB, U+A7CC, U+A7CE, U+A7D2, U+A7D4, U+A7DA, U+A7DC, U+A7DD, U+A7E2, U+AB6C, U+AB6D and the blocks
   U+10D50, U+16EA0, U+1DF00). It has 1,432 pairs, 260 beyond U+FFFF, and the SHA-256 of `formats-account.md` 2.1; the
   test `lower_table_hash` checks both. The *reference data* job still has to confirm it on Linux.
4. **Cursor vectors (F19).** *Tests* names "Cursor vectors of 9.11", but `formats-neighbours.md` 9.11 holds only the fixed
   Linux key. Tested: that key equals PBKDF2-HMAC-SHA1(`peanuts`, `saltysalt`, 1, 16), and a `v10` round trip on both
   kinds, `v11` refused. A computed vector of a sealed value is missing.
5. **Release signature (F19).** The vectors made with OpenSSL under `holm-update/tests/data` do not exist yet (package
   2.8). `verify_release` is tested with RFC 8032 test 1.
6. **F2 and the inbox (A.1 steps 3 and 7).** `from_pkcs8(bytes, inbox)` refuses an inbox that fails the own rule of
   `formats-identity.md` 4.2 as well, so the disk thread must check the inbox first to tell `BadInbox` from `NotAKey`
   (the order of A.1 already does).
7. **Not in this package, owned by later ones:** the identity state table and steps A.2 to A.7 (core and friends area,
   `holm-data` for the files); D.1 (the Windows seal is `Secrets` of `holm-platform-windows`, vector *missing*); the JSON
   checks of notes and cards (C.3 steps 7 to 10, 7.3 steps 5 to 7) and the long friend code (`holm-wire`); `CleanText` and
   `same_name` (H, `holm-base`).
8. **Fuzz (CRY-035).** `fuzz/` (own workspace, nightly pinned in `fuzz/rust-toolchain.toml`) has targets for F3
   `KeyText::parse`, F6 `open_note`, F10 `open_local` (all three purposes), F9 `open_chats` and `open_gif`, F11
   `find_invite_code`, `find_beam_code`, F12 `open_card`, F16 `Channel::receive`, F17 `peer_length` and `finish`, F18
   `vault_open`, `section_open` and `normalize_email`. `fuzz.yml` runs each for 10 minutes, nightly and by hand, Linux, no
   output, "a fuzz target failed" on a finding. GitHub runs the schedule only from the default branch, so it has not run
   yet; the targets were type-checked on Windows, not fuzzed. Not here (owned by `holm-wire`/`holm-data`): the long friend
   code, card and note JSON, `chats.json` and `totp.json` JSON and the trailing-newline check, GIF decoding.
9. **Primitive names (CRY-034).** The test `tests/primitives.rs` fails if any `.rs` file under `crates/` or `xtask/`
   outside `holm-crypto` names `aws_lc_rs`. `rustls::crypto::aws_lc_rs` is let through, since `holm-net` may pick the
   rustls provider by that path; decide if that should go through `holm-crypto` instead.
10. **Still not done:** a computed sealed Cursor vector (4), the OpenSSL release vectors (5), the *reference data*
   comparisons with 2.10.1, and the logging run searched for every test key (CRY-034, needs the program).
