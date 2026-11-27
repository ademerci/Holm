# Handoff Report — Milestone M2 Phase A: Account/Firebase Sync (M2c) & Hardened GIF Engine `holm-gif` (M2a)

**Executive Summary**: Both M2c (`crates/holm-core/src/account/`) and M2a (`crates/holm-gif/`) can be implemented in pure Rust with zero deprecated crates and zero new Linux `-dev` system dependencies by leveraging `aws-lc-rs 1.19.0` (already in `crates/holm-core/Cargo.toml`) for PBKDF2-HMAC-SHA256, HKDF-Expand, and AES-256-GCM with separate-tag opening, `reqwest 0.13.5` (`rustls` + custom `reqwest::dns::Resolve` SSRF guard), and `weezl 0.1.12` (already cached in `~/.cargo/registry/cache`, pure safe Rust `#![forbid(unsafe_code)]`) inside an in-house GIF87a/GIF89a parser/compositor. Note two critical interop details discovered during inspection: (1) `SettingsSync.Names` contains **67** settings (not 66) using C# property names (`"Messages"` and `"Beam"`, NOT `"TeamsMessages"` / `"AirDrop"`), and (2) `AccountVault` packs `nonce[12] || tag[16] || ciphertext`, which maps directly to `aws_lc_rs::aead::LessSafeKey::open_in_place_separate_tag`.

---

## 1. Observation

### 1.1 Workspace & Cargo Cache State
- `Cargo.toml` (lines 1–17) defines an edition `2024`, resolver `"3"` workspace with 8 members: `crates/holm-core`, `crates/holm-gif`, `crates/holm-platform`, `crates/holm-platform-linux`, `crates/holm-platform-windows`, `crates/holm-ui`, `crates/holm-app`, `crates/holm-tests`.
- `crates/holm-core/Cargo.toml` (lines 7–24) already pins:
  - `aws-lc-rs = { version = "1.19.0", default-features = false, features = ["aws-lc-sys", "alloc"] }`
  - `base64 = "0.23.1"`
  - `reqwest = { version = "0.13.5", default-features = false, features = ["rustls", "json", "http2", "charset"] }`
  - `serde = { version = "1.0.229", features = ["derive"] }`, `serde_json = "1.0.154"`
  - `sha2 = "0.11.2"`, `hmac = "0.13.0"`, `rand = "0.10.4"`, `thiserror = "2.0.21"`, `tokio = "1.54.1"`, `unicode-normalization = "0.1.26"`, `url = "2.5.9"`, `jiff = "0.2.41"`
- `crates/holm-gif/Cargo.toml` (lines 1–7) is currently a stub with `[dependencies]` empty.
- `~/.cargo/registry/cache/index.crates.io-1949cf8c6b5b557f/` contains:
  - `weezl-0.1.12.crate` (and older `weezl-0.1.8.crate`): verified zero `unsafe` in library code (`weezl-0.1.12/src/lib.rs` only declares `#![forbid(unsafe_code)]`).
  - `gif-0.12.0.crate` (contains `unsafe` blocks in `src/reader/decoder.rs:285` and `src/reader/mod.rs:173`; outdated relative to `image-0.25.10.crate`, whose `Cargo.toml` specifies `gif = "0.14.0"` which is *not* in the local cache).
  - `reqwest-0.13.5.crate` exposes `reqwest::dns::{Resolve, Name, Addrs, Resolving}` (`src/dns/resolve.rs`).
- `aws-lc-rs-1.19.0` exposes:
  - `aws_lc_rs::pbkdf2::{derive, PBKDF2_HMAC_SHA256}` (`src/pbkdf2.rs:129,181`).
  - `aws_lc_rs::hkdf::{Prk, HKDF_SHA256}` with `Prk::new_less_safe(HKDF_SHA256, &master)` and `Prk::expand(&[info], len)` (`src/hkdf.rs:72,346,389`).
  - `aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey}` with `seal_in_place_separate_tag` (`src/aead.rs:890`) and `open_in_place_separate_tag` (`src/aead.rs:755`).
- `crates/holm-core/src/security.rs` already implements `SecurityGuards` (`is_public_ip`, `is_allowed_connect_ip`, `is_safe_public_https_uri`, `ensure_private_directory`, `set_private_permissions`, `write_private_file`), but does not yet implement an async `reqwest::dns::Resolve` wrapper.
- `crates/holm-core/src/settings.rs` already implements all 107 serialized fields of `AppSettings` (`AppSettingsWireOut`, `settings.rs:813-1202`), including `account_offered: bool`, `account_hidden: bool`, `recent_gifs: Vec<String>`, `gif_search_key: Option<String>`, `AppSettings::is_read_only()`, `AppSettings::on_saved(...)`.
- `crates/holm-core/src/lib.rs` (lines 1–15) does not yet declare `pub mod account`, `pub mod sharing`, or `AchievementBook` (`crates/holm-core/src/tools/` currently has `calculator`, `color_pick`, `countdown`, `notepad`, `shelf`, `sleep_timer`).

### 1.2 Account & Firebase Specifications (`Holm.Core/Account/*`, `firebase/firestore.rules`, `Holm.Tests/Account*.cs`)
- `Holm.Core/Account/AccountVault.cs`:
  - `AccountKeys` (lines 22–55):
    - `NormalizeEmail(email)`: `email.Trim().Normalize(NormalizationForm.FormC).ToLowerInvariant()`.
    - `Derive(email, password)`: PBKDF2-HMAC-SHA256 (`Rounds = 600_000`, `len = 32`), password bytes = `UTF8(password.Normalize(FormC))`, salt bytes = `UTF8("holm-account-v1:" + NormalizeEmail(email))`.
    - `HKDF.Expand(SHA256, master, 32, "holm sign-in"u8)` -> `Base64Url(signIn)` -> `SignInSecret` (43 chars).
    - `HKDF.Expand(SHA256, master, 32, "holm vault"u8)` -> `VaultKey` (32 bytes). Zeroizes `master` in `finally`.
  - `AccountVault` (lines 58–100):
    - `Prefix = "v1."`, `NonceSize = 12`, `TagSize = 16`.
    - `Seal(key, plain, context)`: `nonce[12] || tag[16] || ciphertext`, AAD = `UTF8(context)`, output `"v1." + Base64Url(sealedBytes)`.
    - `Open(key, sealedText, context)`: verifies `"v1."` prefix, decodes Base64Url (`FriendIdentity.FromBase64Url`, unpadded URL-safe base64), checks `len >= 28`, decrypts with AES-256-GCM and AAD = `UTF8(context)`.
    - Context strings: `"vault:" + uid` (`WrapDataKey`/`UnwrapDataKey`), `"data:" + uid + "/" + section` (`SealSection`/`OpenSection`).
