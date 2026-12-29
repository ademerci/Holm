# Format contract: files in the data folder

This contract lays down every file and folder that Holm keeps on the user's computer, how each is sealed on Windows and on
Linux, the one new member `Holm3` in `settings.json`, the start-at-sign-in entries, and the lock and wake-up signal between
two starts. Text, JSON, numbers, times and Base64 follow `formats-basics.md`; this file only says which of its rules each
file uses. **State:** not finished. Every vector below is *computed*: made on 2026-12-27 by a throwaway .NET 10 program
(SDK 10.0.402, Windows) that uses the same library calls and the same classes as 2.10.1, and checked a second time with
Python (`cryptography` package) from the text of this contract. Still *missing*: a Windows seal (vector S3,
DPAPI output is random and bound to one user) and every *recorded* vector; section 12 names the jobs. Vectors G2 and A2
are computed from the text of this contract with Python only, as is the `DataKey` value of A3; G3, A4 and LG1 were typed
from the text and checked against its tables with a Python script on 2026-12-29; X1 names refusals that need no computed bytes.
Read a second time against the code of 2.10.1, field by field, on 2026-12-28.

Words used below, beyond those of `formats-basics.md`:

- **Data folder**: the one folder with Holm's lasting data (section 2).
- **Seal** and **open**: protect bytes so that only this user on this computer can read them, and the reverse (section 4).
  A **purpose** is a fixed byte string mixed into every seal; a seal made for one purpose does not open for another.
- **Private**: on Linux a file has mode 0600 and a folder 0700. On Windows no rights are set; the user profile protects
  the data folder.
- **Atomic write**: the write of section 3. **Helper file**: the temporary file of an atomic write.
- *P-256 key text*, *friend card*, *invite*, *note* are laid down in `formats-identity` and `formats-notes`; this contract
  only says where they are stored.

## 1. Who reads and writes these files

| File or entry | Written by | Read by |
| --- | --- | --- |
| everything in sections 2 to 10 | old Holm (every version since 1.5.1), new Holm | old and new Holm |
| `holm3.json`, `sync.journal`, `backup-before-3.0.0*` | new Holm only | new Holm only; old Holm never opens them |
| `Holm3` member in `settings.json` | new Holm only | new Holm; old Holm reads over it and drops it at its next save |
| Windows Run value `Holm`, Linux `holm.desktop` | old and new Holm | Windows at sign-in, every XDG desktop at sign-in, old and new Holm |
| lock file, wake event, wake socket | a running old or new Holm | a second start of old or new Holm |

Old and new Holm can both run on the same computer (the old updater swaps the program, the user may go back by hand),
so every file here must stay readable by 2.10.1 after the new Holm wrote it (SET-034). The one exception is the GIF cache
(10.2): 2.10.1 does not read a sealed cache file and fetches the GIF again.

## 2. The data folder and its entries

**Place.** Windows: `%APPDATA%\Holm`, that is the *Roaming* application data folder of the user plus `Holm`. Linux:
`$XDG_CONFIG_HOME/Holm` if `XDG_CONFIG_HOME` is set to an absolute path, else `~/.config/Holm`. The name is `Holm` with a
capital H on both systems. The Microsoft Store copy may keep a folder of the same layout at
`%LOCALAPPDATA%\Packages\HolmTeam.HolmforWindows_2jmhnt2pkv2gj\LocalCache\Roaming\Holm` (SET-035, open point on the Store);
new Holm only reads it, for the take-over of `first-start.md` P2. Old Holm creates the folder and on Linux its parents (`~/.config`) if they are missing.
A developer build of 2.10.1 takes `HOLM_DATA=<folder>` instead; a release build ignores it (SET-028).

**Rights on Linux.** The folder is made 0700. At every start 2.10.1 sets each *direct* entry of the folder that is not a
link to 0600 (file) or 0700 (folder); subfolders are not entered and links are never followed. New Holm does the same, but
only in the start that holds the lock of 11.1, or is `Alone` on a file system without locks (`first-start.md`): a second
start changes no rights (`storage.md` S1, step 5).

**Entries.** Every name is case-sensitive on Linux. The table is complete for 2.10.1; "not found" means no other name
was found in the old code.

| Entry | Kind | Section | Written by |
| --- | --- | --- | --- |
| `settings.json` | JSON, default encoder | 5 | old, new |
| `chats.json` | `HMC1` box or plain JSON | 6 | old, new |
| `account.json` | JSON, relaxed encoder, two sealed values | 7 | old, new |
| `totp.json` | `HOLMTOTP1.` plus a sealed list | 8 | old, new |
| `achievements.json` | JSON, default encoder | 9 | old, new |
| `secret.key` | Linux only, 32 raw bytes | 4.3 | old, new |
| `designs/custom-<slug>.json` | the user's own design text, unchanged | 10.1 | old, new |
| `gifs/<32 hex>.gif` | a cache of downloaded GIFs | 10.2 | old, new |
| `Later/<32 hex>/<file>` | files waiting for an offline friend | 10.3 | old, new |
| `tmp/<purpose>/` | Linux only, private short-lived files when the runtime folder cannot be used | 10.4 | old, new |
| `holm-app.lock` | empty lock file | 11.1 | old, new |
| `holm-wake.sock` | Linux only, a Unix socket | 11.2 | old, new |
| `error.log`, `diag.log` | text logs | 10.5 | old, new |
| `diag.on` | empty marker, only read | 10.5 | the user |
| `settings.json.corrupt`, `chats.json.corrupt`, `achievements.json.corrupt`, `totp.json.unreadable` | copies that 2.10.1 set aside; new Holm also uses the last name | 10.6 | old; new only `totp.json.unreadable` |
| `<name>.<12 hex>.tmp`, `achievements.json.tmp`, `.secret-<16 hex>.tmp` | helper files | 3 | old, new |
| `<file name>.unreadable-<yyyyMMdd-HHmmss>`, then `-2`, `-3` and so on | copies that new Holm set aside | 10.6 | new |
| `error.log.1`, `diag.log.1` | the one older copy of each log | 10.5 | new |
| `holm3.json`, `sync.journal`, `backup-before-3.0.0`, `-2`, `-3`, `.partial-<12 hex>` | files of the new Holm only | 10.7 | new |
| `store-take.pending` | empty helper file of an unfinished Store take-over; not a data file | 10.7 | new |

## 3. Atomic write and helper files

2.10.1 writes `settings.json`, `chats.json`, `account.json`, `totp.json`, `holm.desktop`, imported designs and GIFs the same way:

1. If the target folder does not exist, it is created private. If it exists and is a link, the write is refused.
2. If the target is a link (also one that points nowhere), the write is refused.
3. A helper file `<target name>.<12 hex>.tmp` is created in the same folder. The 12 hex digits are 6 random bytes in
   lower case. It is created new (never opened if it exists), private before the first byte (0600 on Linux).
4. The bytes are written. The text is UTF-8 **without** a byte order mark.
5. The helper file is moved over the target, replacing it. 2.10.1 does not force the data to the disk; new Holm does
   (SET-032).
6. On any error the helper file is deleted and the target stays as it was.

`achievements.json` is written differently by 2.10.1: always to the fixed helper name `achievements.json.tmp`, not
private, then moved over the target. New Holm writes it as in steps 1 to 6.

**Link**, in every section of this contract: on Linux a symbolic link; on Windows any file or folder with the attribute
`FILE_ATTRIBUTE_REPARSE_POINT` (symbolic link, junction or any other reparse point), as in 2.10.1. A link that points
nowhere is a link.

**Helper files at a later start.** New Holm deletes, and never reads as data, exactly these names: `<name>.<12 hex>.tmp`,
where `<name>` is any name that is not empty, in the data folder, `designs/` and `gifs/`; `achievements.json.tmp`; `.secret-<16 hex>.tmp`; and in the Linux autostart
folder only `holm.desktop.<12 hex>.tmp`. *Hex* here is `0-9a-f` (2.10.1 writes lower case; new Holm accepts both cases
when it deletes). The deletion happens only after the write permit exists (`architecture.md` 4.4).

## 4. Sealing

### 4.1 Purposes

Every seal names one purpose. These are all of them in 2.10.1, as ASCII bytes, without a terminating zero:

