# Design: cryptography (`holm-crypto`)

Every key, secret and counter of Holm, its life, and the few functions that make, seal, open and compare them. Binding:
`docs/design/README.md` sections 3 and 5, `docs/architecture.md` 2.1, 7.5, 7.7, 8.4 to 8.6, `docs/open-decisions.md`
questions 13, 17 and 19, and the contracts `formats-basics.md`, `formats-identity.md`, `formats-notes.md`,
`formats-channel.md`, `formats-streams.md`, `formats-files.md`, `formats-account.md`, `formats-neighbours.md`. Every byte
layout, label and vector is in those contracts and is not repeated here; this document says which function makes it, in
which order the checks run, what state is kept and what happens when a step fails. Guesses are marked *proposal*.

**Conflicts for the planner**

1. **Identity messages are not in `events-and-effects.md`.** The identity is the part `Identity` of `storage.md` (area
   `Data`), so loading and retrying use `Disk::Load(Identity)`, `Disk::Retry(Identity)`, `DiskEvent::Loaded` and
   `DiskEvent::LoadFailed`. The job answers are named by the owning documents (`friends.md`, `account-sync.md`, `hub.md`,
   section *Inputs and outputs*); `events-and-effects.md` does not copy them.
2. **Who owns the replacement of an identity.** `formats-identity.md` section 9 points to this document (A.7); the table of
   `README.md` section 3 gives CRY-004 to this document; `storage.md` S6/S7 gives the file side to SET-014. This document
   designs the decision and the order of writes (step A.7) and leaves the byte copy and set-aside names to `storage.md` S6.
3. **A new identity and an old sealed chat file.** `architecture.md` 7.7 says "the old chat file is kept until the new one has
   been read back", which fits the case where the old key is known (account adoption, CRY-005). When the old key cannot be
   opened (CRY-004), `chats.json` cannot be sealed again at all: it is kept as its set-aside copy and an empty history is
   begun (A.7 step 4). `architecture.md` 7.7 needs to name both cases.
4. **GIF cache seal.** `storage.md` conflict 4 and S8 fix the layout `HMG1` + LF and leave the key to this document. D.4
   lays it down. It is new Holm's own format; old Holm reads such a file as "not a GIF" and fetches again
   (`formats-files.md` 10.2). `formats-files.md` 10.2 is to record it.
5. **CRY-027 has two homes.** This document owns CRY-027, but the cleaning is not cryptography and `architecture.md` 8.5 puts
   `CleanText` into `holm-base`. Part H lays down the rule; the code is in `holm-base`. The planner may move the ownership
   to `widgets-and-text.md` or `friends.md`.
6. **Functions here for features owned elsewhere.** `architecture.md` 2.1 lets only `holm-crypto` call the library, so TOTP
   (`tools-outside.md`, TLB-021, HMAC-SHA-1), the Cursor sign-in (`ai-usage.md`, AES-128-CBC), the settings password hash
   (`hub.md`, CRY-030) and the update signature (`update.md`, CRY-033) are functions here, while their features and every
   rule around them (lockout, consent, algorithm choice) belong to those documents.
7. **Calls across the crate edges.** Several callers have no direct edge to `holm-crypto` (`architecture.md` 2.1). *The
   parts*, **Who calls across the crate edges**, settles it without a new edge; `crates.md` (its conflict 2) is to record it.
8. **`aws-lc-rs` has not been built yet** (`architecture.md` 10: the GNU toolchain fails at `getrandom`). The first vector
   run decides the library (*Tests*, library results).
9. **CRY-004 page text.** The chapter says what the message must contain, not its words. The words belong to `friends.md`
   and `first-start.md`; `storage.md` S6 has the line "Your friends and chats can't be opened on this computer right now.".
   The texts of A.3 and A.7 failures are *proposals* and need entries in `open-decisions.md`.
10. **Who seals `chats.json`.** `architecture.md` 4.2 step 5 has a job encrypt it. Here the disk thread seals and opens it,
    as `chat.md` B3 and `storage.md` S5 do: it needs the key anyway to read the helper file back. `architecture.md` 4.2 is to
    follow.

## Purpose

Every secret Holm keeps or exchanges is made, sealed, opened and compared here and nowhere else, so that friends, chats,
Beam, streams, calls, the account and the authenticator work with old Holm unchanged and stay unreadable to anyone in
between. The user keeps one friend identity across the switch from old Holm, on Windows and on Linux, and never loses it
or the chat history to a silent replacement. Every input from outside that carries a key, a code or sealed bytes is checked
before use, and a bad one is dropped without harming the good ones.

## Features

| ID | Where it is explained |
| --- | --- |
| CRY-001 | Steps A.2, A.3 (identity made only by a user action) and the identity state table |
| CRY-002 | Steps D.1 (Windows seal); *Windows and Linux* |
| CRY-003 | Steps D.2 (Linux seal with `secret.key`) and the seal key table |
| CRY-004 | Steps A.1, A.4 to A.7, the identity state table, *When something goes wrong* W1 to W6 |
| CRY-005 | Steps A.6 (taking an identity from the account); the choice is `account-sync.md`'s |
| CRY-006 | Steps B.1 (one key text) |
| CRY-007 | Steps B.3 (read token and inbox name) |
| CRY-008 | Steps F.1 (long friend code; own code always names the relay) |
| CRY-009 | Steps F.2 (making an invite and its card) |
| CRY-010 | Steps F.3 (reading a code and a card, *Cancel*) |
| CRY-011 | Steps F.4 (proof compared in constant time) |
| CRY-012 | Steps C.1 to C.3 (note key, sealing, opening) |
| CRY-013 | Steps C.4 (time window, replay id) |
| CRY-014 | Steps C.3 steps 8 and 10 (marker, unknown kinds) |
| CRY-015 | Steps G.1 (Beam code) |
| CRY-016 | Steps G.2 (reconnect secrets) |
| CRY-017 | Steps G.3 and the channel state table |
| CRY-018 | Steps G.4 (nearby key exchange and check code) |
| CRY-019 | Steps F.5 (safety number of a chat) |
| CRY-020 | Steps F.5 (safety number of a group) |
| CRY-021 | Steps D.3 (chat file key, sealing again, nothing thrown away) |
| CRY-027 | Steps H (text cleaning rule; conflict 5) |
| CRY-031 | Steps E (account keys, vault, sections) |
| CRY-032 | Steps D.5 (purposes `Holm account`, `Holm TotpStore v1`) |
| CRY-034 | The parts, Steps I, *Limits* (library) |
| CRY-035 | Steps I.3 and *Tests* (fuzz) |
| CRY-036 | *Tests* (list of vectors) |
| CRY-037 | Not built in the first release: notes stay unsigned; Steps J |
| CRY-038 | Not built: nothing announces a version; the `Suite` argument keeps the place; Steps J |
| CRY-039 | Not built: no forward secrecy; Steps J |
| CRY-040 | Not built: G.4 stays the only nearby handshake; Steps J |

CRY-037 to CRY-040 are *decided* (`docs/open-decisions.md`, question 13): old and new Holm must understand each other, so the
first release builds only the place for a second variant (the `Suite` argument). CRY-022 to CRY-026, CRY-028 to CRY-030 and
CRY-033 are owned by `friends.md`, `dialler.md`, `hub.md` and `update.md`; they call the functions below.

### The parts

Everything above is covered by **seven primitives** and **twenty purpose functions**. No other crate and no other module
calls the library (`architecture.md` 8.4, `crates.md` O1 and F1).

**Primitives** (private to `holm-crypto`; each is one call into `aws-lc-rs`):

| # | Primitive | Covers |
| --- | --- | --- |
| P1 | `sha256(parts)` (streaming form behind F20) | note key, LAN key, check code, safety numbers, reconnect secrets, inbox name, replay id |
| P2 | `hmac(alg, key, msg)` with SHA-1, SHA-256, SHA-512 | read token, TOTP, HKDF extract |
| P3 | `hkdf_expand(prk, info, len)`; `hkdf(ikm, salt, info, len)` = `hkdf_expand(hmac(SHA-256, salt or 32 zero bytes, ikm), info, len)` | channel key, meeting token, chat file key, GIF key, invite values, account keys |
| P4 | `pbkdf2_sha256(password, salt, rounds, len)` | invite stretch, account master, settings password |
| P5 | `gcm_seal(key, nonce, aad, plain) -> (ciphertext, tag)` / `gcm_open(...)`; AES-256-GCM, 12-byte nonce, 16-byte tag | every seal; tag first or last is laid down by the purpose function, never by the caller |
| P6 | P-256: `generate()`, `from_scalar(d)`, `public_point(key)`, `ecdh(key, point) -> x` | identity, note key, nearby exchange |
| P7 | `random(n)` from the system's secure random source; `ct_eq(a, b)` in constant time | every key, nonce, code, id and side; every proof and hash comparison |

Not primitives of ours: the Windows seal is the system's `CryptProtectData` reached through the `Secrets` trait of
`holm-platform` (`architecture.md` 6); the release signature check (the library's Ed25519 verify, behind F19
`verify_release`) serves `update.md` only; AES-128-CBC (`cbc_open_pkcs7`) is used once, for Cursor on Linux, and is listed so that
nothing calls it another way.

**Purpose functions** (the public face; a caller can choose no nonce, label, order, curve or length):

