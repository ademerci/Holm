# Format contract: the Holm account

What the new Holm sends to and stores at the account service, and what it keeps in `account.json`: the keys made from
email and password, the vault, the five sealed sections and their JSON, the stored documents, the sign-in requests and
the local file. Shared rules (JSON encoders, numbers, Base64, base64url, text cleaning, length) are in `formats-basics.md`
and are not repeated. **State:** not finished. Every vector below is *computed* on 2026-12-27: the key and sealing
vectors by a throwaway Python program (`hashlib`, `cryptography`) and checked by a second throwaway program on .NET 10
with the library calls 2.10.1 uses; both gave the same bytes. The JSON vectors come from the .NET program alone, except
F1, I1 and I1F (5.7) and the refusal and example vectors of 4.8 and 5.8, which are put together from the text. No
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
3. lower case by .NET's invariant culture, taken over the whole text (`string.ToLowerInvariant`): a simple mapping, one
   code point to one code point. It differs from Rust's `str::to_lowercase` in two ways that matter: `İ` (U+0130) stays
   U+0130, and capital sigma `Σ` (U+03A3) always becomes `σ` (U+03C3), also at the end of a word, never `ς`. A character
   beyond U+FFFF is lowered too. New Holm must use its own table, not Rust's function. The table is the single-character
   lower-case mapping of Unicode 15.0 (`UnicodeData.txt` of version 15.0.0, field 13) for all code points **without**
   U+0130: 1,432 pairs, 1,172 up to U+FFFF and 260 beyond (in the blocks from U+10400, U+104B0, U+10570, U+10C80,
   U+118A0, U+16E40 and U+1E900). Written one pair per line as `X Y` (each in capital hex with at least four digits,
   ascending, every line ended by LF) the table has SHA-256
   `2614df9c6137d8b8ce09d43e189634014ce53673a6126c34a0b42ad518d55a7a`. Measured with `ToLowerInvariant` on every code
   point's string, .NET 10, Windows, and equal to the table Python makes from Unicode 15.0.0. Letters that got a lower
   case only in a later Unicode version are not changed. Not measured on Linux (section 10).

One function of `holm-crypto`, `normalize_email`, does steps 1 to 3; the keys, the request body and `account.json` all
take its result.

NFC is done with the crate `unicode-normalization`. Unicode never changes the normal form of a text whose characters were
all assigned when it was normalized, so the .NET and Rust versions can differ only for characters newer than the older of
the two; no further rule applies.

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
| K9 | email U+10400 then `@EXAMPLE.COM` | U+10428 then `@example.com` |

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
5. For the vault only: the plain bytes must be exactly 32; any other length is refused, "damaged".

A refused vault means the password is wrong or the vault belongs to another account: the user reads "The account's data
can't be opened with this password." (ACC-005). A refused section is handled by `account-sync.md` (ACC-018).

### 3.4 Vectors (*computed*)

Test data key `00 01 02 … 1F` (32 bytes counting up), uid `TESTUID0001`, nonce `00 01 … 0B`, vault key of K5.

| ID | What | Result |
| --- | --- | --- |
| S1 | data key sealed as vault | `v1.AAECAwQFBgcICQoLvv7Qahr5NPPzNoMrCC82VKFJngCzPvPsm9Piy-_8-zi2102jdEbIzoAbMydpNied` (83 characters) |
| S2 | profile section P1 (section 5.7) sealed with context `data:TESTUID0001/profile` | `v1.AAECAwQFBgcICQoLobFz_cSxWbqQIikCxQ65xjwgmHqogOAhrxXy-MXLVE_QouZAhQh9RlYSiekxS0PdbX_c3pXjMd4ynEfduKUEGr4wA_kvpMb4BflfdXTP172EXasK8esXVipjml7fvz7YCLr5Hw` |
| R1 | S2 opened with context `data:TESTUID0001/settings` | refused (tag mismatch) |
| R2 | S1 opened with context `vault:TESTUID0002` | refused |
| R3 | S1 without the `v1.` mark, or with `V1.` | refused, unknown format |
| R4 | `v1.` followed by `AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBka` (bytes 00 to 1A, 27 bytes) | refused, too short |
| R5 | S1 with its last character changed from `d` to `e` | refused |
| R6 | `v1.` followed by `A` | refused, damaged (`formats-basics` U5) |