- `Holm.Core/Account/Firebase.cs` & `firebase/firestore.rules`:
  - `FirebaseProject` (lines 18–25): `ApiKey = "AIzaSyBlVxpL7NiLGM-vDQ_VJqnHj8tWrP8qtmM"`, `ProjectId = "holm-accounts"`.
  - HTTP client: `ConnectTimeout = 15s`, `Timeout = 30s`, `User-Agent: Holm-Account/1`.
  - Auth REST endpoints:
    - `POST https://identitytoolkit.googleapis.com/v1/accounts:signUp?key={apiKey}` (`{"email":..., "password":..., "returnSecureToken":true}`)
    - `POST https://identitytoolkit.googleapis.com/v1/accounts:signInWithPassword?key={apiKey}` (same body)
    - Response fields: `localId`, `email`, `idToken`, `refreshToken`, `expiresIn` (string seconds, fallback 3600).
    - `POST https://securetoken.googleapis.com/v1/token?key={apiKey}` (`application/x-www-form-urlencoded`: `grant_type=refresh_token`, `refresh_token=...`) -> response fields: `user_id`, `id_token`, `refresh_token`, `expires_in`.
    - `POST https://identitytoolkit.googleapis.com/v1/accounts:delete?key={apiKey}` (`{"idToken":...}`).
  - Firestore REST endpoints (`https://firestore.googleapis.com/v1/projects/{projectId}/databases/(default)/documents`):
    - `GET /{path}` (`users/{uid}` or `users/{uid}/sync/{section}`) with `Bearer {idToken}`; parses `fields.<name>.stringValue` and `updateTime`. `NOT_FOUND` (HTTP 404) -> `null`.
    - `PATCH /{path}?{precondition}` with `{"fields": {"<name>": {"stringValue": "<value>"}}}`; precondition = `currentDocument.exists=false` when `updateTime == null`, else `currentDocument.updateTime={Uri.EscapeDataString(updateTime)}`. Returns `false` on `FAILED_PRECONDITION`, `ALREADY_EXISTS`, or `NOT_FOUND`.
    - `DELETE /{path}` (ignores `NOT_FOUND`).
  - `firebase/firestore.rules` (lines 1–38): `users/{uid}` accepts only `{"vault": "<string>"}` matching `^v1\.[A-Za-z0-9_-]+$` and `size() <= 200`; `users/{uid}/sync/{section}` allows only `section in ['identity', 'friends', 'profile', 'settings', 'achievements']` and only `{"data": "<string>"}` matching `^v1\.[A-Za-z0-9_-]+$` and `size() <= 900000`.
  - Error parsing (`Firebase.cs:179-206`): extracts `error.message` (if `^[A-Z_]+$` before `" : "`), else `error.status`, else `"NOT_FOUND"` on 404, else numeric status code. `IsWrongLogin` matches `"INVALID_LOGIN_CREDENTIALS" | "EMAIL_NOT_FOUND" | "INVALID_PASSWORD"`.
