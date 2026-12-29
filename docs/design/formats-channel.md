# Format contract: encrypted channel, nearby key exchange, Beam code, transit relay greeting

This contract lays down the bytes two Holms exchange when they move files, pictures and sound: the meeting secret and
what is derived from it (section 3), the Beam code that carries a secret as text (section 4), the greeting of the
transit relay (section 5), the key exchange between two Holms in one network (section 6) and the encrypted channel
that runs on top of all of them (section 7). Text, Base32 and hex rules come from `formats-basics.md`. **State:**
finished as far as a script can check. Every vector is *computed*: made on 2026-12-27 by a throwaway Python program
(library `cryptography` 51.0.1) and checked where marked by a second throwaway program on .NET 10, the runtime 2.10.1
ships with, using the same library calls. S1 to S9, C1, C2, N1 to N7 and F1 to F3 were *computed* again on 2026-12-28
by a second reader with an independent program and agree. S10 to S13 and A6 were added on 2026-12-29 (S10 to S13 computed
in Python and on .NET 10, A6 tried on .NET 10), and N14 is N1 with one byte changed. No vector is *recorded* from a running 2.10.1; section 9 names the job.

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

2.10.0 and 2.10.1 use everything as described. The labels that say `WinNotch` keep the app's former name. The stream
reconnect of section 3 exists since 2.9.0 (`formats-streams.md`). Which earlier versions differ otherwise: not found.

## 2. Roles

| Use | Initiator | Responder | Meets by |
| --- | --- | --- | --- |
| Beam to a friend or an own computer | the sender | the receiver, also when it only declines | transit relay |
| Beam with a code | the sender (who made the code) | whoever uses the code | transit relay |
| Screen stream, also every reconnect | the person who shares the screen | the viewer, also when it declines | transit relay |
| Call, also every reconnect | the caller | the person called, also when it declines | transit relay |
| Beam to someone nearby | the side that opens the TCP connection (the sender) | the side that accepts it | direct TCP, section 6 |

The code for sections 3, 4, 6 and 7 is in `holm-crypto` (`crypto.md` F15 to F17); `holm-wire` re-exports it. The role is not who speaks first; which message comes first is in `formats-transfer` and `formats-streams`.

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
| S10 | S1's secret, `holm-stream-reconnect:4` | `396871F2D1033E7EFF680F2E56D044F6BCF7F9F64587DBAE3BAEEE7D8EFB9D7B` |
| S11 | S1's secret, `holm-stream-reconnect:10` | `37C6AB3A182409C562DCC781A03B777CEFF828BACC37C188AE71B8A6EDD5E81D` |
| S12 | S1's secret, `holm-call-reconnect:4` | `155DF892E12B43DA1DA4F3832CBA82CD41F27F987536A7AB4EF6AC21E5242C95` |
| S13 | S1's secret, `holm-call-reconnect:10` | `58777896019AE9EDF7B0F02D87C85EF9AB66B31A8507A763F661ED9D7FA76E1F` |

A stream reconnect and a call reconnect of the same secret and attempt never give the same result (S5 against S7).

## 4. Beam code

### 4.1 Layout

`WN-` then 26 Base32 characters (`formats-basics.md` 6.5) of the 16-byte secret, in five groups of 5, 5, 5, 5 and 6
characters joined by `-`: 33 ASCII characters in all (3 for `WN-`, 26 Base32, 4 hyphens). 128 bits fill 25 characters and 3 bits; the 26th character holds
those 3 bits and two zero bits on the right.

### 4.2 Writing

1. The secret is 16 bytes from the system's secure random source, new for every *Send with a code*.
2. The code is written in capitals exactly as in 4.1.
3. The text copied to the clipboard is `Holm Beam code: ` followed by the code.

### 4.3 Reading (finding a code in a text)

1. A text that is empty or longer than 10,000 UTF-16 units holds no code. (The "10,000 characters" of CRY-015 and BEA-007
   are these units.)
2. Find the first place, from the left, where this pattern stands, letters compared without case: `WN-`, then five
   groups of characters of the set `A-Z 2-7` (also `a-z`), of lengths 5, 5, 5, 5 and 6, joined by `-`.
