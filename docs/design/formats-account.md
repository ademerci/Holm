# Format contract: the Holm account

What the new Holm sends to and stores at the account service, and what it keeps in `account.json`: the keys made from
email and password, the vault, the five sealed sections and their JSON, the stored documents, the sign-in requests and
the local file. Shared rules (JSON encoders, numbers, Base64, base64url, text cleaning, length) are in `formats-basics.md`
and are not repeated. **State:** not finished. Every vector below is *computed* on 2026-12-27: the key and sealing
vectors by a throwaway Python program (`hashlib`, `cryptography`) and checked by a second throwaway program on .NET 10
with the library calls 2.10.1 uses; both gave the same bytes. The JSON vectors come from the .NET program alone. No
vector is *recorded* from a running 2.10.1, and no request was sent to the account service; section 10 names the jobs.

Words used below:

- **Account service**: Google Firebase Authentication (email and password) and Cloud Firestore, both over HTTPS REST.
- **uid**: the account number the service gives at sign-up (`localId`). It is text.
- **Section**: one of the five sealed parts `identity`, `friends`, `profile`, `settings`, `achievements`.
- **Vault**: the account's random 32-byte **data key**, sealed with the **vault key** made from the password.
- **Stamp**: Unix time in **milliseconds** of the computer that made a change. Exceptions are named where they occur
  (trophy times and `LastSync` are seconds).
- **Raw text** of a JSON value: the exact characters of that value as they stand in the document that was read.

## 1. Who reads and writes it

| Thing | Written by | Read by |
| --- | --- | --- |
| Sign-in secret (section 2) | old and new Holm, at sign-up and sign-in | the account service, as the password |
| Vault document `users/{uid}` | old and new Holm, once per account | old and new Holm |
| Section documents `users/{uid}/sync/{section}` | old and new Holm at every sync that changes them | old and new Holm |
| Server rules (section 6) | the operator, in the Firebase console | the account service |
| `account.json` in the data folder | old Holm (all versions since the account came with 1.17.0) and new Holm | old and new Holm on the same computer (taking over, going back) |

Old and new Holm can be signed in to one account at the same time on different computers (ACC-020). Everything below
is therefore what 2.10.1 writes and what it accepts.

## 2. Keys from email and password

### 2.1 Email

The email is normalized before every use (key derivation, sign-up, sign-in), in this order:

1. trim white space at both ends (`char.IsWhiteSpace`, `formats-basics` 7.3 step 2);
2. Unicode normalization form C (NFC);
3. lower case by .NET's invariant culture: a simple, per-unit mapping. It differs from Rust's `str::to_lowercase` in two
   ways that matter: `İ` (U+0130) stays U+0130, and capital sigma `Σ` (U+03A3) always becomes `σ` (U+03C3), also at the
   end of a word, never `ς`. A character beyond U+FFFF is not changed (it is two surrogate units, which have no case).
   New Holm must use a per-unit table of the invariant simple lower-case mapping taken from .NET 10, not Rust's
   function. *Not found:* a measured list of every unit where the two differ; section 10 names the job.

### 2.2 Derivation

```
password_bytes = UTF-8( NFC(password) )               -- not trimmed; spaces count
salt           = UTF-8( "holm-account-v1:" + normalized_email )
master         = PBKDF2-HMAC-SHA256(password_bytes, salt, 600000 rounds, 32 bytes)
sign_in        = HKDF-Expand-SHA256(PRK = master, info = "holm sign-in", 32 bytes)
vault_key      = HKDF-Expand-SHA256(PRK = master, info = "holm vault", 32 bytes)
sign_in_secret = base64url(sign_in) without padding   -- 43 characters
```

HKDF here is only the *expand* step of RFC 5869, with `master` used directly as the pseudo-random key; there is no
extract step and no salt. With 32 output bytes this is one HMAC-SHA256 over `info || 01`. The info texts are ASCII:
`holm sign-in` is `68 6F 6C 6D 20 73 69 67 6E 2D 69 6E`, `holm vault` is `68 6F 6C 6D 20 76 61 75 6C 74`.

The sign-in secret is sent to the service as the password. The password itself, `master` and `vault_key` are never
sent. New Holm wipes `master`, `sign_in` and the password bytes after use (CRY-031).

**Form checks, before anything is derived or sent** (their order and texts: `account-sync.md` A1, B1). The email, trimmed
as typed, holds `@` and is at least 5 UTF-16 units long. The password is at least 10 UTF-16 units long, counted on the
text **as typed**, before NFC and without trimming (ACC-004), at sign-up and at sign-in. A decomposed `ä` therefore counts
2 and an emoji beyond U+FFFF counts 2. *Password again* is compared with the password as typed.

### 2.3 Vectors (*computed*)

| ID | Input | Result |
| --- | --- | --- |
| K1 | email ` Test@Example.COM` + tab | `test@example.com` |
| K2 | email `İSTANBUL@EXAMPLE.COM` | U+0130 then `stanbul@example.com` |
| K3 | email `ODYSSEUΣ@EXAMPLE.COM` | `odysseuσ@example.com` (U+03C3) |
| K4 | email `A` U+0308 `@EXAMPLE.COM` | `ä@example.com` (U+00E4) |
| K5 | email `test@example.com`, password `Correct horse 1` | sign-in secret `1WjLZDlvUytWN80Q4MFU15VJslE_8K1Ne1zJGbdyFcA`, vault key `845BFB601826377CECE51F49C9D9AE5940D31A54DED685FB920CE892DF1BF3FF` |
| K6 | email as K1, password as K5 | the same as K5 |
| K7 | email `test@example.com`, password `p` U+00E4 `ss` | sign-in secret `J1lh1a49p35E0yqQR5zqpY-6xQ7zJiPapAH0xdaUtL8`, vault key `72B46EFF29C105A54CEF5A335A0E217DB7626D52CA90F35E3B27A2B8BB0A4C0C` |
| K8 | as K7, password `pa` U+0308 `ss` | the same as K7 |