## 4. The account service

The service is project `holm-accounts`. Its web API key names the project and is public by design (it is no secret; the
server rules of section 6 protect the data). It is a constant in the source of `holm-account`, as in 2.10.1, whose public
source holds it beside the project name; whoever builds that crate copies it from there once. The new code is written in the
repository that carries the tag `v2.10.1` (commit `575524cac9b09bf85e5816e0dd70369c7547bafd`, public); in its root,
`git grep -h "const string ApiKey" v2.10.1` prints the one line that holds it. A clone without the tag gets it first with
`git fetch origin tag v2.10.1`. The value is the text between the quotes: 39 ASCII
characters whose SHA-256 is `b180e526562e73acb56dc8d7f88a3d6028d2130dfb05862db6859f2b388ea199`; a test compares. It is
not repeated in these documents, and no build step or workflow secret supplies it. A build with an empty constant and a self-test never
contact the service (ACC-001). An automated test never contacts the live service; the account fake and a local emulator (`ci.md`) are not
the service. (The command above is the one deliberate pointer outside `docs/`, because the key is not repeated.)

`holm-account` only builds requests and reads answers; the account job of the program crate sends them
(`account-sync.md`).

### 4.1 Every request

| Property | Value |
| --- | --- |
| Scheme | HTTPS only in a release build (a `dev` build uses plain `http` where the `Account` dev address of `dialler.md` starts with it); no redirect is followed |
| `User-Agent` | `Holm-Account/1` |
| Body | JSON with the default encoder (`formats-basics` 3.1), compact, `Content-Type: application/json; charset=utf-8`; the token refresh is the exception (4.3) |
| `Authorization` | `Bearer ` + ID token, on every Firestore request |
| Time limit | 30 s per request: one deadline for connecting, sending and the whole answer |
| Answer as JSON | read as `formats-basics` section 5, items 1, 2 and 4 (one value, at most 64 levels, no comments, the last name wins; a lone surrogate in a member name is refused); what does not read counts as not JSON |
| Answer | read at most 2,097,152 bytes; more is an error "The Holm account service answered with too much data." |
| Refused | any HTTP status outside 200 to 299 (a redirect included); its code is found by 4.6 |

The default encoder writes `+` in an email as `\u002B`; the service reads it as the same email.

An answer body of the sign-in and document service is turned into text before it is parsed: a byte that is not valid
UTF-8 becomes U+FFFD and the answer is read as usual (the exception of `formats-basics.md` 2.2).

### 4.2 Sign-up and sign-in

```
POST https://identitytoolkit.googleapis.com/v1/accounts:signUp?key={api key, percent-escaped}
POST https://identitytoolkit.googleapis.com/v1/accounts:signInWithPassword?key={api key, percent-escaped}
body: {"email":"<normalized email>","password":"<sign-in secret>","returnSecureToken":true}
```

Taken from the answer. `localId`, `idToken` and `refreshToken` must be non-empty texts; one that is missing, empty or not
a text is the error "Firebase's answer is missing <name>.", with `<name>` the first such member in this order (also when a
2xx answer is not a JSON object, which gives `localId`):

| Member | Use |
| --- | --- |
| `localId` | uid |
| `email` | not used and not required; `account.json` keeps the email that was sent (normalized, 2.1) |
| `idToken` | Bearer token for Firestore |
| `refreshToken` | kept sealed in `account.json` |
| `expiresIn` | text of 1 to 9 ASCII digits, the seconds the token lasts; if it is missing or anything else, 3600. The token counts as expired 2 minutes before |

### 4.3 Renewing the ID token

```
POST https://securetoken.googleapis.com/v1/token?key={api key, percent-escaped}
Content-Type: application/x-www-form-urlencoded
body: grant_type=refresh_token&refresh_token=<refresh token, form-escaped>
```

*Form-escaped* is the usual `application/x-www-form-urlencoded` form: a blank is `+`, every other character outside
`A-Z a-z 0-9 - _ . ~` is `%XX` of its UTF-8 bytes. A successful answer without a JSON body is an error "Firebase gave no
answer." (a refused one goes by 4.6), and a JSON value that is not an object is the error of 4.2 with `user_id`. A `user_id`, `id_token` or `refresh_token` that is missing, empty or not a text is
the error of 4.2 with its name (checked in this order). From the answer: `user_id` (must equal the uid of the signed-in account, else the user counts as signed out), `id_token`,
`refresh_token`, `expires_in` (as `expiresIn`). The email is not taken from this answer; the one in `account.json` stays. A new refresh token is sealed and saved in `account.json` (ACC-008);
when exactly, also during a sign-in when there is no file yet, is `account-sync.md` P4.