3. The character just before the match and just after it must not be an ASCII letter (`A-Z`, `a-z`) or digit (`0-9`).
   Any other character, also `é`, `_` or a blank, or the start or end of the text, is a valid border. If the first place
   fails this rule, the search goes on to the right. (A second match that starts inside a rejected one would have a
   letter or digit before it, so where exactly the search resumes cannot change the result.)
4. Join the 26 characters, take them as upper case, and read Base32 most significant bit first. The first 16 whole bytes
   are the secret; the last 2 bits of the 26th character are dropped whatever they are.
5. The code is then written again as in 4.2 (so it is always shown in capitals, with zero end bits).

Only the ASCII characters named above are part of a code, `WN-` included. The match must not use Unicode case rules:
U+212A (Kelvin sign) is not a `K` and U+017F (long s) is not an `S`. No Holm writes either.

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
| C9 | secret 16 × `52`, written | `WN-KJJFE-USSKJ-JFEUS-SKJJF-EUSSKI` (read back, it gives the secret) |
| C9a | C9's code with its first `K` replaced by U+212A | no code |
| C9b | C9's code with its first `S` replaced by U+017F | no code |
| C10 | a text of 10,001 units that contains C1's code | no code |
| C11 | the empty text | no code |

## 5. Transit relay greeting

The transit relay pairs two TCP connections that send the same token and then copies bytes between them. Its behaviour
is in `docs/architecture.md` 8.1.

### 5.1 Writing

1. Pick the address from the setting `Relay` (text or null, `formats-files`), then connect by TCP.
   1. No value, empty, or only white space (Unicode `White_Space`): `transit.magic-wormhole.io`, port 4001.
   2. Split at the **last** `:`. Before it is the host, which must not be empty; after it is the port: decimal digits
      (leading zeros allowed) with a value of 1 to 65535, with an optional leading `+` directly before the digits.
      Around this, and nowhere inside it, any number of the characters U+0009 to U+000D and U+0020 are ignored.
   3. A value that does not split like this is unreadable and counts as none: use the default.
   4. The host is taken as it stands (no trimming). If it starts with `[`, ends with `]` and what stands between them is an
      IPv6 address, alone or followed by `%` and a zone of at least one character (any characters; whether the zone
      exists is left to the name lookup), that one pair is removed. Every other host keeps its brackets (the host of
      `[]:4001` is `[]`, which resolves to nothing; `[fe80::1%]:4001` keeps its brackets too).
2. Connection rules, the same for the default and for `Relay`: plain TCP, never TLS, never through a system proxy. Resolve
   the host once in each try, anew for the next one. Only the **addresses** are checked, not the form of the host name (`relay` or `box.home` with a public
   address is allowed). Every address must be public (the list in `dialler.md`, *Limits*), also if only one of several is
   not; else nothing connects, the meeting ends at once and is not retried, and the user of every use (files, code, stream,
   call) is told "this relay address is not allowed". A readable but refused `Relay` never falls back to the default. The words are these; the capital first letter and the place on
   the card are set by `transfer.md` M.6 and `streams-and-calls.md`. The one exception to the public rule is the test
   address of a development build (`dialler.md` step 1); a release build has no such path. Try
   IPv4 addresses before IPv6, 5 s for each, every address in turn; there is no other time limit for a try than the wait of
   the use (5.2 step 5), which also ends a name lookup that hangs. Set TCP keep-alive with an idle time of 60 s; probe
   interval and probe count stay the system's. A name that does not resolve or an address that cannot be reached is a
   failed try (5.2 step 5).

The *Result* column below is what step 1 gives; the address rule of step 2 comes after it (the documentation address of A3
would be refused there).

