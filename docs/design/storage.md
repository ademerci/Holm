# Storage: every file Holm keeps, and how it reads, writes, keeps and logs them

Design document, one draft (Phase 2, step 4). Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md`
chapters 3, 4.4, 7 and 9, `docs/open-decisions.md`, and the contracts `formats-basics.md` and `formats-files.md`. The bytes of
every old file are laid down in `formats-files.md` and are not repeated here; this document says what the new Holm does with
them, and lays down the files that only the new Holm writes.

**Conflicts for the planner**

1. **User texts.** SET-002, SET-017 and SET-033 say *that* the user is told and *what* the message must say, but no chapter gives
   the words. The texts in S6 and the settings question of S3, step 14 are proposals in the tone of 2.10.1; as they are new
   visible texts, they need an entry in `open-decisions.md` and a place in the text catalogue (`widgets-and-text.md`).
2. **Size limits.** `formats-files.md` 13 leaves the size limits of the data files to this document; 2.10.1 has none. The values
   in *Limits* are proposals derived from the largest legal content; they are to be checked against the largest real files of
   test users before release, as `formats-files.md` 13 asks.
3. **`HM-R03` after 30 s without data.** SET-023 keeps 2.10.1's `HM-R02` as the behaviour and `HM-R03` as a proposal;
   `open-decisions.md` settles SET-023 with answer (a), which is `HM-R03`. This document follows `open-decisions.md`.
4. **A damaged chat file.** SET-016 keeps the file under a new name each time and saves new messages afterwards. The answer
   to SET-016 in `open-decisions.md` says "an empty list that never overwrites it". This document meets both: the set-aside
   copy is made by itself, and only then is an empty history written (S6, rule 4). `crypto.md` D.3 and `chat.md` still say
   *Start fresh...*; they have to follow.

## Purpose

Holm remembers the user's setup, friends, chats, sign-in, codes and trophies on this computer, and an update never loses them.
This document gives one set of rules for every file in the data folder: how it is found, read, checked, kept when it cannot be
read, written all or nothing, and logged without names. It also fixes the stable error codes of transfers, streams and calls,
the rules for opening files and links safely, and the file `holm3.json` that holds what old Holm has no place for.

## Features

| ID | Explained in |
| --- | --- |
| SET-001 | *Steps* S1 (data folder, rights, links) and *When something goes wrong* |
| SET-002 | S3 (reading `settings.json`, wrong types, `null`, failed load) and S6 |
| SET-003 | S4 (when a save starts, gathering bursts) and S5 (repeat after failure) |
| SET-004 | S2 (self-test: no permit at all) |
| SET-005 | S3, step 7 (old names, `Scale`, `InstrumentLook`, `Verity`, `phone`) |
| SET-013 | S7 (sealing, `secret.key`, never plain) |
| SET-014 | S7 (identity that cannot be opened) and S6 |
| SET-015 | S3, step 9 (tidying the friends part) |
| SET-016 | S3, step 10 (chat file) and S6 |
| SET-017 | S3, step 11 (account, codes, trophies) and S6 |
| SET-019 | S3, step 8 (values made safe on use) |
| SET-020 | S8 (private temporary folders) |
| SET-021 | S8 (`Later/`) |
| SET-022 | S9 (logs) |
| SET-023 | S10 (error codes) |
| SET-024 | S11 (dangerous files and links) |
| SET-025 | S12 (addresses from others, answer limits) |
| SET-026 | S8 (`designs/`) |
| SET-027 | S3, step 8 (language) |
| SET-028 | S1 (developer switches) |
| SET-029 | S2 and *Tests* (tests never touch real data) |
| SET-032 | S5 (atomic write, helper files) |
| SET-033 | S6 (one rule for every part that cannot be read) |
| OVL-048 | S9 (what a log may hold, size limit) |

## State

All of it lives in the crate `holm-data` (`architecture.md` 2.1), owned by the **disk thread** (`architecture.md` 3.2). The core
holds the typed values; the disk thread holds the files.

**Words.** A **part** is one unit that is loaded and kept as a whole: `Settings`, `Identity` (the two members `FriendsKey` and
`FriendsTopic` inside `settings.json`), `Chats`, `Account`, `Codes` (`totp.json`), `Trophies` (`achievements.json`), `Designs`,
`Holm3` (`holm3.json`). A **set-aside copy** is a byte copy of a file that could not be read, under a name that is never reused.
The **write permit** is the value of `architecture.md` 4.4 and 7.2; `first-start.md` owns when it becomes `Open`.

| What | Owner | On disk | Lost at the end of the program |
| --- | --- | --- | --- |
| Changes not yet answered with `Written` | core | | yes |
| Per part: `Loaded<P>` or `Failed(reason)` | core (state), disk thread (file) | the part's file | yes; read again at every start |
| Per file: the raw text as last read or written, as an ordered list of (member name, raw value text) for JSON files, and size, change time and SHA-256 of the file as last seen | disk thread | | yes |
| The write permit: `Quiet`, `BackingUp`, `Open` | disk thread | `Holm3` member of `settings.json`, backup folders | yes |
| Pending saves per part, with their due time | disk thread | | written before the end (S4) |
| Failed saves and their next try | disk thread | | yes; a change that could not be written before the end is lost |
| Messages about parts (one per cause) | core | | yes |
| The last log size and whether `diag.log` is on | logger | `error.log`, `diag.log`, `.1` copies | no |
| What is in `holm3.json` (table in S8) | core | `holm3.json` | no |

## Inputs and outputs

The types are those of `events-and-effects.md`; the names below are the ones this document needs from it. The list is kept
here; that document does not copy it.

**Effects the core sends to the disk thread**

| Effect | Carries | Answer |
| --- | --- | --- |
| `Disk::Load(part)` | the part | `DiskEvent::Loaded(part, value)` or `DiskEvent::LoadFailed(part, reason)` |
| `Disk::Save(part, change, due)` | the complete new value, and the time it may wait (S4) | `DiskEvent::Written(part)` or `DiskEvent::SaveFailed(part, SaveError)` |
| `Disk::SaveTogether(order)` | two or more saves in a fixed order (`architecture.md` 7.7), with leading set-aside copies (S5); the identity orders of `crypto.md` A.3 and A.7 also publish `secret.key` when the job made one (before `settings.json`, after any set-aside copies; published as `formats-files.md` 4.3, fails if the name exists) and carry the new `Arc<Identity>` | one answer per file, in that order; a later one is not written if an earlier one failed |
| `Disk::SetAside(part)` | user chose *Start fresh...*, or chats are damaged (S6, rule 4) | `DiskEvent::SetAside(part, name)` or `DiskEvent::SetAsideFailed(part, SaveError)` |
| `Disk::Retry(part)` | user chose *Try again* (the disk thread's own retry times of S3, step 4 need no effect) | as `Load` |
| `Disk::Remove(Account)` | sign-out (ACC-006, `account-sync.md`): delete `account.json`, after every queued save of it | `DiskEvent::Removed(Account)` or `DiskEvent::SaveFailed(Account, SaveError)` with `sha256`, the SHA-256 of `account.json` as the disk thread last read or wrote it, so it is known also when the file is locked |
| `Disk::ReadGif { op, link }` | the GIF cache (`chat.md`): opens the sealed or plain file; a file that does not open is deleted | `DiskEvent::GifRead { op, bytes or none }` |
| `Disk::WriteGif { link, bytes }` | the GIF cache: seals, keeps the newest 150; without the key nothing is written | |
| `Disk::NextPlainGif { op, after }` | the GIF cache: the next file of `gifs/` by name after `after` that does not start with `HMG1` + LF | `DiskEvent::PlainGif { op, found: Option<(name, bytes)> }` |
| `Disk::SealGif { name, bytes }` | the GIF cache: seals the file in place under its name; only with the key and the write permit | |
| `Disk::DeleteGif { name }` | the GIF cache: an old plain file that is not a good GIF; only with the write permit | |
| `Disk::EmptyTemp(purpose)` | delete the files directly in the private temporary folder of this purpose (S8), links not followed; carried out also at `Ending`, before `Disk::Flush` answers | none |
| `Disk::WriteDesign(OpId, file name, text, replace)` | an imported design, written by S5 into `designs/`; needs the write permit | `DiskEvent::DesignWritten(op, Ok / Err(Exists, NoPermit, Failed(SaveError)))`; `Exists` only with `replace` false; `NoPermit` at once |
| `Disk::ReadDesignFile(OpId, path)` | one picked file, `formats-neighbours.md` 4.4 steps 1 and 2 | `DiskEvent::ImportRead(op, text or Link, Missing, TooBig, Io)` |
| `Disk::Flush` | Holm ends; added by the core after all effects of `Ending`, before `Exit` (not for `LockLost`) | `DiskEvent::Flushed` when the queue is empty |

The disk thread holds the `Arc<Identity>` it opened (`crypto.md` A.1) and switches to the one of a `SaveTogether` order once
that order's `settings.json` is written. It then forgets the last known plain text of `chats.json` (S5, step 1), so the next
save is written. It seals `chats.json` and the GIF files with that identity. `DiskEvent::Loaded(Identity, value)` has the
values `Absent`, `Opened` and `Unopenable(why)`; `LoadFailed(Identity, ..)` carries only `Busy`.

`DiskEvent::Loaded(Account, value, sha256)` also carries the SHA-256 of the bytes read. The core needs it, and the one of a
failed `Disk::Remove(Account)`, for `SignOutLeft` (ACC-006); it reads no files.

The area `Data` also sends `Net(NetSettings)` (`dialler.md`): when it handles `Started` and when it hears `SettingsChanged`
for one of its members. It is asked first for both (`events-and-effects.md`).

A `change` is always the complete new value of the part. The buttons and rows of this document reach the core as the intents
`Data::TryAgain(part)`, `Data::StartFresh(part)` (after its confirmation) and `Data::SettingsChoice { keep }`.

**A failed save** is answered with `SaveFailed` at the first failure; the disk thread retries by itself (S5) and answers
`Written` when it works. It sends `SaveFailed` again only when the cause changes.

**Start fresh** is one effect: `Disk::SetAside(part)` makes the copy, then writes the defaults (for `Account`: deletes
`account.json`, which exists only while signed in), then answers `DiskEvent::SetAside(part, name)` and
`DiskEvent::Loaded(part, value)`. If the copy or the write fails it answers `SetAsideFailed` and the part stays `Failed`.

The **failure reasons** of a load are exactly: `Link`, `NoFolder`, `TooLarge`, `Busy`, `NoRights`, `Damaged` (also a newer
format and a seal that does not open), `Waiting` (chats only) and `NoKey`. **`SaveError`** is exactly: `Link`, `Changed`, `Seal`,
`DiskFull`, `NoRights`, `Busy`, `TooLarge`, `Other(operating system number)`.

**Events the disk thread raises by itself:** `DiskEvent::FileChanged(part)` when a write finds the file changed by someone else
(S5, step 5), `DiskEvent::PermitChanged(state)` (also for the first state of a `Same` start) and `DiskEvent::KindDecided`
(`first-start.md`).

For `Codes`, `Loaded(Codes)` and `LoadFailed(Codes, reason)` name the set-aside copies of `totp.json` that exist. A
`Disk::Save(Codes)` that first made a copy answers `SetAside(Codes, name)` before `Written`. A failed save of `Codes` is
answered with `SaveFailed` and is neither retried nor kept in memory (TLB-020, TLB-021).

**Effects to the logger:** `Log::Error(area, code, cause)` and `Log::Diag(area, what, number)`, where `area`, `what` and `cause`
are `&'static str` (S9).