### 4.4 Deleting the sign-in

```
POST https://identitytoolkit.googleapis.com/v1/accounts:delete?key={api key, percent-escaped}
body: {"idToken":"<ID token>"}
```

It is done by 4.5 *Confirmed*. A refused answer is a failure with its code (4.6); only `NOT_FOUND` counts as done
(`account-sync.md` D3), `USER_NOT_FOUND` does not.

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
field kinds are ignored, and a `fields` or a field that is not a JSON object counts as not there. `updateTime` (a text such as `2026-12-27T08:05:03.123456Z`) is kept exactly as received for the
next write. An error with code `NOT_FOUND` (4.6) means "no document". A successful answer that is not such a document
(no JSON object, or no `updateTime` text) is an error of the request, "Firebase gave no answer.". A document without its field (`vault` or `data`, as
a text) counts as no vault or a missing section, and the next write of it uses that document's `updateTime`. The same
holds for a section whose plain JSON is `null` (section 5): its next write uses `currentDocument.updateTime`, never
`exists=false`.

**Confirmed:** a write or delete (and `accounts:delete`) is done when the status is 200 to 299. Its body is not looked
at; only the size limit of 4.1 still applies, and an answer over it is a failed request. The next round reads the new
`updateTime`.

**Write:** `PATCH {base}/{path}?{precondition}` with body `{"fields":{"<name>":{"stringValue":"<sealed text>"}}}`, one
field only. The precondition is:

- `currentDocument.exists=false` when the last read found no document;
- `currentDocument.updateTime=` + the `updateTime` of the last read, percent-escaped (`:` is `%3A`), otherwise.

The error codes `FAILED_PRECONDITION`, `ALREADY_EXISTS` and `NOT_FOUND` mean "someone else wrote it meanwhile": read
again, merge, write again (ACC-010). On the **vault** write, a `PERMISSION_DENIED` that stays after the one renewal and
repeat of `account-sync.md` P4 means the same: the rules refuse to replace a stored vault, and the service may answer a
second writer so (ACC-005). The PATCH has no update mask, so it
replaces the whole document.

**Delete:** `DELETE {base}/{path}`. `NOT_FOUND` counts as done.

### 4.6 Error answers

The code of a refused request is found in this order:

1. `error.message` is a text: cut it at the first ` : ` (space, colon, space), trim; if what is left matches
   `^[A-Z_]+$`, that is the code (Authentication answers `{"error":{"message":"EMAIL_EXISTS"}}`, sometimes followed
   by ` : ` and words);
2. else `error.status` is a text: that is the code (Firestore answers `{"error":{"status":"FAILED_PRECONDITION"}}`);
3. else HTTP 404 gives `NOT_FOUND`, any other status its number as text (`"500"`).

The errors that are not a refused status have no code: "Firebase's answer is missing <name>.", "Firebase gave no
answer.", "The Holm account service answered with too much data." and, for a path that is not sent, "Invalid account
document path.". These and the texts below are the English ones; they are translated like every text of Holm
(ACC-018).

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
| Sign-in | `signInWithPassword`; read vault. A `vault` field: open it (3.3), then a first sync. None: read the five sections. None of them there: new data key, write vault with the precondition of the vault read, on a collision read the vault again and take the stored one, at most 4 writes in all (`account-sync.md` B4); while the read again finds no vault, the next write takes that read's precondition and the same data key (nothing is sealed with it yet). A section is *there* when its read gives a document with a `data` text (4.5), whether or not it opens. Some there: ask the user first; only after *Start afresh* read the vault again and, only if there is still none, delete the five sections and write the new vault |
| Sync | read the vault and the five sections (in parallel); merge (`account-sync.md`); write each changed one in the order `identity`, `friends`, `profile`, `settings`, `achievements`, each with the precondition of its own read; a refused precondition starts the whole round again, at most 4 rounds per sync. With no vault nothing is written |
| Delete account | `signInWithPassword` with the password asked again; delete the five sections in the order above; delete the vault; `accounts:delete` |

