# Friends

Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md` (4.2, 7.1, 7.7, 8.2, 8.3, 8.5), `docs/features/friends.md`,
CRY-022 to CRY-025, CRY-028, CRY-029 of `docs/features/crypto.md`, HUB-026 to HUB-028 of `docs/features/hub.md`,
`docs/open-decisions.md` (questions 7, 11, 17 and the FRD table), the contracts `formats-identity.md`, `formats-notes.md`,
`formats-files.md` 5, `formats-relay.md`, and the designs `events-and-effects.md`, `storage.md`, `crypto.md`, `chat.md`,
`dialler.md`. Byte layouts, labels, derivations and vectors are in the contracts and are not repeated. Values marked
*proposal* are guesses that the planner or a test confirms. Texts marked *text wanted* have no wording in a chapter yet.

**Conflicts for the planner**

1. **Who runs the checks of FRD-012.** `relay.md` R6 runs the chain up to "opens" and sends the fact `NoteToDoor`; this area
   calls `door` (shared folder `inbox`, `crates.md` M1) once for each, for the sender checks, the replay id, the sorting and the
   gate (D1). The replay id is remembered only on `NoteDone` (R6 step 7); `NoteDropped(ticket)` is for a note that must leave no
   write.
2. **One receiving table.** FRD-025 (here) and CHT-007 (`chat.md`) ask for one rule. `chat.md` lays down the classes `msg`,
   `group`, `small`, `list` and the sender gate. This document adds the classes `offer`, `card`, `talk`, `stranger` to the same
   table in the shared folder `pacing` (*Limits*, table L2) and `chat.md` shows the same gate for its classes. The full queue
   (300) of chat's gate is a violation here (CRY-024).
3. **Sending pace has two owners.** `storage.md` gives `Pace` and `LastNo` in `holm3.json` to `relay.md`, and `chat.md` keeps a
   per-recipient pace of its own for chat kinds. FRD-031 is owned here. This document lays down the rows for non-chat kinds
   (table L3) and the rule for held profiles and "added you" (step P3); the counting store is `relay.md`'s. If `relay.md`
   chooses one store for all kinds, chat's in-memory buckets become rows of it.
4. **Events named by `crypto.md` conflict 1** (`IdentityMade`, `IdentityFailed`, `InviteDerived`, `CardOpened`, `CardRefused`)
   are taken into the `Friends` area here (*Inputs and outputs*) with the same names.
5. **FRD-030 *Cancel* after "Asking {name}…".** FRD-030 says *Cancel* "really cancels, on both cards". The second card (long
   code) has no *Cancel* in FRD-030's text, only a wait of 2 minutes. This document gives both cards a *Cancel* that withdraws
   (step N4); the second card's button needs an entry in `docs/open-decisions.md` (visible difference, README rule).
6. **FRD-005 versus old Holm's list.** The chapter keeps an own open request at least 11 days. `PendingFriendRequests` is the
   only place old Holm reads; an old Holm started in between deletes entries older than 2 days. The new app therefore keeps
   them in `settings.json` (so going back loses nothing more than old Holm loses by itself) and does not copy them into
   `holm3.json`. A "yes" for a request that an old Holm deleted in between is handled by step R7 (a request from a friend
   repairs).
7. **"Heard from" for non-friends.** `chat.md` open point 6 counts any opened note of a group member as heard. Here `heard`
   is only for friends and own computers (step O3); group members who are not friends are `chat.md`'s.
8. **Names of three texts.** The CRY-004 choice page, the unblock question before adding (FRD-023) and the message "this
   friend must send a new code" (FRD-032) have no wording in a chapter: *text wanted*, English proposals in the steps.

## Purpose

Two people who exchanged a code see each other in the notch and in the Holm window: who is online, what they do, their face,
name and status, and they can wave, chat, send files, stream and call. The user's own computers find each other through the
same identity. Nothing a friend sends is lost silently, nothing a stranger sends can flood the user, and every friend on old
Holm keeps working with the new app.

## Features

The area rests on nine parts, all in the `friends` area of `holm-social` on the main thread, except the function `door` of the
shared folder `inbox` and the shared folder `pacing`.

| Part | What it is |
| --- | --- |
| **Book** | friends, requests, invite codes, "added you" offers, blocked keys, own devices: the friends part of `settings.json` and two members of `holm3.json` |
| **Codes** | making and finding invite codes and long codes, looking up an invite card, the proof |
| **Door** | the order of checks for every opened note and its sorting into own computer, friend or stranger |
| **Gate** | what one sender may make this Holm do (receiving), with the silence |
| **Pace** | what this Holm may send to one receiver (sending), with held items |
| **Presence** | online, activity, *Active now*, waves |
| **Profile** | own profile, friends' profiles, the default face, badges |
| **Devices** | own computers, copies of own messages, taking over the account's identity |
| **Cards** | the notch cards and lines of friend events, and the offer after copying a code |

| ID | Explained in |
| --- | --- |
| FRD-001 | Steps I1 to I3 (identity on first use; unreadable identity) |
| FRD-002 | Steps C1 to C4 (invite code, page, copy feedback) |
| FRD-003 | Steps C5 to C8 (using an invite code, proof, limits on wrong proofs) |
| FRD-004 | Steps C9, C10 (long code, entry field) |
| FRD-005 | Steps R1 to R8; state tables T1, T2 |
| FRD-006 | Steps R9, R10 (sending and receiving "added you") |
| FRD-007 | Steps S1, S2 (one route, trusted servers); the nearby fallback is `transfer.md` S.4 |
| FRD-008 | Step S3 (following the own inbox; the connection itself is `relay.md`'s) |
| FRD-009 | Step S4 (own inbox server) |
| FRD-010 | Step S5 (taking over an inbox from before the relay); Owed kind `inbox-move` |
| FRD-011 | Step S6 (legacy ntfy.sh) |
| FRD-012 | Steps D1 to D4 (order of checks, sorting, freshness) |
| FRD-013 | Steps O1 to O5; state table T4 |
| FRD-014 | Step O6 (what is shared) |
| FRD-015 | Step O7 (*Active now*) |
| FRD-016 | Steps F1 to F4 (own profile, picture, sending) |
| FRD-017 | Steps W1 to W3 (waves) |
| FRD-018 | Step F6 (badge) |
| FRD-019 | Steps V1 to V4; state table T5 |
| FRD-020 | Step V5 (copies of own messages) |
| FRD-021 | Step V6 (taking over the account's identity and friends) |
| FRD-022 | Step B1 (remove) |
| FRD-023 | Steps B2 to B4 (block, list, unblock) |
| FRD-024 | Step B5 (verified mark) |
| FRD-025 | Steps G1 to G4 (receiving limits, waiting line, silence) |
| FRD-026 | Step S7 (fork hosts) |
| FRD-027 | Step K1 (tidying at start) |
| FRD-028 | Step F5 (initials and colour) |
| FRD-029 | Steps N1, N2 (notch events) |
| FRD-030 | Steps N3, N4; state table T6 |
| FRD-031 | Steps P1 to P5 (paced sending) |
| FRD-032 | Steps S1, S8 (every card names the relay; old cards without a server) |
| CRY-022 | Steps G1, G2 (limits per sender and kind, stranger total, 512 tracked) |
| CRY-023 | Step G3 (quiet after "Decline", received side) and P4 (sent side) |
| CRY-024 | Step G4 (quarantine) |
| CRY-025 | Steps B2 to B4 (blocking by key) |
| CRY-028 | Step F6 (badge by key only) |
| CRY-029 | Steps D3, V1 (own notes, device id) |
| HUB-026 | Step O6 (activity in its order) |
| HUB-027 | Step O7 (page texts and asking) |
| HUB-028 | Steps W1 to W3 (waves, texts) |

## State

| What | Part | In memory | On disk | Lost at the end |
| --- | --- | --- | --- | --- |
| Identity state (`Absent`, `Opening`, `Loaded`, `Busy`, `Unopenable`, `Replacing`; table of `crypto.md`), driven by this area | Book | yes | `FriendsKey`, `FriendsTopic`: part `Identity` of `storage.md` (`crypto.md` A) | the state yes, the members no |
| Friends: key → card (`formats-files.md` 5.3 `Friends` item) | Book | yes, in file order | `settings.json` `Friends` | no |
| Friends whose key is invalid | Book | kept as raw entries, never used | `Friends`, unchanged | no |
| Own open requests | Book | `OutRequest { id, card, sent, by_invite, state }` | `PendingFriendRequests` | no |
| Incoming requests, at most 32 | Book | `InRequest { id, card, sent, by_invite }` | `IncomingFriendRequests` | no |
| Invite codes, live and expired up to 24 h | Book, Codes | code, proof, expiry; `InviteKeys` per code (derived in a job) | `FriendInvites` (code, proof, expiry) | the keys yes; derived again at start (`crypto.md` F.2) |
| "Added you" offers, at most 32 | Book | yes | `holm3.json` `AddedYou` | no |
| Blocked keys and their names | Book | yes | `BlockedKeys`; names in `holm3.json` `BlockedNames` | no |
| Verified mark per friend | Book | in the card | `VerifiedSafetyNumber` | no |
| Profile: name, status, colour, picture | Profile | yes | `ProfileName`, `ProfileStatus`, `ProfileColor`, `ProfilePicture` | no |
| Profile delivered per friend | Profile | the card's `ProfileSent` (hash of the delivered profile) | `Friends` item `ProfileSent` | no |
| Profile or inbox address still owed to a friend | Pace | yes | `holm3.json` `Owed` kinds `profile`, `inbox-move` | no |
| `card` notes on the way to a friend not heard from (P3) | Pace | count per friend | `holm3.json` `Unheard`, class `card` | no |
| `waiting` notes to a friend (P5) | Pace | unheard count and the times of the last 4 posts | `holm3.json` `Unheard`, class `waiting` | no |
| Invite codes a right proof has taken while the "yes" is on its way (C7) | Codes | set of codes | no | yes; the code is then live again |
| Request cards refused by silence, to be asked again (N1) | Cards | request ids | no | yes; the request stays on the page |
| The inbox move of S5 is queued: when, and whether older invite codes are hidden | Book | yes | `holm3.json` `InboxMove` {`At`, `HideInvites`} | no |
| Presence per friend: last sign of life, activity, achievement count | Presence | yes | no | yes (FRD-013, FRD-014) |
| Asking and answering times per friend | Presence | yes | no | yes |
| Waves sent and shown: times | Presence | yes, last hour | no | yes (a restart allows waving again, as in 2.10.1) |
| Own devices, at most 32 | Devices | `Device { id, name, last_word }` | no | yes |
| This computer's device id | Devices | yes | `DeviceId` (never synced) | no |
| Gate per sender, at most 512 | Gate | counts, waiting line, violations, silence step | no | yes (CRY-022, CRY-024: a restart clears them) |
| Pause after "Decline" (received side) | Gate | per friend | no | yes |
| Sent times and last "no" (sent side) | Pace | yes | `holm3.json` `Pace`, `LastNo` (`relay.md`) | no |
| Last copied code offered | Cards | text of the code | no | yes (FRD-030) |
| Card on screen and its attempt | Cards | `AddAttempt { op, code or card, state }` | no | yes; an own entry that was sent stays and is listed with *Withdraw* (step N4) |
| Switches `AirDrop` (Beam), `ShareActivity`, `Waves`, `FriendsServer`, `AllowLegacyNtfy`, `FriendsRelay`, `FriendsSince`, `FriendsRelaySince` | Book | snapshot of settings | `settings.json` | no |

**Card** means the friend card of `formats-identity.md` 6: name, inbox name, canonical key, server or none. **Friend** means a
key in `Friends` whose entry is valid. **Stranger** means every other key except the own one. **Own computer** means a note sealed
by the own key with a device id other than this computer's (CRY-029).

**Load state.** The friends part of `settings.json` follows the part `Settings` of `storage.md`. While it is not `Loaded`, the
Book refuses every change and pages show `storage.md`'s line. The door can't know friends or blocks then, so it answers
*queued* for every note (`NoteHeld`, step D5): the gate keeps the first 300, of all senders together, in arrival order and runs each through the door again
from D2 when the part loads; later ones are not kept in memory and the relay delivers them again after the next start. An unreadable friends
list never looks like "no friends" (`architecture.md` 7.5).

## Inputs and outputs

Types of `events-and-effects.md`. `Op` is an `OpId`.

| In | From | Meaning |
| --- | --- | --- |
| fact `NoteToDoor { note: NoteForArea, seen: bool }`: `NoteForArea` is sender key, device, kind, note, relay age, `waited`, `ticket` | relay area (`relay.md` R6) | one opened note; `seen` is door's "replay id known"; answered as in step D5 |
| fact `GroupsChanged(membership)` | chat (at start after chats load and on every change): for each group its id, members, left | a copy is kept for door's group answer (D1); before the first one the membership is unknown (D1), not empty |
| fact `PostAnswer { to, post, answer }` (`answer`: `Posted`, `Later` or `PostFailed`), `CardsFetched { post, answer }` (`answer`: `Cards(list)`, `Later { at, status }` or `Failed(error)`; C6 says what `Later` does, `Failed` is its connection failure) | relay area | answers to `SendNote` and `FetchCards` (`relay.md` *Inputs and outputs*) |
| `Friends::IdentityMade(op, Identity, SealedKey)`, `IdentityFailed(op, cause)` | job (`crypto.md`) | step I2 |
| `Friends::SafetyNumber(op, text)` | job (`crypto.md` F14) | step B5 |
| `Friends::InviteDerived(op, InviteKeys)` | job | steps C2, C6 |
| `Friends::CardOpened(op, FriendCard)`, `Friends::CardRefused(op)` | job | step C6 |
| `Friends::PictureMade { op, result }` | job | step F2 |
| `Friends::Timer(key)` | scheduler | `InviteRenew`, `CardLookupAgain`, `OwedAsk(friend)`, `RequestTimeout(id)`, `Asking`, `ActiveRound`, `DeviceHello`, `Owed(item)`, `Repost(op)`, `GateRelease(sender)`, `PresenceEnd(friend)`, `DeviceEnd(id)`, `IdentityRetry`, `FeedbackBack`, `CardEnd`, `ExpireLists` |
| `Data::Loaded(Settings)`, `Data::Written(Settings)`, `Data::Failed(Settings)`, `Data::Loaded(Holm3)` | disk | Book, step K1 |
| `DiskEvent::Loaded(Identity, value)`, `DiskEvent::LoadFailed(Identity, reason)`, `Written` | disk | identity state (`crypto.md` A) |
| fact `ClipboardCopy(seq, text)`: arrives 150 ms after the change (`tools.md` C1), only for an invite or long friend code | core clipboard order, check 3 (`tools.md` C1) | step N3 |
| facts `Activity(Streaming { viewers })`, `Activity(InCall { app })`, `Activity(None)`; `FrontWindow { fullscreen, program, on_notch_display }` (`overlay-window.md`; no display member means the notch's); `NowPlaying(Option { title, artist, player })`; `TimerActivity(Option<ends: Mono>)` | streams and calls; `Screens`; `media.md`; `tools.md` | step O6 |
| facts `RelayState(..)`, `CaughtUp` | relay area | steps O4, V2, S5 |
| facts `SettingsChanged(names, origin: User or Synced)` (the relay area hears it too, `relay.md`: `FriendsServer` and `AllowLegacyNtfy`; Beam, `ShareActivity`, `Waves`, *Calls*, a synced profile), `SignedIn(bool)`, `AchievementCount(n)` | Hub, account, hub | steps O6, V2, V5; a synced profile is sent as after *Apply* (F3) |
| facts `NotchCanShow(bool)`, `CardAnswered(kind, id, Button(n))`, `CardTimedOut(kind, id)`, `CardDismissed(kind, id)` (handled like `CardTimedOut`), `CardRefused(kind, id, why: Refusal)` | `notch-cards.md` | step N1; every card button arrives as `CardAnswered` |
| facts `PageShown(key)`, `PageLeft(key)` for *Add a friend*, *Active now*, *Profile*, *Settings › Friends* | hub (`hub.md` S3.3) | start and stop those views; *Add a friend* shown runs C1, *Active now* runs O7 |
| fact `WantsToKnow(friend, waiting, after_run)` | chat (`chat.md` O4) | something of chat waits for this friend, or a note is about to go to a friend not heard from since the last one; step O2 |
| fact `ChatHeard(key)`, `CallHeard(key)` | chat (`chat.md` I4), calls | a friend's `chat`, `react`, `chat-edit` or group note (at most 30 s old), or a `stream` or `video-call` note, without `waited` came in; a sign of life (O1) |
| fact `SendFailed(key)`, `DeviceSendFailed(id)` | chat, Beam, calls | a post or session to that friend or own computer failed (not `Later`); steps O4, V4 |
| fact `AskFriend(key)`, `TellWaiting(key)` | Beam (`transfer.md` L.3) | ask a friend for whom files wait; post the `waiting` note (P5); step O2 |
| fact `ShareViewOpened` | Beam (`transfer.md` D.3: every opening of the share view, also in click mode) | steps O2, V3 |
| fact `OfferDeclined(key)` | Beam, streams, calls | the user declined a friend's file, stream or call, or its question ran out; step G3 |
| fact `DevicesWanted` | Beam (`transfer.md` S.9) | an own computer did not come; step O2 |
| fact `IdentityNeed` | calls | a stream or call was asked for without the handle: a need of I1; in `Unopenable` or `Busy` as I3 |
| fact `Account::TakeIdentity { identity, server }` | account area | `crypto.md` A.6, A.7 |
| fact `SelfNoteWanted` | relay area (`relay.md` Q2) | make `DeviceId` if there is none (V1), seal a `device` note with `H` null to the own key |
| fact `ProfileApplied(ProfileDraft)`: `{ picture: Option<Use(candidate number) or Remove>, name, status, colour }` | hub (`hub.md` S5) | steps F1 to F3 |
| fact `HubWindow(Closed, ...)` | hub | drops the candidate picture (F2) |
| `ClipboardWritten(OpId, Ok(seq) or Busy)` | platform `Clipboard` | step C3 |
| fact `Account::IdentityOffered(bool)`, `Account::FriendsMerged { identity_taken, added, removed, updated, tell }` | account area | step V6 |
| `System::Resumed`, `System::Ending` | system | steps I3, N4 |
| intents `Friends::CopyCode`, `CopyInviteMessage`, `CopyLongCode`, `RevokeAndRenew`, `TryAgain`, `Add(text)`, `Accept(id)`, `Decline(id)`, `Withdraw(id)`, `AddBack(key)`, `Remove(key)`, `Block(key)`, `Unblock(key)`, `Answer { question, yes }`, `MarkVerified(key)`, `Wave(key)`, `ChoosePicture(path)`, `IdentityChoice(Retry, TakeFromAccount or MakeNew)` | UI | steps below; `Remove` and `Block` only raise their question |

| Out | To | Meaning |
| --- | --- | --- |
| `heard(to, class, unheard)` on the `Pacer` (a call; P3, P5) | relay area's `Pacer` | a friend was heard: the bucket is set to what is left |
| `ask(to, class, now)` on the `Pacer` handed to the handler (a call; the caller marks `Holm3` for saving), then fact `SendNote { from, post, base, topic, note, live, class, friend_on_relay }` with `base` = `Relay`, `Own(address)` or `Ntfy` (`relay.md` O1); the area builds and seals the note (`relay.md` P1) | relay area | one note leaves; same as `chat.md` |
| `SendNote` with `base: Relay`, `topic` the invite inbox, the card, `live: false`, `class: profile`; `FetchCards { post, topic }` | relay area (`relay.md` V1 to V3) | steps C2, C6 |
| facts `NoteDone(ticket)`, `NoteHeld(ticket)`, `NoteDropped(ticket)` | relay area | step D5 |
| `Disk::Load(Identity)`, `Disk::Retry(Identity)`, `Disk::SaveTogether(order)` | disk | identity (`crypto.md` A) |
| `Job(Derive / Seal / Open / Picture)` | job | steps C2, C6, F2 |
| `Data::Save(Settings)`, `Data::Save(Holm3)` | disk | after every change of the Book; `Holm3` = `holm3.json` |
| fact `FriendHeard(key)`, `FriendOnline(key)`, `FriendOffline(key)`, `FriendRemoved(key, by_me, name)` (chat keeps the name of a former friend), `FriendBlocked(key)`, `IdentityChanged`, `SwitchChanged` (the Beam switch; also heard by the relay area, `relay.md` R1), `DeviceGone(id)` | chat, Beam, calls, hub | steps O3, B1, B2, I2, V4 |
| facts `RequestsWaiting(n)`, `FriendsChanged(snapshot)` (the members `chat.md` lists; its verified date is there only while the mark counts, B5), `ProfileNameChanged` (also heard by `winter-and-verity.md`, greeting) | hub (not `ProfileNameChanged`: it uses `OwnCard`), chat, Beam; `FriendsChanged` also calls and relay area (friend keys for the handled list, `relay.md` R9) | sent on every change of the list, the requests or the own name; `FriendsChanged` also goes to chat once when the list is loaded and on every change, also of online state, `copies_wanted()` or the own name |
| fact `OwnCard { face: Face, name, status, badge: Option<Badge> }` | hub | at `Started` (once the settings are loaded) and on every change of name, status, colour, picture or identity; `name` is the profile name or, when empty, `Started.user_name`; `face` as F5 with the own picture decoded; `badge` as F6 for the own key, none while no identity is loaded |
| fact `IdentityHeld(Option<the identity handle of crypto.md>)` | calls, relay area (`relay.md`: inbox name, read token, own key; opening notes) | when the identity state becomes `Loaded` (the handle), when the handle changes while `Loaded` (a re-read with another key), and when it stops being `Loaded` (none) |
| facts `IdentityState(None, Waiting, Loaded { key, topic, identity: Arc<Identity> } (the account area keeps it and hands a clone to the job that uploads the identity) or Unopenable { topic or none, why })` (at every change of the identity state), `AccountIdentityWanted` (on `IdentityChoice(TakeFromAccount)`), `IdentityTaken(bool)` (the end of `crypto.md` A.7) | account area | `crypto.md` A.6, `account-sync.md` I1 |
| fact `KeptChanged(Profile, FriendAdded(key), FriendRemoved(key) or FriendCard(key))` | account area | on `ProfileApplied`; a friend added or removed here; a friend's note that changed name, picture, status, colour or relay. Not for `Account::FriendsMerged` |
| `ViewUpdate::Friends(FriendsView)` | UI | *Views* below |
| facts `FriendsCount { n, quiet }` (quiet at start and after `FriendsMerged`, loud on every other change), `ProfilePictureSaved { quiet }` (quiet at start when a picture exists), `WaveCounted` (a delivered wave) | hub | achievement counters (`hub.md`) |
| `Card(Request { kind: FriendRequest, id, .. line })` for every friend card, `CardDone(FriendRequest, id)`, `Popout(Request { kind: FriendLine })`, for waves `kind: Wave`, for the answers of W1 `kind: ToolLine` (`notch-cards.md`) | notch cards | steps N1 to N4 |
| fact `NoteForArea { area, note }` | chat, Beam, calls | every note of their kinds that passes `door`, at once or after a wait in a line (G2); the relay area sends none |
| fact `SelfNote(Option<NoteText>)` | relay area | the note, or `None` if it cannot be built. No pacer |
| `WriteClipboard` (answered by `ClipboardWritten`; kept over a second `Put` / `Copied` pair, as `tools.md` and both platform documents use this one) | platform | step C3 |
| `Log { level, area: "friends", code, number }` | log | no name, no key (`architecture.md` 9.3) |

### Views

`FriendsView` in `holm-view`. Every member is an `Option`, present while its page or dialog shows; texts are finished
(`view-models.md` rule 3). The friends page also draws the text of `relay.md` Q1, C2 and G4 from `ViewUpdate::Relay(RelayView { problem })`.
`Face` is `{ initials, colour, picture: Option<PixelsId> }` (F5), `Badge` is `{ text, tooltip }`
(F6), `Line` is `{ text, tone: Plain, Good or Bad }`.

| Member | Contents |
| --- | --- |
| `add` | `state`: `NeedsBeam`, `NoIdentity { line, try_again }` or `Ready`; `code: Option<Text>`; `under_code: Line` (expiry, feedback or reason); `copy_on`; `renew: { text, on }`; `busy` (an add runs); `result: Option<Line>` under the field; `taken: u32`; `offers: [{ key, face, name }]` (*Add back*); `incoming: [{ id, face, name, warning: Option<Text> }]` (*Accept*, *Decline*); `sent: [{ id, face, name, line }]` (*Withdraw*) |
| `active` | `headline`, `subline` (HUB-027); `active`, `online`, `offline: [FriendRow]`, each sorted by name, with its title and count; `empty: Option<{ title, text, add_button }>`. `FriendRow` = `{ key, face, name, badge: Option<Badge>, achievements: Option<number>, status, activity: Option<{ kind, label, title, detail, since: Option<Text> }>, can_stream }` |
| `blocked` | `[{ key, name }]` (B3) |
| `profile` | the real values `{ face, name, status, colour, has_picture, account_name }` (`account_name` = `Started.user_name`, for the preview of an emptied name), `candidate: Option<{ number, picture }>` (F2), `note: Option<Line>` |
| `identity` | the choice page of I3, in place of the friends pages' content: `{ message, cause, retry, take_account, make_new }`, the last three being which buttons show |
| `question` | `Option<{ id: u32, title, text, yes, no: Option<Text> }>`, shown by the window's question queue (`hub.md` S4): remove (B1), block (B2), unblock and send (B4), new identity (I3), "Couldn't notify" (no `no`) |

The friend menu and the verified lock in *Chat* are `chat.md`'s, fed by the snapshot; the menu sends `Remove` and `Block`.

## Steps

### Identity (FRD-001)

**I1. Need.** An identity is needed only on a user intent: opening *Add a friend* with Beam on, *Copy my long friend code*,
`Add`, `Accept`, `AddBack`, and every send that has a receiver (wave, profile, chat, file, stream, call; also to an own computer; *Apply* with no friend
sends nothing and needs none). *Remove* and *Block* are not needs: they act on this computer, and without a `Loaded` identity the
`removed` note counts as not posted (B1). Background work (connecting,
presence, devices, profile sync, the move of step S5) only asks whether one is `Loaded` and never makes one.

**I2. Making.** An identity stored by old Holm (`FriendsKey`, `FriendsTopic`) is `Loaded` as it is (`crypto.md` A): key and inbox name
stay unchanged, and nothing is made. In `Absent` the need starts `crypto.md` A.3. While it runs the page shows
"Making your code…" (as 2.10.1). On `IdentityMade`, then `Disk::SaveTogether` and `Written`, the state is `Loaded`; the inbox is followed (step S3); the
action that caused the need goes on. The friends values of this `SaveTogether` order (and of the one of `crypto.md` A.7, V6) include
`FriendsRelay` = `true`: an identity this Holm makes or brings has no old inbox. After `Written`, `holm3.json` gets `InboxMove`
{ now, `HideInvites`: false } if it has none, without any item, so S5 does not run for it. On `IdentityFailed` nothing is stored; the page shows the failure line of `crypto.md` W3
and *Try again*.

**I3. Unopenable.** In `Unopenable` no identity is made (`crypto.md` A.4). Opening *Add a friend*, and every send to friends,
shows the choice page (at start the message of `crypto.md` W2 is shown once per cause; in `Busy` the pages say "not ready, trying
again"; an account that holds the same identity restores it without a question, `crypto.md` A.6): "Holm can't open your friend identity on this computer." (*text wanted*), the cause in words, and *Try
again*, *Take the identity from my Holm account* (only when signed in and the account holds one) and *Make a new identity…*;
while the key file itself is refused (`Unopenable(KeyFileRefused)`) or the settings can't be read
(`Unopenable(SettingsUnreadable)`, `crypto.md` A.4) only *Try again* is offered. With `secret.key` missing this computer is also
signed out of the account, so *Take the identity from my Holm account* is not offered.
*Take the identity from my Holm account* sends `AccountIdentityWanted` and leaves the state `Unopenable` until
`TakeIdentity` arrives. The last one asks once more, saying that every friend must add the user again and that old chats can't be read without the old
key. The stored key stays in the file byte for byte until the user agrees. A new identity (by `crypto.md` A.7) keeps the friend
list, clears `IncomingFriendRequests`, removes all `FriendInvites`, `FriendsSeen`, `FriendsSeenTimes`, voids every verified mark (B5) and sends `IdentityChanged`. Own open requests stay listed until R8 drops them.

The cause lines (all *text wanted*, proposals until the owner approves):

| why | line |
| --- | --- |
| `Seal` | "It was saved by another user account or computer, or it is damaged." |
| `NoKeyFile` | "The key file secret.key is missing." |
| `KeyFileRefused` | "The key file secret.key is not safe to use. Only you may be able to read it." |
| `NotAKey` | "The saved key is damaged." |
| `BadInbox` | "The saved inbox name is damaged." |
| `HalfMissing` | "Part of your identity is missing from the settings." |
| `InCopy` | "Your identity is only in a backup copy of the settings." |
| `SettingsUnreadable` | "Holm can't read its settings file." |

### Codes (FRD-002 to FRD-004)

**C1. Which code is shown.** On opening *Add a friend*: the newest entry of `FriendInvites` with more than 1 hour left (a used code
is removed, C7). If `InboxMove.HideInvites` is set (S5), an entry with `Expires` before `InboxMove.At` + 43,080 s is from before the
move: it is honoured for requests but never shown. With no entry to show, a new code is made (C2).

**C2. Making a code.** `crypto.md` F.2: code from random bytes, `InviteDerived` in a job, card sealed, `SendNote` of the card through the
gatekeeper to the invite inbox. Only after `Posted` is the code saved in `FriendInvites` and shown. The note under it is that of
2.10.1, "Adds one friend automatically, then stops working here (or at {time}). Only share with people you trust.", with
`Expires` = the card's `E` = now + 43,080 s and "tomorrow, " before the time if it ends after today. A `Later` without a status
whose `at` is at most 30 s ahead (the first seconds after a start) is waited for and the card posted again (`Repost`), while the
page shows "Making your code…"; every other `Later` counts as a refusal. No connection or refusal: if an older code is still live
it stays shown with the reason under it; else "No code yet", the reason (*Reasons*, after S8), copy buttons off, *Revoke and renew* reads *Try again*. Beam off: the page asks to turn on Beam and makes nothing.

**C3. Copying.** *Copy code* puts the code on the clipboard; *Copy invite message* puts "Add me as a friend on Holm: {code} (get Holm
at holmnotch.ch)" in the user's language (the sentence of 2.10.1 with the address of FRD-002's decision). The note under the code is replaced by "Code copied", "Message copied: paste it
into any chat", "Long friend code copied" or "The clipboard is busy, try again" and comes back 3 s after the **last** copy: each copy restarts the timer
`FeedbackBack`.

**C4. Revoke and renew.** First C2 makes and posts a new code. Only after its `Posted` all older entries are marked revoked
(remembered until 24 h after their expiry, step C7). A code that is used (C7) or runs out (1 hour or less left, the timer `InviteRenew`) while the page is open disappears from the page and C2
runs at once.

**C5. Entering a code.** The view's `taken` rises when the typed code was accepted: friends at once, or "Sent to {name}". The field has the focus when the page opens; *Add friend* and Enter work from 10 characters and while no
add is running. The field changes nothing in the typed text; finding is done on a copy: first a long code by
`formats-identity.md` 6.3 (case-sensitive), then an invite code by 7.1 (case, separators and look-alikes free). The field is
emptied only on success; the result stands under it. The texts are those of 2.10.1. Results, in this order of checks: no code
("That isn't a Holm code. Codes look like HOLM-7KQ2-9XF4-M3NP-8VWZ."); server
refused ("That code isn't valid."); own code (a long code with the own key: "That's your own friend code."; an invite code in
`FriendInvites`: "That's your own code: send it to a friend."); then, for a long
code only, key blocked (B4) and already a friend (nothing changes); then C6 or C10. For an invite code these two checks come in C6,
when the card shows the key.

**C6. Using an invite code.** `InviteDerived` in a job, then `FetchCards` (on a `Later` whose `at` is at most 25 s after the attempt began, again at that time; a later `at`
ends the attempt like a connection failure); with no valid card, once more after 2 s
(`CardLookupAgain`). Each card text is opened by `crypto.md` F.3; the first valid one counts. No valid card: "That code doesn't work. It may have run out: ask
your friend for a new one." With a card: the own key is the own-code result of C5; a blocked key asks as B4 does and goes on only after `Answer { yes: true }`; a friend
is "{name} is already your friend." and nothing changes; else the request of R1 is sent with `X` = the proof and the result waits up to 25 s
from its `Posted` (`RequestTimeout`). Within the
25 s: a "yes" gives "You and {name} are now friends."; a "no" gives "{name} declined your request"; nothing gives "Sent to {name}.
You'll be friends as soon as their Holm is on." and the request goes on as T1 `Sent`. A connection failure reads
"{reason}. Check your connection and try again." (*Reasons*, after S8); Beam off reads "Turn on Beam in Settings to add friends."

**C7. Receiving a request with a proof** (inviter's side). `request` notes with `X` are held (D5) until `InviteKeys` of every entry
of `FriendInvites` are derived; door answers *queued* for them, and when the last `InviteKeys` arrives the area runs them again
from D2 in arrival order. Checks in this order: proof in form (32 lower-case hex); compared with every live, revoked and
expired code of the last 24 h (`crypto.md` F.4, constant time); the matching code is not revoked (a used code is gone and matches
nothing); the request's `T` and the relay's arrival time are both at most 5 min after the code's expiry, and differ by at most
10 min. All pass: the code is marked taken (in memory), the request is listed as R4 does but without a card, and it is accepted at once
(R5 with *Accept*). Only when that "yes" is `Posted` is the code used (removed from `FriendInvites`), and the one line shown is
"{name} is now your friend / They used your invite code" (not R5's). While the code is taken, another request with its proof is a normal
question (not a wrong proof). On `Later` the code stays taken. A match that fails a later check: a normal question (R4). No match:
a wrong proof (C8). If the automatic "yes" can't be posted, the code is live again and the request becomes a normal question, with its card (N1).

**C8. Wrong proofs.** A request whose proof matches no code counts in the gate as a stranger's request (class `stranger`, table
L2) and against two counts of its own: 5 per sender in 10 min, 60 per minute in all. Within all of these it is a normal question
(R4); above any of them it is dropped without one. A right proof (all checks of C7 pass, on a code not taken) counts against no
limit. Every other stranger's request with a proof (code taken or revoked, a time check failed) takes a `stranger` token like any
stranger's request, may be dropped for it, and does not count as a wrong proof. The gate (G)
takes the verdict of C7 first, so it knows which of the two it has. A silenced sender's note is dropped, right proof or not.

**C9. Long code.** *Copy my long friend code* writes the own card by `formats-identity.md` 6.2 with `s` =
`FriendsServer` when it counts as set (`formats-identity.md` 6.2 step 4), else `https://relay.holmnotch.ch` (`formats-identity.md` 6.2, FRD-032). The button text carries no claim about older versions.

