# Format contract: identity

Who a user is to friends: the private key and how it is kept, the public key text, every key and token derived from
the private key, the inbox name, the long friend code, the invite code with its sealed card, and safety numbers.
Text, JSON, numbers, Base64 and text cleaning follow `formats-basics.md` and are not repeated. **State:** not finished.
Every vector below is *computed*: made on 2026-12-27 and 2026-12-29 by throwaway programs (.NET 10, SDK 10.0.402,
Windows, with the library calls 2.10.1 uses, and an independent script) with the test keys of section 1.3. One vector is *missing*: the Windows seal (section 2.2),
which only a Windows user account can make and open; section 10 names the job. Nothing here is *recorded* from a running
2.10.1.

Words used below, beyond those of `formats-basics.md`:

- **Identity** is one P-256 private key plus one inbox name. **Inbox name** (also *topic*) is the name of the mailbox on
  Holm's relay where friends leave notes for the user.
- **D** is the private scalar of the key: exactly 32 bytes, big-endian, with leading zero bytes kept.
- **SPKI** is the DER `SubjectPublicKeyInfo` of the public key; **PKCS#8** the DER `PrivateKeyInfo` of the private key.
- **ASCII bytes** and **UTF-8 bytes** of a text: its encoding as bytes; every label in this file is ASCII, so both give the
  same bytes for labels.
- **White space**, and *trim white space*, mean the white space of `formats-basics` 7.3 step 2 (`char::is_whitespace`), everywhere in
  this file.
- **The relay** is `https://relay.holmnotch.ch`. **ntfy** is `https://ntfy.sh`, the inbox server of Holm before 1.18.

## 1. Who reads and writes it

| Item | Written by | Read by | Where it lives |
| --- | --- | --- | --- |
| Private key, PKCS#8 (2.1) | old and new Holm | old and new Holm | sealed in `FriendsKey` of `settings.json`; unsealed inside the account's identity section (`formats-account`) |
| Seal of the private key (2.2, 2.3) | old and new Holm, per system | the same system and user only | `FriendsKey`; on Linux with `secret.key` in the data folder |
| Public key text (3) | old and new Holm | old and new Holm, the relay | friend code, every note (`formats-notes`), the friends list in `settings.json` |
| Read token and inbox name (4) | old Holm since 2.4.2, new Holm | the relay (`formats-relay`) | `FriendsTopic` in `settings.json`; the token is never stored |
| Note key (5.1) | both ends of every note | both ends | never stored |
| Chat file key (5.2) | old and new Holm | old and new Holm | never stored; seals `chats.json` (`formats-files`) |
| Long friend code (6) | old and new Holm | old and new Holm | clipboard, chat lines, the invite card, request notes |
| Invite code, proof, card (7) | old Holm since 2.4, new Holm | old and new Holm; the relay stores the card blind | screen, clipboard, `FriendInvites` in `settings.json`, the relay for 12 hours |
| Safety numbers (8) | old and new Holm | the user, `VerifiedSafetyNumber` of a friend in `settings.json` | screen and `settings.json` |

### 1.1 Constants

Every label and constant of this file, as literal text. A `\0` is the byte 00.

| Name | Text | Used in |
| --- | --- | --- |
| seal purpose of the private key | `WinNotch friends key` | 2.2, 2.3 |
| read token, new | `Holm relay read v2` | 4.1 |
| read token, old | `Holm relay read v1\0` followed by the inbox name | 4.1 |
| inbox prefix | `wnf-` | 4.2 |
| note key label | `WinNotch friends v1` | 5.1 |
| chat file key salt | `Holm-ChatStore-v1` | 5.2 |
| friend code prefix | `WNF1.` | 6 |
| invite code prefix | `HOLM` | 7.1 |
| invite alphabet (Crockford) | `0123456789ABCDEFGHJKMNPQRSTVWXYZ` | 7.1 |
| invite salt | `Holm friend invite v2` | 7.2 |
| invite purposes | `topic`, `proof`, `key` | 7.2 |
| invite inbox prefix | `holm-inv-` | 7.2 |
| invite card prefix | `hinv1 ` (with one blank at the end) | 7.3 |
| lower Base32 alphabet | `abcdefghijklmnopqrstuvwxyz234567` | 4.2, 7.2 |
| safety label, two people | `Holm-E2E-v1` | 8.1 |
| safety label, group | `Holm-GroupE2E-v1` | 8.2 |
| relay address | `https://relay.holmnotch.ch` | 6.2 |
| ntfy address | `https://ntfy.sh` | 6.3 |

The labels that start with `WinNotch` carry the app's former name. They must stay exactly so: a changed label gives other
keys and cuts off every existing friend and every sealed key.

### 1.2 Primitives

All are standard. Every cryptographic step below uses only these and a cryptographic random source; the Windows seal
(2.2) is the system's own call. The server check (6.4) is Holm's own parser and is not cryptography.

| Name | Meaning |
| --- | --- |
| SHA-256 | FIPS 180-4 |
| HMAC-SHA256(key, message) | RFC 2104 with SHA-256 |
| HKDF-Expand(PRK, info, L) | RFC 5869 section 2.3 with SHA-256, without the extract step |
| HKDF(IKM, salt, info, L) | RFC 5869 with SHA-256, extract then expand |
| PBKDF2(password, salt, n, L) | RFC 8018 with HMAC-SHA256, n iterations, L bytes |
| ECDH(D, Q) | P-256 (secp256r1, OID `1.2.840.10045.3.1.7`); the result Z is the x coordinate of the shared point, 32 bytes big-endian |
| AES-256-GCM | NIST SP 800-38D, 12-byte nonce, 16-byte tag |

### 1.3 Test keys

These keys exist only for the vectors. Each D is SHA-256 of the ASCII text in the first column.

| Key | Seed text | D (hex) |
| --- | --- | --- |
| A | `holm test key A` | `8C79571E3614178B847D0EFD939967E5676AACE497F675CE26EBA30F73582567` |
| B | `holm test key B` | `C97FA0295D0C300484E4F8F281E5C6F7BF007E0BA817A514946C3B3D58B9AD60` |

## 2. The private key and its seal

### 2.1 PKCS#8 form

The private key is a P-256 key in this exact DER layout of 138 bytes (`formats-basics` 8.1). Offsets and lengths are decimal numbers of bytes; the byte values are hex:

| Offset | Length | Bytes | Meaning |
| --- | --- | --- | --- |
| 0 | 27 | `30 81 87 02 01 00 30 13 06 07 2A 86 48 CE 3D 02 01 06 08 2A 86 48 CE 3D 03 01 07` | PrivateKeyInfo, version 0, algorithm id-ecPublicKey with the named curve prime256v1 |
| 27 | 9 | `04 6D 30 6B 02 01 01 04 20` | OCTET STRING holding the ECPrivateKey: version 1, OCTET STRING of 32 bytes |
| 36 | 32 | D | private scalar |
| 68 | 5 | `A1 44 03 42 00` | [1] public key, BIT STRING without unused bits |
| 73 | 65 | `04`, X (32), Y (32) | uncompressed public point |

