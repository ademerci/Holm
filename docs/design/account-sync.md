# Account sync

Conflicts for the planner:

1. **Change stamps need a place on disk.** ACC-011 asks that a stamp is the time of the change, not of the sync that
   notices it, also across a restart. `account.json` cannot hold it without changing what an old Holm reads on the way
   back, and `holm3.json`'s table in `storage.md` S8 is called complete. This document adds one member `SyncStamps` to
   `holm3.json` (*proposal*, *State*). Losing it is harmless: the sync then stamps the change with the time it notices it.
   `storage.md` must list it.
2. **Event and effect names** in *Inputs and outputs* are proposals; `events-and-effects.md` lists only the area
   `Account`. `crypto.md` already proposes `Account::Event::KeysDerived`; this document uses it.
3. **ACC-015 "what this computer learned from the friend goes up"** and **"a mere difference starts no writing"** pull in
   two directions. This document settles it with a mark per friend in `SyncStamps` (step M4): only a card that changed
   here since the last sync is written over the account's entry.
4. **ACC-017 and the friends list.** The chapter says the friends list does not sync while the question is open, and
   ACC-016 says the friend code taken from the account clears incoming requests. Both are kept; the order is in step I3.
5. **ACC-007 with option (a)** asks for the password before deleting. `formats-account.md` 4.7 lists no sign-in in the
   deletion order. This document signs in first (step D1) and then follows 4.7; the order of requests on the wire is
   otherwise unchanged.

## Purpose

A user who signs in with an email address and a password on several computers has the same settings, profile, trophies,
friends and friend code on all of them, sealed so that the account service cannot read them. This document is the sync:
the merge function, how raw texts of old Holm are kept, what happens on a collision, and when the identity changes.
Old Holm on another computer of the same account keeps working and sees no false changes.

## Features

| ID | Explained in |
| --- | --- |
| ACC-001 | *Steps* U1 (the four forms of the card, `AccountHidden`); *Steps* N1 (no service details, self-test) |
| ACC-002 | *Steps* U2 (the offer 4 s after the first start, `AccountOffered`) |
| ACC-003 | *Steps* U3 (consent box, statement); *Tests* T3 (synced list against the statement) |
| ACC-004 | *Steps* A1 to A4 (create an account) |
| ACC-005 | *Steps* B1 to B5 (sign in, vault missing, half-deleted account) |
| ACC-006 | *Steps* O1 to O4 (sign out) |
| ACC-007 | *Steps* D1 to D6 (delete the account); *Steps* S2 (no upload without a vault) |
| ACC-008 | *State* (`account.json`); *Steps* P1 to P4 (staying signed in, token renewal) |
| ACC-009 | *Steps* S1 (when a sync starts) and the state table |
| ACC-010 | *Steps* S3 to S8 (read all, merge, write with preconditions, 4 rounds) and J1 to J3 (the journal) |
| ACC-011 | *Steps* M1 (settings merge) and M0 (stamps) |
| ACC-012 | *Steps* M6 (applying through the click function) |
| ACC-013 | *Steps* M2 (profile merge) |
| ACC-014 | *Steps* M3 (trophies merge) |
| ACC-015 | *Steps* M4 (friends merge) |
| ACC-016 | *Steps* I1 to I2 (one friend code) |
| ACC-017 | *Steps* I3 to I5 ("Which friend code?") |
| ACC-018 | *When something goes wrong* (texts, codes, forced sign-out, too large, unreadable section) |
| ACC-019 | *Steps* U4 (no reset, no change) |
| ACC-020 | *Steps* W1 to W3 (raw texts, writing only real changes) |
| ACC-021 | *Steps* W4 (exactly 76 names, five sections) |
| ACC-022 | *Steps* S2 (failed load stops the sync) |
| ACC-023 | *Steps* W5 (what never goes into the account); *Tests* T20 |
| ACC-024 | *Steps* M6, point 4 (drafts stay) |
| ACC-025 | *Steps* M6, point 3 (no program, page or permission from a sync) |
| SET-018 | *Steps* M1 and W4 (the 76 names, the two other names) |
| SRV-019 | *Steps* W6 (sizes and fields checked before sending); *Not in this document* (the rules themselves) |

## State

