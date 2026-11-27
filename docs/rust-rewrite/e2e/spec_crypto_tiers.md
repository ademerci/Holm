# Opaque-Box E2E Test Specifications: Crypto, Sharing, Accounts, PhoneShare & Hardened GIF Interop (Features #10–#15 + Key Wrapping)

**Authoritative Sources Inspected:**
- `Holm.Core/Sharing/`: `ShareCode.cs`, `RelayLink.cs`, `SecureChannel.cs`, `NearbyService.cs`, `FileTransfer.cs`, `ScreenStream.cs`, `Friends.cs`, `FriendInvite.cs`, `Chat.cs`, `OwnDevices.cs`, `PhoneShare.cs`
- `Holm.Core/`: `FriendsService.cs`, `SendLater.cs`, `Waves.cs`, `SecurityGuards.cs`, `Settings.cs`, `FolderPack.cs`
- `Holm.Core/Account/`: `AccountVault.cs`, `AccountService.cs`, `AccountSync.cs`, `Firebase.cs`
- `firebase/firestore.rules`
- `Holm.App/Gifs.cs`
- `Holm.Platform/IIdentityPlatform.cs`, `Holm.Platform.Windows/WindowsIdentityPlatform.cs`
- `Holm.Tests/`: `ShareCodeTests.cs`, `RelayTests.cs`, `SecureChannelTests.cs`, `NearbyServiceTests.cs`, `FileTransferTests.cs`, `FriendInviteTests.cs`, `ChatTests.cs`, `WaveTests.cs`, `OwnDevicesTests.cs`, `RelayInboxTests.cs`, `PhoneReceiveTests.cs`, `AccountTests.cs`, `AccountOnlineTests.cs`, `SecurityRemediationTests.cs`

**Golden Vectors File:** `golden_crypto_vectors.json` (in this folder; target `crates/holm-tests/vectors/golden_crypto_vectors.json` in Phase B).

**Opaque-Box Rule:** All tests invoke only public Rust crate APIs, wire/socket/HTTP/UDP/TCP loopback endpoints, and on-disk JSON/binary schemas. No internal private structs or `#[cfg(test)]` hooks are coupled.

---

## 1. Features Discovered & Protocol Contracts