So the whole is `308187020100301306072A8648CE3D020106082A8648CE3D030107046D306B0201010420` ‖ D ‖ `A144034200 04` ‖ X ‖ Y.
There is no `[0]` parameters member inside the ECPrivateKey.

**Writing.** New Holm writes exactly this form, also for a D with leading zero bytes (it stays 32 bytes; measured
with a key whose D starts with 00: 138 bytes).

**Reading.** New Holm takes at most 512 bytes of DER (a bound on the work only: every accepted shape is at most 150 bytes, so
no test can tell this limit from the other refusals, and none is asked) and exactly four shapes: the 138-byte form, and that form with one
or both of these changes inside the ECPrivateKey (all DER lengths adjusted): a `[0]` member holding
`06 08 2A 86 48 CE 3D 03 01 07` (`A0 0A` and these 10 bytes, between D and `[1]`), and no `[1]` member. Everything else is
refused: another version number, another curve, D not 32 bytes, D = 0 or not below the group order, a `[1]` public key
that does not belong to D, attributes or a public key outside the ECPrivateKey, bytes after the DER. 2.10.1 takes the
three wider shapes and writes each back as the 138-byte form (measured with .NET 10 on Windows). Not found: a released Holm
that wrote one of them.

**When it is written back.** Reading changes nothing on disk. The text of `FriendsKey` is kept byte for byte by every save
of `settings.json`; a new sealed value is written only when an identity is made or replaced (`crypto.md` A). A key read in
one of the wider shapes therefore stays sealed as it is, also when the file is saved; the 138-byte form of it is used only
where the key leaves the computer for the account (`formats-account`).

Vector K1 (*computed*), key A:

```
308187020100301306072A8648CE3D020106082A8648CE3D030107046D306B02010104208C79571E3614178B847D0EFD939967E5676AACE497F675CE26EBA30F73582567A1440342000456DC4B3AEA96ED5F5E9422C8997D46BE7487A1EE9A784564BF360AEAC545A9EA9EFB6C63C0D2E75F1F549CA8145182C5E297DC14A1E41D365F4D1D218E8335B5
```

Further vectors (*computed*), changes of K1:

| ID | Input | Result |
| --- | --- | --- |
| K2 | without `[1]`: `3041020100301306072A8648CE3D020106082A8648CE3D030107042730250201010420` and D (67 bytes) | key A |
| K3 | `308193020100301306072A8648CE3D020106082A8648CE3D030107047930770201010420`, D, `A00A06082A8648CE3D030107`, then the last 70 bytes of K1 (150 bytes) | key A |
| K4 | `304D020100301306072A8648CE3D020106082A8648CE3D030107043330310201010420`, D, `A00A06082A8648CE3D030107` (79 bytes) | key A |
| K5 | K1 with the byte at offset 26 (`07`, the end of the curve name) changed to `01` | refused |
| K6 | K1 with the 32 bytes of D all `00` | refused |
| K7 | K1 with D = `FFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551` (the group order) | refused |
| K8 | K1 followed by one byte `00` | refused |
| K9 | K1 with the last 65 bytes replaced by the public point of key B | refused |
| K10 | K1 followed by 375 bytes `00` (513 bytes) | refused |
| K11 | K1 with the byte at offset 5 (`00`, the version) changed to `01` | refused |
| K12 | D of 31 bytes: `308186020100301306072A8648CE3D020106082A8648CE3D030107046C306A020101041F`, the last 31 bytes of D, then the last 70 bytes of K1 | refused |
| K13 | with empty attributes: K1 with the length byte at offset 2 changed from `87` to `89` and `A0 00` appended | refused |

As standard Base64 (the form inside the account's identity section, `formats-account`):

```
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgjHlXHjYUF4uEfQ79k5ln5WdqrOSX9nXOJuujD3NYJWehRANCAARW3Es66pbtX16UIsiZfUa+dIeh7pp4RWS/NgrqxUWp6p77bGPA0udfH1ScqBRRgsXil9wUoeQdNl9NHSGOgzW1
```

### 2.2 `FriendsKey` on Windows

`FriendsKey` in `settings.json` is the standard Base64 (`formats-basics` 6.1) of the bytes that the Windows data protection
call `CryptProtectData` returns for:

| Argument | Value |
| --- | --- |
| data | the 138 bytes of 2.1 |
| optional entropy | the ASCII bytes of `WinNotch friends key` (20 bytes) |
| description | none (null) |
| prompt | none (null) |
| flags | `CRYPTPROTECT_UI_FORBIDDEN` (1); scope: the current user, so not `CRYPTPROTECT_LOCAL_MACHINE` |

The text of `FriendsKey` is read, on both systems, by the tolerant rule for standard Base64 (`formats-basics` 6.2); a
text that rule refuses means "cannot be opened". Reading calls `CryptUnprotectData` with the same entropy and flag. The call has two outcomes: the bytes, or "cannot be
opened" (CRY-004). Every failure is the second one, whatever the system error code (other user, other computer, other
entropy, damaged bytes, system not ready): no code is treated as a passing failure with a meaning of its own. A later try
(when `crypto.md` A.5 makes one) is the same call again. The blob itself is Windows' own format; new Holm neither builds nor
parses it. Vector: *missing* (section 10). A test of new Holm alone on Windows seals K1, opens it to the same 138 bytes
and is refused with another entropy.

### 2.3 `FriendsKey` on Linux

`FriendsKey` is the standard Base64 of this sealed value:

| Offset | Length | Value |
| --- | --- | --- |
| 0 | 1 | version, always `01` |
| 1 | 12 | nonce, random |
| 13 | 16 | AES-256-GCM tag |
| 29 | n | AES-256-GCM ciphertext of the private key's DER (2.1); n is 138 in every value new Holm writes |

The AES key is the whole content of `secret.key` in the data folder: exactly 32 random bytes, nothing else. The associated
data is the ASCII bytes of `WinNotch friends key`. Note the order: the tag comes **before** the ciphertext.

Reading: a value shorter than 29 bytes or with a first byte other than `01` is refused before `secret.key` is read; a
failed tag is refused. Opening takes any n; the plain bytes then go to *Reading* of 2.1, which sets the limit and the shapes. Both mean "cannot be opened" (CRY-004). The same layout with other purpose texts seals other
secrets; those purposes are in `formats-files` and `formats-account`. Where `secret.key` is, its file checks, and how it is
made once are in `formats-files` (CRY-003).

Vector S1 (*computed*): key `202122…3F` (the 32 bytes 20 to 3F), nonce `404142…4B` (the 12 bytes 40 to 4B), data
`01 02 03`, purpose `WinNotch friends key` gives

```
01404142434445464748494A4B6D29C8F56CFD14BFFA7A565BC1F49A5FC356BE
```

