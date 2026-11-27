# Scope: Milestone M2 — `holm-core` Sharing, Crypto, Accounts & `holm-gif` Hardened GIF Engine

## Architecture
- **Phase A Status**: Complete (read-only exploration & design; zero repository files touched).
- **Phase B Readiness**: Ready to execute immediately upon M1 gate clearance from Project Orchestrator (`5880df4e-4d92-49a8-a8d6-e2199052dd66`).
- **Crypto & Dependency Unification (Zero Deprecated / Zero Absent-`-dev` Crates)**:
  - Unify all M2 cryptography on `aws-lc-rs = "1.19.0"` (already pinned in `crates/holm-core/Cargo.toml`):
    - `agreement::{PrivateKey, EphemeralPrivateKey, ParsedPublicKey, agree, agree_ephemeral}` returning raw 32-byte BE X-coordinate `Z_x` (`Zeroizing<Vec<u8>>`) for .NET `DeriveKeyFromHash` parity (`SHA256(prefix || Z_x || suffix)`, **NOT** HKDF).
    - `hkdf::{Salt::none(HKDF_SHA256), Prk::new_less_safe(HKDF_SHA256, ...)}` for `ShareCode` (null-salt extract+expand) and `FriendInvite` / `AccountKeys` (expand-only).
    - `pbkdf2::derive(PBKDF2_HMAC_SHA256, 600_000, ...)` for `FriendInvite` and `AccountKeys`.
    - `aead::{AES_256_GCM, LessSafeKey}` (`seal_in_place_separate_tag` / `open_in_place_separate_tag`) for `SecureChannel`, `FriendNotes`, `FriendInvite`, and `AccountVault`.
    - `hmac` + `digest` + `constant_time::verify_slices_are_equal` for `FriendIdentity` read tokens & constant-time comparisons.
  - Reuse M1 `crates/holm-core/src/security.rs` (`import_p256_public_key`, `is_p256_spki`, `safe_file_name`, `is_public_ip`, `is_allowed_connect_ip`, `is_safe_public_https_uri*`, `write_private_file`, `ensure_private_directory`, `get_private_temp_directory`) and `settings.rs` (`AppSettings`, `Friend`, `OwnInvite`, `PendingFriendRequest`, `QueuedSend`, `AccountOffered`, `AccountHidden`, `RecentGifs`, `GifSearchKey`).
  - Add `SafeDnsResolver` (`reqwest::dns::Resolve`) to `security.rs` (checking every resolved `IpAddr` via `is_allowed_connect_ip` with `redirect::Policy::none()`) for `FriendInbox`, `FirebaseClient`, `GifCache`, and `GifSearch`.
  - Add cached pure-Rust crates in Phase B: `unicode-segmentation = "1.13.3"`, `zeroize = "1.9.2"`, `socket2`, `tokio-rustls` / `httparse` / `webpki-root-certs` (or `tokio-tungstenite` if network permits) for `holm-core`; `weezl = "0.1.12"` for `holm-gif`.
- **Target Crates & Modules**:
  1. `crates/holm-gif/` (`#![forbid(unsafe_code)]`, `weezl 0.1.12` + in-house GIF87a/GIF89a parser/compositor): `url.rs` (`ChatGif`), `inspector.rs` (`GifInspector`), `decoder.rs` (`GifDecoder`, `GifAnimation`, `Bgra8Premul`/`Rgba8Premul`), `cache.rs` (`GifCache`), `player.rs` (`GifPlaybackState`), `search.rs` (`GifSearch`).
  2. `crates/holm-core/src/sharing/`: `crypto.rs`, `share_code.rs`, `secure_channel.rs`, `relay_link.rs`, `nearby.rs`, `file_transfer.rs`, `screen_stream.rs`, `friend_invite.rs`, `friends.rs`, `inbox.rs`, `friends_service.rs`, `chat.rs`, `phone_share.rs`.
  3. `crates/holm-core/src/account/`: `mod.rs`, `keys.rs`, `vault.rs`, `firebase.rs`, `sync.rs`, `service.rs`.

## Feature Inventory
Every M2 feature from `PROJECT.md` (Items 10–15) assigned to a Phase B sub-milestone:

| # | Feature | Description | Sub-Milestone | Source |
|---|---------|-------------|---------------|--------|
| 10 | `ShareCode`, `RelayLink`, `SecureChannel` | `WN-` Base32 + HKDF, `transit.magic-wormhole.io:4001`, 4B BE + AES-256-GCM directional nonce | M2b | `PROJECT.md` #10, Explorer 1 |
| 11 | `NearbyService`, `FileTransfer`, `ScreenStream` | UDP `47811` + IP pinning, P-256 ECDH `SHA256(prefix\|\|Z_x\|\|transcript)`, 6-digit SAS, 100 GiB chunked transfer, paced JPEG streaming | M2b | `PROJECT.md` #11, Explorer 1 |
| 12 | `Friends`, `FriendInvite`, `Chat`, `SendLater`, `Waves` | `WNF1.`, `wnf1 `, `ntfy.sh` + `relay.holmnotch.ch` WS, replay guard, `HOLM-` 600k PBKDF2 `hinv1 `, `chats.json` (300/conv), queued sends, waves | M2b | `PROJECT.md` #12, Explorer 1 |
| 13 | `PhoneShare` LAN Server | In-house HTTP/1.1 server on LAN IPv4, 16B token, `Range` 206, inline preview, session+IP quota | M2b | `PROJECT.md` #13, Explorer 1 |
| 14 | `AccountVault`, `AccountSync`, `FirebaseClient` | `account.json`, `"holm-account-v1:"` 600k PBKDF2 + HKDF, `"v1."` AES-GCM vault, Firestore optimistic sync (67 settings) | M2c | `PROJECT.md` #14, Explorer 2 |
| 15 | `holm-gif` Hardened GIF Crate | Safe `#![forbid(unsafe_code)]` `GifInspector`, capped `GifDecoder` (120 frames, 16 MiB), bounded `GifCache` (150 disk / 24 anim / 96 MiB), 25 fps `GifPlaybackState`, `GifSearch` + dedicated tests | M2a | `PROJECT.md` #15, Explorer 2 |