**C10. Adding by a long code.** A request (R1) without proof; it never expires on the code's side. Typed in the field, the result
waits up to 25 s from its `Posted`: "You and {name} are now friends.", "{name} declined.", or "Request sent to {name}. You'll be
friends once they accept it in their notch." (2.10.1).

### Requests (FRD-005, FRD-006)

**R1. Sending a request.** A new request id (GUID "N", lower case), the card of the other person, `sent` = now. The note
`request` with `C` = own long code, `R`, `X` when by invite, goes to the other's inbox (S1). The entry is saved in
`PendingFriendRequests` before the note is handed on. Asking again for the same person while an entry exists resends the
**same** id and sets `sent` to now; after a withdrawal a new id is made. If the post fails, an entry made by this try is removed and an older one stays.

**R2. Own list.** *Add a friend* lists own requests for 2 days after `sent` ("joins as soon as their Holm is on" for one by invite,
else "still has to accept your request"), each with *Withdraw*. The entry stays in `PendingFriendRequests` for 11 days after
`sent` (2 days to arrive, 2 days in the other's list, 7 days on the relay), then it is dropped.

**R3. A "yes" or "no" arrives** (`response`): it counts only if `R` matches an own entry of at most 11 days and the sender's key
equals the key of that entry's card. "Yes": the card becomes a friend (a new one gets `AddedByRequestId` = `R`; an existing one is refreshed and keeps its value), the entry goes, the profile is owed to
the new friend (F3), the line "You and {name} are now friends / They accepted your request" shows (or, within C6's 25 s, the
result there). "No": the entry goes, the line "{name} declined your request" shows, red. An unmatched answer is dropped.

**R4. A request arrives.** After the door (D) and the gate (G), in this order: older than 2 days by `T` or by the relay's clock:
dropped. A card naming a server that is not trusted (S2): dropped. From a friend (a proof in it uses up no code): their card is refreshed by the server rule of R10 and a `response` with `A` = yes is posted without asking (repair); if that post fails, nothing is listed. From a blocked key: never here (D2). Same id
already listed: the card is refreshed, nothing new shows. Otherwise listed in `IncomingFriendRequests`; with 32 waiting, it is
dropped, unless it passed C7, which replaces the oldest. If a friend has the same name (compared after cleaning, case
ignored), the card and the list show "Another friend already uses this name — verify before accepting". The entry's `sent` is its
arrival time (now minus the relay age), as in 2.10.1. Then N1.

**R5. Accept / Decline.** `response` with `R` as it came and `A`. An answer to a listed request whose
entry is gone when its `PostAnswer` comes (withdrawn, the sender blocked or removed, cleared by a new identity) does nothing: no
friend, no owed profile, no line, and a code taken for it (C7) is live again. Only when `Posted` is `Posted`: *Accept* makes the friend (`AddedByRequestId` = `R`, also on the automatic accept of C7) and
owes the profile (F3); both remove the entry; the line "You and {name} are now friends" or "Declined {name}'s request". When the
post fails the entry stays and the red line "Couldn't answer friend request" with the reason shows for 5 s. Answers have no
sending limit (P1).

**R6. Withdraw.** `cancel-request` with `C` and `R`. Only on `Posted` is the entry removed; on failure the entry stays and the
user reads "Couldn't withdraw the request" with the reason (*text wanted*). On the other side (receiving a `cancel-request`): if
`R` is in `IncomingFriendRequests` from that sender, the entry goes, its card closes, the line "{name} cancelled the friend
request" shows. The asker's side: when the `cancel-request` is `Posted`, a friend whose card has `AddedByRequestId` = `R` (a "yes"
came first, R3) is removed as well, without a line. If that "yes" already made the friend and the `cancel-request` then fails,
or Holm ends before it is `Posted`, the friend stays (as on the other side) and no entry comes back; a failure shows the same
"Couldn't withdraw" line, and the user can remove the friend. If instead the sender is a friend whose card has `AddedByRequestId` = `R`, the friend is removed
in the same way, and the line is "{name} cancelled the friend request" (as 2.10.1). In both cases only the
friend entry and what this area holds for it go (owed notes, presence): no `FriendRemoved` is sent, so the conversation stays. A withdrawal that matches nothing counts in class `stranger` (L2).