| # | Function | In | Out | Errors | Caller, thread |
| --- | --- | --- | --- | --- | --- |
| F1 | `Identity::generate()` | — | new `Identity`: D, inbox name of the v2 token | `Random` | a `Job` (A.3) |
| F2 | `Identity::from_pkcs8(bytes, inbox)` / `to_pkcs8()` | one of the four shapes of `formats-identity.md` 2.1; inbox text | `Identity` / `Secret<[u8;138]>` | `Refused` | disk thread (A.1), account job (A.6); `to_pkcs8` only to seal or upload |
| F3 | `KeyText::parse(text)`; `Identity::public_text()` | any key text | canonical 122-character `KeyText` | `Refused` | `holm-wire`, anyone |
| F4 | `Identity::read_token()`; `inbox_of(token)` | — | 43-character token; inbox name | — | handed to the relay area when the identity loads |
| F5 | note key (inside F6) | `Suite`, friend `KeyText` | 32 bytes, one call | `Refused` | inside F6 |
| F6 | `seal_note(suite, identity, to, to_inbox, json)` / `open_note(suite, identity, text)` | | outer text / `(KeyText, json bytes)` | `TooLarge`, `Random` / `NotForUs` (one kind only) | `holm-wire`, inside the core's call (`architecture.md` 4.2 steps 2 and 7) |
| F7 | `replay_id(outer text, J)` | | `n:` or `h:` id | — | `holm-wire` |
| F8 | `Identity::chat_file_key()`; `gif_key(&ChatFileKey)` | | `ChatFileKey`; `GifKey` | — | `holm-data`, wherever it seals or opens |
| F9 | `seal_chats(&ChatFileKey, plain)` / `open_chats(&ChatFileKey, bytes)`, `seal_gif(&GifKey, name, bytes)` / `open_gif(&GifKey, name, bytes)` | | file bytes / plain bytes | `Damaged` (wrong form), `WrongKey` (the tag does not verify, also for a changed byte), `Random` | `holm-data`, on the disk thread |
| F10 | `seal_local(&LocalKey, purpose, plain)` / `open_local(&LocalKey, purpose, sealed)` | `Purpose` | sealed bytes / plain | as F9 | `holm-data`; Linux only (on Windows the system seal, D.1) |
| F11 | `new_invite_code()`, `find_invite_code(text, copied)`, `InviteKeys::derive(code)` (the canonical text `HOLM-XXXX-XXXX-XXXX-XXXX` only) | | code; invite inbox, proof, card key | — | `holm-wire`; `derive` in a `Job` (600,000 rounds) |
| F12 | `seal_card(keys, json)` / `open_card(keys, text)` | the card JSON, written and judged by `holm-wire` | `hinv1 ` text / JSON bytes | `Random` (seal); `NoCard` (open) | `holm-wire` |
| F13 | `proof_matches(keys, given)` | two 32-character texts | bool, constant time | — | `holm-social` through `holm-wire` |
| F14 | `safety_number(own, friend)`; `group_safety_number(id, keys)` | key texts | 71-character text | — | a `Job`, through `holm-wire` |
| F15 | `ShareSecret::random()` / `from_bytes` (16 bytes); `ShareSecret::channel()` and `reconnect_secret(&ShareSecret, Stream or Call, n)`, each giving a `ChannelSecret`; `channel_keys(ChannelSecret)` (consumes it); `new_beam_code()` (the code text `WN-...` and its `ShareSecret`), `find_beam_code(text)` (a `ShareSecret`, if the text holds a code) | | key + meeting token | `Random`, `BadAttempt` for n = 0 | session threads; the maker of a share note |
| F16 | `Channel::new(keys, Initiator or Responder, reader, writer)` (any `Read` and `Write`) with `send`, `receive` | | frames / messages | `TooLarge`, `BadFrame`, `Io`, `Closed` | session threads; one may send while another receives |
| F17 | `Nearby::start(Initiator or Responder)` (gives the own 2 + 91 bytes, or `Random`), `peer_length(their 2 bytes)`, then `finish(their L bytes)` | | `(ChannelKeys, CheckCode)` | `Random`, `BadKey` | the thread that owns the connection: a session thread for a nearby send, the thread of the nearby gate for a receive (`transfer.md` N.7) |
| F18 | `normalize_email(text)` (`formats-account.md` 2.1), used by `derive`, the sign-up and sign-in request body and `account.json`; `AccountKeys::derive(email, password)`; `vault_seal(vault_key, uid, data_key)`, `vault_open(vault_key, uid, text)` (gives the data key); `section_seal(data_key, uid, section, plain)`, `section_open(data_key, uid, section, text)` | | sign-in secret, vault key; `v1.` texts | `Random` (the seals); `UnknownFormat`, `Damaged`, `TooShort`, `WrongKey` (the opens) | jobs of `holm-account` |
| F19 | `lock_hash(password)` / `lock_matches(stored, password)` / `lock_is_damaged(stored)`: a stored value that is not in the form of `formats-files.md` 5.4 matches no password (`false`, never an error) and is "damaged" for `hub.md`; `totp(key, unix_seconds, period, alg, digits)` (`formats-neighbours.md` 5.2): `key` is the decoded secret (`holm-data` decodes the Base32), the answer is the code of now and the next one as digit strings without gaps; the caller computes the seconds left; `cursor_open(value, key)`: `value` is the whole stored value as bytes (already decoded from any text form) with its `v10` prefix, `key` is `Windows(32 bytes, already opened by the foreign-seal call of Secrets)` or `Linux`, the constant of `formats-neighbours.md` 9.11, which lives in `holm-crypto`; `v11` and anything else is `CannotOpen`; `verify_release(public_key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool` (Ed25519; the two built-in public keys are constants of `holm-update`, `update.md` S4, not of `holm-crypto`) | | as their contracts say | `Random` (`lock_hash`), `Refused` (an empty TOTP key, digits outside 6 to 8, period outside 5 to 300), `CannotOpen` (Cursor) | `Job` (lock, Cursor, update); `holm-tools` through `holm-data` (TOTP) |
| F20 | `sha256(parts)`; `Sha256::new()`, `update(bytes)`, `finish()` | any bytes; for checks, names and fingerprints, never to make a key | 32 bytes | — | every crate that needs a SHA-256: `holm-data` (file and backup checks), the update jobs of `holm-update` (the package while it arrives, staged and installed files), `holm-social` through `holm-wire` (gate number, profile hash), `holm-tools` through `holm-data` (picture digest) |

Two helpers give random bytes, both thin wrappers of P7 with the error `Random`: `random_bytes::<N>()` for values that are
not keys (device id, the `J` member of a note, the 8-byte meeting side, random parts of file names) and
`new_key_bytes()`, a `Secret<32>`, for the account data key and for `secret.key`. The GCM nonce is drawn inside the sealing
function and no caller sees it. `new_invite_code` is part of F11. Share secrets of `files`, `stream` and `video-call` notes
come from `ShareSecret::random()` (16 bytes, `formats-notes.md` 4). Message, request and group ids are not secrets and come
from the core's `Seed` (`chat.md`).

**Types.** `Secret<N>` (`N` bytes) and `SecretBytes` (any length) wipe on drop and cannot be formatted. `LocalKey`,
`ChatFileKey`, `GifKey`, `ShareSecret` (16) and `ChannelSecret` (16 or 32 bytes) are such secrets. `SealedKey` = the sealed
blob of D1 and, when the job made a new `secret.key` (A.3, A.7), its 32 bytes. `InviteKeys` = invite inbox (text), proof and card key (secrets). `ChannelKeys` = key and the meeting
token, which a nearby exchange does not have (`None`); `ChannelKeys::meeting_token()` lends the token to the session
before `Channel::new` consumes the keys. `CheckCode` = a number below 1,000,000. `AccountKeys` = sign-in
secret and vault key. `Purpose` = `FriendsKey`, `Account`, `TotpStore`; `Purpose::label()` gives its bytes of `formats-files.md` 4.1, which `holm-data` hands to `Secrets::seal` and `open`. `Suite` = `Suite1` (number 1), an enum with this one value.

**Who calls across the crate edges.** No edge is added to `architecture.md` 2.1. A crate without a direct edge to
`holm-crypto` uses what a direct dependency re-exports or wraps: `holm-social` and `holm-net` through `holm-wire`;
`holm-core` and `holm-tools` through `holm-data` (the `Identity` type, `totp`). The jobs that call the functions run in the
program crate `holm`. `holm-data` has no edge to `holm-platform`: the program hands it the system seal as a function (on
Windows `Secrets`, on Linux none, so `holm-data` uses F10 with `secret.key`).

## State

`holm-crypto` keeps **no state of its own**: no file, no global, no cache. All state is in the values it hands out; the
identity state is held by the core and the files by the disk thread (`storage.md`).

### The data

Every key, secret and counter of Holm. *Wiped* means its bytes are overwritten when the holder is dropped (`zeroize`).