### 4.8 Examples (*computed* from the text above)

`KEY` stands for the API key. `T` is an ID token, `R` a refresh token.

| ID | What | Text |
| --- | --- | --- |
| Q1 | sign-up body for K5 | `{"email":"test@example.com","password":"1WjLZDlvUytWN80Q4MFU15VJslE_8K1Ne1zJGbdyFcA","returnSecureToken":true}` |
| Q2 | its answer, accepted | `{"localId":"TESTUID0001","idToken":"T","refreshToken":"R","expiresIn":"3600"}` |
| Q3 | answer `{"localId":"TESTUID0001","refreshToken":"R"}` | refused: "Firebase's answer is missing idToken." |
| Q4 | renewal body for refresh token `a b+c` | `grant_type=refresh_token&refresh_token=a+b%2Bc` |
| Q5 | its answer | `{"user_id":"TESTUID0001","id_token":"T","refresh_token":"R","expires_in":"3600"}` |
| Q6 | delete of the sign-in, body | `{"idToken":"T"}` |
| Q7 | first vault write | `PATCH {base}/users/TESTUID0001?currentDocument.exists=false`, body `{"fields":{"vault":{"stringValue":"<S1>"}}}` |
| Q8 | later section write | `PATCH {base}/users/TESTUID0001/sync/profile?currentDocument.updateTime=2026-12-27T08%3A05%3A03.123456Z`, body `{"fields":{"data":{"stringValue":"<S2>"}}}` |
| Q9 | read answer, accepted | `{"name":"x","fields":{"data":{"stringValue":"<S2>"}},"updateTime":"2026-12-27T08:05:03.123456Z"}` |
| Q10 | read answer `{"fields":{}}` | error of the request (no `updateTime`) |
| Q11 | HTTP 400 `{"error":{"message":"WEAK_PASSWORD : some words"}}` | code `WEAK_PASSWORD` |
| Q12 | HTTP 400 `{"error":{"message":"Bad request.","status":"FAILED_PRECONDITION"}}` | code `FAILED_PRECONDITION` |
| Q13 | HTTP 404 with body `x`; HTTP 500 with `{}` | codes `NOT_FOUND`; `500` |
| Q14 | paths accepted | `users/TESTUID0001`, `users/TESTUID0001/sync/settings` |
| Q15 | paths refused, not sent | empty, `users//x`, `users/..`, `users/a%2Fb`, `users/a%2`, `users/a%25`, `users/a b`, `users/a?b`, `users/a#b`, `users/a\b`, 1,025 units |
| Q16 | sign-up answer as Q2 with `expiresIn` missing, `"abc"` or `-1` as a text | accepted, 3600 s |
| Q17 | sign-up answer `{"localId":"","idToken":"T","refreshToken":"R"}`; 2xx answer `[]` | refused: "Firebase's answer is missing localId." |
| Q18 | renewal answer 200 with an empty body | refused: "Firebase gave no answer." |
| Q19 | renewal answer as Q5 with `user_id` `TESTUID0002`, for the account `TESTUID0001` | signed out, nothing saved |
| Q20 | an answer of 2,097,153 bytes (one of 2,097,152 is read) | refused: "The Holm account service answered with too much data." |
| Q21 | HTTP 302 with a `Location` and an empty body | not followed; code `302` |
| Q22 | read answer 200 with body `[]` | error of the request: "Firebase gave no answer." |

## 5. Section JSON

Every section is written with the **relaxed encoder** (`formats-basics` 3.2), compact, members in the order given,
`null` written out, names exactly as below (case-sensitive). The plain bytes are UTF-8 without a byte order mark; a byte order mark in the plain bytes is
refused (vector J-BOM below). Reading follows `formats-basics` section 5: unknown members are ignored, a missing member
keeps the default given here. A section that is written anew has only the members shown here; unknown ones are not carried
over (as 2.10.1). A friend entry that stays unchanged or is skipped keeps its raw text (5.4).

**Order in objects and lists** (`Values`, `Stamps`, `Counters`, `Unlocked`, `Friends`, `Removed`): the order of the
section as it was read is kept; names or entries it does not hold are added after them. New settings names come in the
order of the table in 5.1 (so a new section has exactly that order, which is also what 2.10.1 writes), new friends in this
computer's order, new `Counters` and `Unlocked` names in the order of this computer's `achievements.json`, new `Removed`
keys in the order of `State.FriendsRemoved` followed by the removals made since the last sync, these in the order of
`State.FriendsKnown`. How the order of `achievements.json` reaches the account area is `account-sync.md`'s. Order alone is never a difference (ACC-020).