**R7. Late answers and repair.** A "yes" counts whenever it arrives within the 11 days, also after restarts. A request from a
person who is already a friend is accepted at once (R4), which repairs a friendship known to one side only.

**R8. Expiry of lists.** `ExpireLists` runs at start and every hour (*proposal*): incoming requests older than 2 days go (with `CardDone` for an open or queued card); own
entries older than 11 days go; invite entries 24 h past expiry go.

**R9. Sending "added you".** `added` with `C` = own long code, sent only in the cases of FRD-006 and FRD-010: the inbox move (S5),
taking the account's identity (V6, friends known only here), *Keep this computer's* (ACC-017, friends known only to the
account). Each goes as an `Owed` item `inbox-move` per friend (`Item` null, as for `profile`) and is paced (P3). The account cases come as `Account::FriendsMerged { identity_taken, added,
removed, updated, tell }` (`account-sync.md`): one item for each friend in `tell`. *Add back* sends none.

**R10. Receiving "added you".** Code in `C` must name the sender's key (`formats-notes.md` 6.5). Then: a server that is not
trusted (S2) or the own inbox: ignored. From a friend: their saved card is refreshed, but a server named in the card replaces the
saved one only if the saved one has none or is the relay, and never moves a friend from the relay to another host. From a
stranger: an offer in `holm3.json` `AddedYou` (at most 32; the oldest goes; a newer note of the same key replaces its offer; the
offer goes when that person becomes a friend or is blocked), card "{name} added you as a friend" (with "Another friend already uses this name — verify
before adding" if one does) with *Add back* and *Not now* for 30 s, or a 4 s line if the notch is busy; *Not now* only closes the card and the offer stays on *Add a friend*. *Add back* makes the friend at once
without a note and shows "{name} is now a friend" or "{name} is already your friend". The note counts as handled only after
`holm3.json` holds the offer (`architecture.md` 4.2 step 6).

### Door (FRD-012, CRY-029)

**D1. Order of checks**, for every opened note (`NoteToDoor`), as `architecture.md` 4.2 step 2 and `relay.md` R6; the first that says no ends it
silently with a counter in the log: relay id seen; form; opens (`formats-notes.md` 6.1 to 6.3, 6.5); sender blocked (B2); time
within `now - 605,100 s` and `now + 300 s`; sender's server blocked (S7: the server of a friend's saved card; a stranger's card
is checked where it is read, R4 and R10); sender silenced (G4); replay id known
(`formats-notes.md` 6.8); sort (D3); gate (G); hand to the area. The replay id enters the handled list only on `NoteDone`, so a note
that waits in memory comes again after a restart.