**Other inputs:** the clock and random bytes, given to the core as in `architecture.md` 3.4; the environment variables of S1 and S2.

## Steps

### S1. Find the data folder

1. Place: as `formats-files.md` 2. `XDG_CONFIG_HOME` counts only if it is an absolute path. A developer build first reads
   `HOLM_DATA`: a non-empty absolute path is the data folder. A release build never reads `HOLM_DATA`, `HOLM_DEV_TOP`,
   `HOLM_DEV_LAN`, `HOLM_DEV_WEATHER`, `HOLM_DEV_STREAM`, `HOLM_DEV_CALL`, `HOLM_DEV_RELAY`, `HOLM_DEV_NTFY`,
   `HOLM_DEV_ACCOUNT` or `HOLM_DEV_TRANSIT` (SET-028); a value a developer build cannot use
   (not a number, not absolute) is ignored. `HOLM_DEV_TOP` moves the notch window down by that many device-independent pixels;
   it may be negative. Which build is which is a compile-time switch of the
   program crate (`crates.md`). Of the developer switches the new Holm builds `HOLM_DATA`, `HOLM_DEV_TOP`, the four dev
   addresses of `dialler.md` (`HOLM_DEV_RELAY`, `HOLM_DEV_NTFY`, `HOLM_DEV_ACCOUNT`, `HOLM_DEV_TRANSIT`), and
   `HOLM_DEV_STREAM` and `HOLM_DEV_CALL` only if CAL-028 is kept (`open-decisions.md`, SET-028 answer (a)).
2. Two entries are checked without following links: the data folder itself and `settings.json` in it. If one of them is a link
   (also one that points nowhere), Holm does not use the folder. The folders above the data folder may be links and are followed. It runs on defaults in memory with
   every part `Failed(Link)`, creates nothing behind the link, changes no rights there, and shows the message of S6 that names
   the path that is a link and says that nothing will be saved.
3. Missing folders are created; on Linux also `~/.config`, each new folder 0700 at creation. A folder that cannot be created or
   opened gives every part `Failed(NoFolder)`, and the message names the folder. There is never a fallback to a folder relative
   to the working directory.
4. The lock and the wake-up signal are taken now (`formats-files.md` 11; owned by `first-start.md`), except after step 2
   (`first-start.md` P1). While the data folder itself is a link or unusable, no log is written.
5. Linux only: the data folder is set to 0700 through its open handle. Each **direct** entry that is not a link is set to 0600
   (file) or 0700 (folder), through a handle opened with `O_NOFOLLOW`; subfolders are not entered. Windows changes no rights. Only the Holm that has
   the lock, or is `Alone` on a file system without locks (`first-start.md`), tightens these rights; a second start changes
   nothing.

### S2. Who may write at all

1. The disk thread is the only writer in the data folder; the logger writes only its four log names (S9).
2. `save` needs `&WritePermit`, `&Loaded<P>` and the change (`architecture.md` 7.2). A part that is `Failed` has no `Loaded`
   value, so nothing can be written for it, synced from it or sent because of it.
   **The permit is needed for every other write, replace, move and delete in the data folder**: the old files, `secret.key`,
   `holm3.json`, `sync.journal` and its repeat at a start, design imports, `gifs/`, `Later/`, set-aside copies and *Start fresh...*.
   Until it is `Open` these wait in memory. It is not needed for the logs, the lock and the socket, creating the folders and the
   rights of S1, the temporary folders of S8, the take-over backup, and the Store take-over into a folder without data files,
   with its helper file `store-take.pending` (`first-start.md` P2).
3. **Self-test** (`HOLM_SELFTEST=<folder>`, every build): no permit is ever made. The pictures use made-up data from the
   self-test's own fixture, never the user's files. No `Disk::Save` reaches the disk, the account is not contacted, and "start at
   sign-in" is not changed (SET-004). The self-test writes only into its own folder.
4. **Tests:** every test that touches files gets its own temporary data folder. `holm-data` never finds a folder by itself:
   it gets the path from its caller. The one function that finds the real data folder is in the program crate `holm`; in that
   crate's unit tests (`cfg(test)`) it panics. A test that starts the built program uses a developer build with `HOLM_DATA` set.
   An inbox server on this computer (`localhost`, `127.0.0.0/8`, `::1`) is refused (S12) unless the caller of the address check
   says it is allowed; only test code says so, the program crate never does (SET-029). The self-test's logs (S9) go into its
   own folder too.

### S3. Read the parts

Order (`architecture.md` 3.7): `settings.json` first, the main thread waits for its first try (not for retries); then, in parallel, chats, `holm3.json`,
account, codes, trophies. Designs are not read at every start: they are read before `Started` when the saved `Design` starts
with `custom-`, and otherwise at `Disk::Load(Designs)` when the Design page is first shown (`look.md`). `Loaded(Designs)`
carries (file name, decoded text) pairs; the disk thread parses nothing. The `Settings` part is read before the core gets its
first event; the result travels in `System::Started`, and no `DiskEvent::Loaded(Settings)` follows. Every read follows these
steps:

1. Open without following links. The file is opened once; size and type are checked on the open handle, not by path.
2. Missing file: a new user's missing file is a good read of "nothing" (`Loaded` with defaults). `settings.json` missing but
   `chats.json` or `secret.key` present still counts as "nothing" for settings (2.10.1 can have this state).
3. Size over the limit of *Limits*: `Failed(TooLarge)`, before any byte is held in memory.
4. A passing error (sharing violation, `EAGAIN`, `EINTR`, the system's error for a network folder that is gone, and every
   other read error not named here): `Failed(Busy)`; tried again
   after 1, 5 and 30 s, then every 5 minutes, until it works (`architecture.md` 7.5). Missing rights: `Failed(NoRights)`, tried on
   the same schedule, because rights can come back. Neither is ever "nothing". Holm sets no time limit of its
   own on a read: it waits until the system answers.