## Milestones (Phase B Execution Plan)
| # | Name | Scope | Dependencies | Status |
|---|------|-------|-------------|--------|
| M2a | `holm-gif` Hardened GIF Crate | Item 15 (`crates/holm-gif/` + dedicated unit & adversarial tests) | M1 clearance | PLANNED (Phase A ready) |
| M2b | `holm-core` Sharing & `PhoneShare` | Items 10–13 (`crates/holm-core/src/sharing/` + unit/mock-server/interop tests) | M1 clearance | PLANNED (Phase A ready) |
| M2c | `holm-core` Accounts & Firebase Sync | Item 14 (`crates/holm-core/src/account/` + unit/mock-Firebase/interop tests) | M1 clearance | PLANNED (Phase A ready) |

*(Note: M2a `crates/holm-gif` and M2b+M2c `crates/holm-core/src/{sharing,account}` have disjoint file ownership except `crates/holm-core/Cargo.toml`, `crates/holm-core/src/lib.rs`, `crates/holm-core/src/security.rs`, and `Cargo.lock`. In Phase B, we will sequence `Cargo.toml`/`lib.rs`/`security.rs` or assign strict non-overlapping write ownership per Worker.)*

## Interface Contracts

### `holm-core` ↔ `holm-platform` / `holm-app`
- `IdentitySeal` / `SecretProtector` trait (`protect(&[u8], &[u8]) -> Result<Vec<u8>>`, `unprotect(&[u8], &[u8]) -> Result<Vec<u8>>`, `account_name()`, `device_name()`) decoupled from `holm-platform` to avoid circular crate deps:
  - `FriendsService` entropy: `b"WinNotch friends key"` (20 bytes).
  - `AccountService` entropy: `b"Holm account"` (12 bytes).
- `SharingSystem` trait (`available_free_bytes(&Path) -> Option<u64>`, `lan_candidates() -> Vec<LanCandidate>`, `ipv4_broadcast_targets(u16) -> Vec<SocketAddrV4>`).
- `AchievementsPayload` / `AchievementStore` boundary in `account::sync` (keeps `account` decoupled if `tools::achievements` lands separately).

### Critical Interop & Concurrency Rules (Verified in Phase A)
1. **Non-HKDF `DeriveKeyFromHash`**:
   - `NearbyService`: `SHA256(b"WinNotch LAN v1" || Z_x_32B_BE || transcript_32B)` and SAS `BE_u32(SHA256(transcript || b"Holm LAN SAS v1")[0..4]) % 1_000_000`.
   - `FriendNotes`: `SHA256(b"WinNotch friends v1" || Z_x_32B_BE)`.
2. **`SecureChannel` split halves**: Split stream into independent send/recv mutex halves; `FileTransfer::receive_async` MUST NOT cancel/drop a pending `recv` future during `decide()` (hold a `JoinHandle` passed into `next_async`).
3. **`AccountSync` 67-setting parity**: Include all **67** `SettingsSync.Names` properties (`AccountSync.cs:136-155`), using `"Messages"` and `"Beam"` (not `"TeamsMessages"`/`"AirDrop"`), canonicalize integer-valued `BounceLevel` (`1.0` -> `1`), and protect `"Ai": "custom"`.
4. **`AccountVault` packing**: `"v1." + base64url(nonce[12] || tag[16] || ciphertext)` via `LessSafeKey::seal_in_place_separate_tag` / `open_in_place_separate_tag`.
5. **`holm-gif` safety**: `#![forbid(unsafe_code)]`, `weezl 0.1.12`, inspector bounds (`2048px`, `1000` frames, `120M` work, `0x3B` trim), decoder caps (`120` frames, `16 MiB`, `shrink()`, `delay_ms(<=10) -> 100`), cache bounds (`10 MiB` download, 3 SSRF-validated redirects, `150` disk / `24` anim / `96 MiB` RAM, `release_decoded()`), player `>= 40 ms` (`25 fps` cap).

## Phase A Explorer Reports
- `/home/m3m0ka/.gemini/antigravity-cli/scratch/teamwork/b0ff92a6-1f6a-422b-b8a6-e2199052dd66/.agents/teamwork/teamwork_explorer_m2_sharing/handoff.md`
- `/home/m3m0ka/.gemini/antigravity-cli/scratch/teamwork/b0ff92a6-1f6a-422b-b8a6-e2199052dd66/.agents/teamwork/teamwork_explorer_m2_account_gif/handoff.md`