Vector S2: the same with the first byte `02`: refused. Vector S3: S1 with its last byte changed: refused. Vector S4: the
byte `01` and 27 bytes `00` (28 bytes): refused. Vector S5: the `FriendsKey` text `AQID-A==` (a `-`): cannot be opened.

## 3. Public key text

The public key travels as the base64url (`formats-basics` 6.4, without padding) of its SPKI. The SPKI is always these
91 bytes:

```
3059301306072A8648CE3D020106082A8648CE3D030107034200 04 X Y
```

(26 bytes of header, `04`, X in 32 bytes, Y in 32 bytes). Its text is always 122 characters. This 122-character text is
the **canonical key text**; every comparison of keys (friend lists, blocking, safety numbers, sender of a note) uses it.

**Writing.** New Holm writes only canonical key texts.

**Reading** (in this order; the first failing check refuses):

1. The text is null, empty or only white space (`formats-basics` 7.3): refused.
2. It has more than 200 units: refused.
3. Decode as base64url reading (`formats-basics` 6.4). So padded base64url and standard Base64 are taken too.
4. The bytes must be a DER SPKI with algorithm id-ecPublicKey and the **named** curve P-256 (OID `1.2.840.10045.3.1.7`),
   no bytes after the DER, an uncompressed point (first byte `04`) that lies on the curve and is not the point at
   infinity. Anything else is refused: other curves (P-384, P-521, secp256k1), explicit curve parameters, RSA, a compressed
   point (first byte `02` or `03`), one extra byte at the end.
5. The result is the canonical text of the decoded key (base64url of the 91 bytes above).

A library that accepts compressed points or trailing bytes must have its answer checked against rule 4 first
(`docs/architecture.md` 8.4).

| ID | Input | Result (*computed*) |
| --- | --- | --- |
| P1 | key A, canonical | `MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ` |
| P2 | P1 with `==` at the end | P1 |
| P3 | P1 as standard Base64: `-` becomes `+`, then `==` at the end | P1 |
| P4 | key B | `MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEFsJKwAEz0F1yHLivRKOq8eXdGBNaH71PSaRAYV43nl_gSaz3ukFTRLbaX6XrIN4WDfONtGbiPM5KwYThKxiIEQ` |
| P5 | the SPKI of key A with one byte 00 appended: `MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQA` | refused |
| P6 | key A as a compressed point: header `3039301306072A8648CE3D020106082A8648CE3D030107032200`, then `03` and X: `MDkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDIgADVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeo` | refused |
| P7 | a P-384 key: `MHYwEAYHKoZIzj0CAQYFK4EEACIDYgAEtaAUK339PhjAcv0TTa4zvaXsQXD0Uy4ORe-J51CkEHui8CGfFhFVG96SUhjBOWtCOkvyUZOmn38w0ma6jASwXNAH2uZ2MIFV0mWB0ItJofu1wlReYlpe4i7QcQ2d1jt6` | refused |
| P8 | 201 characters of `A` | refused (rule 2) |
| P9 | `not a key` | refused |
| P10 | P1 with the last character `Q` changed to `A` (a point that is not on the curve): `MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tA` | refused (rule 4) |
| P11 | an RSA SPKI (126 characters): `MFwwDQYJKoZIhvcNAQEBBQADSwAwSAJBAMHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcECAwEAAQ` | refused (rule 4) |
| P12 | key A with explicit curve parameters (447 characters): `MIIBSzCCAQMGByqGSM49AgEwgfcCAQEwLAYHKoZIzj0BAQIhAP____8AAAABAAAAAAAAAAAAAAAA________________MFsEIP____8AAAABAAAAAAAAAAAAAAAA_______________8BCBaxjXYqjqT57PrvVV2mIa8ZR0GsMxTsPY7zjw-J9JgSwMVAMSdNgiG5wSTamZ44ROdJreBn36QBEEEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9QIhAP____8AAAAA__________-85vqtpxeehPO5ysL8YyVRAgEBA0IABFbcSzrqlu1fXpQiyJl9Rr50h6HumnhFZL82CurFRanqnvtsY8DS518fVJyoFFGCxeKX3BSh5B02X00dIY6DNbU` | refused (rule 2) |
| P13 | the empty text, and a text of three blanks | refused (rule 1) |

## 4. Read token and inbox name

### 4.1 Read token

The read token proves to the relay that the caller holds the private key (CRY-007). It is a text of 43 characters:

```
token(label) = base64url( HMAC-SHA256( key = D, message = UTF-8 bytes of label ) )
v2            = token("Holm relay read v2")
v1(inbox)     = token("Holm relay read v1" ‖ 00 ‖ inbox name)
```

Which one an identity uses: if `inbox(v2)` (4.2) equals the stored inbox name, the token is v2; otherwise it is
`v1(stored inbox name)`. The token is computed at each start, never stored, and sent only to the relay (header in
`formats-relay`).

### 4.2 Inbox name

```
inbox(token) = "wnf-" followed by 26 letters: for i in 0..26, alphabet[ SHA-256(UTF-8 bytes of token)[i] & 31 ]
```

with the lower Base32 alphabet of 1.1. The result matches `^wnf-[a-z2-7]{26}$`.

- **New identity:** a fresh random P-256 key, inbox name `inbox(v2)`. This is what old Holm makes since 2.4.2.
- **Older identity:** Holm before 2.4.2 drew the 26 letters at random (each `alphabet[random byte & 31]`). Such an inbox
  name has the same pattern but does not equal `inbox(v2)`, so it keeps the v1 token. New Holm must never rename it
  (CRY-007).

**Reading the own inbox name** (`FriendsTopic` and the own identity in the account): exactly `^wnf-[a-z2-7]{26}$` over the
whole text. Every Holm since the first with friends has named its own inbox like this, and the gatekeeper
(`docs/architecture.md` 8.2) lets no other name out. This is the only rule for the own name, also for the
identity taken from the account: an account identity with another name is refused and nothing changes. The wider rule
below is for other people's names only. Any other text means the identity cannot be opened, and both stored
members stay as they are (CRY-004).

**Reading another inbox name** (in a card or a note): 1 to 64 units, each `A`-`Z`, `a`-`z`, `0`-`9`, `_` or `-`; anything
else is refused. Such a name need not start with `wnf-`. A text with a line break at the end is refused (no regular
expression end-of-line rule).

| ID | Input | Result (*computed*) |
| --- | --- | --- |
| R1 | key A, v2 token | `v9b7Gd9DzGukedWNRD2RR54Aoer9FUUIkVB3LfL10JE` |
| R2 | inbox(R1) | `wnf-w5ldl65a5wszbikvrhuwqfsoly` |
| R3 | key A, stored inbox `wnf-abcdefghijklmnopqrstuvwxyz` (not R2), so v1 | `YW5QxXpuqDX0qDXIKb3JCCOtZXMbWB2GMuuUXm9ideM` |
| R4 | inbox name `wnf-abc` followed by LF | refused |
| R5 | inbox name of 65 letters | refused |
| R6 | inbox name `holm.x` | refused |
| R7 | own inbox name `abc` | the identity cannot be opened |
| R8 | friend's inbox name `abc` | accepted |