5. JSON by the strict reader of `formats-basics.md` 5, keeping each member's raw text in order (`architecture.md` 7.3). A byte
   order mark is skipped. Comments, a trailing comma, an empty file and the document `null` make the file `Failed(Damaged)`.
6. This step is for `settings.json`. In `account.json`, `totp.json` and `achievements.json` a wrong type anywhere is
   `Failed(Damaged)` (`formats-files.md` 7 to 9); for `chats.json` see `chat.md` B1.
   **One member of a wrong type** (for example `"Animations":"yes"` or `"Animations":null`): that member takes its default and
   is marked "defaulted on read". A defaulted member is not a change by the user: the account sync never sends it as a change (ACC-009); only where the
   account has no value for the name, it fills the section with stamp 0 (`account-sync.md` M1.5). And
   the first save keeps the member's old raw text instead of writing the default (`architecture.md` 7.3, step 3), so the file
   keeps it for old Holm. Before the first save the original file gets a set-aside copy (S6, naming), unless a set-aside copy
   with the same bytes exists; if the copy cannot be made, nothing is saved and the save is retried as a failed one. `null` for a list is an empty
   list and is not a wrong type. If a wrong type is anywhere inside `Friends`, `FriendsKey`, `FriendsTopic`, `BlockedKeys`,
   `NoteText`, `ReminderList` or `SendQueue` (also one member of one card or item), the part `Settings`, and with it `Identity`,
   is `Failed(Damaged)` (SET-002). A wrong type inside any other list, requests and invites included, defaults that whole member
   as above. Members missing or `null` inside list items are read as in
   `formats-files.md` 5.9; that is not a wrong type. `Shelf`: an item that is not a text is left out, a
   `Shelf` that is not a list is empty, and the set-aside copy keeps the old paths (TLA-031).
7. **Old names** (SET-005): `TeamsMessages` is *Messages*, `AirDrop` is *Beam*, and both stay the names in the file. `Scale`
   fills `CollapsedScale` and `ExpandedScale` where they are missing, wherever it stands, `null` counting as 1. The next save
   writes both sizes (S5, step 1) and leaves `Scale` out; it is never written (`formats-files.md` 5.5). `InstrumentLook` true selects the design `instrument` while `Design` is empty; its stored
   value is kept. `Design` is written once at a take-over (DSN-003, `first-start.md` P2, step 9). The member `Verity` is an unknown member. A tool `phone` in `HomeTools` or `HomeHiddenTools` is dropped from the
   value in memory; the next save that writes that list writes it without `phone`.
8. **Values made safe on use** (SET-019), never by rewriting the file: `CollapsedScale` and `ExpandedScale` 0.7 to 1.5;
   `ExpandedWidth` 420 to 820, with 0, negative, infinite or not a number giving 520; `BounceLevel` 0 to 1.5; `NotchPosition` 0
   to 1, else centred; a `HotKeyCombo` that the rules of OVL-039 refuse gives `Ctrl+H`; an unknown `Design` gives Classic and keeps
   the choice (DSN-003); an unknown `Monitor` the main display; an unknown `SearchEngine` Google; an unknown `Language`, or a system
   language Holm does not have, English; a known one such as `de` is used (SET-027). The start page lists are made whole as SET-019 says (unknown names dropped,
   doubles counted once, missing ones at their usual place); the usual order is saved as empty lists. The clamped value is used;
   the stored text stays until the user changes the setting.
9. **Tidying the friends part** (SET-015) runs only when the part is `Loaded` and the permit is `Open`. The core does this tidying and saves the part (the disk thread's `FirstTidy` works on
   files only, `first-start.md` P2, step 9): an unsafe or local
   `FriendsServer` replaced by Holm's relay (`FriendsServer` becomes `null` and `FriendsRelay` true); `BlockedKeys` once each, invalid keys dropped; friend cards without a key, doubled
   cards (the later one stays) and the user's own card dropped, a card with an invalid key kept as it is; the 32 newest received
   requests kept; invites more than 24 h past their expiry and incoming requests more than 2 days and own requests more than 11 days after
   their `Sent` dropped (FRD-005); `FriendsSeen` and `FriendsSeenTimes` paired, missing times set to now,
   surplus times cut, empty ids and ids over 256 characters dropped, times of 0 or in the future set to now, doubled ids
   dropped, ids older than 7 days and 10 minutes dropped, the newest 20,000 kept. If anything changed, the part is saved.
10. **Chats** (SET-016): as `formats-files.md` 6.3. A sealed file without a storage key (no identity yet, or the identity is
    `Failed`) is `Failed(Waiting)`: kept untouched, and opened again as soon as the identity is `Loaded`; what arrived meanwhile
    is merged in. On a wrong tag the keys of the `settings.json` set-aside copies are tried first, as
    `crypto.md` D.3, step 4 says (an identity change that was cut off). If none opens the file, and for bad Base64 or invalid
    JSON: `Failed(Damaged)`. A plain file is read; with an identity it is
    sealed at the first save after the permit (`architecture.md` 4.4, step 7). Missing or `null` lists are empty.
11. **Account, codes, trophies** (SET-017): as `formats-files.md` 7, 8 and 9. Codes: one invalid entry is not shown but kept
    in memory and written back unchanged. Trophies: counters are signed 64-bit; a `StreakDay` that is not a Gregorian
    `yyyy-MM-dd` is kept as its raw text and the streak counts as broken, and neither the file nor the counters are damaged by it.
12. **Designs** (SET-026): as `formats-files.md` 10.1: every `.json` name in `designs/`, sorted ordinal ignoring case, at most
    128 names looked at, links and files over 64 KiB skipped and left untouched, at most 64 good designs kept. A design of 2.10.1
    looks as before. A designs folder that is busy raises no message: the built-in design shows. The chosen design
    missing: Classic shows, `Design` keeps its value, the Design page says so.
13. **`holm3.json`**: as S8. Damaged, over its limit, or a `Format` higher than this version knows: begun anew in memory
    without a message (`architecture.md` 7.5); the old file is set aside under a new name before the first write of the new one.
    Every other failure (busy, no rights, link) is not begun anew: the part stays `Failed`, nothing that needs it is acted on or
    sent, and the settings text of S6 shows with its path. Busy and no rights are retried as in step 4, a link at *Try again*
    and at the next start.
14. **Read again.** A part is read again after it was `Failed`, after `FileChanged`, after the lock was taken late and after a
    Store take-over (`first-start.md` P1, step 5 and P2, step 2). The result is the file's content **with every change not yet
    answered with `Written` applied again**: chats are merged by message id; codes added are appended and codes deleted are
    removed; counters are added and set values replaced (`hub.md` S8.1); for the account a sign-in or sign-out the user made
    meanwhile wins; `holm3.json` takes the core's value for each member the core changed. No change is dropped.
    The **collections in `settings.json`** are merged entry by entry, never replaced whole. For each one with an unwritten
    change the core keeps its value as last loaded or written (after a failed first load: empty). Entries that are in memory
    and not in that value are added to the file's list; entries in that value and no longer in memory are removed from it;
    entries whose content changed replace the file's entry of the same key; all other entries of the file stay, in the
    file's order, new ones at the end. Keys: `Friends` by `Key`; `FriendInvites` by `Code`; `PendingFriendRequests` and
    `IncomingFriendRequests` by `RequestId`; `ReminderList` and `SendQueue` by `Id`; `FriendsSeen` by the id, with its time
    in `FriendsSeenTimes`; `ReadToasts`, `BlockedKeys`, `Shelf`, `MutedApps`, `QuietVips` and `RecentGifs` by the whole entry.
15. **The settings question** (`architecture.md` 7.5). It covers each setting, not the collections of step 14 (the note and
    the ordered lists such as `HomeSections` are settings), that the user changed in memory and whose value in the file,
    as read by step 14, is different from the one in memory. All other members take the rule of step 14 without asking. The
    Holm window shows, on the General page (`hub.md`, *Data lines*), one row per such setting: its name, the value in the file,
    the value in use, and the choice *Use the file* (preselected) or *Keep my change*, with one button *Apply*
    (`Data::SettingsChoice { keep: list of member names }`; view `settings_conflict`: the list of rows). The card of S6 points
    there, once. Until *Apply*, the value in memory stays in use, the file keeps its own value for these members, the account
    sync does not send them, and every other setting is saved as usual. If Holm ends unanswered, it first makes a set-aside
    copy of `settings.json` and then writes the values in use, so both are kept.

### S4. When a save is due

