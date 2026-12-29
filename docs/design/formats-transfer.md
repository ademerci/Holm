# Format contract: Beam transfer

This contract lays down the nearby discovery packet, the messages of one Beam transfer (offer, answer, data, end,
confirmation, cancel), how a received file name is made safe, and the waiting list of *Send later* on disk. Text, JSON,
numbers, times and text cleaning follow `formats-basics.md` and are not repeated here. **State: not finished.** Every
vector below is *computed* (by a throwaway Python script written from the text of this contract on 2026-12-27, with test
values only; N16 to N23, R10 to R16, W1 to W10, F22 and T4 by a second such script on 2026-12-29); no vector is
*recorded* from a running 2.10.1. The job that records them is named in section 6.

Other contracts hold the parts around a transfer:

- `formats-channel.md`: the encrypted channel that carries every message of section 4, the nearby key exchange with its
  6-digit check code, the Beam code, and the greeting of the transit relay.
- `formats-notes.md`: the sealed note that tells a friend or an own computer that a transfer waits on the transit relay.
- `formats-files.md`: the data folder, `settings.json` as a whole, and `holm3.json`.
- `formats-identity.md`: the friend key text stored in the waiting list.

Words: *old Holm* is 2.10.1 and every earlier version still running; *new Holm* is the Rust version. *Unit* is one
UTF-16 code unit (`formats-basics.md` section 2). Where this file counts units or bytes and a feature chapter says
"characters", this file holds (`formats-basics.md` 7.1). *Sender* is the Holm that offers files, *receiver* the one that is asked.

## 1. Who reads and writes it

| Part | Written by | Read by | Where |
| --- | --- | --- | --- |
| Discovery packet (section 2) | every Holm with Beam on, old and new | every Holm with Beam on | UDP port 47811, IPv4 broadcast and unicast, in the local network |
| Transfer messages (section 4) | sender and receiver, old and new | the other side | one encrypted channel per transfer: direct TCP in the LAN, or through the transit relay for friends, own computers and codes |
| Safe file name (section 3) | the receiver, from the offered name | the receiver's file system | Downloads |
| Waiting list (section 5) | old and new Holm | old and new Holm | member `SendQueue` of `settings.json`, folder `Later` in the data folder |

The same transfer messages run on every path (LAN, friend, own computer, code). Only the way the two Holms meet differs.

## 2. Nearby discovery

### 2.1 Sockets

| Item | Value |
| --- | --- |
| UDP port | 47811, bound on all IPv4 addresses (`0.0.0.0:47811`) with `SO_REUSEADDR` set (on Linux `SO_REUSEPORT` too, section 6) and broadcast allowed. Sent packets leave from this port |
| TCP port | any free port, listening on all IPv4 addresses; announced in the packet (`Port`). Backlog 4 |
| Address family | IPv4 only |

If port 47811 cannot be bound or the TCP listener cannot be opened, nearby is off (nothing is announced); the rest of Beam
works (BEA-001).
A receive or accept that fails later (Windows reports a UDP receive error after an unreachable unicast) turns nothing off:
the call is made again after 100 ms.

### 2.2 Packet layout

One UDP datagram holds one JSON object, written with the **default encoder**, null written, C# names, members in this
order, compact (`formats-basics.md` section 3.1):

| Member | JSON type | Value written by new Holm | Read rule |
| --- | --- | --- | --- |
| `App` | text | literal `WinNotch` (the app's former name; every version uses it) | must equal `WinNotch` exactly, else ignored |
| `V` | whole number (`int`) | `1` | must be `1`, else ignored |
| `T` | text | `query`, `hello` or `bye` | see 2.4 |
| `Id` | text, GUID | the random id of this run of nearby, lower-case hex in 8-4-4-4-12 form with hyphens (36 characters). New for every start of nearby | must be a GUID in that hyphen form (hex in either case), else the packet is not JSON-readable and is ignored; equal to the reader's own id: ignored |
| `Name` | text | the profile name as one clean line (`formats-basics.md` 7.3 steps 1 and 2), then cut before the first grapheme cluster that would take it past 40 units (no second trim after this cut); with no profile name, or if nothing is left, the literal `Holm`. Never the account or login name | cleaned as in 2.4 |
| `Port` | whole number (`int`) | the TCP port of 2.1 | 1 to 65535 for `query` and `hello`; not checked for `bye` |

The packet carries nothing secret, and nothing in it is verified.

### 2.3 Writing

- **When:** `query` at start, again 900 ms later, then every 30 s counted from that second one; also at once when the
  computer's IP addresses change, and at every opening of the share view (these extra ones do not restart the 30 s; the
  once-a-minute limit of FRD-013 is for friends, not for this packet). `hello` only as the answer to a `query` (2.4 step 9). `bye` once when nearby stops, to the same targets as a `query`, with the real `Port`.
  When the `Name` as 2.2 writes it changes (not when only the stored profile text does): `bye` with the old `Id`, then a
  new `Id`, and the schedule begins again as at start (`query`, 900 ms, every 30 s). The sockets and the TCP port may stay
  (BEA-008: old Holm does not redraw a known entry whose name changed).