This area calls `door(gate, known, now, note) -> Drop, Queued or Pass(Own, Friend or Stranger)` (`relay.md` R6 step 5). `gate` is the one
gate state, owned by `holm-social` and used only here and by `GateRelease`. `known` is read-only: blocked keys, friends, own
key and `DeviceId`, the request ids of `IncomingFriendRequests` with their senders and the friends' `AddedByRequestId` (so a
`cancel-request` that matches is told from one that matches nothing, L2), the live, revoked and expired codes with their keys (or "not derived yet") and which are taken, the handled list, the replay
ids of open tickets the `seen` flag of `NoteToDoor` as "replay id known" and, for a group kind, the answer from the copy of `GroupsChanged`:
`Member`, `UnknownGroup` or `Refused` (left, or the sender is not in it). Until the first `GroupsChanged` of this run the
answer is `NotYet`: a group kind is then sorted and gated as if the sender belonged to the group (D3, G2: delayed, never
dropped as a stranger's) and counts no violation. `chat.md` checks the sender against its Book when the chats are loaded and
drops a stranger who is no member (B3, I9). `GroupLeave`, reactions, edits and list parts are covered the same way. `note` carries `waited`, relay age and ticket.

**D2. Blocked.** A blocked key's note is dropped right after it is opened (D1: the block check follows opening), before it is
sorted or handed to an area and before any write. So is everything that
names a blocked key as sender inside a group.

**D3. Sorting.** Own key: an own computer if `D` is a device id other than `DeviceId`; without a valid `D`, or with this
computer's own, the note is dropped. A key in `Friends`: friend. Else stranger. From a stranger only `request`, `response`,
`cancel-request`, `added`, the group kinds of a group the stranger belongs to, and
`group-chat` of a group neither known nor left (`chat.md` I3, I8) go on; everything else is
dropped and does not count as a violation, except a part of a group list from someone who is neither a friend nor in that group
(G4). That answer is made from this area's copy of `GroupsChanged`, so `inbox` needs no chat type.

**D4. Freshness and routing.** Age is the smaller of "now minus `T`" and the relay age, as long as now minus `T` is at most 645 s
(10 min 45 s); else now minus `T` (`formats-notes.md` 6.6). Kinds and their limits are in table L1. Friends' kinds are handled
here; this area hands each note of another kind to its area (`NoteForArea`): `chat`, `react`, `chat-edit` and group kinds go to `chat.md`,
`files` to `transfer.md`, `stream` and `video-call` to `streams-and-calls.md`. A kind this Holm does not know is ignored without an answer. Handled replay ids taken
over from old Holm are kept; entries without a time get now as their time and so stay 7 more days (K1).

**D5. Answering the ticket.** Every note this area gets ends in one of three: `NoteDone(ticket)` once what it caused is `Written`
(`settings.json` or `holm3.json`), or at once if it passed `door`, changed nothing on disk and came from a friend or own computer; `NoteDropped(ticket)`
for every note `door` answers `Drop` (from anyone, `relay.md` R6 step 5) and for a stranger's note that is ignored or refused
later, so it adds no id and schedules no write (FRD-012); `NoteHeld(ticket)` while
it waits: in a gate line or over its bound (G2), for invite keys (C7), or while `Settings` is not `Loaded` (*State*). The inbox position does not pass a held
note, and a held note gets `NoteDone` or `NoteDropped` later.

### Gate (FRD-025, CRY-022 to CRY-024)

**G1. One gate per sender** (key), at most 512 tracked; when full, the one longest unseen goes first, silenced ones last. Own
computers pass without counting. Each note takes a token of its class (table L2), except a friend's (or group member's) note that
arrived as catch-up (relay age over 30 s, `chat.md` I5). Strangers' notes and wrong proofs always count.