1. Each change in the core produces at most one `Disk::Save` per part. The disk thread keeps one pending value per part; a newer
   one replaces the older (the core always sends the part's complete value, so nothing is lost by replacing it). `Settings` and
   `Identity` share `settings.json`: `Save(Identity)` carries only `FriendsKey` and `FriendsTopic`, `Save(Settings)` every other
   member, and one write of the file takes all that is pending; a part without a pending or loaded value keeps the file's text.
2. Waiting times (SET-003, `architecture.md` 7.1): `NoteText` at once (the 0.8 s after the last keystroke are the core's,
   `tools.md` A3); `FriendsSince`,
   `FriendsRelaySince`, `FriendsSeen` and `FriendsSeenTimes` 1.5 s; every other member of `settings.json` at once; `chats.json`
   0.75 s; `achievements.json` 5 s; `holm3.json` 1 s; `account.json`, `totp.json` at once. Each time runs from the
   first change that is not yet written; later changes do not restart it. A save that waits is written early when
   another save of the same file is due at once, when Beam (sharing) is switched off, and at `Disk::Flush`. A file with several
   pending changes is due at the earliest of their times. A change to `holm3.json` whose owner says "at once" (`LockWait`,
   `Partial`) is written at once, not after 1 s.
3. The core sends a list as a complete copy taken at the moment of the change, so a list that changes during the write is
   written at the next save, never half (SET-003).
4. A value that has no JSON form (not a number, infinite) is written as the member's default text and logged once; the other
   members are written as usual (SET-003). This is the only case where the file gets a value the user did not choose.
5. Nothing changed (S5, step 1): nothing is written. No timer writes a file for its own sake (the 4-minute rewrite of the own
   message id in 2.10.1 is not carried over; FRD-019 keeps that id in memory and writes it with the next real change).
6. A later `Disk::Save` of a file named in a queued `SaveTogether` is queued behind the whole order; it never replaces a value
   inside it.

### S5. One atomic write

As `architecture.md` 7.4 and `formats-files.md` 3, in this order:

1. Make the new text. JSON files: members whose value did not change (compared as values with the last raw text) keep their
   raw text and place. In `settings.json` every
   member of F1 is written (`formats-files.md` 5.8): one that the file lacks goes before the next F1 member that the file has, or
   before `Holm3`, with its value in memory. Changed members get text
   from the compact writer of `formats-basics.md` 3 with the encoder that file uses (default encoder for `settings.json`,
   `chats.json`, `totp.json`'s list, `achievements.json`, `holm3.json`, `sync.journal`; relaxed encoder for `account.json`).
   Unknown members stay. `settings.json` gets `Holm3` as its last member (`formats-files.md` 5.6). If the new text equals the
   last known text byte for byte: stop, report `Written`. For the sealed files `chats.json` and `totp.json` the plain content
   before sealing is compared. A text over the file's limit of *Limits* is not written: `SaveError::TooLarge`.
2. Refuse if the target or its folder is a link (`SaveError::Link`).
3. Create `<name>.<12 hex>.tmp` (6 random bytes from `holm-crypto`, lower case) in the same folder, new, never opened if it exists, private from the
   first byte: 0600 on Linux, the folder's rights on Windows.
4. Write all bytes, UTF-8 without byte order mark, then force them to the disk (`sync_all`). For a sealed `chats.json` the
   helper file is read again and opened with the new key before the rename.
5. Look at the target: if its size, change time or, when those agree, its SHA-256 differ from what was last read or written,
   somebody else wrote it (a file that was
   only touched is read again, which changes nothing). A missing target does not count: the write goes on. Otherwise delete the
   helper file, raise `DiskEvent::FileChanged`, read the file again (S3) and stop with `SaveError::Changed`. The core merges as
   in S3, steps 14 and 15, and saves again.
6. Replace. Windows: `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`; a sharing violation or access denied
   is tried again every 100 ms for 2 s (a virus scanner holding the file). Linux: `rename`, then `fsync` of the folder.
   `holm-data` calls no Windows function itself: the program hands it this replacing rename (`crates.md` E1 rule 5); Linux and
   tests use `std::fs::rename`.
7. Remember the new text, size, time and SHA-256. Report `Written`. On any error the helper file is deleted and the old file is
   untouched.

**Helper files from an earlier run** (SET-032) are deleted once per start, after the permit is `Open`, by exact pattern only:
`<name>.<12 hex>.tmp` in the data folder, `designs/` and `gifs/`; `achievements.json.tmp`; `.secret-<16 hex>.tmp`;
`holm3.json.<12 hex>.tmp` is covered by the first pattern; in the Linux autostart folder only `holm.desktop.<12 hex>.tmp`. Hex is
`0-9a-f` in either case. A name that does not match exactly is never touched. Helper files are never read as data.

**Files that belong together** are written in the order of `architecture.md` 7.7, through `Disk::SaveTogether`.
A `SaveTogether` order may begin with set-aside copies (names of S6 rule 5), each forced to the disk, read again and compared
byte for byte; the following writes run only if all of them succeed (`crypto.md` A.7).
`sync.journal` is laid down in S8.

### S6. A part that cannot be read (SET-033)

One rule for every part:

1. The original file stays where it is, byte for byte. Nothing is written over it, nothing is synced from the gap, nothing is
   sent to friends because of the gap.
2. The other parts go on working.
3. The user is told once per part and cause, in the notch as a card (`CardKind::SaveFailed` of `notch-cards.md`, also for a
   failed load: the id is the part's place in the list of *State*, `waits` true, buttons those of rule 4 and *Close*, which
   sends `CardDone`; the card also goes when the cause is gone) and as a line on the Holm
   window's page of that part that stays until the cause is gone (`architecture.md` 9.2). Retries do not repeat the card.
4. *Try again* reads the file again at once. *Start fresh...* (needs a click every time) is offered for `Settings`,
   `Account` and `Trophies` when the reason is `Damaged`, `TooLarge` or `NoKey`, for `Chats` when it is `TooLarge`, and only
   while the permit is `Open`. A click first asks "Start fresh? Holm keeps a copy of the old file." with *Start fresh* and
   *Cancel*. It is not
   offered for `Link`, `NoFolder`, a passing cause or `Waiting`; `Identity` has its own question (rule 7). It first makes a
   set-aside copy; only if that copy is complete, forced to the disk and equal byte for byte are the defaults written over the
   original at once (S5) and the part is `Loaded`. If the copy cannot be made, the part stays `Failed` and the user is told why.
   While `Settings` is `Failed`, no part is saved (`first-start.md` P2). The one exception is the `account.json` save with an
   empty sync memory that goes before `Disk::SetAside` of `settings.json`.
   *Start fresh...* is offered only while the write permit is `Open`; before that only *Try again*. For `settings.json` while
   signed in to an account, the core first saves `account.json` with an empty sync memory and sends `Disk::SetAside` only after
   `Written`; while `account.json` is locked, *Start fresh...* for settings is not offered (`account-sync.md` S2).
   **Two parts need no button.** `Chats` that are `Damaged` (SET-016): as soon as the permit is `Open` the core sends
   `Disk::SetAside(Chats)` by itself; the file is copied under a new name, an empty history is begun and the messages waiting
   in memory are merged into it. **Codes (TLB-021):** the first change the user makes does the same copy first and is then
   written; this holds for `Damaged` and `TooLarge`, with every other reason changes are refused. If a copy cannot be made,
   nothing is written over the file.
5. **Naming of set-aside copies:** `<file name>.unreadable-<yyyyMMdd-HHmmss>` in UTC, and if that name exists, `-2`, `-3` and
   so on after it. For `totp.json` the first copy is named `totp.json.unreadable` if that name is free (TLB-021). A set-aside copy is created new (never overwrites), private, and is never deleted by Holm. Copies 2.10.1 made
   (`formats-files.md` 10.6) are kept as they are. A set-aside copy is always made by copying, never by moving.
6. Proposed texts (conflict 1), with *Try again* and, where rule 4 offers it, *Start fresh...*. A busy `holm3.json` shows the
   settings text with its own path (nothing is sent before it is read, `architecture.md` 3.7):

| Part and cause | Text |
| --- | --- |
| Settings, any `Failed` | "Holm can't read its settings file. Nothing is saved until this is solved." + the path |
| Data folder or `settings.json` is a link | "Holm's data folder is a link, so Holm won't save anything." + the path that is a link |
| Data folder cannot be made or used | "Holm can't use its data folder." + the path |
| Identity cannot be opened | "Your friends and chats can't be opened on this computer right now." |
| Chats | "Holm can't read your chats. The old file is kept." |
| Account | "Holm can't read your sign-in." (instead of showing "signed out") |
| Codes | "Your authenticator codes couldn't be unlocked." while the file is in place; "kept aside" with the file's name only after the copy (TLB-021, `tools-outside.md`) |
| Trophies | "Holm can't read your trophies. The file is kept." |
| A save keeps failing | "Holm couldn't save your changes. It keeps trying." + the reason: `DiskFull` "disk full", `NoRights` "no rights", `Busy` "the file is in use", `Link` "the file is a link", `Other` "error <number>" |
| A save is too large | "Holm couldn't save your changes. The file got too big." (not retried by the timer; the next change tries again) |

7. **Identity** (SET-014): `FriendsKey` or `FriendsTopic` present but the seal does not open, only one of the two present, or
   (Linux, `NoKey`) neither present while other sealed data exists without `secret.key` (S7):
   `Identity` is `Failed`, `Chats` stays untouched (S3, step 10), no new identity is made, and opening *Add a friend* asks
   instead of making one. A new identity is made only after the user agrees to a question that says every friend must add the
   user again and the old chats stay closed; even then the old sealed values are kept: the set-aside copy of `settings.json` made
   before that save holds them. If the user is signed in, the account's identity is tried first (CRY-004, ACC-016; owned by
   `account-sync.md`). A passing failure (S3, step 4) is tried again, not remembered for the run.

### S7. Sealing (SET-013)

1. Sealing is done only through `holm-crypto` with the purposes and the layout of `formats-files.md` 4; there is no
   cryptography in `holm-data`.
2. A value that must be sealed (`FriendsKey`, `RefreshToken`, `DataKey`, the list of `totp.json`) is never written in plain
   text. If sealing fails, the change is refused with `SaveError::Seal`, the old file stays, and the user is told.
3. Linux, `secret.key`: accepted only as `formats-files.md` 4.3 says. A refused key file is never replaced and never changed.
   A new key is created only when there is no `secret.key` **and** no sealed value anywhere in the data folder (`FriendsKey`,
   `account.json`'s two values, `totp.json`; only the live files count, not set-aside copies or backups, and an `account.json` or
   `totp.json` that exists but cannot be read counts as sealed). If sealed data exists without the key, the parts that need it are `Failed(NoKey)`,
   the user is told, and a new key is made only after the user agrees (`open-decisions.md`, SET-013). The one way to agree is
   *Make a new identity...* and its confirmation (`crypto.md` A.4 and A.7, step 1), offered on *Add a friend* also when only
   the codes or the sign-in are sealed. Afterwards the old sealed values do not open: `Account` and `Codes` are
   `Failed(Damaged)` and follow S6, rule 4. Opening never creates a
   key. Several processes creating the key at once end with one key and no helper file (`formats-files.md` 4.3, `link(2)`).
4. Not sealed, and readable to the user's own programs: friend list, notes, reminders, invite codes, `GifSearchKey`.

### S8. The other entries

**Private temporary folders** (SET-020): as `formats-files.md` 10.4. The path is built anew at each use. A link, a file or a
folder of another user in place of any level is not used; on Linux the data folder's `tmp/<purpose>` is used instead. Screenshots
there are deleted after two days unless they are on the shelf. The purpose `handy` is used only if TLB-015 keeps the download
(answer 21a). If the data folder itself is a
link, its `tmp/` is never used (`formats-files.md` 10.4): without a usable runtime folder the purpose has no folder and the
action that needs it fails. Left-overs of older versions directly in `%TEMP%` are UPD-035's.

**`Later/`** (SET-021): as `formats-files.md` 10.3. Only ids of 32 hex digits are followed, never a link. A folder whose name is exactly 32 hex digits and that no
`SendQueue` entry names is deleted at start (every other folder stays, BEA-031), and only after `Settings` is `Loaded` and the permit is `Open`. Files an older version
left in the temporary folder `Later` are moved into `Later/<id>/` once, the queue entry is changed to the new path, and the user's
own files (paths outside Holm's folders) are never moved. The queue of 2.10.1 is then sent as `transfer.md` says (SET-021).

**`designs/`** (SET-026): an import writes `designs/custom-<slug>.json` by S5 with the user's text byte for byte, at most 64 KiB.
Whether a second import of the same id asks first is DSN-007's.

**`gifs/`**: names as `formats-files.md` 10.2, at most 150 files, each GIF at most 10 MiB before sealing. The new Holm writes
each file as `HMG1` + LF (`48 4d 47 31 0a`) followed by nonce (12), tag (16) and ciphertext of the GIF bytes, with the key and
with the file's name as associated data as `crypto.md` D.4 says. A file that does not start with `HMG1` + LF is read as a plain
GIF, as 2.10.1 wrote it. A file that cannot be opened is deleted and fetched again; it is only a cache. Without an identity
nothing is cached.

**`holm3.json`**: one JSON object, default encoder, written by S5 one second after a change, never synced, protected like
`settings.json` (0600). Members in this order; every member is written, also when empty. A time is signed 64-bit Unix
milliseconds. A time that records when something happened and lies in the future counts as now; the deadlines
(`Timer.EndsAt`, `LockWait.Until`, `RelayQuietUntil`, `RelayPauses.Until`) lie in the future by design and are bounded by
their owning documents. Keys are P-256 key texts (`formats-identity.md`). The meaning of each value
belongs to the document named in the last column; this table is the complete list of members:

| Member | Type | Holds | Default | Meaning owned by |
| --- | --- | --- | --- | --- |
| `Format` | whole number | 1 | 1 | this document |
| `WrittenBy` | text | the version that wrote it, `MAJOR.MINOR.PATCH` | | this document |
| `Waiting` | list of {`Chat` text, `Id` text} | ids of messages that wait to be sent (CHT-006, CHT-037) | [] | `chat.md` |
| `Unheard` | list of {`Inbox` text, `Kind` text, `Count` whole number, `Sent` list of times} | notes sent to a person since they were last heard from, per pace class, and the times of the last posts (at most the bucket size) (CHT-037) | [] | `chat.md`, `friends.md` (class `card`) |
| `Owed` | list of {`Kind` text, `To` key text or null, `Chat` text or null, `Item` text or null, `Since` time, and for `group-left` only `Inbox` text and `Server` text or null} | what still has to go out (CHT-010, CHT-011, CHT-013, CHT-015, CHT-016, CHT-018, CHT-038, FRD-010, FRD-020, FRD-031). `Kind` is one of `edit`, `reaction`, `group-message`, `group-list`, `group-left`, `own-copy`, `profile`, `inbox-move`; `To` null means the user's own computers. `Item` is read as the owning document says | [] | `chat.md`, `friends.md` |
| `Partial` | list of {`Folder` text, `Token` 12 lower-case hex, `Since` time} | receives and phone links that may have left helper files (BEA-031) | [] | `transfer.md` |
| `Declined` | list of {`Send` 32 hex, `Friend` key text} | waiting files a friend declined (BEA-019, CHT-035) | [] | `transfer.md` |
| `Pace` | list of {`Inbox` text, `Kind` text (one of `chat`, `offer`, `profile`, `stranger`, `answer`, `presence`, `hello`; `relay.md`, *Pacing table*), `Sent` list of times} | what was sent when, last 24 h (FRD-031, BEA-026, CAL-031, CHT-034, CHT-037) | [] | `relay.md` |
| `LastNo` | list of {`Friend` key text, `Kind` text (always `offer`), `At` time, `Step` whole number} | the last "no" of a friend and its step | [] | `relay.md` |
| `RelayQuietUntil` | time or null | until when the relay wants to be left alone, also after its 401 (SRV-027) | null | `relay.md` |
| `AddedYou` | list of {`Card` friend card as `formats-files.md` 5.3, `At` time}, at most 32 | "added you" offers nobody answered (FRD-006) | [] | `friends.md` |
| `BlockedNames` | object: key text → name | names beside `BlockedKeys` (FRD-023) | {} | `friends.md` |
| `Timer` | null or {`Length` ms, `EndsAt` time or null, `Rest` ms or null} | the running (`EndsAt`) or paused (`Rest`) timer (TLA-004) | null | `tools.md` |
| `LockWait` | {`Until` time, `Tries` whole number} | the settings lock's wait (HUB-010, SET-012) | {0, 0} | `hub.md` |
| `Answers` | object: name → {`Yes` bool, `At` time} | answers for this computer; names `ai-usage`, `handy`, `all-notifications` (AI-001, ACC-025, TLB-014); `all-notifications` with `Yes: false`: the synced switch *All notifications* waits for a click here | {} | `ai-usage.md`, `tools-outside.md`, `notifications.md` |
| `GifAutoLoad` | bool | the switch "Load GIFs by themselves" (CHT-022) | true | `chat.md` |
| `AccountDeletion` | null or {`Uid` text, `Since` time} | a deletion of the account under way (ACC-007) | null | `account-sync.md` |
| `SignOutLeft` | null or {`Sha256` 64 lower-case hex} | a sign-out that could not delete `account.json` (ACC-006) | null | `account-sync.md` |
| `SyncStamps` | object: key text → time | when something the account keeps was changed here and not yet synced (ACC-011 to ACC-015); keys `setting:<account name>`, `profile`, `friend-added:<key>`, `friend-removed:<key>`, `friend-card:<key>` | {} | `account-sync.md` |
| `Former` | list of {`Key` text, `Name` text} | names of former friends whose conversation is kept (CHT-017) | [] | `chat.md` |
| `RelayPauses` | list of {`Scope` text (`topic:<topic>`, `new`, `all`, `follow`), `Until` time} | pauses the relay asked for (429), so a restart does not end them | [] | `relay.md` |
| `RelayCutOffTry` | time or null | set while the relay has cut this computer off: when an opening was last tried, so a restart does not try again within the hour (SRV-012) | null | `relay.md` |
| `InboxMove` | null or {`At` time, `HideInvites` bool} | the announcement of FRD-010 is queued | null | `friends.md` |
| `MotionChosen` | bool | the user of this computer has changed the `Animations` switch (OVL-019) | false | `motion.md` |

Reading `holm3.json`: strict reader; a member of a wrong type takes its default without a message; an unknown member is kept
at every save (a newer version of the same `Format` may add one). Nothing in it is acted on before `Settings` is `Loaded`. When
the loaded `settings.json` then has no `Holm3` member (an old Holm wrote last), the core applies the last column of the table in `architecture.md` 7.1 before it uses anything: `Waiting` and `Timer`
are dropped, `LockWait.Until` is cut to at most 300 s from now, `BlockedNames` loses names whose key is not in `BlockedKeys`,
`AddedYou` loses people who are friends or blocked, `Declined` keeps only sends still in `SendQueue`, `AccountDeletion` counts only
for the same `Uid`, `SignOutLeft` only while `account.json` still has that SHA-256, `SyncStamps` is emptied. `Unheard` is kept. Deleting `holm3.json` leaves a working Holm.

**`sync.journal`** (`architecture.md` 7.7): one JSON object, default encoder, written by S5 before the pair. Members in this order:
`Format` (1), `At` (time), `AccountBefore` and `AccountAfter` (SHA-256 of `account.json` before and after, 64 lower-case hex, or
null if the file is missing), `Old` and `New` (objects: `settings.json` member name → raw JSON text of the value before and after,
every member the sync changes, `Friends` and the four `Profile...` members included), `Account` (text: the complete new `account.json`). At a start the disk thread deals with the journal while it reads, before the core gets
`Settings` or `Account`: it reads both files, applies the rules below to the values in memory, and hands those on. The files
are written and the journal is removed once the permit is `Open` (S2); until then the journal stays, and repeating it at
another start gives the same result. While `settings.json` or `account.json` is busy or has no rights and a journal exists,
both parts are `Failed(Busy)` or `Failed(NoRights)` and are retried together. A journal that does not read is removed. One
whose `AccountBefore` and `AccountAfter` both differ from the current `account.json` is removed. Otherwise the two writes are
repeated, keeping any member whose current value differs from both its `Old` and `New` text (for `Friends` in that case the
entries in `New` and not in `Old`, by key, are added to the current list and those in `Old` and not in `New` are removed), and
then the journal is removed.

**Backup** (`architecture.md` 4.4, owned by `first-start.md`): the folder holds copies of the data files with their relative paths,
plus `contents.txt`: one line per file, LF, `<64 lower-case hex SHA-256> <size in bytes> <relative path with />`, sorted by path
ordinal. Included: `settings.json`, `chats.json`, `account.json`, `totp.json`, `achievements.json`, `secret.key`, `designs/`,
`Later/`, and the set-aside copies of S6 and of 2.10.1. Not included: logs, `tmp/`, `gifs/`, the lock and the socket, helper
files. Every file and folder in it is private.

### S9. Logs (SET-022, OVL-048)

1. `error.log` is always written; `diag.log` only with `--diag` or a file `diag.on` in the data folder (its content is not read).
2. A line: local time `yyyy-MM-dd HH:mm:ss` in the Gregorian calendar, one blank, the area, one blank, the error code or `-`,
   one blank, the cause (for a `diag.log` line: `what`, one blank, the number); then CR LF on Windows, LF on Linux. UTF-8 without byte order mark, appended. The local time comes from a function the
   program hands in, made by the backend.
3. The log function takes only `&'static str`, whole numbers and `ErrorCode`. So no friend name, device name, file name, path,
   message text, note, code, password, key, inbox name or address with a query can reach a log. App names are `&'static str` from
   the fixed list of messengers and AI tools. An operating system error number is logged with `Log::Diag`.
4. One logger behind one lock; each line is one write call, so lines of several threads never mix.
5. Opened with `O_NOFOLLOW` and 0600 from the first byte on Linux; a link in place of a log is not written. Any failure of
   logging is ignored; Holm goes on.
6. When a line would take the file over 512 KiB, the file is renamed to `error.log.1` (or `diag.log.1`), replacing that one, and a
   new file is begun. So each log takes at most 1 MiB on disk.
7. `diag.log` gets: state changes of the notch and the parts, shortcut conflicts, permit changes, failed and repeated saves,
   worker deaths. Never content.

### S10. Error codes (SET-023)

`ErrorCode` in `holm-base` has exactly the nine codes of SET-023; they never change meaning. One function in `holm-wire` turns
the error of a transfer, stream or call into (code, reason), checking in this order, first match wins:

| Order | Error | Code | Reason (English; translated by text id) |
| --- | --- | --- | --- |
| 1 | cancelled by the user | none | "Cancelled" |
| 2 | no partner within the wait, the relay was reached | `HM-R02` | "the other side didn't come to the relay in time" |
| 3 | no data for 30 s after the partner had come | `HM-R03` | "the connection dropped" (conflict 3) |
| 4 | any failure while connecting to the relay (name lookup, time-out, refusal, unreachable, TLS) | `HM-R01` | "couldn't reach the relay (<system error name>)" |
| 5 | connection reset or aborted | `HM-R03` | "the connection was reset" |
| 6 | encryption check failed | `HM-C01` | "the encrypted data didn't check out" |
| 7 | data not understood | `HM-P01` | "unexpected data from the other side" |
| 8 | the other side closed the connection | `HM-R03` | "the connection was closed" |
| 9 | the friend's inbox answered with a status | `HM-I01` | "the inbox answered <number>" |
| 10 | the friend's inbox could not be reached | `HM-I01` | "couldn't reach their inbox" |
| 11 | another server answered with a status, or could not be reached | `HM-I01` | "the server answered <number>" / "couldn't reach the server" |
| 12 | no rights for a file on this computer | `HM-F01` | "no permission to write the file" |
| 13 | disk full (Windows `ERROR_DISK_FULL`, `ERROR_HANDLE_DISK_FULL`; Linux `ENOSPC`, `EDQUOT`) | `HM-F01` | "the disk is full" |
| 14 | screen could not be read | `HM-S01` | "the screen couldn't be captured" |
| 15 | any other input or output error of the connection | `HM-R03` | "the connection dropped" |
| 16 | anything else | `HM-X00` | the fixed short name of the error kind |

`<system error name>` is the name of the error kind of Rust's standard input and output errors (for example `TimedOut`); the
short name of row 16 is the name of the typed error's variant. The error kinds are typed (`architecture.md` 9.1), so the code never depends on the wording of a message. The line shown for
10 s is `Error <code> · <reason>`; where it shows is BEA-023, CAL-005 and CAL-023.

### S11. Dangerous files and links (SET-024)

One check in `holm-base`, used by every way a file arrives (Beam, phone, download, shelf, chat). `holm-base` does no input or
output: the caller reads the link state and the first 256 bytes and hands them in.

**A file is dangerous**, and gets only *Show in folder*, when any of these holds, checked in this order:

1. The **trimmed name** (the last path part without white space at both ends and without dots and spaces at the end) is empty.
2. The ending of the trimmed name (from its last `.`, ignoring case) is one of: `.exe .dll .bat .cmd .com .pif .scr .msi .msp
   .msix .appx .ps1 .psm1 .psd1 .ps2 .ps1xml .vbs .vbe .vb .js .jse .wsf .wsh .ws .wsc .hta .lnk .url .reg .inf .cpl .msc .chm
   .gadget .scf .settingcontent-ms .library-ms .application .jnlp .sct .shb .shs .appref-ms .psc1 .job .ins .isp .ocx .sys .drv
   .ahk .au3 .website .desktop .sh .bash .zsh .csh .ksh .fish .appimage .jar .py .pyw .pyc .rb .pl .pm .lua .tcl .php .phtml
   .command .app .apk .dmg .pkg .deb .rpm .run .bin .snap .flatpak .webloc .service .socket .timer .target .mount .automount
   .swap .path .iso .img .vhd .vhdx .docm .xlsm .pptm .dotm .xltm .potm .xlam .ppam .xll .wll .rdp .search-ms
   .searchconnector-ms .diagcab .theme .themepack .iqy .slk .appinstaller .msixbundle .appxbundle .msu .cab .wim .vsto .xbap
   .cdxml .xaml .ade .adp .mdb .mde .accdb .hlp .cer .crt .pfx .p12 .pyz .pyzw .mht .mhtml .svg`.
3. For a received file (Beam, phone, download, chat), or a file on the shelf (not a folder): it has no ending at all
   (TLA-030). Another local path is checked by rules 1, 2, 4 and 5.
4. It is a link (also a folder that is a link).
5. It is a regular file and its first 256 bytes (read without following links) start with `MZ`, `7F 45 4C 46`, or (macOS
   programs and Java classes) `FE ED FA CE`, `FE ED FA CF`, `CE FA ED FE`, `CF FA ED FE` or `CA FE BA BE`; or, after an optional
   `EF BB BF`, with `#!`; or, after leading blanks, tabs, line ends and whole `#` comment lines, with `[Desktop Entry]` compared
   ignoring ASCII case (256 bytes that end inside blanks or comments do not match). A regular file that cannot be read for this check is
   dangerous.

**A link or path opens** only if, after trimming, it is at most 4096 characters (an `https://` address: 8192), has no control character, does not start with
`-`, and is one of: an `https://` address of at most 8192 characters (TLB-027: a long web search opens) without white space and with a host; `ms-settings:` plus 1
to 64 of `a-z 0-9 -`; `whatsapp:`, `discord:`, `tg:` or `slack:` plus at most 200 of `A-Z a-z 0-9 / _ ? & = % . -`; or an
absolute local path (no `\\` or `//` start, no other scheme than a drive letter) to a file or folder that exists, is not a link
and is not dangerous by the rules above (rule 3 only as said there).

**A path to show in its folder** must be absolute, at most 4096 characters, without `"` or control characters, not start with `-`,
`\\` or `//`. **App ids**: Windows `[A-Za-z0-9][A-Za-z0-9._!-]{0,199}`, Linux `[A-Za-z0-9][A-Za-z0-9._@-]{0,127}`, both without
`..`. The system calls that open are the platform documents'.

### S12. Addresses from others (SET-025)

The rules are fixed here; `dialler.md` builds the connection that applies them.

1. A web cover named by a media player (Linux, `media.md`) must use `https`, carry no user name, and pass rule 2; it may
   hold `@`, `?` and `#`, as in 2.10.1. An address that comes from another person or service (GIF link, server in a friend card) is used only if it is 8 to
   2048 characters, has no white space or control character, contains no `@`, `?` or `#`, uses `https`, and its host is not
   `localhost`, has a dot if it is a name, and does not end in `.local`, `.localhost`, `.lan`, `.internal`, `.home`, `.test` or `.invalid`
   (ignoring case and a final dot). A host given as an address must be public by rule 2. A GIF link is checked after the link cleaning of
   `formats-notes.md`.
2. Before connecting, all addresses of the host are looked up; if any one is not public, nothing is connected. Not public: IPv4
   `0/8`, `10/8`, `100.64/10`, `127/8`, `169.254/16`, `172.16/12`, `192.0.0/24`, `192.0.2/24`, `192.168/16`, `198.18/15`,
   `198.51.100/24`, `203.0.113/24`, `224/3` and above; IPv6 everything outside `2000::/3`, and inside it `2001:db8::/32`,
   `2001::/32`, `2002::/16`; an IPv4-mapped IPv6 address is judged as IPv4. The connection goes to a checked address, never to a
   new lookup.
3. Updates come only from GitHub: at most 5 redirects, each to `github.com`, `api.github.com`, `githubusercontent.com` or one
   of its subdomains, only `https`, only the default port.
4. Every answer has a size limit set by the feature that asks. A declared length over the limit is refused before reading;
   without one the bytes are counted while reading; exactly the limit is accepted, one byte more is refused. Text lines: the CR
   of CR LF is removed, empty lines are kept, the last line needs no line end, a line over its limit fails.

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| S1 | data folder or `settings.json` is a link | S6 text with the path | everything behind the link, unchanged | at the next start |
| S1 | folder cannot be made or opened | S6 text with the path | nothing is written anywhere | every 10 minutes and at the next start (`first-start.md` P1, step 5) |
| S1 | lock cannot be taken for another reason than another Holm | the data folder message (SET-007, `first-start.md`) | | every 10 minutes and at the next start (`first-start.md` P1, step 5) |
| S3 | file busy or no rights | nothing at first; after the 30 s try still failing, the S6 text | the file; changes in memory | 1, 5, 30 s, then every 5 min |
| S3 | damaged, too large, unknown format, newer `Format` | S6 text with *Try again* and *Start fresh...* | the file, byte for byte | on *Try again*; on each start |
| S3 | chats damaged | the chats text of S6 | a set-aside copy, then an empty history | at the next start, while no copy could be made |
| S3 | one member of a wrong type | nothing | the file as a set-aside copy before the first save | |
| S3 | `holm3.json` damaged | nothing | set aside under a new name before the first write | |
| S5 | disk full, no rights, link | "Holm couldn't save your changes. It keeps trying." once, until it works | the old file; the change in memory | after 1, 5, 30 s, then every 5 min, and at the end |
| S5 | file changed by someone else | the settings question (S3, step 15) when values differ | both values until the user chose | after the merge |
| S5 | replace held by a virus scanner | nothing | the old file | every 100 ms for 2 s, then as disk full |
| S6 | set-aside copy cannot be made | "Holm couldn't keep a copy of the old file, so it didn't start fresh." | the original | on the next *Start fresh...* |
| S7 | sealing fails | "Holm couldn't protect this on your computer, so it wasn't saved." | the old file | when the user tries again |
| S7 | `secret.key` missing with sealed data, or refused | S6 text of the affected parts | the key file and all sealed data | on *Try again* |
| S8 | `sync.journal` cannot be written | nothing; the sync waits | both files unchanged | at the next sync |
| S9 | log cannot be written | nothing | | at the next line |
| Holm ends | queue not empty after 10 s | nothing | complete files only | the timer ends the process (OVL-052) |

A crash or kill at any point leaves each file complete, old or new (S5). Between two files the order of `architecture.md` 7.7
holds. Sleep or a clock jump only moves due times; due times use the monotonic clock. A second Holm cannot write (lock). An old
Holm on the same folder writes its own format; the next start of the new Holm sees no `Holm3` and takes over again.

### State table of a part

States: **Absent** (not read yet), **Loaded**, **Busy** (`Failed` with a passing cause: busy, no rights), **Bad** (`Failed`:
damaged, too large, link, no key, unknown format), **Waiting** (chats only: sealed, no key yet).

| Event | Absent | Loaded | Busy | Bad | Waiting |
| --- | --- | --- | --- | --- | --- |
| read gives content | Loaded | Loaded, merge (S3.14) | Loaded, merge | Loaded, merge, message gone | Loaded, merge |
| read gives no file | Loaded (defaults) | Loaded, memory kept; next save creates the file | Loaded, merge | Loaded, merge, message gone | Loaded (empty) |
| read: passing error | Busy, timer | stays Loaded (only a re-read after `FileChanged` can fail); next save retries | Busy, next step of the timer | stays Bad | stays Waiting |
| read: damaged | Bad, message | Bad, message; memory kept for the user's choice | Bad, message | stays Bad | Bad, message |
| identity becomes Loaded | as read | no change | no change | no change | read again |
| save asked | kept in memory | S5 | kept in memory, no write | kept in memory, no write (Codes, `Damaged` or `TooLarge`: copy, write, Loaded) | kept in memory, no write |
| save failed | cannot happen: no permit for Absent | stays Loaded, retry timer, message once (Codes: refused, no retry) | cannot happen | cannot happen | cannot happen |
| `FileChanged` | cannot happen | read again | read again | read again | read again |
| *Try again* | read | read (button not shown) | read now | read now | read now |
| *Start fresh...* | not offered | not offered | not offered | where S6 rule 4 offers it, and by itself for damaged chats: copy, defaults written, Loaded | not offered |
| Holm ends | nothing | flush | nothing written | nothing written | nothing written |

The permit's own states and their events (`Quiet`, `BackingUp`, `Open`) are `first-start.md`'s table; for this document only
"no permit means no write" counts.

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| `settings.json` read | 32 MiB (proposal) | 20,000 handled ids of up to 256 characters plus their times are at most about 6 MiB; friends with pictures, queue and reminders add little. Conflict 2 |
| `chats.json` read | 128 MiB (proposal) | 300 messages per conversation (`formats-files.md` 6.3) and texts up to the chat limit of `chat.md`; the memory budget of `architecture.md` 11.1 is the real bound. Conflict 2 |
| `account.json` | 16 MiB (proposal) | holds one copy of each synced setting value |
| `totp.json` | 4 MiB (proposal) | 500 entries of at most about 1,600 bytes (non-ASCII text is 6 bytes a unit), sealed and in Base64, is about 1.1 MiB |
| `achievements.json` | 1 MiB (proposal) | a few dozen counters and trophies |
| `holm3.json` | 8 MiB (proposal) | the 24-hour sending record is its largest member |
| `sync.journal` | 48 MiB (proposal) | `account.json` and the changed members, the friends list twice |
| one design | 64 KiB, 64 designs, 128 names looked at | SET-026, `formats-files.md` 10.1 |
| one GIF | 10 MiB, 150 files | CHT-023, `formats-files.md` 10.2 |
| handled ids | 20,000, 256 characters, 7 days 10 minutes | SET-015 |
| received requests | 32 | SET-015, FRD-005 |
| "added you" offers | 32 | FRD-006 |
| settings lock wait | 5, 10, 20, 40, 80, 160, 300 s from the 5th wrong try | SET-012 |
| save waits | inbox position 1.5 s, chats 0.75 s, trophies 5 s, `holm3.json` 1 s | SET-003, `architecture.md` 7.1 |
| read and save retries | 1, 5, 30 s, then every 5 min | `architecture.md` 7.5 |
| replace held by a scanner | every 100 ms for 2 s | `architecture.md` 7.4 |
| helper file name | 12 hex (6 random bytes); key helper 16 hex | `formats-files.md` 3 |
| log file | 512 KiB plus one older copy | `architecture.md` 9.3 (proposal), OVL-048 |
| bytes read for the danger check | 256 | S11 |
| link or path to open | 4096 characters; `https` 8192 | S11, TLB-027 |
| address from others | 8 to 2048 characters | S12 |
| update redirects | 5 | SET-025 |
| end of program | 10 s for the disk queue | OVL-052 |
| short-lived screenshots | 2 days, longer while on the shelf | SET-020 |

## Windows and Linux

| Point | Windows | Linux |
| --- | --- | --- |
| data folder | `%APPDATA%\Holm`; no rights changed | `$XDG_CONFIG_HOME/Holm` or `~/.config/Holm`; 0700, direct entries 0600/0700 at each start |
| sealing | `CryptProtectData` for the current user | `secret.key` with AES-256-GCM (S7) |
| replace | `MoveFileExW` write-through, 2 s retry | `rename` plus `fsync` of the folder |
| private from the first byte | the folder's rights | created 0600 with `O_NOFOLLOW` |
| temporary folders | `%TEMP%\Holm\<purpose>` | `$XDG_RUNTIME_DIR/holm/<purpose>` or `<data folder>/tmp/<purpose>` |
| log line end | CR LF | LF |
| disk full | `ERROR_DISK_FULL`, `ERROR_HANDLE_DISK_FULL` | `ENOSPC`, `EDQUOT` |
| app ids | the Windows pattern of S11 | the Linux pattern of S11 |
| `ms-settings:` links | opened | refused by the platform (no such page) |
| Store data folder | SET-035, `first-start.md` | not present |

Nothing in this document is hidden on one system; the platform documents own the system calls.

## Tests

All tests run in a temporary data folder of their own (S2); none touches the real one.

| Acceptance line | Test | Needs a real system |
| --- | --- | --- |
| SET-001: 0644 `settings.json` becomes 0600, link target unchanged | unit test on a temporary folder | Linux file system |
| SET-001: no `~/.config`, the folder is made and the notch shows | start with a fake home | Linux |
| SET-001: data folder is a link, user told, files behind it byte-identical | start, quit, compare SHA-256 | both |
| SET-001: folder cannot be made, message names it | home without write rights | both |
| SET-002: locked 2 s, then the user's own data, nothing overwritten | hold the file with a sharing lock (Windows) or `chmod 000` (Linux), release | both |
| SET-002: locked for 10 minutes, signed in, file identical, nothing sent | scripted clock, account fake records no call | no |
| SET-002: damaged file, told, identical, nothing saved | fixture | no |
| SET-002: fresh settings twice, both damaged files exist | S6 naming | no |
| SET-002: unknown members, `"Friends": null`, `"Animations":"yes"`/`null` | fixtures; account fake shows no change for `Animations` | no |
| SET-003: disk full then freed | write through a fake file system that returns `ENOSPC` | no; once on a small real partition in CI |
| SET-003: note typed 1 s ago survives quit | `Disk::Flush` test | no |
| SET-003: friends and a switch changed on both sides | one pending value per part; `Save(Settings)` and `Save(Identity)` both reach the file | no |
| SET-004: self-test leaves every file and the sign-in entry identical | self-test run on a full fixture folder | both |
| SET-005: every `Scale`, `AirDrop`, `Verity`, `phone`, `InstrumentLook` line | fixtures of `formats-files.md` F4 and the chapter | no |
| SET-013: 2.10.1 seals open in the new Holm and back | `formats-files.md` 12, CI job *reference data* | both |
| SET-013: missing key with sealed data, no new key | fixture | Linux |
| SET-013: link or 31-byte key refused, unchanged | fixture | Linux |
| SET-013: 16 processes create one key | 16 child processes | Linux |
| SET-014: three lines | fake seal that fails, then works | no |
| SET-015: ids without times, doubled friend, `localhost` server | fixtures | no |
| SET-016: four lines (line 3: damaged twice, both copies exist after new messages are saved) | fixtures, sharing lock, kill during the identity change (`architecture.md` 7.7) | both for the kill |
| SET-017: five lines | fixtures, locks, counter 5,000,000,000 and `2569-12-21` | no |
| S3, steps 14 and 15: a change waiting while another program writes; the settings question answered both ways and left open at the end | scripted fake file system | no |
| S3, step 14: a reminder added on defaults, then the file readable: both lists' entries are there; S8: a journal left before the permit is `Open` | scripted fake file system | no |
| S11: a Mach-O and a Java class named `.jpg` | unit tests | no |
| SET-019: width, shortcut, section order, tool order | unit tests | no |
| SET-020: runtime folder 0755, link, file, missing, empty; screenshot on the shelf after 3 days | unit tests, scripted clock | Linux |
| SET-021: queue of 2.10.1 sent; old temp path moved, user files not; failed load keeps `Later` | fixtures | no |
| SET-022 and OVL-048: no `diag.log` without the switch; 8 threads × 40 lines = 320 whole lines; no message text; no friend or file name; size never over 512 KiB plus one copy | logger tests; the name test is the type system plus one test that sends a file with the log on and searches the logs for the names | no |
| SET-023: 429, disk full on both, decryption | unit tests of the mapping | disk full on both systems |
| SET-024: `photo.jpg` with `MZ` from every way, `README`, `notes.txt`, `file://`, `javascript:`, `ms-msdt:`, network path | unit tests | both |
| SET-025: public and private address, redirect to another host, `objects.githubusercontent.com`, 100/101 bytes | unit tests with a fake resolver | no |
| SET-026: design of 2.10.1 looks the same; 75 files give 64, none deleted | fixture; picture comparison (`ci.md`) | both |
| SET-027: `"xx"` gives English; `de` of 2.10.1 gives German | fixtures | no |
| SET-028: release build ignores all; developer build with `HOLM_DATA` and `HOLM_DEV_TOP=300` | every push: unit test of the folder choice with both build kinds, and a developer build; release job: the release build (`ci.md` R2) | both |
| SET-029: full test run, real folder unchanged; `localhost` refused outside tests | CI compares a checksum list of a planted fake real folder before and after | both |
| SET-032: kill at any point, power cut, full disk | kill test over every write step; power cut by a fault-injecting file system layer | Linux for the power cut |
| SET-033: every file locked, unreadable, cut, empty, random; sync does not remove; readable during the run | matrix test with the account fake | no |

## Not in this document

- The write permit's states, the backup run, the quiet time, the lock and wake-up, the take-over of old data and the Store data
  folder: `first-start.md` (SET-007, SET-030, SET-031, SET-034, SET-035).
- Byte layouts of every old file: `formats-files.md`; JSON rules: `formats-basics.md`.
- What the values in `holm3.json` mean and when they change: the documents in its last column.
- Merging with the account and `sync.journal`'s place in the sync: `account-sync.md`.
- The settings window, Apply, Reset and the lock screen: `hub.md` (SET-008 to SET-012).
- Purposes, labels and the key of the GIF cache: `crypto.md`.
- Proxies and the connection that applies S12: `dialler.md`.
- Left open: the size limits (conflict 2), the user texts (conflict 1), the words in `crypto.md` and `chat.md` about a damaged chat file (conflict 4). SET-006 (take-over from
  WinNotch) is not built (`open-decisions.md`); its owner is `first-start.md`.