- **To where:** `255.255.255.255:47811`, and the directed broadcast address (address OR NOT mask) of every IPv4 address
  of every network adapter that is up, is not a loopback, is not a virtual adapter and has a mask that is not all zero;
  each address once. *Virtual*: the adapter's name, a blank and its description, ignoring case, contain one of `hyper-v`,
  `vethernet`, `virtualbox`, `vmware`, `wsl`, `docker`, `vpn`, `tap-windows`, `wintun`, `wireguard`, `tailscale`,
  `zerotier`, `bluetooth`, `loopback`, `npcap`. The list of adapters comes from the backend that `crates.md` names for
  `holm-net`. The adapter list is kept until the addresses change. A `hello` goes by unicast to the address and
  port the `query` came from.
- A send that fails on one target is skipped; the others are still sent.

### 2.4 Reading

In this order; any failed step ignores the packet without an answer. *Address*, here and in 2.6, is the IP address alone,
never with the port:

1. The datagram is at most 2048 bytes (longer: ignored before parsing).
2. It parses as one JSON object by `formats-basics.md` section 5 (strict reader, case-sensitive names, last duplicate
   wins, unknown members ignored, at most 64 levels of nesting). Bytes that are not valid UTF-8 are read by
   `formats-basics.md` 2.2 from the bytes: in a text that is read the datagram is ignored; in an unknown member or its
   name they do not matter.
   A member of another JSON type than the table of 2.2 names (`"Name":5`), or a `V` or `Port` that is not a whole number
   in `int` range: ignored.
   Missing `V` or `Port` is 0, a missing text is null, a missing `Id` is the all-zero GUID (not refused by itself).
   `null` for `V`, `Port` or `Id`: ignored. `null` for a text is null: `App` then fails step 3, `Name` becomes `Holm`,
   `T` counts as unknown. `null` as the whole datagram: ignored.
3. `App` is `WinNotch`, `V` is 1, and `Id` is not the reader's own id.
4. The source port is above 0 and the source address is local: loopback, `10.0.0.0/8`, `172.16.0.0/12`,
   `192.168.0.0/16`, `169.254.0.0/16` or `100.64.0.0/10` (an IPv4-mapped IPv6 address is first turned into IPv4).
5. Entries whose last packet is 3 minutes old or older are dropped. Such an entry is also never shown or counted, and
   new Holm drops it each time its 30 s `query` is due, so it leaves the list on a quiet network too.
6. `T` is `bye`: the entry with this `Id` is removed, but only if it was made from the same source address. Done.
7. `Port` is 1 to 65535.
8. An entry with this `Id` that is younger than 3 minutes and came from another address is never replaced: ignored.
   Name: unsafe characters removed (`formats-basics.md` 7.2, line breaks not kept, joiner allowed), white space trimmed at
   both ends, then cut to its first 40 **units** (new Holm cuts one unit earlier when the 40th unit would split a
   surrogate pair); empty gives `Holm`. A **new** `Id` first removes every other entry with the same cleaned name and the
   same address (a restarted Holm), then is refused if 2 younger entries from this address exist or 64 entries are kept.
   The entry is stored with the name, address, `Port` and the time; for a known `Id` all four are replaced.
9. `T` is `query`: answer with a `hello` when fewer than 10 answers went out in the current window and none went to
   this address in the last 2 s. A new window starts with the first `query` that arrives 1 s or more after the current
   window started. A `query` that gets no answer counts for neither limit. Any other `T` (`hello` or unknown) is stored
   without an answer.

### 2.5 Vectors (*computed*)

