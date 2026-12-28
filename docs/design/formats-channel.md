# Format contract: encrypted channel, nearby key exchange, Beam code, transit relay greeting

This contract lays down the bytes two Holms exchange when they move files, pictures and sound: the meeting secret and
what is derived from it (section 3), the Beam code that carries a secret as text (section 4), the greeting of the
transit relay (section 5), the key exchange between two Holms in one network (section 6) and the encrypted channel
that runs on top of all of them (section 7). Text, Base32 and hex rules come from `formats-basics.md`. **State:**
finished as far as a script can check. Every vector is *computed*: made on 2026-12-27 by a throwaway Python program
(library `cryptography` 51.0.1) and checked where marked by a second throwaway program on .NET 10, the runtime 2.10.1
ships with, using the same library calls. S1 to S9, C1, C2, N1 to N7 and F1 to F3 were *computed* again on 2026-12-28
by a second reader with an independent program and agree. No vector is *recorded* from a running 2.10.1; section 9 names the job.

Words used below:

- **Secret**: the random bytes two Holms share to meet; everything else in sections 3 to 5 is derived from it.
- **Initiator** and **responder**: the two roles in one channel. The role decides the nonces (section 7), so both sides
  must agree on it; section 2 says who has which role.
- **Test keys** below are P-256 private scalars made of one repeated byte: key A is 32 bytes `11`, key B 32 bytes `22`,
  key M 32 bytes `33`. They are test values only.
- Hex is written in capitals with no separators; `||` means "followed by".

## 1. Who reads and writes it

| Part | Written by | Read by |
| --- | --- | --- |
| Secret, key, token (section 3) | old and new Holm, from a secret that came in a sealed note (`formats-notes`) or a Beam code | the other Holm |
| Beam code (section 4) | the sender of *Send with a code*, on the clipboard | any Holm that finds it in a text |
| Greeting (section 5) | every Holm that meets another over the internet | the transit relay `transit.magic-wormhole.io`, TCP port 4001, or the server in the setting `Relay` (`formats-files`) |
| Nearby key exchange (section 6) | both Holms of a direct connection in one network | the other one |
| Channel frames (section 7) | both sides of every transfer, stream and call | the other side |

These formats are unchanged since the app was called WinNotch; the labels keep that name. 2.10.0 and 2.10.1 use them as
described. Which earlier versions differ: not found.

## 2. Roles

| Use | Initiator | Responder | Meets by |
| --- | --- | --- | --- |
| Beam to a friend or an own computer | the sender | the receiver, also when it only declines | transit relay |
| Beam with a code | the sender (who made the code) | whoever uses the code | transit relay |
| Screen stream, also every reconnect | the person who shares the screen | the viewer, also when it declines | transit relay |
| Call, also every reconnect | the caller | the person called, also when it declines | transit relay |
| Beam to someone nearby | the side that opens the TCP connection (the sender) | the side that accepts it | direct TCP, section 6 |

The role is not who speaks first; which message comes first is in `formats-transfer` and `formats-streams`.

## 3. Secret, channel key and meeting token

1. The **channel key** is HKDF-SHA256 (RFC 5869) of the secret with no salt (HKDF uses 32 zero bytes then), info the 24
   ASCII bytes `WinNotch transfer key v1`, output 32 bytes.
2. The **meeting token** is the same with info the 23 ASCII bytes `WinNotch relay token v1`, output 32 bytes.
3. A secret may have any length; HKDF takes all of it. A Beam code carries 16 bytes (section 4). The length of the secret
   in each note is in `formats-notes`.
4. **Reconnect secret** of a stream or call, for attempt number `n` (1, 2, 3 and so on; the counting rules are in
   `formats-streams`): SHA-256 of the original secret || the UTF-8 bytes of the label. The label is
   `holm-stream-reconnect:` or `holm-call-reconnect:`, then `n` in decimal ASCII digits without leading zeros. The
   32-byte result is then a secret like any other: its key and token come from 1 and 2.

Vectors (*computed*):

