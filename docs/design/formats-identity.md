# Format contract: identity

Who a user is to friends: the private key and how it is kept, the public key text, every key and token derived from
the private key, the inbox name, the long friend code, the invite code with its sealed card, and safety numbers.
Text, JSON, numbers, Base64 and text cleaning follow `formats-basics.md` and are not repeated. **State:** not finished.
Every vector below is *computed*: made on 2026-12-27 by a throwaway program on .NET 10 (SDK 10.0.402, Windows) with the
library calls 2.10.1 uses and the test keys of section 1.3. One vector is *missing*: the Windows seal (section 2.2),
which only a Windows user account can make and open; section 10 names the job. Nothing here is *recorded* from a running
2.10.1.

Words used below, beyond those of `formats-basics.md`:

- **Identity** is one P-256 private key plus one inbox name. **Inbox name** (also *topic*) is the name of the mailbox on
  Holm's relay where friends leave notes for the user.
- **D** is the private scalar of the key: exactly 32 bytes, big-endian, with leading zero bytes kept.
- **SPKI** is the DER `SubjectPublicKeyInfo` of the public key; **PKCS#8** the DER `PrivateKeyInfo` of the private key.
- **ASCII bytes** and **UTF-8 bytes** of a text: its encoding as bytes; every label in this file is ASCII, so both give the
  same bytes for labels.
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

All are standard; no step below may be built from anything else.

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

The private key is a P-256 key in this exact DER layout of 138 bytes (`formats-basics` 8.1). Offsets in bytes, hex:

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

**Reading.** New Holm takes any DER PKCS#8 that holds an unencrypted P-256 ECPrivateKey: with or without the
`[0]` parameters and with or without the `[1]` public key. The key is refused when the curve is not P-256, D is 0 or
not below the group order, the DER has bytes after its end, or a present `[1]` public key does not belong to D. Not found:
a released Holm that wrote another form; the wider reading only guards against a form written by another library on
Linux (CRY-002, CRY-003). After reading, the key is written back in the 138-byte form only when it is written anyway.

Vector K1 (*computed*), key A:

```
308187020100301306072A8648CE3D020106082A8648CE3D030107046D306B02010104208C79571E3614178B847D0EFD939967E5676AACE497F675CE26EBA30F73582567A1440342000456DC4B3AEA96ED5F5E9422C8997D46BE7487A1EE9A784564BF360AEAC545A9EA9EFB6C63C0D2E75F1F549CA8145182C5E297DC14A1E41D365F4D1D218E8335B5
```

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

Reading calls `CryptUnprotectData` with the same entropy and flag. Any failure (other user, other computer, other entropy,
damaged bytes) means "cannot be opened" (CRY-004). The blob itself is Windows' own format; new Holm neither builds nor
parses it. Vector: *missing* (section 10).

### 2.3 `FriendsKey` on Linux

`FriendsKey` is the standard Base64 of this sealed value:

| Offset | Length | Value |
| --- | --- | --- |
| 0 | 1 | version, always `01` |
| 1 | 12 | nonce, random |
| 13 | 16 | AES-256-GCM tag |
| 29 | n | AES-256-GCM ciphertext of the 138 bytes of 2.1 (so n is 138) |

The AES key is the whole content of `secret.key` in the data folder: exactly 32 random bytes, nothing else. The associated
data is the ASCII bytes of `WinNotch friends key`. Note the order: the tag comes **before** the ciphertext.

Reading: a value shorter than 29 bytes or with a first byte other than `01` is refused before `secret.key` is read; a
failed tag is refused. Both mean "cannot be opened" (CRY-004). The same layout with other purpose texts seals other
secrets; those purposes are in `formats-files` and `formats-account`. Where `secret.key` is, its file checks, and how it is
made once are in `formats-files` (CRY-003).

Vector S1 (*computed*): key `202122…3F` (the 32 bytes 20 to 3F), nonce `404142…4B` (the 12 bytes 40 to 4B), data
`01 02 03`, purpose `WinNotch friends key` gives

```
01404142434445464748494A4B6D29C8F56CFD14BFFA7A565BC1F49A5FC356BE
```

Vector S2: the same with the first byte `02`: refused. Vector S3: S1 with its last byte changed: refused.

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
| P5 | the SPKI of key A with one byte 00 appended | refused |
| P6 | key A as a compressed point: header `3039301306072A8648CE3D020106082A8648CE3D030107032200`, then `02` or `03` and X | refused |
| P7 | any P-384 key (a 160-character text) | refused |
| P8 | 201 characters of `A` | refused (rule 2) |
| P9 | `not a key` | refused |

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

**Reading `FriendsTopic`** (and any inbox name in a card, a note or the account): 1 to 64 units, each `A`-`Z`, `a`-`z`,
`0`-`9`, `_` or `-`; anything else is refused. A friend's inbox name need not start with `wnf-`. Note that a text with a
line break at the end is refused (no regular expression end-of-line rule).

| ID | Input | Result (*computed*) |
| --- | --- | --- |
| R1 | key A, v2 token | `v9b7Gd9DzGukedWNRD2RR54Aoer9FUUIkVB3LfL10JE` |
| R2 | inbox(R1) | `wnf-w5ldl65a5wszbikvrhuwqfsoly` |
| R3 | key A, stored inbox `wnf-abcdefghijklmnopqrstuvwxyz` (not R2), so v1 | `YW5QxXpuqDX0qDXIKb3JCCOtZXMbWB2GMuuUXm9ideM` |
| R4 | inbox name `wnf-abc` followed by LF | refused |
| R5 | inbox name of 65 letters | refused |
| R6 | inbox name `holm.x` | refused |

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

