# Format contract: Beam transfer

This contract lays down the nearby discovery packet, the messages of one Beam transfer (offer, answer, data, end,
confirmation, cancel), how a received file name is made safe, and the waiting list of *Send later* on disk. Text, JSON,
numbers, times and text cleaning follow `formats-basics.md` and are not repeated here. **State: not finished.** Every
vector below is *computed* (by a throwaway Python script written from the text of this contract on 2026-12-27, with test
values only); no vector is *recorded* from a running 2.10.1. The job that records them is named in section 6.

Other contracts hold the parts around a transfer:

- `formats-channel.md`: the encrypted channel that carries every message of section 4, the nearby key exchange with its
  6-digit check code, the Beam code, and the greeting of the transit relay.
- `formats-notes.md`: the sealed note that tells a friend or an own computer that a transfer waits on the transit relay.
- `formats-files.md`: the data folder, `settings.json` as a whole, and `holm3.json`.
- `formats-identity.md`: the friend key text stored in the waiting list.

Words: *old Holm* is 2.10.1 and every earlier version still running; *new Holm* is the Rust version. *Unit* is one
UTF-16 code unit (`formats-basics.md` section 2). *Sender* is the Holm that offers files, *receiver* the one that is asked.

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
| UDP port | 47811, bound on all IPv4 addresses (`0.0.0.0:47811`) with address reuse on and broadcast allowed. Sent packets leave from this port |
| TCP port | any free port, listening on all IPv4 addresses; announced in the packet (`Port`). Backlog 4 |
| Address family | IPv4 only |

If port 47811 cannot be bound, nearby is off; the rest of Beam works (BEA-001).

### 2.2 Packet layout

One UDP datagram holds one JSON object, written with the **default encoder**, null written, C# names, members in this
order, compact (`formats-basics.md` section 3.1):