**Wrong forms.** The section's plain bytes are read as a network body (`formats-basics` 2.2): a byte that is not valid
UTF-8 in a text that is read refuses the section. A `null` where this section shows an object or a list, a `null` list
entry, or a value of another kind than shown (`formats-basics` 5) makes the whole section **unreadable**: nothing is
taken from it and nothing is written over it (ACC-018). `null` is allowed only where a member below says so. 2.10.1 never
writes these forms. **Not covered by this rule:** the values under `Values` of `settings`. Each may be any JSON, `null` included; one of the
wrong kind concerns only its own name and does not make the section unreadable (5.1, `account-sync.md` M1.3). The same
holds for a lone surrogate escape inside such a value. A byte that is not valid UTF-8 refuses the section also inside such
a value. Plain bytes that are empty or not one JSON value make the section unreadable.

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
the setting with the kind given; `null` only for `Ai`, never for a list. A received value that does not read in the kind
of its setting (a `null` other than for `Ai`, a list holding a non-text, a number too large for a `double` such as
`1E400`) is not used here; `account-sync.md` M1.3 keeps its raw text in the account. A received name outside this list is ignored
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

A `StreakDay` that is a text but not such a date does not make the section unreadable: it is an unusable day
(`account-sync.md` M3). Names this version does not know are kept and written back (ACC-014). The counter and trophy names are those of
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

This computer's profile is written with each of the four texts exactly as `settings.json` holds it: `null` stays `null`,
an empty text stays `""`. The same holds for the members of a friend entry written from this computer's friends list.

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

The age of a removal matters only when writing: every removal that is read counts in the merge, however old.
`State.FriendsRemoved` is stored with the same entries left out.

An entry read from the account is used only after these checks, in this order; an entry that fails one of the first two
is skipped and the others still count (ACC-015). Any text member of an entry may be `null` or missing: a `null` `Key` or
`Topic` fails its check and skips that entry only. A member of another kind (a number for a text) makes the section
unreadable.

1. `Key`: read by the rules of `formats-identity` section 3, *Reading* (at most 200 units after trimming; no compressed
   point, no bytes after the DER); the result is its canonical key text, used for every comparison.
2. `Topic`: trimmed, must match `^[A-Za-z0-9_-]{1,64}$`.
3. `Name`: one clean line of at most 40 characters; empty or `null` becomes `Friend`.
4. `Server`: `null` or only white space is `null`; else trimmed and every `/` at the end removed. The text is kept, as it
   then stands, only if it passes the server check of `formats-identity` 6.4 (CRY-026), else `null`. No name is looked up
   here.
5. `Picture` as 5.6, `Status` as a clean line of at most 60, `Color` as in 5.3.

A key in `Removed` is put into its canonical form if it can be; otherwise it is used as written.

**Duplicates and skipped entries.** Entries with one canonical key count as one friend: the latest `Added` of them; name,
topic and relay from the first; picture, status and colour each on its own, from the first entry whose value is not
`null` after the checks above. Only entries that pass checks 1 and 2 count. A written section holds one such
entry, at the first one's place. Of two `Removed` keys with one canonical form the later time counts. A written `Removed`
key is the canonical one (a key that has no canonical form stays as read). A skipped entry is
written back with its raw text when the section is written (2.10.1 drops it), and causes no write by itself: the list
keeps the order read, so it stays between the same neighbours. It does not count as "in `Friends`": a local friend with
its key is written as a new entry, and its key in `Removed` stays. Duplicates alone cause no write either
(`account-sync.md` M4.6 lists what does).

**Bytes of a written entry.** Which values an entry holds is `account-sync.md` M4.4. An entry whose values are all
unchanged is written with its raw text. Otherwise it is written anew with the eight members in the order above: a member
taken unchanged from an entry of the account keeps its raw text (not the cleaned value); a changed or new one (`Added`,
a marked card's fields, equal to the account's or not, and a friend the account lacks) is written by the relaxed encoder.
A member that the account's entry does not have, and that does not come from a card, is written with its default of the
table above. Unknown members of a rewritten
entry are dropped. Merged duplicates take each member's raw text from the entry it is taken from.