| ID | Input | Output |
| --- | --- | --- |
| S1 | secret `000102030405060708090A0B0C0D0E0F`, key | `1650FD33AE80D3B084DE13954054A0AADF30B88C1274EE8EEBC42C2DA39BAD70` (also .NET) |
| S2 | same secret, token | `A7D6F4F7B951C242F30437EF2801029C824006A3304B14AE0EC9ED7E800FC3E8` |
| S3 | secret 16 × `FF`, key | `75B39275C96D2F0E8360EEC9D5B5788CB44C1BD614ED963B589625A35A76958F` |
| S4 | secret 16 × `FF`, token | `7C47618EC52E769D77A4DAEF497116D4D296798CAF346067F1A17987BBD07DD8` |
| S5 | S1's secret, `holm-stream-reconnect:1` | `D106B8D7FD0DBED3ED6073952D9DD105C0FA11DCE9104F79ED4CC6BC8683BD80` |
| S6 | S1's secret, `holm-stream-reconnect:2` | `76D0F4982C39720CAC52E2104BA4989F629B947CF55170AE7A004D97F3C3D283` |
| S7 | S1's secret, `holm-call-reconnect:1` | `7F699244207D5AA255452C2F4047A04470F25D270AEB6281EC50381CA07EABDA` |
| S8 | S1's secret, `holm-call-reconnect:2` | `144BAF33B6672E1F5D39698AD2E316194E2B58BF353C9EA4C8491D465636E0C9` |
| S9 | secret `000102…1F` (32 bytes), `holm-call-reconnect:1` | secret `94DBC9614D7AE4F7AE5EB89B1B72F3B8F5C697222BD8CD22EC49867CD1B94537`, its token `2192982D77AB712304E5C1275896DEDAE1B46C19ECA8169C4BAFAFDD7F5C3FA2`, its key `CEB4C7264D322F2FDB119877C9CA73276751DB40F6DF14252A039CC6050F398A` |

A stream reconnect and a call reconnect of the same secret and attempt never give the same result (S5 against S7).

## 4. Beam code

### 4.1 Layout

`WN-` then 26 Base32 characters (`formats-basics.md` 6.5) of the 16-byte secret, in five groups of 5, 5, 5, 5 and 6
characters joined by `-`: 32 ASCII characters in all. 128 bits fill 25 characters and 3 bits; the 26th character holds
those 3 bits and two zero bits on the right.

### 4.2 Writing

1. The secret is 16 bytes from the system's secure random source, new for every *Send with a code*.
2. The code is written in capitals exactly as in 4.1.
3. The text copied to the clipboard is `Holm Beam code: ` followed by the code.

### 4.3 Reading (finding a code in a text)

1. A text that is empty or longer than 10,000 UTF-16 units holds no code.
2. Find the first place, from the left, where this pattern stands, letters compared without case: `WN-`, then five
   groups of characters of the set `A-Z 2-7` (also `a-z`), of lengths 5, 5, 5, 5 and 6, joined by `-`.
3. The character just before the match and just after it must not be an ASCII letter (`A-Z`, `a-z`) or digit (`0-9`).
   Any other character, also `é`, `_` or a blank, or the start or end of the text, is a valid border. If the first place
   fails this rule, the search goes on to the right.
4. Join the 26 characters, take them as upper case, and read Base32 most significant bit first. The first 16 whole bytes
   are the secret; the last 2 bits of the 26th character are dropped whatever they are.
5. The code is then written again as in 4.2 (so it is always shown in capitals, with zero end bits).

Old Holm's pattern also takes the Kelvin sign U+212A where it takes `K` or `k`, and then decodes a different secret.
New Holm must treat only the ASCII characters named above as part of a code; U+212A ends a group like any other character
that is not in the set. Neither version ever writes U+212A, so codes made by a Holm are not affected.