| No. | Value | Size and form | On disk | In memory, held by | Life | Wiped |
| --- | --- | --- | --- | --- | --- | --- |
| D1 | Identity private key D | 32-byte P-256 scalar; on disk the 138-byte PKCS#8 (`formats-identity.md` 2.1), sealed | `FriendsKey` in `settings.json` | one `Identity` per run in an `Arc`, held by the core and the disk thread and, as a clone, the account area while loaded | from A.1 or A.3 until the end or a replacement (A.7) | yes |
| D2 | Own inbox name | `wnf-` + 26 letters, or an older name (`formats-identity.md` 4.2) | `FriendsTopic` | `Identity` | with D1; never renamed | no (not secret) |
| D3 | Linux seal key | 32 bytes (`formats-files.md` 4.3) | `secret.key` | read for each seal or open, not kept | while sealed values exist | yes, after each use |
| D4 | Read token | 43 characters (`formats-identity.md` 4.1) | never | the relay area (core state, `relay.md`) and the relay thread of `holm-net` | computed when D1 opens; replaced on the next `IdentityHeld(Some)` (`relay.md`) | yes |
| D5 | Note key with one friend | 32 bytes (`formats-notes.md` 3.1) | never | made for one seal or open, then dropped | one call | yes |
| D6 | Replay id of a note | `n:` + J, or `h:` + hash (`formats-notes.md` 6.8) | `FriendsSeen`, `FriendsSeenTimes` | core (`relay.md` owns the list) | as long as `relay.md` keeps it | no (not secret) |
| D7 | Chat file key | 32 bytes (`formats-identity.md` 5.2) | never | `Identity` (derived once when D1 opens) | with D1 | yes |
| D8 | GIF cache key | 32 bytes (D.4) | never | the disk thread (`holm-data`) | with D7 | yes |
| D9 | Nonces of notes, cards and sealed values | 12 bytes random | inside the sealed value | the sealing call | one call | no |
| D10 | Live invite code and what comes from it | code (24 characters), stretched key, invite inbox, proof, card key (`formats-identity.md` 7) | the code only, in `FriendInvites`, plain as 2.10.1 | `InviteKeys` per live code in `holm-social` | from making the code until 24 hours after its expiry, also when renewed away (a revoked code's proof is in memory only, `friends.md` T3) | yes |
| D11 | Beam secret and share secret of a note | 16 bytes; the Beam code is the Beam secret's text (`formats-channel.md` 4), a note carries the share secret in `S` | never | the session thread of that transfer, stream or call | until it or its wait ends | yes |
| D12 | Channel key and counters | key 32 bytes; per direction a counter, 0 to 2^48 | never | `Channel` in one session thread | one connection | key yes |
| D13 | Reconnect secret and attempt number n | secret 32 bytes, made from the 16-byte share secret of D11; n from 1, never set back (`formats-channel.md` 3.4, `formats-streams.md` 5) | never | the session (`streams-and-calls.md`) | one try | yes |
| D14 | Nearby key pair, Z, T, check code | fresh P-256 pair per connection (`formats-channel.md` 6) | never | the session thread | until the channel key is made; then only key and check code stay | yes |
| D15 | Account master, sign-in bytes, vault key | 32 bytes each (`formats-account.md` 2.2) | never | master: inside `derive`; the other two: `AccountKeys`, made in a job, passed through the core unread to the account jobs (`account-sync.md`) | one sign-in or sign-up; the master is wiped inside `derive` | yes |
| D16 | Account data key | 32 random bytes, one per account | sealed in `DataKey` of `account.json`, and as the vault in the account service | `Vault` in `holm-account` | while signed in | yes |
| D17 | Refresh token | text from the account service | sealed in `RefreshToken` of `account.json` | `holm-account` | while signed in | yes |
| D18 | Authenticator secrets | the sealed list of `totp.json` (`formats-files.md` 8) | `totp.json` | the tools state in the core | as long as the entries | yes |
| D19 | Settings password hash | `v1:` salt and hash (`formats-files.md` 5.4) | `SettingsLockHash` | `hub.md` | until the password is removed | no (a hash) |
| D20 | Side of a meeting | 8 random bytes (`formats-channel.md` 5.1) | never | session thread | one meeting, all its tries | no |
| D21 | Suite number | 1 in the first release | never | argument of F5 and F6 | constant | no |

D1, D2 and D7 change together and their bytes exist once, inside the `Identity`: a job or thread that needs them gets
a clone of the `Arc`, never a copy, so a replaced identity is wiped when its last holder drops it. The disk thread gets its
clone when it opens the identity (A.1), or with the `Disk::SaveTogether` order that writes a new one (A.3, A.7): it switches
to it once that order's `settings.json` is written. It seals `chats.json` and the GIF files with the identity it holds. D8
is derived from D7 by the disk thread and dropped with it. What leaves `holm-crypto` as a plain value goes to one use each:
D4 to the relay area (`relay.md` keeps it in core state and puts it in `Follow`; the relay thread sends it to the own
inbox only, `architecture.md` 8.2); inbox names; the invite inbox to the relay and the invite proof into the own request
note; the sign-in secret to the account service; the vault key to the job that opens the vault; the meeting token to the
transit relay. Events and effects carry
secrets only in types that wipe on drop and cannot be formatted; no log line carries a secret or plain note text (I.2); a
view model carries only what the user is meant to see (the invite code, the long friend code, safety numbers, messages).

**Lost at the end of the program:** everything in memory (D1 open form, D4, D5, D7, D8, D10 derived values, D11 to D15,
D20) and the identity state below. On disk stay only the sealed D1, D2, the plain invite codes, the sealed D16, D17,
D18, D19 and the replay ids.

### The identity and its states

The identity is the pair D1 and D2: the part `Identity` of `storage.md`. The core holds its state; the disk thread holds
the two members; nothing of the state is written to disk, so a restart starts from the files again.

| State | Meaning | On disk | Who may use the identity |
| --- | --- | --- | --- |
| `Absent` | both `FriendsKey` and `FriendsTopic` are null, missing or empty, in `settings.json` and in every set-aside copy of it | nothing | nobody; the first user need makes one (A.3) |
| `Opening` | the state at start, until the disk thread answers; it remembers the state it came from and the retry step | unknown or both members | nobody yet; a need waits for the answer |
| `Loaded` | D1 opened, is a valid P-256 key, and D2 passes the inbox name check | both members | everybody (friends, chat, Beam, streams, calls, account) |
| `Busy` | a passing failure: the file busy or a read interrupted (`storage.md` `Failed(Busy)`) | unchanged | nobody; pages say "not ready, trying again" |
| `Unopenable(why)` | tried again on the schedule of A.5; `why` is `Seal` (other user, other computer, other purpose, failed tag, bad Base64), `NoKeyFile` (Linux `secret.key` missing), `KeyFileRefused`, `NotAKey`, `BadInbox`, `HalfMissing`, `InCopy` (the members are only in a set-aside copy), `SettingsUnreadable` | unchanged, never written | nobody; friends, chat, calls and sending to friends say why (CRY-004) |
| `Replacing(new or account)` | the user chose a new identity or the account's, or the same-inbox rule of A.6 applies; the backup and writes of A.7 run | old members until A.7 step 2 has written `settings.json` | nobody until A.7 ends |

### The Linux seal key

| State | Meaning | Seal allowed | Open allowed |
| --- | --- | --- | --- |
| `NoKeyNoData` | no `secret.key` and no sealed value in a live file of the data folder (set-aside copies and backups do not count, `storage.md` S7) | yes: the first seal creates the key (`formats-files.md` 4.3) | no value to open |
| `Valid` | `secret.key` passes every check of `formats-files.md` 4.3 | yes | yes |
| `Refused` | the file is a link, not regular, of another owner, too open, or not 32 bytes | no | no; the file is never changed or replaced |
| `MissingWithData` | no `secret.key`, but sealed values exist | no, until the user agrees to a new identity (A.7 step 1, `storage.md` S7) | no |

The state is not remembered: it is checked again at every seal and open, so a file repaired by the tightening at start
(CRY-003, `storage.md`) is valid at the next use.

### A channel

Each `Channel` (D12) has two halves, *send* and *receive*, each `Open` or `Closed`. The combined states are `Open`,
`SendClosed`, `RecvClosed` and `Closed`; the table is in Steps G.

## Inputs and outputs

`holm-crypto` is a library: it receives no events and sends no effects. Its functions are pure except P7 and are called
from the places in the parts table. No call that may take longer than 5 ms runs in the core's call: P4 and P6 `generate`
run in a `Job` (`events-and-effects.md`, target `Job`); a whole file seal or open of `chats.json` or a GIF runs on the disk
thread (conflict 10).

The identity uses the messages of `storage.md` (area `Data`):

| Message | Kind | Meaning here |
| --- | --- | --- |
| `Disk::Load(Identity)` | effect | A.1 runs on the disk thread |
| `DiskEvent::Loaded(Identity, value)` | event | value is `Absent`, `Opened` (the `Identity` in an `Arc`, no `Debug`) or `Unopenable(why)` |
| `DiskEvent::LoadFailed(Identity, reason)` | event | only `Busy`: a passing failure (`storage.md` *failure reasons*) |
| `Disk::Retry(Identity)` | effect | *Try again*, the retry timer of A.5, or `Resumed` |
| `Disk::SaveTogether(order)` | effect | the writes of A.3, and of A.7 after its job, in the order of `architecture.md` 7.7; in A.7 the first items are the backup copies; the order carries the new `Arc<Identity>` |
| `Timer(Friends(IdentityRetry))` | event | the retry timer of A.5 (`friends.md` area) |
| `Resumed { slept }` (`System`) | event | a try in `Busy` or `Unopenable` (A.5) |
| `Cancel(OpId)` (`System`) | effect | *Cancel* of an invite lookup (F.3); a job told to stop |
| `Log::Error(area, code, cause)` or `Log::Diag(area, what, number)` (`System`) | effect | only fixed texts, codes and numbers (I.2) |

Job answers (conflict 1; each carries its `OpId` first):

| Event | Area | Answer to |
| --- | --- | --- |
| `IdentityMade(OpId, Identity, SealedKey)` / `IdentityFailed(OpId, cause)` | `Friends` | `Job::MakeIdentity` (A.3) or `Job::ReplaceIdentity` (A.7): F1 or F2, then the seal of D.1 or D.2 |
| `InviteDerived(OpId, InviteKeys)` | `Friends` | F11 |
| `CardOpened(OpId, FriendCard)` / `CardRefused(OpId)` | `Friends` | F12 open |
| `SafetyNumber(OpId, text)` | `Chat`, `Friends` (the area that asked; `friends.md` B5 also starts `Job::SafetyNumber`: on *Mark verified*, at load and after `IdentityChanged`) | F14 |
| `KeysDerived(OpId, AccountKeys)` | `Account` | F18 |
| `LockChecked(OpId, Result<bool>)` | `Hub` | F19 `lock_matches` (`Job::LockMatches`) |
| `LockHashed(OpId, result)` | `Hub` | F19 `lock_hash` (`Job::LockHash`) |

The job effects and what each carries (the `OpId` is of the area that starts it):

| Effect | Carries |
| --- | --- |
| `Job::MakeIdentity` | `OpId` |
| `Job::ReplaceIdentity` | `OpId`, the source: `New`, or `Account(Arc<Identity>)` |
| `Job::DeriveInvite` (F11) | `OpId`, the code |
| `Job::OpenCard` (F12) | `OpId`, `Arc<InviteKeys>`, the card text |
| `Job::SafetyNumber` (F14) | `OpId`, the own `KeyText` and the friend's, or the group id and its members' keys |
| `Job::DeriveAccountKeys` (F18) | `OpId`, email, password bytes (wiping type) |
| `Job::LockMatches`, `Job::LockHash` (F19) | `OpId`, the stored value and the password, or the password |

No job effect carries catch-up times or friends values: the friends area puts them into the `Disk::SaveTogether` order when
`IdentityMade` arrives.

The vault and section functions of F18 run inside the account jobs of `account-sync.md`, which names their answers and
failures.

Intents: `Friends::IdentityChoice(Retry | TakeFromAccount | MakeNew)` from the CRY-004 page, as `friends.md` names it
(*Try again*, *Take the identity from my Holm account*, *Make a new identity...*).

Errors: one enum `CryptoError` holds every kind: `Refused` (outside input did not pass; no detail, so no oracle), `Random`
(no random bytes), `Library` (the library failed on valid input) and the kinds of the parts table. None carries input
bytes. For a channel `holm-wire` maps them by `storage.md` S10: `BadFrame` (length or tag) is `HM-C01`, `Io` (end or failed
read or write) takes the `HM-R` row that fits, anything else is `HM-X00`.

## Steps

### A. Identity: opening, making, replacing (CRY-001, CRY-004, CRY-005)

1. **Opening** (at start and at every retry), on the disk thread, in this order; the first that fails decides:
   1. The part `Settings` itself `Failed`: `Busy` and `NoRights` (both retried, `storage.md` S3) give `Busy`, any other cause `Unopenable(SettingsUnreadable)`, whose only
      choice is *Try again* (nothing can be saved). Both `FriendsKey` and `FriendsTopic` null, missing or empty, and no set-aside
      copy of `settings.json` (`.corrupt` or `.unreadable-*`) holds one: `Absent`. A copy that exists but cannot be read (busy, no rights) counts as holding one, so nothing is made while it may hold the identity. A copy holds one when its bytes contain
      `"FriendsKey"` or `"FriendsTopic"`, then `:`, then a non-empty string (white space allowed around the colon); it is
      searched, not parsed. On Linux, `MissingWithData` turns this `Absent` into `Unopenable(NoKeyFile)`, so a new
      `secret.key` is made only after a yes. Stop.
   2. Only one of the two: `Unopenable(HalfMissing)`. Only in a copy: `Unopenable(InCopy)`.
   3. `FriendsTopic` must pass the own inbox name rule of `formats-identity.md` 4.2 (*Reading the own inbox name*): else `Unopenable(BadInbox)`.
   4. `FriendsKey` is read as standard Base64 by the tolerant rule of `formats-basics.md` (a trailing newline or white space
      is no fault, CRY-035); bad Base64 is `Unopenable(Seal)`.
   5. Windows: `Secrets::open` with the purpose `WinNotch friends key` (D.1). Every failure, including a blob of another user
      or computer and a system that is not ready, is `Unopenable(Seal)` (`formats-identity.md` 2.2); the tries of A.5 for
      `Unopenable` cover a failure that passes.
   6. Linux: length below 29 or first byte not `01` is `Unopenable(Seal)` **before** `secret.key` is read. Then `secret.key`
      by D.2: missing is `Unopenable(NoKeyFile)` and **no key is made**; refused by a check is `Unopenable(KeyFileRefused)`;
      busy, interrupted or without the right to read it (rights can come back) is `Busy`. A wrong tag is `Unopenable(Seal)`.
   7. F2 on the plain bytes (B.2). Refused: `Unopenable(NotAKey)`. Both shapes the account may carry (written on Windows or on
      Linux) are the same PKCS#8 and need no switch (CRY-002, CRY-003).
   8. Make the `Identity`: D1, D2 as stored (never renamed), D7 (D.3), the token kind by B.3. Wipe the opened
      PKCS#8 bytes. The disk thread keeps a clone and answers `DiskEvent::Loaded`. The members are not written back, and a later save
   keeps the stored `FriendsKey` text byte for byte (`formats-identity.md` 2.1).
2. **A need for an identity** comes only from an intent of the user (CRY-001): opening *Add a friend* with `Beam` on, copying
   the long friend code, adding or answering a friend, a send to an own computer, and every send (file, stream, call, wave, chat, reaction,
   edit, group). Background work (connecting, presence, profile sync) asks only whether there is one and never makes one.
3. **Making one** (only in `Absent`): the core goes to `Replacing(new)` and starts `Job::MakeIdentity`, which writes
   nothing: F1 (P6 `generate()`: the library draws D from the system's secure source; inbox name = `inbox_of(v2)`), then D1 is sealed (the system seal on Windows,
   D.1; F10 on Linux, D.2). The job reads `secret.key` through `holm-data`; in `NoKeyNoData` it makes the 32 new key bytes
   and holds them in memory. It answers `IdentityMade`. One `Disk::SaveTogether` order then publishes `secret.key` (only if
   made; if the name exists by then, this write fails and the later ones do not run) and writes both members in one atomic
   write of `settings.json`, with `FriendsSince` and `FriendsRelaySince` set to now, `FriendsRelay` set `true` and `FriendsSeen`, `FriendsSeenTimes`,
   `FriendInvites` (their cards hold another friend code) and incoming requests cleared; the friend list stays. A plain `chats.json` is marked changed once the state is `Loaded` and so is sealed with the new D7 without waiting for a message (`chat.md` B3). The order carries the identity members and these friends values, and the disk thread writes all of them in that one write, with one answer. A.3 and A.7 are started only while the write permit is `Open` (`first-start.md`). Before that the state stays as it is (`Absent` or `Unopenable`) and the friends area holds one wish: the need of A.2, or the confirmed *Make a new identity...*. At `DiskEvent::PermitChanged(Open)` the wish runs if the state still allows it (table below) and is dropped otherwise; the page shows "Making your code…" while it waits. With `Never` it stays held and is lost when the program ends. An identity order that fails before `settings.json` is written is dropped, not retried by the disk thread. Whatever item failed (a set-aside copy, `secret.key` or `settings.json`), the one answer is `DiskEvent::SaveFailed(Identity, SaveError)`; success is `DiskEvent::Written(Identity)` once `settings.json` is written. The core knows which order it sent, so it needs no more: A.3 shows W3, A.7 shows W4. Only after `Written` is the state `Loaded`. A failure leaves `Absent` and no identity stored (W3). The first friend code of this identity names the relay (F.1).
4. **In `Unopenable`** no identity is ever made. A need does not start F1; the page that raised it shows what is wrong, why
   (the cause in words), and the three choices of CRY-004: *Try again*, *Take the identity from my Holm account* (only when
   signed in and the last fetch of `account-sync.md` found an identity section), *Make a new identity...*. Without
   `secret.key` the account's sealed tokens cannot open either, so this computer is signed out and the second choice is not
   there; after a new identity has made a new key the user signs in again, and `account-sync.md` I2 then decides which
   identity stays. With
   `KeyFileRefused` only *Try again* is offered, because nothing can be sealed until the file is put right; with
   `SettingsUnreadable` too (step 1.1). In both, an identity from the account is not restored either, also with the same inbox. The text says that every friend must add the user again and
   that old chats cannot be read without the old key (`open-decisions.md` question 17; words by conflict 9). `FriendsKey`,
   `FriendsTopic` and `chats.json` stay byte for byte; `Chats` is `Failed(Waiting)` (`storage.md` S3 step 10). Friends,
   chat, calls and sending to friends say why they do not work; the rest of Holm works.
5. **Trying again.** Every retry goes through `Opening`. While it runs, the page keeps what it showed, and a choice made
   there counts as made in the earlier state. `Disk::Load` and `Disk::Retry` carry no number: every answer is a read of the files as they are now, also one the disk thread made by its own retry (`storage.md`) or after `FileChanged`, and the state table says what each state does with it. An action that waited for
   the open is dropped if the open fails. In `Busy` and in `Unopenable` alike, the core retries with `Disk::Retry(Identity)`
   after 1, 5 and 30 s, then every 5 minutes (timer `IdentityRetry`; the step carries over from try to try and goes back to 1 s after `Loaded`, after `Loaded(Absent)` and on *Try again*; a try at `Resumed` leaves it), and at once at
   `Resumed` and on *Try again*, until it opens or the program ends: the schedule of `architecture.md` 7.5 and `storage.md`
   S3 step 4. So a seal that was not ready at start opens without a click (CRY-004). An open that works gives `Loaded`
   without a restart. No failure is remembered across a restart.
6. **From the account** (CRY-005): the account's identity section (`formats-account.md` 5.5) is opened with the data key (E);
   its `Topic` must pass the own inbox name rule of `formats-identity.md` 4.2 and its `Key` must be a P-256 PKCS#8 by F2, else it is refused and nothing changes
   (W6). Fingerprint `Topic|` + canonical key text: equal to that of this computer's `Loaded` identity (not to
   `IdentityFingerprint`) means the same identity and nothing happens. The same inbox name while `Unopenable`: the account's is taken without a question. With `InCopy` there is no live inbox name, so it counts as another one. In every other case `account-sync.md` I2
   decides (ACC-016, ACC-017): it takes the account's when there is none here, when the service had confirmed this
   computer's at the last sync or when there are no friends, and asks otherwise; in `Unopenable` it takes it without asking
   only for the same inbox name or with no friends. "If it differs, the user is asked" (CRY-004) is, in `Unopenable` with friends, the choice page of A.4 (`account-sync.md` I2 step 9); with no friends here CRY-005 applies and it is taken. With `KeyFileRefused` or `SettingsUnreadable` none is taken. A new identity never replaces the account's without a question. Uploading the own identity writes `Key` as the 138-byte form in standard Base64.