### 5.5 `identity`

```
{"Topic":<text>,"Server":<text or null>,"Key":<text>,"Stamp":<long>}
```

| Member | Type | Default |
| --- | --- | --- |
| `Topic` | own inbox name, `^wnf-[a-z2-7]{26}$` (`formats-identity` 4.2, *Reading the own inbox name*) | `""` |
| `Server` | own relay address, or `null` | `null` |
| `Key` | own private key, PKCS#8 (`formats-basics` 8.1), **standard** Base64 with padding | `""` |
| `Stamp` | Unix ms of the last upload of the identity; `0` before | `0` |

**Identity fingerprint**: `Topic + "|" + base64url(SPKI of the public key of Key)`, the SPKI form of `formats-identity`.
Two identities are the same when their fingerprints are equal. A section whose topic does not match the pattern, or whose
key is not a valid P-256 private key (empty included), is refused: it counts as unreadable, so nothing is taken from it and
nothing is uploaded over it (`account-sync.md` I2). It has no fingerprint.

A relay taken from the account is judged like this: `null` stays `null`; a text that is empty or only white space means
ntfy.sh and is kept; any other text is trimmed, every `/` at its end removed, and the result checked by `formats-identity`
6.4. If it passes, the text is kept **as received**; else it becomes `null` (`account-sync.md` I2), and is written as
`null`.

`Key` is read by `formats-basics` 6.2; the DER forms accepted are those of `formats-identity` 2.1.

`Server` as written by 2.10.1 is the `FriendsServer` of `settings.json` exactly as stored: `null` for a user with no own
relay, else the own relay's address. New Holm writes the same and never puts Holm's relay address there itself.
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
| I1 | identity with test key A (`formats-identity` K1) | `{"Topic":"wnf-w5ldl65a5wszbikvrhuwqfsoly","Server":null,"Key":"MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgjHlXHjYUF4uEfQ79k5ln5WdqrOSX9nXOJuujD3NYJWehRANCAARW3Es66pbtX16UIsiZfUa+dIeh7pp4RWS/NgrqxUWp6p77bGPA0udfH1ScqBRRgsXil9wUoeQdNl9NHSGOgzW1","Stamp":1767000000000}` |
| I1F | fingerprint of I1 | `wnf-w5ldl65a5wszbikvrhuwqfsoly\|MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ` |
| J-BOM | plain bytes `EF BB BF 7B 7D` as a section | refused |
| J-F1 | F1 read with the entry's key changed to `KEY` | skipped (not a P-256 key); the section still counts |
| J-N | plain JSON `null` | the account does not have the section |

G1 shows the encoder only; a real settings section has all 76 names. G2: the section with all 76 names, each value the
default of the table in 5.1 and every stamp 0, is 2,763 bytes with SHA-256
`7da9e87da4e4ee048443df2d2f9abaadf3e3ed9fe0a0e37e77937a0f02b43eba`. F1, I1 and I1F are put together from the key vectors
of `formats-identity`, not produced by a serializer (section 10).

### 5.8 Refusal vectors (*computed* from the text above)