| ID | `Relay` | Result |
| --- | --- | --- |
| A1 | null, `""`, `relay.example.org`, `relay.example.org:`, `relay.example.org:0`, `relay.example.org:65536`, `:4001`, `relay.example.org:x` | default address |
| A2 | `relay.example.org:4001`, `relay.example.org: +4001 ` | host `relay.example.org`, port 4001 |
| A3 | `[2001:db8::1]:4001`, `2001:db8::1:4001` | host `2001:db8::1`, port 4001 |
| A5 | `relay.example.org:0004001` | host `relay.example.org`, port 4001 |
| A6 | `[1.2.3.4]:4001`, `[relay.example.org]:4001` | the host keeps its brackets, port 4001; it resolves to nothing (a failed try) |
| A4 | `10.0.0.5:4001`, `127.0.0.1:4001` | read as host and port, then refused by step 2: "this relay address is not allowed" |

3. Send, in ASCII, exactly: `please relay ` || the 32-byte meeting token as 64 lower-case hex digits || ` for side ` ||
   the side as 16 lower-case hex digits || one LF (`0A`). No CR. Nothing else is sent before the answer.
4. The **side** is 8 random bytes. Old Holm makes a new side for every connection; new Holm makes one side per meeting and
   keeps it for every try of that meeting (`docs/architecture.md` 8.1 gives the reason). A meeting is one token within one
   wait: a reconnect attempt `n` and a later repeat of a send are new meetings with a new side. The relay only needs the two
   sides of one meeting to differ.

### 5.2 Reading the answer

1. Read single bytes up to the first LF. The bytes before it are the answer, each byte taken as one character. The relay
   says nothing while one side waits, so this read has no time limit of its own; only the wait of the use (step 5) ends it.
2. If the connection closes first, the try failed. If 200 bytes have come without LF, the try failed.
3. The answer `ok` (exactly the two bytes `6F 6B`) means the other side is there: from the next byte on, the
   connection carries the channel of section 7. `ok` does not prove that the other side is still alive (the relay may
   have paired an own lost connection), so each use limits the wait for the first message: `transfer.md` M.7 (10 s for a
   Beam receiver, then a new try within the same wait), `streams-and-calls.md` for streams and calls. A side that has
   already written a frame does not try again with the same secret (7.5).
4. Any other answer, also `ok` with a CR before the LF, means the try failed. The answer is never shown to the user, and new
   Holm never writes it to a log (BEA-024 would allow a cleaned, short form; none is kept); a log line says only that the
   try failed.
5. A failed try is repeated after 3 s with a new connection, until the wait of that use is over (the waits are in the
   chapters: BEA-028, CAL). A try that has not read `ok` and that Holm shuts itself, because the network changed or the
   computer woke (`transfer.md` M.5, `streams-and-calls.md`), is followed by a new one at once, without the 3 s, with the
   same side and within the same wait.

Vector G1 (*computed*): token S2, side `0001020304050607` gives 104 bytes: the 103 ASCII bytes
`please relay a7d6f4f7b951c242f30437ef2801029c824006a3304b14ae0ec9ed7e800fc3e8 for side 0001020304050607` and one
`0A`.

| ID | Answer bytes | Result |
| --- | --- | --- |
| G2 | `6F 6B 0A` | met |
| G3 | `6F 6B 0D 0A` | failed |
| G4 | `69 6D 70 61 74 69 65 6E 74 0A` (`impatient`) | failed |
| G5 | 200 bytes `41` and no LF | failed after the 200th byte |
| G6 | `6F` then the connection closes | failed |
| G7 | `62 61 64 07 C3 A9 21 0A` | failed; nothing of it is shown or logged |
| G8 | 130 bytes `41`, then `0A` | failed; nothing of it is shown or logged |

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
4. Read L bytes. Refuse unless L = 91, the first 27 bytes are the fixed bytes of 6.1 (they name the curve P-256, OID
   `1.2.840.10045.3.1.7`, and an uncompressed point) and X and Y are a point on the curve. No other encoding of a key is
   accepted. The 27 bytes are compared before X and Y go to the library, which checks the point.
5. Z = the 32-byte X coordinate of the shared ECDH point, big-endian.
6. T = SHA-256 of the initiator's 91 bytes || the responder's 91 bytes (the bytes as sent, without length).
7. Channel key = SHA-256 of the 15 ASCII bytes `WinNotch LAN v1` || Z || T.
8. Check code = SHA-256 of T || the 15 ASCII bytes `Holm LAN SAS v1`; take its first 4 bytes as an unsigned big-endian
   number, modulo 1,000,000, written as exactly 6 decimal digits with leading zeros.