| Member | JSON type | Value written by new Holm | Read rule |
| --- | --- | --- | --- |
| `App` | text | literal `WinNotch` (the app's former name; every version uses it) | must equal `WinNotch` exactly, else ignored |
| `V` | whole number (`int`) | `1` | must be `1`, else ignored |
| `T` | text | `query`, `hello` or `bye` | see 2.4 |
| `Id` | text, GUID | the random id of this run of nearby, lower-case hex in 8-4-4-4-12 form with hyphens (36 characters). New for every start of nearby | must be a GUID in that hyphen form (hex in either case), else the packet is not JSON-readable and is ignored; equal to the reader's own id: ignored |
| `Name` | text | the profile name as one clean line (`formats-basics.md` 7.3) of at most 40 characters (the profile name limit); with no profile name the literal `Holm`. Never the account or login name | cleaned as in 2.4 |
| `Port` | whole number (`int`) | the TCP port of 2.1 | 1 to 65535 for `query` and `hello`; not checked for `bye` |

The packet carries nothing secret, and nothing in it is verified.

### 2.3 Writing

- **When:** `query` at start, again 900 ms later, then every 30 s, at once when the computer's IP addresses change, and
  when the share view opens. `hello` only as the answer to a `query` (2.4 step 9). `bye` once when nearby stops.
  A changed profile name: `bye`, then nearby starts again with a new `Id` and sends `query` (BEA-008: old Holm does not
  redraw a known entry whose name changed).
- **To where:** `255.255.255.255:47811`, and the directed broadcast address (address OR NOT mask) of every IPv4 address
  of every network adapter that is up, is not a loopback, is not a virtual adapter and has a mask that is not all zero;
  each address once. The adapter list is kept until the addresses change. A `hello` goes by unicast to the address and
  port the `query` came from.
- A send that fails on one target is skipped; the others are still sent.

### 2.4 Reading

In this order; any failed step ignores the packet without an answer:

1. The datagram is at most 2048 bytes (longer: ignored before parsing).
2. It parses as one JSON object by `formats-basics.md` section 5 (strict reader, case-sensitive names, last duplicate
   wins, unknown members ignored). Missing `V` or `Port` is 0, a missing text is null, a missing `Id` is the all-zero GUID.
   `null` as the whole datagram: ignored.
3. `App` is `WinNotch`, `V` is 1, and `Id` is not the reader's own id.
4. The source port is above 0 and the source address is local: loopback, `10.0.0.0/8`, `172.16.0.0/12`,
   `192.168.0.0/16`, `169.254.0.0/16` or `100.64.0.0/10` (an IPv4-mapped IPv6 address is first turned into IPv4).
5. Entries whose last packet is 3 minutes old or older are dropped.
6. `T` is `bye`: the entry with this `Id` is removed, but only if it was made from the same source address. Done.
7. `Port` is 1 to 65535.
8. An entry with this `Id` that is younger than 3 minutes and came from another address is never replaced: ignored.
   Name: unsafe characters removed (`formats-basics.md` 7.2, line breaks not kept, joiner allowed), white space trimmed at
   both ends, then cut to its first 40 **units** (new Holm cuts one unit earlier when the 40th unit would split a
   surrogate pair); empty gives `Holm`. A **new** `Id` first removes every other entry with the same cleaned name and the
   same address (a restarted Holm), then is refused if 2 younger entries from this address exist or 64 entries are kept.
   The entry is stored with the address, `Port` and the time.
9. `T` is `query`: answer with a `hello` when at most 10 answers went out in the current 1-second window and none went to
   this address in the last 2 s. Any other `T` (`hello` or unknown) is stored without an answer.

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

### 2.6 Incoming TCP connections

The receiver closes a new connection at once, without a word, when its source address is not local (2.4 step 4), when the
address had a transfer declined in the last 60 s, when 4 connections are already in key exchange or waiting for their
Offer, or when 1 connection from the same address already is (4 from loopback). Once a valid Offer has arrived (4.4) the
connection leaves that count. If a nearby transfer is already running it is closed without an Answer; if the receiver is
busy with anything else or cannot ask, it answers no (`02 00`, BEA-009, BEA-011). A transfer declined by the person or by
the 60 s limit (not one that failed) starts the 60 s for its address.

## 3. Safe file names

Every offered name is turned into a safe name before it is shown or used (BEA-010, BEA-014). The rule runs *per unit* on
the UTF-16 units of the name, on both systems, the same way. Its result is what the question shows and what is saved.

### 3.1 The safe name

1. A null name is the empty text. Every `\` becomes `/`; only what follows the last `/` is kept.
2. Each unit, left to right, into a new text:
   - a high surrogate followed by a low surrogate: the pair stays, except U+E0000..U+E007F, which becomes one `_`;
   - a lone surrogate, a control (00-1F, 7F-9F), a direction mark (200E, 200F, 061C, 202A-202E, 2066-2069), one of
     200B 200C **200D** 00AD 034F 180E 2028 2029 FEFF 2060-2064 FFF9-FFFB, any other unit of category Cf, or one of
     `" < > | : * ? \ /`: becomes `_`;
   - white space (`char::is_whitespace`, `formats-basics.md` 7.3): a run becomes one blank `20`;
   - anything else stays.
3. **Normalize:** trim white space at both ends, then remove `.` and blanks at the end. Empty, or only dots: the name is
   `file`. A leading `.`: remove all leading dots, trim white space; empty gives `file`, else put `_` in front.
   Then the part before the first `.`, with blanks and dots removed at its end, is compared with
   `CON PRN AUX NUL CONIN$ CONOUT$ COM0`..`COM9` `LPT0`..`LPT9`, ignoring ASCII case; if it matches, put `_` in front.
4. **Length:** more than 150 units: the extension is the text from the last `.` to the end (empty if there is no `.` or
   the `.` is the last unit); an extension longer than 20 units counts as empty. Keep the first 150 minus its length units,
   add the extension, normalize again (step 3). Still more than 150 units: cut once more the same way without normalizing.
   New Holm cuts one unit earlier wherever a cut would split a surrogate pair.

### 3.2 A beamed text

When the offer is a text (section 4.3), the one file's safe name is replaced: its stem (the safe name up to its last `.`,
or all of it) is taken; if that is empty or only white space, the stem is `Beamed text`; the result is the safe name of
stem + `.txt`.

### 3.3 Free name in the target folder

The safe name is used if no file, folder or link of that name exists. Else `stem (1)ext`, `stem (2)ext` and so on to
10000 (the extension is the text from the last `.` to the end, with its dot, empty if there is no `.` or the `.` is the
last unit; unlike 3.1 step 4 there is no 20-unit rule; the stem is the rest), then up to 64 tries of `stem (h)ext` with
`h` 8 random lower-case hex digits. A link always counts as taken. No free name: the transfer fails. Two files of one batch
with the same safe name get different names this way, because the first already exists when the second is created.
On Linux the stem is also cut at a character boundary so that the name with its ` (n)` is at most 255 bytes of UTF-8.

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
| T1 | text offer `run.exe` | `run.txt` |
| T2 | text offer `notes` | `notes.txt` |
| T3 | text offer `.txt` or `....txt` | `_txt.txt` |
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
5. Cancelled may replace any message of the sender from step 2 on. The receiver cancels by closing the connection; there
   is no message for it.