| ID | Datagram | Result |
| --- | --- | --- |
| N1 | `{"App":"WinNotch","V":1,"T":"query","Id":"6f9619ff-8b86-d011-b42d-00c04fc964ff","Name":"Zo\u00EB","Port":50123}` (111 bytes) | written by new Holm with the name `Zoë`; read: entry `Zoë` at the source address, port 50123, `hello` sent back |
| N2 | N1 with `"T":"hello"` | entry kept, no answer |
| N3 | N1 with `"T":"bye","Port":0` from the same address | entry removed |
| N4 | N1 with `"V":2` | ignored |
| N5 | N1 with `"App":"Holm"` | ignored |
| N6 | N1 with `"Port":0` or `"Port":65536` | ignored |
| N7 | N1 with `"Id":"6f9619ff8b86d011b42d00c04fc964ff"` (no hyphens) | ignored (not readable) |
| N8 | N1 padded to 2049 bytes with an unknown member | ignored |
| N9 | N1 from `8.8.8.8` | ignored, no answer |
| N10 | N1 with `"Name":"\u202EHi\u0007 "` | entry named `Hi` |
| N11 | N1 with `"Name":""` | entry named `Holm` |
| N12 | N1, then 10 s later N1 from another local address | second one ignored; the entry keeps the first address |
| N13 | 11 `query` datagrams from 11 local addresses, each with its own `Id` and name, within 1 s; then the first address again 1.5 s after its answer | 10 `hello`; none for the 11th; none for the repeat |
| N14 | 3 `query` datagrams with 3 different `Id` and names from one address | 2 entries; the third is refused and gets no `hello` |
| N15 | N1 with `"Id":null` | ignored |
| N16 | 64 entries (2 from each of 32 local addresses, all names different), then a new `Id` from a 33rd address | refused, no `hello` |
| N17 | N1 with `"V":null` | ignored |
| N18 | N1 with the byte `FF` inside the text of `Name` | ignored |
| N19 | the datagram `null`; the datagram `not json` | ignored |
| N20 | N1, then N3 from another local address | the entry stays |
| N21 | N1 with `"T":null` | entry kept, no answer |
| N22 | N1 from a local address with source port 0 | ignored |
| N23 | N1 with `"Name":5` | ignored (not readable) |

### 2.6 Incoming TCP connections

The receiver closes a new connection at once, without a word, when its source address is not local (2.4 step 4), when the
address had a transfer declined in the last 60 s, when 4 connections are already in key exchange or waiting for their
Offer, or when 1 connection from the same address already is (4 from loopback). Once a valid Offer has arrived (4.4) the
connection leaves that count. If another **incoming** nearby transfer is already asking or receiving, it is closed without
an Answer; if the receiver is busy with anything else (also a send of its own) or cannot ask, it answers no (`02 00`, BEA-009, BEA-011); while two
such automatic noes are already running (`transfer.md` A.1) it closes without an Answer instead. A transfer declined by the person or by
the 60 s limit (not one that failed) starts the 60 s for its address.

Refused connections (*computed*), all closed without a byte sent: from `8.8.8.8`; 30 s after the person declined an offer
from that address; a fifth while 4 from 4 addresses are still in key exchange; a second from one address while its first
has sent no Offer.

## 3. Safe file names

Every offered name is turned into a safe name before it is shown or used (BEA-010, BEA-014). The rule runs *per unit* on
the UTF-16 units of the name, on both systems, the same way. The question shows its result (for a text, that of 3.2); the
saved name starts from it and can differ by 3.3.

### 3.1 The safe name

1. A null name is the empty text. Every `\` becomes `/`; only what follows the last `/` is kept.
2. Each unit, left to right, into a new text; the first line below that fits decides (so a tab or a line feed, being a
   control, becomes `_`, not a blank):
   - a high surrogate followed by a low surrogate: the pair stays, except that an invisible format character (U+110BD,
     U+110CD, U+13430..U+1343F, U+1BCA0..U+1BCA3, U+1D173..U+1D17A, U+E0000..U+E007F) becomes one `_`. Variation
     selectors (FE00..FE0F, U+E0100..U+E01EF) stay: they are part of emoji and of written characters;
   - a lone surrogate, a control (00-1F, 7F-9F), a unit that `formats-basics.md` 7.2 rules 3 to 6 name (**200D
     included**; that list is the whole set, no Unicode library is asked), or one of `" < > | : * ? \ /`: becomes `_`;
   - white space (`char::is_whitespace`, `formats-basics.md` 7.3): a run becomes one blank `20`;
   - anything else stays.