| Purpose (literal bytes) | Hex | Sealed value |
| --- | --- | --- |
| `WinNotch friends key` | `57 69 6e 4e 6f 74 63 68 20 66 72 69 65 6e 64 73 20 6b 65 79` | the friend identity's private key, `FriendsKey` (5.4) |
| `Holm account` | `48 6f 6c 6d 20 61 63 63 6f 75 6e 74` | `RefreshToken` and `DataKey` of `account.json` (7) |
| `Holm TotpStore v1` | `48 6f 6c 6d 20 54 6f 74 70 53 74 6f 72 65 20 76 31` | the authenticator list in `totp.json` (8) |

The first purpose keeps the app's former name on purpose: keys sealed before the rename must still open.

### 4.2 Windows

A seal is the system's data protection for the current user (`CryptProtectData` with the purpose as *optional entropy*,
no description, no prompt struct, flag `CRYPTPROTECT_UI_FORBIDDEN`, scope: current user). Opening is `CryptUnprotectData`
with the same entropy. The sealed bytes are the system's blob, used as they are; Holm adds no header.

- Measured on this computer (Windows 11, 2026-12-27): a seal of the 5 bytes `hello` with purpose `Holm account` is 230 bytes,
  starts with `01 00 00 00 d0 8c 9d df 01 15 d1 11 8c 7a 00 c0 4f c2 97 eb`, differs every time, opens with the same purpose
  and fails with another.
- A blob made by another user or on another computer does not open. That is a *refused* seal (SET-014, SET-017).
- New Holm must call the same system functions; it cannot make a blob any other way.

### 4.3 Linux

**Key.** `secret.key` in the data folder: exactly 32 random bytes, nothing else. It is accepted only if all of these hold,
checked on the opened file, not by path: not a link (opened with `O_NOFOLLOW`), a regular file, owned by the effective
user, no group or other mode bits, length exactly 32. The data folder must not be a link, must be a directory of the
effective user, and is set to 0700 through the open handle. If any check fails, the key is refused and the file is left
as it is.

**Sealed bytes.** One version byte, then the nonce, the tag and the ciphertext:

| Offset | Length | Field | Value |
| --- | --- | --- | --- |
| 0 | 1 | version | `01` |
| 1 | 12 | nonce | random |
| 13 | 16 | tag | AES-256-GCM tag |
| 29 | n | ciphertext | AES-256-GCM of the n plain bytes |

Key: `secret.key`. Additional data: the purpose bytes (4.1). Total length 29 + n.

**Opening.** Refused when the length is below 29 or byte 0 is not `01`, before the key is read. Then the key is read; no
key file means refused (opening never creates a key). Then AES-256-GCM decrypt; a wrong tag is refused.

**Creating the key** (2.10.1, on the first seal when no `secret.key` exists): 32 random bytes are written to a new private
file `.secret-<16 hex>.tmp` (8 random bytes, lower case) in the data folder, flushed to the disk, then published with
`link(2)` to `secret.key`. If `link` fails because the name exists, another process won: its key is read and used. Only on a
file system without hard links (`EPERM`, `EXDEV`, `EMLINK`, `EOPNOTSUPP`, `ENOSYS`) a rename that does not overwrite is
used instead. The helper name is deleted in every case. New Holm creates a key the same way. If neither the link nor the
rename without overwriting works, no key is made and the seal fails. New Holm then forces the data folder to the disk
(`fsync`) before it writes anything sealed with the new key. While sealed data exists without a key it makes a new one only
after the user has agreed (SET-013, `crypto.md` A.7 and D.2, `storage.md` S7).

### 4.4 Text form of a sealed value

Where a sealed value stands in a JSON member, it is standard Base64 with padding (`formats-basics` 6.1) of the sealed
bytes. In a file written with the default encoder the `+` of that Base64 appears as `\u002B` (`formats-basics` 3.1).

## 5. `settings.json`

### 5.1 Who and how

One JSON object, written by the **default encoder**, not indented, null members written, member names as in the table,
in the order of vector F1. Old Holm writes the whole file at every change.

### 5.2 Members

Vector F1 is the complete file as 2.10.1 writes it with every default: it fixes the name, the order and the default of
each of the 128 members. Their types:

| Type | Members |
| --- | --- |
| text, never null | `Language`, `QuietFrom`, `QuietUntil`, `NoteText`, `SearchEngine`, `HotKeyCombo`, `Design`, `AccentColor`, `ClockStyle`, `ClockColor` |
| text or null | `Monitor`, `Ai`, `AiPath`, `WeatherPlace`, `Relay`, `GifSearchKey`, `ProfileName`, `ProfileStatus`, `ProfileColor`, `ProfilePicture`, `FriendsTopic`, `FriendsKey`, `FriendsServer`, `DeviceId`, `SettingsLockHash` |
| list of texts | `MutedApps`, `QuietVips`, `Shelf`, `HomeSections`, `HomeHidden`, `HomeSwapped`, `HomeTools`, `HomeHiddenTools`, `QuickReactions`, `RecentGifs`, `BlockedKeys`, `FriendsSeen` |
| floating point (64-bit) | `BounceLevel`, `ExpandedWidth`, `CollapsedScale`, `ExpandedScale` |
| floating point or null | `NotchPosition`, `WeatherLatitude`, `WeatherLongitude` |
| signed 32-bit whole number | `WinterFeatures` (a set of bits, written as a number) |
| signed 64-bit whole number or null | `FriendsSince`, `FriendsRelaySince` |
| list of signed 64-bit whole numbers | `FriendsSeenTimes` (Unix seconds) |
| date or null | `WinterSleighSeen`, written `"yyyy-MM-dd"` |
| date and time or null | `VerityFedAt`, local time (`formats-basics` 4) |
| list of objects | `ReadToasts`, `ReminderList`, `SendQueue`, `Friends`, `FriendInvites`, `PendingFriendRequests`, `IncomingFriendRequests` (5.3) |
| true or false | every other member |

Three names differ from what the user sees: `TeamsMessages` is the *Messages* switch, `AirDrop` the *Beam* switch, and
`Scale` is a former member (5.5). The meaning, range and feature of each member are in the table *All settings* of the
settings chapter; this contract fixes only the bytes.

### 5.3 Objects inside lists

Members in this order; every member is written, also when null.

| Object | Members |
| --- | --- |
| `ReadToasts` item | `Id` (unsigned 32-bit), `App` (text), `UtcTicks` (signed 64-bit: 100 ns ticks since 0001-01-01 UTC) |
| `ReminderList` item | `Id` (32 lower-case hex), `Text` (text), `Due` (date and time, UTC, ends in `Z`) |
| `SendQueue` item | `Id` (32 lower-case hex), `FriendKey` (P-256 key text), `FriendName` (text), `Paths` (list of texts), `Text` (true when the item is a beamed text), `QueuedUtc` (date and time, UTC), `AskedUtc` (UTC or null), `NotedUtc` (UTC or null) |
| `Friends` item, and `Card` below | `Name`, `Topic`, `Key` (texts, never null), `Server`, `AddedByRequestId`, `Picture`, `Status`, `Color`, `ProfileSent`, `VerifiedSafetyNumber` (texts or null), `KeyPinnedAt` (signed 64-bit Unix seconds or null) |
| `FriendInvites` item | `Code`, `Proof` (texts), `Expires` (signed 64-bit Unix seconds) |
| `PendingFriendRequests` and `IncomingFriendRequests` item | `RequestId` (text), `Card` (a `Friends` item), `Sent` (signed 64-bit Unix seconds), `ByInvite` (true or false) |

What the texts inside a friend card, an invite and a request mean is in `formats-identity` and `formats-notes`; what a
queued send means and what `Later/` holds is in `formats-transfer`.

### 5.4 Sealed and hashed members

- `FriendsKey`: section 4.4 of the seal (purpose `WinNotch friends key`) of the friend identity's private key in the
  138-byte PKCS#8 form (`formats-basics` 8). `FriendsTopic` is the own inbox name (`formats-identity`). The two belong
  together; one without the other is an unreadable identity (SET-014).
- `SettingsLockHash`: `v1:` + Base64 of 16 random salt bytes + `:` + Base64 of PBKDF2-HMAC-SHA256 over the UTF-8 bytes of
  the password with that salt, 600,000 rounds, 32 bytes. A value that does not start with `v1:`, whose text after `v1:`
  does not split into exactly two parts at `:`, whose parts are not Base64, or whose lengths are not 16 and 32, matches no password. Both parts are read by `formats-basics` 6.2. An empty password
  matches nothing and is never hashed.