**Who runs it.** The friends area holds the identity state and runs A.3 and A.7; the account area never does. Areas talk by
   facts only (`architecture.md` 2.6):

   | Fact | From, to | Meaning |
   | --- | --- | --- |
   | `Friends::IdentityState(None, Waiting, Loaded { key, topic, identity: Arc<Identity> } or Unopenable { topic or none, why })` | friends to account, at every change | the local state of `account-sync.md` I1; `Waiting` is `Opening`, `Busy` or `Replacing`. The account area keeps `identity` and hands a clone to the job that uploads the identity (F2 `to_pkcs8`) |
   | `Friends::AccountIdentityWanted` | friends to account | the user chose *Take the identity from my Holm account*; the account area fetches as on `SyncNow`. The identity state does not change, so a failed fetch or a missing section leaves `Unopenable` and the account's own message |
   | `Account::TakeIdentity { identity: Arc<Identity>, server }` | account to friends | I2 decided to take. The identity was checked and made by F2 in the account's fetch job; `server` is the checked `FriendsServer` or none, written in the same `settings.json` write. The account area is now `Adopting` |
   | `Friends::IdentityTaken(bool)` | friends to account | A.7 ended: `true` after `Written`; `false` if it failed or could not start (state `Opening` or `Busy`, `KeyFileRefused`, `SettingsUnreadable`, write permit not `Open`); the next sync decides again |

7. **Replacing** (`Replacing(new)` after *Make a new identity...* and its confirm, or `Replacing(account)`). Sign-out or
   account deletion while `Replacing(account)`: the friends area hears `SignedIn(false)`; if the `Disk::SaveTogether` of step 2 is not yet sent, it sends `Cancel(op)`, the job's `IdentityMade` is dropped, nothing is replaced and the state goes back to the one before (`Absent` or `Unopenable`).
   Once it is sent, A.7 completes.
   1. One job, `Job::ReplaceIdentity`, writes nothing and reads no data file except `secret.key`. F1 (new), or the `Identity` that came with `TakeIdentity` (step 6). Linux in `NoKeyFile` / `MissingWithData` (only now, after the user's yes): 32 new key bytes are
      made and held in memory. It seals D1 (D.1, or D.2 with the held or existing key) and answers `IdentityMade`.
   2. Then one `Disk::SaveTogether` order, in the order of `architecture.md` 7.7. Its first items are set-aside copies (`storage.md` S6 rule 5 names) of `settings.json` (with the old sealed `FriendsKey` and `FriendsTopic`) and of `chats.json`, each only if that file exists; earlier set-aside copies are never touched. Each is forced to the disk, read again and compared byte for byte. If one fails,
      nothing is replaced, what the job made is dropped and the state goes back to the one before (W4). `account.json` and
      `totp.json` are not written here and get no copy. Then `secret.key` (only if made; published as in D.2, and if the
      name exists by then, the write fails and the later ones do not run), then `settings.json` with the new members and, in the
      same write, these friends values. The friend list stays in both cases.

      | Member of `settings.json` | New identity | The account's identity (also the same inbox name restored) |
      | --- | --- | --- |
      | `FriendsSince`, `FriendsRelaySince` | now | now minus 12 hours, now minus 7 days |
      | `FriendsRelay` | `true` | `true` |
      | `FriendsSeen`, `FriendsSeenTimes` (handled ids) | cleared | kept |
      | `IncomingFriendRequests` | cleared | cleared |
      | `FriendInvites` | cleared | cleared, unless key and inbox are the same as before |

      When it is written, the disk thread switches
      to the new identity and forgets the last known text of `chats.json` (`storage.md` S5 step 1), so that the next save of
      the same history is really written.
   3. After `Written`: the relay area, on the fact `IdentityHeld(None)` sent when `Replacing` begins, has sent
      `Unfollow`; D4 is replaced when `IdentityHeld(Some)` follows (`relay.md`, *A new token*). The old `Identity` is dropped (D1, D7 and D8 are wiped
      with it), state `Loaded`, facts `IdentityChanged` and, for `Replacing(account)`, `IdentityTaken(true)`. No effect empties the GIF cache: an old file does not open with the
      new D8 and is deleted when read (D.4).
   4. **Chats**, `chat.md` B5. If the history was open (old key held), the chat area saves it and the disk thread seals it
      with the new D7. If it was `Waiting` (old key not held), `storage.md` S3 step 10 loads `chats.json` again: it opens
      when the account brought back the same identity, or through D.3 step 4; messages waiting in memory are merged. If that
      load answers `Failed(Damaged)`, the general rule of D.3 step 4 applies (`Disk::SetAside(Chats)`):
      an empty history is begun, the waiting messages are merged into it, and the old file stays as its set-aside copies,
      which Holm never deletes (CRY-021, conflict 3). Without a `chats.json` there is nothing to do.
   5. A stop between any two steps loses nothing: before `settings.json` is written the old values are on disk; after it,
      the copies of step 2 hold them, and D.3 step 4 finishes the chat file at the next start. If the old key never opened,
      D.3 step 4 treats the chats as damaged instead: set-aside copy, then an empty history. If the chat save
      fails after `settings.json` is written, the state is `Loaded` with the new identity and `storage.md` S6 retries.

**Identity state table** (every state against every event). At start the core is in `Opening` and sends `Disk::Load(Identity)`.
While the write permit is not `Open`, a cell that says `Replacing(new)` holds the wish instead (step 3), and
`TakeIdentity` answers `IdentityTaken(false)` and leaves the state:

| Event \ State | `Absent` | `Opening` | `Loaded` | `Busy` | `Unopenable(why)` | `Replacing` |
| --- | --- | --- | --- | --- | --- | --- |
| `Loaded(Opened)` | `Loaded` (made elsewhere, found by a re-read) | `Loaded`; derive D4, D7 | same key and inbox name: nothing; another of either (a re-read): take it as in A.7 step 3 | `Loaded` | `Loaded` | ignored; A.7 runs on |
| `Loaded(Absent)` | nothing | `Absent`; a waiting need runs as in `Absent` | ignored; the identity in use stays | `Absent` | `Absent` | ignored |
| `LoadFailed(Busy)` | `Busy` | `Busy`, next timer step | ignored; the identity in use stays | stays, next timer step | `Busy` | ignored |
| `Loaded(Unopenable(why))` | `Unopenable(why)` | `Unopenable(why)`; message once per cause | ignored; the identity in use stays | `Unopenable(why)` | `Unopenable(why)`, the new cause | ignored |
| User need (A.2) | `Replacing(new)`, A.3 | waits for the answer; the action runs after it | the action runs | page says "not ready, trying again" | page shows the choices | waits; the action runs after A.7, or is dropped if it fails |
| Background need | nothing | nothing | runs | nothing | nothing | nothing |
| Retry timer | ignored (left over) | ignored (left over) | ignored (left over) | `Opening` | `Opening` | ignored (left over) |
| `Resumed` | nothing | nothing | nothing | `Opening` at once | `Opening` at once | nothing |
| *Try again* | not offered | ignored | not offered | `Opening` now | `Opening` | not offered |
| *Take from my account* | not offered (I2 takes it without asking) | as the state it came from (at start no choice is on screen) | owned by `account-sync.md` | not offered | `AccountIdentityWanted`, state stays; not offered with `KeyFileRefused`, `SettingsUnreadable` | ignored |
| *Make a new identity...* confirmed | not offered | as the state it came from (at start no choice is on screen) | not offered (*Make a new one* exists only here and in `account-sync.md`'s question) | not offered | `Replacing(new)`, A.7; not offered with `KeyFileRefused`, `SettingsUnreadable` | ignored |
| `TakeIdentity` | `Replacing(account)` | `IdentityTaken(false)` | `Replacing(account)` | `IdentityTaken(false)` | `Replacing(account)`; `IdentityTaken(false)` with `KeyFileRefused`, `SettingsUnreadable` | ignored |
| Sign-out or account deletion | `account-sync.md` | `account-sync.md` | `account-sync.md` | `account-sync.md` | `account-sync.md` | `Replacing(account)`: before `SaveTogether` is sent, back to the state before, `IdentityMade` dropped; after, A.7 completes. `Replacing(new)`: A.7 runs on |
| `IdentityMade` and `Written` | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | `Loaded`; chats begin (D.3) |
| F1, seal, backup or a write failed | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | before `settings.json` is written: back to the state before (`Absent` or `Unopenable(why)`), nothing replaced, message (W3, W4); after it: `Loaded` (A.7 step 5) |
| `PermitChanged(Open)` | a held need runs: `Replacing(new)`, A.3 | nothing; a held wish runs after the answer, in the state it leads to | a held wish is dropped; a waiting action runs | nothing; the wish stays held | a held confirmed *Make a new one* runs: `Replacing(new)`, A.7 | nothing |
| Program ends | nothing | the open is dropped, nothing written | D1, D4, D7, D8 wiped | nothing | nothing; files unchanged | the write either happened or not (A.7 step 5) |

"Cannot happen" cells are events only sent by A.3 or A.7, which run only in `Replacing`; a test checks that the core ignores
them in every other state.

### B. Keys and their text (CRY-006, CRY-007)

1. **F3 key text.** Exactly `formats-identity.md` 3, reading rules 1 to 5, in that order. Rule 4 (named curve P-256, no
   trailing bytes, first byte `04`, the 91-byte layout) is checked by our own byte comparison **before** P6 sees the point;
   then P6 checks that the point lies on the curve. `KeyText` can only be made here; friend lists, blocks, safety numbers and
   note senders hold only `KeyText`, and every place that takes a key from outside (note sender, card, friend code, account,
   settings) calls F3 once. A refused key is "no key" for the caller and never an error for the user. At start, friends
   with the same canonical key are merged, the last one staying; a friend whose key is refused stays in the list as it is,
   is not used for sealing, and Holm starts.
2. **F2 private key.** Writing: always the 138 bytes of `formats-identity.md` 2.1, built from D, X, Y by the fixed template
   (encoding, not cryptography; X and Y are computed from D when the key was read without them). Reading: at most 512 bytes.
   Our own byte comparison accepts exactly the four shapes of 2.1 (138, 67, 150 and 79 bytes: vectors K1 to K4), every byte
   outside D, X and Y equal to the template. Then 1 ≤ D < n, and, if X and Y are present, they equal
   `public_point(from_scalar(D))`. Anything else: `Refused`. The library's PKCS#8 reader is not used.
3. **F4 read token and inbox** (CRY-007). `token(label) = base64url(P2(SHA-256, D, label))`. If `inbox_of(v2)` equals the
   stored inbox name, use v2, else `v1(stored inbox)` (`formats-identity.md` 4.1). Computed at A.1 step 8, A.3 and A.7;
   never stored, never logged, handed only to the relay area (`architecture.md` 8.2); `dialler.md` ensures it never
   goes to another host, ntfy included. An inbox name is never changed. A token that is not the inbox's gets no notes: the
   relay refuses it with 401 (`formats-relay.md`), and new Holm then waits as `relay.md` says.

### C. Notes (CRY-012, CRY-013, CRY-014)

1. **Note key** = P1(`WinNotch friends v1` ‖ P6 `ecdh(D, friend point)`), `formats-identity.md` 5.1 and `formats-notes.md`
   3.1. The argument `suite` has one value, `Suite1` (`architecture.md` 8.6), so no other number can be passed. Notes to own
   computers use the own key as friend. The key is made per call and wiped; it is not cached (one ECDH per note costs
   little; a cache only if a measurement asks for one, rule R9).
2. **Sealing.** `holm-wire` writes the card JSON and the note JSON; F6 takes bytes. The friend's `KeyText` and inbox; nonce = P7(12), fresh for every note and every retry (the step that takes the nonce as an argument is private to `holm-crypto` and is called with a fixed nonce only by that crate's tests, vectors V1 and V2 of `formats-notes.md` 7); P5 with AAD = UTF-8 of
   the receiver's inbox name; tag before text; outer text `wnf1 ` + own key text + space + base64url (`formats-notes.md` 2,
   3.2). The JSON, written by `holm-wire` by `formats-notes.md` 5, always carries `J` (12 random bytes, base64url) and
   `B` = `holm`. These are the bytes 2.10.1 reads, so a note sealed here opens there (CRY-012), and `holm-wire` builds no
   note that 2.10.1 drops (`formats-notes.md`). A result over 4,096 units is `TooLarge` before anything is sent; `holm-wire` splits long texts first.