- `Holm.Core/Account/AccountSync.cs`:
  - `SyncSections.All` = `["identity", "friends", "profile", "settings", "achievements"]` (lines 24–28).
  - `AccountJson.Options` (lines 114–117): default PascalCase property names, `UnsafeRelaxedJsonEscaping` (emits literal UTF-8 and `+`, `<`, `>`, `&`, `'` without `\uXXXX` escaping).
  - `SettingsSync.Names` (`AccountSync.cs:136-155`): **67** properties (enumerated verbatim in Section 2). Keys in `SettingsPayload.Values`, `SettingsPayload.Stamps`, `SyncState.SettingsValues`, `SyncState.SettingsStamps` use exact C# property names (`"Messages"`, `"Beam"`, NOT `"TeamsMessages"`, `"AirDrop"`).
  - `SettingsSync.NoteLocalChanges` (lines 176–187) & `Merge` (lines 193–225): initial missing key gets stamp `0` (`TryAdd(name, 0)`), changed raw JSON gets `now` (Unix ms); remote wins when `theirStamp > localStamp || (theirStamp == localStamp && (localStamp == 0 || OrdinalCompare(theirs.RawText, local.RawText) > 0))`. `Ai` with `"custom"` locally or remotely is never overwritten (`Applies`, lines 172–173). Invalid/unreadable value type catches `JsonException` and keeps local.
  - `ProfileSync` (lines 228–261): `Hash = HexUpper(SHA256($"{Name}\n{Status}\n{Color}\n{Picture}"))`. First sync (`ProfileHash == null`) sets `ProfileStamp = 0`; local change sets `now`. Remote wins on `theirHash != hash && (theirStamp > localStamp || (theirStamp == localStamp && (localStamp == 0 || OrdinalCompare(theirHash, hash) > 0)))`; applies `FriendProfile.CleanText` (`MaxName = 40`, `MaxStatus = 60`) and `FriendProfile.CleanColor`.
  - `AchievementsSync` (lines 263–282): max of `Counters`, min of `Unlocked` timestamps, ordinal max of `StreakDay`.
  - `FriendsSync` (lines 284–337): tracks `FriendsKnown`, `FriendsAdded`, `FriendsRemoved` (Unix ms). Friend counts iff `added > removed`. Keeps local order, appends newly added remote friends, merges profile fields via `Friend.KeepProfileOf`, prunes `Removed` entries where `Counts(k)` or `removed <= now - 365L * 24 * 60 * 60 * 1000` (exact C# ms arithmetic at line 330).
  - `IdentitySync` (lines 340–367): `IdentityPayload.Fingerprint()` = `Topic + "|" + Base64Url(SPKI)`. `Decide` returns `Nothing | Upload | Adopt | Ask`.
- `Holm.Core/Account/AccountService.cs` & `Holm.App/NotchWindow.Account.cs` & `Holm.App/AccountPage.cs`:
  - `Entropy = b"Holm account"` (`AccountService.cs:21`), passed to `IIdentityPlatform.Protect/Unprotect`, base64-encoded (`Convert.ToBase64String`, standard base64 with `=`) in `account.json` (`RefreshToken`, `DataKey`).
  - `Debounce = 8s`, `PullEvery = 1h`, initial pull in `Start()` = `5s` (`AccountService.cs:23,26,90`).
  - `account.json` (`AccountFile`, lines 415–425): `Email`, `Uid`, `RefreshToken`, `DataKey`, `LastSync`, `State` (PascalCase).
  - `SyncAsync` uses `SemaphoreSlim(1,1)` and retries `SyncOnceAsync` up to 4 times on write race (`PutAsync == false`). Auth-fatal codes (`TOKEN_EXPIRED`, `INVALID_REFRESH_TOKEN`, `USER_NOT_FOUND`, `USER_DISABLED`) sign out and clear `account.json`.
  - `LocalFingerprint` (lines 111–121) prevents unnecessary syncs when non-synced settings (e.g. `FriendsSince`) save.
  - `AccountService.SyncOnceAsync` uses `DateTimeOffset.UtcNow.ToUnixTimeMilliseconds()` (`AccountService.cs:291`) for `Merge` `now`, and `ToUnixTimeSeconds()` for `LastSync` (`AccountService.cs:84,262`).
  - `AppSettings` local flags: `AccountOffered` (`NotchWindow.Account.cs:37-45`, 4s one-shot on first start) and `AccountHidden` (`AccountPage.cs:74-84`).

### 1.3 Hardened GIF Engine (`Holm.App/Gifs.cs`, `Holm.Core/Sharing/Chat.cs`, Callers)
- `Holm.Core/Sharing/Chat.cs` (`ChatGif`, lines 120–169):
  - `MaxUrl = 600`; `TrustedHosts` = `media.giphy.com`, `media{0..4}.giphy.com`, `i.giphy.com`, `media.tenor.com`, `c.tenor.com`, `media{1,2}.tenor.com` (case-insensitive, trailing `.` trimmed).
  - `ChatGif.Clean`: trimmed, `1..=600` chars, no control/whitespace, absolute `https://` URI, `Dns` host (no IP literals), default port (`443` / omitted), empty `UserInfo`, `IsTrustedHost`.
  - `ChatGif.FromTyped`: rewrites `https://[www.]giphy.com/gifs/...-<id>` (`id.len in 5..=39`, alphanumeric) to `https://media.giphy.com/media/{id}/giphy.gif`, else falls back to `Clean`.
- `Holm.App/Gifs.cs`:
  - `GifInspector` (lines 49–123): `MaxSide = 2048`, `MaxFrames = 1000`, `MaxWork = 120_000_000`. Walks header + LSD + GCT + blocks (`0x3B`, `0x21` + sub-blocks, `0x2C` + LCT + `codeSize in 1..=11` + sub-blocks). Breaks on `frames * max(1,w) * max(1,h) >= MaxWork`. Trims truncated/over-limit streams to `goodEnd` + `0x3B`. Rejects `frames == 0` or invalid dimensions.
  - `GifDecoder` (lines 129–257): `MaxFrames = 120`, `MaxBytes = 16 MiB`. `IsGif` checks `GIF87a` / `GIF89a`. `DelayMs(ms)` clamps `ms <= 10` to `100 ms`. Scales output so `max(outW, outH) <= clamp(maxSide, 1, 1024)`. Computes `budget = max(1, MaxBytes / (outW * outH * 4))` and `step = ceil(count / min(maxFrames, budget))`. Respects disposal (`RequiredFrame`), accumulates skipped frame delays into `pending`, downscales with premultiplied box averaging `Shrink` (`(sum[c] + n/2) / n`), outputs premultiplied `Bgra8888`.
  - `GifCache` (lines 263–442): `MaxDownload = 10 MiB`, `KeepFiles = 150`, `KeepDecoded = 24`, `KeepBytes = 96 MiB`, `MaxRedirects = 3`, `Decoding = SemaphoreSlim(2)`, `Timeout = 25s`, `User-Agent: Holm-Chat/1`, `CreateSafeHttpHandler(allowRedirects: false)`. Disk folder: `<Diag.Folder>/gifs/<sha256_hex[..32]>.gif`. Validates every redirect hop + final URI via `ChatGif.Clean` and `https`. Releases completed decoded entries on `ReleaseDecoded()`.
  - `GifPlayer` (lines 445–583): `MinFrameDelay = 40ms` (25 fps cap). Stops ticking when detached, invisible, hover-gated (`hoverOnly`) without pointer, or window inactive.
  - `GifSearch` (lines 591–646): `BuiltInKey` from `AssemblyMetadata("GiphyKey")` (MSBuild reads `-p:GiphyKey`, `GIPHY_API_KEY`, or `../giphy.key`), `Key(settings)` prefers `settings.GifSearchKey`. `Timeout = 12s`, `CreateSafeHttpHandler(allowRedirects: false)`. Calls `trending` or `search` (`limit=24&rating=pg-13`). Throws on `401/403` ("GIPHY didn't accept the key"). Filters `fixed_height` / `downsized` and `fixed_height_small` through `ChatGif.Clean`.
- Callers (`ChatPage.cs`, `ChatExtras.cs`, `NotchWindow.Hub.cs`, `NotchWindow.Settings.cs`):
  - `ChatPage.cs:359`: `GifPlayer.View(gif, 24, 16, 4, animate: false, maxSide: 48)` (conversation list static thumbnail).
  - `ChatPage.cs:596`: `GifPlayer.View(gif, 220, 160, 0, animate, maxSide: 320, fitHeight: true)` (chat bubble).
  - `ChatExtras.cs:223`: `GifPlayer.View(preview, width, height, 8, animate, maxSide: 160, hoverOnly: true, maxFrames: 48)` (GIF picker tile).
  - `NotchWindow.Hub.cs:288`: `GifCache.LoadAsync(clean, 96)` + `GifPlayer.PlayBrush` (notch popup thumbnail).
  - `NotchWindow.Hub.cs:347-353`: `RecentGifs` capped at 24 URLs, MRU order.
  - `NotchWindow.Settings.cs:151`: `GifCache.ReleaseDecoded()` called on `SettingsWindow.Closed`.

---

## 2. Logic Chain & Implementation Design

### 2.1 Shared Prerequisites & Dependency Hygiene
1. **No new uncached/deprecated crates needed for M2c**: `crates/holm-core/Cargo.toml` already includes `aws-lc-rs 1.19.0`, `base64 0.23.1`, `unicode-normalization 0.1.26`, `reqwest 0.13.5`, `serde`/`serde_json`, `sha2`, `tokio`, `url`.
2. **Pure-Rust SSRF DNS Resolver (`crates/holm-core/src/security.rs`)**:
   - Add `SafeDnsResolver { allow_loopback_when_testing: bool }` implementing `reqwest::dns::Resolve`.
   - In `resolve(&self, name: Name) -> Resolving`, perform `tokio::net::lookup_host((name.as_str(), 0))` (or handle literal IP), check **every** returned `IpAddr` with `SecurityGuards::is_allowed_connect_ip(ip, self.allow_loopback_when_testing && SecurityGuards::allow_loopback_for_tests())`. If any IP fails or list is empty, return `Err(...)`.
   - Build hardened `reqwest::Client` instances with `.dns_resolver(Arc::new(SafeDnsResolver::new(...))).redirect(reqwest::redirect::Policy::none())`.
3. **M2c ↔ M1/M2b Boundary Types**:
   - `crates/holm-core/src/account/` depends on:
     - `AppSettings` (`crates/holm-core/src/settings.rs` — already present).
     - `IdentityPlatform` trait (from `holm-platform` or an injected closure/trait `KeyProtector` in `holm-core` so `holm-core` keeps zero circular dependency on `holm-platform`: define `pub trait SecretProtector: Send + Sync { fn protect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String>; fn unprotect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String>; }` in `holm-core`, implemented for `dyn IdentityPlatform` in `holm-app` / `holm-tests`).
     - `Friend`, `FriendProfile` (from M2b `sharing::friends`), `AchievementBook` (check if M1/M2 needs `achievements.rs` in `crates/holm-core/src/tools/achievements.rs` — currently absent in `crates/holm-core/src/tools/`! We define the exact `AchievementsPayload` DTO and `AchievementStore` trait/struct interface so M2c compiles cleanly regardless of order).

### 2.2 Detailed Rust Design — Account & Firebase (`crates/holm-core/src/account/`)

Module layout:
```text
crates/holm-core/src/account/
├── mod.rs            # Re-exports, SyncSections, AccountError
├── keys.rs           # AccountKeys (NFC normalization, PBKDF2-HMAC-SHA256 600k, HKDF-Expand)
├── vault.rs          # AccountVault ("v1." AES-256-GCM wrap/unwrap/seal/open)
├── firebase.rs       # FirebaseProject, FirebaseSession, FirebaseDocument, FirebaseClient
├── sync.rs           # Payloads, SyncState, SettingsSync (67 props), ProfileSync, AchievementsSync, FriendsSync, IdentitySync
└── service.rs        # AccountService, AccountFile (account.json), timers, debounce, merge loop
```

#### A. `account/keys.rs` (`AccountKeys`)
```rust
use aws_lc_rs::{hkdf::{HKDF_SHA256, KeyType, Prk}, pbkdf2::{PBKDF2_HMAC_SHA256, derive}};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use std::num::NonZeroU32;
use unicode_normalization::UnicodeNormalization;

const ROUNDS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();
const SALT_PREFIX: &str = "holm-account-v1:";

struct Len32;
impl KeyType for Len32 { fn len(&self) -> usize { 32 } }

pub struct AccountKeys {
    sign_in_secret: String,
    vault_key: [u8; 32],
}
// Implement Drop for AccountKeys to zeroize `vault_key` via volatile write.
```
- `normalize_email(email: &str) -> String`: `email.trim().nfc().collect::<String>().to_lowercase()` (note: Rust `str::to_lowercase()` implements full Unicode case mapping matching .NET `ToLowerInvariant()` for all standard/Latin/umlaut inputs; `nfc()` runs first exactly as `.Trim().Normalize(FormC).ToLowerInvariant()`).
- `derive(email: &str, password: &str) -> Self`:
  - `pw_nfc: String = password.nfc().collect();`
  - `salt = format!("{SALT_PREFIX}{}", Self::normalize_email(email));`
  - `let mut master = [0u8; 32];`
  - `derive(PBKDF2_HMAC_SHA256, ROUNDS, salt.as_bytes(), pw_nfc.as_bytes(), &mut master);`
  - `let prk = Prk::new_less_safe(HKDF_SHA256, &master);`
  - `let mut sign_in = [0u8; 32]; prk.expand(&[b"holm sign-in"], Len32)?.fill(&mut sign_in)?;`
  - `let mut vault_key = [0u8; 32]; prk.expand(&[b"holm vault"], Len32)?.fill(&mut vault_key)?;`
  - Zeroize `master` and `pw_nfc` bytes before returning.
  - `sign_in_secret = URL_SAFE_NO_PAD.encode(sign_in);` (43 chars).

#### B. `account/vault.rs` (`AccountVault`)
- `PREFIX = "v1."`, `NONCE_SIZE = 12`, `TAG_SIZE = 16`.
- `new_data_key() -> [u8; 32]` using `rand::rng().fill_bytes(&mut key)`.
- `seal(key: &[u8; 32], plain: &[u8], context: &str) -> Result<String, VaultError>`:
  - Allocate `out = vec![0u8; 12 + 16 + plain.len()]`.
  - Fill `out[..12]` with random nonce (`rand::rng().fill_bytes(&mut out[..12])`).
  - Copy `plain` into `out[28..]`.
  - Construct `LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key)?)`.
  - `let tag = key.seal_in_place_separate_tag(Nonce::try_assume_unique_for_key(&out[..12])?, Aad::from(context.as_bytes()), &mut out[28..])?;`
  - `out[12..28].copy_from_slice(tag.as_ref());`
  - Return `Ok(format!("v1.{}", URL_SAFE_NO_PAD.encode(&out)))`.
- `open(key: &[u8; 32], sealed_text: &str, context: &str) -> Result<Vec<u8>, VaultError>`:
  - Verify `let rest = sealed_text.strip_prefix("v1.").ok_or(VaultError::Format)?;`
  - Decode `let mut bytes = URL_SAFE_NO_PAD.decode(rest)?;` (Note: `URL_SAFE_NO_PAD` rejects unpadded trailing padding chars; wait — C# `FriendIdentity.FromBase64Url` pads to multiple of 4, so if an external test passes `=`, either reject or check: C# `Base64Url` strips `=`, so `URL_SAFE_NO_PAD` matches; using `base64::engine::GeneralPurpose::new(&URL_SAFE, PAD_INDIFFERENT)` or stripping trailing `=` ensures parity with `FromBase64Url`).
  - Verify `bytes.len() >= 28`.
  - Split `(nonce_bytes, rest) = bytes.split_at_mut(12);` and `(tag_bytes, ct) = rest.split_at_mut(16);`.
  - `less_safe_key.open_in_place_separate_tag(Nonce::try_assume_unique_for_key(nonce_bytes)?, Aad::from(context.as_bytes()), tag_bytes, ct)?;`
  - Return `Ok(ct.to_vec())`.
- Public helpers: `wrap_data_key(keys, uid, data_key)` (`context = format!("vault:{uid}")`), `unwrap_data_key(keys, uid, wrapped)`, `seal_section(data_key, uid, section, plain)` (`context = format!("data:{uid}/{section}")`), `open_section(data_key, uid, section, sealed)`.

#### C. `account/firebase.rs` (`FirebaseClient`)
- Constants: `API_KEY`, `PROJECT_ID`, `FirebaseProject::is_configured()`.
- Structs:
  - `FirebaseSession { pub uid: String, pub email: String, pub id_token: String, pub refresh_token: String, pub expires_at: jiff::Timestamp }` (or `std::time::SystemTime` / `i64` Unix secs).
  - `FirebaseDocument { pub fields: BTreeMap<String, String>, pub update_time: String }`.
  - `AccountError { pub message: String, pub code: Option<String> }` with `pub fn is_wrong_login(&self) -> bool` (`matches!(self.code.as_deref(), Some("INVALID_LOGIN_CREDENTIALS" | "EMAIL_NOT_FOUND" | "INVALID_PASSWORD"))`).
- Trait or mockable transport (`FirebaseClient` accepts optional custom `reqwest::Client` or base URLs for unit testing with local `axum`/`tokio` fake servers, matching C# `FirebaseClient(apiKey, projectId, HttpClient? http)`).
- HTTP client config: `connect_timeout(15s)`, `timeout(30s)`, `user_agent("Holm-Account/1")`, `https_only(true)` (in prod; base URL override for tests).
- Exact REST payloads:
  - `sign_up` / `sign_in`: `POST .../v1/accounts:{method}?key={api_key}` JSON `{"email": email, "password": secret, "returnSecureToken": true}`.
  - `refresh`: `POST https://securetoken.googleapis.com/v1/token?key={api_key}` form `[("grant_type", "refresh_token"), ("refresh_token", refresh_token)]`.
  - `delete_account`: `POST .../v1/accounts:delete?key={api_key}` JSON `{"idToken": id_token}`.
  - `get_doc(path, id_token) -> Result<Option<FirebaseDocument>, AccountError>`: `GET {docs_url}/{path}` Bearer `id_token`. `NOT_FOUND` -> `Ok(None)`. Extracts `json["fields"][k]["stringValue"]` and `json["updateTime"]`.
  - `put_doc(path, fields, update_time, id_token) -> Result<bool, AccountError>`: `PATCH {docs_url}/{path}?{precondition}` JSON `{"fields": { k: {"stringValue": v} }}`. Precondition: `currentDocument.exists=false` if `update_time.is_none()` else `format!("currentDocument.updateTime={}", url_encode(t))`. Returns `Ok(false)` on `FAILED_PRECONDITION | ALREADY_EXISTS | NOT_FOUND`.
  - `delete_doc(path, id_token)`: `DELETE {docs_url}/{path}` ignoring `NOT_FOUND`.
  - Error parser matches `Firebase.cs:179-206` verbatim.

#### D. `account/sync.rs` (5 Sections + 67 Settings + Merge Logic)
- `SyncSections::ALL = ["identity", "friends", "profile", "settings", "achievements"]`.
- **All serde structs use `#[serde(rename_all = "PascalCase")]`** to match `AccountJson.Options` (`serde_json` emits UTF-8 directly without escaping `+`, `<`, `>`, `&`, `'`, matching `UnsafeRelaxedJsonEscaping`):
  - `SettingsPayload`: `Values: BTreeMap<String, serde_json::Value>` (or `IndexMap`/sorted `BTreeMap` — note: C# `AccountJson.Same` compares UTF-8 JSON bytes! Using `BTreeMap` keeps deterministic key order across Rust runs; when round-tripping C# payloads, note `SettingsSync.Merge` iterates `SettingsSync.Names` in exact fixed array order so `merged.Values` / `merged.Stamps` insert in that fixed order if using an insertion-ordered map or `Vec`!).
  - `ProfilePayload`: `Name: Option<String>`, `Status: Option<String>`, `Color: Option<String>`, `Picture: Option<String>`, `Stamp: i64`.
  - `AchievementsPayload`: `Counters: BTreeMap<String, i64>`, `Unlocked: BTreeMap<String, i64>`, `StreakDay: Option<String>`.
  - `SyncedFriend`: `Name: String`, `Topic: String`, `Key: String`, `Server: Option<String>`, `Picture: Option<String>`, `Status: Option<String>`, `Color: Option<String>`, `Added: i64`.
  - `FriendsPayload`: `Friends: Vec<SyncedFriend>`, `Removed: BTreeMap<String, i64>`.
  - `IdentityPayload`: `Topic: String`, `Server: Option<String>`, `Key: String`, `Stamp: i64`.
  - `SyncState`: `SettingsValues`, `SettingsStamps`, `ProfileHash`, `ProfileStamp`, `FriendsAdded`, `FriendsKnown`, `FriendsRemoved`, `IdentityFingerprint`, `IdentityStamp`.
- **Complete list of all 67 synced `AppSettings` properties** (exact JSON key -> Rust `AppSettings` field):
  1. `Animations` -> `animations` (bool)
  2. `Bounce` -> `bounce` (bool)
  3. `BounceLevel` -> `bounce_level` (f64)
  4. `ReactiveEqualizer` -> `reactive_equalizer` (bool)
  5. `MiniIdle` -> `mini_idle` (bool)
  6. `Draggable` -> `draggable` (bool)
  7. `HideOverBrowsers` -> `hide_over_browsers` (bool)
  8. `MediaControls` -> `media_controls` (bool)
  9. `CheckForUpdatesAutomatically` -> `check_for_updates_automatically` (bool)
  10. `Ai` -> `ai` (`Option<String>`) — special rule: never overwrite or propagate `"custom"`
  11. `Messages` -> `messages` (bool) — **NOTE: `"Messages"`, NOT `"TeamsMessages"`!**
  12. `MutedApps` -> `muted_apps` (`Vec<String>`)
  13. `QuietHours` -> `quiet_hours` (bool)
  14. `QuietFrom` -> `quiet_from` (`String`)
  15. `QuietUntil` -> `quiet_until` (`String`)
  16. `QuietVips` -> `quiet_vips` (`Vec<String>`)
  17. `Downloads` -> `downloads` (bool)
  18. `Vpn` -> `vpn` (bool)
  19. `Privacy` -> `privacy` (bool)
  20. `Calls` -> `calls` (bool)
  21. `PauseForCalls` -> `pause_for_calls` (bool)
  22. `Screenshots` -> `screenshots` (bool)
  23. `ScreenshotText` -> `screenshot_text` (bool)
  24. `SleepTimer` -> `sleep_timer` (bool)
  25. `Notes` -> `notes` (bool)
  26. `Reminders` -> `reminders` (bool)
  27. `Calculator` -> `calculator` (bool)
  28. `ClipboardHistory` -> `clipboard_history` (bool)
  29. `AppVolume` -> `app_volume` (bool)
  30. `ClearPasswords` -> `clear_passwords` (bool)
  31. `ColorPicker` -> `color_picker` (bool)
  32. `Focumon` -> `focumon` (bool)
  33. `CapsLock` -> `caps_lock` (bool)
  34. `AllNotifications` -> `all_notifications` (bool)
  35. `NotchOnlyPopups` -> `notch_only_popups` (bool)
  36. `Dictation` -> `dictation` (bool)
  37. `HotKey` -> `hot_key` (bool)
  38. `DiskWarning` -> `disk_warning` (bool)
  39. `UsbDrives` -> `usb_drives` (bool)
  40. `Connectivity` -> `connectivity` (bool)
  41. `Weather` -> `weather` (bool)
  42. `SkyColors` -> `sky_colors` (bool)
  43. `InstrumentLook` -> `instrument_look` (bool)
  44. `AiUsage` -> `ai_usage` (bool)
  45. `AiRings` -> `ai_rings` (bool)
  46. `ClockShowSeconds` -> `clock_show_seconds` (bool)
  47. `ClockShowDate` -> `clock_show_date` (bool)
  48. `ClockShowMedia` -> `clock_show_media` (bool)
  49. `ClockStyle` -> `clock_style` (`String`)
  50. `ClockColor` -> `clock_color` (`String`)
  51. `WeatherAutoLocation` -> `weather_auto_location` (bool)
  52. `Beam` -> `beam` (bool) — **NOTE: `"Beam"`, NOT `"AirDrop"`!**
  53. `AchievementPopups` -> `achievement_popups` (bool)
  54. `ShareActivity` -> `share_activity` (bool)
  55. `ChatPopups` -> `chat_popups` (bool)
  56. `QuickReactions` -> `quick_reactions` (`Vec<String>`)
  57. `Waves` -> `waves` (bool)
  58. `SendFolders` -> `send_folders` (bool)
  59. `BeamText` -> `beam_text` (bool)
  60. `SendLater` -> `send_later` (bool)
  61. `HomeSections` -> `home_sections` (`Vec<String>`)
  62. `HomeHidden` -> `home_hidden` (`Vec<String>`)
  63. `HomeSwapped` -> `home_swapped` (`Vec<String>`)
  64. `HomeTools` -> `home_tools` (`Vec<String>`)
  65. `HomeHiddenTools` -> `home_hidden_tools` (`Vec<String>`)
  66. `ShowVerity` -> `show_verity` (bool)
  67. `VerityInClosedNotch` -> `verity_in_closed_notch` (bool)
- **Canonical float representation for `BounceLevel`**: In .NET `System.Text.Json`, `1.0` (integer-valued `double`) serializes as `1` whereas `serde_json` serializes `1.0_f64` as `1.0`. To avoid false diffs between C# and Rust clients on `BounceLevel`: serialize integer-valued finite `f64` (e.g. `v.fract() == 0.0`) as integer JSON `Value` (`serde_json::Number::from(v as i64)`) in `SettingsSync::capture()`, AND compare `BounceLevel` semantically when checking equality in `NoteLocalChanges`/`Merge`.
- **Merge rules**: exact ports of `SettingsSync`, `ProfileSync`, `AchievementsSync`, `FriendsSync`, and `IdentitySync` (Section 1.2). Note `IdentityPayload::fingerprint()` parses PKCS#8 DER private key (`aws_lc_rs::agreement::PrivateKey` / `der` SPKI extraction or `p256` SPKI) and returns `format!("{topic}|{}", URL_SAFE_NO_PAD.encode(spki_der))`.

#### E. `account/service.rs` (`AccountService` & `account.json`)
- `ENTROPY = b"Holm account"`, `DEBOUNCE = 8s`, `PULL_EVERY = 1h`, `INITIAL_PULL_DELAY = 5s`.
- `AccountFile` (`account.json` at `<folder>/account.json`, `0700` dir / `0600` file):
  ```rust
  #[derive(Serialize, Deserialize, Default)]
  #[serde(rename_all = "PascalCase")]
  pub struct AccountFile {
      pub email: Option<String>,
      pub uid: Option<String>,
      pub refresh_token: Option<String>, // standard base64 of IdentityPlatform::protect(token, b"Holm account")
      pub data_key: Option<String>,      // standard base64 of IdentityPlatform::protect(data_key, b"Holm account")
      pub last_sync: Option<i64>,        // Unix seconds
      #[serde(default)]
      pub state: SyncState,
  }
  ```
- Concurrency & state machine:
  - Async `tokio::sync::Mutex<()>` gate (`_gate`) serializes `sync_async` and `delete_async`.
  - Background Tokio task owns debounce timer (`8s`, reset on `on_local_change` if `!applying && signed_in && !read_only && local_fingerprint != synced`) and periodic pull timer (`5s` delay, then `1h` interval).
  - Events/callbacks (`AccountEvent`: `Changed`, `IdentityQuestion`, `ProfileApplied`, `ApplyingSettings`) dispatched to UI thread via injected `UiDispatcher`.
  - `SyncOnce` fetches all 5 sections concurrently (`tokio::join!`), opens sealed `"data"` fields with `AccountVault::open_section`, merges on UI thread, writes changed sections concurrently or sequentially with optimistic concurrency (`update_time`), retries up to 4 attempts if any `put_doc` returns `Ok(false)`.
  - Auth-fatal codes (`TOKEN_EXPIRED`, `INVALID_REFRESH_TOKEN`, `USER_NOT_FOUND`, `USER_DISABLED`) sign out locally and delete `account.json`.

---

### 2.3 Detailed Rust Design — Hardened GIF Engine (`crates/holm-gif/`)

#### Dependency Selection
- **Recommended `crates/holm-gif/Cargo.toml`**:
  - `weezl = "0.1.12"` (pure safe Rust `#![forbid(unsafe_code)]`, already cached in `~/.cargo/registry/cache`, actively maintained by `image-rs`).
  - `reqwest = { version = "0.13.5", default-features = false, features = ["rustls", "json", "http2"] }` (shared with workspace).
  - `serde`, `serde_json`, `sha2`, `tokio`, `thiserror`, `url`, `holm-core` (for `SecurityGuards`, `SafeDnsResolver`, `Diag`, `AppSettings::is_read_only`).
  - **Why in-house GIF87a/GIF89a frame decoder over `weezl 0.1.12` instead of `gif 0.12.0`**: `gif 0.12.0` is outdated (current is `0.14.0`) and contains `unsafe` blocks (`gif-0.12.0/src/reader/decoder.rs:285`). Implementing the ~250-line GIF87a/GIF89a block/GCE/interlace/disposal compositor directly on top of `weezl 0.1.12` keeps `holm-gif` 100% `#![forbid(unsafe_code)]`, avoids uncached/legacy crates, and guarantees strict per-frame pixel/byte bounds inside the decoder itself.

Module layout:
```text
crates/holm-gif/src/
├── lib.rs         # #![forbid(unsafe_code)], public exports
├── url.rs         # ChatGif (clean, from_typed, is_trusted_host)
├── inspector.rs   # GifInspector (safe block-by-block parser & stream trimmer)
├── decoder.rs     # GifDecoder, GifAnimation, PixelFormat (Bgra8Premul / Rgba8Premul), shrink(), weezl LZW
├── cache.rs       # GifCache (SSRF-safe HTTPS fetch, 150-file disk LRU, 24-anim / 96 MiB RAM LRU, release_decoded)
├── player.rs      # GifPlaybackState (25 fps / >=40ms cap, visibility/hover/active-window gating)
└── search.rs      # GifSearch, GifResult (GIPHY trending/search, HOLM_GIPHY_KEY / user key)
```

#### A. `url.rs` (`ChatGif`)
- Exact port of `Holm.Core/Sharing/Chat.cs:120-169`:
  - `MAX_URL = 600`.
  - `TRUSTED_HOSTS` = `media.giphy.com`, `media{0..4}.giphy.com`, `i.giphy.com`, `media.tenor.com`, `c.tenor.com`, `media{1,2}.tenor.com` (case-insensitive, strip trailing `.`).
  - `clean(url: &str) -> Option<String>`: trim, `1..=600` chars, no ASCII/Unicode whitespace or control chars, `Url::parse`, `scheme() == "https"`, `Host::Domain` (reject IPv4/IPv6 literals), `port().is_none()` (note: `url::Url` normalizes explicit `:443` on `https` to `port() == None`, whereas explicit `:8443` has `port() == Some(8443)` and is rejected!), `username().is_empty() && password().is_none()`, `is_trusted_host`. Return normalized `uri.as_str()`.
  - `from_typed(text: &str) -> Option<String>`: checks same URL constraints; if host is `giphy.com` or `www.giphy.com` and path starts with `/gifs/`, extracts last segment, strips `*-` prefix, validates `5 <= id.len() <= 39` all ASCII alphanumeric, rewrites to `https://media.giphy.com/media/{id}/giphy.gif` and passes through `clean()`; otherwise calls `clean(trimmed)`.

#### B. `inspector.rs` (`GifInspector`)
- Constants: `MAX_SIDE: u16 = 2048`, `MAX_FRAMES: usize = 1000`, `MAX_WORK: u64 = 120_000_000`.
- `InspectResult { pub width: u16, pub height: u16, pub frames: usize, pub data: Cow<'a, [u8]> }` (or owned `Vec<u8>` when trimmed).
- `is_gif(data: &[u8]) -> bool`: `data.len() >= 6 && (&data[..6] == b"GIF87a" || &data[..6] == b"GIF89a")`.
- `check(data: &[u8]) -> Option<InspectResult>`:
  1. Require `is_gif(data)` and `data.len() >= 13`.
  2. `width = u16::from_le_bytes([data[6], data[7]])`, `height = u16::from_le_bytes([data[8], data[9]])`.
  3. `packed = data[10]`, `at = 13 + if packed & 0x80 != 0 { 3 << ((packed & 7) + 1) } else { 0 }`. Return `None` if `at > data.len()`.
  4. Loop while `at < data.len() && frames < MAX_FRAMES`:
     - `0x3B` -> `clean = true; break;`
     - `0x21` -> require `at + 2 <= data.len()`, `at = skip_sub_blocks(data, at + 2)?` (if `None`, break); continue.
     - `0x2C` -> require `at + 10 <= data.len()`, parse `left`, `top`, `w`, `h`, `local = data[at + 9]`. Require `w > 0 && h > 0 && w <= MAX_SIDE && h <= MAX_SIDE`. Advance `at += 10`, add LCT size `3 << ((local & 7) + 1)` if `local & 0x80 != 0`. Check `at < data.len()`, `code_size = data[at]`, require `(1..=11).contains(&code_size)`, `end = skip_sub_blocks(data, at + 1)?` (if `None`, break).
     - `at = end; frames += 1; good_end = Some(at);`
     - `max_right = max_right.max(left.saturating_add(w).min(MAX_SIDE));`
     - `max_bottom = max_bottom.max(top.saturating_add(h).min(MAX_SIDE));`
     - If `width == 0 || height == 0`: `width = max_right; height = max_bottom;`
     - If `(frames as u64) * (width.max(1) as u64) * (height.max(1) as u64) >= MAX_WORK`: break.
     - Anything else -> break.
  5. Reject if `frames == 0 || width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE`.
  6. If `clean && good_end == Some(at) && frames < MAX_FRAMES`, return `data` unchanged; else copy `data[..good_end]` and push `0x3B`.

#### C. `decoder.rs` (`GifDecoder`, `GifAnimation`)
- Constants: `MAX_FRAMES: usize = 120`, `MAX_BYTES: usize = 16 * 1024 * 1024`, `MIN_CACHED_DELAY_MS: u32 = 100`.
- `PixelFormat` enum: `Bgra8Premul` (default, parity with C# `SKColorType.Bgra8888`) and `Rgba8Premul` (zero-copy upload to `wgpu` / `tiny-skia` when `holm-ui` requests RGBA).
- `GifFrame { pub width: u32, pub height: u32, pub pixels: Vec<u8> }` and `GifAnimation { pub width: u32, pub height: u32, pub frames: Vec<GifFrame>, pub delays_ms: Vec<u32>, pub total_duration_ms: u64, pub bytes: usize }`.
- `delay_ms(raw_ms: u32) -> u32`: `if raw_ms <= 10 { 100 } else { raw_ms }`.
- `step(count: usize, max: usize) -> usize`: `if count <= max { 1 } else { count.div_ceil(max) }`.
- Decoding steps on `checked = GifInspector::check(data)?`:
  1. Clamp `max_side = max_side.clamp(1, 1024)`, `max_frames = max_frames.clamp(1, MAX_FRAMES)`.
  2. Compute `scale = (max_side as f64 / width.max(height) as f64).min(1.0)`, `out_w = (width as f64 * scale).round().max(1.0) as u32`, `out_h = (height as f64 * scale).round().max(1.0) as u32`.
  3. `budget = (MAX_BYTES / (out_w as usize * out_h as usize * 4)).max(1)`.
  4. `count = if max_frames == 1 { 1 } else { checked.frames }`.
  5. `step = step(count, max_frames.min(budget))`.
  6. Walk inspected stream (`checked.data`) frame by frame, checking optional `cancel: &AtomicBool` (or `CancellationToken`) on every frame:
     - Parse Graphic Control Extension (`0x21 0xF9 0x04`): `disposal = (packed >> 2) & 0x07`, `transparent_flag = packed & 1 != 0`, `delay_cs = u16::from_le_bytes(...)` (`delay = delay_ms(delay_cs as u32 * 10)`), `transparent_idx`. Reset GCE state after consuming an Image Descriptor.
     - Before drawing frame `i`: if previous frame had `disposal == 2` (`RestoreBackground`), clear previous frame rect `[prev_left..prev_left+prev_w, prev_top..prev_top+prev_h]` on `canvas` to `(0, 0, 0, 0)`; if previous frame had `disposal == 3` (`RestorePrevious`), restore `saved_prev` canvas (and save `canvas` into `saved_prev` before drawing a frame whose own disposal is `3`).
     - LZW decode sub-blocks using `weezl::decode::Decoder::new(weezl::BitOrder::Lsb, code_size)`:
       - Feed sub-blocks incrementally with a hard output pixel cap `w * h` (never let malformed LZW allocate beyond `w * h` bytes!). If `weezl` yields fewer pixels than `w * h`, pad or stop cleanly (matching `SKCodecResult.IncompleteInput`); if more, truncate at `w * h`.
     - If interlaced (`local & 0x40 != 0`), map sequential decoded rows via GIF 4-pass interlace offsets `(0,8), (4,8), (2,4), (1,2)`.
     - Blit non-transparent indices onto `canvas` (`width * height * 4`), clipping `[left..left+w, top..top+h]` to `[0..width, 0..height]`.
     - `pending_ms += delay`; if `i % step == 0 || i == count - 1`: downscale `canvas` via `shrink()` if `(out_w, out_h) != (width, height)`, convert to requested `PixelFormat` if needed, push `GifFrame` and `pending_ms`, reset `pending_ms = 0`.
  7. After loop: if `frames.len() > 1 && pending_ms > 0`, add `pending_ms` to `*delays_ms.last_mut().unwrap()`.
  8. Note: `GCE` default delay when no GCE precedes frame 0 is `0` -> `delay_ms(0) = 100ms`.

#### D. `cache.rs` (`GifCache`)
- Instance-based `GifCache` (plus global convenience or owned by `App` / `UiEngine`):
  - Constants: `MAX_DOWNLOAD = 10 * 1024 * 1024`, `KEEP_FILES = 150`, `KEEP_DECODED = 24`, `KEEP_BYTES = 96 * 1024 * 1024`, `MAX_REDIRECTS = 3`, `DECODE_CONCURRENCY = 2`, `HTTP_TIMEOUT = 25s`.
  - `reqwest::Client`: `SafeDnsResolver` + `redirect::Policy::none()` + `https_only(true)` (configurable in test constructor for loopback fake server) + `user_agent("Holm-Chat/1")`.
  - `load(url, max_side, max_frames) -> Option<Arc<GifAnimation>>`:
    - Key: `(max_side, max_frames, url)` (or `format!("{max_side} {max_frames} {url}")`).
    - Single-flight deduplication in memory cache: if an in-flight `Shared` future or `Some(Arc<GifAnimation>)` exists, move key to MRU front and await/return it; if completed with `None`, retry.
    - `trim()`: while `order.len() > 1 && (order.len() > 24 || kept_bytes() > 96 MiB)`, evict LRU tail.
    - `release_decoded()`: removes all completed entries from memory cache (called when Hub `SettingsWindow` closes).
  - Disk cache (`<data_dir>/gifs/<sha256_hex[..32]>.gif`):
    - Check `ChatGif::clean(url)` and `!offline`.
    - Hit: verify `metadata().len() <= MAX_DOWNLOAD`, read bytes, verify `GifInspector::is_gif`, touch mtime (`filetime` or `File::set_modified(SystemTime::now())` — note `std::fs::File::set_modified` is in Rust `std` since 1.75, zero extra crate needed!), decode under `Semaphore(2)`. If decode returns `None`, delete corrupt disk file (`forget`).
    - Miss: manual redirect loop (`0..=3`), checking every hop URL with `ChatGif::clean`, checking `Content-Length <= MAX_DOWNLOAD`, streaming body chunks up to `MAX_DOWNLOAD` (abort immediately if exceeded), verifying `is_gif`, atomic private write (`SecurityGuards::write_private_file`), then prune `*.gif` in `gifs/` beyond `KEEP_FILES = 150` sorted newest-mtime first.

#### E. `player.rs` (`GifPlaybackState`) & `search.rs` (`GifSearch`)
- `GifPlaybackState` (pure Rust state machine with zero UI/OS deps, driven by `holm-ui`):
  - `MIN_FRAME_DELAY_MS = 40` (25 fps cap).
  - Tracks `frame_index: usize`, `attached: bool`, `visible: bool`, `hover_only: bool`, `hovered: bool`, `window_active: bool`, `animate_enabled: bool`, `last_tick_ms: u64`.
  - `should_tick() -> bool`: `attached && visible && window_active && animate_enabled && (!hover_only || hovered) && anim.frames.len() >= 2 && anim.total_duration_ms > 0`.
  - `current_delay_ms() -> u32`: `anim.delays_ms[frame_index].max(40)`.
  - `advance_if_due(now_ms: u64) -> Option<usize>`: advances `frame_index` when `now_ms - last_tick_ms >= current_delay_ms()` and returns new index.
- `GifSearch`:
  - `BUILT_IN_KEY: Option<&'static str>` = `option_env!("HOLM_GIPHY_KEY")` (trimmed, non-empty) — `crates/holm-gif/build.rs` or `holm-app/build.rs` can forward `GIPHY_API_KEY` or repo-root `giphy.key` to `cargo:rustc-env=HOLM_GIPHY_KEY=...`.
  - `effective_key(settings: &AppSettings) -> Option<String>`: prefers non-empty `settings.gif_search_key.trim()`, falls back to `BUILT_IN_KEY`.
  - `search(key, words, ct)`: `GET https://api.giphy.com/v1/gifs/{trending|search}` with `timeout(12s)`, `SafeDnsResolver`, `redirect::Policy::none()`, `User-Agent: Holm-Chat/1`. `401 | 403` -> `GifSearchError::InvalidKey`. Parses `data[*].images.{fixed_height, downsized, fixed_height_small}` and filters every URL through `ChatGif::clean`.

---

## 3. Caveats

1. **Count discrepancy in `SettingsSync.Names`**: The prompt mentioned "exact 66 synced `AppSettings` properties", whereas `Holm.Core/Account/AccountSync.cs:136-155` contains **67** properties (`Animations` through `VerityInClosedNotch`). The Rust implementation must include all **67** to pass golden parity with `AccountTests.cs` (`Assert.Equal(SettingsSync.Names.Count, SettingsSync.Capture(new AppSettings()).Count)`).
2. **`BounceLevel` float JSON representation (`1` vs `1.0`)**: .NET `System.Text.Json` serializes integer-valued `double` (`1.0`) as `1`, whereas `serde_json` serializes `1.0_f64` as `1.0`. `SettingsSync` in Rust should canonicalize integer-valued `f64` (`BounceLevel`) when building `SettingsValues` and compare parsed numbers semantically in `NoteLocalChanges` so cross-OS sync between C# and Rust clients does not emit spurious `BounceLevel` churn.
3. **`Achievements` and `Friends` dependency order in `holm-core`**: `crates/holm-core/src/tools/` does not yet have `achievements.rs` (`AchievementBook`), and `crates/holm-core/src/sharing/` does not yet exist (M2b). Defining clean payload structs in `account/sync.rs` and trait/adapter boundaries in `account/service.rs` allows M2c and M2b to develop in parallel without circular dependencies.
4. **Offline crate availability for `holm-gif`**: `gif 0.14.0` is not in `~/.cargo/registry/cache`, and `gif 0.12.0` is outdated and uses `unsafe`. `weezl 0.1.12` IS cached, pure safe Rust, and actively maintained. Implementing the GIF block/GCE/disposal compositor in-house over `weezl 0.1.12` works offline and satisfies zero-deprecated/zero-`unsafe` hygiene.
5. **Firebase Online Tests (`AccountOnlineTests.cs`)**: Live Firebase tests require network access to `identitytoolkit.googleapis.com` / `firestore.googleapis.com` / `securetoken.googleapis.com` and should remain gated behind an opt-in category/env flag (like `[Trait("Category", "Online")]` + `HOLM_ONLINE_TESTS=1`), while deterministic mock-HTTP tests run unconditionally in `cargo test`.

---

## 4. Conclusion

1. **Implement M2c (`crates/holm-core/src/account/`)** using `aws-lc-rs 1.19.0` (PBKDF2-SHA256 600k, `Prk::new_less_safe` HKDF-Expand, `AES_256_GCM` `seal_in_place_separate_tag` / `open_in_place_separate_tag`), `unicode-normalization 0.1.26` (`nfc()`), `base64 0.23.1`, `serde_json 1.0.154`, and `reqwest 0.13.5` with `SafeDnsResolver` (`crates/holm-core/src/security.rs`).
2. **Implement M2a (`crates/holm-gif/`)** with `#![forbid(unsafe_code)]`, `weezl = "0.1.12"`, `ChatGif`, `GifInspector` (caps: `2048px`, `1000` frames, `120M` work, `0x3B` trimming), `GifDecoder` (caps: `120` frames, `16 MiB`, `shrink()`, disposal `0..=3`, interlacing, `Bgra8Premul`/`Rgba8Premul`), `GifCache` (caps: `10 MiB` download, `3` validated HTTPS redirects, `150` disk files, `24` decoded / `96 MiB` RAM LRU, `release_decoded()`), `GifPlaybackState` (`>= 40 ms` / `<= 25 fps` + visibility/hover/active-window gating), and `GifSearch`.
3. **Dedicated `holm-gif` + `account` Test Suite Plan**:
   - **GIF Inspector & Decoder Adversarial Tests**: truncated streams (trimmed to good frames + `0x3B`), 0-frame / zero-dimension / `>2048` canvas / `>1000` frame / `>120M`-pixel GIF-bomb rejection, `code_size = 0` or `> 11` rejection, LZW bomb (oversized compressed output capped at `w * h`), `16 MiB` memory cap forcing `step > 1` frame subsampling + accumulated `pending` delay preservation, `DelayMs(0..=10) == 100ms`, disposal modes (`None`, `RestoreBackground`, `RestorePrevious`), interlaced 4-pass decoding, premultiplied `shrink()` accuracy, cancellation mid-decode.
   - **GIF Cache, Player & Search Tests**: `ChatGif::clean` & `from_typed` (SSRF, HTTP, `:8443`, IP literals, userinfo, `giphy.com` rewrite), disk cache `150`-file LRU eviction & corrupt-file purge (`forget`), memory cache `24`-item / `96 MiB` eviction & `release_decoded()`, `SafeDnsResolver` blocking private IPs & redirect-to-evil-host rejection via local fake HTTP/TLS server, `GifPlaybackState` `>= 40ms` clamp + detached/hidden/unfocused gating, `GifSearch::parse` filtering untrusted URLs & `401/403` error handling.
   - **Account & Firebase Tests**: golden C#-interop vectors (`AccountKeys` NFC umlauts + email normalization + `SignInSecret`/`VaultKey`, `AccountVault` `"v1."` roundtrip + AAD mismatch + bitflip across nonce/tag/ciphertext), all 67 settings capture/sync + `"Messages"`/`"Beam"` key parity + `"Ai":"custom"` protection + LWW & tie-break, `ProfileSync`, `AchievementsSync`, `FriendsSync` (add/remove/re-add/1-year prune), `IdentitySync` truth table, `FirebaseClient` mock-server tests (auth signup/signin/refresh/delete, Firestore optimistic concurrency `409`/`FAILED_PRECONDITION` retry, `404` -> `None`, error code mapping), `AccountService` `account.json` `SecretProtector` persistence + `8s` debounce / fingerprint skip / auth-fatal sign-out.

---

## 5. Verification Method

When Phase B implements M2c and M2a, independently verify with:
1. **Build & Lint**:
   - `cargo check --workspace` (zero warnings, zero deprecated crates).
   - Verify `crates/holm-gif/src/lib.rs` starts with `#![forbid(unsafe_code)]` and `crates/holm-gif/Cargo.toml` has zero `-sys` dependencies beyond existing workspace `aws-lc-sys` (and ideally `holm-gif` does not even need `aws-lc-rs` if using `sha2` already in workspace).
2. **Unit & Adversarial Tests**:
   - `cargo test -p holm-gif` (dedicated `holm-gif` unit + adversarial suite).
   - `cargo test -p holm-core account` (unit + mock-Firebase + golden C#-interop vector tests).
   - `cargo test -p holm-tests` (cross-crate integration & golden vectors exported from `Holm.Tests`).
3. **C# Reference Parity**:
   - `dotnet test Holm.Tests -c Release --filter "FullyQualifiedName~AccountTests|FullyQualifiedName~SecurityRemediationTests"` to confirm reference vectors match byte-for-byte.
4. **Invalidation Conditions**:
   - Any mismatch in PBKDF2 salt/iterations, HKDF info strings, AES-GCM AAD or `nonce||tag||ct` packing, `account.json` / Firestore REST JSON casing, `SettingsSync.Names` key names (`Messages`, `Beam`), or `ChatGif` / `GifInspector` / `GifDecoder` caps invalidates parity and must fail the golden/adversarial tests.
