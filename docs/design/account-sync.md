# Account sync

Conflicts for the planner:

1. **Event and effect names** in *Inputs and outputs* are proposals; `events-and-effects.md` lists only the area
   `Account`. `crypto.md` already proposes `Account::Event::KeysDerived`; this document uses it.
2. **ACC-015 "what this computer learned from the friend goes up"** and **"a mere difference starts no writing"** pull in
   two directions. This document settles it with a mark per friend in `SyncStamps` (step M4): only a card that changed
   here since the last sync is written over the account's entry.
3. **ACC-017 and the friends list.** The chapter says the friends list does not sync while the question is open, and
   ACC-016 says the friend code taken from the account clears incoming requests. Both are kept: the identity step runs
   before the friends merge (S4).
4. **Where the merge reads and writes.** No area may use another (`events-and-effects.md`), yet the merge needs values that
   other areas hold. Proposal: the core root hands the handler of area `Account`, beside the operations and the scheduler,
   borrowed `Loaded` parts: the settings with the profile and identity members and the names held by the settings question
   (`storage.md` S3 step 15), and the friends. Their types are those of `holm-data`, so the merge in `holm-account` can
   take them (`crates.md`). M0 to M6 read them there and S5 changes them there. The identity state and the trophies are not
   borrowed: the area keeps the latest `Friends::IdentityState` and `TrophiesChanged` it heard (chosen over borrowing the
   hub's memory: `hub.md` already sends the fact, and no area reads another's state).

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
| `SignIn` | `Reading` (at start, until `account.json` and `holm3.json` are read, P1), `SignedOut(reason or none)`, `SigningIn(op)`, `AskingAfresh(session, vault_key)` (B4), `SignedIn { uid, email, data_key, id_token, expires }`, `Unreadable(Locked, Damaged or NoKey)` | yes; rebuilt from `account.json` |
| `Sync` | `Idle`, `Due(at)`, `Fetching(op)`, `Merging`, `Adopting(op)` (I2), `Storing` (J2), `Writing { op, left, round }`, `Blocked(reason)` | yes |
| `Again` | a flag: a change came while a sync ran, so another follows | yes |
| `Unsent` | a flag: the last sync ended without moving `LastSync` | yes; the start sync covers it |
| `Unstored` | a flag: the files of J1 could not be written | yes |
| `Round` | collisions in this sync, 0 to 4; 0 again each time the gate (S2) passes, kept when S3 is repeated | yes |
| `Deletion` | `None`, `Checking(op)` (D1), `Finishing` (a write is in flight), `Noting` (D2's save), `Running(step)` (D3) | yes; `AccountDeletion` stays |
| `Pending` | while `Unstored`: the journal of J1 with the `Old` values from before the first merge that was not stored | yes |
| `CodeQuestion` | `None`, `Open`, `Answered(Keep or Account)`: the ACC-017 question of this run; `None` again at every sign-out and sign-in | yes; asked again after a restart |
| `LastError` | the code and text shown on the card; emptied when a sync passes the gate (S2) and at every sign-in and sign-out | yes |

The data key, the ID token and the refresh token live only in `holm-account` values that are wiped when dropped
(`crypto.md` D16, D17). The password exists only inside the job that derives the keys. The keys (`AccountKeys`, wiping,
not formattable) pass through the core, which does not read them, to the account jobs; the vault key is wiped after the
vault is opened (`crypto.md` E), except in `AskingAfresh`, which needs it to seal the new vault and wipes it when that
state is left.

**On disk:**

| Where | What | Owner of the layout |
| --- | --- | --- |
| `account.json` | email, uid, sealed refresh token and data key, `LastSync`, and `State`: the memory of the last sync | `formats-account.md` 7 |
| `settings.json` | the settings themselves, profile, friends, identity members, `AccountHidden`, `AccountOffered` | `formats-files.md`, `storage.md` |
| `achievements.json` | counters, trophies, streak day | `formats-files.md` |
| `sync.journal` | a sync between its two writes | `storage.md` S8 |
| `holm3.json` `AccountDeletion`, `SignOutLeft` | ACC-007 and ACC-006 | `storage.md` S8 |
| `holm3.json` `SyncStamps` | object: key → time of the change, Unix ms. Keys: `setting:<account name>`, `profile`, `friend-added:<friend key>`, `friend-removed:<friend key>`, `friend-card:<friend key>` | this document |

`SyncStamps` is written by `storage.md` S5 like every `holm3.json` member, at the change, and only while `SignIn` is
`SignedIn` or `Unreadable`; a change made while signed out leaves no entry. This area keeps its own copy, read from
`Loaded(Holm3)`, and saves it as a member change of `holm3.json`, as it does `AccountDeletion` and `SignOutLeft`; a
`setting:` key has the account name, so the `settings.json` name of `KeptChanged` is mapped as in M1.1 and a name outside
the 76 is dropped. `friend-card` is set when a note from a friend
changes that friend's name, picture, status, colour or relay. An entry is removed only when its section (`setting:` →
`settings`, `profile` → `profile`, `friend-…` → `friends`) was merged in a round and then either needed no write or got
`SectionWritten`, and only if the entry still holds the value the merge of that round read (the round keeps a copy at S4;
a time in the future does not matter), also one whose value lost to the account; a change made while it wrote has raised the
entry and keeps it. An unreadable, skipped or too large section keeps its entries.
The entries are lost with `holm3.json`, and they are emptied when an old Holm has written last (`storage.md` S8); M0 then
stamps with the time of the sync.

**What `State` means.** It describes this computer after the last merge, not what the service holds: `SettingsValues` holds
the raw text of each **local** value after the merge (also where the account keeps another one, M1), `SettingsStamps` the
merged stamp; `ProfileHash` the hash of the local profile after the merge and `ProfileStamp` the winner's stamp;
`FriendsKnown` the friends here after the merge, `FriendsAdded` and `FriendsRemoved` the merged times. The members of a
part that was **not merged** (its section is `Unreadable`, or M4 is skipped by M4.8) are carried over from the old
`State` unchanged, so a later merge still sees what was changed here. All of this is stored
by J1 before anything is uploaded and is not changed by the uploads. What still has to go up is found again at every sync by
comparing the merge with what was read (W1), so a failed write is not forgotten. `IdentityFingerprint` alone records what
the service confirmed (I2). `IdentityStamp` is written with the time of the last identity upload and never read for a
decision.

## Inputs and outputs

All names are proposals for `events-and-effects.md` (conflict 1). Area `Account`.

**Intents** (from the account card and its questions):

| Intent | Carries |
| --- | --- |
| `SignUp { email, password, again, consent }` | the typed texts; the password as a wiped buffer |
| `SignIn { email, password, consent }` | the same |
| `SyncNow` | |
| `SignOutConfirmed` | *Sign out* of the question *Sign out?*; the UI raises that question itself (`hub.md` S4) |
| `DeleteConfirmed { password }` | *Delete* of the password question (D1), also raised by the UI |
| `DeleteFailureSeen` | *OK* on a failed deletion |
| `CodeQuestionShow` | the account card's button that brings the open question back (I3) |
| `Fold` / `Unfold` | the cross and *Sign in…* |
| `CodeAnswer(Keep or Account)` | the ACC-017 answer |
| `CodeQuestionLater` | Esc on the ACC-017 question (I3) |
| `StartAfresh` / `KeepData` | the two answers to "this account's data can't be opened by anybody" (ACC-005) |

**View.** `AccountView` (proposal) is one value; typed text, the open sign-out and password questions and *Read all* are page
state (`view-models.md`).

