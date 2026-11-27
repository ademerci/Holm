# Handoff Report: Milestone M2b — Sharing, Crypto, Friends & PhoneShare Design

**Summary:** Mapped all 14 C# sharing/friends/crypto source files, `SecurityGuards.cs`, `IIdentityPlatform.cs`, and 13 xUnit test suites into an implementation-ready Rust specification for `crates/holm-core/src/sharing/`. Every cryptographic primitive (`aws-lc-rs` 1.19.0), wire format, HTTP/1.1 route, replay/SSRF/quota guard, and platform trait boundary is verified against the C# source and existing M1 `crates/holm-core/` code.

---

## 1. Observation

### 1.1 Existing Rust Workspace & Dependency Inventory
- `Cargo.toml:1-17`: Workspace uses `resolver = "3"`, `edition = "2024"`, `version = "2.4.2"`, with 8 member crates (`holm-core`, `holm-gif`, `holm-platform`, `holm-platform-linux`, `holm-platform-windows`, `holm-ui`, `holm-app`, `holm-tests`).
- `crates/holm-core/Cargo.toml:7-24`: Already declares:
  - `aws-lc-rs = { version = "1.19.0", default-features = false, features = ["aws-lc-sys", "alloc"] }`
  - `base64 = "0.23.1"`, `der = "0.7.10"`, `spki = "0.7.3"`, `hmac = "0.13.0"`, `sha2 = "0.11.2"`
  - `jiff = { version = "0.2.41", features = ["serde"] }`, `rand = "0.10.4"`, `serde = "1.0.229"`, `serde_json = "1.0.154"`, `thiserror = "2.0.21"`, `tokio = "1.54.1"` (`rt-multi-thread`, `macros`, `net`, `time`, `sync`, `io-util`, `fs`), `reqwest = "0.13.5"` (`rustls`, `json`, `http2`, `charset`), `tracing = "0.1.44"`, `unicode-normalization = "0.1.26"`, `url = "2.5.9"`, `zip = "9.4.2"`.