### 4.3 The offer

JSON, **default encoder**, compact, members in this order (only if that form is longer than 1,048,576 bytes, the same
object with non-ASCII characters as plain UTF-8; any strict JSON reader reads both; over the limit in both forms: not sent); `Text` is left out when it is not `true` (the only member left
out when null):

| Member | JSON type | Written by new Holm | Read rule |
| --- | --- | --- | --- |
| `Sender` | text | the profile name as one clean line of at most 64 units, or `Holm` with no profile name. Never the account name | null allowed. Shown only for LAN and code transfers: unsafe characters removed (7.2, joiner allowed), trimmed, cut to 64 units (as in 2.4 step 8); empty gives `Someone`. A friend or own computer is shown under the name known here |
| `Files` | list of objects | 1 to 1000 entries | see 4.4 |
| `Files[].Name` | text | the file's own name (last part of its path), not cleaned. A packed folder: `<folder>.zip`; a text: the name of its temporary file | null allowed; made safe by section 3 |
| `Files[].Size` | whole number (`long`) | the file's length when the offer is made | 0 to 107,374,182,400 |
| `Text` | `true` | only when the one file is a beamed text of at most 1,048,576 bytes | `true` makes the offer a text only if there is exactly 1 file of at most 1,048,576 bytes; else the offer is ordinary files |

Limits on writing: 1 to 1000 files, total at most 107,374,182,400 bytes (100 GiB), the whole Offer message at most
1,048,576 bytes. A send that breaks one is refused before any connection is made.

### 4.4 Reading the Offer

The receiver waits 10 s for the first message after the channel is up (nearby: key exchange and Offer together within
20 s of the connection). Checks in this order; any failure closes the connection **without an Answer** and asks nobody:

1. The message is at least 2 bytes and starts with `01`.
2. The rest parses as one JSON object by `formats-basics.md` section 5 (a whole number given as `1.0`, `1e2` or `"1"`,
   a `Text` that is not `true`, `false` or null, a `Name` or `Sender` that is not a text or null: refused).
3. `Files` is not null and has 1 to 1000 entries.
4. No entry is null; no `Size` is below 0 (a missing `Size` is 0).
5. Adding the sizes in order, no size and no running total exceeds 107,374,182,400.

Unknown members are ignored at every level. Exactly 1000 files and exactly 100 GiB are allowed.

### 4.5 Reading the rest

- **Receiver, while the person decides** (at most 60 s, then no): one read stays open. A Cancelled ends the question as
  "Sender cancelled"; any other message is an error; a closed connection ends the question.
- **Receiver, before a yes goes out:** free space on the drive of the target folder must be more than the total plus
  52,428,800 bytes (50 MiB), and the folder must not be a link and must be writable. Otherwise the Answer is no.
  Space that cannot be read counts as enough.
- **Receiver, after a yes:** each next message must arrive completely within 30 s. Cancelled: "Sender cancelled", nothing
  of the batch stays. A message shorter than 2 bytes or not starting with `03` where data is due, or data beyond the
  file's offered size: error, nothing of the batch stays. After the last file the next message must be exactly `04`;
  then Received is sent. A Cancelled read before Received is written ends the transfer as "Sender cancelled". A helper
  file (`architecture.md` 4.3 step 7, `transfer.md` R.6) is created only when the file's first byte is due (size 0: at
  once); after Done each gets a free name (3.3), then Received is sent. On Windows each file gets the mark `:Zone.Identifier` with the text `[ZoneTransfer]` CR LF `ZoneId=3` CR LF.
- **Sender:** the Answer must be exactly 2 bytes starting with `02`, else error. Second byte `01` is yes, any other value is
  no. After Done the sender waits for Received without a time limit; it must be exactly `05`, else error.
- **Sender, writing data:** exactly the offered bytes of each file, from its start; bytes the file gained since are left
  out; a file that ends early fails the transfer. Never 30 s or more between two messages after the yes.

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