- `ProfilePicture`: Base64 of the picture bytes that go to friends (`formats-notes`). Not sealed.
- `GifSearchKey`: the user's own GIPHY key, plain text, not sealed.

### 5.5 The former member `Scale`

`Scale` is read, never written. A `Scale` that is neither a number nor `null` is a wrong type: 2.10.1 refuses the file; new
Holm ignores the member (the two sizes get nothing from it), sets the file aside as for any wrong type (`storage.md` S3,
step 6) and leaves `Scale` out at the next save. A number that reads as infinity (`formats-basics` 5, item 9) is ignored too.
A `CollapsedScale` or `ExpandedScale` that is in the file with a wrong type, also `null`, counts as in the file: it takes
its default, not the value of `Scale`. While reading, the number of `Scale` (null counts as 1) is the value of `CollapsedScale` and
`ExpandedScale` for each of the two that is **not** in the file, wherever `Scale` stands. Example: `{"Scale":0.85,"CollapsedScale":1.1}`
gives closed 1.1 and open 0.85 (*computed*, vector F4).

The former member `Verity` and any member of the former phone tool are unknown members (5.7).

### 5.6 The member `Holm3`

New Holm adds one member that 2.10.1 does not know, so that it can see whether an old Holm wrote the file last
(`architecture.md` 4.4, steps 7 and 10):

- Name `Holm3`, value a JSON text: the version of the new Holm that wrote the file, in the form `MAJOR.MINOR.PATCH`
  (for example `"3.0.0"`), written by the default encoder. A test build or dev prerelease writes these three numbers only;
  a fourth number and any suffix are left out.
- New Holm writes it as the **last** member, after `SettingsLockHash`, at every save after the write permit is `Open`,
  except: on a start whose kind is not `Same`, it is left out until the filtered `holm3.json` of that start is written
  (`first-start.md` P2, step 9).
- 2.10.1 ignores an unknown member when it reads and does not write it back, so a file without `Holm3` was last written by
  an old Holm (proven by the reading rule of `formats-basics` 5 and by 5.1: old Holm writes only its own members).

### 5.7 Reading

What 2.10.1 accepts, and so what new Holm must accept from any file 2.10.1 or an earlier version wrote:

1. The bytes are decoded as `formats-basics` 2 says for a JSON file: a byte order mark (UTF-8, UTF-16 or UTF-32) decides
   the encoding and is skipped. This holds for every text file of this contract (sections 5 to 10). No file at all means:
   every member at its default.
2. The whole document is one JSON object read by the strict reader of `formats-basics` 5: names case-sensitive, the last
   of two equal names wins, unknown names are ignored, no comments, no comma at the end.
3. A member of the file that is missing takes its default from F1; members inside objects follow 5.9. New Holm counts a
   list given as `null` as an empty list (SET-002); 2.10.1 takes the `null` as it is (what it then does with it was not
   followed further: not found). A `null` item in one of these lists follows 5.9.
4. 2.10.1 accepts a file only if every member has its type; a member of another type (`"Animations":"yes"`,
   `"Animations":null`, `"ExpandedWidth":"520"`) makes 2.10.1 refuse the whole file. So new Holm never writes a value of
   its own in another type or form than F1 and 5.3 show. One case only is carried over: a member that new Holm *found* with
   a wrong type keeps its raw text until the user changes that value (`storage.md` S3, step 6); 2.10.1 refused that file
   before new Holm saw it. What new Holm does when it reads such a member is SET-002 and the same step of `storage.md`.
   A top-level member that F1 calls "text, never null" and that holds `null` is such a wrong type for new Holm (SET-002),
   although 2.10.1 takes the `null`.
5. An empty file is refused. The document `null` is read by 2.10.1 as every member at its default; new Holm treats both as
   a damaged file (`storage.md` S3).
6. Date and time texts are read by the rules of `formats-basics` 4, in every file of this contract. A text without a zone
   in a member that 5.3 calls UTC is taken as UTC. `WinterSleighSeen` is a date, not a time: only exactly `yyyy-MM-dd` is
   accepted, anything else (also `2026-12-24T00:00:00`) is a wrong type (*computed* with .NET 10).
7. A floating point number too large for 64 bits reads as infinity (`formats-basics` 5, item 9). It is not a wrong type: the
   member keeps its raw text until the user changes it, and on use it follows `storage.md` S3, step 8; an infinite
   `WeatherLatitude` or `WeatherLongitude` counts as `null`. New Holm never writes a number that is not finite.

2.10.1 sets no size limit on this file (not found). The limits of new Holm for this and every other file are the table
*Limits* of `storage.md`; they are checked on the open handle before any byte is held in memory (`storage.md` S3, step 3).

### 5.8 Writing

A new file has the members of F1 in its order, then `Holm3`. In a file that was read, every member keeps its place, and a
member whose value did not change keeps its raw text (`architecture.md` 7.3, `storage.md` S5); 2.10.1 reads any order and
any valid form. A member of F1 that the file lacks goes before the next F1 member that the file has, else before `Holm3`.
`Holm3` is moved to the end, also behind unknown members. A name that stood twice in the file is written once: the last
value, at the place of the first (`formats-basics` 5, item 4). Such a rewrite alone does not count as a change that causes a
save. A new or changed value has the encoder, number and time forms of
`formats-basics`.
New Holm never writes `Scale` and adds no other member of its own. Unknown members of the top-level object that it read
stay, with their raw text, at every save (`architecture.md` 7.3, step 3). Unknown members *inside* an object of a list or
map are kept only while the top-level member that holds them keeps its earlier text; when new Holm writes that member
anew, they are left out, as 2.10.1 leaves them out at every save.

The same holds in `chats.json`, `account.json` and `achievements.json`: unknown members of the top-level object stay, those
inside a nested object or list item stay only while the top-level member that holds it keeps its raw text. The rule for a name that stands twice holds in
these files too. In the list of `totp.json` an entry that did not change keeps its raw text and a changed one is written anew;
a valid entry that tidying (8) altered counts as changed and is written in its tidied form at the next save of the list. An
invalid entry (8) keeps its raw text, whatever tidying would do to it. A chat message that new Holm cannot understand is not
written again: it stays only in the set-aside copy (6.3).

One exception to the raw-text rule: `State.SettingsValues` of `account.json`, where every known entry is written in the form
of 7, also when its value did not change.

### 5.9 Members missing or `null` inside objects

This applies to the objects of 5.3, to groups, group members and messages (6.2), to `State` (7) and to TOTP entries (8),
and, for `null` and missing values, to the top-level members of `chats.json` (6.2): a missing or `null` `Chats`, `Unread`,
`Groups` or `LeftGroups` is empty, and a `null` conversation in `Chats` is an empty list.
Versions of 2.10.1 and earlier wrote fewer members than listed; such an object is read, never dropped or refused.

| Member as 5.3, 6.2, 7 or 8 type it | When it is missing |
| --- | --- |
| text that is never null (also `ReadToasts.App`) | empty text |
| text or null, number or null, time or null, `GroupReactions` | null |
| whole number | 0; except `Digits` 6, `Period` 30, group `Version` 1 |
| true or false | false |
| date and time that is never null (`Due`, `QueuedUtc`) | `0001-01-01T00:00:00`, the earliest moment |
| list, object of name → value | empty |
| `Card`, `State` | an object with every member at its default of this table |
| `Id` of a `ReminderList` item, a `SendQueue` item or a TOTP entry | a new random id, 32 lower-case hex |
| `State` of a message | `"Sending"` |
| `Algorithm` | `"SHA1"` |

An explicit `null` for a text, list or object is read like a missing member (2.10.1 takes the `null`); for a list or map
this gives an empty one. A pair of `GroupReactions` whose value is `null` is left out. A `null` item in a list of texts or objects is left out; in `FriendsSeen` it counts as an empty
id, so that `storage.md` S3, step 9 drops it together with its time. A `null` item in a list of whole numbers is a wrong type
(`formats-basics` 5, item 7). An explicit `null` for a number, a true-or-false member, an enum (the `State` of a message) or a
time that is never null is a wrong type. A wrong type inside an object counts as a wrong type of the file's top-level
member that holds it (`settings.json`: 5.7, item 4), except in `chats.json` (6.3).