## 5. Keys derived from the identity

### 5.1 Note key

The key that seals every note between two identities (the note itself is in `formats-notes`):

```
Z        = ECDH(my D, their public key)            (32 bytes)
note key = SHA-256( ASCII bytes of "WinNotch friends v1" ‖ Z )   (32 bytes)
```

Their public key is first read as in section 3; a refused key means the note is not sealed or not opened. Both sides get
the same key. Vector N1 (*computed*), keys A and B: Z = `9CC8500DF8AA061BD4D27941229EAEB3B3947B8C255DB668E35FDE2AACCD7AB5`,
note key = `4EE1635FC90B402EDB72634522247AA999A066A81405F94C88192458EA699E7B`, the same from A to B and from B to A.

### 5.2 Chat file key

The key `chats.json` is sealed with (the file layout is in `formats-files`):

```
chat file key = HKDF( IKM = D, salt = UTF-8 bytes of "Holm-ChatStore-v1",
                      info = UTF-8 bytes of the own canonical key text (section 3), L = 32 )
```

Vector H1 (*computed*), key A: `C70F50DE4ECA8D6191BA34A8FA8D57292BD8FE18A808F85B1F18904250A3AF90`.

### 5.3 Not here

The GIF cache key is derived from the chat file key, not from D directly; it is in `crypto.md` D.4.
The keys of the Beam code and the encrypted channel, the nearby key exchange (`formats-channel`), the account vault
(`formats-account`) and the settings password do not come from the identity and are in those contracts.

## 6. Long friend code

### 6.1 Layout

```
"WNF1." ‖ base64url( JSON )
```

The JSON is written by the default encoder (`formats-basics` 3.1), compact, null members left out, names of one small
letter, in this order:

| Member | Type | Value | When missing or null |
| --- | --- | --- | --- |
| `n` | text | the name | "Friend" on reading (6.3) |
| `t` | text | the inbox name (4.2) | refused |
| `k` | text | the canonical key text (3) | refused |
| `s` | text | the inbox server, an absolute URL | means ntfy (6.3) |

### 6.2 Writing

1. `n`: the user's profile name as one clean line of at most 40 characters (`formats-basics` 7.3); if that is empty, the
   computer account's name cleaned the same way. The account's name is the full name the system holds for the user, else
   the sign-in name (the suggested user name of `platform-windows.md` and `platform-linux.md`). On Windows it arrives trimmed
   and cut to at most 40 units without splitting a surrogate pair (`platform-windows.md` 19); on Linux it may arrive longer.
   This step treats both alike and needs nothing from the backend; characters removed here are not made up from a part cut
   off before. Then, because old Holm cuts
   every name it reads at 40 units (6.3), cut to at most 40 units between whole grapheme clusters as in 6.3 step 8
   (FRD-005) and trim white space again. If the result is now empty, `n` holds the text `Friend`.
2. `t`: the own inbox name.
3. `k`: the own canonical key text.
4. `s`: always written. It is `FriendsServer` from the settings (trimmed, every `/` at the end removed) when it is set and
   passes 6.4, else the relay address `https://relay.holmnotch.ch`. A `FriendsServer` that fails 6.4, or that counts as not set by `formats-relay.md` 7.1 (the relay itself, or ntfy.sh while `AllowLegacyNtfy` is off), counts as not set, here and for every
   other use. Reading a code or making one changes nothing stored; the stored text is replaced only by the tidying at
   start (`storage.md` S3 step 9, SET-015). New Holm writes `s` also in the very first code of a new identity
   (CRY-008, FRD-032); it never leaves `s` out.

Vector F1 (*computed*): name `Lena 😀 <x>`, key A, inbox R2, the relay. JSON:

```
{"n":"Lena \uD83D\uDE00 \u003Cx\u003E","t":"wnf-w5ldl65a5wszbikvrhuwqfsoly","k":"MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ","s":"https://relay.holmnotch.ch"}
```

Code:

```
WNF1.eyJuIjoiTGVuYSBcdUQ4M0RcdURFMDAgXHUwMDNDeFx1MDAzRSIsInQiOiJ3bmYtdzVsZGw2NWE1d3N6YmlrdnJodXdxZnNvbHkiLCJrIjoiTUZrd0V3WUhLb1pJemowQ0FRWUlLb1pJemowREFRY0RRZ0FFVnR4TE91cVc3VjllbENMSW1YMUd2blNIb2U2YWVFVmt2ellLNnNWRnFlcWUtMnhqd05Mblh4OVVuS2dVVVlMRjRwZmNGS0hrSFRaZlRSMGhqb00xdFEiLCJzIjoiaHR0cHM6Ly9yZWxheS5ob2xtbm90Y2guY2gifQ
```

Vector F2 (*computed*), a code as old Holm wrote it without a server: name `Lena`, key A, inbox R2:

```
WNF1.eyJuIjoiTGVuYSIsInQiOiJ3bmYtdzVsZGw2NWE1d3N6YmlrdnJodXdxZnNvbHkiLCJrIjoiTUZrd0V3WUhLb1pJemowQ0FRWUlLb1pJemowREFRY0RRZ0FFVnR4TE91cVc3VjllbENMSW1YMUd2blNIb2U2YWVFVmt2ellLNnNWRnFlcWUtMnhqd05Mblh4OVVuS2dVVVlMRjRwZmNGS0hrSFRaZlRSMGhqb00xdFEifQ
```

### 6.3 Reading

The friend code may stand anywhere in a text (pasted, copied, inside an invite card or a note). In this order:

1. A text that is null or longer than 10,000 units holds no code.
2. **Find:** the first match, from the left, of `WNF1\.[A-Za-z0-9_-]{40,2000}`, case-sensitive, with no boundary rules
   before or after, and greedy: it takes as many of those characters as follow, up to 2000. No match: no code. So a code
   directly followed by a letter or digit takes that character in and is then damaged (F5).
3. **Decode** the part after `WNF1.` as base64url (`formats-basics` 6.4). Refused: no code.
4. **Parse** the bytes as JSON by the strict reader (`formats-basics` 5), as a network body and not as a file
   (`formats-basics` 2: UTF-8 only, a byte order mark is refused), into the four text members of 6.1, names
   case-sensitive (`N` does not fill `n`). Refused, or the value is not an object: no code.
5. `t` must pass the inbox name check of 4.2; else no code.
6. `k` must pass section 3; it is replaced by its canonical text. Else no code.
7. `s`: when null or missing, the friend has no server, which means ntfy (`https://ntfy.sh`); the new Holm reaches such a
   friend on the relay (CRY-026, FRD-032). When it is empty or only white space, the server is the text
   `https://ntfy.sh`. Otherwise: trim white space at both ends and remove every `/` at the end; a text that only then
   becomes empty (for example `/`) is not ntfy and fails rule 1 of 6.4. The result must pass the server check of 6.4;
   else no code.