3. **Opening, in this order** (`architecture.md` 4.2 places it in the whole chain):
   1. Prefix `wnf1 ` and at most 4,096 units. 2. Exactly two parts. 3. Sealed part as base64url, at least 30 bytes.
   4. Sender key by F3. 5. Note key from the own key and the sender key; for an own note the own key twice.
   6. AES-256-GCM with the own inbox as AAD. F6 ends here; `holm-wire` does the rest. 7. JSON by `formats-basics.md` 5; a
      member of the wrong type refuses. 8. `formats-notes.md` 6.3: marker present and not `holm`, a `response` whose `C` is neither null nor empty, a
      `device` of kind `phone`: refused; a missing marker is accepted. 9. Members of 6.2 read. 10. The kind's condition of
      `formats-notes.md` 6.5; a kind not in that table, or none, is refused (vector R12), which is how it is ignored without
      an error (CRY-014).
   Any refusal is the one error `NotForUs`: the note is skipped, nothing is stored, its id does not enter the replay list,
   the next note is handled (CRY-012). Only the count goes to the log.
4. **Time and replay** (CRY-013) are checked after opening by `holm-social` and `relay.md`, by `formats-notes.md` 6.4 and 6.8:
   drop unless `now − 605,100 ≤ T ≤ now + 300` (seconds). Id = F7: `n:` + `J`, or `h:` + base64url(P1(`wnf1 ` ‖ sender
   part ‖ blank ‖ sealed text)), both parts first decoded and written again as base64url without padding, when `J` is
   missing or invalid (`formats-notes.md` 6.8), so ids of old Holm match. An id already in the list: drop.
   A text that did not open, a refused kind from a stranger and a note of a quarantined person never enter the list. Ids
   are written only after the message is stored (`architecture.md` 7.7); stored ids without a time count as now. At most
   20,000 ids, 1,500 per sender, kept across restarts; how long an id stays and which goes first is `relay.md` R9. For file,
   stream and call offers the freshness rule of FRD-012 applies (`friends.md`).
5. **Marker and kinds** (CRY-014): every note new Holm writes carries `holm`; new Holm sends only the present formats to
   everyone (CRY-038).

### D. Seals at rest (CRY-002, CRY-003, CRY-021, CRY-032)

Exactly three purposes of 2.10.1 (`formats-files.md` 4.1) and one key of new Holm's own:

| Purpose | Sealed value | How |
| --- | --- | --- |
| `WinNotch friends key` | D1, 138-byte private key | D.1 / D.2 |
| `Holm account` | D16 data key, D17 refresh token | D.1 / D.2 |
| `Holm TotpStore v1` | D18 authenticator list | D.1 / D.2 |
| GIF cache (D.4) | GIF bytes | D8, never the system seal |

A value sealed for one purpose never opens for another, on both systems (a test per pair). A value that must be sealed is
never written in plain text: if sealing fails, the change is refused (`storage.md` S7, `SaveError::Seal`). Opening never
creates a key.

1. **Windows** (CRY-002): `Secrets` is a plain call (`holm-data` gets it as a function); opening answers the bytes or
   `NotMine` (every failure, `formats-identity.md` 2.2). `Secrets::seal(purpose, plain)` calls `CryptProtectData` with the purpose bytes as optional entropy,
   no description, no prompt, `CRYPTPROTECT_UI_FORBIDDEN`, current user (`formats-files.md` 4.2); opening calls
   `CryptUnprotectData` with the same. The blob is the system's; Holm neither builds nor parses it. A key exported on Linux (through the account) is the same 138 bytes and is sealed
   the same way.
2. **Linux** (CRY-003): F10 with D3. Layout `01` ‖ nonce(12) ‖ tag(16) ‖ ciphertext, AAD = purpose bytes (`formats-files.md`
   4.3). `holm-data` refuses length < 29 or first byte ≠ `01` **before** it reads the key file; F10
   checks both again. Reading and checking `secret.key`
   (no link, regular file, owner, mode, 32 bytes, checked on the opened handle) are `holm-data`'s (`storage.md` S7); it hands
   the 32 bytes in a wiping type. The key is made only in `NoKeyNoData` or after A.7's yes, by the link-then-fallback method
   of `formats-files.md` 4.3 (temporary file + `link(2)`, rename-without-overwrite only where hard links fail), so 16
   processes end with one key and no helper file; the bytes come from P7. A refused key file is never changed or replaced. At
   start the data folder is tightened to 0700 and its files to 0600 before any key is read (`storage.md`), so a
   `secret.key` that was only too widely readable opens then.
3. **Chat file** (CRY-021): D7 = P3 `hkdf(IKM = D, salt = "Holm-ChatStore-v1", info = own KeyText, 32)`
   (`formats-identity.md` 5.2). F9 writes `HMC1` LF + base64(nonce ‖ tag ‖ ciphertext), AAD `Holm-ChatStore-v1`, a new
   nonce at every save (`formats-files.md` 6.1). Reading by `formats-files.md` 6.3 and sealing run on the disk thread, on
   the bytes it read or the copy of the history the core handed over; the core never waits:
   1. Sealed, identity `Loaded`: open with D7.
   2. Sealed, identity not `Loaded`: the file is not touched (`Failed(Waiting)`); new messages stay in memory and are merged
      when it opens (`storage.md` S3 step 14).
   3. Plain (an older version): read and shown (`storage.md` S3 step 10). With `Loaded` it is marked changed and written sealed at once, without waiting for a message (`chat.md` B3); it is
      written plain only in `Absent`, and not written in `Opening`, `Busy`, `Unopenable` or `Replacing`.
   4. Wrong tag: open the `settings.json` set-aside copies, newest first (`.unreadable-*` by the time and number in the name,
      then `.corrupt`); for each whose `FriendsKey` opens (A.1 steps 4 to
      7), try its D7 on the file. The first that works is used and the file is sealed with the current D7 (finishing an
      interrupted A.7); a `Busy` seal makes the chats `Busy`. If none works, and for bad Base64 or invalid JSON:
      `Failed(Damaged)` by `storage.md` S6, and the user is told. As soon as the permit is `Open` the chat area sends
      `Disk::SetAside(Chats)` by itself: the file is copied under a new name each time, an empty history is begun and the
      waiting messages are merged into it (SET-016). Until the copy is complete nothing is written over the file and new
      messages stay in memory (the inbox position does not move, `architecture.md` 4.2).
   5. Busy or no rights: `storage.md` S6 retries.
   6. Every sealed write of this file, also the first over a plain one and the one of A.7: the helper file of the atomic
      write is read again and opened with the new key **before** it is renamed over the old file, so at every instant the
      file on disk is the old one or a new one that opens.
4. **GIF cache** (new; conflict 4): D8 = P3 `hkdf_expand(PRK = D7, info = ASCII "Holm-GifCache-v1", 32)`. File = `HMG1` LF
   (`48 4d 47 31 0a`) ‖ nonce(12) ‖ tag(16) ‖ ciphertext of the GIF bytes, AAD = the ASCII bytes of the file's full name as on disk,
   `.gif` included (`formats-files.md` 10.2), so two files cannot be swapped; a fresh nonce per file. A file that does not start with `HMG1`
   LF is read as a plain GIF, as 2.10.1 wrote it, and `storage.md` S8 seals it in place. A file that does not open is deleted and fetched again (`storage.md` S8).
   Without a `Loaded` identity nothing is cached. After a new identity an old file does not open and is deleted when read;
the limit of 150 files removes the rest in time.
5. **Authenticator and account** (CRY-032): each sealed under its own purpose. For the authenticator a failed seal means the
   entry is not added and the file is not touched (`storage.md` S7.2). An unreadable `totp.json` gets its own set-aside copy
   each time, also when an earlier copy exists.