- `~/.cargo/registry/src/.../aws-lc-rs-1.19.0/src/`:
  - `agreement.rs:198-482,861-888` + `evp_pkey.rs:511`: Provides `agreement::PrivateKey` (`generate`, `from_private_key_der` for PKCS#8/RFC5915, `as_der::<Pkcs8V1Der>`, `as_be_bytes::<EcPrivateKeyBin>` for 32-byte scalar `D`, `compute_public_key()?.as_der::<PublicKeyX509Der>()` for SPKI DER), `agreement::EphemeralPrivateKey`, `agreement::agree`, and `agreement::agree_ephemeral`. `EVP_PKEY_derive` returns the raw 32-byte big-endian X-coordinate `Z_x` wrapped in `Zeroizing<Vec<u8>>`.
  - `hkdf.rs:165-185,346-403`: Provides `Salt::none(HKDF_SHA256).extract(secret).expand(&[info], ...)` (RFC 5869 null-salt extract+expand) and `Prk::new_less_safe(HKDF_SHA256, &prk).expand(&[info], ...)` (HKDF-Expand-only).
  - `pbkdf2.rs:129`: `pbkdf2::derive(PBKDF2_HMAC_SHA256, NonZeroU32::new(600_000).unwrap(), salt, password, &mut out)`.
  - `aead`: `AES_256_GCM`, `LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key)?)`, `seal_in_place_separate_tag` / `open_in_place`.
  - `hmac` / `digest` / `constant_time::verify_slices_are_equal`.
- `~/.cargo/registry/cache/` observations:
  - Present in cache & `Cargo.lock`: `tokio-rustls-0.26.6`, `rustls`, `webpki-root-certs`, `httparse-1.10.1`, `socket2-0.6.5`, `zeroize-1.9.2`, `subtle-2.6.1`, `http-1.5.0`.
  - Present in cache (not yet in `Cargo.lock`): `unicode-segmentation-1.13.3` (needed for grapheme cluster splitting matching .NET `StringInfo`).
  - **Not** in `~/.cargo/registry/cache/`: `tokio-tungstenite` / `tungstenite` / `p256` / `aes-gcm` / `hkdf`.
  - `reqwest-0.13.5/src/async_impl/response.rs:310`: `Response::chunk(&mut self)` is always compiled (no feature flag needed).
- Existing M1 code in `crates/holm-core/src/`:
  - `security.rs:513-543`: `SecurityGuards::import_p256_public_key(spki: &[u8]) -> Result<ParsedPublicKey, &'static str>` and `is_p256_spki(spki: &[u8]) -> bool` already implemented with `spki::SubjectPublicKeyInfoRef::from_der` + `aws_lc_rs::agreement::ParsedPublicKey` (`ECDH_P256`, `ParsedPublicKeyFormat::X509`).
  - `security.rs:144-319`: `is_public_ip`, `is_allowed_connect_ip`, `is_safe_public_https_uri`, `is_safe_public_https_uri_with_loopback`, `safe_file_name`, `write_private_file`, `ensure_private_directory`, `get_private_temp_directory`.
  - `settings.rs:52-133,211-244`: `QueuedSend`, `Friend`, `OwnInvite`, `PendingFriendRequest`, and all `AppSettings` sharing/friends fields (`beam`, `relay`, `send_folders`, `beam_text`, `send_later`, `send_queue`, `friends`, `friends_topic`, `friends_key`, `friends_server`, `friends_since`, `friends_relay`, `friends_relay_since`, `friends_seen`, `device_id`, `friend_invites`, `pending_friend_requests`, `incoming_friend_requests`, `waves`, `quick_reactions`, `profile_*`) are already ported.

### 1.2 Exact C# Crypto & Wire Specifications Observed

#### A. ECDH `DeriveKeyFromHash` (`NearbyService.cs:331-334`, `Friends.cs:365-369`)
- .NET `ECDiffieHellman.DeriveKeyFromHash(otherPub, HashAlgorithmName.SHA256, secretPrepend, secretAppend)` computes:
  `SHA256(secretPrepend || Z_x_32B_BE || secretAppend)` (raw hash of concatenated prepend, 32-byte big-endian ECDH X-coordinate `Z_x`, and append — **NOT** HKDF).
- `NearbyService.AgreeKeyWithSasAsync` (`NearbyService.cs:308-336`):
  - Ephemeral NIST P-256 keypair. Sends `[u16 BE len][mine_spki]`, reads `[u16 BE len][theirs_spki]` (validates `32 <= len <= 512`, then `SecurityGuards.ImportP256PublicKey`).
  - `transcript = SHA256(initiator ? mine || theirs : theirs || mine)` (32 bytes).
  - `key = SHA256(b"WinNotch LAN v1" || Z_x || transcript)` (32 bytes).
  - `sas = ComputeSas(transcript)` (`NearbyService.cs:338-347`): `hash = SHA256(transcript || b"Holm LAN SAS v1")`, `code = u32::from_be_bytes(hash[0..4]) % 1_000_000`, formatted `"{code:06}"`.
- `FriendNotes.SharedKey` (`Friends.cs:321,365-369`):
  - `KeyLabel = b"WinNotch friends v1"`, `secretAppend = null` (empty).
  - `key = SHA256(b"WinNotch friends v1" || Z_x)` (32 bytes).

#### B. Strict NIST P-256 SPKI Validation (`SecurityGuards.cs:365-397`, `SecurityRemediationTests.cs:130-177`)
- Exact DER `SubjectPublicKeyInfo` with `AlgorithmIdentifier.oid = 1.2.840.10045.2.1` (`id-ecPublicKey`), `AlgorithmIdentifier.parameters = OID 1.2.840.10045.3.1.7` (`prime256v1` / NIST P-256), no trailing bytes (`SubjectPublicKeyInfoRef::from_der` checks exact slice consumption in `der 0.7`), and valid curve point on P-256 (`ParsedPublicKey::try_from(&UnparsedPublicKey::new(&ECDH_P256, spki))` with `ParsedPublicKeyFormat::X509`). Already implemented in `crates/holm-core/src/security.rs:513-543`.

#### C. `ShareCode` (`ShareCode.cs:13-84`, `ShareCodeTests.cs:7-57`)
- `Alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"` (RFC 4648 Base32). `SecretLength = 16` bytes (128 bits).
- `Format`: `"WN-{5}-{5}-{5}-{5}-{6}"` (26 Base32 chars from 128 bits; last char pads 2 zero bits on the right: `(buffer << (5 - 3)) & 31`, wait: 16*8 = 128 bits; 25*5 = 125 bits; remaining `bits = 3`, `(buffer << (5 - 3)) & 31`).
- `TryFind`: rejects `null`/empty/`text.len() > 10_000`; regex `(?<![A-Z0-9])WN-([A-Z2-7]{5})-([A-Z2-7]{5})-([A-Z2-7]{5})-([A-Z2-7]{5})-([A-Z2-7]{6})(?![A-Z0-9])` case-insensitive. Decodes 26 chars to 16 bytes (note: ignores leftover 2 trailing bits after 16th byte) and re-formats to uppercase canonical string.
- `Key(secret)`: `HKDF-SHA256(salt=none, ikm=secret, info=b"WinNotch transfer key v1", len=32)`.
- `RelayToken(secret)`: `HKDF-SHA256(salt=none, ikm=secret, info=b"WinNotch relay token v1", len=32)`.

#### D. `SecureChannel` (`SecureChannel.cs:15-106`, `SecureChannelTests.cs`, `SecurityRemediationTests.cs:438-459`)
- `MaxPlaintext = 1 << 20` (1 MiB = 1,048,576 bytes), `TagSize = 16`.
- Wire frame: `[i32 BE payload_len = plaintext.len() + 16][ciphertext (plaintext.len())][tag (16)]`.
- Read validation: `payload_len < 16 || payload_len > MaxPlaintext + 16` -> error **before** allocating frame buffer (`SecureChannelTests.cs:95-101`).
- Nonce (12 bytes): `[u32 BE direction][u64 BE counter]` where `initiator ? (send=1, recv=2) : (send=2, recv=1)`, counters start at `0` and increment by `1` per frame.
- Encryption: AES-256-GCM with empty AAD (`b""`).
- Concurrency: `_sendLock` serializes `SendAsync` (counter allocation + encryption + socket write + flush) so wire frame order strictly matches counter order (`HOLM-SEC-031`). One reader and one writer may run concurrently.

#### E. `FriendInvite` (`FriendInvite.cs:17-159`, `FriendInviteTests.cs`, `SecurityRemediationTests.cs:555-660`)
- `Alphabet = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"` (Crockford Base32, 32 chars, excludes `I, L, O, U`). `Length = 16` chars (80 bits: `alphabet[random_byte & 31]`).
- `Format`: `"HOLM-{4}-{4}-{4}-{4}"`.
- `Find(text)`: rejects whitespace-only or `len > 10_000`. First checks regex `(?<![A-Za-z0-9])HOLM[-\s]?([0-9A-Za-z]{4})[-\s]?([0-9A-Za-z]{4})[-\s]?([0-9A-Za-z]{4})[-\s]?([0-9A-Za-z]{4})(?![A-Za-z0-9])` (case-insensitive); if no match, trims, strips `-` and `' '`, strips optional leading `"HOLM"` (case-insensitive), requires length 16. Maps `'O' -> '0'`, `'I'|'L' -> '1'` (after ASCII uppercase), rejects any char not in `Alphabet`, returns formatted `"HOLM-..."`.
- `FindInMessage(text)`: requires `text.len() <= 10_000` and regex match (must have `HOLM` prefix), then calls `Find`.
- KDF:
  - `KdfIterations = 600_000`, `Salt = b"Holm friend invite v2"`, `Stretch(code)` = `PBKDF2-HMAC-SHA256(password=code.as_bytes() [canonical "HOLM-..."], salt, 600_000, 32)`. Cache up to 32 entries (clear when full).
  - `Derive(code, purpose, len)` = `HKDF-Expand-SHA256(prk=Stretch(code), info=purpose.as_bytes(), len)` (no Extract step!).
  - `Topic(code)`: `Derive(code, "topic", 20)` -> `"holm-inv-" + 20 chars` using `"abcdefghijklmnopqrstuvwxyz234567"[b & 31]`.
  - `Proof(code)`: `Derive(code, "proof", 16)` -> 32 lowercase hex chars. `IsProof`: `len == 32 && all ascii lowercase hex`.
  - `Key`: `Derive(code, "key", 32)`.
- `Seal(code, friendCode, expires)`:
  - Plain JSON: `{"C": friendCode, "E": expires}` (PascalCase `C`, `E`).
  - `sealedCard = nonce[12] || tag[16] || ciphertext`, AES-256-GCM with `Key`, AAD = `Topic(code).as_bytes()`.
  - Output: `"hinv1 " + base64url(sealedCard)`.
- `Open(code, text, now)`:
  - Rejects `null`, not starting with `"hinv1 "`, or `text.len() > 4096`.
  - Decodes `base64url`, requires `len >= 12 + 16 + 2 = 30`.
  - Decrypts with `Derive(code, "key", 32)`, AAD = `Topic(code).as_bytes()`.
  - Deserializes JSON `Card { C, E }`; rejects `card.E < now`; returns `FriendIdentity::parse_friend_code(card.C)`.
- `Lifetime = 12 hours` (`FriendsService` sets `expires = now + 12*3600 - 120`, keeps `OwnInvite` in settings for `expires + 86_400`, auto-accepts only when `arrival <= i.Expires + 300 && note.Sent <= i.Expires + 300 && (note.Sent - arrival).abs() <= 600`, single-use: removes matched `OwnInvite` on redemption).

#### F. `Friends`, `FriendIdentity`, `FriendNotes`, `FriendInbox`, `FriendsService`, `OwnDevices` (`Friends.cs`, `FriendsService.cs`, `OwnDevices.cs`, `relay/src/notes.js`)
- Servers (`Friends.cs:116-121`):
  - `DefaultServer = "https://ntfy.sh"`, `RelayServer = "https://relay.holmnotch.ch"`.
  - `NormalizeServer(s)` trims whitespace and trailing `'/'`; empty/null -> `DefaultServer`.
- Read token & topic (`Friends.cs:151-178`, `relay/src/notes.js:18-25`):
  - `Mac(key, label)` = `Base64Url(HMAC-SHA256(key = scalar_D_32B_BE, msg = label))`.
  - `InboxFor(readToken)` = `"wnf-" + 26 chars` from `SHA256(readToken.as_bytes())[0..26]` mapped via `"abcdefghijklmnopqrstuvwxyz234567"[b & 31]`.
  - `v2 = Mac(key, "Holm relay read v2")`; if `InboxFor(v2) == topic`, `RelayReadToken = v2`, else `Mac(key, "Holm relay read v1\0" + topic)`.
  - `FriendIdentity::create` uses `InboxFor(Mac(key, "Holm relay read v2"))` as its topic.
- `WNF1.` Friend Code (`Friends.cs:122-123,186-239`):
  - Prefix `"WNF1."`, regex `WNF1\.[A-Za-z0-9_-]{40,2000}`, `FindFriendCode` caps input text at `<= 10_000` chars.
  - Payload JSON (`CodeCard`, camelCase, omit nulls): `{"n": name, "t": topic, "k": spki_b64url, "s": server?}` (`s` omitted if `Server == DefaultServer`).
  - `FromCard` validation: `t` matches `^[A-Za-z0-9_-]{1,64}$`; `k` base64url-decodes to valid P-256 SPKI (`SecurityGuards::is_p256_spki`); if `s` present, `NormalizeServer(s)` passes `SecurityGuards::is_safe_public_https_uri(server, allow_loopback_when_testing: true)`; `n` strips control chars, trimmed, empty -> `"Friend"`, truncated to 40 chars (Rust chars / UTF-16 code units — note: `FriendProfile` uses `StringInfo` text elements, while `FromCard` uses `.Take` / `[..40]`; matching char/grapheme safely).
- `FriendProfile` (`Friends.cs:73-110`):
  - `MaxName = 40`, `MaxStatus = 60`, `MaxPictureBytes = 1500`.
  - `Version`: `Base64Url(SHA256(UTF8("{Name}\n{Status}\n{Color}\n") || picture_bytes))[..22]`.
  - `CleanText(text, max)`: strip `char::is_control`, trim, cut to `max` grapheme clusters (`StringInfo`), trim, `None` if empty.
  - `CleanColor(color)`: `^#[0-9A-Fa-f]{6}$` -> uppercase `#RRGGBB`.
  - `IsPicture(bytes)`: `8 < len <= 1500` and JPEG (`FF D8 FF`) or PNG (`89 50 4E 47`).
- `FriendActivity` (`Friends.cs:264-277`):
  - Allowed `Kind`: `"music"`, `"call"`, `"game"`, `"timer"`, `"stream"`. `MaxText = 80`. `Since = max(0, since)`.
- `OwnDevice` / `OwnDevices` (`OwnDevices.cs:13-58`):
  - `IsId`: length 32, all hex (`Guid.TryParseExact(id, "N")`). `Fresh = 10 min`.
  - `Saw(id, name, now)`: cleans control chars, takes 40, trims, empty -> `"Holm"`. Replaces any different-id entry with case-insensitively equal name. `Recent(now)`: `now - seen < 10m && seen <= now + 1m`, ordered by name case-insensitively then id ordinally.
- `wnf1 ` Sealed Note Wire Format (`Friends.cs:317-523`):
  - Format: `"wnf1 " + sender_spki_b64url + " " + b64url(nonce[12] || tag[16] || ciphertext)`.
  - `Open` rejects if `!text.starts_with("wnf1 ") || text.len() > 4096 || parts.len() != 2 || sealedNote.len() < 30`.
  - Key: `SharedKey(me, sender_spki_b64url)` (`SHA256(b"WinNotch friends v1" || Z_x)`).
  - AAD: `to.Topic` (seal) / `me.Topic` (open) as UTF-8 bytes.
  - JSON serialization uses unescaped UTF-8 (like `UnsafeRelaxedJsonEscaping` — `serde_json::to_vec` does this by default!).
  - `NoteDto` (all 23 PascalCase single-letter fields, exact names):
    - `K`: kind string | `F`: sender display name (`from`, control-stripped, max 40, trimmed) | `T`: `i64` Unix seconds (`sent`)
    - `S`: base64 (standard, with padding) of 16-byte `Secret` | `C`: `Code` (`WNF1....`) | `R`: `RequestId` (32-hex GUID `"N"`) | `A`: `bool?` `Accepted`
    - `U`: profile `Status` | `O`: profile `Color` | `P`: base64 (standard) of profile `Picture`
    - `M`: base64 (standard) of UTF-8 `Text` (for `chat` and `react`) | `I`: `MessageId` (32-hex GUID `"N"`)
    - `Y`: activity `Kind` | `V`: activity `Title` | `W`: activity `Detail` | `Z`: `i64?` activity `Since` | `Q`: `i32?` `Trophies` (`0..=10_000`)
    - `G`: `bool?` `true` if `Gif != null` | `X`: `Invite` proof (`FriendInvite.IsProof`)
    - `D`: sender `Device` id (`OwnDevice.IsId`) | `N`: target `ForDevice` id (`OwnDevice.IsId`) | `H`: `bool?` `Query` (`true`)
    - `J`: replay nonce (`8..=64` printable ASCII `'!'..='~'`; generated as 12 random bytes base64url = 16 chars on seal).
  - All 15 `FriendNoteKind` variants & open validation:
    1. `"files"` -> `Files`: requires `S` valid base64 of exact length 16.
    2. `"added"` -> `AddedYou`: requires `ParseFriendCode(C)` succeeds AND `card.Key == sender_spki_b64url`.
    3. `"request"` -> `FriendRequest`: requires `ParseFriendCode(C)` succeeds AND `card.Key == sender_spki_b64url` AND `R` is 32-hex GUID; optional `X` validated with `IsProof`.
    4. `"response"` -> `FriendResponse`: requires `R` is 32-hex GUID AND `A.HasValue`.
    5. `"cancel-request"` -> `FriendRequestCancelled`: requires `ParseFriendCode(C)` succeeds AND `card.Key == sender_spki_b64url` AND `R` is 32-hex GUID.
    6. `"removed"` -> `RemovedYou`.
    7. `"ping"` -> `Ping`: parses optional `Activity` (`Y,V,W,Z`) and `Trophies` (`Q` in `0..=10_000`).
    8. `"here"` -> `Here`: parses optional `Activity` and `Trophies`.
    9. `"wave"` -> `Wave`.
    10. `"waiting"` -> `Waiting`.
    11. `"profile"` -> `Profile`: `ProfileOf(from, dto)` (picture invalid -> `None`, does not fail note).
    12. `"stream"` -> `Stream`: requires `S` valid base64 of exact length 16.
    13. `"chat"` -> `Chat`: requires `ChatText.Clean(ChatText.FromNote(M))` non-null AND `I` is 32-hex GUID; if `G == true`, `Gif = ChatGif.Clean(message)`.
    14. `"react"` -> `Reaction`: requires `I` is 32-hex GUID AND (`M == null` OR `ChatReaction.Clean(ChatText.FromNote(M)) != null`).
    15. `"device"` -> `Device`: requires `OwnDevice.IsId(D)`; `Query = H == true ? Some(true) : None`.
    - Unknown `K` (e.g. legacy `"phone"` or future kinds) -> returns `None` silently.
    - Post-parse attaches `Device` (if valid id), `ForDevice` (if valid id), `Nonce` (`CleanNonce(dto.J)`).
- `FriendInbox` (`Friends.cs:529-782`):
  - `User-Agent: Holm-Friends/1`, `allowRedirects: false`, SSRF-safe DNS/IP check (`SecurityGuards::is_safe_public_https_uri` + `is_allowed_connect_ip`).
  - `PostAsync(to, note, ct, keep=true)`: POST `<server>/<escaped_topic>` with `text/plain` UTF-8 body, 20s timeout, header `Cache: no` when `keep == false`. If `NormalizeServer(to.Server) == RelayServer` and POST fails with IO/HTTP error (and not cancelled), falls back to `DefaultServer` (`https://ntfy.sh`).
  - `PublishInviteAsync`: POST to `RelayServer` only (`HOLM-SEC-028`).
  - `FetchInviteAsync(topic, ct, allowLegacyNtfy=false)`: GET `<server>/<topic>/json?poll=1&since=12h` (20s timeout), parses NDJSON lines (`event == "message"` and `message.starts_with("hinv1 ")`), reverses order (newest first).
  - `FollowAsync` (ntfy): GET `<server>/<topic>/json` (or `?since=<t>`), streams NDJSON lines with 100s per-line idle timeout; exponential backoff 2s -> 4s -> ... -> cap 2m. Both `open`/`keepalive` and `message` advance `since = time`.
  - `FollowRelayAsync` (relay WS): `ws(s)://<relay>/<topic>/ws` (or `?since=<t>`), 20s connect timeout, headers `User-Agent: Holm-Friends/1` and `X-Holm-Read-Token: <readToken>` (when non-empty), 30s WebSocket Ping interval + 30s pong timeout, max message 64 KiB, backoff 2s..2m. Updates `since = time` on `message` events OR on `open` when `since` was `None`. Invokes `connected` callback -> triggers `MoveToRelay()`.
  - `InboxEvents`: tracks `_serverNow = max(_serverNow, time)`, computes `age = max(0, _serverNow - time)`, fires `received(id, age, text)` for `isMessage && text.starts_with("wnf1 ")`.
- `FriendsService` (`FriendsService.cs:22-1109`):
  - `KeyEntropy = b"WinNotch friends key"` for `IdentityPlatform::protect`/`unprotect` of PKCS#8 DER private key (`FriendsKey` base64 in `settings.json`).
  - Timeouts/constants: `Patience = 15s`, `SendPatience = 40s`, `StreamPatience = 60s`, `FreshSeconds = 30`, `WaitingSeconds = 86400`, `MaxClockSkewSeconds = 300`, `MaxSeenEntries = 500`, `InviteGrace = 86400`, `PendingFor = 172800`.
  - Replay guard (`FriendsService.cs:852-886`): `RememberSeen(id)` (server event id) AND after decrypt `RememberSeen(ReplayKeyFor(note, text))` where key is `"n:" + nonce` if `note.Nonce.is_some()` else `"h:" + hex_upper(SHA256(rawText))[..24]` (note: C# `Convert.ToHexString` is uppercase, 24 chars = 12 bytes). FIFO eviction at 500 entries.
  - Timestamp freshness: `sent >= now - maxAgeSeconds - 300 && sent <= now + 300`.

#### G. `RelayLink` (`RelayLink.cs:19-117`)
- `DefaultHost = "transit.magic-wormhole.io"`, `DefaultPort = 4001`, `AddressPatience = 5s`.
- DNS resolution sorts IPv4 addresses before IPv6 (`a.is_ipv4() -> 0 else 1`), tries each with 5s timeout, sets `TCP_NODELAY = true` and `SO_KEEPALIVE = true`.
- Handshake: `side` = 8 random bytes as 16 lowercase hex chars; sends `"please relay <64_lowercase_hex_token> for side <16_hex>\n"` (ASCII); reads `\n`-terminated line up to 200 bytes; requires exact `"ok"`.
- `ConnectWithRetryAsync`: retries every `3s` on `IOException` until `patience` deadline or cancellation.

#### H. `NearbyService` (`NearbyService.cs:20-356`, `NearbyServiceTests.cs`)
- `DefaultDiscoveryPort = 47811`, `App = "WinNotch"`, `PeerLifetime = 3 min`, `MaxPacketBytes = 2048`.
- TCP listener on `0.0.0.0:0` (backlog 4); UDP socket on `0.0.0.0:<discoveryPort>` with `SO_REUSEADDR = true`, `SO_BROADCAST = true`.
- Discovery `Packet` JSON (PascalCase): `{"App":"WinNotch","V":1,"T":"query"|"hello"|"bye","Id":"<guid>","Name":"...","Port":<1..65535>}`.
- Broadcasts `"query"` on start, then `"hello"` every 60s; `"bye"` on stop; `RefreshAsync` sends `"query"` + waits 700ms.
- Targets: `255.255.255.255:port` + per-IPv4-interface directed broadcast (`ip | ~mask` for up non-loopback interfaces with non-zero mask) + `extraTargets`. Invalidates target cache on network address change.
- IP Pinning (`HOLM-SEC-002`, `NearbyService.cs:236-242`): ignores `"bye"` if source IP != stored peer IP; refuses to overwrite an active non-expired peer (`now - LastSeen < 3m`) from a different source IP.
- Peer name: strips control chars, max 40 chars, trimmed, empty -> `"Holm"`.
- Incoming TCP: single-slot semaphore (`try_acquire` = immediate drop if busy); 10s handshake timeout; `AgreeKeyWithSasAsync` -> `SecureChannel(..., initiator: false, verification_code: Some(sas), authenticated: false)`. Outgoing `ConnectAsync`: 8s connect+handshake timeout, `initiator: true`.

#### I. `FileTransfer` (`FileTransfer.cs:11-346`, `FileTransferTests.cs`, `SecurityRemediationTests.cs:274-321`)
- Tags: `Offer=1, Answer=2, Data=3, Done=4, Received=5, Cancelled=6`.
- Limits: `ChunkSize = 64 * 1024`, `MaxFiles = 1000`, `MaxTotalBytes = 100 GiB`, `MaxTextBytes = 1 MiB`, `OfferTimeout = 10s`, `FrameIdleTimeout = 30s`, `HasRoom` requires `available_free_space > bytes + 50 MiB`.
- `OfferDto` JSON (PascalCase): `{"Sender":"...","Files":[{"Name":"...","Size":123}],"Text":true}` (`Text` omitted when false/null). `Sender` control-stripped, trimmed, max 64 chars, empty -> `"Someone"`.
- `ParseOffer`: rejects JSON errors, empty/`>1000` file list, `size < 0`, checked `i64` addition overflow or `> 100 GiB`, sanitizes each filename with `SafeFileName`, sets `IsText = dto.Text == true && files.len() == 1 && total <= MaxTextBytes`.
- `ReceiveAsync` concurrency race (`FileTransfer.cs:142-166`, `FileTransferTests.cs:262-326`): while awaiting user `decide(offer, decision_ct)`, keeps a concurrent `channel.ReceiveAsync` read pending so sender `Cancelled` (`[6]`) aborts the prompt immediately. Crucially, if `decide` completes first, that pending `ReceiveAsync` future is **NOT** cancelled/dropped mid-frame (which would corrupt the stream/nonce counter); if accepted, that pending future becomes the **first** `NextAsync()` read (with `FrameIdleTimeout = 30s`).
- Partial files deleted on any error (`FileTransferTests.cs:102-132`); `UniquePath` (`"name (1).ext"`); `MarkFromInternet` writes `[ZoneTransfer]\r\nZoneId=3\r\n` to `:Zone.Identifier` on `cfg(windows)` only.

#### J. `ScreenStream` (`ScreenStream.cs:22-348`, `NotchWindow.Stream.cs:26-250`)
- Tags: `Watch=b'W'`, `No=b'N'`, `Frame=b'F'`, `Alive=b'K'`, `End=b'E'`, `Receipts=b'R'`, `Paced=b'P'`, `Ack=b'A'`.
- Quality: `StartQuality=60`, `MinQuality=30`, `MaxQuality=75`. `NextQuality(q, rtt_ms)`: if `rtt_ms <= 0` clamp `q` to `30..=75`; else `>700 -> q-10`, `>400 -> q-4`, `<200 -> q+3`, else `q`, clamped `30..=75`.
- `FitWithin(w, h, max)`: `scale = min(1.0, max / max(w, h))`, `max(1, round(dim * scale))` (`NotchWindow.Stream.cs` uses `StreamMaxSide = 1280`, `FrameMs = 125`).
- `Silence = 20s`, `AliveEvery = 3s`, `SendPatience = 15s`, `ReceiptPatience = 15s`.
- Viewer (`WatchAsync`): sends `[b'W', b'R']`, loops with 20s silence timeout; handles `Frame` (`len > 1`, invokes callback, sends `[b'A']` if `paced`), `Paced` (`paced = true`), `End` (returns `Ok(true)`), ignores `Alive`/unknown.
- Host (`StreamHost`): `Add` starts `SentAt = now`, if `paced` sets `Busy = 1` and spawns `PaceAsync` (sends `[b'P']`, clears `Busy = 0`, loops reading `[b'A']`, updates EMA `RoundTripMs = old == 0 ? took : old * 0.6 + took * 0.4`, increments `Receipts`, clears `Busy = 0`). `DropSilent()` removes paced viewers with `Busy != 0 && elapsed(SentAt) > ReceiptPatience`. `Publish(jpeg)`: hashes JPEG bytes; for each viewer with `Busy == 0`, if hash == `LastHash` and `now - LastSent < 3s`, skip; else CAS `Busy = 1`, send `Alive` (if same hash, `waitForReceipt = false`) or `Frame` (`[b'F', jpeg...]`, `waitForReceipt = paced`). `DisposeAsync` cancels, awaits in-flight up to 2s, sends `[b'E']` with 2s timeout per viewer.

#### K. `Chat`, `SendLater`, `Waves`
- `Chat.cs`: `ChatStore` persists `chats.json` (`{"Chats":{key:[FriendMessage...]},"Unread":{key:count}}`, `ChatState` serialized as PascalCase enum strings `"Sending"|"Sent"|"Failed"|"Received"`, `0600` perms, `Keep = 300`, sorted by `Sent` ascending on out-of-order insert, dedup by `Id`). `ChatText::MaxBytes = 1500` (CRLF->LF, keep `\n`, drop other control chars, trim; `Split` uses grapheme clusters and breaks on whitespace if `last_space > cut / 2`). `ChatReaction` (`Defaults = ["❤️","😂","😮","😢","😡","👍"]`, `QuickCount = 6`, `DoubleClick = "❤️"`, 64-emoji `Picker`, `Clean`: trimmed, `1..=16` UTF-16/bytes, no control/whitespace, 1 grapheme cluster, not single letter/digit, first char not letter). `ChatGif` (`MaxUrl = 600`, HTTPS port 443 DNS host only, no userinfo/control/whitespace, allowlist of 11 GIPHY/Tenor CDN hosts; `FromTyped` rewrites `giphy.com/gifs/...-<ID>` to `https://media.giphy.com/media/{id}/giphy.gif` when `4 < id.len() < 40 && all alphanumeric`).
- `SendLater.cs`: `GiveUpAfter = 7d`, `NoteEvery = 6h`, `AskEvery(waited) = if waited < 2h { 15m } else { 1h }`, `Folder = SecurityGuards::get_private_temp_directory("Later")`.
- `Waves.cs`: `WaveLimit`: `PerFriend = 30s`, `PerHour = 20`, `FreshSeconds = 120`. Handles clock-set-back (`now >= last` guard in `Allow`/`Wait`).

#### L. `PhoneShare` (`PhoneShare.cs:15-766`, `PhoneReceiveTests.cs`, `SecurityRemediationTests.cs:325-433`)
- Custom HTTP/1.1 TCP server bound to `address:0` (`LanAddress::find` picks up non-loopback physical Wi-Fi/Ethernet IPv4 with gateway, excluding virtual keywords & `169.254.*`, preferring Wi-Fi over Ethernet).
- Token: 16 random bytes base64url (22 chars), `Url = "http://{host}:{port}/{token}/"`. Constant-time token check (`SameToken`).
- Limits & Timeouts: `MaxHeader = 16 KiB`, `MaxClients = 16`, `MaxClientsPerIp = 4`, `MaxSessions = 32`, `HeaderTimeout = 5s`, `BodyTimeout = 60s`, `WriteTimeout = 30s`, `MaxServerLifetime = 30 min`.
- Routes (`Route(target, token, file_count, receiving)`): strips `?`/`#`; splits on `/`:
  - `/<tok>` or `/<tok>/` -> `Page` (GET/HEAD; fires `Visited`)
  - `/<tok>/app.js` (only when `receiving == true`) -> `Script` (GET/HEAD)
  - `/<tok>/ask` (only when `receiving == true`) -> `Ask` (POST)
  - `/<tok>/u` (only when `receiving == true`) -> `Upload` (POST)
  - `/<tok>/f/<i>` -> `Download` (`0 <= i < file_count`, GET/HEAD)
  - `/<tok>/v/<i>` -> `View` (`0 <= i < file_count`, GET/HEAD)
  - Anything else -> 404 Not Found; bad HTTP line -> 400; unsupported method -> 405.
- Security headers on `WriteAsync` (HTML, JS, errors): `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'`, `Referrer-Policy: no-referrer`, plus `WriteHeadersAsync` common headers: `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`, `Connection: close`.
- File Download/View (`SendFileAsync`): 410 Gone if file unopenable; parses single-range `Range: bytes=...` (`0-99`, `100-`, `-500`; multi-range with `,` or empty file or invalid -> 416 with `Content-Range: bytes */{len}`, `Content-Length: 0`); 14 `Viewable` extensions for inline MIME (`jpg/jpeg, png, gif, webp, heic, mp4, m4v, mov, mp3, m4a, pdf, txt`), else `application/octet-stream`; `Content-Disposition` with ASCII fallback + `filename*=UTF-8''...`; `Accept-Ranges: bytes`; marks `Delivered[i]` only when `left == 0 && from == 0 && to == length - 1` (or non-HEAD 0-byte file); emits `Sending` every 256 KiB.
- Upload (`Ask` + `Upload`):
  - `Ask`: requires valid `X-Session` (`16..=64` chars `[A-Za-z0-9_-]`) and `Ask` callback set. Pins `SessionState` to `remote_ip`, `RemainingFiles = max(1, X-Count)`, `RemainingBytes = X-Size` (rejects `count > 1000` or `bytes < 0` or `bytes > 100 GiB`), serializes prompt via `OneAtATimeAsync`, parses `DeviceName(User-Agent)`. Same session from different IP or retired session -> 403.
  - `Upload`: rejects `Transfer-Encoding` header or missing/invalid `Content-Length` or `rest.len() > length` with `411 Length Required`; calls `TryConsumeSessionQuota` (checks session, non-retired, IP match, approved `Ask`, remaining count/bytes, decrements & retires when `RemainingFiles == 0`) else `403 Forbidden`; checks `FileTransfer::has_room` else `507 Insufficient Storage`; sanitizes `X-Name` via `Uri.UnescapeDataString` + `SafeFileName`; writes atomically/deletes partial on disconnect/error; emits `Receiving` every 256 KiB, `MarkFromInternet`, `Received`, returns `200 OK` `"Saved"`.

---

## 2. Logic Chain

1. **Crypto unification on `aws-lc-rs`**: `crates/holm-core/Cargo.toml` already pins `aws-lc-rs 1.19.0`, and `security.rs` already uses `aws_lc_rs::agreement::ParsedPublicKey` for P-256 SPKI validation. Inspecting `aws-lc-rs-1.19.0/src/` confirms `agreement::{PrivateKey, EphemeralPrivateKey, agree, agree_ephemeral}` exposes the exact 32-byte big-endian `Z_x` needed for `DeriveKeyFromHash` (`SHA256(prefix || Z_x || suffix)`), plus `hkdf`, `pbkdf2`, `aead::AES_256_GCM`, `hmac`, `digest`, and `constant_time`. Therefore, no additional crypto crates (`p256`, `aes-gcm`, `hkdf`, `pbkdf2`) are needed in `holm-core`, avoiding duplicate crypto stacks and keeping `Cargo.lock` clean.
2. **WebSocket client for `FriendInbox::FollowRelayAsync`**: `tokio-tungstenite` is absent from `~/.cargo/registry/cache/`. In Phase B, if crates.io access is permitted, `tokio-tungstenite` (with `rustls-tls-webpki-roots` / `aws-lc-rs`) can be added; if strictly offline, `tokio-rustls 0.26.6`, `rustls`, `webpki-root-certs`, and `httparse 1.10.1` are already in `Cargo.lock`, allowing a ~200-line in-house RFC 6455 client (GET Upgrade, `Sec-WebSocket-Key`/`Accept`, masked client frames, Text/Ping/Pong/Close, 64 KiB cap, 30s ping/pong) with zero new dependencies.
3. **Platform/UI decoupling in `holm-core::sharing`**: `FriendsService`, `FileTransfer`, `NearbyService`, `PhoneShare`, and `ScreenStream` require OS/UI capabilities (`IdentityPlatform` protect/unprotect + account/device name, disk free space check, NTFS Zone.Identifier on Windows, network interface enumeration for `LanAddress` and `NearbyService` broadcast targets, and `UiDispatcher`). Defining clean traits/callbacks in `holm-core::sharing` (mirroring `IIdentityPlatform` and `IScreenGrabber`) keeps `holm-core` pure and enables deterministic in-memory unit tests before M3/M5 land.
4. **Concurrency & cancellation safety**: `FileTransfer::ReceiveAsync` explicitly avoids cancelling a pending `SecureChannel::ReceiveAsync` socket read while waiting for user acceptance because partial frame reads would desynchronize the stream and AES-GCM nonce counter. Rust's `tokio::select!` drops unselected futures (which can drop mid-read on a `TcpStream`!). Therefore, `ReceiveAsync` in Rust **must** spawn/hold the `JoinHandle` (or `BoxFuture` polled to completion / transferred into `NextAsync`) rather than cancelling it inside `select!`.

---

## 3. Caveats

- **Offline crate check**: `unicode-segmentation-1.13.3` is cached locally, whereas `tokio-tungstenite` is not in `~/.cargo/registry/cache/`. Phase B must either fetch `tokio-tungstenite` or use the in-house RFC 6455 client over `tokio-rustls`.
- **`PhoneShare` `Size()` and HTML encoding**: C# `0.#` / `0.##` strips trailing decimal zeros (e.g., `1024 -> "1 KB"`, `1536 -> "1.5 KB"`), and `WebUtility.HtmlEncode` escapes `& < > " '`. Phase B tests must verify exact string parity.
- **Golden C#-interop vectors**: No golden vector files exist in `crates/holm-tests/` yet; Phase B (or `holm-tests` M2b/E2E) should generate deterministic golden vectors from the intact C# codebase for `ShareCode`, `SecureChannel`, `NearbyService` key+SAS, `FriendIdentity` v1/v2 tokens + `WNF1.`, `FriendNotes` `wnf1 `, and `FriendInvite` `hinv1 `.
- **`tokio` / `TcpStream` ownership**: `RelayLink::connect_async` and `NearbyService` hand a stream to `SecureChannel`. In Rust, using a generic `S: AsyncRead + AsyncWrite + Unpin + Send` (or `tokio::io::split` into `OwnedReadHalf`/`OwnedWriteHalf` or `tokio::sync::Mutex` for write + independent read) cleanly allows concurrent `SendAsync` and `ReceiveAsync` without a `Mutex` deadlock on reads.

---

## 4. Conclusion: Recommended Rust Design for `crates/holm-core/src/sharing/`

### 4.1 Module Layout (`crates/holm-core/src/sharing/`)
Create `crates/holm-core/src/sharing/mod.rs` exporting:
- `crypto.rs` — Shared P-256 SPKI/PKCS#8 helpers, `derive_key_from_hash(priv_key, peer_spki, prefix, suffix) -> Result<[u8; 32]>`, `base64url_encode` / `base64url_decode`, `parse_guid_n` / `new_guid_n`.
- `share_code.rs` — `ShareCode` (`new_secret`, `format`, `try_find`, `key`, `relay_token`).
- `secure_channel.rs` — `SecureChannel<R, W>` (using `tokio::io::split` internally: `Mutex<WriterState>` with `u64` send counter + `Mutex<ReaderState>` or `&mut` reader with `u64` recv counter, `LessSafeKey` AES-256-GCM, `verification_code: Option<String>`, `is_authenticated: bool`).
- `relay_link.rs` — `RelayLink` (`DEFAULT_HOST`, `DEFAULT_PORT`, `connect_async`, `connect_with_retry_async` with IPv4-first DNS sorting and 5s per-IP patience).
- `nearby.rs` — `NearbyService`, `NearbyPeer`, `NetworkInterfacesProvider` trait/closure (returns subnet broadcast `SocketAddrV4`s), UDP `47811` discovery, IP pinning, TCP ephemeral ECDH + 6-digit SAS.
- `file_transfer.rs` — `FileTransfer`, `ShareOffer`, `ShareFile`, `TransferError`, `RoomChecker` trait/default (`statvfs`/`GetDiskFreeSpaceEx` via `holm-platform` or injected callback), `ZoneMarker` (Windows ADS via `cfg(windows)`), `UniquePath`, `SendLater` (`QueuedSend` helpers from `settings.rs`), `WaveLimit`.
- `screen_stream.rs` — `StreamProtocol`, `StreamHost`, `StreamViewerHandle` (adaptive quality `30..=75`, `FitWithin`, `PaceAsync`, `DropSilent`, `Publish`, `shutdown`).
- `friend_invite.rs` — `FriendInvite` (Crockford Base32, 600k PBKDF2-HMAC-SHA256, HKDF-Expand, `hinv1 ` seal/open).
- `friends.rs` — `FriendIdentity`, `FriendProfile`, `FriendActivity`, `FriendNote`, `FriendNoteKind` (15 variants), `FriendNotes` (`wnf1 ` seal/open + `NoteDto`), `OwnDevice`, `OwnDevices`.
- `inbox.rs` — `FriendInbox` (SSRF-safe `reqwest` client with custom DNS IP validation + redirect disabled, `post_async` with relay->ntfy fallback, `publish_invite_async`, `fetch_invite_async`, `follow_async` NDJSON, `follow_relay_async` WS + `InboxEvents`).
- `friends_service.rs` — `FriendsService`, `FriendPresence`, `FriendsHost` trait (abstracting `IdentityPlatform` protect/unprotect/account_name/device_name, `SettingsStore` load/save, and `UiDispatcher` event callbacks).
- `chat.rs` — `ChatText`, `ChatReaction`, `ChatGif`, `ChatState`, `FriendMessage`, `ChatStore` (`chats.json`, 300/conv cap, `0600` private write).
- `phone_share.rs` — `PhoneShare`, `PhoneFile`, `PhoneRequest`, `LanAddress`, `LanCandidate`, in-house HTTP/1.1 server, `Route`, `TryParseRange`, `DeviceName`, `Disposition`, `Page`/`ReceivePage`/`SendScript`.

### 4.2 Key Interface Contracts & Traits
```rust
/// Bridges holm-platform's IIdentityPlatform without adding a crate dependency from holm-core -> holm-platform
/// (or implemented directly by holm-platform adapters).
pub trait IdentitySeal: Send + Sync {
    fn protect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError>;
    fn unprotect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError>;
    fn account_name(&self) -> String;
    fn device_name(&self) -> String;
}

/// Abstracts free-space check (50 MiB margin) and LAN adapter discovery so holm-core stays pure & testable.
pub trait SharingSystem: Send + Sync {
    fn available_free_bytes(&self, folder: &Path) -> Option<u64>;
    fn lan_candidates(&self) -> Vec<LanCandidate>;
    fn ipv4_broadcast_targets(&self, port: u16) -> Vec<SocketAddrV4>;
}
```
- **SSRF-safe HTTP connector for `FriendInbox`**: Use `reqwest::Client::builder().redirect(Policy::none()).dns_resolver(Arc::new(SafeDnsResolver { allow_loopback }))` where `SafeDnsResolver` calls `tokio::net::lookup_host`, verifies every returned `IpAddr` via `SecurityGuards::is_allowed_connect_ip(ip, allow_loopback)`, and returns an error if any IP is non-public (closing DNS-rebinding gaps).
- **`SecureChannel` split design**: Store `Arc<LessSafeKey>` + `SendHalf` (`Mutex<(WriteHalf<S>, u64)>`) + `RecvHalf` (`Mutex<(ReadHalf<S>, u64)>`), so `FileTransfer::ReceiveAsync` can hold a background `tokio::spawn` task on `channel.recv_arc()` while the user decides, and pass the `JoinHandle<Result<Vec<u8>>>` into `NextAsync` without ever dropping an in-flight socket read.

### 4.3 `crates/holm-core/Cargo.toml` Additions Needed in Phase B
- Add `unicode-segmentation = "1.13.3"` (in cache).
- Add `zeroize = "1.9.2"` (already in `Cargo.lock`).
- Add `socket2 = "0.6.3"` or `"0.6.5"` (already in `Cargo.lock`, for UDP `SO_REUSEADDR`/`SO_BROADCAST` and TCP `SO_KEEPALIVE`).
- Add `tokio-rustls = "0.26.6"`, `httparse = "1.10.1"`, `webpki-root-certs` (or `tokio-tungstenite` if crates.io fetch is enabled) for `FriendInbox::follow_relay_async`.

---

## 5. Verification Method

### 5.1 Unit & Integration Tests to Build in Phase B (in `crates/holm-core/src/sharing/*.rs` & `crates/holm-tests/`)
1. **Crypto & Golden C#-Interop Vectors** (export vectors from `Holm.Tests` in C# and assert byte-for-byte equality in Rust):
   - `ShareCode`: 500x round-trip, `TryFind` inside text + rejections, `Key` & `RelayToken` HKDF vectors.
   - `SecureChannel`: bidirectional max-frame (1 MiB), wire confidentiality, bit-flip tag failure, wrong key, replay frame, reflection attack (`initiator == initiator`), huge length prefix (`0x7FFFFFFF`) rejected pre-allocation, 64 concurrent `SendAsync` ordering (`HOLM-SEC-031`).
   - `NearbyService` ECDH + SAS: `DeriveKeyFromHash` (`"WinNotch LAN v1"` + transcript) and `ComputeSas` (`"Holm LAN SAS v1"`) golden vectors; UDP loopback pair discovery + `"bye"` removal + IP pinning (`HOLM-SEC-002`) + single incoming slot.
   - `FriendInvite`: Crockford Base32 `Find`/`FindInMessage`, `O->0`/`I,L->1`, 600k PBKDF2 + HKDF-Expand `"topic"`/`"proof"`/`"key"` golden vectors, `hinv1 ` seal/open, wrong code / expired / tampered rejection.
   - `Friends` / `FriendNotes`: `InboxFor(new string('o', 43)) == "wnf-zhz2d6o4y72a2pia7ohfmpfsrb"`, v1 & v2 `RelayReadToken`, `WNF1.` parse + SSRF/P-256 validation, all 15 `FriendNoteKind` seal/open round-trips, unknown/legacy `"phone"` kind ignored, bad `MessageId`/`Text` rejected, P-384/secp256k1/garbage rejected cleanly (`SecurityRemediationTests`).
   - `FriendInbox` & `FriendsService`: local fake HTTP/WS inbox server tests covering relay->ntfy fallback, `Cache: no` presence, invite relay-only + `allowLegacyNtfy`, `MoveToRelay` one-time reintroduction, single-use & revoked invites, backdated `dto.T` expiry bypass prevention, replay guard (`FriendsSeen` 500 cap), `OwnDevices` fresh/stale-name replacement.
   - `FileTransfer`: multi-chunk transfer, decline writes nothing, `SafeFileName` all 13 cases + 150-char ext-preserving truncation, `UniquePath`, `i64` overflow & `>100 GiB` rejection, partial file cleanup on disconnect/oversize, text beam (`<= 1 MiB`, 1 file), un-cancellable decision-vs-cancel race.
   - `ScreenStream`: `NextQuality` thresholds, `FitWithin`, `StreamHost` paced `Ack`/EMA RTT/silence drop/`Alive` every 3s/`End` broadcast.
   - `Chat`, `SendLater`, `Waves`: `ChatText::Clean`/`Split` (emoji clusters), `ChatReaction::Clean`/`Quick`, `ChatGif::Clean`/`FromTyped` (SSRF CDN allowlist), `ChatStore` 300-cap + `chats.json` persistence + corrupt file recovery, `SendLater` intervals/expiry, `WaveLimit` 30s/20hr/clock-back.
   - `PhoneShare`: `Route` (send vs receive modes), `TryParseRange` (`0-99`, `100-`, `-500`, invalid/comma), `DeviceName` (7 UAs), `LanAddress::pick`, download+206+416+410, upload `Ask`+quota (`count`, `bytes`, session retirement, IP pinning), per-IP 4-socket cap, partial upload cleanup, missing token 404.

### 5.2 Commands & Invalidation Conditions
- Phase A verification (already performed via `read_file` and `run_command`):
  - `git status` untouched (strict read-only compliance).
  - All C# source and test files read directly; `aws-lc-rs-1.19.0` APIs verified against cached crate sources.
- Phase B verification commands (to run once implemented):
  - `cargo test -p holm-core`
  - `cargo test -p holm-tests`
  - Cross-check C# reference: `dotnet test Holm.Tests -c Release --filter "Category!=Local&Category!=Online&Category!=Manual&FullyQualifiedName!~UpdateInstallerTests"`
- **Invalidation condition:** Any change to `Holm.Core/Sharing/`, `Holm.Core/FriendsService.cs`, `Holm.Core/SecurityGuards.cs`, or `crates/holm-core/Cargo.toml` before Phase B requires re-checking the affected section of this report.