A filled-in `Id` counts as a change of the top-level member that holds it (for `totp.json`: of the entry), so it is written
at the next save of the file and is the same at later starts. The other filled-in values of the table do not by themselves
count as a change. A filled-in time, when its member is written anew, has the form `0001-01-01T00:00:00Z`.

## 6. `chats.json`

### 6.1 Envelope

Two forms are read:

- **Sealed** (written by every version that has a friend identity): the 5 bytes `HMC1` + LF (`48 4d 43 31 0a`), then
  standard Base64 of `nonce (12) | tag (16) | ciphertext (n)`. Nothing follows the Base64 (2.10.1 writes no line end).
- **Plain** (older versions, or 2.10.1 with no identity yet): the JSON of 6.2 itself. New Holm reads this form and never
  writes it: without a storage key it does not write `chats.json`, and a plain file stays as it is until there is one.

The ciphertext is AES-256-GCM of the UTF-8 JSON, under the **storage key**, with additional data = the 17 ASCII bytes
`Holm-ChatStore-v1`. A new random nonce is used at every save.

**Storage key** = HKDF-SHA256 (RFC 5869) with
- input key material: the 32-byte private scalar of the friend identity (big-endian, as in the PKCS#8 form),
- salt: the 17 bytes `Holm-ChatStore-v1`,
- info: the UTF-8 bytes of the identity's public key text (base64url of the SubjectPublicKeyInfo without padding,
  `formats-identity`),
- length: 32 bytes.

The key changes with the identity; a new identity means the file is sealed again under the new key (SET-016, `architecture.md` 7.7).

### 6.2 JSON

Written by the default encoder, null members written, enums as their name text. One object:

| Member | Type |
| --- | --- |
| `Chats` | object: conversation key → list of messages, oldest first |
| `Unread` | object: conversation key → signed 32-bit count |
| `Groups` | list of groups |
| `LeftGroups` | list of group ids the user has left, oldest first |

A **conversation key** is a friend's P-256 key text, or `group:` + the group id. A **group id** is 32 hex digits. Holm makes it in lower case; one that came in a note is stored and compared as it came (`formats-notes` 6.5), so a reader takes either case.

Message, members in this order:

| Member | Type |
| --- | --- |
| `Id` | text |
| `Mine` | true when the user sent it |
| `Text` | text |
| `Sent` | signed 64-bit Unix seconds |
| `State` | one of `"Sending"`, `"Sent"`, `"Failed"`, `"Received"` |
| `MyReaction` | text or null |
| `TheirReaction` | text or null |
| `Gif` | text or null (the GIF link; `Text` holds it too) |
| `SenderKey` | text or null (group chats) |
| `SenderName` | text or null (group chats) |
| `GroupReactions` | null, or object: member key text → reaction text |
| `Edited` | true or false |

Group, members in this order: `Id` (text), `Name` (text), `Color` (`#RRGGBB` or null), `Version` (signed 32-bit, default 1),
`Members` (list), `Gone` (list of key texts), `Created` (signed 64-bit Unix seconds). Member: `Key`, `Name`, `Topic` (texts),
`Server` (text or null).

What the values mean and how they arrive is `formats-notes`; this contract fixes the bytes on disk.

### 6.3 Reading

1. Read the whole file as text, decoded as in 5.7, item 1.
2. If it starts with the 5 bytes `HMC1` + LF, it is sealed. Without a storage key it is left untouched and not written over
   until one exists (SET-016). Otherwise the rest, with white space at both ends removed, is decoded as standard Base64
   (`formats-basics` 6.2); fewer than 28 bytes, bad Base64 or a wrong tag is refused. A byte order mark inside the opened
   bytes is not skipped: the JSON is refused.
3. Otherwise the whole text is the plain JSON.
4. JSON as in 5.7, items 2 and 6, and 5.9. Enum names are also accepted in other upper and lower case and as whole
   numbers, 0 to 3 being the four states in their order; new Holm writes only the four names. 2.10.1 also takes any other
   number; to new Holm a message with such a state, or with a member of a wrong type, is one it cannot understand: it is
   not shown, and the file is copied aside before the first write (`chat.md` B1). Leaving it out counts as a change of
   `Chats`: the first write after the copy is made without it, so it stays in that copy only. A wrong
   type outside a single message refuses the whole file.
5. After reading, 2.10.1 keeps only the first 64 groups and the last 500 left groups, and writes each member key and
   each `Gone` key in its canonical form (`formats-identity`); a key that is not a valid key stays as it is. It keeps at
   most 300 messages per conversation when one is added. New Holm does the same: at most 64 groups, at most 500 left groups,
   keys in canonical form, and at most 300 messages per conversation. The conversation keys of `Chats` and `Unread` stay as
   read.

2.10.1 sets no size limit on this file (not found); new Holm: `storage.md` *Limits*.

## 7. `account.json`

Written by the **relaxed encoder**, null members written, only while signed in. One object, members in this order:

| Member | Type |
| --- | --- |
| `Email` | text or null |
| `Uid` | text or null |
| `RefreshToken` | text or null: 4.4 of the seal, purpose `Holm account`, of the UTF-8 refresh token |
| `DataKey` | text or null: 4.4 of the seal, purpose `Holm account`, of the 32 raw bytes of the account's data key |
| `LastSync` | signed 64-bit or null |
| `State` | object, members in this order: `SettingsValues` (object: name → any JSON value), `SettingsStamps` (object: name → signed 64-bit), `ProfileHash` (text or null), `ProfileStamp` (signed 64-bit), `FriendsAdded` (object: key → signed 64-bit), `FriendsKnown` (list of texts), `FriendsRemoved` (object: key → signed 64-bit), `IdentityFingerprint` (text or null), `IdentityStamp` (signed 64-bit) |

In this file 4.4's `+` is written as it is, because the relaxed encoder does not escape it. The raw text of each value in
`SettingsValues` matters (`formats-basics`, the note on `account.json`); what these values are, and the data key, is laid
down in `formats-account`: new Holm writes each known entry of `SettingsValues` in the relaxed form of
`formats-basics` 3, whatever form it read (`formats-account` section 7). Reading: as 5.7, items 1, 2 and 6, and 5.9; a missing top-level member is null, a missing or
`null` `State` is the empty one. A wrong type anywhere refuses the whole file, as in 2.10.1 (which then shows itself signed
out); new Holm keeps the file and tells the user (SET-017, `storage.md` S6).

## 8. `totp.json`

The ASCII text `HOLMTOTP1.` followed by standard Base64 of the seal (4.2 or 4.3, purpose `Holm TotpStore v1`) of the
UTF-8 JSON list of entries. No line end.

The list is written by the **default encoder**, not indented, null members written (`"Account":null`). Entry, members in
this order:

| Member | Type and rule |
| --- | --- |
| `Id` | text, 32 lower-case hex when made by Holm |
| `Title` | text, trimmed, at most 80 units; written as the shown title (an empty title takes the trimmed `Account`, else `Authenticator`) |
| `Account` | text or null (empty or white space only is null), trimmed, at most 120 units |
| `Secret` | Base32 (`formats-basics` 6.5), upper case, no padding, 8 to 256 characters |
| `Digits` | signed 32-bit: 6, 7 or 8 |
| `Period` | signed 32-bit: 5 to 300 seconds |
| `Algorithm` | `"SHA1"`, `"SHA256"` or `"SHA512"` |