Vectors (*computed*; C2 to C8 checked with .NET's pattern):

| ID | Input | Result |
| --- | --- | --- |
| C1 | secret `000102030405060708090A0B0C0D0E0F`, written | `WN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB4` |
| C2 | secret 16 × `FF`, written | `WN-77777-77777-77777-77777-777774` |
| C3 | `hey, holm beam code: wn-aaaqe-ayeau-daoca-jbifq-ydiob4` | secret of C1, code `WN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB4` |
| C4 | `XWN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB4` | no code |
| C5 | `WN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB4X` | no code |
| C6 | `éWN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB4é` and `_WN-…YDIOB4_` | secret of C1 |
| C7 | `WN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB7` | secret of C1 (end bits dropped), code shown as `…-YDIOB4` |
| C8 | `WN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIO1B4`, `WN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB` | no code (`1` is not Base32; last group too short) |
| C9 | C1's code with one character replaced by U+212A | no code in new Holm |
| C10 | a text of 10,001 units that contains C1's code | no code |

## 5. Transit relay greeting

The transit relay pairs two TCP connections that send the same token and then copies bytes between them. Its behaviour
is in `docs/architecture.md` 8.1.

### 5.1 Writing

1. Connect by TCP to the relay. Address: the setting `Relay` if it is set and valid (`formats-files`), else
   `transit.magic-wormhole.io` port 4001. Which addresses may be used and how they are tried is in `dialler.md`.
2. Send, in ASCII, exactly: `please relay ` || the 32-byte meeting token as 64 lower-case hex digits || ` for side ` ||
   the side as 16 lower-case hex digits || one LF (`0A`). No CR. Nothing else is sent before the answer.
3. The **side** is 8 random bytes. Old Holm makes a new side for every connection; new Holm makes one side per meeting and
   keeps it for every try of that meeting (`docs/architecture.md` 8.1 gives the reason). The relay only needs the two
   sides of one meeting to differ.

### 5.2 Reading the answer

1. Read single bytes up to the first LF. The bytes before it are the answer, each byte taken as one character.
2. If the connection closes first, the try failed. If 200 bytes have come without LF, the try failed.
3. The answer `ok` (exactly the two bytes `6F 6B`) means the other side is there: from the next byte on, the
   connection carries the channel of section 7 (or, nearby, nothing of this section is used).
4. Any other answer, also `ok` with a CR before the LF, means the try failed. For the log or a message, keep only the
   bytes 20 to 7E, remove unsafe characters (`formats-basics.md` 7.2 without line breaks and without the joiner) and cut
   to 120 characters.
5. A failed try is repeated after 3 s with a new connection, until the wait of that use is over (the waits are in the
   chapters: BEA-028, CAL).

Vector G1 (*computed*): token S2, side `0001020304050607` gives the 103 bytes
`please relay a7d6f4f7b951c242f30437ef2801029c824006a3304b14ae0ec9ed7e800fc3e8 for side 0001020304050607` followed
by `0A`.

| ID | Answer bytes | Result |
| --- | --- | --- |
| G2 | `6F 6B 0A` | met |
| G3 | `6F 6B 0D 0A` | failed |
| G4 | `69 6D 70 61 74 69 65 6E 74 0A` (`impatient`) | failed |
| G5 | 200 bytes `41` and no LF | failed after the 200th byte |
| G6 | `6F` then the connection closes | failed |

## 6. Nearby key exchange

Used only between two Holms in one network: the sender opens a TCP connection to the port the receiver announced
(`formats-transfer`). Nothing of sections 3 to 5 is used.

### 6.1 Layout, in each direction

| Offset | Length | Content |
| --- | --- | --- |
| 0 | 2 | length L of the key, unsigned, big-endian |
| 2 | L | the public key as SubjectPublicKeyInfo DER, P-256, uncompressed point |

New Holm writes L = 91 (`00 5B`). The 91 bytes are the 27 fixed bytes
`3059301306072A8648CE3D020106082A8648CE3D03010703420004` followed by X and Y, 32 bytes each, big-endian.

### 6.2 Steps (both sides the same)

1. Make a new P-256 key pair for this connection; it is never stored or used again.
2. Write the 2 length bytes and the own 91 bytes. Write before reading: both sides write first.
3. Read 2 bytes: L. If L is below 32 or above 512, refuse.
4. Read L bytes. Refuse unless they are exactly one SubjectPublicKeyInfo of the named curve P-256 (OID
   `1.2.840.10045.3.1.7`) with an uncompressed point on the curve, taking all L bytes. In practice that is L = 91 and the
   27 fixed bytes above; new Holm must check this before it hands X and Y to the library, which checks the point.
5. Z = the 32-byte X coordinate of the shared ECDH point, big-endian.
6. T = SHA-256 of the initiator's 91 bytes || the responder's 91 bytes (the bytes as sent, without length).
7. Channel key = SHA-256 of the 15 ASCII bytes `WinNotch LAN v1` || Z || T.
8. Check code = SHA-256 of T || the 15 ASCII bytes `Holm LAN SAS v1`; take its first 4 bytes as an unsigned big-endian
   number, modulo 1,000,000, written as exactly 6 decimal digits with leading zeros.
9. Start the channel of section 7 with the channel key and the role of section 2. The channel counts as *not
   authenticated*: the user sees the check code (BEA-009).

Refusal at 3 or 4 ends this connection only. Times: the sender has 8 s for connecting and steps 1 to 8 together; the
receiver has 20 s for steps 1 to 8 and the first frame of the channel together (BEA-009, CRY-018). How many connections
the receiver takes at once is in `formats-transfer`.

### 6.3 Vectors (*computed*)

Key A is the initiator, key B the responder.

| ID | What | Value |
| --- | --- | --- |
| N1 | A's 91 bytes | `3059301306072A8648CE3D020106082A8648CE3D030107034200040217E617F0B6443928278F96999E69A23A4F2C152BDF6D6CDF66E5B80282D4ED194A7DEBCB97712D2DDA3CA85AA8765A56F45FC758599652F2897C65306E5794` (also .NET) |
| N2 | B's 91 bytes | `3059301306072A8648CE3D020106082A8648CE3D03010703420004D65A93977CAA3D1B081852FF57A79E465F1660577304BAEAD505DD3A48589CF350185E895372DF6221EA3A137557E473FDDB6755F05BD507C3C533FCE9C91285` |
| N3 | Z | `CCFC261F58193C98CA4AD4A53BBAC6F0EE29BC4D48438090446908622CA79AF6` |
| N4 | T | `D0AA8A2876B5D169470BFB6F5867E05A28B317F1C0DF983ACA78781A50218C70` |
| N5 | channel key | `F62AD101C9646BE7501E2A2DB9BFCBDE1B3437F1415F9CBB5632F41B3051E551` (also .NET) |
| N6 | check code | `465838` |
| N7 | M sits between A and B with key M toward both | A shows `170010`, B shows `789174`: different |

Refusals (*computed*, .NET's import checked for N9 to N13):

| ID | Received | Result |
| --- | --- | --- |
| N8 | length `00 1F` or `02 01` | refused before reading the key |
| N9 | A's key compressed (L = 59, point `02` + X) | refused |
| N10 | N1 with its last byte changed (point not on the curve) | refused |
| N11 | N1 followed by one byte `00`, L = 92 | refused (not all bytes taken) |
| N12 | a P-384 key | refused |
| N13 | A's key with the curve written out instead of named | refused |

## 7. Encrypted channel

### 7.1 Frame layout

| Offset | Length | Content |
| --- | --- | --- |
| 0 | 4 | length F = length of the message + 16, signed 32-bit, big-endian |
| 4 | F − 16 | the message encrypted with AES-256-GCM |
| 4 + F − 16 | 16 | the GCM tag |

No associated data. The nonce is 12 bytes: the direction as unsigned 32-bit big-endian, then the frame counter as
unsigned 64-bit big-endian. The initiator sends with direction 1 and receives with direction 2; the responder the
reverse. Each direction counts its frames from 0. A message is 0 to 1,048,576 bytes; an empty message is valid.

### 7.2 Writing

1. A message longer than 1,048,576 bytes is refused before anything is sent; the channel stays usable.
2. When 2^48 frames have been sent, no more are sent and the send direction is closed.
3. Encrypt with the next counter, then write the whole frame. Two sends never interleave: one frame is written
   completely before the next starts.
4. If the write fails or is cancelled after it began, the send direction is closed for good.

### 7.3 Reading, in this order

1. When 2^48 frames have been received, both directions are closed.
2. Read 4 bytes: F. If F is below 16 or above 1,048,592 (a negative number counts as below), the channel is broken:
   both directions close. This happens before any memory is reserved for the frame.
3. Read F bytes.
4. Decrypt with the next counter of the receive direction. If the tag does not fit, both directions close. A changed,
   dropped, reordered, repeated or reflected frame always fails here, because its nonce or bytes differ.
5. If the connection ends or the read is cancelled during 2 to 4, the receive direction is closed for good.
6. Once a direction is closed, every later send or receive on it fails at once.

### 7.4 Vectors (*computed*)

Channel key S1. F1 is checked with .NET.

| ID | What | Frame |
| --- | --- | --- |
| F1 | initiator, counter 0, message `hello` | `000000156205C6BF2D78A53066F64B9D70CE104070115A4367` |
| F2 | initiator, counter 1, empty message | `000000102D2F8078D7A20E8B87716F6D15A7DE89` |
| F3 | responder, counter 0, message `hi` | `00000012770DB186579669BA5D981211E5D348DD1C6D` |

| ID | The responder receives | Result |
| --- | --- | --- |
| F4 | F1 then F2 | `hello`, then the empty message |
| F5 | F1 with its last byte changed | refused; channel broken both ways |
| F6 | F1 twice | the first is taken, the second refused |
| F7 | F2 before F1 | refused |
| F8 | header `0000000F`, `00100011` or `80000000` | refused before memory is reserved |
| F9 | header `00100010` (1,048,592) then fewer bytes and the end of the connection | receive direction closed |

| ID | The initiator receives | Result |
| --- | --- | --- |
| F10 | its own F1 sent back | refused |

## 8. Things new Holm must not change

1. The five labels, byte for byte: `WinNotch transfer key v1`, `WinNotch relay token v1`, `WinNotch LAN v1`,
   `Holm LAN SAS v1`, and the two reconnect prefixes `holm-stream-reconnect:` and `holm-call-reconnect:`.
2. The curve P-256 for everything old Holm reads (`docs/architecture.md` 8.6). A second suite between two new Holms is an
   open decision (CRY-040) and is not part of this contract.

## 9. Open points

| Point | Test that settles it |
| --- | --- |
| All vectors are *computed*, none *recorded* from 2.10.1 | CI job *reference data* (`ci.md`) runs 2.10.1's code on the inputs of S, C, G, N and F and compares |
| Which SubjectPublicKeyInfo encodings other than the 91-byte form 2.10.1 accepts (other DER of the same key) | Not found. The same job feeds variants to 2.10.1's import; old Holm never writes them, so new Holm refusing them loses nothing |
| A point that is not on the curve is refused on Windows; on Linux not measured | The same job on Linux with N10 |
| Whether earlier versions than 2.10.0 use the same formats | Read the tags of earlier versions |