1. `n`: the user's profile name as one clean line of at most 40 characters (`formats-basics` 7.3); if there is none, the
   computer account's name cleaned the same way. Old Holm cuts every name it reads at 40 units (6.3), so new Holm
   writes a name of at most 40 grapheme clusters **and** at most 40 units, cut between whole grapheme clusters (FRD-005).
   If the result is empty, `n` holds the text `Friend`.
2. `t`: the own inbox name.
3. `k`: the own canonical key text.
4. `s`: always written. It is `FriendsServer` from the settings when set (trimmed, every `/` at the end removed), else the
   relay address `https://relay.holmnotch.ch`. New Holm writes `s` also in the very first code of a new identity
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
4. **Parse** the bytes as JSON by the strict reader (`formats-basics` 5) into the four text members of 6.1, names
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
   boundary and has at most 40 units (CRY-008: old Holm cut at exactly 40 units and could split an emoji; new Holm must
   not). No trim after the cut.

The result is a friend card: name, inbox name, canonical key, server (or none).

### 6.4 Server check

A server is accepted when all of these hold (CRY-026). The checks are on the text after 6.3 step 7.

1. Not null, not only white space; at most 2048 and at least 8 units; no white space or control character anywhere.
2. No `@`, `?` or `#` anywhere.
3. An absolute URL with scheme `https`. (`http` is only taken in a test build for a loopback address; not in a release.)
4. Port 443: no port, or the port written as `443`. Any other port is refused.
5. The path is empty or `/`; anything else is refused.
6. The host is a DNS name with at least one `.`, not `localhost`, and not ending in `.local`, `.localhost`, `.lan`,
   `.internal`, `.home`, `.test` or `.invalid` (compared without case, after removing one `.` at the end); or an IPv4 or
   IPv6 address that is public. Not public are, for IPv4 (an IPv4 address mapped into IPv6 counts as IPv4): 0.0.0.0/8,
   10.0.0.0/8, 100.64.0.0/10, 127.0.0.0/8, 169.254.0.0/16, 172.16.0.0/12, 192.0.0.0/24, 192.0.2.0/24, 192.168.0.0/16,
   198.18.0.0/15, 198.51.100.0/24, 203.0.113.0/24, 224.0.0.0 and above; for IPv6 every address outside 2000::/3, and
   2001:db8::/32, 2001::/32, 2002::/16. The same list holds for every connection (`dialler.md`).
7. The host, in lower case without a `.` at the end, does not contain `holynotch`, and is not `elifox.ch` or
   `62-83-85-236.sslip.io` or a subdomain of them (FRD-026).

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
   outside ASCII (measured over the whole BMP). `HOLM` takes no character outside ASCII.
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
(`formats-notes`); proofs are compared in constant time (CRY-011).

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
5. Parse by the strict reader into `C` (text) and `E` (`long`); names case-sensitive; a missing `E` is 0.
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

## 8. Safety numbers

### 8.1 Two people

For the own key text and the friend's key text:

1. Read each by section 3. A key that is refused is used as its text unchanged (not found: a stored friend whose key is
   refused; the rule only makes the number defined).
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

The same for (B, A) and for P2 instead of P1.

### 8.2 Group

For a group id (its text form is in `formats-notes`) and the key texts of all members, the own one included:

1. Read each key by section 3; a refused key stays as its text.
2. Remove duplicates (equal units), sort by units.
3. `h1 = SHA-256( UTF-8 bytes of "Holm-GroupE2E-v1|" ‖ group id ‖ "|" ‖ keys joined by "|" )`, `h2 = SHA-256(h1)`.
4. Format as 8.1 steps 4 and 5.

Vector Y2 (*computed*), group id `g1`, members B, A, A:

```
11728 03459 89600 15653 65157 65320
72546 16729 63398 45738 10564 82657
```

## 9. What new Holm must keep from old data

1. A stored identity is used as it is: the inbox name, the private key and, through 4.1, the kind of token. New Holm never
   makes a new identity in place of one that cannot be opened (CRY-004); replacing an identity is in `crypto.md` (A.7).
2. A private key sealed by new Holm opens in old Holm on the same system and user, and the reverse (CRY-002, CRY-003).
3. Every friend code, invite card, proof and safety number of old Holm reads back to the same values (CRY-008, CRY-009,
   CRY-019, CRY-020).

## 10. Open points

| Point | Test that settles it |
| --- | --- |
| Vector of the Windows seal (2.2) is *missing* | CI job *reference data* on Windows (`ci.md`): new Holm seals K1, 2.10.1's call opens it to the same 138 bytes, and the reverse, under one test user; a blob with another entropy is refused. Until then this contract counts as unfinished |
| All other vectors are *computed*, none *recorded* | The same job runs 2.10.1's own code on the inputs of sections 2 to 8 and compares |
| PKCS#8 forms other than 2.1 that old Holm took in (2.1 Reading) | A fixture of the same key A from OpenSSL (with `[0]` parameters, without `[1]`) read by 2.10.1 in CI |
| Host checks of 6.4 follow .NET's URL parser (IDN host names, IPv4 in short or hexadecimal forms, IPv6 zone ids) | A table of 200 server texts read by 2.10.1 and by new Holm in CI; every difference is a finding |
| Cut of a received name (6.3 step 8): CRY-008 says "without cutting an emoji in half", not whether a whole grapheme cluster or a whole code point is kept | The owner decides; vector F16 shows the grapheme reading |
| Group id text form | Laid down in `formats-notes`; Y2 uses `g1` only as a text |