At most 500 entries. **Reading:** the file text with white space at both ends removed must start with `HOLMTOTP1.`, the rest
is Base64 (read by `formats-basics` 6.2), the opened bytes are the JSON list. The list is read as 5.7, item 2
(`formats-basics` 5: names case-sensitive, the last of two equal names wins); a byte order mark inside the opened bytes is
refused; the document `null` is the empty list. Any failure makes the whole file unreadable; it is kept (SET-017). Each entry
is then tidied as 2.10.1 does: `Secret` loses white space, `-` and `=` and is turned to upper case; `Algorithm` is trimmed
and turned to upper case; an `Id` that is empty or white space gets a new one, any other is trimmed; `Title` and `Account`
are trimmed and cut to their lengths. *White space*, here and in the table, is that of `formats-basics` 7.3, item 2. An entry that still breaks a rule of `Secret`, `Digits`, `Period` or `Algorithm` is not
shown, but new Holm keeps it in the file, as read (SET-017; 2.10.1 dropped it at its next save). Then, of two **valid**
entries with the same `Id`, the later one counts; the next save of the list writes it at the place of the earlier one, which
is gone, as in 2.10.1. An invalid entry never replaces a valid one. A cut to 80 or 120 units never splits a surrogate pair; it ends one unit earlier. A list with more than 500
entries is read and shown in full; none is added until it has fewer than 500. A wrong type anywhere in the list refuses the
whole file. New Holm never writes the list unsealed. 500 entries with long non-ASCII titles and accounts (6 bytes a unit
with the default encoder) make a file of more than 1 MiB, so a size limit for `totp.json` must be at least 4 MiB.

## 9. `achievements.json`

Written by the **default encoder**, null members written. One object, members in this order:

| Member | Type |
| --- | --- |
| `Counters` | object: counter name → signed 64-bit |
| `Unlocked` | object: achievement id → signed 64-bit Unix seconds when it was unlocked |
| `StreakDay` | text or null: the last day Holm was used |

The counter names and achievement ids are those of HUB-024 (`features/hub.md`, *Achievements*: `friends`, `files-sent`,
`mb-sent`, … and `friend-1`, …).
`StreakDay` is `yyyy-MM-dd` in the calendar of the user's language in 2.10.1 (so it can read `2569-12-21`). New Holm writes
the Gregorian calendar and compares the text with today and yesterday; any other value, also a far year or a text that is
no date, counts as a broken streak and makes neither the file refused nor the counters zero (SET-017, `storage.md` S3,
step 11). Reading: as 5.7, items 1 and 2; a missing or `null` `Counters` or `Unlocked` is empty, a missing `StreakDay` is
null. A wrong type anywhere refuses the whole file, as in 2.10.1; new Holm keeps the file and tells the user (SET-017,
`storage.md` S6).

## 10. Other entries

### 10.1 `designs/`

One file per imported design, named `custom-<slug>.json`, holding the imported file's text
unchanged: decoded by its byte order mark and written as UTF-8 without one (`formats-neighbours.md` 4.4), so a file that had
a mark or was UTF-16 is not copied byte for byte.
The slug and the text are laid down in `formats-neighbours`. 2.10.1 reads every name ending in `.json` in this folder (not only
`custom-*`; on Windows the ending in any case, on Linux only in lower case), in ordinal order of the full path ignoring case; it skips links and files over 64 KiB, keeps at most 64
designs that read, and looks at no more than 128 names. The id of a design comes from its text, not from the file name. New Holm writes the file as in section 3.

### 10.2 `gifs/`

A cache. One file per GIF link, named by the first 32 characters of the upper-case hex SHA-256 of the UTF-8 link text
(after the link cleaning of `formats-notes`), plus `.gif`. 2.10.1 stores the downloaded bytes as they are, keeps the 150
`*.gif` files with the newest change time and deletes the rest. *Change time* is the file's last modification time (Linux:
`mtime`, not `ctime`); a GIF taken from the cache gets the current time as its change time. 2.10.1
uses a file only if it is not a link, at most 10 MiB, and starts with `GIF87a` or
`GIF89a`, and otherwise deletes it and fetches the link again. So 2.10.1 does no harm to a file of another content under
these names: it fetches again. New Holm keeps files by the same rule: at most 150, the
newest by change time, and a file taken from the cache gets the current time (`storage.md` S8; `architecture.md` 7.1).

New Holm writes a cache file sealed: `HMG1` LF, nonce (12), tag (16), ciphertext, with the ASCII bytes of the file's name
(`<32 hex>.gif`, no folder) as associated data. It is AES-256-GCM with a fresh random nonce under the **cache key**: the
expand step of HKDF-SHA256 (RFC 5869) alone, with the 32-byte storage key of 6.1 as the pseudorandom key, `info` = the 16
ASCII bytes `Holm-GifCache-v1`, length 32 (`crypto.md` D.4). Without a storage key nothing is cached; a sealed file that does
not open is deleted and fetched again. A file without that mark is read
as a plain GIF. The 10 MiB limit is on the GIF bytes; a sealed file is at most 33 bytes longer.

### 10.3 `Later/`

`Later/<id>/`, where `<id>` is the `Id` of a `SendQueue` item (5.3), holds files Holm made for that send (a packed folder,
a beamed text). The folder is private. 2.10.1 follows only ids that are 32 hex digits and never a link. Details:
`formats-transfer`.

### 10.4 Private temporary folders