| ID | Input | Result |
| --- | --- | --- |
| W1 | settings `{"Values":null,"Stamps":{}}` | section unreadable |
| W2 | settings `{"Values":{},"Stamps":{"Bounce":"1"}}` | section unreadable |
| W3 | settings `{"Values":{"Bounce":"yes"},"Stamps":{"Bounce":1}}` | section read; `Bounce` not used here, kept in the account |
| W4 | friends `{"Friends":[null],"Removed":{}}` | section unreadable |
| W5 | friends `{"Friends":[{"Name":null,"Topic":null,"Key":null}],"Removed":{}}` | entry skipped; section read |
| W6 | achievements `{"Counters":{},"Unlocked":{},"StreakDay":"abc"}`; the same with `5` | read, day unusable; unreadable |
| W7 | settings `{"Values":{"QuietFrom":"\ud800"},"Stamps":{}}` (the six characters of the escape) | section read; `QuietFrom` not used here, kept in the account |
| W8 | settings with the byte FF inside that text; plain bytes empty; plain bytes `{` | section unreadable |
| R7 | vault `v1.AAECAwQFBgcICQoLmSePbcjyromgbtNCwApZmaFJngCzPvPsm9Piy-_8-zi2102jdEbIzoAbMydpNic` (31 bytes sealed as in S1) | refused, damaged (3.3 check 5) |
| T1 | friend topics `abc_DEF-123`, 64 times `a` | accepted |
| T2 | topics empty, 65 times `a`, `a b`, `ä` | entry skipped (friends); the same as the identity's `Topic`: section unreadable |
| V1 | friend server `https://relay.holmnotch.ch/` | `https://relay.holmnotch.ch` |
| V2 | friend server three blanks, `/`, `https://192.168.1.5`, and every refused text of `formats-identity` U3 to U11 | `null` |
| N1 | identity I1 with `Key` `""`, or with `Key` `AAAA` | section unreadable |
| G-ok | pictures (Base64) `iVBORw0KGgoAAAANSUhEUgAAAAEAAAAB` (PNG 1 by 1), `iVBORw0KGgoAAAANSUhEUgAAAgAAAAIA` (PNG 512 by 512), `/9j/wAAHCAAQACAA` (JPEG), `R0lGODlhAgADAA==` (GIF 2 by 3) | accepted |
| G-no | `iVBORw0KGgoAAAANSUhEUgAAAgEAAAAB` (width 513), `iVBORw0KGgoAAAANSUhEUgAAAAAAAAAB` (width 0), `iVBORw0KGgoAAAANSUhEUgAAAAEAAAA=` (23 bytes), `R0lGODlhAQIBAA==` (GIF width 513), `AAAA`, `!` | `null` |
| G-jpg | `/9j/2gAC` (scan before frame), `/9j/wAAGCAAQACA=` (frame length 6), `/9j/4AAQqrs=` (segment past the end) | `null` |

Friends entries, `K` being the key of F1:

| ID | Read | Written (when the section is written) |
| --- | --- | --- |
| M1 | `{"Name":"Lena","Topic":"a","Key":"K","Server":null,"Picture":null,"Status":null,"Color":null,"Added":1}` then `{"Name":"L2","Topic":"b","Key":"K","Server":null,"Picture":null,"Status":"hi","Color":"#ff8800","Added":2}` | one entry: `{"Name":"Lena","Topic":"a","Key":"K","Server":null,"Picture":null,"Status":"hi","Color":"#ff8800","Added":2}` |
| M2 | `{"Topic":"a","Key":"K","Added":1}`, unmarked card, merged `Added` 2 | `{"Name":"","Topic":"a","Key":"K","Server":null,"Picture":null,"Status":null,"Color":null,"Added":2}` |
| M3 | `{"Topic":"a b","Key":"K","Added":1}` (skipped), and the friend with `K` is here | the old entry as read, then the new entry of this computer's friend |

*Missing:* accepted and refused WebP pictures of the three kinds; the job of section 10 makes them.

## 6. Server rules

The rules of 2.10.1's repository, which the service is believed to run (owner's *Check 1* in the account chapter); the
two tables below are the whole of them:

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
| `RefreshToken` | text or `null` | standard Base64 of the user seal over the refresh token's UTF-8 bytes (sealed first, then Base64), with the purpose bytes `Holm account` (`48 6F 6C 6D 20 61 63 63 6F 75 6E 74`) by the user seal of `formats-files` |
| `DataKey` | text or `null` | standard Base64 of the user seal (same purpose bytes) over the 32 raw key bytes; not the `v1.` form of section 3 |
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

A `Uid` with a `null`, missing or empty `Email` stays signed in; a deletion then signs in with the empty text and is
refused by the service (2.10.1 too).

With a `Uid` that is a non-empty text, a `RefreshToken` or `DataKey` that is `null`, empty or does not open, or a data
key that does not open to exactly 32 bytes, counts as a sealed member that does not open (`account-sync.md` P2): the file
is kept. A `Uid` that is `null`, missing or empty means signed out.

When new Holm saves the file again, unknown members of the top level and unknown names in `SettingsValues` and
`SettingsStamps` are kept with their raw text (`architecture.md` 7.3). An unknown member *of* `State` stays only while
`State` keeps its raw text (`formats-files` 5.8).

Members are written in the order of the two tables above. The names inside the objects and list of `State` follow the
order rule of section 5: the order read is kept, new ones come after it.

New Holm writes all six members and all nine of `State`, also at their defaults: the "empty `State`" of
`account-sync.md` is the nine defaults, not `{}`.