3. **Normalize:** trim white space at both ends, then remove `.` and blanks at the end. Empty, or only dots: the name is
   `file`. A leading `.`: remove all leading dots, trim white space; empty gives `file`, else put `_` in front.
   Then the part before the first `.`, with blanks and dots removed at its end, is compared with
   `CON PRN AUX NUL CONIN$ CONOUT$ COM0`..`COM9` `LPT0`..`LPT9` and `COM` or `LPT` followed by `¹`, `²` or `³` (U+00B9,
   U+00B2, U+00B3), ignoring ASCII case (U+0131 also counts as `I`); if it matches, put `_` in front.
4. **Length:** more than 150 units: the extension is the text from the last `.` to the end (empty if there is no `.` or
   the `.` is the last unit); an extension longer than 20 units, its dot counted, counts as empty. Keep the first 150 minus its length units,
   add the extension, normalize again (step 3). Still more than 150 units: cut once more the same way (the extension taken
   again from the normalized name, the 20-unit rule again) without normalizing.
   New Holm cuts one unit earlier wherever a cut would split a surrogate pair.

### 3.2 A beamed text

When the offer is a text (section 4.3), the one file's safe name is replaced by the safe name of stem + `.txt`. The stem
is the safe name up to its last `.`, or all of it. The one exception: an offered name with no usable name, that is one for
which step 3 of 3.1, the first time it runs, gave `file` because nothing was left (null, empty, only blanks and dots), has
the stem `Beamed text` (the same English words in every language). A name that is itself `file` keeps the stem `file`.

### 3.3 Free name in the target folder

The safe name is used if no file, folder or link of that name exists (*link*, here and in sections 4 and 5, is as
`formats-files.md` section 3 defines it: on Windows any reparse point). Else `stem (1)ext`, `stem (2)ext` and so on to
10000 (the extension is the text from the last `.` to the end, with its dot, empty if there is no `.` or the `.` is the
last unit; unlike 3.1 step 4 there is no 20-unit rule; the stem is the rest), then up to 64 tries of `stem (h)ext` with
`h` 8 random lower-case hex digits. A link always counts as taken. No free name: the transfer fails. Two files of one batch
with the same safe name get different names this way, because the first already has its name when the second is given
one.

**Linux only:** every name tried here, the plain safe name too, is at most 255 bytes of UTF-8. An extension (with its dot)
of more than 100 bytes counts as part of the stem. The stem is cut at a code point boundary until stem, ` (n)` if any, and
extension fit; then `.` and blanks at the end of the whole name are removed.

### 3.4 Vectors (*computed*)

| ID | Offered name | Safe name |
| --- | --- | --- |
| F1 | `CON.txt` | `_CON.txt` |
| F2 | `con.tar.gz` | `_con.tar.gz` |
| F3 | `COM1 .txt` | `_COM1 .txt` |
| F4 | `NUL` | `_NUL` |
| F5 | `.bashrc` | `_bashrc` |
| F6 | `  .hidden . ` | `_hidden` |
| F7 | `...`, empty, null | `file` |
| F8 | `x:y?.txt` | `x_y_.txt` |
| F9 | `a` 0A `b.txt` | `a_b.txt` |
| F10 | `tab` 09 `here` | `tab_here` |
| F11 | `invoice.pdf` + 80 blanks + `.exe` | `invoice.pdf .exe` |
| F12 | `..\..\Windows\evil.exe` | `evil.exe` |
| F13 | `holiday` 202E `gpj.exe` | `holiday_gpj.exe` |
| F14 | `a` A0 3000 `b.txt` | `a b.txt` |
| F15 | `x` E0041 `y.txt` | `x_y.txt` |
| F16 | 1F600 `.png` | 1F600 `.png` (6 units) |
| F17 | 200 × `a` + `.pdf` | 146 × `a` + `.pdf` |
| F18 | 200 × `a` + `.` + 21 × `b` | 150 × `a` |
| F19 | `report.` | `report` |
| F20 | `a` 1D173 `b.txt` | `a_b.txt` |
| F21 | `a` E0100 `.txt` | unchanged |
| L1 | Linux: 150 × 4E2D | saved as 85 × 4E2D (255 bytes) |
| L2 | Linux: 146 × 4E2D + `.pdf` | saved as 83 × 4E2D + `.pdf` (253 bytes) |
| L3 | Linux: L2 again, the first still there | 82 × 4E2D + ` (1).pdf` (254 bytes) |
| T1 | text offer `run.exe` | `run.txt` |
| T2 | text offer `notes` | `notes.txt` |
| T3 | text offer `.txt` or `....txt` | `_txt.txt` |
| T4 | text offer with `Name` null, empty or `...` | `Beamed text.txt` |
| F22 | `COM¹.txt` | `_COM¹.txt` |
| U1 | `a.txt` with `a.txt` present | `a (1).txt` |
| U2 | `file` with `file` and `file (1)` present | `file (2)` |