## 3. Sealed text

Used for the vault and for every section.

### 3.1 Layout

```
sealed text = "v1." + base64url( nonce[12] || tag[16] || ciphertext[n] )   -- no padding
```

| Part | Length | Content |
| --- | --- | --- |
| `v1.` | 3 | ASCII `76 31 2E`, the format mark |
| nonce | 12 | random for every sealing |
| tag | 16 | AES-256-GCM tag, **before** the ciphertext (Rust's `aes-gcm` puts it after: move it) |
| ciphertext | n ≥ 0 | AES-256-GCM of the plain bytes, same length |

The associated data is the UTF-8 of a context text:

| What | Key | Context | Plain bytes |
| --- | --- | --- | --- |
| Vault | vault key (2.2) | `vault:` + uid | the 32-byte data key |
| Section | data key | `data:` + uid + `/` + section name | the section JSON (section 5), UTF-8, no byte order mark |

The uid in the context is the uid as the service gave it, not percent-escaped.

### 3.2 Writing

New Holm makes a fresh random nonce for every sealing, encrypts, and writes the text above with base64url without
padding (`formats-basics` 6.4). The data key is 32 random bytes from the system's secure random source, made once per
account.

### 3.3 Reading, checks in this order

1. The text must start with `v1.` (compared by units, case-sensitive). Otherwise: refused, "unknown format".
2. The rest is read as base64url by `formats-basics` 6.4. A failure is refused, "damaged".
3. At least 28 bytes; fewer is refused, "too short".
4. AES-256-GCM open with the context. A wrong key, another uid, another section name or one changed bit is refused.

A refused vault means the password is wrong or the vault belongs to another account: the user reads "The account's data
can't be opened with this password." (ACC-005). A refused section is handled by `account-sync.md` (ACC-018).

### 3.4 Vectors (*computed*)

Test data key `00 01 02 … 1F` (32 bytes counting up), uid `TESTUID0001`, nonce `00 01 … 0B`, vault key of K5.

| ID | What | Result |
| --- | --- | --- |
| S1 | data key sealed as vault | `v1.AAECAwQFBgcICQoLvv7Qahr5NPPzNoMrCC82VKFJngCzPvPsm9Piy-_8-zi2102jdEbIzoAbMydpNied` (83 characters) |
| S2 | profile section P1 (section 5.3) sealed with context `data:TESTUID0001/profile` | `v1.AAECAwQFBgcICQoLobFz_cSxWbqQIikCxQ65xjwgmHqogOAhrxXy-MXLVE_QouZAhQh9RlYSiekxS0PdbX_c3pXjMd4ynEfduKUEGr4wA_kvpMb4BflfdXTP172EXasK8esXVipjml7fvz7YCLr5Hw` |
| R1 | S2 opened with context `data:TESTUID0001/settings` | refused (tag mismatch) |
| R2 | S1 opened with context `vault:TESTUID0002` | refused |
| R3 | S1 without the `v1.` mark, or with `V1.` | refused, unknown format |
| R4 | `v1.` followed by `AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBka` (bytes 00 to 1A, 27 bytes) | refused, too short |
| R5 | S1 with its last character changed from `d` to `e` | refused |
| R6 | `v1.` followed by `A` | refused, damaged (`formats-basics` U5) |

## 4. The account service

The service is project `holm-accounts`. Its web API key names the project and is public by design (it is no secret; the
server rules of section 6 protect the data). It is a constant in the source of `holm-account`, as in 2.10.1, whose public
source holds it beside the project name; whoever builds that crate copies it from there once. It is not repeated in these
documents, and no build step or workflow secret supplies it. A build with an empty constant, a self-test and an automated
test never contact the service (ACC-001).

### 4.1 Every request

| Property | Value |
| --- | --- |
| Scheme | HTTPS only; no redirect is followed |
| `User-Agent` | `Holm-Account/1` |
| Body | JSON with the default encoder (`formats-basics` 3.1), compact, `Content-Type: application/json; charset=utf-8`; the token refresh is the exception (4.3) |
| `Authorization` | `Bearer ` + ID token, on every Firestore request |
| Time limit | 30 s per request |
| Answer | read at most 2,097,152 bytes; more is an error "The Holm account service answered with too much data." |
| Refused | any HTTP status outside 200 to 299 (a redirect included); its code is found by 4.6 |

The default encoder writes `+` in an email as `\u002B`; the service reads it as the same email.

### 4.2 Sign-up and sign-in

```
POST https://identitytoolkit.googleapis.com/v1/accounts:signUp?key={api key, percent-escaped}
POST https://identitytoolkit.googleapis.com/v1/accounts:signInWithPassword?key={api key, percent-escaped}
body: {"email":"<normalized email>","password":"<sign-in secret>","returnSecureToken":true}
```

Taken from the answer (a missing text member is an error "Firebase's answer is missing <name>."):

| Member | Use |
| --- | --- |
| `localId` | uid |
| `email` | not used; `account.json` keeps the email that was sent (normalized, 2.1) |
| `idToken` | Bearer token for Firestore |
| `refreshToken` | kept sealed in `account.json` |
| `expiresIn` | text with whole seconds; if it is not a whole number, 3600. The token counts as expired 2 minutes before |

### 4.3 Renewing the ID token

```
POST https://securetoken.googleapis.com/v1/token?key={api key, percent-escaped}
Content-Type: application/x-www-form-urlencoded
body: grant_type=refresh_token&refresh_token=<refresh token, form-escaped>
```

*Form-escaped* is the usual `application/x-www-form-urlencoded` form: a blank is `+`, every other character outside
`A-Z a-z 0-9 - _ . ~` is `%XX` of its UTF-8 bytes. A successful answer without a JSON body is an error "Firebase gave no
answer." (a refused one goes by 4.6). A missing member is the error of 4.2 with its name. From the answer: `user_id` (must equal the uid in `account.json`, else the user counts as signed out), `id_token`,
`refresh_token`, `expires_in` (as `expiresIn`). The email is not taken from this answer; the one in `account.json` stays. A new refresh token is sealed and saved in `account.json` at once
(ACC-008).

### 4.4 Deleting the sign-in

```
POST https://identitytoolkit.googleapis.com/v1/accounts:delete?key={api key, percent-escaped}
body: {"idToken":"<ID token>"}
```

### 4.5 Documents

Base address `https://firestore.googleapis.com/v1/projects/holm-accounts/databases/(default)/documents`, then `/` and
the document path. The uid and the section name are percent-escaped as by .NET `Uri.EscapeDataString` (RFC 3986:
everything except `A-Z a-z 0-9 - _ . ~` as `%XX` with capital hex digits of its UTF-8 bytes).

| Document | Path | Only field |
| --- | --- | --- |
| Vault | `users/{uid}` | `vault`: sealed text (3) |
| Section | `users/{uid}/sync/{section}` | `data`: sealed text (3) |

**Path check before every request** (also for a path new Holm builds itself): not empty, at most 1,024 units, no white
space, control character, `?`, `#` or `\`; split at `/`; no segment empty; every `%` starts a two-hex-digit escape; each
segment, unescaped, is not empty, not `.` or `..`, holds no `..`, and none of white space, controls, `/ \ ? # %`. A path
that fails is not sent.

**Read:** `GET {base}/{path}`. Answer: a Firestore document. Only `fields.<name>.stringValue` texts are taken; other
field kinds are ignored. `updateTime` (a text such as `2026-12-27T08:05:03.123456Z`) is kept exactly as received for the
next write. An error with code `NOT_FOUND` (4.6) means "no document". A successful answer that is not such a document
(no JSON object, or no `updateTime` text) is an error of the request. A document without its field (`vault` or `data`, as
a text) counts as no vault or a missing section, and the next write of it uses that document's `updateTime`.

**Write:** `PATCH {base}/{path}?{precondition}` with body `{"fields":{"<name>":{"stringValue":"<sealed text>"}}}`, one
field only. The precondition is:

- `currentDocument.exists=false` when the last read found no document;
- `currentDocument.updateTime=` + the `updateTime` of the last read, percent-escaped (`:` is `%3A`), otherwise.

The error codes `FAILED_PRECONDITION`, `ALREADY_EXISTS` and `NOT_FOUND` mean "someone else wrote it meanwhile": read
again, merge, write again (ACC-010). On the **vault** write, `PERMISSION_DENIED` means the same: the rules refuse to
replace a stored vault, and the service may answer a second writer so (ACC-005). The PATCH has no update mask, so it
replaces the whole document.

**Delete:** `DELETE {base}/{path}`. `NOT_FOUND` counts as done.

### 4.6 Error answers

The code of a refused request is found in this order:

1. `error.message` is a text: cut it at the first ` : ` (space, colon, space), trim; if what is left matches
   `^[A-Z_]+$`, that is the code (Authentication answers `{"error":{"message":"EMAIL_EXISTS"}}`, sometimes followed
   by ` : ` and words);
2. else `error.status` is a text: that is the code (Firestore answers `{"error":{"status":"FAILED_PRECONDITION"}}`);
3. else HTTP 404 gives `NOT_FOUND`, any other status its number as text (`"500"`).

An answer that is not JSON counts as having no `error`. No connection or a time-out has no code. The texts the user
reads for each code are owned by ACC-018 and `account-sync.md`; 2.10.1 uses:

| Code | Text |
| --- | --- |
| `EMAIL_EXISTS` | There is already a Holm account with this email. Sign in instead. |
| `INVALID_LOGIN_CREDENTIALS`, `EMAIL_NOT_FOUND`, `INVALID_PASSWORD` | The email or the password is wrong. |
| `INVALID_EMAIL` | That isn't an email address. |
| `USER_DISABLED` | This Holm account has been switched off. |
| `TOO_MANY_ATTEMPTS_TRY_LATER` | Too many tries. Wait a few minutes and try again. |
| `TOKEN_EXPIRED`, `INVALID_REFRESH_TOKEN`, `INVALID_ID_TOKEN`, `USER_NOT_FOUND` | You were signed out. Sign in again. |
| `OPERATION_NOT_ALLOWED` | Signing in with email isn't switched on for the Holm account service yet. |
| `PERMISSION_DENIED`, `UNAUTHENTICATED` | The Holm account service refused this. Sign in again. |
| no connection | Couldn't reach the Holm account service. Check the internet connection. |
| any other | The Holm account service answered with an error (`<code>`). |

### 4.7 Order of requests

The steps and what the user sees are `account-sync.md`'s; this table is the order on the wire.

| Action | Requests, in order |
| --- | --- |
| Sign-up | `signUp`; new data key; write vault with `exists=false`; if that write is not confirmed, read the vault and use a stored one that opens; then a first sync. With no confirmed vault, nothing else is sent |
| Sign-in | `signInWithPassword`; read vault. A `vault` field: open it (3.3), then a first sync. None: read the five sections. None of them there: new data key, write vault with the precondition of the vault read, on a collision read the vault again (at most 4 times). Some there: ask the user first; only after *Start afresh* delete the five sections and write the new vault |
| Sync | read the vault and the five sections (in parallel); merge (`account-sync.md`); write each changed one in the order `identity`, `friends`, `profile`, `settings`, `achievements`, each with the precondition of its own read; a refused precondition starts the whole round again, at most 4 rounds per sync. With no vault nothing is written |
| Delete account | `signInWithPassword` with the password asked again; delete the five sections in the order above; delete the vault; `accounts:delete` |

## 5. Section JSON

Every section is written with the **relaxed encoder** (`formats-basics` 3.2), compact, members in the order given,
`null` written out, names exactly as below (case-sensitive). The plain bytes are UTF-8 without a byte order mark; a byte order mark in the plain bytes is
refused (vector J-BOM below). Reading follows `formats-basics` section 5: unknown members are ignored, a missing member
keeps the default given here.

**Order in objects and lists** (`Values`, `Stamps`, `Counters`, `Unlocked`, `Friends`, `Removed`): the order of the
section as it was read is kept; names or entries it does not hold are added after them. New settings names come in the
order of the table in 5.1 (so a new section has exactly that order, which is also what 2.10.1 writes), new friends in this
computer's order. Order alone is never a difference (ACC-020).

**Wrong forms.** A `null` where this section shows an object or a list, a `null` list entry, or a value of another kind than
shown (`formats-basics` 5) makes the whole section **unreadable**: nothing is taken from it and nothing is written over it
(ACC-018). `null` is allowed only where a member or setting below says so. 2.10.1 never writes these forms.

A section whose plain JSON is the single value `null` reads as "the account does not have this section".

### 5.1 `settings`

```
{"Values":{<name>:<value>,…},"Stamps":{<name>:<stamp>,…}}
```

| Member | Type | Default |
| --- | --- | --- |
| `Values` | object: setting name → any JSON value | empty |
| `Stamps` | object: setting name → whole number (`long`), Unix ms; 0 means "never changed since this computer joined" | empty |

New Holm writes exactly the 76 names below in both objects (ACC-021), ordered as said above. Each value is the relaxed JSON of
the setting with the kind given; `null` only for `Ai`, never for a list. A received name outside this list is ignored
and not written back. A name missing in `Stamps` reads as stamp 0. A name missing in `Values` means "the account does not
have it".

| # | Name | Kind | 2.10.1 default |
| --- | --- | --- | --- |
| 1 | `Animations` | switch | `true` |
| 2 | `Bounce` | switch | `true` |
| 3 | `BounceLevel` | number (`double`, `formats-basics` 3.3) | `1` |
| 4 | `ReactiveEqualizer` | switch | `true` |
| 5 | `Lyrics` | switch | `false` |
| 6 | `MiniIdle` | switch | `false` |
| 7 | `Draggable` | switch | `false` |
| 8 | `HideOverBrowsers` | switch | `false` |
| 9 | `MediaControls` | switch | `true` |
| 10 | `CheckForUpdatesAutomatically` | switch | `true` |
| 11 | `Ai` | text or `null` | `"claude"` |
| 12 | `Messages` | switch | `true` |
| 13 | `MutedApps` | list of texts | `[]` |
| 14 | `QuietHours` | switch | `false` |
| 15 | `QuietFrom` | text | `"22:00"` |
| 16 | `QuietUntil` | text | `"07:00"` |
| 17 | `QuietVips` | list of texts | `[]` |
| 18 | `Downloads` | switch | `true` |
| 19 | `Vpn` | switch | `true` |
| 20 | `Privacy` | switch | `true` |
| 21 | `Calls` | switch | `true` |
| 22 | `PauseForCalls` | switch | `true` |
| 23 | `Screenshots` | switch | `true` |
| 24 | `ScreenshotText` | switch | `true` |
| 25 | `SleepTimer` | switch | `true` |
| 26 | `Notes` | switch | `true` |
| 27 | `Reminders` | switch | `true` |
| 28 | `Calculator` | switch | `true` |
| 29 | `CalculatorKeypad` | switch | `false` |
| 30 | `CalculatorScientific` | switch | `false` |
| 31 | `WebSearch` | switch | `true` |
| 32 | `SearchEngine` | text | `"google"` |
| 33 | `ClipboardHistory` | switch | `true` |
| 34 | `AppVolume` | switch | `true` |
| 35 | `ClearPasswords` | switch | `true` |
| 36 | `ColorPicker` | switch | `true` |
| 37 | `Focumon` | switch | `true` |
| 38 | `Totp` | switch | `true` |
| 39 | `CapsLock` | switch | `true` |
| 40 | `AllNotifications` | switch | `false` |
| 41 | `TeamsPopups` | switch | `true` |
| 42 | `SpotifyPopups` | switch | `false` |
| 43 | `ClosedNotchMessages` | switch | `true` |
| 44 | `NotchOnlyPopups` | switch | `false` |
| 45 | `Dictation` | switch | `false` |
| 46 | `HotKey` | switch | `true` |
| 47 | `DiskWarning` | switch | `true` |
| 48 | `UsbDrives` | switch | `true` |
| 49 | `Connectivity` | switch | `true` |
| 50 | `Weather` | switch | `true` |
| 51 | `SkyColors` | switch | `true` |
| 52 | `InstrumentLook` | switch | `false` |
| 53 | `AiUsage` | switch | `true` |
| 54 | `AiRings` | switch | `true` |
| 55 | `ClockShowSeconds` | switch | `true` |
| 56 | `ClockShowDate` | switch | `true` |
| 57 | `ClockShowMedia` | switch | `true` |
| 58 | `ClockStyle` | text | `"light"` |
| 59 | `ClockColor` | text | `"white"` |
| 60 | `WeatherAutoLocation` | switch | `true` |
| 61 | `Beam` | switch | `true` |
| 62 | `AchievementPopups` | switch | `true` |
| 63 | `ShareActivity` | switch | `true` |
| 64 | `ChatPopups` | switch | `true` |
| 65 | `QuickReactions` | list of texts | `["❤️","😂","😮","😢","😡","👍"]` |
| 66 | `Waves` | switch | `true` |
| 67 | `SendFolders` | switch | `true` |
| 68 | `BeamText` | switch | `true` |
| 69 | `SendLater` | switch | `true` |
| 70 | `HomeSections` | list of texts | `[]` |
| 71 | `HomeHidden` | list of texts | `[]` |
| 72 | `HomeSwapped` | list of texts | `[]` |
| 73 | `HomeTools` | list of texts | `[]` |
| 74 | `HomeHiddenTools` | list of texts | `[]` |
| 75 | `ShowVerity` | switch | `false` |
| 76 | `VerityInClosedNotch` | switch | `false` |

Names here are the setting names, not those of `settings.json`: the account says `Messages` and `Beam` where
`settings.json` says `TeamsMessages` and `AirDrop` (ACC-011). `TeamsPopups` has no other name.

**`Ai` = `custom` and no `Ai` in the account.** An account entry is never overwritten with `custom` (ACC-011). When the
account has no `Ai` at all, new Holm writes the text `"custom"` with stamp 0, as 2.10.1 stores it: no computer, old or new,
takes it over. It must not write `null` there, which a joining computer would take as "no AI button".

**Raw text is compared.** 2.10.1 decides "changed" and breaks equal stamps by comparing raw texts unit by unit
(`formats-basics` 2.4), not values. Therefore new Holm writes every value it produces itself in exactly the relaxed form:
`true`/`false`; `BounceLevel` by `formats-basics` 3.3 (`1`, not `1.0`; `1.5`); texts and lists with the relaxed escapes
(an emoji beyond U+FFFF as `\uD83D\uDE02`, `❤` U+2764 and U+FE0F as they are, `ä < > & ' +` as they are). A value that
new Holm passes on unchanged from what it read is written with the raw text it had there, character for character;
`account-sync.md` decides when a section
is written at all (ACC-020).

### 5.2 `achievements`

```
{"Counters":{<name>:<long>,…},"Unlocked":{<id>:<long>,…},"StreakDay":<text or null>}
```

| Member | Type | Default |
| --- | --- | --- |
| `Counters` | object: counter name → whole number | empty |
| `Unlocked` | object: trophy id → Unix time in **seconds** | empty |
| `StreakDay` | `yyyy-MM-dd` in the Gregorian calendar, or `null` | `null` |

Names this version does not know are kept and written back (ACC-014). The counter and trophy names are those of
`achievements.json` (`formats-files`).

### 5.3 `profile`

```
{"Name":<text or null>,"Status":<text or null>,"Color":<text or null>,"Picture":<text or null>,"Stamp":<long>}
```

| Member | Rule when read (before it is used here) | Default |
| --- | --- | --- |
| `Name` | one clean line of at most 40 characters (`formats-basics` 7.3) | `null` |
| `Status` | one clean line of at most 60 characters | `null` |
| `Color` | exactly `#` and six hex digits, then ASCII upper case; else `null` | `null` |
| `Picture` | standard Base64 of a picture, checked as in 5.6; else `null` | `null` |
| `Stamp` | Unix ms of the last profile edit | `0` |

**Profile hash**: SHA-256 of the UTF-8 of `Name + LF + Status + LF + Color + LF + Picture` (a `null` member is the empty
text), written as 64 **capital** hex digits. It is taken over the four texts exactly as they stand in the profile meant:

| Use (`account-sync.md` M2) | Hashed profile |
| --- | --- |
| this computer's, and `ProfileHash` in `account.json` | the values stored in `settings.json`, after the merge for `ProfileHash` |
| "is the account's profile the same as this one?" | the account's, cleaned by the rules above |
| the winner at equal stamps | the account's **as received**, not cleaned (as 2.10.1, so old and new Holm choose alike) |

### 5.4 `friends`

```
{"Friends":[{"Name":…,"Topic":…,"Key":…,"Server":…,"Picture":…,"Status":…,"Color":…,"Added":…},…],"Removed":{<key>:<long>,…}}
```

| Member | Type | Default |
| --- | --- | --- |
| `Friends` | list of entries, ordered as said at the start of section 5 | empty |
| entry `Name` | text | `""` |
| entry `Topic` | text: the friend's inbox name | `""` |
| entry `Key` | text: base64url of the friend's public key as SPKI (`formats-identity`) | `""` |
| entry `Server` | text or `null`: the friend's relay | `null` |
| entry `Picture`, `Status`, `Color` | text or `null` | `null` |
| entry `Added` | Unix ms when the friend was last added on any computer | `0` |
| `Removed` | object: friend key → Unix ms of the removal; when written, an entry is left out if it is not later than now minus 365 days (365 × 86,400,000 ms) or if that friend is in `Friends` | empty |

An entry read from the account is used only after these checks, in this order; an entry that fails one of the first two
is skipped and the others still count (ACC-015):

1. `Key`: trimmed, read as base64url (`formats-basics` 6.4), must be a valid P-256 public key in SPKI form; it is
   then written again as base64url without padding (its canonical form, used for every comparison).
2. `Topic`: trimmed, must match `^[A-Za-z0-9_-]{1,64}$`.
3. `Name`: one clean line of at most 40 characters; empty or `null` becomes `Friend`.
4. `Server`: `null` or only white space is `null`; else trimmed and every `/` at the end removed. The text is kept, as it
   then stands, only if all of this holds, else `null`: 8 to 2,048 units; no white space or control character; no `@`, `?`
   or `#`; an absolute `https` address on port 443 with no path other than `/`; the host is an IP address that is public
   (`dialler.md`, *Public address*) or a DNS name that, without a final dot, has a dot, is not `localhost` and does not end
   in `.local`, `.localhost`, `.lan`, `.internal`, `.home`, `.test` or `.invalid`. No name is looked up here.
5. `Picture` as 5.6, `Status` as a clean line of at most 60, `Color` as in 5.3.

A key in `Removed` is put into its canonical form if it can be; otherwise it is used as written.

**Duplicates and skipped entries.** Entries with one canonical key count as one friend: the latest `Added` of them; name,
topic and relay from the first; picture, status and colour from the first that has one. A written section holds one such
entry, at the first one's place. Of two `Removed` keys with one canonical form the later time counts. A skipped entry is
written back at its place with its raw text when the section is written (2.10.1 drops it), and causes no write by itself.

### 5.5 `identity`

```
{"Topic":<text>,"Server":<text or null>,"Key":<text>,"Stamp":<long>}
```

| Member | Type | Default |
| --- | --- | --- |
| `Topic` | own inbox name, `^[A-Za-z0-9_-]{1,64}$` | `""` |
| `Server` | own relay address, or `null` | `null` |
| `Key` | own private key, PKCS#8 (`formats-basics` 8.1), **standard** Base64 with padding | `""` |
| `Stamp` | Unix ms of the last upload of the identity; `0` before | `0` |

**Identity fingerprint**: `Topic + "|" + base64url(SPKI of the public key of Key)`, the SPKI form of `formats-identity`.
Two identities are the same when their fingerprints are equal. A section whose topic does not match the pattern, or whose
key is not a valid P-256 private key (empty included), is refused: it counts as unreadable, so nothing is taken from it and
nothing is uploaded over it (`account-sync.md` I2). It has no fingerprint.

`Server` as written by 2.10.1 is the `FriendsServer` of `settings.json` exactly as stored: `null` for a user on Holm's
relay (or ntfy), else the own relay's address. New Holm writes the same and never puts Holm's relay address there itself.
How a received value is taken over is `account-sync.md` I2 and `dialler.md` step 3.

### 5.6 Picture check (profile and friends)

On a text that is `null` or only white space: `null`. Otherwise trim it; longer than 131,072 units: `null`; read as
standard Base64 (`formats-basics` 6.2); failure, 0 bytes or more than 65,536 bytes: `null`. Then the bytes must be one of
these, with width and height each 1 to 512, else `null`:

| Kind | Header | Size taken from |
| --- | --- | --- |
| PNG | `89 50 4E 47 0D 0A 1A 0A`, bytes 12-15 `IHDR`, at least 24 bytes | big-endian 32-bit at 16 (width) and 20 (height) |
| JPEG | `FF D8 FF`, at least 4 bytes | the first start-of-frame marker (C0-C3, C5-C7, C9-CB, CD-CF), by the walk below |
| WebP `VP8 ` | `RIFF`, bytes 8-11 `WEBP`, 12-15 `VP8 `, at least 30 bytes | bytes 23-25 must be `9D 01 2A`; little-endian 16-bit at 26 and 28, low 14 bits |
| WebP `VP8L` | as above with `VP8L`, at least 25 bytes | byte 20 must be `2F`; little-endian 32-bit at 21: width = bits 0-13 plus 1, height = bits 14-27 plus 1 |
| WebP `VP8X` | as above with `VP8X`, at least 30 bytes | little-endian 32-bit at 16 at least 10; 24-bit little-endian at 24 and 27, each plus 1 |
| GIF | `GIF87a` or `GIF89a`, at least 10 bytes | little-endian 16-bit at 6 and 8 |

The text taken is the trimmed text as received.

**JPEG walk.** Start at byte 2 and repeat while at least 2 bytes remain: the byte must be `FF`, else `null`; skip it and
any further `FF` (fill); the next byte is the marker. `D8`, `01` and `D0`-`D7` have no length: go on. `D9` or `DA`: `null`.
Otherwise the next two bytes are the segment length, big-endian, counting themselves; below 2 or reaching past the end:
`null`. For a start-of-frame marker the length must be at least 7; with offsets counted from the **first length byte**,
height is the big-endian 16-bit at 3 and width at 5. Any other marker: move forward by the length. Running out: `null`.

### 5.7 Vectors (*computed*)

| ID | Content | JSON |
| --- | --- | --- |
| P1 | profile: Name `Test`, Status null, Color `#FF8800`, Picture null, Stamp 1767000000000 | `{"Name":"Test","Status":null,"Color":"#FF8800","Picture":null,"Stamp":1767000000000}` |
| H1 | profile hash of P1 | `4BCC1A51E9148CF5E5384C8E10A583D25433B7801D77808B24BBC59C0AB79802` |
| G1 | part of a settings section: `BounceLevel` 1, `Ai` null, `SearchEngine` `<ä>&'+"`, the default `QuickReactions`, `MutedApps` empty, `Bounce` true; stamps 1767000000000 and 0 | `{"Values":{"BounceLevel":1,"Ai":null,"SearchEngine":"<ä>&'+\"","QuickReactions":["❤️","\uD83D\uDE02","\uD83D\uDE2E","\uD83D\uDE22","\uD83D\uDE21","\uD83D\uDC4D"],"MutedApps":[],"Bounce":true},"Stamps":{"BounceLevel":1767000000000,"Ai":0}}` |
| A1 | achievements: `Songs` 70, `FirstSong` at 300 s, streak `2026-11-17` | `{"Counters":{"Songs":70},"Unlocked":{"FirstSong":300},"StreakDay":"2026-11-17"}` |
| F1 | friends: Lena, topic `abc_DEF-123`, public test key A (`formats-identity` P1), added 1767000000000; test key B removed | `{"Friends":[{"Name":"Lena","Topic":"abc_DEF-123","Key":"MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ","Server":null,"Picture":null,"Status":null,"Color":null,"Added":1767000000000}],"Removed":{"MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEFsJKwAEz0F1yHLivRKOq8eXdGBNaH71PSaRAYV43nl_gSaz3ukFTRLbaX6XrIN4WDfONtGbiPM5KwYThKxiIEQ":1766000000000}}` |
| I1 | identity with test key A (`formats-identity` K1) | `{"Topic":"abc_DEF-123","Server":null,"Key":"MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgjHlXHjYUF4uEfQ79k5ln5WdqrOSX9nXOJuujD3NYJWehRANCAARW3Es66pbtX16UIsiZfUa+dIeh7pp4RWS/NgrqxUWp6p77bGPA0udfH1ScqBRRgsXil9wUoeQdNl9NHSGOgzW1","Stamp":1767000000000}` |
| I1F | fingerprint of I1 | `abc_DEF-123\|MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ` |
| J-BOM | plain bytes `EF BB BF 7B 7D` as a section | refused |
| J-F1 | F1 read with the entry's key changed to `KEY` | skipped (not a P-256 key); the section still counts |
| J-N | plain JSON `null` | the account does not have the section |

G1 shows the encoder only; a real settings section has all 76 names. F1, I1 and I1F are put together from the key vectors
of `formats-identity`, not produced by a serializer (section 10).

## 6. Server rules

The rules of 2.10.1's repository, which the service is believed to run (owner's *Check 1* in the account chapter):