9. Start the channel of section 7 with the channel key and the role of section 2. The channel counts as *not
   authenticated*: the user sees the check code (BEA-009).

Every failure ends this connection only. The receiver closes it and shows nothing. At the sender, a refusal at 3 or 4
ends the send with `HM-P01` and no switch to the friend's way; a closed connection, a failed read or write or the end of
the time is a failed connection (BEA-009). If instead the random source fails (step 1) or the library fails on input
that passed steps 3 and 4, this is no failed connection: the action ends with `HM-X00` and no switch to the friend's way
(`crypto.md` W23, W24); a receiver that has shown nothing yet only logs it. A random source that fails for the side of
5.1 step 4 ends the action with `HM-X00` in the same way, with no try made. Times: the sender has 8 s for connecting and steps 1 to 8 together; the
receiver has 20 s, counted from accepting the TCP connection, for steps 1 to 8 and the first frame of the channel together
(BEA-009, CRY-018). How many connections the receiver takes at once is in `formats-transfer`.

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

Refusals (*computed*; .NET's import was checked on 2026-12-27 for keys of the kinds N9 to N13, the bytes written out here
were made on 2026-12-29 and not fed to .NET):

| ID | Received | Result |
| --- | --- | --- |
| N8 | length `00 1F` or `02 01` | refused before reading the key |
| N9 | A's key compressed: `00 3B`, then `3039301306072A8648CE3D020106082A8648CE3D030107032200020217E617F0B6443928278F96999E69A23A4F2C152BDF6D6CDF66E5B80282D4ED` | refused (L is not 91) |
| N10 | `00 5B`, then N1 with its last byte `94` changed to `95` (point not on the curve) | refused |
| N11 | `00 5C`, then N1 and one byte `00` | refused (L is not 91) |
| N12 | a P-384 key: `00 78`, then `3076301006072A8648CE3D020106052B8104002203620004386E767EA5CB716C9CD620FF7342129C892A6FCCEFE612140C80BFF59E943468019DDA16E5079B0C1D9001D23A624B6DD088D0C3826394194787403E8A7D07E5E22F7E9C0B8E80FA1FAFF5D28B4BB597B267F0B87023CA61FC8454BDDEFD2E0E` | refused (L is not 91) |
| N13 | A's key with the curve written out instead of named: `01 4F`, then the 335 bytes below | refused (L is not 91) |
| N14 | `00 5B`, then N1 with its 23rd byte, the last of the curve's OID, changed from `07` to `06` | refused (the 27 fixed bytes differ) |

N13's bytes (made with OpenSSL 3.5.8, `-param_enc explicit`):
`3082014B3082010306072A8648CE3D02013081F7020101302C06072A8648CE3D0101022100FFFFFFFF00000001000000000000000000000000FFFFFFFFFFFFFFFFFFFFFFFF305B0420FFFFFFFF00000001000000000000000000000000FFFFFFFFFFFFFFFFFFFFFFFC04205AC635D8AA3A93E7B3EBBD55769886BC651D06B0CC53B0F63BCE3C3E27D2604B031500C49D360886E704936A6678E1139D26B7819F7E900441046B17D1F2E12C4247F8BCE6E563A440F277037D812DEB33A0F4A13945D898C2964FE342E2FE1A7F9B8EE7EB4A7C0F9E162BCE33576B315ECECBB6406837BF51F5022100FFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551020101034200040217E617F0B6443928278F96999E69A23A4F2C152BDF6D6CDF66E5B80282D4ED194A7DEBCB97712D2DDA3CA85AA8765A56F45FC758599652F2897C65306E5794`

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
2. A send after 2^48 frames have been sent is refused with the error of a closed direction, nothing is written and the
   send direction is closed.
3. Encrypt with the next counter, then write the whole frame. Two sends never interleave: one frame is written
   completely before the next starts.
4. A send has begun once it has taken its counter. If it then fails or is cancelled, even before the first byte is
   written, the send direction is closed for good; a counter is never used twice. A send cancelled before that changes
   nothing.