| Member | Holds | Set when |
| --- | --- | --- |
| `form` | `NoService`, `Folded`, `SignedOut`, `SignedIn` or `Unreadable` | U1; no card at all while `SignIn` is `Reading`; `SigningIn` and `AskingAfresh` count as `SignedOut`, never as `Folded` |
| `offer` | bool | from U2 until the Holm window closes or a sign-in succeeds; while `true`, *Not now* shows and `AccountHidden` does not fold the card |
| `busy` | none, `Creating`, `SigningIn` | while `SigningIn` |
| `message` | none or text, in red | a failed check or sign-in, the reason of a forced sign-out, O3, a wrong password of D1; cleared by the next `SignUp`, `SignIn` or `DeleteConfirmed` |
| `afresh` | bool: the question of B4 with *Start afresh* and *Cancel* | while `AskingAfresh` |
| `email` | text or none | `SignedIn` |
| `state` | `Syncing`, `Problem(text)`, `Synced(time)`, `NotYet`, in this order of precedence | `Syncing` while `Sync` is `Fetching`, `Merging`, `Adopting`, `Storing` or `Writing`; `Problem` = `LastError` |
| `code_question` | none, or `{ card: bool }` | some while `CodeQuestion` is `Open`; `card` is `true` until `CodeQuestionLater` and again after `CodeQuestionShow`; with `card` `false` the account card shows the question in place |
| `deleting`, `delete_failed` | bool; none or the reason | `Deletion` not `None`; D5 and S2 step 5, until `DeleteFailureSeen` |
| `unreadable` | `{ text, try_again, start_fresh, sign_out }` | `Unreadable`, U5; *Try again* and *Start fresh...* send the data area's `Data::TryAgain(Account)` and `Data::StartFresh(Account)` (`storage.md`) |

A view with `code_question` is built whenever the Holm window is open (`view-models.md` B1).

**Events:**

| Event | Sent by | Meaning |
| --- | --- | --- |
| `KeysDerived(OpId, AccountKeys)` | crypto job (`crypto.md` F18) | sign-in secret and vault key |
| `SignedIn(OpId, Session)` | account job | uid, email, ID token, refresh token, expiry |
| `VaultRead(OpId, VaultDoc)` | account job | `Opened(data_key)`, `Missing { update_time or none, has_sections }`, `Refused` |
| `VaultWritten(OpId)` / `VaultCollided(OpId)` | account job | the service confirmed the vault, or someone else wrote it first |
| `Fetched(OpId, vault_exists, [SectionRead; 5])` | account job | per section: `Missing { update_time or none }` (a document without `data` has one, `formats-account.md` 4.5), `Opened(typed value, raw texts, update_time)`, `Unreadable(cause, update_time)` |
| `SectionWritten(OpId, section, update_time)` | account job | the service confirmed one write |
| `SectionCollided(OpId, section)` | account job | `FAILED_PRECONDITION`, `ALREADY_EXISTS` or `NOT_FOUND` on a write |
| `TokenRenewed(OpId, tokens)` | account job | a new ID token and perhaps a new refresh token |
| `Deleted(OpId, step)` | account job | one step of D3 is done |
| `SectionTooLarge(OpId, section)` | account job | the sealed text is over its limit and was not sent (W6) |
| `Failed(OpId, AccountError)` | account job | a code from `formats-account.md` 4.6, or `Offline`, `Local(cause)` |
| `Timer(Account(key))` | main loop | keys `Start`, `Change`, `Hourly`, `Offer` |
| `Data` events of `storage.md` | disk thread | `Loaded`, `LoadFailed`, `SetAside`, `Written`, `SaveFailed` for `Settings`, `Account`, `Trophies`, `Holm3`; `Removed` for `Account`. A save of `account.json`, a `SaveTogether` order, `Remove` and the save of `AccountDeletion` (D2) carry an `OpId` that each of their answers repeats (*proposal*), so the area knows which of them answered. `Loaded(Account)` and a failed removal carry the SHA-256 of the file as the disk thread last read or wrote it (*proposal*) |
| fact `Friends::IdentityTaken(bool)` | friends area | the end of `crypto.md` A.7, for `Adopting` |
| fact `Friends::IdentityState(None, Waiting, Loaded { key, topic, identity: Arc<Identity> }, Unopenable { topic or none, why })` | friends area | the local state of I1; the area keeps the latest one and with it the `Arc`, which it gives to the upload of the identity (*proposal*: `identity`) |
| fact `Data::FreshSettingsWanted` (*proposal*) | data area | the confirmed *Start fresh...* for `settings.json` while signed in (S2) |
| fact `Friends::AccountIdentityWanted` | friends area | the user chose *Take the identity from my Holm account* (`crypto.md` A.4), offered only when the last fetch held an identity section: sets `CodeQuestion = Answered(Account)` and syncs as `SyncNow` |
| fact `TrophiesChanged { counters, unlocked, streak_day }` | `hub.md` | the area keeps the latest one; M3 computes from that copy. `counters` and `unlocked` are ordered lists of (name, value) in the order of `achievements.json` (`formats-account.md` 5, order rule) |

**Facts this area hears** (proposals where marked):

| Fact or event | From | Used for |
| --- | --- | --- |
| `Started`, `Ending` | program | U2, P1; state tables |
| `PermitChanged(Open)` | `first-start.md` | U2, S1, S2 |
| `KeptChanged(Setting(name), Profile, FriendAdded(key), FriendRemoved(key), FriendCard(key) or Trophies)` (*proposal*) | the owner of the value, at the change: the function that changes a setting (`Setting`), `friends.md` (`Profile` on `ProfileApplied`, and the three friend kinds), `hub.md` (`Trophies`). Never for a change that a sync brought, nor for the friends counter alone | `SyncStamps` (M0) and S1 |
| `IdentityChanged` | `friends.md`, `crypto.md` A | S1 |
| `SettingWritten(name, origin)` not of origin `Synced` (*proposal*) | `Setting::Set`, whoever called it | S1 while `Unsent` |
| fact `HubWindow(Closed, ..)` | `hub.md` | ends a running sign-in (U1), `AskingAfresh` (B4) and the offer (U2; *Not now* and its cross send `Close`, `hub.md` S2.7) |