8. `n`: remove unsafe characters (`formats-basics` 7.2, line breaks not kept, joiner allowed), trim white space; when
   empty, the name is `Friend`. Then cut to at most 40 units: keep the longest start that ends on a grapheme cluster
   boundary and has at most 40 units (CRY-008: a cut never splits what the reader sees as one character). No trim after
   the cut. If nothing is left (the first cluster alone is longer than 40 units), the name is `Friend`.

The result is a friend card: name, inbox name, canonical key, server (or none).

### 6.4 Server check

A server is accepted when all of these hold (CRY-026). The checks are on the text after 6.3 step 7. The parser is written
out here: no URL library decides, and nothing is decoded or normalised first. It is one function in `holm-base`, so that
`holm-account`, which has no edge to `holm-wire` (`crates.md`), can call it too:
`check_server(text, dev_relay: Option<&str>)`, where `dev_relay` is the `Relay` dev address of `dialler.md` in a `dev` build
that has one, and `None` otherwise. Every place that judges the server of an inbox or of a card uses it; for a server in a
friend card it is the whole rule (it accepts nothing, dev exception aside, that `storage.md` S12 point 1 refuses). The answer is
yes or no; the function changes no text. A contract may set a further limit on top (a group list member: at most 200
characters, `formats-notes.md` 6.7).

1. At least 8 and at most 2048 units, each a printable ASCII character (21-7E), none of them `@ ? # % \`.
2. It starts with `https://`, in any case. One exception, only in a `dev` build (`dialler.md`), never in a release: with a
   `dev_relay`, a text that passes rules 1, 3 and 8, starts with `http://` or `https://`, and has the host and port of that
   address is accepted; rules 4 to 7 are then used only to split host and port (any decimal port; without one 80 for
   `http`, 443 for `https`; hosts compared without case, `[ ]` included) and refuse nothing. So a dev relay on this computer
   (`[::1]` too) or on its network (`dialler.md`, step 1) is taken, and no other host or port that the ordinary rules refuse.
3. The *authority* is what follows up to the first `/`. After the authority comes nothing, or one `/`.
4. The authority is a host, optionally followed by exactly `:443`. A host that starts with `[` ends at the first `]` (without a `]` the text is refused);
   any other host ends at the first `:`.
5. A host in `[ ]` is an IPv6 address in the text form of RFC 4291 section 2.2 (the last 32 bits may be a dotted quad:
   four decimal numbers 0 to 255, none with a leading zero), without a zone. It must be public (rule 7).
6. Any other host, after removing one `.` at its end, is 1 to 253 characters in labels joined by `.`; each label is 1 to 63
   of `A`-`Z`, `a`-`z`, `0`-`9`, `_`, `-` and starts with a letter or digit. A non-ASCII name is taken only in its `xn--`
   form, and that form is not decoded.
   - If the last label is all digits, or `0x` or `0X` followed by hex digits or nothing, the whole host as written (so a
     `.` at its end refuses it) must be
     four decimal numbers 0 to 255 joined by `.`, none with a leading zero. It is an IPv4 address and must be public.
     Every other such host is refused (short, hexadecimal and octal forms).
   - Otherwise it is a DNS name: it has at least one `.`, and does not end in `.local`, `.localhost`, `.lan`, `.internal`,
     `.home`, `.test` or `.invalid` (compared without case). (`localhost` has no `.`.)
7. Not public are, for IPv4 (an IPv4 address mapped into IPv6 counts as IPv4): 0.0.0.0/8, 10.0.0.0/8, 100.64.0.0/10,
   127.0.0.0/8, 169.254.0.0/16, 172.16.0.0/12, 192.0.0.0/24, 192.0.2.0/24, 192.168.0.0/16, 198.18.0.0/15, 198.51.100.0/24,
   203.0.113.0/24, 224.0.0.0 and above; for IPv6 every address outside 2000::/3, and 2001:db8::/32, 2001::/32, 2002::/16.
   The same list holds for every connection (`dialler.md`).
8. The host, in lower case without a `.` at the end, does not contain `holynotch`, and is not `elifox.ch` or
   `62-83-85-236.sslip.io` or a subdomain of them (FRD-026).