Not in the data folder on Windows: `%TEMP%\Holm\<purpose>`. On Linux `$XDG_RUNTIME_DIR/holm/<purpose>` if
`XDG_RUNTIME_DIR` is an absolute path to a real directory (not a link) owned by the effective user without group or other
mode bits; else `<data folder>/tmp/<purpose>`. Each level is private. On Windows, if `%TEMP%\Holm` or the purpose folder is a
link, the purpose has no folder and the action that needs it fails; there is no second place. If the data folder itself is a link, `tmp/` in it is
never used: without a usable runtime folder that purpose has no folder, the action that needs it fails, and for `Wake` 11.2
applies. Purposes in 2.10.1: `Beam`, `Text`, `Clipboard`,
`Screenshots`, `Badges`, `Later` (the place of the waiting files before they moved to `Later/`), `Updates`, `Screen`,
`Sound`, `handy`, `Wake`. A purpose that is empty or white space, or contains `..`, `/` or `\`, is refused.

### 10.5 Logs and `diag.on`

`error.log` gets every unexpected error; `diag.log` is written only when Holm runs with `--diag` or a file named `diag.on`
exists in the data folder (its content is not read; new Holm counts any entry of that name that is not a folder, also a link,
and does not open it). Each entry is one line: local time `yyyy-MM-dd HH:mm:ss` (in 2.10.1 formatted with the calendar and time separator of
the user's language, as `StreakDay` in 9), one blank,
the message (the line of new Holm is `storage.md` S9), then the system's line end (CR LF on Windows, LF on Linux). UTF-8 without a byte order mark, appended,
created private, never written through a link. A message can itself contain line ends (a stack trace). 2.10.1 sets no size
limit; the limit of new Holm and what it may log are OVL-048 and SET-022. When new Holm starts a new log it keeps the full
one as `error.log.1` or `diag.log.1`.

### 10.6 Copies set aside by 2.10.1

`settings.json.corrupt`, `chats.json.corrupt` and `achievements.json.corrupt` are byte copies of a file 2.10.1 could not
read; `totp.json.unreadable` is the moved original of an authenticator file it could not open. 2.10.1 overwrites the first
three each time. New Holm never deletes or overwrites them, includes them in its backup, and sets its own copies aside as
`<file name>.unreadable-<yyyyMMdd-HHmmss>` in UTC, then `-2`, `-3` and so on if the name exists (SET-033, `storage.md` S6).
For `totp.json` the first such copy is named `totp.json.unreadable` if that name is free (TLB-021); 2.10.1's file of that
name is never overwritten.

### 10.7 Files of the new Holm only

`holm3.json`, `sync.journal` and the backup folders `backup-before-3.0.0`, `backup-before-3.0.0-2`, `-3` and so on, with the
unfinished form `backup-before-3.0.0.partial-<12 hex>`, are not read by any old Holm. Their names are fixed here; their
content is laid down in `storage.md` and `architecture.md` 4.4 and 7. `store-take.pending` is the empty helper file of an
unfinished Store take-over (`first-start.md` P2); it is not a data file.

## 11. Between two starts

### 11.1 Lock

The first Holm holds `holm-app.lock` in the data folder open for its whole life:

- Windows: opened (created if missing) for reading and writing with **no sharing** (`dwShareMode` 0). A second open fails
  with a sharing violation while the first is open. The file stays empty.
- Linux: opened (created 0600 if missing) for reading and writing; the .NET runtime of 2.10.1 then takes
  `flock(fd, LOCK_EX | LOCK_NB)` for this open mode, and a second start gets `EWOULDBLOCK`. On a file system where `flock`
  is not supported the runtime goes on without a lock (13, the row on the Linux lock).

A link in place of `holm-app.lock` is followed, on both systems, so that old and new Holm lock the same file; nothing is
read from it or written to it. (The link rules of 3 are about writing.)

The lock ends when the process ends, also after a crash. In 2.10.1, a failed open counts as "another Holm runs", except
missing rights, where it starts without a lock (SET-007 says what new Holm does). On Windows 2.10.1 also refuses to start
when a process named `Holm` of the Microsoft Store package family `HolmTeam.HolmforWindows_2jmhnt2pkv2gj` runs in the same
session (SET-035). Versions up to 1.12.x used another signal and do not know this file (SET-007): versions up to 1.12.x
(Windows only) hold the named mutex `Local\Holm.SingleInstance` (`Local\Holm.SingleInstance.Dev` with a developer data
folder). So that no two notches appear beside such a version (SET-007), new Holm checks and holds the first one, and uses
it for nothing else; with a developer data folder it touches neither (`first-start.md` P1, steps 3 and 7).

To stay compatible new Holm must take the lock in exactly this way: an old Holm then fails its open while the new one runs,
and the new one fails while the old one runs.

### 11.2 Wake-up

A second start that does not get the lock wakes the running one, which then opens its Settings window (OVL-042).

**Folder tag** = the first 8 bytes of SHA-256, as 16 lower-case hex digits, of the UTF-8 bytes of the data folder's full path,
with every trailing `\` and `/` removed, and on Windows first turned into lower case. *Full path* means made absolute and
cleaned of `.`, `..` and doubled separators as text only; links are not resolved. On Windows it is what `GetFullPathNameW`
returns (`/` becomes `\`), and, if that holds a `~`, with the short 8.3 names of the existing part expanded
(`GetLongPathNameW`); on Linux `/` is the only separator and nothing else is changed. *Lower case* is the simple mapping of
each code point by itself (not of each UTF-16 unit: U+10400 becomes U+10428), without regard to language or neighbours: field
13 of `UnicodeData.txt` of Unicode 15.0, for every code point, **without** U+0130, which stays as it is (so a Greek capital
sigma at the end of a word becomes `σ`, and no character becomes two). These are 1,432 pairs; written one per line as
`XXXX YYYY` (at least four capital hex digits each, ascending, every line ended by LF) the table has SHA-256
`2614df9c6137d8b8ce09d43e189634014ce53673a6126c34a0b42ad518d55a7a` (measured with .NET 10 on Windows, the same pairs from
Python's Unicode 15.0 data). A part of the path that is not valid Unicode (a lone surrogate on Windows, bytes that are not
UTF-8 on Linux) is hashed as U+FFFD; the file operations themselves use the path as the system gave it.

- Windows: a named auto-reset event `Local\Holm_Wake_<folder tag>`. The running Holm creates it and waits on it; the second
  start opens the existing event and sets it. Opening fails when nobody listens.
- Linux: a Unix stream socket. Its path is `<data folder>/holm-wake.sock` if that path is at most 100 bytes of UTF-8, else
  `<private temp folder Wake>/wake-<folder tag>.sock` (10.4). The running Holm deletes any file of that name, binds, sets
  0600, listens with a backlog of 4, and treats every accepted connection as one wake-up; it reads nothing. The second start
  connects within 500 ms and closes; it sends nothing. If the data folder or `settings.json` is a link, the socket is the
  one in the private fallback folder, not behind the link. If the data folder is a link and there is no usable runtime folder
(10.4), there is no socket: nothing is created, Holm runs without a wake-up listener and a second start only ends. If the path to use is longer than a socket address takes
  (107 bytes), or the bind fails, Holm runs without a wake-up listener: a second start then only ends.

### 11.3 Start at sign-in

Not in `settings.json` and not synced (SET-008). This section fixes the entries of the portable program. The Microsoft Store
copy uses the startup task of its own package instead (SET-008); that task is part of the package, is not an entry of this
contract, and the first release of new Holm has no Store package (UPD-019).

*The program's path* below is the path the system reports for the running program; on Linux that is the resolved target of
`/proc/self/exe`.

**Windows.** The value `Holm` (type `REG_SZ`) under `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`, data:
the full path of the running program in double quotes, nothing else, for example `"C:\Users\Test\AppData\Local\Programs\Holm\Holm.exe"`.
Off means the value is deleted. The switch counts as on when the value is a text that contains the program's full path,
ignoring case, **and** Windows' own switch is not off: the value `Holm` under
`HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run` whose first byte is odd means off
(`platform-windows.md`, the autostart step; the bit is a *proposal* until recorded; 2.10.1 does not read it). Holm never
writes that value. A value `WinNotch` is the former name (SET-006, not built).

**Linux.** The file `$XDG_CONFIG_HOME/autostart/holm.desktop` if `XDG_CONFIG_HOME` is set to an absolute path, else
`~/.config/autostart/holm.desktop` (2.10.1 takes any non-empty value; a relative one names no fixed place), written as in section 3 (private). Its text, each line ending in LF, the last one too:

```text
[Desktop Entry]
Type=Application
Name=Holm
Comment=The notch at the top of the screen
Exec=<command>
Terminal=false
NoDisplay=true
X-GNOME-Autostart-enabled=true
```

`<command>` is each argument of the program's command line in double quotes, joined by one blank. The command line is the
program's path, or, when the program runs through the `dotnet` host, that host's path and the program's file. Inside the
quotes `\` becomes `\\`, `"` becomes `\"`, `` ` `` becomes `` \` ``, `$` becomes `\$` and `%` becomes `%%`, in this order. An argument with
CR, LF or NUL, or one that is not valid UTF-8, is refused and nothing is written. The switch counts as on when the file contains `Exec=<command>` followed by
LF. Off deletes the file unless it is a link. A link in place of the file is not written.

## 12. Vectors

All are *computed* unless marked. Test key **K1**: the P-256 private scalar `11` repeated 32 times. Its public key text:
`MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEAhfmF_C2RDkoJ4-WmZ5pojpPLBUr321s32bluAKC1O0ZSn3ry5dxLS3aPKhaqHZaVvRfx1hZllLyiXxlMG5XlA`;
its PKCS#8 form is 138 bytes. Test Linux key **L1** (`secret.key`): `42` repeated 32 times. Nonce `N(a)` means the 12 bytes
`a, a+1, …, a+11`.

**F1, `settings.json` with every default** (one line in the file; broken here only for reading, at no other place):

```text
{"Language":"system","Animations":true,"WinterSidebarHat":true,"WinterFeatures":65519,"WinterSleighSeen":null,"Bounce":true,
"BounceLevel":1,"Jelly":false,"ShowVerity":false,"VerityInClosedNotch":false,"VerityFedAt":null,"ReactiveEqualizer":true,
"MiniIdle":false,"Draggable":false,"NotchPosition":null,"HideOverBrowsers":false,"MediaControls":true,
"CheckForUpdatesAutomatically":true,"Monitor":null,"Ai":"claude","AiPath":null,"TeamsMessages":true,"MutedApps":[],
"ReadToasts":[],"QuietHours":false,"MutePopOuts":false,"QuietFrom":"22:00","QuietUntil":"07:00","QuietVips":[],
"Downloads":true,"Vpn":true,"Privacy":true,"Calls":true,"PauseForCalls":true,"Shelf":[],"Screenshots":true,
"ScreenshotText":true,"SleepTimer":true,"Notes":true,"NoteText":"","Reminders":true,"ReminderList":[],"Calculator":true,
"CalculatorKeypad":false,"CalculatorScientific":false,"WebSearch":true,"SearchEngine":"google","ClipboardHistory":true,
"Totp":true,"AppVolume":true,"ClearPasswords":true,"ColorPicker":true,"Focumon":true,"HomeSections":[],"HomeHidden":[],
"HomeSwapped":[],"HomeTools":[],"HomeHiddenTools":[],"CapsLock":true,"AllNotifications":false,"TeamsPopups":true,
"SpotifyPopups":false,"ClosedNotchMessages":true,"ExpandedWidth":520,"NotchOnlyPopups":false,"Dictation":false,"HotKey":true,
"HotKeyCombo":"Ctrl\u002BH","HideNotch":false,"DiskWarning":true,"DiskWarned":false,"UsbDrives":true,"Connectivity":true,
"Weather":true,"SkyColors":true,"InstrumentLook":false,"Design":"","AccentColor":"","AiUsage":true,"AiRings":true,
"ClockShowSeconds":true,"ClockShowDate":true,"ClockShowMedia":true,"ClockStyle":"light","ClockColor":"white",
"WeatherAutoLocation":true,"WeatherPlace":null,"WeatherLatitude":null,"WeatherLongitude":null,"AirDrop":true,"Relay":null,
"AchievementPopups":true,"ShareActivity":true,"ChatPopups":true,
"QuickReactions":["\u2764\uFE0F","\uD83D\uDE02","\uD83D\uDE2E","\uD83D\uDE22","\uD83D\uDE21","\uD83D\uDC4D"],
"RecentGifs":[],"GifSearchKey":null,"Waves":true,"SendFolders":true,"BeamText":true,"SendLater":true,"SendQueue":[],
"CollapsedScale":1,"ExpandedScale":1,"ProfileName":null,"ProfileStatus":null,"ProfileColor":null,"ProfilePicture":null,
"Friends":[],"FriendsTopic":null,"FriendsKey":null,"FriendsServer":null,"FriendsSince":null,"FriendsRelay":false,
"AllowLegacyNtfy":false,"BlockedKeys":[],"FriendsRelaySince":null,"FriendsSeen":[],"FriendsSeenTimes":[],"DeviceId":null,
"FriendInvites":[],"PendingFriendRequests":[],"IncomingFriendRequests":[],"AccountOffered":false,"AccountHidden":false,
"Lyrics":false,"SettingsLockEnabled":false,"SettingsLockHash":null}
```