Accepted edge cases: `{"Files":[{"Name":"a","Size":107374182400}]}` (exactly 100 GiB); 1000 files; an offer with an
unknown member `"X":[1]`; `Sender` missing (shown as `Someone`); M2 with `Size` 1,048,577 (saved as an ordinary file under
its own safe name).

Refused after a yes (nothing of the batch stays): data `03 61 62 63 64 65 66` for a file offered with 5 bytes; the
message `03` alone; `05` where data is due; no message for 30 s.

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
| `QueuedUtc` | text, UTC time | when it was queued (`formats-basics.md` section 4, ends in `Z`) | 0001-01-01 (counts as older than 7 days) |
| `AskedUtc` | text, UTC time, or null | last time the friend was asked whether their Holm is there; set to the queue time on queueing | null |
| `NotedUtc` | text, UTC time, or null | last time the "something waits" note was left | null |

`SendQueue` is not part of the account (BEA-019, SET-018).

### 5.2 Files Holm made

A packed folder or a beamed text is moved, when queued, into `<data folder>/Later/<Id>/` under its own file name, and the
path there is stored. Files the user picked stay where they are and are stored by their own path. Both folders are
private to the user. An `Id` that is not exactly 32 hex digits never names a folder to create, move into or delete.
A folder under `Later` whose name is no `Id` in the list is deleted at start (a link is never followed). Old Holm reads and
deletes the same folders, so new Holm keeps exactly this layout.

### 5.3 Writing and reading

- New Holm writes the list as above and rewrites `settings.json` after each change (queued, asked, noted, removed).
- A send whose friend is no longer a friend, or whose `QueuedUtc` is 7 days old, is removed. A send none of whose paths
  exists any more is removed when it is due.
- **"Declined" is not stored here.** Old Holm reads every entry as waiting; the mark that a friend said no to an entry
  (BEA-019) is kept in `holm3.json` by `Id` (file named in `formats-files.md` 10.7, content laid down in `storage.md`), so an old Holm started on the same data sends it
  again, as old Holm always did.

### 5.4 Vector (*computed*)

One entry as written (`FriendKey` is a test value, not a real key):

```
{"Id":"0f8fad5bd9cb469fa16570867728950e","FriendKey":"QUJD\u002B/w==","FriendName":"Lena","Paths":["C:\\Users\\test\\Desktop\\a.pdf","C:\\Users\\test\\AppData\\Roaming\\Holm\\Later\\0f8fad5bd9cb469fa16570867728950e\\Trip.zip"],"Text":false,"QueuedUtc":"2026-12-27T08:05:03.1234567Z","AskedUtc":"2026-12-27T08:05:03.1234567Z","NotedUtc":null}
```

Refused as a folder name: an entry with `"Id":"../x"` or `"Id":"0F8FAD5B-D9CB-469F-A165-70867728950E"` keeps its entry
but nothing under `Later` is created, moved or deleted for it.

## 6. Open points

| Point | Test that settles it |
| --- | --- |
| All vectors are *computed*, none *recorded* | CI job *reference data*: 2.10.1 sends N1 and M1, parses N2-N11 and R1-R9, and makes the safe names of F1-F19, T1-T3, U1-U2 on Windows and Linux; compare with this file |
| Category Cf in 3.1 depends on the Unicode tables of 2.10.1's runtime; the script used Python 3.12 (Unicode 15.0) | The same job runs every BMP code point through the safe name and compares |
| Reserved names compared "ignoring ASCII case": 2.10.1 compares with .NET's ordinal ignore-case, which may also map a few non-ASCII letters (for example U+0131) | Same job: `CONıN$` and `cOn` |
| Guessed: a cut at 40, 64 or 150 units that would split a surrogate pair; new Holm cuts one unit earlier, 2.10.1 keeps a lone half | Same job with an emoji at unit 40, 64 and 150; owner confirms the new rule |
| Guessed: GUID text accepted in `Id` of the packet is only the hyphen form | Same job feeds the forms `N`, `B`, `P` and upper case |
| Guessed: how a `SendQueue` entry with `"Paths":null` or `"Id":null` is handled by new Holm (drop the entry) | A `settings.json` fixture read by 2.10.1 and by new Holm |
| The `holm3.json` member for declined entries | Fixed in `storage.md` (`formats-files.md` 10.7 names the file only) |