**G2. Without a token.** Friend, classes `msg`, `group`, `small`, `list`, `card` (a sender who is not a friend but whose group kind
passed D3 is treated like a friend for `group`, `small` and `list`: delayed in a line, not dropped): the note waits and is handled when its class has a token again (`GateRelease`). `msg`, `group`, `small` and `list`
share one line per sender, in order; `card` notes wait in their own order beside it, so they hold no message back. The inbox position does not pass a waiting note. The line holds
300 notes (*proposal*, same number as `chat.md`), counted over both waiting orders of that sender together. A note that finds it full counts one violation and is not taken in: it is
answered `NoteHeld` and forgotten, so the relay delivers it again after the next start; the 300 in line stay and go on. A
released note goes through D2 and D3 again, since its sender may have been blocked or removed meanwhile. On this receiving side a group's member list
counts as **one** event however many parts it has (the first part of a group id and version takes the token); what Holm sends is
counted per part, as an old receiver counts (`chat.md`). Friend, classes `offer`, `talk`: dropped. Stranger: dropped; all strangers together
get at most 15 requests a minute (class `stranger` total). The group notes of the first sentence are not this case.

**G3. Quiet after "Decline"** (received side). When the user declines a friend's file, stream or call, or its question runs
out (the fact `OfferDeclined(key)`; BEA-012), and not an automatic "no" because busy or full screen, offers from that friend are dropped for 30 s; a further decline within 10 min of the previous one
makes the next pause 60, 120, 240, then 300 s; 10 min without a decline starts again at 30 s. Two offers need at least 15 s
between them, counted from the last one let through. An offer dropped for either rule gets no answer.

**G4. Violations and silence.** A violation is: a stranger's note dropped by G2; a friend's offer dropped by G2 or G3; a full line;
a part of a group list from someone who is neither a friend nor in that group (at once). Not violations: old, unreadable or
repeated notes, waves, strangers' notes of a friends-only kind, catch-up, a group note delayed by G2. Three violations within 10 min silence the sender for
5 min, the next time 30 min, then 24 h; the steps start again when the last silence began more than 24 h ago. While silenced,
everything from the sender is dropped, answers and removals too. The log gets at most one line per minute and sender; the "shortened key"
of CRY-024 is the first 4 bytes of SHA-256 of the key, never characters of the key itself. A restart clears all gates. Unblocking (B4) clears that person's gate.

### Pace (FRD-031)

**P1. One rule for every note to a friend.** Before a note to a friend leaves, the pace of that receiver (table L3) is asked:
"now" or "at t". Answers to requests, withdrawals of own requests and `removed` are never held. Waves have their own rule (W1).
Own computers are not limited by their receivers; the relay's limits hold for them too. Then the relay gatekeeper (`relay.md`,
`architecture.md` 8.2) checks the relay's limits; the stricter answer counts. The sent times are recorded in `Pace`.

**`Later` is no failure** (`relay.md` P3). The area keeps the sealed note in memory and posts it again at `at` (`Repost`; a `files`, `stream` or `video-call` note is not
kept sealed: it is built and sealed again when posted again, `formats-notes.md` 5, item 4):
requests, answers, withdrawals and `removed` stay in flight, their entries as before; an `Owed` item stays owed; a `wave` is
posted again only if `at` is within 120 s of the click, else it failed (W1); `ping`, `here` and `device` are thrown away, the
next round asks again; an invite card is waited for or refused as C2 says. Lost at `Ending`: an answer or a withdrawal leaves its entry listed
(T1, T2); a request that had not left stays listed like a sent one (a crash can't be told apart), and asking again sends it (R1); a `removed` that had not left is lost, as one that failed with nobody there to read the dialog.

The class a note carries to the relay is one of `relay.md`'s *Pacing table*: `chat`, `offer`, `profile`, `stranger`,
`answer`, `presence`, `hello`.

**P2. Reserve.** The receiver counts whole seconds from arrival, so each spacing of L3 is taken 2 s longer when sending
(*proposal*: 15 s becomes 17 s, 200 s becomes 202 s; the chat rows of `chat.md` use the same).

**P3. Profiles and "added you" to a friend not heard from.** At most 2 notes of the class `card` may be on their way to a friend
who has not been heard from since they were posted (O3). A newer profile then replaces the owed one (`Owed` `profile`, one per
friend, made from the current profile when it goes) and waits until the friend is heard from (O2 asks for them); then it goes after the spacing of
L3 (one per 200 s). Profile edits in between are never sent: only the newest version goes.

The count rises on `Posted`. It is 0 again when the friend is heard (O3), or when the newest post is more than 7 days old (the
relay holds no note that long, as `chat.md`). An old receiver counts from arrival, and the held notes all arrive when it returns:
so when a friend is heard with a count above 0, the area calls `Pacer::heard(to, class, count)` before the count is cleared; for the `card` count the `PaceClass` is `profile` (the pacer
has no class `card`; `card` stays the name in `Unheard`). It
sets that receiver's bucket to capacity minus count, at least 0, so the next note waits its full spacing.

**P4. Offers.** Files, stream and call share one allowance (L3). A second file send within the spacing waits by itself and the
send shows "Sending in {n} s" (*text wanted*; `transfer.md` S.2). A stream or call within it is held back by `streams-and-calls.md` P.1 (texts of CAL-031). After a "no"
from a friend to a file, stream or call, the next offer waits as G3 counts it on the other side (30, 60, 120, 240, 300 s, from `LastNo`);
after "busy" to a call only the 15 s spacing. The `LastNo` and sent times survive a restart (`holm3.json`, last 24 h).

**P5. "Files are waiting".** One `waiting` note per friend every 6 h, however many files wait, and at most 4 within 24 h. The area
checks both against the times in `Unheard`, class `waiting`, so a restart changes nothing; hearing the friend clears the count,
not the times. When four of them went out unheard they used up the friend's `talk` allowance, so the next `ping` or `here` after
the return waits 5 s (P3: `Pacer::heard(to, presence, count)`).

### Presence (FRD-013 to FRD-015, HUB-026, HUB-027)

**O1. Signs of life** (a friend is *heard*): `ping`, `here`, `wave`, `stream`, `video-call`; and `chat`, `react`, `chat-edit`, group
notes and `waiting` that are at most 30 s old. A note marked `waited` (`relay.md` R5) never counts, whatever its kind. Chat kinds
are handled by `chat.md`, which reports their sign of life with `ChatHeard(key)`; stream and call notes reach this area as
`CallHeard`. Not: `files`, `profile`, `request`, `response`, `removed`, `added`. A friend is online
for 2 min after the last sign of life.

**O2. Asking.** `ping` with the own activity (O6) to: the first 8 friends (in the order of `Friends` in the file) on `ShareViewOpened`; every friend on *Active now* while it is open (O7); a friend for whom chat waits (CHT-037)
when Holm starts, when the relay connects again, and when the item is new. For a friend for whom chat messages wait
(`WantsToKnow` with `waiting`), also every 15 minutes for the first 2 hours, then every hour (CHT-035, CHT-037). For a friend for whom P3 holds an `Owed` item:
every 6 minutes (`OwedAsk`, *proposal*), so the newest profile arrives within 10 minutes of their return (FRD-031). The 15-minute
and hourly times count from the first `waiting: true` of this run for that friend. Waiting files:
when `transfer.md` sends the fact `AskFriend(key)` (its schedule, L.3); the fact `TellWaiting(key)` likewise posts the `waiting`
note (P5). Friends keeps no schedule of its own for waiting files (BEA-019). On `DevicesWanted` the own computers are asked to
report again (BEA-005). Nobody is asked more than once a minute, except by the `after_run` ask below. Only when
Beam is on and the identity is `Loaded`.

`WantsToKnow(friend, waiting: false, ..)` is one ask; `waiting: true` also starts the 15 minute / hourly asking, until
`waiting: false`. A `waiting: true` that follows a `waiting: false` counts as a new item: it asks at once, held back only by
the once-a-minute rule. An ask that the once-a-minute rule holds back is sent when the rule allows, not dropped. With `after_run`
(the ask 12 s after a run of posts, `chat.md` O4) the rule does not hold it back; L3 still does.

**O3. Answering.** A `ping` from a friend at most 30 s old, or a `waiting` at most 24 h old, gets `here` with the own activity, at
most once per 10 s per friend (BEA-027). Strangers get nothing. A friend heard sends `FriendHeard(key)` (chat, Beam and P3 use it) and, if they were offline,
`FriendOnline`.

**O4. Losing someone.** 2 min after the last sign of life: `FriendOffline`, activity cleared, achievement count kept until Holm
ends. An own post that ends in `PostFailed`, or `SendFailed(key)`, marks that friend offline at once (`Later` does not). `RelayState` changes nothing by itself.

**O5. Order on the relay.** With more than 20 friends, the first round of `ping` notes is spread so that the gatekeeper never
answers "later" for chat (*proposal*: 10 per 30 s); chat goes first (SRV-027). Presence takes at most half of any window of
the gatekeeper, the one for inboxes new in an hour included (`relay.md` G2), so friends beyond that are asked in a later round.

**O6. What is shared.** With `ShareActivity` on, the first that applies, in this order: streaming (`stream`, "Streaming their
screen"), a call in another app (`call`: "In a call", the app's name; needs the switch *Calls*), a game (`game`: the program name
with a capital first letter, no detail; a full-screen program in front on the notch's display that is not a browser (the list and
short names of `streams-and-calls.md`, call detection) and not one of the players listed in HUB-026), music playing (`music`: the
title, then the artist, or the player if there is no artist), a running timer (`timer`: "On a timer", "{time} left"; "{time} left" is `ends - now`, worked out at each send). Paused music and
paused timers don't count. `Y` is the kind, `V` the title, `W` the detail (streaming: `V` "Streaming their
screen", `W` "to {n} friends" or "to one friend", never names; CAL-010). `Z` is the start and stays while kind and title stay the same. Texts cut at 80 characters; fixed words
in the sender's language. `Q` is the number of unlocked achievements. With `ShareActivity` off: `Y`, `V`, `W`, `Z`, `Q` are null.
Online is shared either way; only Beam off hides it (decision a of FRD-013).

**O7. Active now.** While the page is open: every friend is asked at open (more than 20 in turns as O5); a friend online is asked again 90 s after their last sign
of life (*proposal*: before the 2 min run out); offline friends are asked in turns as O5 (10 per 30 s), round after round, so all
are asked.
The page is rebuilt on every presence change and every minute (`ActiveRound`), with the texts of HUB-027. Closing the page cancels
all of it. Beam off: nobody is asked. *Stream to* is missing for a friend whose activity is `stream`. Unknown `Y` from a newer
Holm shows the friend as just online.

### Profile (FRD-016, FRD-018, FRD-028)

**F1. Editing.** The editor previews at once; *Apply* or Enter saves and sends; *Discard* keeps the old profile. Name at most 40
characters and status 60, counted as grapheme clusters; the name is also cut to fit 40 UTF-16 units between whole characters
before sending. Empty name: the computer account's name. Clicking the chosen colour again clears `ProfileColor`. The 6
colours to choose from are the list of F5, in that order.
The cleaning and cutting of the profile's name and status is a pure function in `holm-base`, used by `Friends` and by the
Profile drafts in `holm-ui` (`view-models.md` D1).

**F2. Picture.** The file picker offers `.jpg`, `.jpeg`, `.png`, `.bmp`, `.gif`, `.webp` and all files. In a job: refused over 8,388,608 bytes or
over 8192 px a side (`{size}` is the file size in MB with one decimal, *proposal*) ("The picture is too large ({size}). Choose one under 8 MB and 8192 pixels." *text wanted*); not a picture: "Holm
can't read this picture. Try a JPEG or PNG."; an animated GIF takes its first picture. Then the middle square, scaled to 64 × 64
and encoded so the bytes are at most 1500: PNG first, then JPEG at falling quality 85, 70, 55, 40, then 48 × 48 and 32 × 32
with the same list (*proposal*); transparent parts turn white in a JPEG (*proposal*). If nothing fits, `ProfilePicture` keeps the 32 × 32 JPEG of quality 40, the editor says friends
won't see the picture (*text wanted*) and the profile is sent without one. A picture saved by old
Holm over 1500 bytes goes through the same shrinking before it is sent.