New Holm writes the same and then `,"Holm3":"3.0.0"}` in place of the closing brace (5.6).

**F2, members with objects and other forms** (each as it stands in the file):

```text
"WinterSleighSeen":"2026-12-24"
"VerityFedAt":"2026-12-27T08:00:00.1234567+01:00"   (2.10.1 stores the local clock time of the feeding with its offset; trailing zero digits of the fraction are left out, a time without fraction has no dot)
"NotchPosition":0.25
"ReadToasts":[{"Id":42,"App":"whatsapp","UtcTicks":639025920000000000}]
"ReminderList":[{"Id":"0123456789abcdef0123456789abcdef","Text":"laundry","Due":"2026-12-27T14:30:00Z"}]
"SendQueue":[{"Id":"fedcba9876543210fedcba9876543210","FriendKey":"KEY","FriendName":"Lena","Paths":["C:\\Users\\test\\a.txt"],"Text":false,"QueuedUtc":"2026-12-27T10:00:00Z","AskedUtc":null,"NotedUtc":null}]
"Friends":[{"Name":"Lena","Topic":"TOPIC","Key":"KEY","Server":null,"AddedByRequestId":null,"Picture":null,"Status":null,"Color":null,"ProfileSent":null,"VerifiedSafetyNumber":null,"KeyPinnedAt":null}]
"FriendInvites":[{"Code":"C","Proof":"P","Expires":1798000000}]
"PendingFriendRequests":[{"RequestId":"R","Card":{"Name":"Max","Topic":"","Key":"","Server":null,"AddedByRequestId":null,"Picture":null,"Status":null,"Color":null,"ProfileSent":null,"VerifiedSafetyNumber":null,"KeyPinnedAt":null},"Sent":1798000000,"ByInvite":false}]
```

**F3, `SettingsLockHash`** for the password `test` and salt `00 01 … 0f`:
`v1:AAECAwQFBgcICQoLDA0ODw==:epAWJiSoYzzzBLLJgRJptS7Co4VKVLCi3k+91Iw5IDw=`, which stands in `settings.json` as
`"SettingsLockHash":"v1:AAECAwQFBgcICQoLDA0ODw==:epAWJiSoYzzzBLLJgRJptS7Co4VKVLCi3k\u002B91Iw5IDw="`.
Refused (matches no password): `v2:AAECAwQFBgcICQoLDA0ODw==:epAWJiSoYzzzBLLJgRJptS7Co4VKVLCi3k+91Iw5IDw=`,
`v1:AAECAwQFBgcICQoLDA0O:epAWJiSoYzzzBLLJgRJptS7Co4VKVLCi3k+91Iw5IDw=` (salt of 15 bytes), `v1:a:b:c`.

**F4, `Scale`.** `{"Scale":0.85,"CollapsedScale":1.1}` reads as `CollapsedScale` 1.1, `ExpandedScale` 0.85, and the next
save has no `Scale`.

**F5, refused `settings.json` content** (2.10.1 refuses the whole file; new Holm follows SET-002): an empty file,
`{"Animations":"yes"}`, `{"Animations":null}`, `{"ExpandedWidth":"520"}`, `{"FriendsSince":1.0}`, `{"Animations":true,}`,
`{"WinterSleighSeen":"2026-12-24T00:00:00"}`.

**X1, further refusals** (from the sections named).

- A write whose target is a symbolic link to another file: refused; the link and the other file stay byte for byte (3).
- `chats.json` `{"Chats":[]}`: a wrong type outside a message, the whole file is refused (6.3).
- The empty password against the stored value of F3: does not match (5.4).
- `FriendsKey` holding the text of S1 with `"FriendsTopic":null`: an unreadable identity (5.4).
- A desktop-entry argument with CR or with NUL: nothing is written (11.3).
- A temporary-folder purpose that is empty, `a/b` or `..`: refused (10.4).

**C1, chat storage key** of K1: `5eaccdad1e6d049d6272c12973914c4207eba3e1af39f3731b3a958662818267`.

**C2, sealed `chats.json`** under C1 with nonce `N(0)`. Plain JSON (K = the public key text of K1):

```text
{"Chats":{"K":[{"Id":"m1","Mine":true,"Text":"Hi","Sent":1798000000,"State":"Sent","MyReaction":null,"TheirReaction":null,
"Gif":null,"SenderKey":null,"SenderName":null,"GroupReactions":null,"Edited":false}]},"Unread":{"K":0},"Groups":[],"LeftGroups":[]}
```

(one line; `K` written out in full in both places). The file is `HMC1` + LF + this Base64 on one line:

```text
AAECAwQFBgcICQoL5HbB/NY8bM106lwIaN9kKr4NLnLM4GwsTQQ4BrJU47hHnYvU8LNFMMi5zLoGoIcAu3nrXY+uHJpXlD6bQM7A3SOhnWKcRhcLq9KcBtqI
HFoLTeKIPX+OX1Uqwtmd0lfVQg8sN8C3n8L/5SewuL23Dz3yEHPgFb0k7ElhxL6VTJt1/c9FzQON5kXRXUoiKUNB65i7z6E88QuP2yGmliKLc62kbBF1qbKf
wZyqJx+NQ15zjpsn4eC1nTTj+BNX9V5DfMQXYvE6mvUkiVdPekHdcx0J5grO83Bj6BpqacMO0JKOmt+TkNPGLVPbDOG0wjXSoNipdtZPIZIZNu0uaBHv0DJi
t0hmSDfxKggDMhk7RptbXMjXihf3xiTmOcXINOu1xD+y7Pz4n5sRpGmf42r5VWk4PfbQueF5MaqGQDTAnKGs2lQU/rKjhYfD7NkYSSG3yr9rYuF9y0hN+g2Q
X/3hHHyBYzu6AgFnExHF7uEaghuUhei6MaURJDpDw2ueC6F4gpQXJ+53Qn3OsWqA4xH2POJImH5ydgIaehtm7BpUUHlcTyPfTojVnXN+KNJcRjyZ3PAkOJ/a
SMB/nPK12YU9Z90QWjrVgZBAKEm7NXjbHKlKJhdi18xKU21u2g0IN0Z184TZV5tAnyEcw6JjCzV5jeSDNnQQCAamWOMHvGIzzw==
```

SHA-256 of the whole file: `ee64e40dfc23794991c0e672effdaac03ce2f493c77b03f3ceaa8c922a5d4e7c`.
Refused: the same file with any one bit of the decoded bytes changed (wrong tag; a change of only the unused bits before
`==` gives the same bytes and opens, `formats-basics` 6.2); `HMC1` + LF + `AAECAwQFBgcICQoL` (12 bytes, below 28);
the same Base64 opened with the storage key of any other identity; `HMC1` + LF + `!!!!` (not Base64).