## 4. The Beam conversation

### 4.1 Messages

Every message is one message of the encrypted channel (`formats-channel.md`); its plaintext is at most 1,048,576 bytes.
The first byte is the kind:

| Kind | Name | Length | Body | Sent by |
| --- | --- | --- | --- | --- |
| `01` | Offer | 2 or more | the offer JSON, UTF-8 (4.3) | sender, first message of the transfer |
| `02` | Answer | exactly 2 | one byte: `01` yes, `00` no | receiver |
| `03` | Data | 2 to 65,537 (read: 2 or more) | 1 to 65,536 bytes of file content; a reader accepts longer bodies up to the channel limit | sender, after a yes |
| `04` | Done | exactly 1 | none | sender, after the last data |
| `05` | Received | exactly 1 | none | receiver, after Done |
| `06` | Cancelled | exactly 1 | none | sender, any time before Received |

### 4.2 Order

1. The channel is up. **The sender speaks first and at once:** Offer. The receiver sends nothing before its Answer.
2. Receiver: Answer. A no ends the transfer.
3. After a yes: the files in the order of the offer, each as Data messages whose bodies add up to exactly the offered
   size (a file of size 0 has no Data). No marker between files.
4. Sender: Done. Receiver: Received. The side that sent the last message (Received, a no, or Cancelled) closes the
   connection at once; the other side reads what has arrived before it treats a closed connection as an error.
5. Cancelled may replace any message of the sender from step 2 on. After its yes the receiver cancels by closing the
   connection; there is no message for that. Before its yes, a receiver that stops (the person cancels, Beam off, the
   program ends) sends `02 00` at once if the channel is up, also when the Offer has not arrived yet, and closes. A no that
   is decided while the connection goes on (busy, *Decline*, the 60 s) goes out after the Offer has been read. A sender
   that cancels before its Offer is out closes the connection without a message, never with a `06`: a receiver refuses any
   first message but an Offer (R9).

### 4.3 The offer

JSON, **default encoder**, compact, members in this order (only if that form is longer than 1,048,575 bytes, the same
object with every character from U+0080 up written as its UTF-8 bytes and everything below still as the default encoder
writes it; any strict JSON reader reads both; longer than 1,048,575 bytes in both forms: not sent); `Text` is left out when it is not `true` (the only member left
out when null):

| Member | JSON type | Written by new Holm | Read rule |
| --- | --- | --- | --- |
| `Sender` | text | the profile name, cleaned and cut as the packet's `Name` (2.2) but to 64 units, or `Holm` with no profile name. Never the account name | null allowed. Shown only for LAN and code transfers: unsafe characters removed (7.2, joiner allowed), trimmed, cut to 64 units (as in 2.4 step 8); empty gives `Someone`. A friend or own computer is shown under the name known here |
| `Files` | list of objects | 1 to 1000 entries | see 4.4 |
| `Files[].Name` | text | the file's own name (last part of its path), not cleaned; what is not Unicode in it (a Linux name that is not UTF-8, a lone surrogate on Windows) is written as U+FFFD (how many: `formats-basics.md` section 2), and the file is still read by its real path. A packed folder: the ZIP's file name as `transfer.md` P.3 makes it (`<folder>.zip` in the usual case; on Linux within 255 bytes, cut as in 3.3); a text: `beam-` + 11 random characters of `a-z0-5` + `.txt` | null allowed; made safe by section 3 |
| `Files[].Size` | whole number (`long`) | the file's length when the offer is made | 0 to 107,374,182,400 |
| `Text` | `true` | only when the one file is a beamed text of at most 1,048,576 bytes | `true` makes the offer a text only if there is exactly 1 file of at most 1,048,576 bytes; else the offer is ordinary files |

Limits on writing: 1 to 1000 files, total at most 107,374,182,400 bytes (100 GiB), the whole Offer message (kind byte
included) at most 1,048,576 bytes. A send that breaks one is refused before any connection is made.

### 4.4 Reading the Offer

The receiver waits 10 s for the first message after the channel is up (nearby, in place of the 10 s: key exchange and
Offer together within 20 s of the connection). Checks in this order; any failure closes the connection **without an Answer** and asks nobody:

1. The message is at least 2 bytes and starts with `01`.
2. The rest parses as one JSON object by `formats-basics.md` section 5 (at most 64 levels; a whole number given as
   `1.0`, `1e2` or `"1"`, a `Text` that is not `true`, `false` or null, a `Name` or `Sender` that is not a text or null,
   a `Size` that is `null` or no number, a `Files` that is neither a list nor null, an entry that is neither an object
   nor null: refused). Bytes that are not valid UTF-8 follow the network-body rule of `formats-basics.md` section 2: refused in
   a text or member name that is read, ignored in a skipped member or in its name.
3. `Files` is not null and has 1 to 1000 entries.
4. No entry is null; no `Size` is below 0 (a missing `Size` is 0).
5. Adding the sizes in order, no size and no running total exceeds 107,374,182,400.

Unknown members are ignored at every level. Exactly 1000 files and exactly 100 GiB are allowed.

### 4.5 Reading the rest

- **Receiver, while the person decides** (at most 60 s, then no): one read stays open. A Cancelled ends the question as
  "Sender cancelled"; any other message (also a `06` longer than 1 byte) is an error; a closed connection ends the
  question.
- **Receiver, before a yes goes out** (not for a text that is kept in memory and goes to the clipboard, `transfer.md`
  R.5): free space on the drive of the target folder must be more than the total plus
  52,428,800 bytes (50 MiB), and the folder must not be a link (3.3) and must be writable. Otherwise the Answer is no.
  Space that cannot be read counts as enough.
- **Receiver, after a yes:** each next message up to `04` must arrive completely within 30 s, the first counted from the
  moment the yes is written. Cancelled: "Sender cancelled", nothing
  of the batch stays. A message shorter than 2 bytes or not starting with `03` where data is due, or data beyond the
  file's offered size: error, nothing of the batch stays. A `04` or `06` that is not exactly 1 byte is such a wrong
  message. After the last file the next message must be exactly `04`. A helper file (its name: `transfer.md` R.6) is
  created only when the file's first byte is due (a file of size 0: when its turn in offer order comes); after Done each
  gets a free name (3.3), then Received is sent. A Cancelled that arrives after Done counts only if it has been read
  when Received is about to be written; it then ends the transfer as "Sender cancelled". The receiver does not wait for
  one, and a connection that only closes after Done does not fail the batch. On Windows each file gets the mark `:Zone.Identifier` with the text `[ZoneTransfer]` CR LF `ZoneId=3` CR LF;
  if the mark cannot be written (a drive without it), the file is kept and the transfer goes on.
- **Sender:** the Answer must be exactly 2 bytes starting with `02`, else error. Second byte `01` is yes, any other value is
  no. After Done the sender waits for Received without a time limit; it must be exactly `05`, else error.
  Nothing is due from the receiver between its yes and Done: a message that arrives there is an error, at the latest when
  it is read in place of Received.
- **Sender, writing data:** exactly the offered bytes of each file, from its start; bytes the file gained since are left
  out; a file that ends early fails the transfer: the sender closes the connection without a `06` or any other message.
  Never 30 s or more between two messages after the yes.

### 4.6 Vectors (*computed*)

| ID | Message (hex, or `01` + JSON) | Meaning |
| --- | --- | --- |
| M1 | `01` + `{"Sender":"Lena","Files":[{"Name":"a.txt","Size":5},{"Name":"b c.pdf","Size":0}]}` (1 + 81 bytes; starts `01 7B 22 53 65 6E 64 65 72`) | offer of two files, 5 bytes in all |
| M2 | `01` + `{"Sender":"Lena","Files":[{"Name":"beam-k3j2x0a1b2c.txt","Size":11}],"Text":true}` | text offer |
| M3 | `02 01` / `02 00` | yes / no |
| M4 | `03 68 65 6C 6C 6F` | data `hello`, all of `a.txt` in M1 |
| M5 | `04`, then `05` | done, received |
| M6 | `06` | sender cancelled |

Full transfer of M1: `01…` → `02 01` → `03 68 65 6C 6C 6F` → `04` → `05` (no data for `b c.pdf`, which is created empty).

Refused offers (connection closed, no Answer):