The result of a choice is kept as the candidate picture (a number that rises with each choice; the encoded bytes and the
decoded pixels) until the Holm window closes (`Friends` hears `HubWindow(Closed)`). Candidate numbers start at 1. The profile view carries `candidate: Option<{ number, picture: PixelsId }>`.
`ProfileApplied` with `Use(number)` saves the bytes of that candidate, an older or unknown number leaves the picture as it
is, and `Remove` removes it.

**F3. Sending.** A friend is owed the profile (`Owed` `profile`) when the card's `ProfileSent` differs from the hash of the current
profile. That is checked for every friend when the Book and identity are first `Loaded`, on `ProfileApplied`, a synced profile
and `FriendsMerged`, and for one friend when they are added or send their own profile (as 2.10.1). The note is made from the
current profile when it goes (P3), and `ProfileSent` is set only on `Posted`, to
the first 22 characters of base64url(SHA-256(UTF-8 of name, LF, status, LF, colour, LF, then the picture bytes)), each value as it
goes into the note (the cut name, the picture bytes sent), a missing
value counting as empty (the value 2.10.1 compares). A name is always sent; an empty status,
colour or picture is sent as null, which clears it at the friend.

**F4. Receiving a profile** (`formats-notes.md` 6.5): name only if not empty; status, colour, picture replaced, null clears. Saved in
the friend's card.

**F5. Default face.** Initials: first grapheme cluster of the first and of the last word of the name, upper case; one word gives one;
empty gives `?`. Colour: the friend's picture, else the colour the friend chose, else the name colour: h = 0; for each UTF-16 unit u:
h = h × 31 + u (32 bits, wrapping); drop the sign bit; `h mod 6` picks from `#FF7A59 #34C759 #5E5CE6 #FF2D55 #32ADE6 #FF9F0A`. A
picture is looked up by key only: strangers, people nearby and requests always get initials and the name colour. A new group takes
its colour by the same rule. The initials and name colour rule is the pure function `default_face(name, chosen colour)` in
`holm-base`; the Profile preview in `holm-ui` uses the same function (`view-models.md` D3.1).

**F6. Badge.** A table of six key texts (one *Admin*, five *Dev*), copied unchanged from 2.10.1 by the reference-data job of `ci.md`,
gives the badge beside the name, with the tooltip "Holm admin, checked by their key" or "Holm developer, checked by their key".
Nothing but the key counts. A test checks that every key in the table is valid.

### Waves (FRD-017, HUB-028)

**W1. Sending.** Once per friend in 30 s and 20 per hour in total, measured on the monotonic clock (a clock set back changes
nothing). Too early: "You just waved at {name}" / "again in {n} s", nothing sent. Else `wave` is posted; on `Posted` "You waved
at {name}"; on failure "Couldn't deliver the wave to {name}" (*text wanted*) and the counts are given back, so the user may try
again at once. The lines of W1 are `Popout(ToolLine)`, answers to the user's own action. Every other line of this document in the notch (N1, R3,
R5, R6, R10, B1) is `Popout(FriendLine)`, also when it answers a click, so that all friend events pass quiet hours alike.

**W2. Receiving.** From a friend, at most 120 s old, with `Waves` on, not over a full-screen app or with the notch hidden: card
"{name} waves at you" / "Just saying hi" with *Wave back* and *OK* for 12 s, or a 4 s line when busy. Once per friend in 30 s and
20 per hour shown; the rest are ignored and are no violation.

**W3.** The sender never learns whether the wave was seen.

### Devices (FRD-019 to FRD-021, CRY-029)

**V1. Device id.** `DeviceId` is made (32 lower-case hex) before the first `device` note or other note to an own computer is sent,
and never synced; while there is none, every valid `D` of an own note is another computer. A note of an own computer is told
apart by `D`.

**V2. Hello.** When the relay connects with an identity and an account (or a known own computer), one `device` with `H` = `true` goes
to the own inbox. Any own `device` with `H` = `true` gets one `device` back, at most every 10 s. While at least one other own computer
is listed, a `device` with `H` null repeats every 4 min (`DeviceHello`). With none listed, nothing repeats and nothing is written.

**V3. List.** Each own `device` note puts its sender in the list: name cleaned of control and direction characters, empty becomes
`Holm`; the same name with a new id replaces the old entry; at most 32 (the oldest last word goes). An entry stays 30 min after its
last word. Opening the share view sends `device` with `H` = `true`, at most once a minute.

**V4. Failed send.** A send to an own computer that fails (`DeviceSendFailed`, or an own post to it that ends `PostFailed`)
removes it (`DeviceGone`) until it speaks again. A file names its target; the other own
computers ignore it (`transfer.md`).

**V5. Copies of own messages.** `chat.md` O7 sends them only when `copies_wanted()` holds: signed in to an account, or an own computer
heard from in this run. Copies are made and kept by `chat.md`; the other computer shows one as mine and not unread, also when it connects later, within the
7 days the relay keeps it (`chat.md` I3).

**V6. Account identity.** When the account area brings an identity (`crypto.md` A.6) and it replaces the local one: incoming
requests are cleared, the replay ids are kept, the last 7 days of the inbox are fetched (`relay.md`), and friends known only here
get an `inbox-move` "added you" (R9). On a computer without an identity the same happens: it takes identity A and the merged friends, and a note handled before shows
no second time (message ids, `chat.md`). The friend lists are merged by `account-sync.md` (latest add or remove wins); this area
accepts only entries whose key and inbox pass `formats-identity.md`, and does not take verified marks or blocks from the account.
`Account::FriendsMerged { identity_taken, added, removed, updated, tell }`: the friend list in memory is already merged and
its save is queued. For `added` this area does what it does for a new friend, with no note unless the key is in `tell`. For
`removed` it drops what it holds for that friend (requests, owed notes, state) and sends that friend nothing; it sends no
`FriendRemoved`, so the conversation stays. Then `FriendsChanged` and a quiet `FriendsCount`.

### Remove, block, verify (FRD-022 to FRD-024, CRY-025)

**B1. Remove.** A removed or blocked friend's `Owed` items of this area's kinds (`profile`, `inbox-move`) and presence are dropped (chat's
items are `chat.md`'s, B6: the person stays a member of shared groups and still gets their notes); notes still in their gate line are released
through D2 and D3 (G2). A removal by the account merge sends no `FriendRemoved` (`account-sync.md`), so the conversation stays.
The person's incoming and own requests go too. *Remove friend…* asks "Remove {name}?" / "This removes the friend and deletes your local conversation history.", then removes the friend and sends `FriendRemoved(key, by_me, name)` (chat deletes
the conversation, CHT-017), saves, then posts `removed`. On failure the dialog "Couldn't notify {name}. They may still have you as a
friend." Received `removed` from a friend: the friend goes, `FriendRemoved(key, false, name)`, the line "{name} removed you" (decision a
of FRD-029). From a stranger: ignored.

**B2. Block.** *Block friend…* asks "Block {name}?" / "This removes the friend, deletes your local conversation history, and blocks all future
messages, requests, and offers from their key." with *Cancel* and *Block* (menu entry, question and explanation in the user's
language), then: friend, requests in both directions and offers of that key removed, key into
`BlockedKeys`, name into `BlockedNames`, `FriendBlocked(key)`, save. Nothing is sent. The own key can't be blocked. Blocks apply
to this computer only and are never synced.

**B3. Blocked list.** *Settings › Friends* lists `BlockedKeys` with the name from `BlockedNames`, or for entries without one the
first 4 bytes of SHA-256 of the key as 8 hex digits and "…" (*proposal*; key texts all begin alike), each with *Unblock*.

**B4. Unblock.** Removes the key and name, clears the gate (G4). The person is a stranger again. Entering a blocked person's code
(C5) asks "{name} is blocked. Unblock and send a request?" (*text wanted*) and sends nothing before *Unblock*.