| Document | Allowed for the signed-in owner only (uid 1 to 128 characters, equal to the token's) |
| --- | --- |
| `users/{uid}` | get, delete; create with exactly one field `vault`; update only if the stored document has no `vault` yet |
| `users/{uid}/sync/{section}` | get, delete, create, update, only for the five section names |
| everything else, listing included | nothing |

A written field must be the only field, a text, match `^v1\.[A-Za-z0-9_-]+$`, and have a length (in characters,
`v1.` included) within:

| Field | Minimum | Maximum |
| --- | --- | --- |
| `vault` | 83 | 200 |
| `data` of `identity` | 42 | 4,096 |
| `data` of `achievements` | 42 | 65,536 |
| `data` of `settings`, `profile` | 42 | 131,072 |
| `data` of `friends` | 42 | 524,288 |

So a vault text is always exactly 83 characters (32-byte key), and a section needs at least 1 byte of plain JSON. New
Holm checks the length of every sealed text against this table before sending and names the section that is too large
(ACC-018). A stored vault cannot be replaced, so there is no change of password (ACC-019).

## 7. `account.json`

In the data folder, next to `settings.json`. Written with the **relaxed encoder**, compact, `null` written, C# names,
no byte order mark (reading skips one, `formats-basics` 2.2). How the file is written atomically and with private
permissions is in `formats-files`. Old Holm writes it only while signed in; signing out deletes it.

| Member | Type | Meaning |
| --- | --- | --- |
| `Email` | text or `null` | new Holm: the normalized email it sent (2.1). 2.10.1: the email as the service returned it. Before keys are derived from it again, it is normalized by 2.1 |
| `Uid` | text or `null` | uid; `null` or a missing file means signed out |
| `RefreshToken` | text or `null` | standard Base64 of the refresh token's UTF-8, sealed for this user with the purpose bytes `Holm account` (`48 6F 6C 6D 20 61 63 63 6F 75 6E 74`) by the user seal of `formats-files` |
| `DataKey` | text or `null` | standard Base64 of the 32-byte data key, sealed the same way |
| `LastSync` | whole number or `null` | Unix time in **seconds** of the last sync that ended without a problem |
| `State` | object | the memory of the last sync, below |

`State`:

| Member | Type | Default |
| --- | --- | --- |
| `SettingsValues` | object: setting name → raw JSON value last synced | empty |
| `SettingsStamps` | object: setting name → Unix ms | empty |
| `ProfileHash` | text (5.3) or `null`; `null` means no sync of the profile yet | `null` |
| `ProfileStamp` | Unix ms | `0` |
| `FriendsAdded` | object: friend key → Unix ms | empty |
| `FriendsKnown` | list of friend keys present after the last sync | empty |
| `FriendsRemoved` | object: friend key → Unix ms | empty |
| `IdentityFingerprint` | text (5.5) or `null` | `null` |
| `IdentityStamp` | Unix ms; written, never used for a decision | `0` |

**Raw text in `SettingsValues`.** 2.10.1 compares the raw text of each value here, as it stands in the file, with the
relaxed text of the current setting. A different escape (`\u00E4` for `ä`), number form (`1.0`) or spacing counts as a
change made on this computer, gets a new stamp and overwrites the account. When 2.10.1 writes the file again it writes
texts in the relaxed form and numbers as they were read.

So new Holm writes here, for each name, the relaxed text (5.1) of the value **this computer has** after the merge. Where
the account keeps another value on purpose (an unreadable one, `Ai` = `custom`), this is still the local value, never the
account's text; the stamp beside it is the merged one (`account-sync.md` M1). Reading a file that 2.10.1 wrote, new Holm
compares an entry with the current setting **by value**, so another number form or escape is no change (ACC-020). Raw texts
are compared only in the tie rule between the account and this computer (`account-sync.md` M1).

Reading: unknown members are ignored; a missing or `null` `State`, and a missing or `null` member of `State`, give the
default. A file that is not JSON, or a member of another kind than shown, refuses the whole file, not only that member
(as 2.10.1; `formats-basics` 5.13); what the user then sees is ACC-008 and SET-017.

### 7.1 Vectors (*computed*)

| ID | Content | Text |
| --- | --- | --- |
| AJ1 | signed in, two synced settings, sealed members replaced by the test text `AAAA` | `{"Email":"test@example.com","Uid":"TESTUID0001","RefreshToken":"AAAA","DataKey":"AAAA","LastSync":1767000000,"State":{"SettingsValues":{"Bounce":true,"BounceLevel":1.5},"SettingsStamps":{"Bounce":0,"BounceLevel":1767000000000},"ProfileHash":"4BCC1A51E9148CF5E5384C8E10A583D25433B7801D77808B24BBC59C0AB79802","ProfileStamp":0,"FriendsAdded":{},"FriendsKnown":[],"FriendsRemoved":{},"IdentityFingerprint":null,"IdentityStamp":0}}` |
| AJ2 | `SettingsValues` holds `"SearchEngine":"\u0067oogle"` and the setting is `google` | counts as a change in 2.10.1; new Holm never writes this form |

A complete `account.json` with real sealed members needs the user seal of `formats-files` and is *missing*.

## 8. Limits

| Limit | Value | Source |
| --- | --- | --- |
| PBKDF2 rounds | 600,000 | 2.2 |
| Data key, vault key, sign-in bytes | 32 bytes each | 2.2, 3.2 |
| Nonce, tag | 12, 16 bytes | 3.1 |
| Sealed text lengths | table of section 6 | server rules |
| Answer size | 2,097,152 bytes | 4.1 |
| Request time | 30 s | 4.1 |
| Document path | 1,024 units | 4.5 |
| Name, status | 40, 60 characters | 5.3 |
| Picture | 65,536 bytes, 131,072 units of Base64, 1 to 512 pixels a side | 5.6 |
| Topic | 1 to 64 of `A-Z a-z 0-9 _ -` | 5.4 |
| Removals kept | 365 days | 5.4 |
| Settings | exactly 76 names | 5.1 |

## 9. What new Holm writes differently from 2.10.1

The layout is the same on the wire and on disk. Contents differ in three places: `Email` in `account.json` (section 7),
`Ai` only as 5.1 says, and skipped friend entries stay in the section (5.4). The fixes of the account chapter (checking the vault write, not syncing after a failed
load, keeping unreadable sections) change when something is written, not its form.

## 10. Open points

| Point | Test that settles it |
| --- | --- |
| All vectors are *computed*, none *recorded* | CI job *reference data* (`ci.md`) runs 2.10.1's key derivation, sealing and section serialization on K1-K8, S1-S2, P1, G1, A1, F1, I1, AJ1 and on all 76 settings with emoji, umlauts, whole and broken numbers and empty lists, and compares bytes |
| A complete `account.json` with sealed members; F1, I1 confirmed by a serializer | the same job with a test user seal |
| NFC in Rust and in .NET give the same bytes (their Unicode versions can differ) | the same job normalizes every code point and a set of combining sequences in both and compares |
| Every unit where .NET's invariant lower case differs from Rust's | a .NET 10 program runs `char.ToLowerInvariant` on every unit 0000 to FFFF and writes the pairs that change into the table that new Holm carries; a test compares |
| Every BMP unit where the invariant simple upper case differs from the unit; `same_name` in `holm-base` carries the table (`crypto.md` H) | the same .NET 10 program writes the table with `char.ToUpperInvariant` on every unit 0000 to FFFF; a test compares |
| The live server rules equal section 6 | the owner compares them in the Firebase console (account chapter, *Check 1*); no test may contact the service |
| Exact answers of the service for each error code | recorded once against the Firebase emulator, not the live service |
| Whether a section document can carry fields other than `data` written by some earlier version | not found in 2.10.1; the rules allow only `data`. Reading takes only `data` |