| ID | Offer body after `01` |
| --- | --- |
| R1 | `{"Sender":"x","Files":[]}` |
| R2 | 1001 entries `{"Name":"a","Size":0}` |
| R3 | `{"Files":[{"Name":"a","Size":-1}]}` |
| R4 | `{"Files":[{"Name":"a","Size":107374182400},{"Name":"b","Size":1}]}` |
| R5 | `{"Files":[{"Name":"a","Size":1.0}]}` |
| R6 | `{"Files":[null]}` |
| R7 | `{"files":[{"Name":"a","Size":1}]}` (lower-case name, so `Files` is missing) |
| R8 | `{"Files":[{"Name":"a","Size":1}],"Text":1}` |
| R9 | the message `01` alone; any first message starting with `02` to `06` |
| R10 | `{"Files":[{"Name":"X","Size":1}]}` with the byte `FF` in place of `X` |
| R11 | `{"Files":[{"Name":"a","Size":1}],"X":` + 64 × `[` + 64 × `]` + `}` (depth 65) |
| R12 | 1000 entries `{"Name":"a","Size":107374183}` (each small, the running total passes 100 GiB) |
| R13 | `{}`; `{"Files":null}` |
| R14 | `{"Sender":5,"Files":[{"Name":"a","Size":1}]}` |
| R15 | `{"Files":[{"Name":"a","Size":null}]}` |
| R16 | `{"Files":{}}` |

Accepted edge cases: `{"Files":[{"Name":"a","Size":107374182400}]}` (exactly 100 GiB); 1000 files; an offer with an
unknown member `"X":[1]`; `Sender` missing (shown as `Someone`); M2 with `Size` 1,048,577 (saved as an ordinary file under
its own safe name); R10's bad byte inside the value of an unknown member instead.

Refused after a yes (nothing of the batch stays): data `03 61 62 63 64 65 66` for a file offered with 5 bytes; the
message `03` alone; `05` where data is due; `04 00` for `04`; no message for 30 s.

Refused by the sender (*computed*): as Answer `02`, `02 01 00` or `05` (error; `02 02` is a plain no); in place of
Received `05 00` or `02 01`.

## 5. The waiting list on disk

### 5.1 Layout

`settings.json` (`formats-files.md`, default encoder, null written) holds the member `SendQueue`: a list, in the order the
sends were queued, of objects with these members in this order:

| Member | JSON type | Value | Default when missing |
| --- | --- | --- | --- |
| `Id` | text | a new GUID as 32 lower-case hex digits without hyphens | a new random id |
| `FriendKey` | text | the friend's key text (`formats-identity.md`); the default encoder writes `+` as `\u002B` | empty |
| `FriendName` | text | the friend's name when queued, for the rows and cards | empty |
| `Paths` | list of texts | absolute paths of the files to send, in sending order | empty list |
| `Text` | boolean | `true` for a waiting text | `false` |
| `QueuedUtc` | text, UTC time | when it was queued (written and read by `formats-basics.md` section 4; written ending in `Z`) | 0001-01-01 (counts as older than 7 days) |
| `AskedUtc` | text, UTC time, or null | last time the friend was asked whether their Holm is there; set to the queue time on queueing | null |
| `NotedUtc` | text, UTC time, or null | last time the "something waits" note was left | null |

`null` is read as `formats-files.md` 5.9 and `storage.md` S3 step 6 say: for `Paths` it is an empty list (the entry stays, and is removed when due
because no file exists); for a text member it counts as missing (a `null` `Id` gets a new one); for `Text` or `QueuedUtc`,
and for a time text that section 4 of `formats-basics.md` refuses, it is a wrong type and `storage.md` decides.

A ping or a note goes to a friend, not to one entry. When one goes, new Holm sets `AskedUtc` (ping) or `NotedUtc` (note)
in **every** entry of that friend, and takes the latest value among them as the last time. When a note or ping is due is
`transfer.md` L.3.

`SendQueue` is not part of the account (BEA-019, SET-018).

### 5.2 Files Holm made

A packed folder or a beamed text is moved, when queued, into `<data folder>/Later/<Id>/` under its own file name, and the
path there is stored. *Moved*: renamed; where that is not possible (another file system, the usual case on Linux), copied
into a new private file and the source deleted. All such files are in place before the entry is saved; a copy that fails
is deleted and the send is not kept (`transfer.md` L.2), and what a crash leaves has no entry and goes at the next start
(below). Files the user picked stay where they are and are stored by their own path. A send with a path that is not Unicode (4.3) cannot be written here: it is
not kept, as after a failed move. Both folders are private to the user. An `Id` that is not exactly 32 hex digits never names a folder to create, move into or delete;
one that is names the folder as stored.
At start, after the settings loaded, a folder under `Later` is deleted only if its name is exactly 32 hex digits and no
entry has that `Id` (compared ignoring case). Every other folder stays (BEA-031). A link is neither followed nor deleted.
Old Holm uses the same folders, so new Holm keeps exactly this layout.