**In memory, owned by the core (`holm-account` types, held in the core's state):**

| Name | Holds | Lost at the end |
| --- | --- | --- |
| `SignIn` | `SignedOut(reason or none)`, `SigningIn(op)`, `SignedIn { uid, email, data_key, id_token, expires }`, `Unreadable(cause)` | yes; rebuilt from `account.json` |
| `Sync` | `Idle`, `Due(at)`, `Fetching(op)`, `Merging`, `Writing { op, left, round }`, `Blocked(reason)` | yes |
| `Again` | a flag: a change came while a sync ran, so another follows | yes |
| `Round` | collisions in this sync, 0 to 4 | yes |
| `CodeQuestion` | `None`, `Open`, `Answered(Keep or Account)`: the ACC-017 question of this run | yes; asked again after a restart |
| `LastError` | the code and text shown on the card | yes |
| `Draft` of the sign-in form | email and typed text | yes; never written |

The data key, the ID token and the refresh token live only in `holm-account` values that are wiped when dropped
(`crypto.md` D16, D17). The password and the keys made from it exist only inside the job that derives them
(`crypto.md` E).

**On disk:**

| Where | What | Owner of the layout |
| --- | --- | --- |
| `account.json` | email, uid, sealed refresh token and data key, `LastSync`, and `State`: the memory of the last sync | `formats-account.md` 7 |
| `settings.json` | the settings themselves, profile, friends, identity members, `AccountHidden`, `AccountOffered` | `formats-files.md`, `storage.md` |
| `achievements.json` | counters, trophies, streak day | `formats-files.md` |
| `sync.journal` | a sync between its two writes | `storage.md` S8 |
| `holm3.json` `AccountDeletion`, `SignOutLeft` | ACC-007 and ACC-006 | `storage.md` S8 |
| `holm3.json` `SyncStamps` (*proposal*, conflict 1) | object: key → time of the change, Unix ms. Keys: `setting:<account name>`, `profile`, `friend-card:<friend key>` | this document |

`SyncStamps` is written by `storage.md` S5 like every `holm3.json` member. An entry is removed when the sync that sent the
change has been confirmed (S8). If `holm3.json` is lost or an old Holm wrote last, the entries are gone and M0 falls back.

**State of `account.json` against the memory.** `State.SettingsValues` holds the raw text of each value as last
synced; `State.SettingsStamps` its stamp; `ProfileHash` and `ProfileStamp` the profile; `FriendsAdded`, `FriendsKnown`,
`FriendsRemoved` the friends; `IdentityFingerprint` the friend code that the service confirmed at the last sync.
`IdentityStamp` is written with the time of the last identity upload and never read for a decision.

## Inputs and outputs

All names are proposals for `events-and-effects.md` (conflict 2). Area `Account`.

**Intents** (from the account card and its questions):

| Intent | Carries |
| --- | --- |
| `SignUp { email, password, again, consent }` | the typed texts; the password as a wiped buffer |
| `SignIn { email, password, consent }` | the same |
| `SyncNow` | |
| `SignOut` / `SignOutConfirmed` | |
| `Delete` / `DeleteConfirmed { password }` | |
| `Fold` / `Unfold` | the cross and *Sign in…* |
| `CodeAnswer(Keep or Account)` | the ACC-017 answer |
| `StartAfresh` | answer to "this account's data can't be opened by anybody" (ACC-005) |

**Events:**

| Event | Sent by | Meaning |
| --- | --- | --- |
| `KeysDerived(OpId, AccountKeys)` | crypto job (`crypto.md` F18) | sign-in secret and vault key |
| `SignedIn(OpId, Session)` | account job | uid, email, ID token, refresh token, expiry |
| `VaultRead(OpId, VaultDoc)` | account job | `Opened(data_key)`, `Missing { update_time or none }`, `Refused` |
| `VaultWritten(OpId)` / `VaultCollided(OpId)` | account job | the service confirmed the vault, or someone else wrote it first |
| `Fetched(OpId, [SectionRead; 5])` | account job | per section: `Missing`, `Opened(typed value, raw texts, update_time)`, `Unreadable(cause, update_time)` |
| `SectionWritten(OpId, section, update_time)` | account job | the service confirmed one write |
| `SectionCollided(OpId, section)` | account job | `FAILED_PRECONDITION`, `ALREADY_EXISTS` or `NOT_FOUND` on a write |
| `TokenRenewed(OpId, tokens)` | account job | a new ID token and perhaps a new refresh token |
| `Deleted(OpId, step)` | account job | one step of D3 is done |
| `Failed(OpId, AccountError)` | account job | a code from `formats-account.md` 4.6, or `Offline`, `TooLarge(section)`, `Local(cause)` |
| `Timer(Account(key))` | main loop | keys `Start`, `Change`, `Hourly`, `Offer` |
| `Data` events of `storage.md` | disk thread | `Loaded`, `LoadFailed`, `Written`, `SaveFailed` for `Settings`, `Friends`, `Account`, `Trophies` |

**Effects:**

| Effect | Target | Meaning |
| --- | --- | --- |
| `Job(Derive { email, password })` | `Job` | `crypto.md` E |
| `Job(Account(op))` | `Job` | `SignUp`, `SignIn`, `ReadVault`, `WriteVault`, `Fetch`, `Write { section, sealed, precondition }`, `Renew`, `DeleteSection`, `DeleteVault`, `DeleteUser` |
| `Disk::Save(Account, …)` | `Disk` | `account.json`, written at once |
| `Disk::SaveTogether([journal, settings, account])` | `Disk` | the pair of architecture 7.7, J1 |
| `Disk::Save(Holm3, …)` | `Disk` | `SyncStamps`, `AccountDeletion`, `SignOutLeft` |
| `Cancel(OpId)` | the job | sign-out, window closed during a sign-in |
| `Friends(…)`, `Hub(…)`, settings apply | core-internal | M6, I4 |

The account job runs in the program crate (architecture 4.5): it opens connections through the dialler (`dialler.md`,
fixed hosts), sends the requests of `formats-account.md` 4, and seals and opens through `holm-account`. It holds no
state between two operations except a reused connection.

## Steps

### N. Never contact the service

N1. If the build has no service details, or the program runs as self-test or under automated tests, no account job is
ever started; the card shows "The Holm account isn't part of this build." and every intent of the card except `Fold`
is ignored. Tests use the account fake of `ci.md`.

### U. The card

U1. The card has four forms (ACC-001): signed out (the form, title "Your Holm, on every computer"), folded (one line
"Holm account: keep your settings and friends on every computer." with *Sign in…*), signed in (email, the sync state,
*Sync now*, *Sign out*, *Delete account…*, what the account keeps), and the build form of N1. `Fold` sets
`AccountHidden` = `true` through the click function; `Unfold` sets it `false`. While `SigningIn`, the buttons are off and
"Creating your account…" or the sign-in line shows. Closing the Holm window sends `Cancel` for a running sign-in.

U2. Offer (ACC-002). After `Started`, if `AccountOffered` is `false`, settings are `Loaded`, the build has the service,
and the user is not signed in: arm `Account(Offer)` 4 s, `Once`, tolerance 0. When it fires and the conditions still hold:
set `AccountOffered` = `true` (saved), then open the Holm window on *Profile* with the whole form and *Not now*. Its
cross means *Not now*: the window closes, `AccountHidden` is not changed.

U3. Consent (ACC-003). Below the form: five short lines, *Read all* / *Show less*. The box "I have read what the account
keeps (below) and agree" is checked before anything is sent; not ticked: "Tick the box once you've read what the account
keeps." The statement names every synced setting that says something about the user (`MutedApps`, `QuietVips`, `Ai`)
and the list of W5 as what stays.

U4. No reset (ACC-019). Signed out, the form says that a forgotten password cannot be reset and the account's data is then
lost, and that a computer still signed in keeps syncing and can delete the account. There is no button for a reset or a
change of password or email.

The texts, sizes and order of the card are those of 2.10.1; `hub.md` places the card under the profile editor.

### A. Create an account (ACC-004)

A1. Checks, in this order, before anything else: email trimmed has `@` and at least 5 characters ("Type your email
address."); password at least 10 UTF-16 units of the NFC text ("The password needs at least 10 characters."); both
passwords equal ("The two passwords aren't the same."); consent (U3). Any failure: the message on the form, nothing sent.

A2. `Job(Derive)`: email and password by `formats-account.md` 2. The password buffer is wiped when the job ends.

A3. `KeysDerived` → `Job(SignUp)` → `SignedIn` → a new data key (`crypto.md` E.4) → `Job(WriteVault)` with
`exists=false`. Only `VaultWritten` makes the key the account's. On `VaultCollided` or any error on this write: read the
vault (B3); if one is there and opens, use it; never go on with a key the account does not hold.

A4. With the vault confirmed: `account.json` is written (`Disk::Save`, at once) with email, uid, sealed refresh token and
data key and an empty `State`. Only `Written` sets `SignIn = SignedIn` and starts a first sync (S1, reason `SignedIn`).
`SaveFailed`: the user reads the storage message (`storage.md` S10) on the form and is not shown as signed in (ACC-004
edge "this computer cannot protect the keys").

### B. Sign in (ACC-005)

B1. Checks as A1 without the second password; then A2.

B2. `Job(SignIn)`. `INVALID_LOGIN_CREDENTIALS`, `EMAIL_NOT_FOUND`, `INVALID_PASSWORD`: "The email or the password is wrong.",
nothing stored.

B3. `Job(ReadVault)`. `Opened`: data key taken, vault key wiped. `Refused`: "The account's data can't be opened with this
password.", nothing stored.

B4. `Missing`: make a data key and `WriteVault` with the precondition of that read. `VaultCollided`, or a refusal
`PERMISSION_DENIED` on this write: read again (B3), at most 4 times, and take the stored vault.
Before writing a new vault, the job also reads the five sections. If any exists, nobody can open it; the form shows
"This account has data that can't be opened. Start it afresh?" with *Start afresh* and *Cancel*. `StartAfresh` deletes the
five sections (D3 steps 1 to 5), then writes the new vault. *Cancel* signs out.

B5. As A4. The first sync after a sign-in is a **first sync**: `State` is empty, so M0 to M4 let the account win where
the chapter says so.

### P. Staying signed in (ACC-008)

P1. At start, `storage.md` S3 reads `account.json`. `Loaded` with a uid: the refresh token and data key are unsealed
(`crypto.md` D). `SignIn = SignedIn` with no ID token yet. A missing file or `Uid` null: `SignedOut`.

P2. `LoadFailed` that is passing (locked): `Unreadable(Locked)`, retried by `storage.md` 7.5 times; the card shows
"Holm can't read your sign-in." until it works. Damaged: `Unreadable(Damaged)`, the file is kept. Sealed members that do
not open: "The account's data couldn't be opened. Sign out and in again." No sync in any `Unreadable` state.

P3. `holm3.json` `SignOutLeft` with the SHA-256 of the current `account.json`: treat as `SignedOut` and try to delete the
file again (O3). Another SHA-256: the entry is dropped and the file is used.

P4. Before a Firestore request, if the ID token is missing or expires within 2 minutes, `Job(Renew)` first. `user_id`
different from the uid: `SignedOut(Other)`. A new refresh token: `account.json` is saved at once; the sync goes on only
after `Written`. A Firestore answer `UNAUTHENTICATED` or `PERMISSION_DENIED` on a token Holm believes valid: renew once and
repeat the request once (ACC-018, changed clock).

### S. One sync (ACC-009, ACC-010, ACC-022)

S1. **When.** A sync is due 5 s after `Open` of the write permit (`first-start.md`), right after a sign-in, every hour
(`Hourly`, `Every(1 h)`, tolerance 5 s), 8 s after the last change to something the account keeps (`Change`, re-armed
at each change, tolerance 0), and on `SyncNow`. A change is: a saved value of one of the 76 settings whose text differs
from `State.SettingsValues`, a profile edit, a friend added or removed, a friend card changed by a note from that friend,
a counter, trophy or streak day changed, a change of identity. A save that changes none of these starts nothing. What a
sync itself applies starts nothing. While the last sync ended with an error and something is unsent, any save of the
settings arms `Change` too.

S2. **Gate**, checked in this order when the timer fires. The first that fails sets `Sync = Blocked(reason)` and the card
says why:
1. N1 holds: nothing.
2. `SignIn` is `SignedIn`.
3. `settings.json`, the friends and `achievements.json` are `Loaded` (ACC-022); `Failed` stops here: "Holm couldn't read
   this computer's data, so it doesn't sync." *Sync now* does not pass this gate. After *Start fresh...*
   (`storage.md` S6) the part is `Loaded` with defaults and `State` is emptied, so this computer joins like a new one.
4. The write permit is `Open` (`first-start.md`).
5. `AccountDeletion` names this uid: no upload; the card shows the open deletion (D5).
6. Another sync runs: set `Again` and stop.

S3. **Read.** `Job(Fetch)`: the vault document and the five sections in parallel. Only when all six answers are in is
anything used. No vault: "This Holm account no longer exists.", nothing is written, `SignIn` stays until the user signs out
(ACC-007 on another computer).

S4. **Merge** on the main thread: a pure function `merge(local, state, remote, now) -> Outcome` with `Outcome` = new
local values, the sections to write with their texts, the new `State`, the list of changed names, the identity step and
the friends to tell. M0 to M5 are its parts. It takes only `Loaded` parts (architecture 4.5).

S5. **Journal.** If the outcome changes anything here, J1 runs before the next step.

S6. **Apply** (M6).

S7. **Write** each section of the outcome, in the order `identity`, `friends`, `profile`, `settings`, `achievements`,
one after the other, each with the precondition of its own read (`formats-account.md` 4.5). Before sealing, W6 checks
the size. After each `SectionWritten`, `State` for that section and its new `update_time` are kept in memory.

S8. **End.**
- All written (or nothing to write): `LastSync` = now in seconds, `account.json` saved, `SyncStamps` entries that were
  sent are removed, the card shows "Synced 5 Jan, 14:30" in local time. If `Again` is set, clear it and arm `Change` 8 s.
- `SectionCollided`: `Round` + 1; below 4 start again at S3 (all six read again); at 4 the sync ends without "Synced",
  `LastSync` stays, the card shows the last time, and `Change` is armed 8 s.
- `Failed`: the card shows the text (*When something goes wrong*); sections already written stay written; nothing is
  rolled back here. The next try is the next change, the next hour or *Sync now*.

### State table of a sync

Events: Due = `Change`/`Hourly`/`Start` timer or `SyncNow`; Fetched; Written = `SectionWritten`; Collided; Failed;
Change = a change of S1; SignOut; Ending.

| State | Due | Fetched | Written | Collided | Failed | Change | SignOut | Ending |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Idle` | gate S2 → `Fetching` or `Blocked` | ignored (old op) | ignored | ignored | ignored | arm `Change` 8 s → `Due` | → `SignedOut`, O1 | nothing |
| `Due(at)` | gate S2 | ignored | ignored | ignored | ignored | re-arm 8 s | disarm → O1 | nothing; S1 note "goes up at next start" holds by text comparison |
| `Fetching(op)` | set `Again` | merge → `Merging` | ignored | ignored | → `Idle`, show error | set `Again` | `Cancel(op)` → O1; the answer is dropped | `Cancel(op)` |
| `Merging` | set `Again` | ignored | ignored | ignored | ignored | set `Again` | runs in one call; SignOut is handled after, as in `Writing` | runs in one call |
| `Writing` | set `Again` | ignored | next section or S8 | S8 collision rule | → `Idle`, show error | set `Again` | `Cancel(op)`; no further section → O1 | `Cancel(op)`; journal already written keeps here consistent |
| `Blocked(r)` | gate S2 again | ignored | ignored | ignored | ignored | gate on next Due | → O1 | nothing |

`Merging` never waits; the journal write of J1 is an effect, and S6/S7 follow `Written` of the journal pair.

### M. The merge

**M0. Stamps.** For a value changed here, the stamp is taken from `SyncStamps` if present, else the time the sync notices
it. In both cases it is raised to at least the replaced stamp + 1, so a later change here always beats what it replaces,
whatever the clock (ACC-011). `SyncStamps` is written at the change: `max(now, current stamp + 1)`. A value whose text
equals `State.SettingsValues` has no local change; a name missing from `State` (first sync, or a name new to the memory)
has stamp 0.

**M1. Settings** (ACC-011, SET-018). For each of the 76 names, in the order of `formats-account.md` 5.1:
1. Local text = the relaxed JSON of the current setting (the account name maps `Messages` to `TeamsMessages` and `Beam`
   to `AirDrop`). Local stamp = M0.
2. Remote: the value's raw text and stamp (missing stamp = 0). The remote wins if it has the name and
   `remote stamp > local stamp`, or the stamps are equal and (local stamp = 0, or the remote raw text is larger than the
   local text by UTF-16 unit order).
3. If the remote wins and its value is not equal to the local one: it is read into the setting's kind. A value that does
   not read, or has another kind than in 2.10.1, is not used here, and the account's raw text and stamp stay in the merged
   section untouched. Otherwise the setting changes (M6) and the name goes into the changed list.
4. `Ai`: a local `custom` is never replaced and never written; the merged section keeps the account's `Ai` text and stamp.
   A remote `custom` is never taken over.
5. A value that defaulted on read (`storage.md` S3, step 7) is not a local change: it neither gets a stamp nor is sent.
6. Merged value per name: the winner's raw text if the account's was kept, else the local text. Merged stamp: the winner's.

**M2. Profile** (ACC-013). Local hash and stamp: as M0 with `ProfileHash` (`formats-account.md` 5.3); `ProfileHash` null
means first sync, stamp 0. The remote wins by the rule of M1.2 with the hash in place of the text. Exception (*proposal*,
ACC-013 option a): on a first sync, a remote profile whose four members are all null or empty does not win; the local one
goes up. A winning remote is cleaned as `formats-account.md` 5.3 and 5.6; a part that fails is not used here, the rest is
taken; the account's text stays as it was. The profile goes to friends (`friends.md`) and to nearby (`transfer.md`);
nearby discovery restarts only if the name changed.

**M3. Trophies** (ACC-014). Per counter the higher value; per trophy the earlier time (seconds); the later of the two
streak days by text order, counting only a day that is a Gregorian `yyyy-MM-dd` not after tomorrow. An unusable remote
day is not used here; when the section is written, the account's day is written back unchanged if it is later by text
order, so the section is not rewritten for it alone. Names this version does not know are kept. Trophies that arrive
are marked quiet: `hub.md` shows no pop-out for them, nor for trophies that follow from friends that M4 brought. The
friends counter is never lowered, and a change of it alone is not a change of S1.

**M4. Friends** (ACC-015). With canonical keys (`formats-account.md` 5.4):
1. Local changes since the last sync: a key present here and not in `FriendsKnown` is added at `max(stamp from
   SyncStamps or now, its removal time + 1)`; a key in `FriendsKnown` not present here is removed at
   `max(now, its added time + 1)`.
2. Remote entries pass the checks of 5.4 in order; a failing entry is skipped and stays in the account.
3. Per key: latest `Added` and latest `Removed` of both sides. A friend counts if added is later than removed; equal times
   mean removed.
4. Result: local friends that count, in local order, then new ones in the account's order. For a friend already here,
   only a missing picture, status or colour is filled from the account. A card with a `friend-card:<key>` entry in
   `SyncStamps` is written into the merged entry; otherwise the account's entry is written back as it was read.
5. `Removed` is written as 5.4 says (365 days, not for friends that count).
6. The section is written only if the set of counting friends, an `Added` time, a `Removed` time or a marked card differs
   from the account's by value; order alone and the cleaning of step 2 are not a difference.
7. Not synced: verified marks, block list, chats (`friends.md`).
8. While `CodeQuestion` is `Open`, M4 is skipped and the friends section is not written.

**M5. Identity** (ACC-016). Steps I1 to I5.

**M6. Applying** (ACC-012, ACC-024, ACC-025).
1. Every changed setting goes through the same function as a click in the Holm window, with origin `Synced`. One that
   fails is logged and does not stop the others.
2. That function makes each setting act at once, as `storage.md` and the owning documents say for a click: notification
   reading, forecast, update timer, clock, AI button, reminders, start page, bounce, volume and media keys on Linux.
3. With origin `Synced` the function cannot start a program, open a system page, ask for a permission or offer a
   download: those effects need a proof value only a user intent carries (architecture 4.5). `Dictation` and
   `AllNotifications` switched on by a sync stay on but wait for one click on this computer; the answer is kept in
   `holm3.json` `Answers` and is not synced (`tools-outside.md`, `notifications.md`). Switching them off acts at once.
4. View models change. Drafts in the Holm window and text in the profile editor or sign-in form are page state
   (`view-models.md`) and are not touched; applying a draft later is a new change and wins by M0.

### I. One friend code (ACC-016, ACC-017)

I1. Fingerprints as `formats-account.md` 5.5. Local state is one of: none, `Loaded`, `Unopenable` (`crypto.md` A).
While the identity is `Busy` or `Opening`, the identity step waits for the next round. The account area keeps whether the
last fetch carried an identity section; the friends page offers *Take the identity from my Holm account* from it.

I2. Decide, in this order:
1. Account has none: `Loaded` here → upload; none or `Unopenable` here → nothing.
2. Same fingerprint: nothing. `Unopenable` here with the same inbox name in the account: restore from the account without
   a question (`crypto.md` A.6, `Replacing(account)`).
3. None here: take the account's.
4. `IdentityFingerprint` in `State` equals this computer's (the service confirmed it at the last sync): take the account's.
5. No friends here: take the account's.
6. Otherwise: ask (I3), unless `CodeQuestion` is `Answered` in this run.

Taking means `crypto.md` A.7 with the account's identity: a damaged one is refused and nothing changes. Incoming requests
are cleared and missed notes fetched (`friends.md`, `relay.md`). An inbox server that is unsafe, blocked or local in the
account's copy is replaced by Holm's relay (`dialler.md` step 3), and the account's copy is corrected by the next write.
A change of the inbox server alone is not uploaded. `IdentityFingerprint` is set only after `SectionWritten` of
`identity` or after a read that shows the same fingerprint.

I3. `CodeQuestion = Open`: the Holm window opens once in this run with "Which friend code?", *Keep this computer's* and
*Use the account's*. Closing it is no answer; the card then shows the open question and brings it back. The friends
section waits (M4.8); the other sections sync.

I4. `CodeAnswer(Account)`: take as I2. `CodeAnswer(Keep)`: upload this computer's identity with the precondition of the
last read. In both cases the friends known only under the other code are told (`friends.md`: "added you" note with the
chosen code). Then the friends merge runs as M4.

I5. The answer stays `Answered` until `SectionWritten` of `identity`, or a read showing the chosen fingerprint. A
collision or a lost connection repeats the upload in the next round with the same answer.

### W. Writing sections

W1. A section is written only when M1 to M5 found a real difference by value, or the account lacks the section. Values
are compared, not texts; order is ignored. The account's order is kept; new names go last.

W2. Raw texts: a value taken unchanged from the account is written with the account's raw text, character for character.
Only a value made here is written by the relaxed encoder (`formats-account.md` 5.1, `formats-basics.md` 3.2). `account.json`
`State.SettingsValues` gets the same text that was written.

W3. Reading compares values: an existing `account.json` whose raw texts are in another form than the relaxed one is not a
change (ACC-020). A missing stamp is 0; a missing name means "the account does not have it".

W4. The settings section always holds exactly the 76 names; a received name outside the list is not written back. No sixth
section and no new field are written; a setting new in this version stays local (ACC-021). New counter and trophy names
travel.

W5. Never in a section (ACC-023): 2FA secrets and titles (only the switch `Totp`), notes, reminders, shelf, chats, files,
clipboard history, send queue, the AI program's path, the weather place, own GIPHY key and transfer relay, display,
position and sizes, the settings lock, block list, verified marks, the device id, and every name not in the list of 76.
No log line holds a password, key, token or sealed text (`storage.md` S9).

W6. Before sealing is sent, its length is checked against `formats-account.md` 6. Too large: that section is not sent,
the card names it, the other sections are still written (ACC-018).

### J. The journal (architecture 7.7)

J1. When the merge changes settings here or `State`, the core sends `Disk::SaveTogether` with `sync.journal` (layout
`storage.md` S8: `Old` and `New` raw texts of the changed settings, the complete new `account.json`, the SHA-256 before and
after), then `settings.json`, then `account.json`. The disk thread removes the journal after both. Friends, profile and
identity members are inside `settings.json` and go with it; `achievements.json` is written after `account.json`, and a
stop before it is harmless because M3 is idempotent.

J2. S6 runs on `Written` of the pair. A `SaveFailed` stops the sync before S7: nothing goes up that is not stored here.

J3. At start, before P1, `storage.md` S8 finishes or removes a journal. A finished journal leaves values and memory that
agree, so the next sync sees no local change for what came from the account (ACC-010 acceptance 3).

### O. Sign out (ACC-006)

O1. After "Sign out?" ("Sync stops here. Local and account data stay saved."): `Cancel` every account job;
answers that still arrive are dropped by `OpId`; `Sync = Idle`; timers `Change` and `Hourly` disarmed; the keys and
tokens are wiped. A sync that had fetched but not applied changes nothing here.

O2. `account.json` is deleted. `SyncStamps` entries are dropped. Settings, friends, friend code and trophies stay.

O3. Deletion fails: `holm3.json` `SignOutLeft` = SHA-256 of the file; the user reads "Holm couldn't finish signing out on
this disk." with the error code; P3 keeps the user signed out after a restart. The next start tries to delete again.

O4. The service is not told. The next sign-in has an empty `State`: a first sync.

### D. Delete the account (ACC-007)

D1. After "Delete your Holm account?" ("Permanently deletes the account. Each device keeps its local data."), Holm asks
for the password (*proposal*, option a), derives the keys (A2) and signs in (B2). Wrong: the message of B2, nothing
deleted.

D2. `holm3.json` `AccountDeletion` = {uid, now}. From here S2 step 5 blocks every upload.

D3. In order: delete the five sections (`identity`, `friends`, `profile`, `settings`, `achievements`), delete the vault,
`accounts:delete`. `NOT_FOUND` counts as done.

D4. All done: O1 and O2, `AccountDeletion` cleared, the card is signed out.

D5. Interrupted: "Couldn't delete the account" with the reason. `AccountDeletion` stays; *Delete account…* repeats D1 to
D4. Signing out or signing in to this or another account clears it.

D6. Another computer of the new Holm finds no vault at S3 and writes nothing (S3).

## When something goes wrong

| Step | What fails | User sees | Kept | Tried again |
| --- | --- | --- | --- | --- |
| A1, B1 | form check | the message of A1 | the typed text | when the user presses again |
| A2, B2 | `EMAIL_EXISTS` | "There is already a Holm account with this email. Sign in instead." | nothing stored | by the user |
| any | `INVALID_EMAIL` | "That isn't an email address." | | by the user |
| any | `TOO_MANY_ATTEMPTS_TRY_LATER` | "Too many tries. Wait a few minutes and try again." | | by the user, or the next hour |
| any | no connection, time-out (`Offline`) | "Couldn't reach the Holm account service. Check the internet connection." | signed in, all local data | next change, next hour, *Sync now* |
| any | `USER_DISABLED` | signed out, the card shows "This Holm account has been switched off." | local data; `account.json` deleted as O2 | by signing in |
| P4, S | `TOKEN_EXPIRED`, `INVALID_REFRESH_TOKEN`, `INVALID_ID_TOKEN`, `USER_NOT_FOUND` after one renewal | signed out, "You were signed out. Sign in again." | local data | by signing in (a first sync) |
| P4, S | `PERMISSION_DENIED`, `UNAUTHENTICATED` after one renewal | "The Holm account service refused this. Sign in again." | signed in | next change, next hour |
| any | `OPERATION_NOT_ALLOWED` | "Signing in with email isn't switched on for the Holm account service yet." | | by the user |
| any | another code | "The Holm account service answered with an error (`<code>`)." | | next try |
| any | answer over 2 MiB | "The Holm account service answered with too much data." | | next try |
| A3, B4 | vault not confirmed | the reason on the form; not signed in | nothing | by the user |
| B3 | vault does not open | "The account's data can't be opened with this password." | nothing | by the user |
| S3 | a section does not open or reads in an unknown form | "Holm can't read the account's <section>. It stays as it is." | that section untouched; the others sync | every sync |
| S3 | no vault | "This Holm account no longer exists." | everything here | every sync until signed out |
| W6 | too large | "Your <section> is too large for the Holm account." with the name translated | that section unsent | next change |
| S8 | 4 collisions | the card keeps the last "Synced" time | written sections | after 8 s by itself |
| J1, A4, P4 | `account.json` or the pair cannot be written | the storage message with its code (`storage.md` S10) | the sync stops before writing to the account | next change |
| P2 | `account.json` unreadable | "Holm can't read your sign-in." | the file | `storage.md` 7.5 times |
| O3 | file cannot be deleted | "Holm couldn't finish signing out on this disk." | `SignOutLeft` | next start |
| D3 | a step fails | "Couldn't delete the account" and the reason | `AccountDeletion` | when the user repeats |
| S2.3 | failed load | "Holm couldn't read this computer's data, so it doesn't sync." | everything | after *Try again* or *Start fresh...* |

Every text is translated with the rest of the app (`widgets-and-text.md`), "Syncing…" and "Email" included. The new
texts of this table that 2.10.1 does not have (O3, S3 unreadable section, W6, S2.3) need entries in
`docs/open-decisions.md`; the chapter allows them (ACC-006, ACC-018, ACC-022 answers a).

A crash or `Ending` between two steps: before J1 nothing changed here; between J1 and its end, J3 finishes it; during S7,
sections written stay written and the next sync reads them as the account's.

Sleep: the `Hourly` entry fires once after `Resumed` (`events-and-effects.md` C.8). A clock set back: stamps follow M0,
token expiry is checked against the monotonic clock from the time the token arrived, and a refused token is renewed once.

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Delay after start, after a change | 5 s, 8 s | ACC-009 |
| Regular sync | 1 h | ACC-009 |
| Offer | 4 s after the first start, once | ACC-002 |
| Rounds per sync | 4 | ACC-010 |
| Vault reads on a race | 4 | ACC-005 (proposal; same as rounds) |
| Token counted as expired | 2 min before `expiresIn` | `formats-account.md` 4.2 |
| Renewals per refused request | 1 | ACC-018 |
| Section sizes | `formats-account.md` 6 | SRV-019 |
| Removals kept | 365 days | ACC-015 |
| Settings synced | exactly 76 | ACC-021 |
| Email, password | 5 characters with `@`; 10 UTF-16 units | ACC-004 |
| Name, status, picture | `formats-account.md` 8 | ACC-013 |
| Request time, answer size | 30 s, 2 MiB | `formats-account.md` 4.1 |
| Syncs at a time | 1 | ACC-009 |

## Windows and Linux

Nothing in the sync differs. The sealing of `account.json`'s two members differs by system (`formats-files.md`,
`crypto.md` D): Windows protects them for the current user, Linux with `secret.key`. Settings for something one system
lacks travel and are kept; they act only where the system offers them (`NotchOnlyPopups`, `WeatherAutoLocation` work on
both since 2.10.1). The notification settings page of ACC-025 exists only on Windows; on Linux nothing opens either way.
Proxies and certificates are the dialler's.

## Tests

All tests use the account fake of `ci.md` (an in-process service with the documents, preconditions, rules of
`formats-account.md` 6 and recorded error answers); none contacts the live service.

| Test | Proves | Real system |
| --- | --- | --- |
| T1 | ACC-001: fold survives a restart; build without details makes no request (fake records none) | no |
| T2 | ACC-002: offer after 4 s once; `AccountOffered` = `true` from 2.10.1 opens nothing | no |
| T3 | ACC-003: box unticked sends nothing; the 76 names compared with the statement's "stays" list | no |
| T4 | ACC-004: vault and sections after sign-up, password in no request; refused vault write → not signed in; account then opened by 2.10.1 code (reference job of `ci.md`); vectors K1 to K8 | no |
| T5 | ACC-005: 2.10.1 account opens with composed and decomposed umlauts and `😀😀😀😀😀`; wrong password; two computers race on a missing vault | no |
| T6 | ACC-006: file gone, no request after; sign-out during `Writing` and after `Fetched`; locked file → signed out after restart | no |
| T7 | ACC-007: no document left; drop after vault deletion → no upload, repeat completes; B finds no vault and writes nothing | no |
| T8 | ACC-008: 2.10.1 `account.json` signs in and syncs; `ClockStyle` changed 2 s before 2.10.1 closed goes up with no other stamp change; file locked 2 s | no |
| T9 | ACC-009: `FriendsSince` alone starts nothing in 11 s; `ClockStyle` gives one sync within 12 s; ten changes in 5 s give one; change during slow write gives a second; quit 2 s after change, sent at next start | no (scripted clock) |
| T10 | ACC-010: 20 rounds of two computers; four collisions keep `LastSync` and retry; kill between J1 and S7 then restart: no new stamp, no friend added or removed | no |
| T11 | ACC-011: all six acceptance lines, including equal stamps giving the same result as 2.10.1's rule on the same inputs | no |
| T12 | ACC-012: `Messages`, `Weather`, `CheckForUpdatesAutomatically`, `ClockStyle` act without restart; `NotchOnlyPopups` on Linux X11 | Linux X11 for the last line |
| T13 | ACC-013: invalid picture dropped, name taken; equal stamps; status reaches friends; same name → nearby not restarted | no |
| T14 | ACC-014: 40/70, 300/500, streak days; old Holm shows today; no pop-out for synced friends; `2569-12-21` not rewritten | no |
| T15 | ACC-015: three acceptance lines, with a clock a day ahead | no |
| T16 | ACC-016: no friends → takes code; changed on A → B follows; unopenable + same → restored; race with friends → one asks | no |
| T17 | ACC-017: question once in three syncs; closed → card shows it; both answers, also with connection dropped | no |
| T18 | ACC-018: offline text; switched off; friends over limit named while a setting still arrives; clock back 2 h; German texts | no |
| T19 | ACC-020, ACC-021: fixtures of all five sections from 2.10.1 read and written byte-identical; five syncs with old Holm code record no stamp and write nothing; exactly 76 names | both systems for fixtures |
| T20 | ACC-023: 2FA entry, note, reminder, shelf, weather place absent from every opened section | no |
| T21 | ACC-022: damaged `settings.json` for 10 minutes sends nothing; after *Start fresh...* friends and profile return | no |
| T22 | ACC-024: draft of *Animations* and half-typed status survive a sync | no |
| T23 | ACC-025: `Dictation` from A starts nothing on B even after restart; `AllNotifications` opens no page | Windows for the page |
| T24 | ACC-019: the card's text about no reset | no |
| T25 | SET-018: `Messages`/`TeamsMessages`, `Beam`/`AirDrop`; `Ai` = `custom` kept, section not rewritten in five syncs | no |
| T26 | SRV-019: every sealed text written passes the rules of `formats-account.md` 6 in the fake | no |

The merge function M0 to M5 is pure; T10, T11, T13 to T15 run it table-driven, and a property test runs random
interleavings of two computers (one with 2.10.1's merge, ported in the test only) and checks that both end equal.

## Not in this document

- Byte layouts, key derivation, requests and server rules: `formats-account.md`. Sealing at rest and key life:
  `crypto.md`. Connections, proxies, certificates: `dialler.md`.
- The journal's file layout, atomic writes, `holm3.json`: `storage.md`. The write permit and the way back to 2.10.1:
  `first-start.md`.
- What a friend is told, requests, the "added you" note: `friends.md`. The card's place in the window and the question
  cards: `hub.md`. Trophy pop-outs: `hub.md` (HUB-025).
- Password change and recovery (ACC-019 option b or c): left out; they need new server rules.
- An end date for old Holm on the account (ACC-020): none is assumed; with one, the raw-text rules of W2 could go.
- Whether the live server rules equal `formats-account.md` 6 (owner's checks 1 and 2): not testable without contacting the
  service.
- ACC-015 owner question (friend removed elsewhere while signed out): the default (a) is built; M4 step 1 adds every
  friend here after a new sign-in, because `FriendsKnown` is empty.