### E. Account (CRY-031)

1. F18 `derive` in a job: email normalised by `formats-account.md` 2.1 (trim, NFC, lower case by the simple
   mapping of each code point, U+0130 unchanged, as .NET 10 does it, not Rust: a constant table in `holm-crypto`, the
   invariant lower-case table of Unicode 15.0 field 13 for all code points without U+0130, 1,432 pairs (260 beyond U+FFFF; a
   per-UTF-16-unit table is not enough); a test compares its SHA-256 with the one there, and the *reference data* job only
   confirms it on Linux); password = UTF-8 of NFC, not trimmed.
2. master = P4(password, `holm-account-v1:` + email, 600,000, 32); sign-in = P3 expand(master, `holm sign-in`, 32); vault
   key = P3 expand(master, `holm vault`, 32). master, sign-in bytes and password bytes are wiped before `derive` returns;
   only the sign-in secret (base64url, 43 characters) and the vault key leave the job, as `AccountKeys`; the vault key is
   wiped after the vault is opened.
3. Vault and sections: `v1.` + base64url(nonce ‖ tag ‖ ciphertext), AAD `vault:<uid>` or `data:<uid>/<section>`, so
   sections cannot be swapped; checks in the order of `formats-account.md` 3.3. A refused vault means "The account's data
   can't be opened with this password." (ACC-005). A section that does not open, or opens to an unknown format, is an error
   for the user (`account-sync.md`), never "empty".
4. The data key D16 is P7(32), made once per account.

### F. Codes and numbers (CRY-008 to CRY-011, CRY-019, CRY-020)

1. **Long friend code** (CRY-008): layout and reading in `formats-identity.md` 6 (done by `holm-wire`, keys by F3), in its order: texts over 10,000 units hold
   no code; key via F3; server check of 6.4; name cleaned by H and cut to 40 UTF-16 units without splitting a grapheme
   cluster (6.3 step 8). A bad inbox, key or server means "no code"; nothing is saved or contacted. New Holm's own code always
   writes `s` (`formats-identity.md` 6.2): `FriendsServer` when it counts as set (`formats-identity.md` 6.2 step 4), else `https://relay.holmnotch.ch`, also before the first
   connection and in the first invite of a new identity.
2. **Making an invite** (CRY-009): code = 16 random bytes from P7, character i = `alphabet[byte i & 31]`, written
   `HOLM-XXXX-XXXX-XXXX-XXXX` (`formats-identity.md` 7.1). F11 in a `Job`:
   stretched = P4(code, `Holm friend invite v2`, 600,000, 32); invite inbox, proof and card key by P3 expand with `topic`,
   `proof`, `key` (`formats-identity.md` 7.2). F12 seals the card (`C` = own friend code of F.1, `E` = now + 43,080 s) with a
   fresh nonce and AAD = invite inbox (7.3); `holm-wire` writes the JSON. The card goes to the relay only (`relay.md`); the code is shown only after the
   relay accepted the card, and shown again while valid for more than 1 hour. `InviteKeys` are kept per live code while it is
   live or remembered, so a request is checked without deriving again; after a restart they are derived again from
   `FriendInvites` in a job before requests from the relay are handled. *Revoke and renew* makes and posts the new code
   first; only after the relay accepted it are the older ones removed from `FriendInvites` (`friends.md` C4). Revoked and
   expired codes are remembered 24 h for late requests (`friends.md` C7, T3).
3. **Using a code** (CRY-010): normalising and finding by `formats-identity.md` 7.1 (`O`→`0`, `I`/`L`→`1`, `U` refused, case
   and separators free; copied text only with the `HOLM` prefix). F11 in a `Job`, then the card is fetched at most twice, 2 s
   apart, and F12 opens it (checks 1 to 4 of 7.3; `holm-wire` does checks 5 to 7: refused when expired or more than 43,500 s ahead); a refused card is
   "not found" and the next card in the inbox, if any, is tried. *Cancel* sends `Cancel(OpId)` and marks the attempt
   cancelled in the core before the job answers; a late `InviteDerived` or `CardOpened` is dropped and its keys wiped, so no
   request leaves after it; a request already sent is withdrawn by `friends.md`.