Reading: unknown members are ignored; a missing or `null` `State`, and a missing or `null` member of `State`, give the
default. A file that is not JSON, or a member of another kind than shown, refuses the whole file, not only that member
(as 2.10.1; `formats-basics` 5.13); what the user then sees is ACC-008 and SET-017.

### 7.1 Vectors (*computed*)

| ID | Content | Text |
| --- | --- | --- |
| AJ1 | signed in, two synced settings, sealed members replaced by the test text `AAAA` | `{"Email":"test@example.com","Uid":"TESTUID0001","RefreshToken":"AAAA","DataKey":"AAAA","LastSync":1767000000,"State":{"SettingsValues":{"Bounce":true,"BounceLevel":1.5},"SettingsStamps":{"Bounce":0,"BounceLevel":1767000000000},"ProfileHash":"4BCC1A51E9148CF5E5384C8E10A583D25433B7801D77808B24BBC59C0AB79802","ProfileStamp":0,"FriendsAdded":{},"FriendsKnown":[],"FriendsRemoved":{},"IdentityFingerprint":null,"IdentityStamp":0}}` |
| AJ2 | `SettingsValues` holds `"SearchEngine":"\u0067oogle"` and the setting is `google` | counts as a change in 2.10.1; new Holm never writes this form |
| AJ3 | file `{"Uid":5}`; file `[1]` | whole file refused |
| AJ4 | file `{}`; file `null` | signed out |
| AJ5 | file `{"Uid":"TESTUID0001","RefreshToken":"AAAA","DataKey":null}` | sealed member does not open |

A complete `account.json` with Linux-sealed members is computed in `formats-files` (A2 with the `DataKey` of A3). One
sealed by the Windows user seal, and any *recorded* file, is *missing* (section 10).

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
| Friend's `Topic` | 1 to 64 of `A-Z a-z 0-9 _ -` | 5.4 |
| Own inbox name | `wnf-` and 26 of `a-z 2-7` | 5.5 |
| Removals kept | 365 days | 5.4 |
| Settings | exactly 76 names | 5.1 |

## 9. What new Holm writes differently from 2.10.1

The layout is the same on the wire and on disk. Contents differ here: `Email` in `account.json` (section 7); `Ai` as 5.1
says; skipped friend entries stay in the section (5.4); and by the merge rules of `account-sync.md`: a setting value that
does not read stays in the account (M1.3), a stamp is the time of the change (M0), an empty profile does not win at a
first sync (M2, a proposal), and an unusable streak day is written back (M3). The fixes of the account chapter (checking
the vault write, not syncing after a failed load, keeping unreadable sections) change when something is written, not its
form.

## 10. Open points

| Point | Test that settles it |
| --- | --- |
| All vectors are *computed*, none *recorded* | CI job *reference data* (`ci.md`) runs 2.10.1's key derivation, sealing and section serialization on K1-K8, S1-S2, P1, G1, A1, F1, I1, AJ1 and on all 76 settings with emoji, umlauts, whole and broken numbers and empty lists, and compares bytes |
| A complete `account.json` with sealed members; F1, I1 confirmed by a serializer | the same job with a test user seal |
| NFC in Rust and in .NET give the same bytes for every character both know | the same job normalizes every code point and a set of combining sequences in both and compares |
| The lower-case table of 2.1 is the same on Linux (measured on Windows only) | the same job runs `ToLowerInvariant` on the string of every code point on both systems and compares with the SHA-256 of 2.1 |
| Accepted and refused WebP pictures (5.8) | the same job runs 2.10.1's picture check on one of each kind |
| Every BMP unit where the invariant simple upper case differs from the unit; `same_name` in `holm-base` carries the table (`crypto.md` H) | the same .NET 10 program writes the table with `char.ToUpperInvariant` on every unit 0000 to FFFF; a test compares |
| The live server rules equal section 6 | the owner compares them in the Firebase console (account chapter, *Check 1*); no test may contact the service |
| Exact answers of the service for each error code | job *interop* (`ci.md`) records the emulator's answers for a taken email, a wrong password and a refused precondition; until then, and for the other codes, the account fake's answers are written by hand from 4.6 (*computed*) |
| Whether a section document can carry fields other than `data` written by some earlier version | not found in 2.10.1; the rules allow only `data`. Reading takes only `data` |
