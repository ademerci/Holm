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
2. **`zeroize` with `derive` against `cargo deny` (conflict of `crates.md`).** Table O1 makes `holm-crypto` name
   `zeroize` with the feature `derive` (and the edge check refuses it without). `derive` brings `zeroize_derive`, which
   needs `syn` 2, while `serde_derive` 1.0.230 already brings `syn` 3. `deny.toml` (`multiple-versions = "deny"`) then
   fails on `syn`, and table D1 has no row for it. `holm-crypto` uses no derive macro. Decide: drop `derive` from the O1
   row of `zeroize` (then `syn` 2 leaves the tree), or add a D1 row for `syn` (pulled in by `zeroize_derive`). Until then
   the job *deny* of this branch fails on `bans`; the gates on both systems pass.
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
8. **Not done here:** the `cargo fuzz` targets of CRY-035 (the workspace excludes `fuzz/`, and nothing in CI runs
   `cargo fuzz` yet; each reader refuses without panicking, tested with the refusal vectors); the "script fails if a file
   outside `holm-crypto` names a library primitive" of CRY-034 is today covered only by O1 (no other crate may name
   `aws-lc-rs`); the *reference data* comparisons with 2.10.1.