These rules accept only texts that 2.10.1 accepts (2.10.1's check run on .NET 10, Windows, over generated texts). They
refuse some that it accepts: non-ASCII names, `\` for `/`, other spellings of port 443 (`:0443`, a bare `:`), a path `/.`,
an IPv6 zone, a last label of digits that is not a dotted quad, names over 253 characters.

Whether the server is also *trusted* (relay, ntfy when allowed, or the user's own) is decided when sending, not when
reading the card (CRY-026, `dialler.md`).

### 6.5 Vectors (*computed*)

| ID | Input | Result |
| --- | --- | --- |
| F3 | `see ` ‖ F2 ‖ `, ok` | name `Lena`, inbox R2, key P1, server none (ntfy) |
| F4 | F1 | name `Lena 😀 <x>`, inbox R2, key P1, server `https://relay.holmnotch.ch` |
| F5 | F2 followed directly by `x` | no code (the `x` is taken into the Base64) |
| F6 | F2 with `WNF1.` written `wnf1.` | no code |
| F7 | JSON `{"n":"","t":"wnf-w5ldl65a5wszbikvrhuwqfsoly","k":` P1 `}` as a code | name `Friend` |
| F8 | the same with `"s":"http://relay.holmnotch.ch"` | no code |
| F9 | the same with `"s":"https://relay.holmnotch.ch:8443"` | no code |
| F10 | the same with `"s":"https://192.168.1.5"` | no code |
| F11 | the same with `"s":"https://relay.holmnotch.ch/x"` | no code |
| F12 | the same with `"s":"https://relay.holmnotch.ch/"` | server `https://relay.holmnotch.ch` |
| F12b | the same with `"s":"https://relay.holmnotch.ch:443"` | server `https://relay.holmnotch.ch:443` (the text is kept, port and all) |
| F13 | the same with `"t":"wnf-a b"` | no code |
| F14 | the same with `k` = a P-384 key | no code |
| F15 | the same with `"n":"` 41 times `a` `"` | name of 40 `a` |
| F16 | the same with `n` = 39 times `a` then 😀 | name of 39 `a` (the emoji would end at unit 41). Old Holm keeps half of the emoji here; this row is the new rule, made from the text of 6.3 |
| F18 | the same with the names `N` and `T` in capitals | no code (no `t`) |
| F17 | text of 10,001 units holding F2 | no code |
| F23 | the same as F7 with `"s":""`, and with `"s":"   "` | server `https://ntfy.sh` |
| F24 | the same with `"s":"/"` | no code |
| F25 | the JSON of F7 with `n` = 2000 times `a`, as a code (more than 2000 characters after `WNF1.`) | no code (step 2 takes 2000; step 4) |
| F19 | `WNF1.` and 41 times `A` | no code (step 3: the length leaves a remainder of 1) |
| F20 | `WNF1.` and 40 times `A` (30 bytes `00`) | no code (step 4) |
| F21 | the JSON of F7 behind a byte order mark `EF BB BF`, as a code | no code (step 4) |
| F22 | `[`, the JSON of F7, `]`, as a code | no code (step 4: not an object) |

Server texts (*computed*), each as `s` of F7, or alone for the server check:

| ID | Server text | Result |
| --- | --- | --- |
| U1 | `HTTPS://Relay.HolmNotch.CH`, `https://relay.holmnotch.ch.`, `https://xn--bcher-kva.example`, `https://my_host.example.org` | accepted, text kept |
| U2 | `https://93.184.216.34`, `https://[2606:4700::1111]:443` | accepted |
| U3 | `https://u@example.org`, `https://example.org?`, `https://example.org#a` | refused (rule 1) |
| U4 | `https://bücher.example`, `https://relay%2Eholmnotch.ch`, `https:\\relay.holmnotch.ch`, `https://[fe80::1%25eth0]` | refused (rule 1) |
| U5 | `https:/relay.holmnotch.ch`, `https://relay.holmnotch.ch/.` | refused (rules 2, 3) |
| U6 | `https://relay.holmnotch.ch:0443`, `https://relay.holmnotch.ch:` | refused (rule 4) |
| U7 | `https://a..example.org`, `https://-a.example.org`, `https://_a.example.org` | refused (rule 6) |
| U8 | `https://127.1`, `https://0x7f.0.0.1`, `https://2130706433`, `https://93.184.216.034` | refused (rule 6) |
| U8b | `https://93.184.216.34.`, `https://93.184.216.0X22` | refused (rule 6) |
| U9 | `https://intranet`, `https://localhost`, `https://printer.local`, `https://nas.LAN`, `https://a.internal.` | refused (rule 6) |
| U10 | `https://[::1]`, `https://[fc00::1]`, `https://[::ffff:192.168.1.5]`, `https://[2001:db8::1]` | refused (rule 7) |
| U11 | `https://holynotch.example.com`, `https://x.elifox.ch`, `https://ELIFOX.CH.` | refused (rule 8) |
| U12 | `https:/` (7 units), and `https://` followed by 2041 times `a` (2049 units) | refused (rule 1) |
| U13 | `https://[2606:4700::1111` (no `]`), `https://[example.org]`, `https://[2606:4700::g]` | refused (rules 4, 5) |
| U14 | `https://`, 64 times `a`, `.org` | refused (rule 6) |
| U15 | `https://`, 63 times `a`, `.org` | accepted |
| U16 | `https://` and a host of 63 `a`, `.`, 63 `b`, `.`, 63 `c`, `.`, 61 `d` (253 characters) | accepted |
| U17 | the same with 62 `d` (254 characters) | refused (rule 6) |
| U18 | `https://nas.home`, `https://a.test`, `https://a.invalid`, `https://a.localhost`, `https://a.lan`, `https://a.internal` | refused (rule 6) |
| U22 | `https://[::ffff:93.184.216.34]`; `https://[::ffff:093.184.216.34]` | accepted; refused (rule 5) |
| U19 | dev build, `dev_relay` = `http://[::1]:8787`: `http://[::1]:8787` | accepted |
| U20 | the same `dev_relay`: `http://[::1]:8788`, `http://127.0.0.1:8787` | refused |
| U21 | no `dev_relay`: `http://[::1]:8787` | refused (rule 2) |

## 7. Invite code

### 7.1 The code and how it is found

**Layout:** `HOLM-` and 16 characters of the invite alphabet (1.1) in four groups of four, joined by `-`:
`HOLM-XXXX-XXXX-XXXX-XXXX`, 24 characters. This text, in exactly this form, is the **code** for every derivation below.

**Writing:** 16 random bytes from a cryptographic source; character i is `alphabet[byte i & 31]`. The code is shown and
copied in the form above.

**Finding a code in a text** (typed into *Add a friend*, pasted, or copied; FRD-003, CRY-010). In this order:

1. Null, empty, only white space, or more than 10,000 units: no code.
2. Search the first match of this pattern, case-insensitive:
   `(?<![A-Za-z0-9])HOLM[-\s]?([0-9A-Za-z]{4})[-\s]?([0-9A-Za-z]{4})[-\s]?([0-9A-Za-z]{4})[-\s]?([0-9A-Za-z]{4})(?![A-Za-z0-9])`.
   `\s` is one of these units: 09-0D, 20, 85, A0, 1680, 2000-200A, 2028, 2029, 202F, 205F, 3000 (measured). Under
   case-insensitive matching the classes `[A-Za-z]` and `[0-9A-Za-z]` also take the Kelvin sign U+212A; nothing else
   outside ASCII (measured over the whole BMP). The two look-arounds take it too: a Kelvin sign right before `HOLM` or right
   after the last group prevents the match (measured). `HOLM` takes no character outside ASCII.
   With a match, the 16 characters are the four groups joined.
3. Without a match: trim white space at both ends, remove every `-` and every blank (20) (not other white space); if the
   result starts with `HOLM` in any case, remove those four characters. The rest must be exactly 16 units; else no code.
4. For each of the 16 units: take its upper case by the invariant rule (for units outside ASCII the only one that becomes
   a character of interest is U+017F, which becomes `S`; measured over the BMP), then `O` becomes `0`, `I` and `L`
   become `1`. The result must be in the invite alphabet; else no code (so `U` and the Kelvin sign are refused).
5. The code is `HOLM-` and the 16 characters in groups as above.

**Finding a code in a copied text** (the clipboard offer, chat lines): only when the pattern of step 2 matches (at most
10,000 units); then steps 1 to 5. Text without the `HOLM` prefix never counts there.

| ID | Input | Find | In copied text |
| --- | --- | --- | --- |
| I1 | `holm 7kq2 x9xf 4m8p 2rtv` | `HOLM-7KQ2-X9XF-4M8P-2RTV` | the same |
| I2 | `Here: HOLM-7KQ2-X9XF-4M8P-2RTV!` | `HOLM-7KQ2-X9XF-4M8P-2RTV` | the same |
| I3 | `7kq2x9xf4m8p2rtv` | `HOLM-7KQ2-X9XF-4M8P-2RTV` | no code |
| I4 | two blanks, `7KQ2-X9XF 4M8P-2RTV`, two blanks | `HOLM-7KQ2-X9XF-4M8P-2RTV` | no code |
| I5 | `HOLM7KQ2X9XF4M8P2RTV` | `HOLM-7KQ2-X9XF-4M8P-2RTV` | the same |
| I6 | `xHOLM-7KQ2-X9XF-4M8P-2RTV` | no code | no code |
| I7 | `HOLM-7KQ2-X9XF-4M8P-2RTVx` | no code | no code |
| I8 | `HOLM-OIL0-X9XF-4M8P-2RTV` | `HOLM-0110-X9XF-4M8P-2RTV` | the same |
| I9 | `HOLM-UUUU-X9XF-4M8P-2RTV` | no code | no code |
| I10 | `holm`, tab, `7kq2`, A0, `x9xf`, 2003, `4m8p`, LF, `2rtv` | `HOLM-7KQ2-X9XF-4M8P-2RTV` | the same |
| I11 | `HOLM--7KQ2-X9XF-4M8P-2RTV` | `HOLM-7KQ2-X9XF-4M8P-2RTV` | no code |
| I12 | `7KQ2`, tab, `X9XF4M8P2RTV` | no code | no code |
| I13 | `HOLM7KQ2X9XF4M8P2RT` | no code | no code |
| I14 | `HOLM-`, U+212A, `qq2-X9XF-4M8P-2RTV` | no code | no code |
| I15 | `7KQ2X9XF4M8P2RT`, U+017F | `HOLM-7KQ2-X9XF-4M8P-2RTS` | no code |
| I16 | `HOLM-7KQ2-X9XF-4M8P-2RTV` followed by blanks up to 10,001 units | no code | no code |
| I17 | the empty text, and a text of three blanks | no code | no code |

### 7.2 What comes from the code

```
stretched = PBKDF2( password = ASCII bytes of the code, salt = ASCII bytes of "Holm friend invite v2",
                    n = 600000, L = 32 )
derive(purpose, L) = HKDF-Expand( PRK = stretched, info = ASCII bytes of purpose, L )

invite inbox = "holm-inv-" followed by, for each of the 20 bytes b of derive("topic", 20), lower_alphabet[b & 31]
proof        = lower-case hex of derive("proof", 16)          (32 characters 0-9 a-f)
card key     = derive("key", 32)
```

The invite inbox is 29 characters and passes the inbox name check of 4.2. A proof is valid in form only when it is
exactly 32 characters, each `0`-`9` or `a`-`f`; upper case is not a proof. The proof travels in a friend request note
(`formats-notes`); proofs are compared in constant time (CRY-011). So `F76853D5EBFC73E2F0E2D40F5A585778`, the proof of V1
in upper case, is not a proof.

Vector V1 (*computed*), code `HOLM-7KQ2-X9XF-4M8P-2RTV`:

| Value | Result |
| --- | --- |
| stretched | `6F5855264C7C7C2C63821084542D29051DB9652A707AF0173E654EDC768712B7` |
| invite inbox | `holm-inv-ocw7qdbnubmygcgub5yz` |
| proof | `f76853d5ebfc73e2f0e2d40f5a585778` |
| card key | `A3C04EE41C1B3BE556D6BEA14BDD7DDDD011A69634C77E3EB460DACA53D8445B` |

### 7.3 The invite card

The card is what the inviter leaves in the invite inbox on the relay (how it is posted and fetched is in `formats-relay`).

```
card text = "hinv1 " ‖ base64url( nonce (12) ‖ tag (16) ‖ ciphertext )
```

AES-256-GCM with the card key of 7.2, a random 12-byte nonce, and as associated data the ASCII bytes of the invite inbox
name. Again the tag comes before the ciphertext. The plain text is this JSON, default encoder, null written:

| Member | Type | Value |
| --- | --- | --- |
| `C` | text | the inviter's long friend code (section 6), as new Holm writes it |
| `E` | whole number (`long`) | expiry, Unix time in seconds |

**Writing.** `E` is the time of writing plus 43,080 s (12 hours less 120 s), so the card ends a little before the relay
lets it go. Member order `C`, then `E`.

**Reading** (in this order; any failure means "no valid card" and the next card, if any, is tried):

1. The text must start with `hinv1 ` (case-sensitive, exactly one blank) and have at most 4096 units.
2. Decode the rest as base64url (`formats-basics` 6.4).
3. At least 30 bytes (12 + 16 + 2).
4. Open with the card key and the invite inbox name of this code; a failed tag is refused.
5. Parse by the strict reader, as a network body like 6.3 step 4, into `C` (text) and `E` (`long`); names case-sensitive; a missing `E` is 0. The plain text `null` is no card.
6. With `now` the reader's Unix time in seconds: refused when `E < now` or `E > now + 43,500` (12 hours and 5 minutes).
7. Read `C` as a friend code by 6.3 (including the search of step 2). No code: refused.

Vector V2 (*computed*): code of V1, friend code F2, `E` = 1798416000, nonce the 12 bytes 00 to 0B. JSON:

```
{"C":"WNF1.eyJuIjoiTGVuYSIsInQiOiJ3bmYtdzVsZGw2NWE1d3N6YmlrdnJodXdxZnNvbHkiLCJrIjoiTUZrd0V3WUhLb1pJemowQ0FRWUlLb1pJemowREFRY0RRZ0FFVnR4TE91cVc3VjllbENMSW1YMUd2blNIb2U2YWVFVmt2ellLNnNWRnFlcWUtMnhqd05Mblh4OVVuS2dVVVlMRjRwZmNGS0hrSFRaZlRSMGhqb00xdFEifQ","E":1798416000}
```

Card text:

```
hinv1 AAECAwQFBgcICQoLRZ1LKypHMaTilJWgWdXKYrOJLJl9qix4Mdzyd_hxNk5LnBVe9GP6fvpKg_CXfqiAr2rotkG2N_ecOUwwEkxnJzImdfGJXxCTUbxx1ya3qPC_TVgLP6oAS_F12x15i35aXAWm1AQTqlHl06JE6vTqfXQxqG4jtoV2TFHzg7TJJ9d9xT5U_ZW7HlqRpZ38TAbj4yrPD8mNelQy0u-CtUjlsW0M6qirb1fDAOd3ykMAjR2qtgHJ3E0_q2-lgT24cWNmNxP2T0ZZ772r8G2momIm2RNZum6wXghBNLTlRuXrMGCPN1w1cGdCd3Fy8Z38wPOPPxrTt70fndWnpuboYgugpme9DIBc-FaCq0UvCJMbSn4jx3eS9GJedZXE
```

| ID | Reading V2 | Result |
| --- | --- | --- |
| V3 | with `now` = 1798416000 | friend card of F3 |
| V4 | with `now` = 1798416001 | refused (expired) |
| V5 | with `now` = 1798372499 (`E` more than 43,500 s ahead) | refused |
| V6 | with the code `HOLM-7KQ2-X9XF-4M8P-2RTW` | refused (tag) |
| V7 | with one character of the Base64 changed | refused |
| V8 | with `HINV1 ` in front instead of `hinv1 ` | refused |
| V9 | with `now` = 1798372500 (exactly 43,500 s ahead) | friend card of F3 |

More refused cards (*computed*), read with the code of V1 and `now` = 1798416000:

| ID | Card | Result |
| --- | --- | --- |
| V10 | `hinv1 ` and 39 times `A` (29 bytes) | refused (step 3) |
| V11 | `hinv1 ` and 4091 times `A` (4097 units) | refused (step 1) |
| V12 | V2's nonce, plain text `[]`: `hinv1 AAECAwQFBgcICQoLzg_esymrZpLrRFIqBih6oZP2` | refused (step 5) |
| V13 | V2's nonce, plain text `{"C":"WNF1.x","E":1798416000}`: `hinv1 AAECAwQFBgcICQoLTsh0i_TYcV0nsAoYfeeufrOJLJl9qix4MdzyaqMXYUIDyU09ig27Fp8zwImE` | refused (step 7) |
| V14 | V2's nonce, plain text `{"C":` F2 `}`, no `E`: `hinv1 AAECAwQFBgcICQoL4AheTyKVswDlwEUZukww7rOJLJl9qix4Mdzyd_hxNk5LnBVe9GP6fvpKg_CXfqiAr2rotkG2N_ecOUwwEkxnJzImdfGJXxCTUbxx1ya3qPC_TVgLP6oAS_F12x15i35aXAWm1AQTqlHl06JE6vTqfXQxqG4jtoV2TFHzg7TJJ9d9xT5U_ZW7HlqRpZ38TAbj4yrPD8mNelQy0u-CtUjlsW0M6qirb1fDAOd3ykMAjR2qtgHJ3E0_q2-lgT24cWNmNxP2T0ZZ772r8G2momIm2RNZum6wXghBNLTlRuXrMGCPN1w1cGdCd3Fy8Z38wPOPPxrTt70fndWnpuboYgugpme9DIBc-FaCq0V-` | refused (step 6: `E` is 0) |
| V15 | V2's nonce, plain text `null`: `hinv1 AAECAwQFBgcICQoLG9PMxI14_QAK4i4Ipg6A8KbeA9c` | refused (step 5) |
| V16 | `hinv1 ` and 40 times `!` | refused (step 2) |

### 7.4 Stored live codes (`FriendInvites`)

Each entry of `FriendInvites` in `settings.json` (member types and file form in `formats-files`) is one code the user made:

| Member | Value |
| --- | --- |
| `Code` | the code in the 24-character form of 7.1, `HOLM-` and dashes included |
| `Proof` | the proof of 7.2, 32 characters |
| `Expires` | the `E` of the card of this code (7.3) |

Old and new Holm write all three. The keys and the proof of an entry are derived from `Code` again after a start; a
request is compared with the derived proof, which is the stored `Proof` in every entry Holm wrote. An entry whose `Code` is
not in that form exactly is not used and is not changed: it stays in the file until the tidying at start drops it by its
`Expires`, as every entry (`storage.md` S3 step 9). How long an entry counts is in `friends.md`.

## 8. Safety numbers

### 8.1 Two people

For the own key text and the friend's key text:

1. Read each by section 3; both are canonical key texts from here on. A stored friend whose key is refused is not used
   (`friends.md`), so no number is made for it.
2. Order the two texts by `formats-basics` 2.4 (units); the smaller is `first`. Equal texts are allowed.
3. `h1 = SHA-256( UTF-8 bytes of "Holm-E2E-v1|" ‖ first ‖ "|" ‖ second )`, `h2 = SHA-256(h1)`.
4. Twelve groups of five digits: for i in 0..6 the 4 bytes of `h1` from offset 4·i, read as an unsigned big-endian
   32-bit number, modulo 100,000, written in decimal with leading zeros to 5 digits; then the same for `h2`.
5. The text is groups 1 to 6 joined by one blank, LF (0A), groups 7 to 12 joined by one blank. 71 characters. No
   Unicode normalization or other change of the key texts takes place.

`VerifiedSafetyNumber` of a friend in `settings.json` holds exactly this text (with its LF, written as `\n` in JSON). The
mark counts only while the stored text equals the current number unit by unit (CRY-019).

Vector Y1 (*computed*), keys A and B (B's text is the smaller):

```
30949 06327 79310 19969 67732 95804
46755 53608 26267 32880 80434 71728
```

The same for (B, A) and for P2 instead of P1. Vector Y3: own key P1 and the P-384 key of P7 as the friend's: no number.

### 8.2 Group

For a group id (a GUID "N" in lower case, `formats-notes.md`) and the key texts of all members, the own one included.
The id is hashed as stored, unit for unit, with no change of case. There is no minimum number of members: a number is made
for any list whose keys all pass, also one key.

1. Read each key by section 3. If one is refused, no number is made.
2. Remove duplicates (equal units), sort by units.
3. `h1 = SHA-256( UTF-8 bytes of "Holm-GroupE2E-v1|" ‖ group id ‖ "|" ‖ keys joined by "|" )`, `h2 = SHA-256(h1)`.
4. Format as 8.1 steps 4 and 5.

Vector Y2 (*computed*), group id `g1`, members B, A, A:

```
11728 03459 89600 15653 65157 65320
72546 16729 63398 45738 10564 82657
```

`g1` is only a text for the vectors Y2, Y5 and Y6. Vector Y4, group id `0123456789abcdef0123456789abcdef`, members A and B:

```
98806 68734 13642 86609 90697 84026
23173 81755 61766 56398 04704 72447
```

Vector Y5: group id `g1`, members A and the P-384 key of P7: no number. Vector Y6: group id `g1`, member A alone:

```
95650 89112 86810 72415 92010 37865
02646 50907 37824 82586 38207 48451
```

## 9. What new Holm must keep from old data

1. A stored identity is used as it is: the inbox name, the private key and, through 4.1, the kind of token. New Holm never
   makes a new identity in place of one that cannot be opened (CRY-004); replacing an identity is in `crypto.md` (A.7).
2. A private key sealed by new Holm opens in old Holm on the same system and user, and the reverse (CRY-002, CRY-003).
3. Every friend code, invite card, proof and safety number of old Holm reads back to the same values (CRY-008, CRY-009,
   CRY-019, CRY-020). The deliberate exceptions are exactly those that 6.3 and 6.4 state: a server text the check of 6.4
   refuses (then the card holds no code, and an own `FriendsServer` counts as not set and is replaced by the relay at the
   tidying of SET-015), and a name cut between grapheme clusters (F16).

## 10. Open points

| Point | Test that settles it |
| --- | --- |
| Vector of the Windows seal (2.2) is *missing* | CI job *reference data* on Windows (`ci.md`): new Holm seals K1, 2.10.1's call opens it to the same 138 bytes, and the reverse, under one test user; a blob with another entropy is refused. Until then this contract counts as unfinished |
| All other vectors are *computed*, none *recorded* | The same job runs 2.10.1's own code on the inputs of sections 2 to 8 and compares. Results must be equal, except where this file states a difference: F16, and server texts that 6.4 refuses and 2.10.1 accepts (also inside F vectors). The `dev_relay` rows U19 to U21 are not compared |
| PKCS#8 forms other than 2.1 that old Holm took in (2.1 Reading) | A fixture of the same key A from OpenSSL (with `[0]` parameters, without `[1]`) read by 2.10.1 in CI |
| 6.4 was compared with 2.10.1's check on Windows only | CI job *reference data*: U1 to U18, U22 and at least 200 generated server texts, read by 2.10.1 and by new Holm on both systems; a text new Holm accepts and 2.10.1 refuses is a failure |