**B5. Verified.** *Mark verified* (in `chat.md`'s dialog) starts the safety number job (`crypto.md` F14); on its answer the number
goes into `VerifiedSafetyNumber` with the date in `KeyPinnedAt`. For every friend with a stored mark the job runs again when
the Book and identity are first `Loaded` and after `IdentityChanged`. The mark counts only while it equals the current number; a new own identity or a new friend key voids it. It
survives a card refresh and is never synced. A friend with the same name as another shows "Duplicate name — check safety number".

### Servers (FRD-007 to FRD-011, FRD-026, FRD-032)

**S1. One route.** Every note goes by HTTPS to the receiver's inbox on the trusted server (S2), through the relay area. No local or
direct route. A card without a server, or with `https://ntfy.sh`, is reached on the relay under the same inbox name, unless
`AllowLegacyNtfy` is on and the card names ntfy.sh (S6). Sending files to a friend instead of a nearby device is `transfer.md`'s. A failed send
is never hidden: the sending area shows it. If a send to a nearby device fails and its name matches exactly one friend, the files
go to that friend instead; with two friends of that name, or none, they don't (`transfer.md` S.4).

**S2. Trusted servers.** The relay `https://relay.holmnotch.ch`; ntfy.sh only with `AllowLegacyNtfy` (S6); the
user's own server of S4. A card with `https://ntfy.sh` written out counts as a card without a server while the switch is off. Every
other server in a card is refused before any connection (`dialler.md`). A friend on the relay whose inbox name does not match
`^wnf-[a-z2-7]{26}$` (`formats-relay.md` 2.2) gets nothing; the user reads "{name} must send you a new code." (*text wanted*).
On the own server or ntfy.sh any inbox name of 1 to 64 of `A-Z a-z 0-9 _ -` is used (relay contract 7.1).

**S3. Following the own inbox.** While Beam is on and the identity is `Loaded`, the relay area keeps the connection (`relay.md` R1
starts and stops it). What FRD-008 asks is met there: a note left while Holm was closed comes exactly once (R6, position and
replay ids), a lost connection comes back by itself (R8), the system proxy is used (`dialler.md`), and after a 401 the token is
not tried again for 24 h (Q1).

**S4. Own server.** A valid `FriendsServer` (server check of `formats-identity.md` 6.4) replaces the relay for the own inbox and in
the own cards; an unsafe one is cleared at start (K1). Hidden, as in 2.10.1. A `FriendsServer` whose host and port are the
relay's, or ntfy.sh's while `AllowLegacyNtfy` is off, counts as not set (relay contract 7.1): the relay follower runs and own
cards name the relay. The value stays in the file.

**S5. Inbox from before the relay.** Once, when the identity and the Book are first `Loaded` and `holm3.json` has no `InboxMove`
(only an identity taken over from old settings gets here; one made or brought by this Holm has `InboxMove` already, I2):
`FriendsRelay` false: every friend gets an `inbox-move` item and `HideInvites` is set (C1); true: only friends whose card has no
server get one. Items and `InboxMove` are written to `holm3.json` in one save; only after its `Written` is `FriendsRelay` set true in
`settings.json`. A start that finds `InboxMove` with `FriendsRelay` false only sets the flag. So the announcement is queued once, and
an item not yet `Posted` survives any restart. The items go through P3 and the gatekeeper (class `profile` may bring at most 12 new inboxes an
hour, `relay.md` G2), so 50 friends take about 4 to 5 hours.

**S6. Legacy ntfy.sh.** Only with `AllowLegacyNtfy`, as 2.10.1: a second follower reads the own inbox name on `https://ntfy.sh`
whenever the relay follower is wanted, also while it waits, is locked, cut off or stopped (`relay.md` O3); a friend whose card
names ntfy.sh is posted to there; a friend on the relay whose post ends in
`PostFailed` (not `Later`) gets the same note once more on ntfy.sh under the same inbox name. Requests, answers, withdrawals, files,
streams and calls are never sent again that way. A `request` to someone who is already a friend (asking again, R7) is
handed to the relay area with `friend_on_relay: false`, so it is not repeated either. The follower and posts use `relay.md`'s objects, without the read token and without
the relay's limits. With an own server (S4) there is no relay follower and so no ntfy.sh follower; `FriendsSince` belongs to
the one follower of the own server.

**S7. Fork hosts.** A host that contains `holynotch`, or is `elifox.ch` or `62-83-85-236.sslip.io` or under them, is refused in every
card, group member and send, before any connection (`formats-identity.md` 6.4 rule 7). Holm's own notes carry `B` = `holm` only.

**S8. Own cards.** Every card this Holm gives away names `https://relay.holmnotch.ch` (or S4's server), from the first one on.

**Reasons.** Where a step shows "the reason" or "{reason}" (C2, C6, R1, R5, R6), it is the plain words of `storage.md` S10 for
`HM-I01`: for a note to a person "the inbox answered <number>" or "couldn't reach their inbox"; for an invite card (post and
lookup) "the server answered <number>" or "couldn't reach the server".

### Cards in the notch (FRD-029, FRD-030)

**N1. Events.** The texts and times of the table in FRD-029. Every friend card is asked for with
`Card(Request { kind: FriendRequest, id, look, buttons, auto_hide, waits: false, running: false, line })`; the area keeps which
`id` is which. Face: initials on the name colour (F5). The area keeps the last `NotchCanShow`. Only a request card is asked for
while it is false; "added you", copied code and wave cards are asked for only while it is true, so they take the free slot and
never wait in the queue (a wave card shares the silence row of requests, which differs only when hidden or full screen, where no
wave is asked for). A request card answered `CardRefused(Silenced)` (full screen, hidden) is asked for again on the next
`NotchCanShow(true)` while the entry is `Waiting`; any other card refused is handled like one that could not show.
Buttons by number (`CardAnswered`):

| Card | Buttons 0, 1 | `auto_hide` | When the notch can't show |
| --- | --- | --- | --- |
| request | *Accept*, *Decline* | 30 s | still asked, with `line`: with the slot busy `notch-cards.md` shows the line and queues the card; full screen or hidden: refused, asked again later |
| "added you" | *Add back*, *Not now* | 30 s | only a `Popout(FriendLine)`, 4 s; never later |
| copied code | *Add*, *Not now* | 20 s | not offered (N3) |
| "Adding your friend…", "Asking {name}…" | *Cancel* | 60 s; the same `id` is asked again every 50 s while the attempt waits (`CardEnd`) and the card was not ended | the result comes as a line |
| result of an attempt (same `id`) | none | 5 s | line |
| wave | *Wave back*, *OK* | 12 s | a `Popout(Wave)`, 4 s |

A request whose card ran out or was put away is not asked again; it stays on the page with the count. After an answer or a
withdrawal `notch-cards.md`'s queue shows the next one. Friend events pass quiet hours and *Mute pop-outs* (NTF-028).

**N2.** A withdrawn request closes its own card.

**N3. Copied code.** On `ClipboardCopy(seq, text)` (at most 10,000 characters; private clipboard content is never read, platform docs): an
invite code only with its `HOLM` prefix (`formats-identity.md` 7.1), else a long code, else nothing here (Beam code is
`transfer.md`'s). Skipped silently: own codes, existing friends (long code), blocked keys (long code), the code offered last. If the lookup of an
offered invite code finds a blocked key, the card closes and nothing is sent; unblocking is offered only for a typed code (B4). Not offered while Beam is off,
`NotchCanShow` is false (a card or transfer holds the slot, or the notch is hidden or full screen); never offered later. Invite: "Holm invite code copied / Add
the friend who sent it?" with *Add* and *Not now* for 20 s; *Add* shows "Adding your friend… / Looking up the invite" with *Cancel*,
then C6's result. Long code: "Add {name} as a friend? / Then you can beam each other files, anywhere"; *Add* sends R1 and shows
"Asking {name}… / Waiting for them to accept or decline" for up to 2 min, then the result or "Request sent to {name} / You'll be
friends as soon as they accept". Names are shown whole.

**N4. Cancel.** *Cancel* cancels the attempt in the core first (`crypto.md` F.3), so a late job answer is dropped. A request already
posted is withdrawn (R6); a friendship that came of it is undone on both sides by the same withdrawal. An attempt that posted a
request and was cancelled is kept in memory until its withdrawal is `Posted`; at `Ending` without that, the own entry stays and is
listed with *Withdraw*. Waiting blocks nothing: offers of files, streams and calls take the card's place; the result comes later as
a line of N1.

### Start (FRD-027)

**K1. Tidying**, only when `Settings` is `Loaded` and the write permit is `Open` (`storage.md` S3 step 9): empty and double friend
entries removed (same canonical key; the last one stays; both old spellings of the key are read), the own card removed, entries
with an invalid key kept in the file and not used, `BlockedKeys` in canonical form (and compared so), once each and invalid ones dropped, unsafe `FriendsServer`
cleared (and `FriendsRelay` set `true`, as `storage.md` S3 step 9, so S5 takes its second branch), incoming requests above 32 dropped (the newest stay), expired lists by R8, `FriendsSeen` paired with times, missing times
set to now. A damaged entry never stops the start.

### State tables

**T1. Own request** (`PendingFriendRequests` entry).

| State \ Event | `Posted` | Post failed | "yes" arrives | "no" arrives | *Withdraw* | 2 days pass | 11 days pass | Holm starts | Asked again | `Later` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Posting` | `Sent` | a new entry gone, an older one stays; result shows the reason | friend made, gone | gone, line | marked, withdrawn after `Posted` | cannot happen | cannot happen | `Sent` (the post may have gone; not resent by itself) | ignored (one try at a time) | stays, posted again at `at` |
| `Sent` | cannot happen | cannot happen | friend made, gone, line | gone, red line | `Withdrawing` | `Hidden` | cannot happen | `Sent` | `Posting`, same id, `sent` = now | cannot happen |
| `Hidden` (not listed) | cannot happen | cannot happen | friend made, gone, line | gone, red line | not offered | stays | gone | `Hidden` | `Posting`, same id, listed again | cannot happen |
| `Withdrawing` | gone | stays listed, line with the reason | friend made, entry gone; the `cancel-request` on its way undoes it on both sides (if it fails: R6) | gone | ignored | stays | gone | `Sent` (listed again with *Withdraw*) | ignored | stays, `cancel-request` posted again at `at` |

**T2. Incoming request** (`IncomingFriendRequests` entry).

| State \ Event | Card shows | *Accept* | *Decline* | Answer posted | Answer failed | Sender withdraws | Same id again | 2 days pass | Sender blocked | Holm starts |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Waiting` | stays, card 30 s | `Answering(yes)` | `Answering(no)` | cannot happen | cannot happen | gone, card closes, line | card refreshed | gone | gone | `Waiting` |
| `Answering` | ignored | ignored | ignored | gone (yes: friend), line | `Waiting`, red line | gone, line; the later `PostAnswer` does nothing (R5) | ignored | stays until answer | gone | `Waiting` |

**T3. Invite code** (`FriendInvites` entry).

| State \ Event | Page opens | Right proof arrives | *Revoke and renew* | 1 h left | Expiry | 24 h after expiry | Holm starts |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `Live` | shown | `Taken`; `Used` (gone) once the "yes" is `Posted` | `Revoked` after the new one is accepted | `Live`, not shown again (a new one is made) | `Expired` | cannot happen | `Live`, keys derived again |
| `Revoked` | not shown | normal question | stays | stays | `Expired` | gone | gone (wrong proof) |
| `Expired` | not shown | accepted if the time rules of C7 pass, else normal question | stays | stays | stays | gone | `Expired` |

`Taken` is `Live` with the "yes" on its way (in memory): a second right proof is a normal question, a failed post gives `Live`
again.

`Revoked` is in memory only; on disk a revoked code is gone from `FriendInvites` (old Holm forgets it too) and its proof is kept in
memory until 24 h after the code's expiry; after a restart a request with that proof is a wrong proof.

**T4. Presence of one friend.**

| State \ Event | Sign of life | `ping` from friend | 2 min without sign | Post to friend fails | *Active now* opens | Beam off | Friend removed |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `Offline` | `Online`, `FriendOnline` | answer (O3), `Online` | stays | stays | asked | stays | gone |
| `Online` | stays, time renewed | answer, stays | `Offline` | `Offline` | asked if last sign over 90 s | `Offline` | gone |

**T5. Own device entry.**

| State \ Event | `device` from it | 30 min without word | Send to it fails | 33rd device appears | Holm ends |
| --- | --- | --- | --- | --- | --- |
| `Listed` | time renewed; question answered | gone | gone | gone if oldest | gone |
| (not listed) | `Listed` | – | – | – | – |

**T6. Add attempt on a card.**

| State \ Event | Keys derived / card found | No card twice | Request posted | Result arrives | 25 s or 2 min pass | *Cancel* | Another offer comes | Holm ends | Request post failed |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Looking` | `Requesting` | `Done` "unknown or expired code" | cannot happen | cannot happen | cannot happen | `Cancelled`, nothing sent | offer shows, attempt goes on | gone, nothing sent | cannot happen |
| `Requesting` | cannot happen | cannot happen | `Waiting` | cannot happen | cannot happen | `Cancelled`, withdrawal after the post answers | as above | own entry stays (T1) | `Done` with the reason (R1) |
| `Waiting` | cannot happen | cannot happen | cannot happen | `Done` with the result | `Done` "Sent…" | `Cancelled`, R6 | as above | own entry stays | cannot happen |
| `Cancelled` | dropped | dropped | R6 | dropped; a friendship is undone by R6 | – | ignored | as above | own entry stays with *Withdraw* | dropped, nothing to withdraw |
| `Done` | – | – | – | line of N1 | – | – | – | – | – |

A found card with the own key or a friend's takes `Looking` to `Done` with that result; a blocked key: C6 on the page, N3 on a card.

## When something goes wrong

| Step | What fails | User sees | Kept | Tried again |
| --- | --- | --- | --- | --- |
| I2 | identity can't be made or saved | failure line of `crypto.md` W3 and *Try again* | nothing | on *Try again* |
| I3 | identity can't be opened | choice page | stored key byte for byte | *Try again*, 1, 5, 30 s then every 5 min (`crypto.md` A.5), `Resumed` |
| C2 | card not accepted | "No code yet", reason, *Try again* | old live code, if any | on *Try again* or reopening |
| C3 | clipboard busy | "The clipboard is busy, try again" for 3 s | – | by the user |
| C6 | relay unreachable | "No connection" result (`HM-I01`) | field text | by the user |
| C7 | automatic "yes" not posted | normal question | request | by the user |
| R5 | answer not posted | red line, 5 s | request listed | by the user |
| R6 | withdrawal not posted | line with reason | own entry listed | by the user |
| R9, S5 | "added you" not posted | nothing (background) | `Owed` item | next connection, next start, retry after 1, 5, 30 min, then 6 h (*proposal*) |
| R10 | `holm3.json` not written | nothing | note not marked handled | relay delivers it again |
| D | any check says no | nothing | counter in the log | – |
| G2 | line full | nothing | the 300 in line | the note after the next start |
| P | held by pace | "Sending in {n} s" / the texts of CAL-031 | the item | at its time |
| F2 | picture unusable | message in the editor | old picture | by the user |
| F3 | profile not posted | nothing | `Owed` `profile` | when the friend is heard or the relay connects |
| W1 | wave not posted | "Couldn't deliver the wave to {name}" | counts given back | at once, by the user |
| B1 | `removed` not posted | "Couldn't notify {name}. They may still have you as a friend." | friend stays removed | no |
| V2 | `device` not posted | nothing | – | next connection |
| K1 | damaged entry | nothing | entry stays in the file | – |
| any | `Settings` not `Loaded` | `storage.md`'s line on the friends pages | everything | when the part loads |

Error codes: `HM-I01` for an inbox that answered with a status or could not be reached (`storage.md` S10); every other failure
takes the codes of the area it passes through.

## Limits

**L1. Freshness of received kinds** (age as in D4).

| Kind | Acted on if age at most | Source |
| --- | --- | --- |
| `ping`, `here`, `device` | 30 s | FRD-013, FRD-019 |
| `wave` | 120 s | FRD-017 |
| `waiting` | 24 h | FRD-031 |
| `request` | 2 days by `T` and by the relay's clock | FRD-005 |
| `response`, `cancel-request`, `added`, `removed`, `profile` | 7 days (time window of D1) | FRD-012 |
| `files` 45 s, `stream` 60 s, `video-call` 30 s | passed on with their age | `transfer.md`, `streams-and-calls.md` |

**L2. Receiving, per sender** (rows added to `chat.md`'s table in `pacing`; "at once, then").

| Class | Notes | Friend | Stranger | Source |
| --- | --- | --- | --- | --- |
| `offer` | `files`, `stream`, `video-call` together | bucket of 2, one back per 30 s, and 15 s between two; plus G3 | not accepted | FRD-031, CRY-023 |
| `card` | `profile`, `added`, `request` from a friend | 2, one per 200 s; waits | – | FRD-031 |
| `talk` | `ping`, `here`, `waiting` | 4, one per 5 s | not accepted | FRD-031 |
| `stranger` | `request`, `added`, `cancel-request` that matches nothing | – | 3, one per 200 s; all strangers 15 a minute | FRD-031, CRY-022 |
| wrong proofs | `request` with a proof that matches no code | 5 per sender in 10 min, 60 a minute in all | same | FRD-003 |
| not limited | `response`, `removed`, `wave` (only W2 limits it), own computers, a `cancel-request` that matches, right proofs | – | – | FRD-025 |

Every row of L2 and L3 is a token bucket: it starts full with the number "at once" and gets one token back per spacing, counted in
whole seconds. Offers also keep 15 s between two, which gives 0, 15, 30, 60 s and then one per 30 s.

**L3. Sending, per friend** (what 2.10.1 accepts; P2 adds the reserve).

| Class | At once | Then |
| --- | --- | --- |
| offers | 2, at least 15 s apart | one back per 30 s: at 0, 15, 30 and 60 s at the earliest |
| after a "no" | none for 30 s | 60, 120, 240, 300 s; again 30 s after 10 min without "no" |
| profile, "added you", request to a friend | 2 | one per 200 s; at most 2 on the way to a friend not heard from |
| `ping`, `here`, `waiting` | 4 | one per 5 s; `waiting` once per 6 h, 4 per 24 h; after four `waiting` notes unheard, the next `ping` or `here` after the return waits 5 s (P5) |
| request, "added you" to a non-friend (withdrawals are never held, but take a token here) | 3 | one per 200 s |
| chat classes | as `chat.md` | |

| Other limit | Value | Source |
| --- | --- | --- |
| Invite code | 12 h; shown again while over 1 h left; expired kept 24 h | FRD-002 |
| Card lookups | 2, 2 s apart; wait for the answer 25 s | FRD-003 |
| Proof timing | 5 min after expiry; `T` and arrival 10 min apart | FRD-003 |
| Entry field | from 10 characters | FRD-003 |
| Incoming requests | 32; listed 2 days | FRD-005 |
| Own requests | listed 2 days, kept 11 days | FRD-005 |
| "Added you" offers | 32; card 30 s, line 4 s | FRD-006 |
| Name, status, texts | 40, 60, 80 characters; name 40 UTF-16 units on the wire | FRD-014, FRD-016 |
| Picture | 1500 bytes; source 8 MB, 8192 px | FRD-016 |
| Online | 2 min; asked at most once a minute; answer at most every 10 s | FRD-013 |
| Share view | first 8 friends | FRD-013 |
| Waves | 30 s per friend, 20 per hour; card 12 s, line 4 s | FRD-017 |
| Own devices | 32; listed 30 min; hello every 4 min; answer every 10 s; 8 online (relay) | FRD-019 |
| Gate | 512 senders; line 300 (*proposal*); silence 5 min, 30 min, 24 h after 3 violations in 10 min | CRY-022, CRY-024 |
| Copied text searched | 10,000 characters; card 20 s; waiting 2 min | FRD-030 |
| Relay, per address | 20 notes a minute to one inbox, 100 kept and 180 live an hour, 120 a minute in all, 20 new inboxes an hour (Holm uses at most 16) | FRD-031, `relay.md` |

## Windows and Linux

No difference in this area. The seal of the identity differs (`crypto.md` D), the activity sources differ (full-screen detection,
call detection: `platform-windows.md`, `platform-linux.md`), and the marks for private clipboard content differ (FRD-030). Where a
system can't find a game or a call, that activity is never sent; nothing is hidden on a page.

## Tests

Unit tests run on the core with a fake clock and recorded notes; "2.10.1" means the reference side of the CI job in
`architecture.md` 10.1 (local relay, 2.10.1 code on one side).

| Test | Proves |
| --- | --- |
| identity made on *Add a friend*, inbox `wnf-` + 26, same code after restart | FRD-001 acceptance 1 |
| old settings with identity: key and inbox unchanged | FRD-001 acceptance 2, FRD-010 acceptance 1 |
| unopenable key: page shows, key still in file | FRD-001 acceptance 3 |
| code with 2 h left shown again; renew then old code gives a question; double copy feedback timer; used code disappears | FRD-002 |
| two requests with one code while the first "yes" is held: second is a question; failed "yes" keeps the code | C7, T3 |
| new identity and account identity on a fresh computer: no "added you" sent | S5, I2, FRD-010 |
| friend returns after 2 held `card` notes and 4 `waiting`: next note waits the full spacing; restart keeps the 6 h and 24 h limits | P3, P5 |
| request during full screen: card opens when it ends | FRD-029, N1 |
| 2.10.1 A shows code, B enters it, friends within 25 s, code used; C later is asked; 9 characters disable the button; decline read as decline | FRD-003 |
| pasted long code unchanged; `holm 7kq2 x9xf 4m8p 2rtv` found | FRD-004 |
| request sent twice, first accepted; late yes after 3 days and restart; request older than 2 days dropped; withdraw after receiver restart | FRD-005, T1, T2 |
| "added you" naming `https://evil.example` leaves card; offer survives restart | FRD-006 |
| relay error on chat send: failed, no other server contacted; two "Alex": nearby fallback sends nothing | FRD-007 |
| catch-up exactly once; reconnect after network drop; proxy `10.0.0.5`; 401 asked once in an hour | FRD-008 (with `relay.md`) |
| `FriendsServer` set: only that server | FRD-009 |
| move: both friends get one note; relay down then up; 2.10.1 friend both directions; 50 friends within hours, nothing refused | FRD-010, S5 |
| default never connects to ntfy.sh | FRD-011 |
| same note under two ids once after restart; file offer with clock 10 min behind shown, 120 s old not; 25 strangers write nothing to disk | FRD-012, D1 to D4 |
| share view shows online within seconds, offline 2 min after quit; *Active now* 10 min no flip; stranger ping unanswered | FRD-013, T4 |
| sharing off: no activity, no count; music then call: call | FRD-014, HUB-026 |
| *Active now* "for 12 min"; closed page asks nobody | FRD-015, HUB-027 |
| photo to 2.10.1 arrives; three edits end with the last; 300 × 200 middle square; colour click back; *Discard* | FRD-016 |
| wave within 10 s shows wait; no connection reads failure | FRD-017, HUB-028 |
| "Admin" name without key: no badge; listed key: badge; all keys valid | FRD-018, CRY-028 |
| no account: idle hour sends nothing, no write; two computers list each other, also with 2.10.1; failed send removes | FRD-019, CRY-029, T5 |
| copy on computer 2 as own and not unread; no account: one note leaves | FRD-020 (with `chat.md`) |
| sign-in with account identity A on fresh computer: identity A, friends, nothing twice | FRD-021 |
| remove: gone on B; offline remove: gone here, dialog | FRD-022 |
| block: nothing shows or is written, also after restart; unblock: stranger; entering code asks first; German texts | FRD-023, CRY-025 |
| own identity changes: not verified | FRD-024 |
| 13 messages in a second all in order; 30 waiting while closed all once, also with a restart in between; stranger flood: 3 listed, silenced 5 min | FRD-025, CRY-022 |
| decline at 0 s: offer at 25 s dropped, at 31 s shown; second decline 60 s | CRY-023 |
| three violations: dropped at 4 min, accepted at 6 min; restart lifts it; message burst no quarantine | CRY-024 |
| fork host refused before any connection | FRD-026 |
| double friend in two key spellings: one left; invalid key kept, others work | FRD-027 |
| "Lena Hoffmann" gives "LH" and the old colour; empty `?`; stranger "Lena" gets initials | FRD-028 |
| second request opens after first answered; withdrawal closes card; request after transfer opens; quiet hours pop out | FRD-029 |
| copied code offered once; own code or no `HOLM` nothing; *Cancel* leaves no friendship a minute later; other offers pass while asking | FRD-030, T6 |
| two files 5 s apart both arrive at 2.10.1, second ≥ 15 s later; ten profile edits then chat; offline day with five edits; five waiting files over two days; decline then send waits | FRD-031, P1 to P5 |
| first code of a fresh install names the relay; fresh new Holm with a 2.10.1 invite; 2.10.1 first invite entered here; saved friend without server gets chat; `wnf-ok` nothing sent | FRD-032, S1, S8 |

Needs a real system: picture decoding of all six file kinds (F2), the clipboard private marks (N3), activity detection (O6). All
others run in CI on both systems.

## Not in this document

- Opening, sealing, codes' derivations, proofs and safety numbers: `crypto.md`. Byte layouts: `formats-identity.md`,
  `formats-notes.md`, `formats-files.md`.
- How often a held profile asks (O2, every 6 minutes) costs presence notes while a friend is away; a measurement confirms it.
- The relay connection, reconnects, 401, proxy, the inbox position, the gatekeeper and the store of `Pace` and `LastNo`:
  `relay.md`.
- Chat, groups, own copies' content and the chat rows of the gate: `chat.md`. File offers, send later, nearby: `transfer.md`.
  Streams and calls: `streams-and-calls.md`.
- Which card wins in the notch and the silence table: `notch-cards.md`. Page layouts and drafts: `hub.md`, `view-models.md`.
  Texts in all languages: `widgets-and-text.md`.
- Merging friend lists and the identity choice of ACC-017: `account-sync.md`.
- Left open: blocking strangers and syncing blocks (FRD-023 decision c for the first version); what the removed person's
  conversation becomes (CHT-017); announcing the version to friends (`architecture.md` 13). The *proposal* values (gate line
  300, picture steps, reserve 2 s, *Active now* timing, retry times) wait for the planner or a measurement.