**S1, Linux seal of the friend key.** PKCS#8 of K1, purpose `WinNotch friends key`, key L1, nonce `N(0x20)`; the
`FriendsKey` text:

```text
ASAhIiMkJSYnKCkqKwhjQIR2sjJvhoVAJGmhetECF8QB5emfLLfgVUG3BA30QG5F/8VjxwWbHc9XPfqX58fcVEMTGMOO06bxstvy54YbulxooyXYdGIerGdT
dMTuzoYzqTTQq2+uSk+QJju3Z/fwJMTdypbI7x+c7aTVYK1c2Azl4XD+An92y9V+kmVZtJ1NgK1WijLso/vODXnmMMTiZdkPOTnCdDc=
```

(one text; in `settings.json` each `+` stands as `\u002B`). Refused: the same bytes opened with purpose `Holm account`; the
same bytes with byte 0 set to `02`; the first 28 bytes alone; any of them when `secret.key` has 31 bytes, mode 0644, or is a link.

**S2, Linux seal, account purpose.** `hello`, purpose `Holm account`, key L1, nonce `N(0x30)`:
`01 303132333435363738393a3b 486dfaaed7ba9379e7bbf58b33ba4547 737aa682e1`, as text `ATAxMjM0NTY3ODk6O0ht+q7XupN557v1izO6RUdzeqaC4Q==`.

**S3, Windows seal.** *Missing*: no fixed vector exists because the system makes a new blob each time. The job *reference
data* (`ci.md`) seals and opens with 2.10.1 and with new Holm under one test user, both ways, for each purpose of 4.1.

**T1, `totp.json`** with key L1 and nonce `N(0x40)`. The list:
`[{"Id":"00000000000000000000000000000001","Title":"Example","Account":"test@example.com","Secret":"JBSWY3DPEHPK3PXP","Digits":6,"Period":30,"Algorithm":"SHA1"}]`.
The file (one line):

```text
HOLMTOTP1.AUBBQkNERUZHSElKS20hmbL6Jf3WV9TOJOSQVqh2PUn+faPCylrfT81GYi9hchR28Jrds3T549TEoyJ6H8V3MWC+JWolSt8CWPyjRwc7shBaKoO
y4aHb1QR00mCt13zSawTtpBZwOU91ht5kS3Fbz6FSxaHpuFo/IRKUMcEyIzS4o86HV0wD0Br48lgk6NcelgBpGiDfFjOjz94jj8fbXwJa1vVpuw9DsJFk/+4LT0
/fwfTFWNsDq/iIZ+Zy
```

Refused as a whole: the list as plain JSON without the prefix; `HOLMTOTP2.` with the same Base64; the same file sealed with
purpose `Holm account`. Kept but not shown (one entry): `"Digits":9`, `"Period":4`, `"Algorithm":"MD5"`, a `Secret` of 7
characters.

**A1, `achievements.json`:** `{"Counters":{"streak":3,"mb-sent":5000000000},"Unlocked":{"friend-1":1798000000},"StreakDay":"2026-12-27"}`.
Accepted as well, with all counters kept: the same with `"StreakDay":"2569-12-21"`.

**G3, a group and a group reaction** (`chats.json`, plain, one line in the file; typed from 6.2):

```text
{"Chats":{"group:00112233445566778899aabbccddeeff":[{"Id":"m2","Mine":true,"Text":"Go","Sent":1798000000,"State":"Sent",
"MyReaction":null,"TheirReaction":null,"Gif":null,"SenderKey":null,"SenderName":null,"GroupReactions":{"K":"\uD83D\uDC4D"},
"Edited":false}]},"Unread":{},"Groups":[{"Id":"00112233445566778899aabbccddeeff","Name":"Trip","Color":"#3B82F6","Version":1,
"Members":[{"Key":"K","Name":"Lena","Topic":"TOPIC","Server":null}],"Gone":[],"Created":1798000000}],"LeftGroups":[]}
```

**LG1, a log line of 2.10.1** (typed from 10.5; Linux, ends in LF; on Windows in CR LF; a test of new Holm's logger uses the
form of `storage.md` S9, not this one): `2026-12-27 14:30:00 Wake listener: SocketException`.

**A2, `account.json`** (the refresh token is the sealed value of S2; one line in the file, broken here only for reading):

```text
{"Email":"test@example.com","Uid":"u1","RefreshToken":"ATAxMjM0NTY3ODk6O0ht+q7XupN557v1izO6RUdzeqaC4Q==","DataKey":null,
"LastSync":null,"State":{"SettingsValues":{},"SettingsStamps":{},"ProfileHash":null,"ProfileStamp":0,"FriendsAdded":{},
"FriendsKnown":[],"FriendsRemoved":{},"IdentityFingerprint":null,"IdentityStamp":0}}
```

Refused as a whole: the same with `"LastSync":"1"`.

**A3, `DataKey`.** The 32 bytes `00 01 … 1f` as data key, key L1, purpose `Holm account`, nonce `N(0x60)`: A2 with
`"DataKey":"AWBhYmNkZWZnaGlqaydIUM+U9rdPI6UNyXqY+Sn7plhkkOQ72AqSjKy80Ny7GEeovAg3LK6MbbFZmVYOFw=="`.

**A4, refused `achievements.json`** (typed from 9; each as a whole): `{"Counters":{"streak":"3"}}`, `{"Unlocked":{"friend-1":1.5}}`,
`{"StreakDay":20261227}`.

**W1, folder tag.** `C:\Users\Test\AppData\Roaming\Holm` (Windows, lower-cased first) gives `4953f5624c7851c0`, so the event
is `Local\Holm_Wake_4953f5624c7851c0`; the same path with a trailing `\` gives the same tag. `/home/test/.config/Holm` (Linux)
gives `2b6c5f85189daf72`; its socket is `/home/test/.config/Holm/holm-wake.sock` (38 bytes, under 100).

**G1, GIF cache name.** `https://media.giphy.com/media/abc/giphy.gif` gives `gifs/93D7889A7E8C82543E6BFA380389FBF2.gif`.

**G2, sealed GIF.** The 6 bytes `GIF89a` under the chat storage key C1 (cache key
`198df2b02043b451c0a61c15056c5a31dbc2ef1fa9eb929f0f161455f97d181c`), nonce `N(0x50)`, file name as in G1. The file,
39 bytes in hex: `484d47310a505152535455565758595a5bfba1975cf387c3869a5735f45d75e42f71183476c3a9`. Refused: the same
bytes under any other file name.

**D1, desktop entry.** For the program `/opt/Holm/Holm` the `Exec` line is `Exec="/opt/Holm/Holm"`; for `/home/a b/50%$x"` it is
`Exec="/home/a b/50%%\$x\""`. Refused: a path with an LF.

## 13. Open points

| Point | Test that settles it |
| --- | --- |
| No vector is *recorded* from a running 2.10.1 | CI job *reference data* (`ci.md`) lets 2.10.1 write every file of this contract from fixed inputs on Windows and Linux and compares byte for byte (except nonces and DPAPI blobs, which are opened instead) |
| S3: Windows seals made by new Holm open in 2.10.1 and the reverse | the same job, both directions, every purpose of 4.1 |
| The lock on Linux is `flock(LOCK_EX \| LOCK_NB)` taken by the .NET runtime, and is skipped on file systems without `flock`; read from the runtime's behaviour, not measured with 2.10.1 | a Linux CI step: 2.10.1 holds the lock, new Holm tries it, and the reverse; once on ext4 and once on a file system without `flock` |
| `VerityFedAt` and other local times read back with their offset: computed with .NET 10, a text with an offset becomes this computer's local time and is written with this computer's offset (`formats-basics` 4, R9, R11, R12); not recorded from 2.10.1 | write F2's `VerityFedAt` with an offset, let 2.10.1 load and save, compare |
| How 2.10.1 sorts `designs/` names "ordinal ignoring case" for non-ASCII names | fixture with names differing only in non-ASCII case, read by 2.10.1 |
| The Microsoft Store copy's data folder (SET-035) | look at an installed Store copy 2.4.2 |
| Size limits of new Holm for `settings.json`, `chats.json`, `account.json`, `totp.json`, `achievements.json`; 2.10.1 has none | the proposals of `storage.md` *Limits*, checked against the largest real files of test users |