**Facts this area sends** (core-internal): `SignedIn(bool)` on every change, true in `SignedIn` only, to `friends.md`; in the same call as the merge (S5), without waiting for the disk, to `hub.md`
and `friends.md`,
`SettingsSynced(changed names)` (`hub.md` passes it on as `SettingsChanged(names, Synced)`; this area sends no
`SettingsChanged` itself; the names are `settings.json` member names, `ProfileName`, `ProfileStatus`,
`ProfileColor` and `ProfilePicture` among them when M2 took the account's profile); likewise at S5, to `hub.md`, `TrophiesSynced(merged counters, unlock times, streak day)`, whose values are those of
M3 computed from the latest `TrophiesChanged`; `OpenWindow(Hub(profile))` for the offer (U2) and the question (I3);
`Account::IdentityOffered(bool)` to the friends page, after every fetch: whether the account holds an identity;
`Account::FriendsMerged { identity_taken, added, removed, updated, tell }` to `friends.md`, at S5 when M4 changed the
list here, or when `tell` is not empty, or after A.7: the keys that came, went or got other card data, and the friends to
send the "added you" note. The list itself is already the merged one (S5), so `friends.md` does not save it again. For
`added` it does what it does for a new friend, without a note unless the key is in `tell`. For `removed` it drops what it
holds for that friend and sends that friend nothing; it sends no `FriendRemoved`, so the conversation stays on this
computer. Then it sends `FriendsChanged` and a quiet `FriendsCount`. `Account::TakeIdentity { identity, server }` to
`friends.md` (*Taking*, `crypto.md` A.6).

**Effects:**

| Effect | Target | Meaning |
| --- | --- | --- |
| `Job(Derive { email, password })` | `Job` | `crypto.md` E |
| `Job(Account(op))` | `Job` | `SignUp`, `SignIn`, `ReadVault`, `WriteVault`, `Fetch`, `Write { section, plain, precondition }`, `Renew`, `DeleteSection`, `DeleteVault`, `DeleteUser`; what each carries is below |
| `Disk::Save(Account, …)` | `Disk` | `account.json`, written at once |
| `Disk::SaveTogether([journal, settings, account])` | `Disk` | the pair of architecture 7.7, J1 |
| `Disk::Remove(Account)` | `Disk` | deletes `account.json`, queued behind every save of it |
| `Disk::Save(Holm3, …)` | `Disk` | `SyncStamps`, `AccountDeletion`, `SignOutLeft` |
| `Cancel(OpId)` | the job | sign-out, window closed during a sign-in |
| `Friends(…)`, `Hub(…)`, settings apply | core-internal | M6, I4 |

The account job runs in the program crate (architecture 4.5): it opens connections through the dialler (`dialler.md`,
fixed hosts), sends the requests of `formats-account.md` 4, and seals and opens through `holm-account`. It holds no
state between two operations except a reused connection. So each operation carries all it needs: `SignUp` and `SignIn` the
email and the sign-in secret; `ReadVault` and `WriteVault` the ID token, uid, vault key, for a write the data key to seal
and the precondition (the core draws a new data key from the call's seed, `crypto.md` E.4); `Fetch` the ID token, uid and data key; `Write` those three, the section's plain JSON as the core
built it (a wiped buffer) and the precondition; for the identity section, in place of the plain JSON, a clone of the
`Arc<Identity>` of the latest `IdentityState`, the relay address (`FriendsServer` of the borrowed settings) and the
stamp, from which the job builds the JSON of `formats-account.md` 5.5 (`to_pkcs8`, `crypto.md` F2); `Renew` the refresh token;
the three deletes the ID token and, for the two documents, the uid. `ReadVault` answers `Missing` with `has_sections` by
reading the five sections itself. The disk thread seals and unseals the two sealed members of `account.json`
(`storage.md` S7), so the core and the jobs see the opened values only. The core keeps the `OpId` of every job that runs, and cancels them one by one.

## Steps

### N. Never contact the service

N1. If the build has no service details, or the program runs as self-test, no account job is ever started. In a build
without service details the card shows "The Holm account isn't part of this build." and every intent of the card except
`Fold` is ignored. The self-test runs no core: its `account.png` is a hand-written view of the signed-out form (`ci.md`
S3). An automated test never
reaches the live service: its account jobs run only against the account fake or a local emulator (`ci.md` N).

### U. The card

U1. The card has four forms (ACC-001): signed out (the form, title "Your Holm, on every computer"), folded (one line
"Holm account: keep your settings and friends on every computer." with *Sign in…*), signed in (email, the sync state,
*Sync now*, *Sign out*, *Delete account…*, what the account keeps), and the build form of N1. `Fold` sets
`AccountHidden` = `true` through the click function; `Unfold` sets it `false`. While `SigningIn`, the buttons are off and
"Creating your account…" or the sign-in line shows. Closing the Holm window sends `Cancel` for a running sign-in.

U2. Offer (ACC-002). The conditions are looked at when `SignIn` leaves `Reading` (P1), when `settings.json` becomes
`Loaded` and on `PermitChanged(Open)`. The first time that `AccountOffered` is `false`, settings are `Loaded`, the build has
the service, `SignIn` is `SignedOut` and the permit is `Open` or the start is `New`: arm
`Account(Offer)` 4 s, `Once`, tolerance 0 (the save of `AccountOffered` waits for the permit). When it fires and the
conditions still hold: set `AccountOffered` = `true` (saved), then open the Holm window on *Profile* (fact
`OpenWindow(Hub(profile))`) with the whole form and *Not now*, also when the card was folded. Its cross (tip "Not now") and the button mean *Not now*
(`hub.md` sends `Close`): the window closes, `AccountHidden` is not changed. The card stays the offer while the window is open,
whatever page is visited. This is what 2.10.1 does; whoever has had the offer has `true` and gets no window.

U3. Consent (ACC-003). The box is checked before anything is sent; not ticked: "Tick the box once you've read what the
account keeps."

U4. No reset (ACC-019). The full statement and the fifth short line say that a forgotten password cannot be reset; the
statement adds that a computer still signed in keeps syncing and can delete the account. There is no button for a reset or a
change of password or email. Why there is none is what the statement's paragraph "Encrypted here first" says: the password
never leaves the computer and only the key made from it opens the data.

U5. Texts. They are those of 2.10.1 except the marked correction; `hub.md` places the card under the profile editor.

- Signed out: title "Your Holm, on every computer" with a cross ("Close", which folds); "Sign in to sync settings, profile,
  friends and achievements."; fields "Email", "Password (at least 10 characters)", "Password again (new account only)";
  box "I have read what the account keeps (below) and agree"; message line; buttons *Create account*, *Sign in* (and
  *Not now* in the offer). While `SigningIn`: "Creating your account…" or "Signing in…".
- Below it, a second card headed "What the account keeps" with five lines: "Settings, profile, achievements and friends, the
  same on every computer" / "Encrypted on this computer first: Firebase (Google) can't read it" / "Stored in Zürich; the
  service sees your email address" / "Notes, reminders, chats and files stay on each computer" / "A forgotten password can't
  be reset"; then *Read all* / *Show less* and the full statement:

  > A Holm account is optional. It keeps your settings, profile, achievements and friends the same on every computer you sign
  > in on.
  >
  > What goes into it: the settings that mean the same everywhere (switches, clock, quiet hours, quick reactions, muted apps,
  > the people allowed through quiet hours, which AI app you chose), your profile (name, status, color, picture), your
  > achievements, your friends list, and your friends key and inbox, so friends reach you with one friend code on every
  > computer.
  >
  > Encrypted here first: your password never leaves this computer. Holm makes two keys of it; Firebase (Google) gets one to
  > check your sign-in, the other opens your data and stays on your computers. The account service stores your email address,
  > when you sync, how large the sealed data is, and sealed data it can't read. Firebase sees your IP address, as any web
  > service does.
  >
  > Stays on this computer: notes, reminders, the shelf, chats, files, where the notch sits and on which display, the weather
  > place and an AI program you picked by hand.
  >
  > Where: Google Firebase. The data is stored in Zürich, Switzerland (europe-west6); sign-in is run by Firebase
  > Authentication.
  >
  > You can delete the account and everything in it here at any time. A computer that is still signed in keeps syncing and can
  > delete it. A forgotten password can't be reset: the account's data is then lost, each computer keeps its own.

  The correction (*proposal*, ACC-003) is the added items in "What goes into it", "how large the sealed data is", "an AI
  program you picked by hand" in place of "your AI app", and the sentence about a signed-in computer. The website's privacy
  page gets the same account paragraph before the release that ships this.
- Signed in: the email (or "Signed in"); one state line: "Syncing…", the problem in red, "Synced " + `d MMM, HH:mm`, or
  "Not synced yet"; "Syncs settings, profile, friends and achievements. Data is encrypted before upload."; *Sync now* (off
  while syncing), *Sign out*, *Delete account…* (red). A second card "What the account keeps": "Settings that mean the same
  on every computer" / "Your profile: name, status, color and picture" / "Your achievements" / "Your friends and your friends
  key", then "Notes, reminders, the shelf, chats and files stay on each computer."
- Questions: *Cancel* / *Sign out*; *Cancel* / *Delete*; a failed deletion has *OK*.
- `Unreadable`: the card shows the text of P2 with *Try again* (`Locked`), or *Try again*, *Start fresh...* (`storage.md`
  S6; afterwards signed out) and *Sign out* (`Damaged`, `NoKey`).

### A. Create an account (ACC-004)

A1. Checks, in this order, before anything else: email trimmed has `@` and at least 5 characters ("Type your email
address."); password at least 10 UTF-16 units of the text as typed, before NFC (ACC-004; `formats-account.md` 2.2) ("The password
needs at least 10 characters."); both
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

B4. `Missing`: the job has also read the five sections (`has_sections`). Without any: make a data key and `WriteVault` with
the precondition of that read. `VaultCollided`, or a refusal `PERMISSION_DENIED` on this write that stays after the one renewal of P4: read again (B3), at most 4
times, and take the stored vault. While that read still finds no vault, write again with its precondition and the same
data key; if the fourth write fails the same way: "The Holm account service answered with an error
(`<code>`).", nothing stored. With sections, nobody can open them: `SignIn = AskingAfresh`, and the form shows "This
account has data that can't be opened. Start it afresh?" with *Start afresh* and *Cancel*. `StartAfresh` first reads the
vault again (`ReadVault`), because another computer may have made one while the question stood. A vault there is taken as in
B3 (`Opened`: signed in, nothing deleted; `Refused`: its message, nothing deleted). A failed read deletes nothing. Only with
no vault are the five sections deleted, one after another in the order of D3, and then the new vault written as above; a stop in between leaves sections without a vault, and the next sign-in asks
again. `KeepData`, or closing the window: nothing is written, signed out.

B5. As A4. The first sync after a sign-in is a **first sync**: `State` is empty, so M0 to M4 let the account win where
the chapter says so.

### P. Staying signed in (ACC-008)

P1. At start, `storage.md` S3 reads `account.json` and `holm3.json`. `SignIn` stays `Reading`, and the window shows no
account card, until both have answered; `account.json` is not acted on and no gate (S2) passes before `holm3.json` is
`Loaded` (a damaged one is set aside and a new one begun, which counts, `architecture.md` 7.5). While `holm3.json` fails for
a passing cause, `SignIn` is `Unreadable(Locked)`. `Loaded` with a uid and both sealed members
opened: `SignIn = SignedIn` with no ID token yet. A missing file or `Uid` null: `SignedOut`, also the `Loaded` that follows
`SetAside(Account)` after *Start fresh...* (then `SyncStamps` is emptied and `CodeQuestion = None`).

P2. `LoadFailed` that is passing (`Busy`, `NoRights`, `Link`, `NoFolder`): `Unreadable(Locked)`, retried after 1, 5 and 30 s, then every 5 minutes (`storage.md` S3 step 4); the card shows
"Holm can't read your sign-in." until it works. `Damaged` or `TooLarge`: `Unreadable(Damaged)`; `NoKey`: `Unreadable(NoKey)`; in both the file is kept and the
card shows "The account's data couldn't be opened. Sign out and in again." Sealed members that do not open (also `null`,
empty or a data key that is not 32 bytes, `formats-account.md` 7) are `Damaged`. No sync in any `Unreadable`
state. When the file becomes readable, a sync is due 5 s later.

P3. `holm3.json` `SignOutLeft` with the SHA-256 of the current `account.json`: treat as `SignedOut` and try to delete the
file again (O3). Another SHA-256: the entry is dropped and the file is used.

P4. Before a Firestore request, if the ID token is missing or expires within 2 minutes, `Job(Renew)` first. `user_id`
different from the uid: `SignedOut(Other)`, shown as "You were signed out. Sign in again.". A new refresh token while `SignedIn`: `account.json` is saved at once; the sync goes on only
after `Written`. On `SaveFailed` the sync ends (`Idle`, `Unsent` set, the storage message), the new token stays in memory
and the disk thread tries the save again. A failed save of `account.json` for `LastSync` or `IdentityFingerprint` alone
(S8, I2) changes no state: the storage message shows and the disk thread tries again. While `SigningIn` or `AskingAfresh` it is kept in memory and A4 writes the newest one; the tokens of D1's
fresh sign-in are never saved. A Firestore answer `UNAUTHENTICATED` or `PERMISSION_DENIED` on a token Holm believes valid: renew once and
repeat the request once (ACC-018, changed clock).

### S. One sync (ACC-009, ACC-010, ACC-022)

S1. **When.** A sync is due 5 s after `Open` of the write permit (`first-start.md`), right after a sign-in, every hour
(`Hourly`, `Every(1 h)`, tolerance 5 s, armed while signed in and the permit is `Open`), 8 s after the last change to something the account keeps (`Change`, re-armed
at each change, tolerance 0), and on `SyncNow`. A change is a `KeptChanged` or `IdentityChanged` fact (*Inputs and
outputs*): one of the 76 settings changed to a value that differs from `State.SettingsValues`, a profile edit, a friend
added or removed, a friend card changed by a note from that friend, a counter, trophy or streak day changed, a change of
identity. Any other save starts nothing, and what a sync itself applies starts nothing. While `Unsent` is set,
`SettingWritten` of any change not made by a sync arms `Change` too, also one from the notch's menu. While `Blocked`,
a part becoming `Loaded` (*Try again*, *Start fresh...*) or the permit becoming `Open` arms `Change`.

S2. **Gate**, checked in this order when the timer fires. A failure of checks 1 to 5 sets `Sync = Blocked(reason)`; the
card adds a line only for checks 3 and 5 (for 1 and 2 its form already says it; for 4 it shows the last state). Check 6
only sets a flag:
1. N1 holds: nothing.
2. `SignIn` is `SignedIn`.
3. `settings.json` (the friends are part of it) and `achievements.json` are `Loaded` (ACC-022); `Failed` stops here: "Holm couldn't read
   this computer's data, so it doesn't sync." *Sync now* does not pass this gate. After *Start fresh...*
   (`storage.md` S6) the part is `Loaded` with defaults, and this computer joins like a new one. For `settings.json` while
   signed in, the data area does not send `Disk::SetAside` itself but the fact `Data::FreshSettingsWanted`: this area
   cancels a running sync (as D2), empties `SyncStamps` and saves `account.json` with an empty `State`; on that `Written`
   it sends `Disk::SetAside(Settings)`, so a stop never leaves default settings beside an old memory. This save of
   `account.json` is allowed while `Settings` is `Failed`, because it is not a save of that part. If it fails, nothing is
   set aside and the user reads the storage message. While `SignIn` is `Unreadable`, *Start fresh...* for `settings.json`
   is not offered. A `settings.json` that was simply not there is the same case: when `Loaded(Settings)` says there was no
   file (*proposal*) and the uid is set, the same empty `State` is saved and `SyncStamps` emptied before any gate passes,
   so missing friends are not taken for removed ones.
4. The write permit is `Open` (`first-start.md`).
5. `AccountDeletion` (from the loaded `holm3.json`, P1) names this uid: no upload; the card shows the open deletion (D5).
   After a restart no reason is stored, so the line is "Couldn't delete the account" alone.
6. Another sync runs: set `Again` and stop.

S3. **Read.** `Again` is cleared. `Job(Fetch)`: the vault document and the five sections in parallel. Only when all six
answers are in is anything used. Nothing is written when:
- there is no vault: "This Holm account no longer exists.", `SignIn` stays until the user signs out (ACC-007 on another
  computer);
- sections exist and none of them opens with the held data key, or none exists although `LastSync` is not null: the account
  was started afresh elsewhere or is being deleted: "The account's data couldn't be opened. Sign out and in again."

S4. **Merge** on the main thread, on the borrowed parts of conflict 4: the identity step first (I1, I2). If it takes the account's identity, the round stops
here (`Adopting`). Otherwise a pure function `merge(local, state, remote, now) -> Outcome` with `Outcome` = new local
values, the sections to write with their texts, the new `State`, the list of changed names and the friends to tell. M0 to
M4 are its parts. It takes only `Loaded` parts (architecture 4.5).

S5. **Apply and store.** In the same call as the merge: M6 changes the values in memory, J1 sends the files, and the facts
`SettingsSynced`, `TrophiesSynced` and `FriendsMerged` go out. Their owners act at once, also when the save then fails: the
values are the ones in memory, and the files are sent again (`Unstored`).

S6. **Wait** (`Storing`) until J1's files are `Written`.

S7. **Write** each section of the outcome, in the order `identity`, `friends`, `profile`, `settings`, `achievements`,
one after the other, each with the precondition of its own read (`formats-account.md` 4.5). The job checks the size (W6);
`SectionTooLarge` goes on with the next section like `SectionWritten`, and S8 counts it.

S8. **End.**
- All written (or nothing to write), no section `Unreadable` or too large, no setting held (M1.8), the friends merged (M4
  not skipped), and `CodeQuestion` not `Open`: `LastSync` = now in seconds, `account.json` saved, `Unsent` cleared, the card shows "Synced 5 Jan, 14:30"
  in local time.
- All written but one of those conditions fails: `LastSync` stays, `Unsent` is set, the card shows that message or question, or
  else the last "Synced" time.
- `SectionCollided`: `Round` + 1; below 4 start again at S3 (all six read again); at 4 the sync ends without "Synced",
  `LastSync` stays, `Unsent` is set, the card shows the last time, and `Change` is armed 8 s.
- `Failed`: the card shows the text (*When something goes wrong*); `Unsent` is set; sections already written stay written;
  nothing is rolled back here. The next try is the next change, the next hour or *Sync now*.

`SyncStamps` is pruned per section as the writes are confirmed (*State*).

At every end, if `Again` is set, clear it and arm `Change` 8 s.

### State table of a sync

Events: Due = `Change`/`Hourly`/`Start` timer or `SyncNow`; Fetched; Stored = J1's last `Written`; NoStore = a `SaveFailed`
of J1; Identity = `IdentityTaken`; Written = `SectionWritten` or `SectionTooLarge`; Collided; Failed; Change = a
change of S1; SignOut; Ending.

| State | Due | Fetched | Stored | NoStore | Identity | Written | Collided | Failed | Change | SignOut | Ending |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Idle` | gate S2 → `Fetching` or `Blocked` | ignored (old op) | ignored | set `Unstored` | ignored | ignored | ignored | ignored | arm `Change` 8 s → `Due` | → O1 | nothing |
| `Due(at)` | gate S2 | ignored | ignored | set `Unstored` | ignored | ignored | ignored | ignored | re-arm 8 s | disarm → O1 | nothing; goes up at next start by the comparison of M0 |
| `Fetching(op)` | set `Again` | S4 → `Merging` | ignored | set `Unstored` | ignored | ignored | ignored | → `Idle`, show error | set `Again` | `Cancel(op)` → O1; the answer is dropped | `Cancel(op)` |
| `Merging` | one call: the next state is `Adopting`, `Storing`, `Writing` or `Idle` | | | | | | | | | handled after the call | runs in one call |
| `Adopting(op)` | set `Again` | ignored | ignored | ignored | done: S3 again, same `Round`; failed: → `Idle`, A.7's message | ignored | ignored | ignored | set `Again` | → O1; the friends area hears `SignedIn(false)` and stops A.7 unless its writes are queued | A.7 step 7 |
| `Storing` | set `Again` | ignored | after a resend of `Pending`: → `Fetching`; else → `Writing` or S8 | → `Idle`, storage message, set `Unstored` | ignored | ignored | ignored | ignored | set `Again` | → O1; queued saves finish before the removal of O2 | J3 at the next start |
| `Writing` | set `Again` | ignored | ignored | ignored | ignored | next section or S8 | S8 collision rule | → `Idle`, show error | set `Again` | `Cancel(op)`; no further section → O1 | `Cancel(op)`; here is already consistent |
| `Blocked(r)` | gate S2 again | ignored | ignored | set `Unstored` | ignored | ignored | ignored | ignored | arm `Change` | → O1 | nothing |

A renewal (P4) is part of `Fetching` and `Writing`: the sync stays in its state with the request held, `TokenRenewed`
sends it, and a flag on the held request keeps it from being renewed twice. In every other state `TokenRenewed` only
stores the tokens.

A resend and the disk thread's own retry of the failed save cannot harm each other: a newer pending save replaces the
older (`storage.md` S4).

While `Unstored` is set, the next sync that passes the gate first sends J1's three files again, as `Pending` holds them:
`Old` from before the first merge that was not stored, `New`, `State` and `Account` as now in memory. The state is
`Storing` while they are written; it reads (S3) only after they are `Written`; then `Pending` is dropped. Sign-out drops it too.

### State tables of signing in and deleting

| State | `SignUp` / `SignIn` | job answer (`KeysDerived` to `VaultRead`, `VaultWritten`, `Written(Account)`) | `Failed` or `SaveFailed` | `StartAfresh` | `KeepData` or window closed | `SignOutConfirmed` | `account.json` read | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Reading` | not offered | ignored | ignored | not offered | nothing | not offered | P1 to P3 → `SignedOut`, `SignedIn` or `Unreadable` | nothing |
| `SignedOut` | A1 → `SigningIn` | ignored | ignored | ignored | nothing | not offered | ignored | nothing |
| `SigningIn(op)` | ignored | next step of A or B, also `Deleted(step)` in B4; `Written` → `SignedIn`; B4 with sections → `AskingAfresh` | → `SignedOut`, message on the form | ignored | `Cancel(op)`, wipe → `SignedOut`; ignored once the save of A4 is sent | not offered | ignored | `Cancel(op)` |
| `AskingAfresh` | ignored | ignored | → `SignedOut`, message | B4 → `SigningIn` | wipe → `SignedOut` | not offered | ignored | wipe |
| `SignedIn` | not offered | `VaultRead` ignored | as S and P4 | ignored | nothing | → O1 | ignored | nothing |
| `Unreadable` | not offered | ignored | ignored | ignored | nothing | → O1 (`Damaged`, `NoKey`) | P1 to P3 | nothing |

| `Deletion` | `DeleteConfirmed` | `SignedIn` (D1) | answer of the write in flight, or its time-out | `Written(Holm3)` | `Deleted(step)` | `Failed` or `SaveFailed` | `SignOutConfirmed` | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `None` | → `Checking` (only while `SignedIn`) | ignored | ignored | ignored | ignored | ignored | O1 | nothing |
| `Checking(op)` | ignored | D2 → `Finishing`, or `Noting` if no write is in flight | the sync goes on as usual | ignored | ignored | → `None`, message of B2 or D5 | `Cancel(op)` → `None`, O1 | `Cancel(op)` |
| `Finishing` | ignored | ignored | no further section; `AccountDeletion` saved → `Noting` | ignored | ignored | the failed write counts as answered | → `None`, O1 | nothing |
| `Noting` | ignored | ignored | ignored | D3 → `Running` | ignored | → `None`, D5, nothing deleted | → `None`, clear `AccountDeletion`, O1 | nothing; D5 after restart |
| `Running(step)` | ignored | ignored | ignored | ignored | next step, or D4 → `None` | → `None`, D5 | → `None`, clear `AccountDeletion`, `Cancel`, O1 | `Cancel`; D5 after restart |

### M. The merge

**M0. Stamps.** A value has a local change when it differs **by value** from what `State` recorded
(`formats-account.md` 7; an `account.json` of 2.10.1 may hold another text form of the same value); a name missing from `State`
(first sync, or a name new to the memory) has stamp 0 whatever `SyncStamps` says. An unchanged value has its stamp from
`State`. For a changed one the stamp is taken from `SyncStamps` if present, else the time the sync notices it, and raised to
at least the replaced stamp + 1, so a later change here always beats what it replaces, whatever the clock (ACC-011).
This area writes `SyncStamps` when it hears `KeptChanged`: `max(now, current stamp + 1)`, where the current stamp is the
larger of the key's entry in `SyncStamps` and the time `State` records for it (`SettingsStamps`, `ProfileStamp`,
`FriendsAdded`, `FriendsRemoved`; `friend-card` has only the entry).

**M1. Settings** (ACC-011, SET-018). For each of the 76 names, in the order of `formats-account.md` 5.1:
1. Local text = the relaxed JSON of the current setting (the account name maps `Messages` to `TeamsMessages` and `Beam`
   to `AirDrop`). Local stamp = M0.
2. Remote: the value's raw text and stamp (missing stamp = 0). The remote wins if it has the name and
   `remote stamp > local stamp`, or the stamps are equal and (local stamp = 0, or the remote raw text is larger than the
   local text by UTF-16 unit order).
3. An account value that does not read in the setting's kind, or has another kind than in 2.10.1, is kept: when this
   computer has no local change, or the account's side wins by step 2, the merged section holds the account's raw text and
   stamp untouched and nothing changes here. Only a local change that wins by step 2 replaces it.
4. `Ai`: a local `custom` is never replaced and never written; the merged section keeps the account's `Ai` text and stamp,
   and writes the text `"custom"` with stamp 0 when the account has none, as 2.10.1 does (`null` would switch the AI
button off on a joining computer). A remote `custom` is never taken over and is kept as in step 3.
5. A value that defaulted on read (`storage.md` S3) is not a local change and has stamp 0, so the account's value
   wins. If the account has none, the section still needs the name (W4), so the default goes with stamp 0, where any
   change anywhere beats it; that is not sending it as a change (ACC-022).
6. Otherwise, a winning remote changes the setting (M6) if the value differs, and its name goes into the changed list.
7. Merged value per name: the winner's raw text (the account's when steps 3 or 4 keep it). Merged stamp: the winner's.
   `State` gets the **local** text after this merge and the merged stamp.
8. A name held by the unanswered settings question (`storage.md` S3 step 15) takes no part: nothing changes here, its
   `SyncStamps` entry and its `State` members stay, and the merged section keeps the account's text and stamp. If the
   account lacks the section or the name, the whole settings section is not written in this round. After *Apply* the next
   sync treats the name like any other.

**M2. Profile** (ACC-013). Local hash and stamp: as M0 with `ProfileHash` (`formats-account.md` 5.3); `ProfileHash` null
means first sync, stamp 0. The remote profile is first cleaned as `formats-account.md` 5.3 and 5.6 (a part that fails is
not used and counts as empty in the cleaned profile, the rest is used; a bad picture means no picture, ACC-013). If the cleaned remote hashes as the local one, nothing changes and the account's section is kept.
In that case nothing is written and `ProfileStamp` takes the
account's stamp, whatever this computer's was (a later stamp alone is no difference for the profile, W1).
Otherwise the remote wins if its stamp is larger, or the stamps are equal and the local stamp is 0 or the hash of the remote
**as received** is the larger (2.10.1's rule). Exception (*proposal*, ACC-013 option a): on a first sync, a remote profile
whose four members are all null or empty does not win; the local one goes up, with the stamp raised to the remote
stamp + 1, so that a computer still holding the empty profile takes it. A winning remote is applied cleaned, and its
section is not written back, so a part left out stays in the account: at the next sync the cleaned remote equals the local
one. The profile section is written only when the local one wins. The profile goes to friends (`friends.md`) and to nearby
(`transfer.md`); nearby discovery restarts only if the name changed.

**M3. Trophies** (ACC-014). Per counter the higher value; per trophy the earlier time (seconds); the later of the two
streak days by text order, counting only a day that is a Gregorian `yyyy-MM-dd` not after tomorrow (by the local calendar). An unusable remote
day is not used here; when the section is written, the account's day is written back unchanged if it is later by text
order, so the section is not rewritten for it alone. Names this version does not know are kept. Trophies that arrive
are marked quiet: `hub.md` shows no pop-out for them, nor for trophies that follow from friends that M4 brought. The
friends counter is never lowered, and a change of it alone is not a change of S1.

**M4. Friends** (ACC-015). With canonical keys (`formats-account.md` 5.4):
1. The local side of each key is `State`'s `FriendsAdded` and `FriendsRemoved` plus the local changes since the last sync: a key present here and not in `FriendsKnown` is added at `max(friend-added stamp
   or now, its removal time + 1)`; a key in `FriendsKnown` not present here is removed at `max(friend-removed stamp or now,
   its added time + 1)`. "Its removal time" and "its added time" are the later of `State`'s and the account's.
2. Remote entries pass the checks of 5.4 in order; a failing entry is skipped and stays in the account.
3. Per key: latest `Added` and latest `Removed` of both sides. A friend with no removal time counts, whatever `Added`
   is (0 too). Otherwise it counts if added is later than removed; equal times mean removed.
4. Result: local friends that count, in local order, then new ones in the account's order. A key blocked here
   (`friends.md` B2) is not added: its account entry stays as it is, it is not in `FriendsKnown`, and it is no removal. A local friend with no
   canonical key stays here as it is, takes no part in steps 1 to 6 and is in no section and not in `FriendsKnown`. For a
   friend already here without a `friend-card:<key>` entry,
   only a missing picture, status or colour is filled from the account. A card with a `friend-card:<key>` entry in
   `SyncStamps` is not filled (a picture or status the friend removed stays removed): this computer's name, picture, status, colour and relay are written into the merged entry (`Added` is that
   of step 3); otherwise the account's entry is written back as it was read, with `Added` replaced where step 3
   gives another time (bytes: `formats-account.md` 5.4).
5. `Removed` is written as 5.4 says (365 days, not for friends that count).
6. The section is written only if the set of counting friends, an `Added` time, a `Removed` time or a marked card differs
   from the account's by value; order alone, the cleaning of step 2 and leaving out a `Removed` time over 365 days old are not a difference.
7. Not synced: verified marks, block list, chats (`friends.md`).
8. While `CodeQuestion` is `Open`, or I2 says the friends wait, M4 is skipped and the friends section is not written.

**M5. Identity** (ACC-016). Steps I1 to I5; they run before M1 to M4 (S4).

**M6. Applying** (ACC-012, ACC-024, ACC-025).
1. Every changed setting goes through the same function as a click in the Holm window, (`Setting::Set`) with origin `Synced`, which raises no
   `KeptChanged` and adds no `Disk::Save` of its own: J1 carries the file. One that fails is logged and does not stop the others.
2. That function makes each setting act at once, as `storage.md` and the owning documents say for a click: notification
   reading, forecast, update timer, clock, AI button, reminders, start page, bounce, volume and media keys on Linux.
3. With origin `Synced` the function cannot start a program, open a system page, ask for a permission or offer a
   download: those effects need a proof value only a user intent carries (architecture 4.5). `Dictation` switched on by a
   sync stays on but, unless already confirmed on this computer, waits for one click here (`tools-outside.md`; the answer
   is in `holm3.json` `Answers`, not synced). `AllNotifications` switched on by a sync acts at once where access is already
   there, and waits for the click only where it is not (`notifications.md`). Switching them off acts at once.
4. View models change. Drafts in the Holm window and text in the profile editor or sign-in form are page state
   (`view-models.md`) and are not touched; applying a draft later is a new change and wins by M0.

### I. One friend code (ACC-016, ACC-017)

I1. Fingerprints as `formats-account.md` 5.5. Local state is that of the latest `Friends::IdentityState`: none,
`Waiting`, `Loaded`, `Unopenable` (`crypto.md` A).
While it is `Waiting` (`Busy`, `Opening` or `Replacing`), the identity step waits for the next round and the friends wait
with it. After every fetch `Account::IdentityOffered` tells the friends page whether the account holds an identity.

I2. Decide, in this order. When the decision ends in step 2 to 7 or 9, `CodeQuestion` is `None` again: a question that has
become moot goes from the card and the window.
1. The account's section is `Unreadable`, or its key or inbox is refused by `crypto.md` A.6: nothing is taken or uploaded,
   the card names it, the other sections sync, the friends among them (M4 runs: a friend's entry does not depend on this
   computer's own identity).
2. Account has none: `Loaded` here → upload; none or `Unopenable` here → nothing.
3. Same fingerprint: nothing, except that an account copy whose relay address is unsafe, blocked or local, while the one
   here is not, is uploaded again (as 2.10.1). Another change of the relay alone is not uploaded.
Steps 2 to 10 take nothing while this computer is `Unopenable(KeyFileRefused)` or `Unopenable(SettingsUnreadable)`
(`crypto.md` A): the friends wait.

4. `Unopenable` here with the same inbox name in the account: take the account's without a question (`crypto.md` A.6).
5. None here: take the account's.
6. `IdentityFingerprint` in `State` equals this computer's (the service confirmed it at the last sync): take the account's.
7. No friends here: take the account's.
8. `CodeQuestion` is `Answered(Account)`: take it. `Answered(Keep)` and `Loaded` here: upload.
9. `Unopenable` here: no question (there is nothing to keep that could be uploaded); the friends wait, and the friends page
   offers the choices of `crypto.md` A.4.
10. Otherwise: ask (I3); the friends wait.

**Taking** sends the fact `Account::TakeIdentity { identity, server }` (`crypto.md` A.6) and sets `Sync = Adopting`; the
friends area runs A.7 and answers `IdentityTaken`. The fetch job makes the `Identity` with F2 (`crypto.md`) when it opens
the identity section. Before the fact is sent, the core notes the
friends here that the account's list does not hold. On `IdentityTaken(true)` it sends `Account::FriendsMerged` with them, and the
round starts again at S3, where step 3 now applies and M4 runs. A failed A.7 (`IdentityTaken(false)`) changes nothing: `Sync = Idle`, `Unsent` set, `LastSync` stays, and the sync of
the next change, hour or *Sync now* decides again.
A stop between A.7 and the save of the notes (`holm3.json`, 1 s) loses the notes to those friends, as in 2.10.1.
An inbox server that is unsafe, blocked or local in the account's copy is taken as `null`, which means Holm's relay
(CRY-026): `FriendsServer` here becomes `null`, and a section written from it says `null`, never the relay's address
(`formats-account.md` 5.5). The dialler only refuses (`dialler.md` step 3).

`Stamp` of the identity section and `IdentityStamp` are the time of each write of it, also a correction by step 3.

`IdentityFingerprint` is set only after `SectionWritten` of `identity` (saved with `account.json` at once) or by a read that
shows the same fingerprint (stored by J1).

I3. `CodeQuestion = Open`: the Holm window opens once in this run (fact `OpenWindow(Hub(profile))`; the account view
carries the open question) with "Which friend code?", the text "Choose one code for
all devices. If you use your account code, friends who only have the local code can add you again.", *Keep this computer's*
and *Use the account's*. Esc closes the card without an answer (HUB-007) and sends `CodeQuestionLater`: the view stops
offering it as a question card, and the window can then be closed; the account card shows the open question and brings it
back. The friends section waits; the other sections sync.

I4. `CodeAnswer(x)`: `CodeQuestion = Answered(x)` and a sync starts as with `SyncNow` (while one runs: `Again`). That round
reads afresh and I2 step 8 acts, so no old read is kept. With *Keep*, the friends only the account's list holds are told in
that round's `Account::FriendsMerged`; the identity is written first, with the precondition of that read, then the friends.

I5. The answer stays `Answered` until `SectionWritten` of `identity`, or a read showing the chosen fingerprint. A
collision or a lost connection repeats the upload in the next round with the same answer. The answer is held in memory
only: after a restart the same question comes again, and the code is not changed without it (I2 step 10).

### W. Writing sections

W1. A section is written only when the merge found a real difference, or the account lacks the section. A difference is a
value that differs, compared as a value and not as text, or a merged stamp or time later than the account's (missing = 0).
Order is ignored. The account's order is kept; new names go last.

W2. Raw texts: a value taken unchanged from the account is written with the account's raw text, character for character.
Only a value made here is written by the relaxed encoder (`formats-account.md` 5.1, `formats-basics.md` 3.2). `account.json`
`State.SettingsValues` gets the relaxed text of this computer's value after the merge (M1.7), which differs from the
written text where the account keeps another value.

W3. Reading compares values: an existing `account.json` whose raw texts are in another form than the relaxed one is not a
change (ACC-020). A missing stamp is 0; a missing name means "the account does not have it".

W4. The settings section always holds exactly the 76 names; a received name outside the list is not written back. No sixth
section and no new field are written; a setting new in this version stays local (ACC-021). New counter and trophy names
travel.

W5. Never in a section (ACC-023): 2FA secrets and titles (only the switch `Totp`), notes, reminders, shelf, chats, files,
clipboard history, send queue, the AI program's path, the weather place, own GIPHY key and transfer relay, display,
position and sizes, the settings lock, block list, verified marks, the device id, and every name not in the list of 76.
No log line holds a password, key, token or sealed text (`storage.md` S9).

W6. The job checks the length of a sealed section against `formats-account.md` 6 before sending it. Too large: it answers
`SectionTooLarge`, the card names the section, the other sections are still written (ACC-018).

A value under `Values` in the settings section is any JSON: a `null` or a wrong kind there concerns that one name (M1.3)
and does not make the section unreadable.

### J. The journal (architecture 7.7)

J1. When the outcome changes a member of `settings.json`, the core sends `Disk::SaveTogether` with `sync.journal` (layout
`storage.md` S8), then `settings.json`, then `account.json`. `Old` and `New` of the journal are keyed by `settings.json`
member name and hold **every** member the outcome changes: the settings, `ProfileName`, `ProfileStatus`, `ProfileColor`,
`ProfilePicture` and `Friends` (the whole list). `Account` is the complete new `account.json`. The disk thread removes the
journal after both. When only `State` changes, `account.json` alone is saved; when nothing changes, nothing. The identity
members are never in a journal (I2 goes by `crypto.md` A.7). `achievements.json` is not saved by this area: the hub saves
it when it hears `TrophiesSynced` (`hub.md` S8.7); a stop before that is harmless because M3 is idempotent. A later save of one of these files is queued behind the whole order.

J2. S7 follows only when every file of the order (its `OpId`) is `Written`: nothing goes up that is not stored here. A `SaveFailed` stops the sync
and sets `Unstored`.

J3. At start the disk thread applies a journal to the values of `settings.json` and `account.json` before the core gets
them and writes them once the permit is `Open` (`storage.md` S8). A member whose value now differs from both `Old`
and `New` is kept, except `Friends`: there the friends the sync added (in `New`, not in `Old`) are added to the current
list and those it removed are taken out. A finished journal leaves values and memory that agree, so the next sync sees no
local change for what came from the account (ACC-010 acceptance 3).

### O. Sign out (ACC-006)

O1. After "Sign out?" ("Sync stops here. Local and account data stay saved."): `Cancel` every account job;
answers that still arrive are dropped by `OpId`; in `Adopting`, A.7 is told to stop: before its writes are queued
nothing is replaced, once queued they finish (`crypto.md` A.7), and no `FriendsMerged` follows; `Sync = Idle`; timers `Change` and `Hourly` disarmed; the keys and
tokens are wiped. A sync that had fetched but not applied changes nothing here.

O2. `Disk::Remove(Account)`; it runs after every save already queued, so nothing writes the file again. `SyncStamps` is
emptied, `CodeQuestion = None`. Settings, friends, friend code and trophies stay. Every forced sign-out of *When something
goes wrong* and P4 does O1 and O2 as well, and shows its reason on the signed-out card.

O3. `SaveFailed` for that removal (known by its `OpId`): `holm3.json` `SignOutLeft` = the SHA-256 the event carries; the user reads "Holm couldn't finish
signing out on this disk." with the error code; P3 keeps the user signed out after a restart. The next start tries again.

O4. The service is not told. The next sign-in has an empty `State`: a first sync.

### D. Delete the account (ACC-007)

D1. After "Delete your Holm account?" ("Permanently deletes the account. Each device keeps its local data."), Holm asks
for the password (*proposal*, option a: "Type your password to delete the account.", field "Password", *Cancel* and
*Delete*), derives the keys (A2) and signs in (B2) with the email of `account.json`. Wrong: the message of B2, nothing
deleted. A uid other than that of `account.json`: "This Holm account no longer exists.", nothing deleted.

D2. A running sync is cancelled: `Cancel` for its job and `Sync = Idle`, nothing else of O1 (keys, tokens, `account.json`
and the timers stay). In `Adopting` the friends area also hears `SignedIn(false)`, which stops A.7 as `crypto.md` A.7
says, and `SignedIn(true)` again if the deletion ends in D5. A write already sent is the exception: it is not cancelled, and the core waits for its
`SectionWritten`, `SectionCollided`, `SectionTooLarge` or `Failed` (the 30 s time-out at the latest) and sends no further
section. A write that the service applies after its time-out leaves at most one section sealed with a key that goes with
the vault. Then `holm3.json` `AccountDeletion` = {uid, now}; from here S2 step 5 blocks every upload. D3 starts only after the `Written` that repeats this save's
`OpId`.

D3. In order: delete the five sections (`identity`, `friends`, `profile`, `settings`, `achievements`), delete the vault,
`accounts:delete`, all with the ID token of D1's fresh sign-in. `NOT_FOUND` counts as done.

D4. All done: O1 and O2, `AccountDeletion` cleared, the card is signed out.

D5. Interrupted: "Couldn't delete the account" with the reason. `AccountDeletion` stays; *Delete account…* repeats D1 to
D4. Signing out, or a sign-in on the form (A4, B5), to this or another account clears it; the sign-in of D1 does not.

D6. Another computer of the new Holm finds no vault at S3 and writes nothing (S3).

## When something goes wrong

| Step | What fails | User sees | Kept | Tried again |
| --- | --- | --- | --- | --- |
| A1, B1 | form check | the message of A1 | the typed text | when the user presses again |
| A2, B2 | `EMAIL_EXISTS` | "There is already a Holm account with this email. Sign in instead." | nothing stored | by the user |
| any | `INVALID_EMAIL` | "That isn't an email address." | | by the user |
| any | `TOO_MANY_ATTEMPTS_TRY_LATER` | "Too many tries. Wait a few minutes and try again." | | by the user, or the next hour |
| any | no connection, time-out (`Offline`) | "Couldn't reach the Holm account service. Check the internet connection." | signed in, all local data | next change, next hour, *Sync now* |
| P4 | the renewed token names another user | signed out, "You were signed out. Sign in again." | local data | by signing in |
| any | `USER_DISABLED` | signed out, the card shows "This Holm account has been switched off." | local data | by signing in |
| P4, S | `TOKEN_EXPIRED`, `INVALID_REFRESH_TOKEN`, `INVALID_ID_TOKEN`, `USER_NOT_FOUND` after one renewal | signed out, "You were signed out. Sign in again." | local data | by signing in (a first sync) |
| P4, S | `PERMISSION_DENIED`, `UNAUTHENTICATED` after one renewal | "The Holm account service refused this. Sign in again." | signed in | next change, next hour |
| any | `OPERATION_NOT_ALLOWED` | "Signing in with email isn't switched on for the Holm account service yet." | | by the user |
| any | another code | "The Holm account service answered with an error (`<code>`)." | | next try |
| any | a successful answer that lacks what is needed (`formats-account.md` 4.2, 4.3, 4.5) | "Firebase's answer is missing <name>." or "Firebase gave no answer.", as written; on a sign-up or sign-in on the form | signed in, all local data; on a sign-up or sign-in nothing is stored | next try |
| any | `Local(cause)`: the job could not work on this computer (random source, sealing, key derivation) | "Holm couldn't prepare the account data on this computer (<cause>)." (*proposal*) | everything | next try |
| any | answer over 2 MiB | "The Holm account service answered with too much data." | | next try |
| A3, B4 | vault not confirmed | the reason on the form; not signed in | nothing | by the user |
| B3 | vault does not open | "The account's data can't be opened with this password." | nothing | by the user |
| S3 | a section does not open or reads in an unknown form | "Holm can't read the account's <section>. It stays as it is." (<section> as for W6) | that section untouched; the others sync | every sync |
| S3 | no vault | "This Holm account no longer exists." | everything here | every sync until signed out |
| S3 | no section opens, or all gone after a finished sync | "The account's data couldn't be opened. Sign out and in again." | everything; nothing written | every sync until signed out |
| I2 | A.7 fails | the message of `crypto.md` | the identity here | next sync |
| W6 | too large | "Your <section> is too large for the Holm account.", where <section> is, translated, "settings", "profile", "achievements", "friends list" or "friend code" (*proposal*) | that section unsent; `LastSync` stays | next change |
| S8 | 4 collisions | the card keeps the last "Synced" time | written sections | after 8 s by itself |
| J1, A4, P4 | `account.json` or the pair cannot be written | the storage message with its code (`storage.md` S10) | the sync stops before writing to the account | next change |
| P2 | `account.json` unreadable | "Holm can't read your sign-in." (locked) or "The account's data couldn't be opened. Sign out and in again." | the file | 1, 5, 30 s, then every 5 minutes |
| O3 | file cannot be deleted | "Holm couldn't finish signing out on this disk." | `SignOutLeft` | next start |
| D3 | a step fails | "Couldn't delete the account" and the reason | `AccountDeletion` | when the user repeats |
| S2.3 | failed load | "Holm couldn't read this computer's data, so it doesn't sync." | everything | after *Try again* or *Start fresh...* |

Every text is translated with the rest of the app (`widgets-and-text.md`), "Syncing…" and "Email" included. The new
texts of this table that 2.10.1 does not have (O3, S3 unreadable section, W6, S2.3, `Local`) need entries in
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
| T3 | ACC-003: box unticked sends nothing; the 76 names compared with the statement's "stays" list; the website's privacy page holds the same account paragraph (text test) | no |
| T4 | ACC-004: vault and sections after sign-up, password in no request; refused vault write → not signed in; account then opened by 2.10.1 code (reference job of `ci.md`); vectors K1 to K8 | no |
| T5 | ACC-005: 2.10.1 account opens with composed and decomposed umlauts and `😀😀😀😀😀`; wrong password; two computers race on a missing vault | no |
| T6 | ACC-006: file gone, no request after; sign-out during `Writing` and after `Fetched`; locked file → signed out after restart | no |
| T7 | ACC-007: no document left; drop after vault deletion → no upload, repeat completes; B finds no vault and writes nothing | no |
| T8 | ACC-008: 2.10.1 `account.json` signs in and syncs; `ClockStyle` changed 2 s before 2.10.1 closed goes up with no other stamp change; file locked 2 s | no |
| T9 | ACC-009: `FriendsSince` alone starts nothing in 11 s; `ClockStyle` gives one sync within 12 s; ten changes in 5 s give one; change during slow write gives a second; quit 2 s after change, sent at next start | no (scripted clock) |
| T10 | ACC-010: 20 rounds of two computers; four collisions keep `LastSync` and retry; kill after each file of J1 and before S7, then restart: no new stamp, no friend added or removed; a change while `Storing`; a failed journal; sign-out while `Storing` leaves no `account.json` | no |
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
| T27 | SRV-019: the repository's server rules in the local emulator (`ci.md`), never the live service: every write of sign-up and sync and every delete of D3 is accepted, a second create of the vault is refused | emulator |
| T28 | State tables and gaps: *Start afresh* after another computer made the vault deletes nothing; a failed save still sends `SettingsSynced` once and the resend reads only after `Written`; a friend with a damaged key stays here; a removed picture of a marked card stays removed; a `SyncStamps` entry in the future is removed; merge with the friends skipped or a section unreadable keeps its `State` members; a too large section with the others written; kill after a failed journal; deletion confirmed while a write is in flight; `holm3.json` locked at start; empty-profile exception on three computers; a held setting is neither uploaded nor overwritten; a missing `settings.json` with a full memory removes no friend; a blocked key in the account is not added and not removed; identity upload equals the opened identity  no |

The merge function M0 to M5 is pure; T10, T11, T13 to T15 run it table-driven, and a property test runs random
interleavings of two computers (one following 2.10.1's rules: the tie rule of M1.2, M3, and M4 with `now` for every change,
written a second time in the test) and checks that both end equal.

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