4. **Proof** (CRY-011): after both texts passed the form check (32 characters `0`-`9`, `a`-`f`), F13 compares the request's
   proof with the proof of **every** live code, and every revoked or expired code of the last 24 h, by P7 `ct_eq`, so the time
   does not tell which one matched. What a match does is `friends.md` C7 and its table T3:
   - a **live** code: accepted by itself once, which uses the code up;
   - a code whose "yes" is still on its way: a second request is a normal question, not a wrong proof;
   - a **used** code: it is removed and matches nothing, so a later request with it is a wrong proof (`friends.md` C8), which
     within its limits is a normal question;
   - an **expired** code that was not revoked: accepted by itself only if the time rules pass (the request's `T` and the
     relay's arrival time both at most 5 min after the expiry and at most 10 min apart), else a normal question;
   - a **revoked** code: never accepted by itself, a normal question.

   Both directions work with old Holm: the proof in its request and the card it opens are the values of
   `formats-identity.md` 7.2 and 7.3, so a code of new Holm used by old Holm matches F13 and the accepting "yes" puts each
   into the other's list, and the reverse. The one-use rule and the limits on wrong proofs are `friends.md`'s.
5. **Safety numbers** (CRY-019, CRY-020): F14 exactly as `formats-identity.md` 8.1 and 8.2 (P1 twice, twelve groups of five
   digits, LF between line 1 and 2; for a group duplicates removed and keys sorted). The stored `VerifiedSafetyNumber` counts
   only while it equals the current number unit by unit; a changed key on either side makes it unverified with no other
   change. Without an own identity in `Loaded` there is no number. A group number can be shown and copied, not marked. The
   dialog, its texts and *Mark verified* are `chat.md`'s; every text is translated (`widgets-and-text.md`).

### G. Channel, Beam, reconnect, nearby (CRY-015 to CRY-018)

1. **Beam code** (CRY-015): D11 = a `ShareSecret`, P7(16); code by `formats-channel.md` 4.2; finding by 4.3 in its order (only ASCII letters
   count, U+212A ends a group; borders by 4.3 step 3). A wrong code derives another token, so the two sides never meet.
   `ShareSecret::channel()`, then `channel_keys`.
2. **Reconnect** (CRY-016): `reconnect_secret(&share, Stream | Call, n)` (it borrows the share secret, which the session
   keeps) = P1(secret ‖ `holm-stream-reconnect:`n or
   `holm-call-reconnect:`n) (`formats-channel.md` 3.4, `formats-streams.md` 5); its keys by `channel_keys`. `n` is held by the
   session (`streams-and-calls.md`), starts at 1, is used up by a failed try and is never set back; the function refuses
   n = 0, so a caller that forgot to count fails in a test, not with an old Holm. A stream and a call never share a label.
   F15 hashes through a crate-private function that takes a secret of any length; vector S9 (32 bytes) tests that one.
3. **Channel** (CRY-017): key = P3 hkdf(secret, no salt, `WinNotch transfer key v1`, 32), meeting token likewise with
   `WinNotch relay token v1` (`formats-channel.md` 3). `Channel` holds the key, the role (initiator sends with direction 1,
   responder with 2) and two counters. Nonce = direction (u32 BE) ‖ counter (u64 BE), no AAD; frame = length ‖ ciphertext ‖
   tag (`formats-channel.md` 7.2, 7.3). One lock per half around "encrypt with the next counter and write the whole frame":
   two sends never interleave or share a counter, two receives never interleave, a send and a receive run at once. Reading
   checks the length before reserving memory. `channel_keys` consumes the `ChannelSecret` and `Channel::new` consumes the `ChannelKeys`; the session makes one
   `ChannelSecret` per connection, and a reconnect uses G.2. `Channel` can be shared between threads. It cannot cancel: the
   owner of the socket shuts it down, and a send that was cancelled before it began is simply not called.
4. **Nearby** (CRY-018): F17 makes a fresh P6 key pair per connection; both sides write their 2 + 91 bytes first; the peer's
   length must be 32..512 before its key is read, and its bytes exactly the 27 fixed bytes and 64 bytes of point
   (`formats-channel.md` 6.2 step 4, our byte check) before the library checks the point. Z = ecdh; T = P1(initiator 91 ‖
   responder 91), the order taken from the role given to `start`; key = P1(`WinNotch LAN v1` ‖ Z ‖ T); check code = first 4 bytes of P1(T ‖ `Holm LAN SAS v1`) as u32 BE mod
   1,000,000, always six digits (6.2 steps 5 to 8). The private key is wiped at once; Z and T after the key is made. The
   channel counts as not authenticated; the 6 digits are shown (BEA-009). A refused key or 20 s without a valid offer ends
   that connection only.

**Channel state table** (one `Channel`):

| Event \ State | `Open` | `SendClosed` | `RecvClosed` | `Closed` |
| --- | --- | --- | --- | --- |
| send ≤ 1,048,576 bytes, write works | frame out, counter + 1 | fail at once (`Closed`) | frame out, counter + 1 | fail at once |
| send > 1,048,576 bytes | `TooLarge`, state unchanged | fail at once | `TooLarge`, state unchanged | fail at once |
| send cancelled before it began | nothing sent, state unchanged | fail at once | unchanged | fail at once |
| write fails or is cancelled after it began | `SendClosed` | cannot happen (half closed) | `Closed` | cannot happen |
| 2^48 frames sent | `SendClosed` | cannot happen | `Closed` | cannot happen |
| frame in, length and tag fit | message out, counter + 1 | message out, counter + 1 | fail at once | fail at once |
| length < 16 or > 1,048,592 | `Closed` | `Closed` | cannot happen | cannot happen |
| tag does not fit (changed, repeated, reordered, reflected) | `Closed` | `Closed` | cannot happen | cannot happen |
| connection ends or a running read is cancelled (waiting for a header or inside a frame) | `RecvClosed` | `Closed` | cannot happen | cannot happen |
| 2^48 frames received | `Closed` | `Closed` | cannot happen | cannot happen |

"Cannot happen" means the half the event needs is already closed and every call on it returns `Closed` at once.

### H. Text that cannot fake the interface (CRY-027)

Names, statuses and messages from outside become `CleanText` by `formats-basics.md` 7.2, once, in their parser in
`holm-wire` (`architecture.md` 8.5), before any view sees them. What is removed is exactly `formats-basics.md` 7.2 (control
characters, direction marks, invisible characters, tag characters; joined emoji stay whole). Line breaks are not counted
here: a message with more than 40 is refused by `formats-notes.md` 6.5, and a writer splits it (`formats-notes.md` 5 item 7).
Two names are "the same" when they are equal after trimming, ignoring case as .NET's ordinal comparison does (each UTF-16
unit by its invariant simple upper case: `same_name` in `holm-base` beside `CleanText`, with a constant per-unit table
written by the *reference
data* job from .NET 10's `char.ToUpperInvariant` over all 65,536 units (`formats-account.md` 10); only `same_name` and its
warnings wait for that run, and Rust's own case mapping is not a stand-in); then the request shows "Another friend already uses this name — verify before
accepting" and the chat "Duplicate name — check safety number", translated (texts owned by `friends.md` and `chat.md`).
`U+202E` + `Alice` + `U+200B` shows `Alice`. Conflict 5.

### I. Rules for every part (CRY-034, CRY-035)

1. Every key, nonce, code, id, side and salt comes from P7 (P-256 keys from the library's own key generation, which uses
   the same secure source). If P7 fails, the action fails with `Random`; nothing falls back
   to a weaker source; the core's `Seed` (`events-and-effects.md`) is never used for anything secret.
2. Secrets, proofs, tags, tokens and hashes are compared only by `ct_eq`. Every value of the *Wiped* column is held in a type
   that wipes on drop; a copy made because the library needs a slice is wiped too. Key types implement neither `Debug` nor
   `Display` (a test checks that formatting them does not compile); error types carry no bytes. `Log` takes only
   `&'static str`, numbers and `ErrorCode`, so no key, code, proof, token, friend's inbox or message text reaches a log.
3. Every reader of outside bytes checks length and form before it decodes, allocates or calls the library, in the order its
   contract gives, and refuses without panicking. Files on disk are read tolerantly: white space at both ends and a byte
   order mark are removed, and Base64 is read by the tolerant rule of `formats-basics.md`, before the sealed bytes are judged,
   because "unreadable" has consequences (CRY-004, CRY-021). Each reader has a fuzz target.
4. No part builds a cipher, hash, curve or random generator. The unusual shapes are put together from the library's public
   calls: tag before ciphertext with `seal_in_place_separate_tag` / `open_in_place_separate_tag`; HKDF-Expand without extract
   with `Prk::new_less_safe`; "no salt" as 32 zero bytes (RFC 5869).
5. Labels are constants in one file, each with its contract section beside it; labels with `WinNotch` keep that name.

### J. Suites and the later variants (CRY-037 to CRY-040)

1. Suite 1 is the only suite of the first release. The functions that seal for a friend (F5 and F6) take the suite as an argument now (`architecture.md` 8.6). The card, the channel and the nearby exchange (F11, F12, F15 to F17) are fixed by their contracts; a second suite adds its own functions for them.
2. Nothing announces a version; every friend gets suite 1, and a missing announcement will mean suite 1 (CRY-038).
3. Notes stay unsigned and an extra member sent by a later Holm is ignored (CRY-037); keys stay static between two friends
   as long as both keep their identities (CRY-039); the nearby exchange keeps its check code (CRY-040). Each stronger variant
   is a later suite between two new Holms, from a published construction of an established library.

## When something goes wrong

| ID | Step | What fails | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- | --- |
| W1 | A.1 | file busy, read interrupted (`Busy`) | nothing at first; after the first failed try friends pages say "not ready, trying again"; from the second, once per cause, the card and page line of `storage.md` S6 rule 3 with the text of its identity row ("Your friends and chats can't be opened on this computer right now."), gone when it opens | everything | 1, 5, 30 s, then every 5 min, and at `Resumed`; not remembered for the next start |
| W2 | A.1 | seal does not open, key invalid, bad inbox, half missing, only in a set-aside copy, settings unreadable, `secret.key` missing or refused | the card and page line of `storage.md` S6 ("Your friends and chats can't be opened on this computer right now."); on the friends page the choice page of `friends.md` I3 with its own line and the choices of A.4; friends, chat and calls say they do not work; `HM-X00` in the log | `FriendsKey`, `FriendsTopic`, `chats.json`, `secret.key` byte for byte | on *Try again*, on the schedule of A.5, at `Resumed`, at the next start |
| W3 | A.3 | P7 fails, sealing fails (Linux: `secret.key` refused, disk full), or the save fails | "Holm couldn't create your friend identity." (*proposal*); for a save failure the S7 text "Holm couldn't protect this on your computer, so it wasn't saved." | no identity stored; state `Absent` (a new `secret.key` may stay, and is used next time) | at the next user need |
| W4 | A.7 | set-aside copy cannot be made, forced to disk or read back, or a write of step 2 fails before `settings.json` | "Holm couldn't make a backup, so nothing was changed." (*proposal*) | the old identity and files | when the user chooses again |
| W5 | A.7 | Holm stops between two writes | nothing beyond the normal state at the next start | the old files, or the new `settings.json` plus the copies | the next start reads what is there; D.3 step 4 finishes the chat file, or reports it damaged if the old key never opened |
| W6 | A.6 | the account's key or inbox is invalid | the account's message (`account-sync.md`) | the identity here | at the next sync |
| W7 | D.2 | two processes create `secret.key` at once | nothing | one key wins, the other reads it | — |
| W8 | B.1 | a key text is refused | nothing; the card, note or entry counts as not there | the rest of the list | never for the same text |
| W9 | C.2 | a note over 4,096 characters | the caller's message (`chat.md`, `friends.md`) | the draft | never |
| W10 | C.3 | any check of a note fails | nothing; the note is skipped | all other notes; the replay list unchanged | never |
| W11 | C.4 | settings with new ids cannot be saved | the save text of `storage.md` S6 | ids in memory; the relay position does not move | with the next save |
| W12 | D.1 | the Windows seal call fails | as W2 when opening, W3 when making, W14 for the account and codes | the sealed value | as W2 or W3 |
| W13 | D.3 | chat file busy, damaged, wrong tag, or cannot be read now | the chats text of `storage.md` S6 (SET-016) | the file byte for byte while it is busy or waiting; damaged: a set-aside copy under a new name, never over an earlier one, then an empty history | busy: `storage.md` S6 schedule; waiting: when the key arrives; damaged: *Try again*, the next start |
| W14 | D.5 | `account.json` or `totp.json` sealing fails, or `secret.key` refused for them | `storage.md` S7 text; for the authenticator the entry is not added | the old file | on the user's next try |
| W15 | D.5 | `totp.json` does not open | the TLB-021 message | the file set aside, also when an earlier copy exists | never by itself |
| W16 | D.4 | a GIF file does not open | nothing | nothing (deleted, it is a cache) | fetched again |
| W17 | E.3 | vault refused (wrong password, wrong uid, changed bit) | "The account's data can't be opened with this password." (ACC-005) | the account unchanged | the user types again |
| W18 | F.2 | the PBKDF2 job is cancelled or the program ends | the page shows no code yet | nothing stored | when the page opens again |
| W19 | F.3 | code not found, card refused, expired or too far ahead, own code, already a friend | the messages of FRD-003 (`friends.md`) | the code typed | at most twice, 2 s apart; then by the user |
| W20 | F.3 | no answer within 25 s | the request stays open (`friends.md`) | the request | by `friends.md` |
| W21 | G.3 | tag, length, end of connection, failed write | `Error HM-C01 · the encrypted data didn't check out`, or the `HM-R` codes of `storage.md` S10 | nothing of that connection is used; what arrived before in a temporary file is deleted by `transfer.md` | a stream or call reconnects with the next `n` (G.2); a transfer does not |
| W22 | G.4 | bad nearby key or no valid offer within 20 s | the connection ends. Receiver: shows nothing. Sender: a refused key ends the send with `HM-P01` and no switch to the friend's way; a closed connection or the end of the time is a failed connection (`formats-channel.md` 6.2, BEA-009) | other connections | the next sender connects anew |
| W23 | I.1 | the random source fails | the action that needed it fails; in a transfer, stream or call `Error HM-X00 · <kind>` | everything | at the next action |
| W24 | any | the library returns `Library` on valid input | the action's own failure text, `HM-X00` in the log | everything; the function returns no partial value | by the owner, at the next action |

## Limits

| Limit | Value | Set by |
| --- | --- | --- |
| Library | `aws-lc-rs` (version in `crates.md`) for every primitive; `zeroize` for wiping | `architecture.md` 8.4; CRY-034. Fallback if a vector test fails: the RustCrypto set of 8.4 |
| Library functions used | `agreement` (ECDH P-256), `aead` (AES-256-GCM, separate tag), `hkdf` (`Prk::new_less_safe` for expand only), `hmac` (SHA-1, SHA-256, SHA-512), `digest` (SHA-256), `pbkdf2`, `cipher` (AES-128-CBC for Cursor only), `signature` (update), `rand`, `constant_time` | `architecture.md` 8.4 |
| PBKDF2 rounds (invite, account, settings password) | 600,000; never on the core thread | `formats-identity.md` 7.2, `formats-account.md` 2.2, `formats-files.md` 5.4 |
| Key text | 200 units in; 91 bytes SPKI; 122 characters out | CRY-006 |
| Private key | 138 bytes written; reading one DER value of at most 512 bytes | `formats-identity.md` 2.1; 512 is our cap before parsing |
| Note | 4,096 characters outer text; nonce 12, tag 16; sealed part at least 30 bytes | CRY-012 |
| Note window | 605,100 s back (7 days 5 minutes), 300 s ahead | CRY-013 |
| Handled note ids | 20,000 in all, 1,500 per sender | CRY-013 |
| Text searched for a code | 10,000 units | CRY-008, CRY-010, CRY-015 |
| Name in a friend code | 40 UTF-16 units | CRY-008 |
| Invite card | 4,096 units; at least 30 bytes; written valid 43,080 s, accepted up to 43,500 s ahead | CRY-009, CRY-010 |
| Invite code shown again while valid for more than | 1 hour | CRY-009 |
| Expired invite codes remembered | 24 hours | CRY-009 |
| Card lookups | 2 tries, 2 s apart; 25 s for an answer | CRY-010 |
| Wrong proofs | 5 per sender in 10 min, 60 per minute in total (`friends.md`) | CRY-011 |
| Channel message | 0 to 1,048,576 bytes; frame length 16 to 1,048,592 | CRY-017 |
| Frames per direction | 2^48 | `formats-channel.md` 7.2 |
| Nearby key length | 32 to 512 read, 91 accepted and written | CRY-018 |
| Nearby times | sender 8 s, receiver 20 s | CRY-018 |
| Reconnect attempts | stream 5 per viewer, call 3 in a row | CRY-016 |
| Linux sealed value | at least 29 bytes | `formats-files.md` 4.3 |
| `secret.key` | exactly 32 bytes, mode 0600 | CRY-003 |
| Account sealed text | at least 28 bytes after decoding | `formats-account.md` 3.3 |
| Identity retry, `Busy` and `Unopenable` | 1, 5, 30 s, then every 5 min, and at `Resumed` | `architecture.md` 7.5, `storage.md` S3 step 4; CRY-004 "tries again" |
| A call outside the core's call | anything over 5 ms (P4 and P6 generate in a `Job`, a whole file seal on the disk thread) | `events-and-effects.md`: the core does not block |
| Note key per call | not cached: one ECDH per note | rule R9 |

## Windows and Linux

| What | Windows | Linux |
| --- | --- | --- |
| Seal at rest of D1, D16, D17, D18 | `CryptProtectData` / `CryptUnprotectData`, current user, through `Secrets` (D.1) | F10 with `secret.key` (D.2); `Secrets::seal` reports "no system seal" |
| Seal key states | none (the system holds it) | the four states of the seal key table |
| `Busy` causes | `settings.json` busy, a read interrupted or no right to read it (A.1 step 1) | the same, also for `secret.key` (A.1 step 6) |
| `Unopenable` causes | blob of another user or computer, other purpose | missing, link, wrong owner, wrong mode, not 32 bytes, wrong tag |
| Key creation | none needed | D.2, only in `NoKeyNoData` or after A.7's yes |
| Vector of the seal | *missing*: needs a Windows user account (`formats-identity.md` 10) | S1 to S3 of `formats-identity.md` 2.3 |
| Identity made on the other system | read (both PKCS#8 shapes) | read |
| Cursor sign-in | AES-256-GCM, key from `Local State` opened by DPAPI without entropy | `v10`: AES-128-CBC with the fixed key of `formats-neighbours.md` 9.11, a public constant computed once, so no PBKDF2-SHA1 runs; `v11`: not readable, text of the AI chapter |
| Library build | `aws-lc-rs` with `prebuilt-nasm`, static C runtime | `aws-lc-rs` with the system C compiler |

Everything else (all primitives, every format, every vector) is the same bytes on both systems; the vectors run on both.
Nothing in this document is hidden on either system.

## Tests

Every test uses only the test keys of the contracts, a temporary data folder and no network. None reads the real data folder,
and no test contacts the live relay, the account service, ntfy.sh or the transit relay (CRY-036, ONBOARDING rule 3).

**Vectors** (CRY-036). The table below is the vector table that the acceptance line of CRY-036 names; a row or entry
without a stored result says why. Every function F1 to F20 is tested against the vectors of the contracts. *Computed* vectors exist
today; the sealing vectors need a fixed nonce and the 2^48 limits a preset counter, so those tests are unit tests inside
`holm-crypto` that call the crate-private functions under F6, F9, F10, F12, F16 and F18 which take the nonce or the counter, and the one under F17 which takes the private scalar;
no public function or feature flag offers either. Each must also be *recorded* from 2.10.1 by the CI job *reference data* (`ci.md`) on Windows and on Linux, with
throwaway keys only. A vector that is *missing* keeps its feature open; the list names it with its job.

| Function | Vectors |
| --- | --- |
| F2 | identity K1 to K13 |
| F3 | identity P1 to P12 |
| F4 | identity R1 to R8 |
| F5, F6, F7 | identity N1; notes V1 to V3 and R1 to R12; one note of each of the 22 kinds, the other refusals and the padded replay id (*missing* until the job runs) |
| F8, F9 | identity H1; files chat vector; GIF: a computed vector made once D.4's label is accepted (*missing*) |
| F10 | identity S1 to S4; files S1, S2, T1 and their refusals |
| D.1 | files S3 Windows seal, both ways, every purpose (*missing* until the job runs) |
| F11, F12 | identity I1 to I16, V1 to V14 |
| F14 | identity Y1 to Y3 |
| F15 | channel S1 to S13; C1 to C11 with C9a and C9b (Beam code) |
| F16 | channel F1 to F13 |
| F17 | channel nearby vectors N1 to N14 of 6.3 (with a forwarding party giving different digits) |
| F18 | account K1 to K8, S1, S2, R1 to R7 |
| F20 | the FIPS 180-4 example `abc`; the same bytes in one call and in parts |
| F19 | files F3 (lock hash); neighbours TO1 and the rest of 5.2; Cursor vectors of 9.11; update signature vectors, made with the OpenSSL command line (`update.md` E.7) and a test key pair, committed under `holm-update`'s `tests/data/` (this is the "vector job of `crypto.md`" that `update.md` U3 and `ci.md` name; it is run once by hand) |

**Acceptance lines and the test that proves them:**

| Line | Test | Needs a real system |
| --- | --- | --- |
| CRY-001 open *Add a friend* → sealed key, `FriendsTopic` matches `^wnf-[a-z2-7]{26}$`, same key after restart | core test with a fake disk: intent → F1 → `Written` → restart reads it | no |
| CRY-001 an hour in the background → no identity | core test: one hour of background events, no `Job::MakeIdentity` effect | no |
| CRY-002 old seal opens, new seal opens in old, other purpose refused | D.1 vectors in *reference data* | Windows CI, one test user |
| CRY-003 old/new both ways; 0644 refused while running, opens after restart; link or 31 bytes refused and unchanged; 16 processes → one key, no helper file | `storage.md` tests on a temporary folder with real files | Linux CI |
| CRY-004 unopenable → nothing made, files unchanged, page with choices; backup or nothing; opens a minute later | identity state table, every cell (also every "cannot happen"), with a fake settings or key file read that is `Busy` then succeeds, and one that fails `Unopenable` then opens on *Try again* | no |
| CRY-004, CRY-021 a stop between each write of A.7 | kill the process between each write, then start: friends and chats as before or as after, never neither | both CI |
| CRY-005 account identity gives the same code; Linux ↔ Windows | F2 on the K1 base64 form on both systems | both CI |
| CRY-006 three spellings → one text; other curves refused | P1 to P12 | no |
| CRY-007 inbox from token; old name kept with v1; wrong token | R1 to R3; a wrong token gets 401 and no notes, against a local relay only | no |
| CRY-008 old code reads equal; unsafe server refused; first invite names relay | identity 6.5 vectors; F1 then the code contains the relay | no |
| CRY-009 same code shown; revoke; old ↔ new; other code fails | V1 to V9 and refusals; invite list test; old code after *Revoke and renew* not accepted by itself | CI with 2.10.1 and a local relay only |
| CRY-010 spelling; expiry window; no prefix; *Cancel* | I-vectors; core test where the job answer comes after `Cancel` and no send effect follows; *Cancel* during the lookup sends nothing to the local relay | local relay |
| CRY-011 one code two people; late; old ↔ new; constant time | `friends.md` tests with F13; the same number of comparisons for right and wrong proofs | no |
| CRY-012 open both ways; other inbox/byte/key fail; bad among good | V1 to V3, 7.5 refusals, a list mixing them; every kind we write opens in 2.10.1 | CI for 2.10.1 |
| CRY-013 replay, offer age, 25 bad, window edges | F7 tests: +300 s and −605,100 s accepted, one second more refused; 25 unopenable notes among good ones leave the list unchanged; a replay under another relay id after restart dropped | no |
| CRY-014 markers and kinds | marker `other` dropped, none accepted, kind `future` ignored; every note we write carries `holm` | no |
| CRY-015 old ↔ new, lower case, wrong code | channel 4 vectors; local transit relay | no |
| CRY-016 two drops; attempts 1, 2, 4, 10; n = 0 | S5 to S13 (attempts 1, 2, 4 and 10); n = 0 refused | no |
| CRY-017 changed byte, twice, back, 2 GB length, 64 sends, too large then normal, both roles | F1 to F13; a 64-thread send test; a length `7FFFFFFF` test with an allocation counter; every cell of the channel table | no |
| CRY-018 same digits; forwarder gives different digits; invalid key then real sender | nearby vectors; two loopback connections | no |
| CRY-015 to CRY-018 against old Holm | Beam with code, nearby, stream and call reconnect twice, in both directions | two real computers, once before release |
| CRY-019 identical digits; verified kept; own identity change; German texts | Y1; settings fixture; `chat.md` text test | no |
| CRY-020 order, old ↔ new, one more member | Y2 and variants | no |
| CRY-021 old files open; missing key → unchanged, merged later; locked or damaged file kept under a new name each time; text not readable | `storage.md` fixtures with F9 | both CI for locking |
| CRY-027 cleaning and warnings | `holm-base` table test | no |
| CRY-031 composed/decomposed; `İ` and final sigma; section of another name or account refused | account K1 to K8, R1 to R7 | no |
| CRY-032 old `account.json` and `totp.json` open, and the reverse; second unreadable `totp.json` kept | files T1; `storage.md` | both CI |
| CRY-034 dependency list; no own cipher; no secret in a log | `crates.md` check and `cargo deny` (advisory or unmaintained crate fails) in CI; a script fails if a file outside `holm-crypto` names a library primitive; formatting a key type does not compile; a full run with logging, searched for every test key, code and token in hex, Base64 and base64url | no |
| CRY-035 fuzz every reader; bad among good; newline at end | `cargo fuzz` targets for F3, F6 open, F10 open, F12 open, F11 `find_invite_code`, `find_beam_code`, F16 receive, F17, F18 open, the long friend code and the card and note JSON (in `holm-wire`), `chats.json`, `totp.json`, GIF open; 10 minutes per target in CI; `chats.json` and `totp.json` with a trailing newline open | no |
| CRY-036 every vector stored; old folder opens and old opens it after; real folder untouched | this list; *reference data* round trip with a copied test folder; a CI check that no file of the real data folder changed | both CI |
| CRY-037 to CRY-040 old ↔ new without signature, version, new key per message, other handshake | covered by the CRY-012, CRY-017 and CRY-018 lines; the "stronger variant" lines wait for a decision | no |

**Library test results.** `architecture.md` 8.4 records a throwaway program with the RustCrypto crates that gave the same 204
values as .NET 10 (measured 2026-12-24). The same run with `aws-lc-rs` has **not** been made; it is the first job of the
prototype (`prototype.md`), on Windows with `prebuilt-nasm` and on Linux. Pass rule: all vectors of the table above equal,
the 138-byte key read and written, a compressed point and a point off the curve refused after our byte check. If any fails,
`holm-crypto` switches to the alternative of 8.4 and nothing outside it changes.

## Not in this document

- **Neighbours.** Bytes: the contracts named at the top. Files, set-aside names, atomic writes, the write permit and
  `secret.key` on disk: `storage.md`, `first-start.md`. Which identity wins with an account: `account-sync.md`. Invite pages,
  requests, proofs' timing, limits, quarantine, blocking, own computers (CRY-022 to CRY-025, CRY-028, CRY-029): `friends.md`.
  Posting cards and notes, the handled-ids list: `relay.md`. The safety dialog: `chat.md`. Sessions around G:
  `transfer.md`, `streams-and-calls.md`. Trusted servers (CRY-026): `dialler.md`. The settings lock (CRY-030): `hub.md`.
  Update signatures (CRY-033): `update.md`. TOTP: `tools-outside.md`. Cursor: `ai-usage.md` (F19 only computes).
- **Not built** (decided, question 13): signed notes (CRY-037), version announcement (CRY-038), forward secrecy (CRY-039), a
  stronger nearby handshake (CRY-040). Only the `Suite` argument is built; a second suite would add P-256 plus a published
  post-quantum agreement from an established library (`architecture.md` 8.6).
- **Not chosen:** a cache of note keys (rule R9); a keyring on Linux (CRY-003 says none is used).
- **Left open:** the GIF vector (computed once D.4 is accepted); the upper-case table of H (before `same_name`); the
  words of W3, W4 and of the causes on the choice page; the Windows seal vector (D.1 is built and tested by its own
  round trip first; only the comparison with 2.10.1 waits for the job).

**How the three drafts were merged** (ONBOARDING section 5; order: no data lost, works with 2.10.1, looks as 2.10.1, fewest
parts, cost at rest, easiest to test):

| Decision | Drafts | Chosen | Why |
| --- | --- | --- | --- |
| Structure | a: by failure; b: by data; c: seven primitives, nineteen functions | c | fewest parts; a's failure list and b's data and state tables added whole |
| Identity states | a: seven incl. `Passing`, `Asking`; b: five; c: four | b's five plus `Busy` (a's `Passing`) | a passing failure must retry by itself (CRY-004 third line); `Asking` is a page, not a state |
| Identity messages | a: own `Friends` events; b: new `Data` events; c: `JobDone` | `storage.md`'s `Disk`/`DiskEvent` for the part `Identity`; job answers *proposed* per area | `events-and-effects.md` has no `JobDone`; the identity is a part of `storage.md` |
| Retry of a failed open | a: 5 s, 30 s, 2 min, 5 min; b: 60 s and `Resumed`; c: each need, 10 s | 1, 5, 30 s, then 5 min and `Resumed`, for `Busy` and `Unopenable` alike | one schedule for every part (`architecture.md` 7.5, `storage.md` S3); CRY-004 wants a key that was not ready to open by itself |
| A system seal that is not ready | an earlier text: `NotReady`, so `Busy`; `formats-identity.md` 2.2: one failure outcome | one outcome, `Unopenable(Seal)` | 2.10.1 treats every failure alike; no passing error codes to list; nothing is written either way. A.5 tries it again like every other cause |
| GIF layout | a, c: `HMG1`; b: `HGC1` | `HMG1` LF | `storage.md` S8 already fixes it |
| GIF AAD | a, b: file name; c: `HMG1` | file name | binds content to name at no cost; two drafts agree |
| Note key cache | c: map per friend; a, b: none | none | rule R9; one ECDH per note is cheap |
| Chats after a new identity | a: set aside, empty history; b: finish from the backup key | both, by case (A.7 step 4, D.3 step 4) | no data lost in either case |
| Who seals `chats.json` | a job in the replacement; the disk thread | the disk thread | it needs the key to read the helper file back; the replacement job then needs no chat bytes and no new message carries a key |
| Cursor on Linux | b: PBKDF2-SHA1 at run time; c: fixed key constant | c | fewer parts; same bytes |
| Error code of an unopenable identity | a: `HM-I01`; c: `HM-X00` | `HM-X00` | `HM-I01` means an inbox answer in `storage.md` S10 |
| Handled-ids pruning | a: an order; b, c: owned elsewhere | owned by `relay.md` R9 | it gives the order read from 2.10.1 |