### 5.3 Writing and reading

- New Holm writes the list as above and rewrites `settings.json` after each change (queued, asked, noted, removed). An
  `Id` given to an entry on reading (missing or `null`, 5.1) is such a change: it is saved at once, so that the mark below
  still finds the entry after a restart.
- A send whose friend is no longer a friend, or whose `QueuedUtc` is 7 days old, is removed. A send none of whose paths
  exists any more is removed when it is due.
- **"Declined" is not stored here.** Old Holm reads every entry as waiting; the mark that a friend said no to an entry
  (BEA-019) is kept in `holm3.json` by `Id` (file named in `formats-files.md` 10.7, content laid down in `storage.md`), so an old Holm started on the same data treats
  it as waiting and offers it again; a no there deletes it, as old Holm does with every no. For an entry whose `Id` is
  not 32 hex digits the mark is kept in memory only, so that entry is offered again after a restart.

### 5.4 Vector (*computed*)

One entry as written (`FriendKey` is a test value, not a real key):

```
{"Id":"0f8fad5bd9cb469fa16570867728950e","FriendKey":"QUJD\u002B/w==","FriendName":"Lena","Paths":["C:\\Users\\test\\Desktop\\a.pdf","C:\\Users\\test\\AppData\\Roaming\\Holm\\Later\\0f8fad5bd9cb469fa16570867728950e\\Trip.zip"],"Text":false,"QueuedUtc":"2026-12-27T08:05:03.1234567Z","AskedUtc":"2026-12-27T08:05:03.1234567Z","NotedUtc":null}
```

Refused as a folder name: an entry with `"Id":"../x"` or `"Id":"0F8FAD5B-D9CB-469F-A165-70867728950E"` keeps its entry
but nothing under `Later` is created, moved or deleted for it.

Reading (the object stands in `SendQueue`; *damaged* = `settings.json` fails to load, `storage.md` S3 step 6):

| ID | Item | Read as |
| --- | --- | --- |
| W1 | `{}` | entry with a new `Id`, empty texts and list, `Text` false, `QueuedUtc` 0001-01-01 (removed as too old) |
| W2 | `{"Id":null,"FriendName":null}` | a new `Id`; `FriendName` empty |
| W3 | `{"Paths":null}`; `{"Paths":[null]}` | empty list |
| W4 | `null` as the item | left out |
| W5 | `{"Text":null}` | damaged |
| W6 | `{"QueuedUtc":null}` | damaged |
| W7 | `{"QueuedUtc":"yesterday"}` | damaged |
| W8 | `{"Paths":"a"}` | damaged |
| W9 | `{"Paths":[1]}` | damaged |
| W10 | `{"AskedUtc":null,"NotedUtc":null}` | never asked, never noted |

## 6. Open points

| Point | Test that settles it |
| --- | --- |
| All vectors are *computed*, none *recorded* | CI job *reference data*: 2.10.1 sends N1 and M1, parses N2-N23 and R1-R16, reads W1-W10, and makes the safe names of F1-F22, T1-T4, U1-U2 on Windows and Linux; compare with this file. Expected differences: F20 (new Holm replaces more), F22 (new Holm only reserves the superscript forms), T4 (2.10.1 saves `file.txt`), L1-L3 (new Holm only) |
| 2.10.1 takes category Cf from its runtime; new Holm carries the list of `formats-basics.md` 7.2 | The same job runs every BMP code point through the safe name and compares |
| Reserved names: whether 2.10.1's comparison matches U+0131 is not measured. New Holm matches it, so it is never less strict | Same job: `CONıN$` and `cOn` |
| A cut at 40, 64 or 150 units that would split a surrogate pair: new Holm cuts earlier, because its text cannot hold a lone half | Same job with an emoji at unit 40, 64 and 150 records what 2.10.1 does |
| Only the hyphen form of `Id` is read (documented behaviour of the .NET JSON reader, not yet recorded) | Same job feeds the forms `N`, `B`, `P` and upper case |
| Linux: that 2.10.1's address reuse sets `SO_REUSEPORT` is read from the runtime's behaviour, not measured | A Linux CI step: 2.10.1 and new Holm both bind 47811, in both start orders |
| The `holm3.json` member for declined entries | Fixed in `storage.md` (`formats-files.md` 10.7 names the file only) |