### 7.3 Reading, in this order

1. A receive after 2^48 frames have been received is refused with the error of a closed direction, before reading, and
   closes both directions.
2. Read 4 bytes: F. If F is below 16 or above 1,048,592 (a negative number counts as below), the channel is broken:
   both directions close. This happens before any memory is reserved for the frame.
3. Read F bytes.
4. Decrypt with the next counter of the receive direction. If the tag does not fit, both directions close. A changed,
   dropped, reordered, repeated or reflected frame always fails here, because its nonce or bytes differ.
5. If the connection ends or the read is cancelled during 2 to 4, the receive direction is closed for good. This also
   covers a length changed on the way that is still in range but larger than what follows.
6. Once a direction is closed, every later send or receive on it fails at once.

"Closing a direction" is a state of the channel only: the channel does not touch the connection under it. After a closed
direction or a cancel, the owner of the connection ends by shutting the TCP socket down in both directions, which also ends
a read or write blocked on another thread (`architecture.md` 4.3). What the owner still does first is its chapter's: on a
cancel it may send a goodbye over a send direction that is still open, and after a failed send it may read what has
already arrived (`transfer.md` C.1 and the table of outgoing transfers, `streams-and-calls.md`).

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

| ID | Sending or counting | Result |
| --- | --- | --- |
| F11 | a message of 1,048,577 bytes, then `hello` as the first real send | the first is refused and writes nothing; the second gives F1 |
| F12 | a test sets the send counter to 2^48 and sends | refused, nothing written, send direction closed |
| F13 | a test sets the receive counter to 2^48 and receives | refused before reading, both directions closed |

### 7.5 One secret and more than one connection

The counters of 7.1 start at 0 on every connection while the key comes from the secret alone, so a second connection with
the same secret uses the same nonces again. Therefore:

1. A side that has written a frame, or started to (7.2 step 4), **never meets again with that secret**. This binds the
   initiator from its first message on, also when the connection closes a moment after `ok` and nothing came back: the try
   is over, and any further send, stream or call uses a new secret (or the next reconnect secret of section 3).
2. A side that has written nothing may meet again within the same wait in these two cases and no other: every failed try
   before `ok` (a try Holm shut itself, 5.2 step 5, is one of them), and the Beam receiver of 5.2 step 3 (`transfer.md` M.7). A stream or call link whose connection ends after
   `ok` does not meet again with the same secret, also if it has written nothing; what follows is the reconnect of
   `streams-and-calls.md` R, with the next reconnect secret, or the end of the stream or call.
3. "A side" here is one running Holm and its own connections. It remembers, in memory only and until it ends, every
   secret with which it has started to write a frame, and makes no meeting with one of them again. This covers a secret
   that comes back from outside, such as a Beam code entered a second time by hand or a note delivered again: the
   operation then ends as one in which nobody came, without a connection to the relay (`transfer.md`). Nothing about used
   secrets is written to disk.

## 8. Things new Holm must not change

1. These six strings, byte for byte: the four labels `WinNotch transfer key v1`, `WinNotch relay token v1`,
   `WinNotch LAN v1` and `Holm LAN SAS v1`, and the two reconnect prefixes `holm-stream-reconnect:` and `holm-call-reconnect:`.
2. The curve P-256 for everything old Holm reads (`docs/architecture.md` 8.6). A second suite between two new Holms is an
   open decision (CRY-040) and is not part of this contract.

## 9. Open points

| Point | Test that settles it |
| --- | --- |
| All vectors are *computed*, none *recorded* from 2.10.1 | CI job *reference data* (`ci.md`) runs 2.10.1's code on the inputs of S, C, G, N and F and compares |
| Which SubjectPublicKeyInfo encodings other than the 91-byte form 2.10.1 accepts (other DER of the same key) | Not found. The same job feeds variants to 2.10.1's import; old Holm never writes them, so new Holm refusing them loses nothing |
| A point that is not on the curve is refused on Windows; on Linux not measured | The same job on Linux with N10 |
| Whether earlier versions than 2.10.0 use the same formats | Read the tags of earlier versions |