| # | Category | Feature | Description | Inputs | Outputs | Error Behavior | Discovered Via |
|---|---|---|---|---|---|---|---|
| 10.1 | Sharing / Pairing | `ShareCode` (`WN-`) | 16B secret formatted as RFC 4648 Base32 (`5-5-5-5-6`), case-insensitive extraction from text <=10k chars; HKDF-SHA256 (`salt=null`) derives 32B transfer key (`"WinNotch transfer key v1"`) & 32B relay token (`"WinNotch relay token v1"`) | 16B secret or text containing `WN-...` | Canonical uppercase `WN-XXXXX-XXXXX-XXXXX-XXXXX-XXXXXX`, 32B `key`, 32B `relay_token` | `Format` rejects !=16B; `TryFind` returns `false` on null/empty/>10k/non-Base32 (`1`,`8`,`0`,`9`)/glued chars | `ShareCode.cs:13-84`, `ShareCodeTests.cs` |
| 10.2 | Sharing / Relay | `RelayLink` | TCP client to `transit.magic-wormhole.io:4001` (or custom `host:port`), IPv4-first (`5s` per address), KeepAlive+NoDelay, sends `please relay <64hex> for side <16hex>\n`, awaits `ok\n`, optional retry every 3s up to deadline | `host`, `port`, 32B `token`, `patience` | Bidirectional `Stream` | Rejects !=32B token; throws `IOException` on EOF, reply >=200 chars, or reply != `"ok"` | `RelayLink.cs:19-117` |
| 10.3 | Sharing / Transport | `SecureChannel` | Length-prefixed AES-256-GCM frames over stream: `[4B BE (pt_len+16)][ct][16B tag]`; 12B nonce `[4B BE dir][8B BE counter]` (`dir=1/2` initiator, `2/1` responder); serialized concurrent writes; `MaxPlaintext = 1 MiB` | `Stream`, 32B `key`, `initiator`, plaintext <=1 MiB | Encrypted wire frames / decrypted plaintext bytes | Rejects key !=32B, pt >1 MiB, frame len `<16` or `>1 MiB+16`; auth failure on tamper/replay/reflection/wrong key; EOF on closed stream | `SecureChannel.cs:15-106`, `SecureChannelTests.cs`, `SecurityRemediationTests.cs:438-459` |
| 11.1 | LAN Sharing | `NearbyService` | UDP `47811` broadcast discovery (`query`/`hello`/`bye`, max 2048B JSON `{"App":"WinNotch","V":1,...}`), 3-min peer TTL, source IP pinning (HOLM-SEC-002); TCP ephemeral P-256 ECDH `[2B BE len][SPKI]`, strict P-256 OID `1.2.840.10045.3.1.7`, `SHA256("WinNotch LAN v1" \|\| Z_x \|\| transcript)` key, 6-digit SAS `BE_u32(SHA256(transcript \|\| "Holm LAN SAS v1")[0..4]) % 1_000_000`; 1 concurrent incoming transfer slot | Service name, port, extra UDP targets | `Peers` list, authenticated `SecureChannel` with `VerificationCode` (SAS) | Ignores malformed/>2048B/invalid-port UDP, ignores cross-IP hijack for active peer ID, drops 2nd concurrent incoming TCP, rejects bad SPKI (`InvalidDataException`) | `NearbyService.cs:27-356`, `SecurityGuards.cs:365-397`, `NearbyServiceTests.cs` |
| 11.2 | Sharing / Files | `FileTransfer` | Tagged frames over `SecureChannel`: `1` Offer JSON (`OfferTimeout=10s`, 1..1000 files, `MaxTotalBytes=100 GiB`, `Text` iff 1 file & <=1 MiB), `2` Answer (`0`/`1`, checks free space > total+50 MiB), `3` Data (<=64 KiB chunks, `FrameIdleTimeout=30s`), `4` Done, `5` Received, `6` Cancelled; `SafeFileName` + `UniquePath` + NTFS `:Zone.Identifier` | `SecureChannel`, sender name, paths/folder, `decide` callback | Saved file paths (or `null` on decline), `ShareOffer` | Throws `InvalidDataException` on overflow/negative/excess-data/bad tags, `SenderCancelledException`, `TimeoutException`, `IOException` on low disk; deletes partial file on any error | `FileTransfer.cs:25-346`, `FileTransferTests.cs`, `SecurityRemediationTests.cs:273-321` |
| 11.3 | Sharing / Stream | `ScreenStream` (`StreamProtocol`, `StreamHost`) | Tagged frames over `SecureChannel`: Viewer `'W'`/`'W'+'R'`/`'N'`/`'A'`; Streamer `'P'`/`'F'+jpeg`/`'K'` (`AliveEvery=3s`)/`'E'`; `Silence=20s`, `ReceiptPatience=15s`, EWMA RTT adaptive quality (`30..=75`, start `60`), `FitWithin` aspect-preserving scaling | Viewer channels, JPEG frames | Paced/unpaced frames, `SlowestRoundTripMs`, `NextQuality` | Drops silent/errored viewers cleanly; rejects JPEG > `MaxPlaintext-1`; returns `false` on 20s silence | `ScreenStream.cs:22-348` |
| 12.1 | Friends / Crypto | `FriendIdentity` & `FriendNotes` | P-256 identity; v2 read token `b64url(HMAC(D, "Holm relay read v2"))`, topic `"wnf-" + 26 base32(SHA256(readToken))` (v1 fallback `HMAC(D, "Holm relay read v1\0" + topic)`); `"WNF1."` code; `"wnf1 <pub> <b64url(nonce[12]\|tag[16]\|ct)>"` (<=4096 chars), `SharedKey = SHA256("WinNotch friends v1" \|\| Z_x)`, AAD=`utf8(recipient_topic)`, 15 note kinds + replay nonce `J` | Identity, recipient card, `FriendNote` | Wire strings, `Friend`, `FriendNote`, `senderKey` | Rejects non-P256 SPKI, unsafe server URIs, >4096 chars, tampered/wrong-topic notes, unknown note kinds (`null`), invalid `Guid`/`OwnDevice` IDs | `Friends.cs:31-523`, `OwnDevices.cs`, `SecurityRemediationTests.cs:136-269` |
| 12.2 | Friends / Inbox & Service | `FriendInbox` & `FriendsService` | `ntfy.sh` HTTP POST/JSON stream + `relay.holmnotch.ch` WS (`X-Holm-Read-Token`, max 64 KB) + relay->ntfy POST fallback; `FriendsSeen` cap 500 (`id` + `n:<nonce>`/`h:<digest>`), clock-skew `+-300s`, `Add`/`RequestAdd`/`Cancel`/`Remove`/`MoveToRelay`, `OwnDevices` | Inbox server, `AppSettings`, notes | Delivered events (`FilesOffered`, `ChatReceived`, `GifReceived`, `ReactionReceived`, `Waved`, `FriendRequested`, etc.) | Ignores stranger notes for friend-only kinds, drops replays, rejects unsafe/loopback server URLs in prod | `Friends.cs:529-782`, `FriendsService.cs:22-1109`, `RelayInboxTests.cs`, `SecurityRemediationTests.cs:522-660` |
| 12.3 | Friends / Invites | `FriendInvite` | `HOLM-XXXX-XXXX-XXXX-XXXX` (16 Crockford Base32, `O->0`, `I/L->1`), `PBKDF2-SHA256(code, "Holm friend invite v2", 600_000, 32)` -> `HKDF-Expand` `"topic"` (`holm-inv-<20>`), `"proof"` (32 hex), `"key"` (32B); `"hinv1 "` AES-GCM sealed card (`AAD=topic`); relay-only publish (`HOLM-SEC-028`), single-use + expiry + skew guards | Invite code, `FriendCode`, `expires` | Topic, proof, sealed `hinv1 ` card, `Friend` | Rejects retired 10-char/invalid codes, expired cards (`E < now`), backdated `dto.T` (`arrival > Expires+300` or `\|Sent-arrival\| > 600`), reused/revoked proofs | `FriendInvite.cs:18-159`, `FriendsService.cs:177-235,928-943`, `FriendInviteTests.cs` |
| 12.4 | Friends / Chat, Queue, Waves | `Chat`, `SendLater`, `Waves` | `ChatText` (<=1500 UTF-8 bytes, word/grapheme split), `ChatReaction` (1 grapheme, no ASCII alnum/space), `ChatGif` (HTTPS trusted GIPHY/Tenor CDN allowlist + `giphy.com/gifs/` rewrite), `ChatStore` (`chats.json`, cap 300/conv, time-sorted, dedup by `Id`, `0600`); `SendLater` (7d expiry, 15m/1h ping, 6h waiting); `WaveLimit` (30s/friend, 20/hr, 120s fresh) | Messages, reactions, URLs, queues, timestamps | `chats.json`, split chunks, cleaned URLs/emoji, schedule timers | Drops control chars, rejects untrusted GIF hosts/HTTP/IP/port/userinfo, starts empty on corrupt `chats.json`, handles backward clock jumps cleanly | `Chat.cs:17-303`, `SendLater.cs`, `Waves.cs`, `ChatTests.cs`, `WaveTests.cs` |
| 13 | Phone LAN Server | `PhoneShare` & `LanAddress` | Ephemeral HTTP/1.1 on LAN IPv4 (Wi-Fi w/ gateway preferred, skips VPN/virtual/APIPA), 16B b64url URL token (fixed-time check), max 16 clients / 4 per IP, 30m lifetime; `GET/HEAD` UI w/ strict CSP, `/f/i` download + single `Range` 206, `/v/i` inline preview; receive mode `/app.js`, `/ask` (1 at a time, IP-pinned session quota), `/u` (`Content-Length` required, no `Transfer-Encoding`, disk check, `SafeFileName` + `UniquePath`, deletes partial on drop) | Offered files or inbox dir, HTTP requests | HTTP responses, `ReceivedFiles`, `AllDelivered` | 400 bad HTTP, 403 unapproved/quota-exceeded/wrong-IP/retired session, 404 bad token/route, 405 bad method, 410 deleted source, 411 missing `Content-Length`/chunked, 416 bad `Range`, 507 low disk; drops 5th concurrent conn from same IP | `PhoneShare.cs:31-766`, `PhoneReceiveTests.cs`, `SecurityRemediationTests.cs:325-433` |
| 14 | Cloud Account & E2EE Sync | `AccountKeys`, `AccountVault`, `AccountService`, `AccountSync`, `FirebaseClient` | `NormalizeEmail` (trim+NFC+lower); `PBKDF2-SHA256(NFC(pw), "holm-account-v1:"+email, 600_000, 32)` -> `HKDF-Expand` `"holm sign-in"` (b64url 43c) & `"holm vault"` (32B); `"v1."` AES-GCM (`vault:<uid>` for 32B `dataKey`, `data:<uid>/<section>` for 5 sections); Firebase Auth+Firestore REST optimistic concurrency (`currentDocument.exists=false`/`updateTime`); 5-section merge + `account.json` (`0600`) | Email, password, `FirebaseClient`, `AppSettings`, `AchievementBook`, `FriendsService` | `AccountKeys`, sealed `"v1."` strings, merged state, `account.json` | Throws `CryptographicException` on wrong password/uid/section/tamper; retries write race up to 4x; signs out on `TOKEN_EXPIRED`/`INVALID_REFRESH_TOKEN`/`USER_NOT_FOUND`/`USER_DISABLED`; leaves data intact on network outage | `AccountVault.cs`, `AccountService.cs`, `AccountSync.cs`, `Firebase.cs`, `firestore.rules`, `AccountTests.cs` |
| 15 | Hardened GIFs | `holm-gif` (`GifInspector`, `GifDecoder`, `GifCache`, `GifPlayer`) | Safe block walker (`MaxSide=2048`, `MaxFrames=1000`, `MaxWork=120M` px); repairs truncated/over-limit GIFs at last `goodEnd` + `0x3B`; decoder caps `MaxFrames=120`, `MaxBytes=16 MiB`, `DelayMs(<=10 -> 100ms)`, disposal/RestorePrevious canvas tracking, premul box shrink; cache (HTTPS-only via `ChatGif.Clean` + SSRF-safe HTTP, `<=3` validated redirects, `MaxDownload=10 MiB`, 150 disk files / 24 decoded / 96 MiB RAM); player 25fps (`>=40ms`), pauses off-screen/inactive/unhovered | GIF bytes or HTTPS CDN URL | `GifInspector::Result`, `GifAnimation` frames/delays, cached `.gif` | Returns `None` on non-GIF, <13B, truncated GCT, `0` valid frames, `w/h==0` or `>2048`, bad LZW `codeSize` (`<1` or `>11`), >10 MiB download, unsafe redirect, 4xx/5xx | `Holm.App/Gifs.cs:27-646` |
| 16* | Key Wrapping Interop | `UnixIdentityPlatform` & `WindowsIdentityPlatform` | Unix: `secret.key` (32B `0600`, non-symlink in `0700` non-symlink dir), AES-256-GCM envelope `0x01 \|\| nonce[12] \|\| tag[16] \|\| ct` w/ `AAD = entropy`; Windows: DPAPI `CurrentUser`. Exact entropies: `"WinNotch friends key"` (PKCS#8 P-256), `"Holm account"` (refresh token & `dataKey`) | Data bytes, entropy bytes, folder | Wrapped envelope bytes / unwrapped plaintext | Throws on `<29` bytes, `version != 1`, missing/!=32B/symlink/broad-perm (`mode & 077 != 0`) `secret.key`, wrong entropy, or tampered bytes | `IIdentityPlatform.cs:21-166`, `WindowsIdentityPlatform.cs` |

---

## 2. Opaque-Box E2E Test Matrix (Tier 1 & Tier 2)

### Feature Area #10: `ShareCode`, `RelayLink`, `SecureChannel`

#### Tier 1 — Happy Path (6 tests)
1. **T1-10-01 (`ShareCode` round-trip & golden parity):** Generate 500 random 16B secrets, format as `WN-XXXXX-XXXXX-XXXXX-XXXXX-XXXXXX`, verify regex, extract with `TryFind` from noisy chat text in lowercase/mixed case, and verify exact match against all 3 `golden_crypto_vectors.json#share_code.cases` (`formatted_code`, `transfer_key_hex`, `relay_token_hex`).
2. **T1-10-02 (`ShareCode` key separation & determinism):** Assert `Key(s) != RelayToken(s)`, `len == 32`, deterministic across repeated calls, and distinct for distinct secrets.
3. **T1-10-03 (`RelayLink` loopback handshake & piping):** Spin up a mock TCP transit relay server on `127.0.0.1:<port>`, connect two `RelayLink` clients with the same 32B token, verify exact wire greeting `please relay <64-hex> for side <16-hex>\n`, return `ok\n` to both, and verify bidirectional byte piping.
4. **T1-10-04 (`RelayLink` IPv4-first address ordering & retry):** Host a dual-address mock (unreachable/refused IPv6 or dead port + live IPv4 loopback), verify `RelayLink` connects cleanly; test `ConnectWithRetryAsync` recovering after initial transient connection resets before deadline.
5. **T1-10-05 (`SecureChannel` bidirectional framing & max/empty frames):** Over a real TCP loopback pair (`initiator=true` vs `false`), exchange empty (`0B`), short UTF-8 (`"hello"`), and max-size (`1 MiB`) frames in both directions and verify exact plaintext recovery.
6. **T1-10-06 (`SecureChannel` golden C#-interop frame verification):** Feed `golden_crypto_vectors.json#secure_channel.frames` raw wire bytes into `SecureChannel` (`initiator=false` for dir=1 counter=0,1; `initiator=true` for dir=2 counter=0) and verify exact plaintext decryption; also verify `SendAsync` produces exact ciphertext+tag under fixed test nonce/vectors.

#### Tier 2 — Boundary / Corner / Negative (8 tests)
1. **T2-10-01 (`ShareCode` invalid inputs & >10k DoS guard):** Reject `null`, `""`, truncated groups, non-Base32 chars (`1`, `8`, `0`, `9`), adjacent alphanumeric characters (`XWN-...`, `...-UVWXYZ1`), and inputs `> 10_000` chars even when containing a valid `WN-...` code.
2. **T2-10-02 (`RelayLink` malformed token & protocol errors):** Reject token lengths `31` and `33`; against mock TCP server, verify error when server sends `error: overloaded\n`, closes stream before `\n`, or sends `> 200` bytes without `\n`.
3. **T2-10-03 (`SecureChannel` wrong key & 1-bit tamper detection):** Flip 1 bit in length prefix, ciphertext, and 16B GCM tag; also test wrong 32B key; assert decryption fails cleanly without returning partial bytes.
4. **T2-10-04 (`SecureChannel` replay & reflection attack rejection):** Replay an already-decrypted valid frame in the same stream -> rejected (counter mismatch); feed initiator's outbound frame (`dir=1`) back into an initiator receiver (expecting `dir=2`) -> rejected.
5. **T2-10-05 (`SecureChannel` out-of-range length prefix allocation guard):** Feed `0x7F 0xFF 0xFF 0xFF` (`2 GiB`) and `0x00 0x00 0x00 0x0F` (`15 < TagSize`) and `0x00 0x10 0x00 0x11` (`MaxPlaintext + 16 + 1`) -> must fail immediately with framing error before allocating large buffers.
6. **T2-10-06 (`SecureChannel` oversize plaintext & wrong key length):** Reject constructor key lengths `0`, `31`, `33`; reject `SendAsync` plaintext of `MaxPlaintext + 1` (`1_048_577` bytes).
7. **T2-10-07 (`SecureChannel` concurrent send serialization):** Spawn 64 concurrent `SendAsync` tasks on one `SecureChannel` to a concurrent reader; verify all 64 frames arrive intact without nonce collision or interleaved framing (`HOLM-SEC-031`).
8. **T2-10-08 (`SecureChannel` EOF & truncated frame):** Close stream mid-header (2 bytes) or mid-body -> receiver returns clean EOF/IO error without panic.

---

### Feature Area #11: `NearbyService`, `FileTransfer`, `ScreenStream`

#### Tier 1 — Happy Path (6 tests)
1. **T1-11-01 (`NearbyService` UDP discovery & `bye` removal):** Start two `NearbyService` instances on loopback with `extra_targets`, verify mutual discovery (`query`/`hello`), self-exclusion, and immediate removal when `Stop()` broadcasts `bye`.
2. **T1-11-02 (`NearbyService` golden P-256 `DeriveKeyFromHash` & 6-digit SAS parity):** Using `golden_crypto_vectors.json#nearby_service` (`initiator_spki`, `responder_spki`, `ecdh_zx`, `transcript_sha256`, `shared_key`, `sas_code`), verify exact 32B shared key (`SHA256("WinNotch LAN v1" || Z_x || transcript)`) and exact 6-digit SAS (`671038`), plus live TCP handshake between two peers verifying matching `VerificationCode`.
3. **T1-11-03 (`FileTransfer` multi-file + empty-file + progress + `UniquePath`):** Over a loopback `SecureChannel`, transfer a 300 KB multi-chunk binary file + 0-byte file, verify `ShareOffer` metadata, `progress` reaching `1.0`, identical bytes on disk, collision renaming (`notes (1).txt`), and `:Zone.Identifier` ADS on Windows (absent on Linux).
4. **T1-11-04 (`FileTransfer` beamed text (`IsText`) & decline flow):** Send 1 small UTF-8 file with `text=true` -> receiver sees `offer.IsText == true` and routes to clipboard dir; send decline (`Answer=[2,0]`) -> sender returns `false` and target folder remains empty.
5. **T1-11-05 (`FileTransfer` delayed decision & uncancellable read parity):** Receiver waits 1500ms before accepting while underlying stream ignores read cancellation -> transfer completes without deadlock.
6. **T1-11-06 (`ScreenStream` paced & unpaced streaming + `NextQuality` + `FitWithin`):** Connect viewer (`Watch`+`Receipts`), host sends `Paced`, 2 distinct JPEG frames, 1 identical frame after `AliveEvery` -> viewer receives frames, sends `Ack`, receives `Alive` (`'K'`) and `End` (`'E'`), and `NextQuality`/`FitWithin` match `golden_crypto_vectors.json#screen_stream`.

#### Tier 2 — Boundary / Corner / Negative (9 tests)
1. **T2-11-01 (`NearbyService` source IP pinning, oversized/invalid UDP & port):** For an active peer ID discovered from `127.0.0.1`, send forged `hello` and `bye` UDP packets from `127.0.0.2` -> peer IP and presence must NOT be overwritten/removed (`HOLM-SEC-002`); also send `>2048B` UDP, `V=2`, `App="Other"`, and `Port=0`/`65536` -> ignored.
2. **T2-11-02 (`NearbyService` malformed / wrong-curve SPKI rejection):** During TCP key exchange, send `golden_crypto_vectors.json#nearby_service.malformed_spki` (`secp256k1`, P-256 + trailing `0x00`, truncated SPKI, length `<32`, length `>512`) -> handshake aborts with error (`HOLM-SEC-032`).
3. **T2-11-03 (`NearbyService` single incoming transfer slot):** Hold one incoming transfer open; connect a second sender -> second connection is dropped/hung up on cleanly.
4. **T2-11-04 (`FileTransfer` zip-slip, bidi-override, reserved names & length cap):** Verify `SafeFileName` against all `golden_crypto_vectors.json#file_transfer.safe_file_name` entries (`..\..\evil.txt`, `CON`, `nul.txt`, `\u202E`, 400-char `.pdf`), and verify malicious wire offer with `..\..\Windows\evil.exe` writes only `<target>/evil.exe`.
5. **T2-11-05 (`FileTransfer` int64 overflow, >100 GiB, >1000 files, negative size, oversized Text):** Send raw offers with `[long.MaxValue-10, 100]` (`HOLM-SEC-019`), `[MaxTotalBytes, 1]`, `1001` files, `Size=-1`, and `SendAsync(..., text=true)` with 2 files or `MaxTextBytes+1` -> rejected before `decide` callback or disk write.
6. **T2-11-06 (`FileTransfer` more data than offered, mid-transfer drop & sender cancel):** Send `Data` exceeding offered `Size`, drop connection mid-file, and cancel sender during receiver prompt -> partial file is deleted in all cases, leaving target dir clean.
7. **T2-11-07 (`FileTransfer` offer/data timeouts & low disk space):** Verify `OfferTimeout` (10s or configurable test timeout) when sender sends nothing; verify receiver declines with `[2,0]` and throws `IOException` when available free space `<= total + 50 MiB`.
8. **T2-11-08 (`ScreenStream` silent viewer drop & viewer silence timeout):** Host drops paced viewer whose `Ack` is overdue past `ReceiptPatience`, setting `AnyReady=true`; viewer returns `false` if host goes silent past `Silence` without `'F'`/`'K'`/`'E'`.
9. **T2-11-09 (`ScreenStream` oversized JPEG frame):** `FrameMessage` rejects JPEG `>= MaxPlaintext` (`1_048_576` bytes, since `1 + jpeg.len > MaxPlaintext`).

---

### Feature Area #12: `Friends`, `FriendInvite`, `Chat`, `SendLater`, `Waves`

#### Tier 1 — Happy Path (7 tests)
1. **T1-12-01 (`FriendIdentity` & `FriendNotes` golden C#-interop):** Verify `golden_crypto_vectors.json#friends` (`InboxFor("o"*43)`, Alice/Bob `read_token_v2`, `topic_v2`, `read_token_v1_for_legacy_topic`, `friend_code` `WNF1.`, `shared_key`, and `FriendNotes::Open` on `wnf1` wire text).
2. **T1-12-02 (`FriendInvite` Crockford normalization, 600k PBKDF2 & sealed card parity):** Verify `Find`/`FindInMessage` (`I`/`L`->`1`, `O`->`0`), `golden_crypto_vectors.json#friends.friend_invite` (`stretched_prk`, `topic`, `proof`, `key`, `Open` on `hinv1` wire text), and round-trip `Seal`/`Open` preserving custom `Server`.
3. **T1-12-03 (`FriendInbox` & `FriendsService` relay migration + ntfy fallback):** Against mock `FakeInboxServer` (HTTP POST, chunked `/json`, WebSocket `/ws` with `X-Holm-Read-Token`), verify `MoveToRelay` reintroduces existing friends with updated `WNF1.` card, continues receiving on both old ntfy & relay, and falls back to ntfy when relay POST returns `503` (while non-relay ntfy `429` fails without falling back to relay).
4. **T1-12-04 (`FriendsService` friend request, resend, restart survival, cancel & invite auto-accept):** Send request -> timeout -> resend preserves same `RequestId` -> reload `AppSettings` -> accept adds both sides -> cancel removes pending/added friend; invite request with valid proof auto-accepts once and consumes invite.
5. **T1-12-05 (`ChatText`, `ChatReaction`, `ChatGif` & `ChatStore`):** Verify `1500`-byte max note fits `<4096` sealed wire chars, `Split` preserves word boundaries and multi-codepoint emoji graphemes, `ChatGif::FromTyped` rewrites `giphy.com/gifs/...`, `ChatStore` sorts out-of-order timestamps, deduplicates `Id`, caps at `300`, persists `chats.json` (`0600`) with `ChatState` string enum, and updates unread/reactions.
6. **T1-12-06 (`SendLater` & `Waves` schedules & rate limits):** Verify `SendLater` `AskEvery` (`15m` <2h, `1h` >=2h), `NoteDue` (`6h`), `Expired` (`7d`), and `WaveLimit` (`30s`/friend, `20`/hr).
7. **T1-12-07 (`OwnDevices` multi-PC coordination):** Seal `Device` (`Query=true`) and `Files` (`Device`, `ForDevice`) notes under own identity; verify `OwnDevices` tracks active devices (10m freshness), replaces old ID for same name, ignores own `DeviceId`, and ignores notes addressed to a different `ForDevice`.

#### Tier 2 — Boundary / Corner / Negative (10 tests)
1. **T2-12-01 (`FriendIdentity` malformed cards, unsafe URLs & non-P256 SPKI):** Reject `WNF1.` cards with `http://`, private/CGNAT/link-local/ULA IPs, userinfo, query, fragment, `.local`/`.internal`, invalid topic chars, >10k text, and `secp256k1`/P-384/P-521/trailing-byte SPKI (`HOLM-SEC-011`, `HOLM-SEC-032`).
2. **T2-12-02 (`FriendNotes` tampering, cross-topic AAD mismatch, sender spoofing & unknown kinds):** Modify 1 byte in ciphertext/tag, open note under wrong recipient topic, embed mismatched `Code` key (`card.Key != senderKey`) in `added`/`request`/`cancel-request`, or seal unknown kind `"hologram"` or legacy `"phone"` -> `Open` returns `None`.
3. **T2-12-03 (`FriendsService` replay protection across servers & restarts):** Replay exact same sealed `wnf1` note with a fresh server event `id` (both with `J` nonce and legacy without `J`) -> ignored via `FriendsSeen` (capped at 500 entries) (`HOLM-SEC-006`).
4. **T2-12-04 (`FriendInvite` single-use, revocation, expiry & backdated `dto.T` bypass attempt):** After 1 redemption or `RevokeInvite`, second request with same proof falls back to manual `FriendRequested`; request carrying backdated `dto.T` on an expired invite (`arrival > Expires + 300` or `|Sent - arrival| > 600`) fails auto-accept (`HOLM-SEC-006`, `HOLM-SEC-028`); `PublishInviteAsync` posts only to `RelayServer`, never `ntfy.sh`.
5. **T2-12-05 (`FriendsService` stranger isolation & stale presence/files):** Non-friends cannot trigger `FilesOffered`, `StreamOffered`, `Ping`/`Here`, `Waiting`, `Waved`, `ChatReceived`, `ReactionReceived`, `ProfileReceived`, or `RemovedYou`; stale `Files` (`>15s`), `Ping`/`Here` (`>30s`), `Wave` (`>120s`), `Stream` (`>60s`) or timestamps outside `+-300s` clock skew are ignored.
6. **T2-12-06 (`FriendInbox` oversized WebSocket message & untrusted server URL):** WebSocket frame >64 KiB aborts cleanly; `FriendsService` startup resets unsafe/loopback `FriendsServer` (in prod mode) back to relay.
7. **T2-12-07 (`ChatText`, `ChatReaction`, `ChatGif` rejection boundaries):** Reject `ChatText >1500` UTF-8 bytes or control-only strings; reject bad `Guid` `MessageId`; reject multi-grapheme/ASCII-letter/whitespace `ChatReaction`; reject HTTP, non-default port, userinfo, IP literal, `localhost`, `file://`, and lookalike `media.giphy.com.evil.example` in `ChatGif` (`HOLM-SEC-008`).
8. **T2-12-08 (`ChatStore` corrupt `chats.json` recovery):** Corrupt JSON in `chats.json` initializes empty store without panic.
9. **T2-12-09 (`FriendProfile` oversized/non-image picture & control chars):** Reject `>1500B` or non-JPEG/PNG picture bytes in `Profile` note while preserving valid text fields.
10. **T2-12-10 (`WaveLimit` backward clock jump):** Advancing then setting clock backwards by 10 minutes does not permanently wedge `WaveLimit::Allow`.

---

### Feature Area #13: `PhoneShare` LAN HTTP Server

#### Tier 1 — Happy Path (6 tests)
1. **T1-13-01 (`PhoneShare::Start` file offering UI, download & `AllDelivered`):** Start offering 2 files (including non-ASCII `Fotosä.zip` and `.jpg` viewable), verify `GET /<token>/` HTML + CSP headers + `Open`/`Download` links, `GET /<token>/f/0` full download + `Content-Disposition` UTF-8 RFC 5987 parity, and `AllDelivered == true`.
2. **T1-13-02 (`PhoneShare` HTTP `Range` 206 partial content & `HEAD`):** Request `bytes=0-99`, `bytes=100-`, `bytes=-500`, and `HEAD /<token>/f/0`; verify `206 Partial Content`, `Content-Range`, exact byte slice, and `HEAD` returning headers with empty body.
3. **T1-13-03 (`PhoneShare` inline view `/v/i` MIME mapping):** Request `/<token>/v/i` for `.jpg`, `.mp4`, `.pdf`, `.txt`, and non-viewable `.bin` -> returns inline MIME types for viewable and `application/octet-stream` for `.bin`.
4. **T1-13-04 (`PhoneShare::StartReceiving` two-step `/ask` + `/u` multi-file upload & collision):** Serve `/<token>/` + `/<token>/app.js`; `POST /ask` with `count=2`, `size=total`, valid `User-Agent`; upload 2 files with identical name -> saved intact without overwriting (`(1)` suffix), `Received` event fires, `ReceivedFiles` updated.
5. **T1-13-05 (`PhoneShare::DeviceName` User-Agent parsing):** Verify iPhone, iPad, Android phone (model & `"K"` generic), Android tablet, Mac, Windows PC, Linux, and `null` UA strings.
6. **T1-13-06 (`LanAddress::Pick` adapter selection):** Given mock interface list (VPN/Docker/Hyper-V/Tailscale/APIPA/no-gateway/Ethernet/Wi-Fi), verify Wi-Fi with gateway is preferred over Ethernet, and Ethernet with gateway is picked if no Wi-Fi exists.

#### Tier 2 — Boundary / Corner / Negative (9 tests)
1. **T2-13-01 (`PhoneShare` secret token & wrong-mode routes):** Request `/wrongtoken/`, `/<token>/u` on send-only instance, `/<token>/f/99`, or unknown path -> `404 Not Found`; non-GET/HEAD/POST -> `405 Method Not Allowed`; malformed HTTP/0.9 line -> `400 Bad Request`.
2. **T2-13-02 (`PhoneShare` upload before `/ask` or when `Ask == null` or declined):** `POST /u` without prior `/ask` -> `403` and nothing written; `Ask == null` -> `403`; `Ask` returning `false` -> `403` and cached (not asked twice for same session).
3. **T2-13-03 (`PhoneShare` session file-count & byte quota enforcement + retirement):** Approve `count=1, size=10`: `11B` upload -> `403`, `10B` upload -> `200`, extra `1B` upload -> `403`, subsequent `/ask` on retired session -> `403`. Also test 2-file split (`7+4` rejected, `7+3` accepted, 3rd rejected) (`HOLM-SEC-009`).
4. **T2-13-04 (`PhoneShare` session IP pinning):** Approve session from `127.0.0.1`, attempt `POST /u` or `POST /ask` with same `X-Session` from `127.0.0.2` -> `403 Forbidden` and zero files saved (`HOLM-SEC-009`).
5. **T2-13-05 (`PhoneShare` per-IP concurrent connection cap `MaxClientsPerIp = 4`):** Hold 4 open TCP sockets from `127.0.0.1`; 5th socket from `127.0.0.1` is closed without HTTP response, while `127.0.0.2` still gets `200 OK` (`HOLM-SEC-029`).
6. **T2-13-06 (`PhoneShare` `Transfer-Encoding: chunked` / missing `Content-Length` / invalid `Range`):** Send `POST /u` with `Transfer-Encoding: chunked` or no `Content-Length` -> `411 Length Required`; send `Range: bytes=0-1,2-3`, `bytes=1000-1001` on 1000B file, or `bytes=-0` -> `416 Range Not Satisfiable`.
7. **T2-13-07 (`PhoneShare` filename path-traversal & partial cut-off cleanup):** Upload `X-Name: ../../evil.txt` -> saved strictly inside inbox as `evil.txt`; drop TCP socket after 5KB of 100KB `Content-Length` -> partial file deleted from inbox and absent from `ReceivedFiles`.
8. **T2-13-08 (`PhoneShare` deleted offered file & `MaxSessions=32` cap):** Delete an offered file before download -> `410 Gone`; open 32 distinct sessions -> 33rd `/ask` gets `403`.
9. **T2-13-09 (`PhoneShare` oversized HTTP header >16 KB & short `X-Session`):** Send `>16 KB` headers without `\r\n\r\n` -> connection closed; `X-Session` <16 chars or invalid chars -> `403`.

---

### Feature Area #14: `AccountVault`, `AccountSync`, `FirebaseClient`

#### Tier 1 — Happy Path (6 tests)
1. **T1-14-01 (`AccountKeys` & `AccountVault` golden C#-interop):** Verify `golden_crypto_vectors.json#account`: `NormalizeEmail("  Léna@Example.COM ")`, NFD vs NFC password equivalence (`"Ba\u0308r-Passwort-123"` == `"B\u00e4r-Passwort-123"`), `master_key`, `sign_in_secret`, `vault_key`, `UnwrapDataKey` (`vault:<uid>`), and `OpenSection` (`data:<uid>/profile`).
2. **T1-14-02 (Mock Firebase full lifecycle: SignUp, SignIn, Refresh, Sync, Delete):** Against a local mock Firebase Auth+Firestore HTTP server, test `SignUpAsync` -> `vault` write (`currentDocument.exists=false`), second PC `SignInAsync` -> decrypts all 5 sections (`identity`, `friends`, `profile`, `settings`, `achievements`), token refresh via `RefreshAsync`, and `DeleteAsync` deleting all 5 sections + user doc + auth account + `account.json`.
3. **T1-14-03 (`account.json` & `UnixIdentityPlatform` persistence across restart):** Verify `account.json` written with `0600` perms wrapping `RefreshToken` and `DataKey` using entropy `"Holm account"` (`0x01 || nonce[12] || tag[16] || ct`), reloaded on restart, and syncing cleanly.
4. **T1-14-04 (`SettingsSync` & `ProfileSync` LWW + deterministic tie-break + local exclusions):** Verify new PC adopts remote, newer stamp wins, equal-millisecond tie resolves deterministically across both PCs, `Ai == "custom"` is never overwritten/taken, and device-local fields (`Monitor`, `NotchPosition`, `NoteText`, `ReminderList`, `FriendsKey`, `GifSearchKey`, `SendQueue`, etc.) are excluded from `SettingsSync::Names` (66 properties).
5. **T1-14-05 (`AchievementsSync` & `FriendsSync` merge):** Verify max counters, min unlock timestamps, max `StreakDay`, and `FriendsSync` add/remove/re-add timestamps across two PCs.
6. **T1-14-06 (`IdentitySync` state machine & optimistic concurrency retry):** Exercise all `IdentitySync::Decide` branches (`Nothing`, `Upload`, `Adopt`, `Ask`), plus mock Firestore returning `412 FAILED_PRECONDITION` once so `SyncAsync` retries and converges.

#### Tier 2 — Boundary / Corner / Negative (8 tests)
1. **T2-14-01 (`AccountVault` wrong password, cross-UID, cross-section & 1-bit tamper):** Verify `UnwrapDataKey` fails with wrong password or different `uid`; verify `OpenSection` fails when swapped between `profile` and `settings`, swapped between `uid-1` and `uid-2`, or 1-bit flipped in nonce/tag/ciphertext; reject invalid prefix or `<28` decoded bytes.
2. **T2-14-02 (`AccountVault` Firestore rule constraints parity):** Assert sealed `vault` stays `<= 200` chars and matches `^v1\.[A-Za-z0-9_-]+$`, and section `data` matches `^v1\.[A-Za-z0-9_-]+$` (`<= 900_000` chars).
3. **T2-14-03 (`FirebaseClient` auth/Firestore error code parsing & `IsWrongLogin`):** Test `EMAIL_EXISTS`, `INVALID_LOGIN_CREDENTIALS`, `WEAK_PASSWORD : ...`, `TOO_MANY_ATTEMPTS_TRY_LATER`, `FAILED_PRECONDITION`, `NOT_FOUND` (404 -> `null` on `GetAsync`), and `4` consecutive `FAILED_PRECONDITION` retries failing cleanly.
4. **T2-14-04 (`AccountService` fatal session errors force sign-out; network errors preserve session):** On `TOKEN_EXPIRED`, `INVALID_REFRESH_TOKEN`, `USER_NOT_FOUND`, `USER_DISABLED`, verify `AccountService` deletes `account.json` and signs out; on connection failure, verify `SignedIn` stays `true` with `Problem` populated.
5. **T2-14-05 (`AccountService` corrupt `account.json` & symlink/perm `secret.key` rejection):** Corrupt `account.json` falls back to signed-out cleanly; `UnixIdentityPlatform` rejects missing `secret.key` on `Unprotect`, wrong length (!=32B), symlinked `secret.key`/parent dir, or `mode & 077 != 0` (`0644`/`0640`).
6. **T2-14-06 (`AccountService` key-wrapping wrong entropy & version mismatch):** Attempting to `Unprotect` `FriendsKey` (`"WinNotch friends key"`) with `"Holm account"`, or envelope with version byte `0x02` or length `<29` bytes, fails with crypto error.
7. **T2-14-07 (`AccountSync` `LocalFingerprint` ignores non-synced churn):** Changing `FriendsSince` / `NotchPosition` does not trigger debounced sync, while changing a synced setting (`ClockStyle`) does.
8. **T2-14-08 (`FriendsSync` garbage remote entries & >1yr expired removals):** Skip remote friends missing `Key` or `Topic`; prune `Removed` entries older than 365 days.

---

### Feature Area #15: `holm-gif` Hardened GIF Handling

#### Tier 1 — Happy Path (6 tests)
1. **T1-15-01 (`GifInspector` & `GifDecoder` golden valid GIF87a & GIF89a):** Decode `golden_crypto_vectors.json#gif.valid` (`gif87a_1x1`, `gif89a_2frame_animated`), verifying exact dimensions (`1x1`), frame counts (`1`, `2`), and browser-floor frame delays (`100ms` for `0cs`, `50ms` for `5cs`).
2. **T1-15-02 (`GifInspector` truncated frame recovery):** Feed `truncated_frame2_repairs_to_frame1` -> `GifInspector` repairs to `1` frame with trailing `0x3B`, and `GifDecoder` decodes frame 1 cleanly.
3. **T1-15-03 (`GifDecoder` downscaling & `MaxFrames` / `MaxBytes` frame stepping):** Decode a `640x480` multi-frame GIF with `max_side=320` -> output is `320x240`; verify `Step(count, max)` subsamples >120 frames down to `<= 120` frames while accumulating skipped frame delays.
4. **T1-15-04 (`GifDecoder` frame disposal & `RestorePrevious`):** Decode a multi-frame GIF using disposal `2` (restore background) and disposal `3` (`RestorePrevious` / `RequiredFrame < i - 1`), verifying correct composited RGBA/BGRA output.
5. **T1-15-05 (`GifCache` HTTPS fetch, disk cache & bounded eviction):** Against mock HTTPS/loopback-test CDN server, fetch valid GIF, verify disk cache `<Diag.Folder>/gifs/<sha256[..32]>.gif` (`0600`), verify cache hit avoids network, and verify `KeepFiles=150` / `KeepDecoded=24` / `ReleaseDecoded()` eviction.
6. **T1-15-06 (`GifPlayer` 25 fps cap & visibility/window/hover gating):** Verify frame timer interval is clamped to `>= 40ms` even for `10ms`/`50ms` decoder delays, and playback pauses when detached, hidden, window deactivated, or pointer not hovering (`hoverOnly=true`).

#### Tier 2 — Boundary / Corner / Negative (9 tests)
1. **T2-15-01 (`GifInspector` canvas >2048px & 0px rejection):** Feed `oversized_canvas_2049px` and `0x0` with no valid frame rects -> `Check` returns `None` (`Decode` returns `None`).
2. **T2-15-02 (`GifInspector` >1000-frame & 120M pixel work bomb cap):** Feed `over_1000_frames_caps_at_1000` (1005 frames) -> capped at `1000` frames by inspector and `<=120` by decoder; feed `pixel_work_bomb_2048x2048x35_caps_at_29_frames` -> capped at `29` frames (`29 * 2048 * 2048 >= 120_000_000`) and decoded safely within `MaxBytes = 16 MiB`.
3. **T2-15-03 (`GifInspector` invalid LZW codeSize, bad block & truncated GCT):** Feed `bad_lzw_codesize_12`, `unknown_block_0x99`, `truncated_global_color_table`, `png_header_not_gif`, and empty bytes -> all return `None` with zero panics or native crashes.
4. **T2-15-04 (`GifInspector` zero-dimension LSD fallback to frame bounds):** Feed a GIF with `LSD width=0, height=0` and a valid `16x16` frame at `(0,0)` -> `GifInspector` infers `width=16, height=16` (`<= MaxSide`).
5. **T2-15-05 (`GifCache` >10 MiB download rejection, Content-Length & streaming cap):** Serve a `10 MiB + 1` GIF (both with `Content-Length` header and without `Content-Length` via chunked stream) -> aborted and nothing written to disk cache.
6. **T2-15-06 (`GifCache` redirect SSRF & hop limit):** Redirect to `http://...`, `https://127.0.0.1/...`, `https://evil.example/...`, or `4` consecutive valid CDN hops (`> MaxRedirects=3`) -> rejected cleanly.
7. **T2-15-07 (`GifCache` non-GIF content-smuggling & corrupt cached file cleanup):** Server returns `200 OK` with PNG/HTML bytes -> rejected before caching; pre-seeded corrupt file at `<gifs>/<hash>.gif` -> deleted and re-fetched/rejected.
8. **T2-15-08 (`GifSearch` GIPHY JSON parsing & key precedence):** Verify `GifSearch::Key` prefers `settings.GifSearchKey` over `BuiltInKey`, and `Parse` filters out untrusted CDN URLs via `ChatGif::Clean`.
9. **T2-15-09 (`GifDecoder` sub-block truncated mid-stream or codeSize=0):** Feed image descriptor with `codeSize=0` or truncated sub-block length byte -> `GifInspector` drops incomplete frame (`None` if frame 0).

---

## 3. Edge Cases Table

| # | Feature | Input | Observed C# Behavior |
|---|---|---|---|
| 1 | `ShareCode.TryFind` | `WN-...` in 10,001-char string | Returns `false` (`text.Length > 10_000`) |
| 2 | `SecureChannel.SendAsync` | `0`-byte plaintext | Valid frame: `4B BE (16)` + `0B ct` + `16B tag` |
| 3 | `NearbyService` | `DeriveKeyFromHash` vs HKDF | Computes `SHA256("WinNotch LAN v1" \|\| Z_x \|\| transcript)`, **NOT** HKDF |
| 4 | `NearbyService` | Active peer ID announces from new IP | Ignored for 3 minutes (`HOLM-SEC-002`), including `"bye"` |
| 5 | `FileTransfer` | `Offer` with `Text:true` and 2 files | `ParseOffer` clears `IsText = false` (only 1 file `<=1 MiB` is text) |
| 6 | `FriendNotes` | `NoteJson` serialization | `UnsafeRelaxedJsonEscaping` WITHOUT `WhenWritingNull` (`null` fields emitted) |
| 7 | `FriendIdentity` | Legacy custom `wnf-` topic | Uses v1 read token `HMAC(D, "Holm relay read v1\0" + topic)` |
| 8 | `FriendInvite` | `HKDF.Expand` after PBKDF2 | `stretched` IS the PRK (`HKDF.Expand` only — **NO** `HKDF.Extract` step) |
| 9 | `AccountKeys` | `password` / `email` Unicode | Both normalized `FormC` (NFC) before UTF-8 PBKDF2 |
| 10 | `PhoneShare` | `X-Count: 0` on `/ask` | `approvedCount = Math.Max(1, count)` -> approves `1` file up to `X-Size` bytes |
| 11 | `GifInspector` | `frames == 1000` (exact cap) | Exits loop with `clean = false`, re-copies `0..goodEnd` + `0x3B` |
| 12 | `GifDecoder` | `DelayMs(0)` or `DelayMs(10)` | Returns `100ms`; `GifPlayer` enforces `>= 40ms` floor |

---

## 4. Assessment: Standalone C# Reference Vector Verification Test in `Holm.Tests`

**Recommendation:** **YES — strongly recommended for Phase B** (after repo writes are unlocked, as `Holm.Tests/GoldenVectorParityTests.cs`).

### Why It Helps
1. **Continuous Dual-OS Parity in GitHub Actions:** Local host lacks `dotnet`, so C# runs in `.github/workflows/cross-platform.yml` on `windows-latest` and `ubuntu-latest`. Having `Holm.Tests/GoldenVectorParityTests.cs` load `crates/holm-tests/vectors/golden_crypto_vectors.json` guarantees the C# implementation and Rust `holm-tests` assert **identical** bytes on every CI push.
2. **Validates Non-Trivial .NET Primitives Directly:** Confirms exact parity for `.NET`-specific behaviors (`ECDiffieHellman.DeriveKeyFromHash`, `System.Text.Json` default vs `UnsafeRelaxedJsonEscaping` encoding, `HKDF.DeriveKey` vs `HKDF.Expand`, `Rfc2898DeriveBytes.Pbkdf2` NFC handling) against our Python/OpenSSL-derived golden vectors on real .NET 10 Windows & Linux runtimes.

### Exact Design Notes for Phase B
- **Location:** `Holm.Tests/GoldenVectorParityTests.cs` (auto-discovered by xUnit; does **not** carry `Category=Online` or `Category=Local`, so it runs in default CI on both Windows and Linux).
- **Fixture Lookup:** Walk up from `AppContext.BaseDirectory` to repo root and read `crates/holm-tests/vectors/golden_crypto_vectors.json` (no extra `.csproj` copy rules needed, or skip/fail loudly if missing).
- **Accessible APIs (already `public` or `InternalsVisibleTo("Holm.Tests")`):**
  - `ShareCode.Format`, `ShareCode.TryFind`, `ShareCode.Key`, `ShareCode.RelayToken`
  - `SecureChannel.ReceiveAsync` over `MemoryStream(wire_frame_hex)`
  - `ECDiffieHellman.ImportPkcs8PrivateKey` + `SecurityGuards.ImportP256PublicKey` + `DeriveKeyFromHash` (`"WinNotch LAN v1"`, `transcript`) + `NearbyService.ComputeSas`
  - `FriendIdentity` (`InboxFor`, `RelayReadToken` v2 & v1, `FriendCode`, `ParseFriendCode`), `FriendNotes.Open` (`wnf1`), `FriendInvite` (`Find`, `Topic`, `Proof`, `Open` on `hinv1`)
  - `AccountKeys.NormalizeEmail`, `AccountKeys.Derive` (`SignInSecret`), `AccountVault.UnwrapDataKey`, `AccountVault.OpenSection`
  - `UnixIdentityPlatform` (`Unprotect` against a temp `0700`/`0600` folder containing `secret.key`, verifying both `"WinNotch friends key"` and `"Holm account"` envelopes — note `UnixIdentityPlatform.ReadVerifiedKey` only checks `UnixFileMode` when `!OperatingSystem.IsWindows()`, so this test passes on **both** Windows and Linux CI!)
  - `FileTransfer.SafeFileName`, `StreamProtocol.NextQuality`, `PhoneShare.TryParseRange`, `PhoneShare.Disposition`
- **Scope Boundary:** Leave `GifInspector` out of `Holm.Tests` unless `Holm.Tests` later references `Holm.App` (currently `Holm.Tests` intentionally avoids Avalonia UI dependencies; `holm-gif` validates against `golden_crypto_vectors.json#gif` directly in Rust). Similarly, `WindowsIdentityPlatform` DPAPI is user/machine-bound and non-deterministic, so Windows CI tests DPAPI round-trip with the exact entropy strings `"WinNotch friends key"` and `"Holm account"` rather than fixed ciphertext bytes.
