# Relay

Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md` (3.2, 3.5, 4.2, 7.1, 8.1, 8.2, 8.3),
`docs/features/servers.md`, `docs/features/friends.md` (FRD-008, FRD-012, FRD-025, FRD-031), `docs/open-decisions.md`
(questions 1, 7, 11, 13), `formats-relay.md`, `formats-notes.md`, `formats-identity.md`, `formats-files.md`, `storage.md`,
`events-and-effects.md`, `dialler.md`, `crypto.md`, `chat.md`, `transfer.md`. Byte layouts, header texts, refusal texts and
the relay's own limits are in `formats-relay.md` and are not repeated here; "relay contract 2.9" means section 2.9 there.
Values marked *proposal* are guesses of this draft that the planner or a test confirms. Texts marked *text wanted* have no
wording in a chapter yet.

**Conflicts for the planner**

1. **Who owns the pacer.** `docs/design/README.md` gives FRD-031 to `friends.md`, but `storage.md` (`Pace`, `LastNo`),
   `transfer.md` and `chat.md` name `relay.md` as the owner of the pacer and its stored counts, and `architecture.md` 8.2
   wants "one table in `holm-wire`" for both paces. This document lays down the **pacing table**, the stored counts and the
   function `pacing::ask`, which lives in the shared folder `pacing` of `holm-social` (`crates.md` M1); the numbers of both
   sending paces (the relay's limits and the receiver rows) are constants in `holm-wire`. The rows of the receiving gate are
   another table, in `pacing`, owned by `friends.md` and `chat.md`. `friends.md` keeps FRD-031 (what the user sees, the decline pause as a feature, the
   receiving gate); `chat.md` keeps its own per-recipient buckets and asks this pacer last.
2. **Names of answers.** `transfer.md` uses
   `Pace::Ask` and `Timer(Pace(op))`; `architecture.md` 4.2 uses `Inbox::Note` and `Relay::Post`. This document defines the
   `Relay` area's types in *Inputs and outputs*; the mapping is: `Inbox::Note` = `Relay::Note`, `Pace::Ask` = `Relay::Ask`. The other
   documents take these names in the same commit as the code. An area never calls another area (architecture 2.6), so where
   another document writes `Relay::Post` or `Post` as the effect of a sending area, it means the fact `SendNote`; `Posted`,
   `Later` and `PostFailed` mean the three answers of the fact `PostAnswer`; `Cards` means `CardsFetched`.
3. **Where the gatekeeper runs.** `architecture.md` 3.2 lists one relay thread that waits on the socket, and 8.1 lets notes go by
   `POST` on a kept connection "used by the relay gatekeeper". A `POST` waits up to 20 s for its answer; done on the relay thread it
   would hold back the keep-alive of the follower. This document keeps the gatekeeper as **one object in `holm-net` behind one lock**:
   the relay thread asks it for the follower's permits, and posts and invite polls run on the job threads, each after taking a
   permit from the same object. Nothing else can build a relay request (architecture 8.2 holds). No new thread is added.
4. **Own inbox server and ntfy.sh** (FRD-009, FRD-011) speak the plain ntfy protocol, not the relay's WebSocket
   (`formats-relay.md` 7). *Steps* O1 to O3 serve them. `AllowLegacyNtfy` (off by default) needs a second follower thread
   beside the relay thread, which `architecture.md` 3.2 does not list.

## Purpose

Friends, chat, groups, own computers and the start of every file, stream and call travel as small sealed notes through Holm's
relay. This document makes Holm receive them at once and after any pause, exactly once, in order, without losing one that still
waits inside Holm; and it makes every request Holm sends to the relay one that the relay counts as correct, so the user's
network address is never shut out. When the relay refuses or cannot be reached, the user is told and nothing is lost.

## Features

| ID | Explained in |
| --- | --- |
| SRV-001 | *Steps* G1 (the banner path is never requested); *Tests* T1 |
| SRV-002 | *Steps* P1 to P5 (posting a kept note; what 200 means) |
| SRV-003 | *Steps* P1 (live-only notes: `Cache: no`), pacing table row classes |
| SRV-004 | *Steps* V1 to V3 (leaving and polling invite cards) |
| SRV-005 | *Steps* V2 (polling is used for invite inboxes only) |
| SRV-006 | *Steps* R1 to R9 (follower, catch-up, renewal after 14 days); connection state table |
| SRV-007 | *Steps* R7 (close code 4001), Q1 (401 and the read token) |
| SRV-008 | *Steps* G1 (both headers on every request) |
| SRV-009 | *Steps* G2, *Limits* (the reserve against every relay limit); pacing table |
| SRV-010 | *Limits* (7 days, 12 hours); *Steps* R2 (first `since`) |
| SRV-011 | *Steps* G1 to G4 (no request the relay counts as a fault); *Tests* T2 |
| SRV-012 | *Steps* C1 to C3 (recognising a cut-off and telling the user) |
| SRV-013 | *Steps* G1 (the version text the relay counts) |
| SRV-014 | *Not in this document* (the operator console; nothing to build) |
| SRV-015 | *Steps* G1 (the two paths are never requested) |
| SRV-016 | *Not in this document* (relay publishing; nothing to build in the app) |
| SRV-026 | *Steps* G1 (the relay is used as it is); *Tests* T9 |
| SRV-027 | *Steps* G1 to G4, Q1 (every acceptance line 1 to 11); *Tests* T2 to T5 |
| SRV-029 | *Steps* G5 (no text promises more than the relay keeps hidden); *Tests* T10 |
| SRV-031 | *Steps* Q2 (old-style inbox); *Not in this document* (ntfy.sh) |
| SRV-034 | *Steps* G1 (the live address only in approved builds); *Tests* T11 |

## State

All core state lives in the `Relay` area on the main thread; the gatekeeper and the socket live in `holm-net`.

| What | Owner | In memory | On disk | Lost at the end |
| --- | --- | --- | --- | --- |
| Connection state (table in *Steps*), whether the self-note of Q2 was posted for this identity in this run, and whether the follower is stopped (G4) | core, `Relay` | three values | no | yes; a start begins at `Off` |
| Retry wait: the next wait (2 s to 120 s) and when the current connection opened | core | yes | no | yes |
| Two last closes, each with its code, reason and how long the connection held (for C1) | core | yes | no | yes |
| Relay ids seen on this and the previous connection | core | set of at most 2,000 ids, oldest out | no | yes; the replay ids cover restarts |
| Tickets: every delivered note not yet done. `Ticket` is a running number; with it the relay id, the replay id and sender key once opened, the clamped `time` and the follower it came from | core | ordered list | no | yes; the position has not passed them, so the relay delivers them again |
| Inbox positions (catch-up point, relay contract 4.3; another server: 7.3) | core | Unix seconds | `settings.json` `FriendsRelaySince`; for another server `FriendsSince` | no |
| Handled note ids, each with the time it was added (this computer's clock, as 2.10.1) | core | list plus a set, and per sender a queue (memory only, at most 256 senders); the friend keys of the last `FriendsChanged` | `settings.json` `FriendsSeen`, `FriendsSeenTimes` | the per-sender queues are; the list is not |
| Posts and polls under way: for each `OpId` of this area, the asking area, its `post` number and the request | core, `Relay` | map | no | yes; what must survive is kept by the asking area |
| Pace record: per inbox and class, the times notes went, last 24 h | one `Pacer` value (type of `pacing`, `holm-social`), owned by the core root and handed to each area's handler like the scheduler | yes | `holm3.json` `Pace` | no |
| Last "no" per friend, with its step; `Kind` is always `offer`, because files, streams and calls share one pause (CRY-023) | the same `Pacer` | yes | `holm3.json` `LastNo` | no |
| Relay quiet: until when no follower opens (after 401); posts go on | core | yes | `holm3.json` `RelayQuietUntil` | no |
| Pauses after 429: a `Scope` text (`topic:<topic>`, `new`, `all`, `follow`) and its end | gatekeeper; a copy in core | until-times, and the doubling step (memory only) | `holm3.json` `RelayPauses` (new member) | the step is; a stored pause still ends at its time |
| Sliding windows of the relay's limits (relay contract 2.10) | gatekeeper | send times, last hour; topics used, last 24 h | no; seeded from `Pace` at start (G2) | yes |
| Legacy follower (O3): its state, retry wait, when its connection opened, its `op` | core | yes | no | yes |
| Cut off (C2): the flag, and when the last opening was tried | core; the flag also in the gatekeeper | flag and time | `holm3.json` `RelayCutOffTry` (new member; a time, or null when not cut off) | no |
| Stopped for a malformed answer (G4) | gatekeeper | one flag per request kind | no | yes |
| The kept HTTPS connection | gatekeeper | at most one idle one, closed after 60 s unused | no | yes |
| Identity handle (`crypto.md`), inbox name, read token, own public key | core, `Relay`, from the fact `IdentityHeld`; the token is `Identity::read_token()` (`crypto.md` B.3), never held by the gatekeeper | yes; the last token also after `IdentityHeld(None)`, to see a new one | never the token | yes |
| Base address | core, from the settings copy | yes | `settings.json` `FriendsServer` | no |

`FriendsRelaySince`, `FriendsSince`, `FriendsSeen` and `FriendsSeenTimes` are written 1.5 s after the first change not yet written (`storage.md`
S4), and only by the rule of step R6. The area changes them with `Setting::Set` (`storage.md`), which saves with those 1.5 s.

## Inputs and outputs

Types follow `events-and-effects.md`. `Base` is `Relay`, `Own(address)` or `Ntfy` (relay contract 7.1). `PaceClass` is `chat`,
`offer`, `profile`, `stranger`, `answer`, `presence` or `hello` (*Pacing table*). `NoteForArea` is the sender key, device id,
kind, note, relay age, `waited` and ticket. `Topic` is an inbox or invite inbox name already checked by `holm-wire`; `NoteText` is a
note already checked against relay contract 2.5; `RawNote { relay_id, time, text }` is the one typed value the relay reader makes
(architecture 8.5); `relay_id` is empty for a card that came without one (a note without one is never made, relay contract 2.8).

**Effects of the `Relay` area**

| Effect | Target | Meaning |
| --- | --- | --- |
| `SeedGate { sent, pauses }` | `Net`; applied by the main thread to the gatekeeper | the last 24 h of `Pace` and the stored `RelayPauses`; not queued: like `Net(NetSettings)`, the program applies it when it takes it from the list, before any later effect is queued. Sent once, when `holm3.json` is loaded; no `Follow`, `Post` or `PollInvite` comes before it (R1) |
| `SetCutOff(bool)` | `Net`, as above | applied the same way (C2) |
| `Follow { op, base, inbox, token, since }` | `Net` (relay thread) | open one follower; `token` only for `Relay` |
| `Unfollow(op)` | `Net` | close the follower with code 1000; the follower thread is woken as `events-and-effects.md` part E step 6 says for a socket (receiving side shut, then the close frame). The core calls `ops.forget(op)` in the same call (`events-and-effects.md` part A) |
| `Post { op, base, topic, note: NoteText, live: bool, class: PaceClass }` | `Net` (job) | one `POST` through the gatekeeper; `op` is this area's own number; `base` is a server `friends.md` S2 allows (relay, the user's own server, ntfy.sh) |
| `ViewUpdate::Relay(RelayView { problem: None, Locked, CutOff or Stopped })` | UI | the friends page shows the text of Q1, C2 or G4 for it; sent on every change |
| `PollInvite { op, topic }` | `Net` (job) | one poll of an invite inbox |
| `Save(Holm3)`, `Save(Settings)` | `Disk`, through `storage.md` | the stored members of *State* |

**Events of the `Relay` area**

| Event | From | Meaning |
| --- | --- | --- |
| `Opened { op, relay_now }` | relay thread | the `open` message came (relay contract 2.7) |
| `Note { op, note: RawNote, relay_now }` | relay thread | one `message` line whose text starts with `wnf1 `; `relay_now` is the largest clamped `time` of any line of this connection (relay contract 4.3) |
| `Quiet { op }` | relay thread | no message for 1 s after `open` (R4) |
| `Closed { op, code, reason, held_ms, pause: Option<(scope, at)> }` | relay thread | the follower ended; `code` is a close code, `Refused(status, text)`, `Network(error)` or `NotYet(at)` (the gatekeeper gave no permit, so nothing was opened); `pause` is set when a refusal started one (G3) |
| `Posted(op)` | job | the server answered 2xx |
| `Later { op, at: Mono, scope: Option<scope>, status: Option<u16> }` | job (gatekeeper) | a post or an invite poll was not sent; the gatekeeper's windows or a 429 say "not before `at`"; `scope` and `status` are set when the answer is the server's own 429, unset when the gatekeeper's windows hold the note back |
| `PostFailed { op, error: Network \| Status(u16) \| Bug \| Stopped }` | job | a post or an invite poll failed and is not to be sent again by itself. `Bug`: a form check of G1 or O1 failed. `Stopped`: the relay refused this request kind as malformed, now or earlier (G3, G4). `Status`: the last-but-one row of G3. `Network`: the last row, cut off (C2), or the dialler refused with `SwitchedOff` or `LiveInDevBuild` or could not connect (`dialler.md`). Its `Untrusted` and `NotListed` are `Bug`: the sending area checks the server first |
| `Cards { op, cards: Vec<RawNote> }` | job | invite poll answer, already cut to 32 cards, newest first |
| `Timer(Relay(Retry | Renew | Quiet | Held | RetryNtfy))` | main loop | scheduler entries of this area; `RetryNtfy` is the retry wait of the legacy follower (O3) |

**The pacer.** Friends, chat, Beam and calls call the `Pacer` they are handed: `ask(to, class, now) -> Go | Wait(at)` (P2; the
names `pacing::ask`, `Relay::Ask` and `Pace::Ask` in other documents mean this call) and `no(friend, now)` (`pacing::no`,
`Relay::No`, P4). `heard(to, class, unheard)`: a friend was heard with `unheard` notes on the way; the receiver row of
that class (`profile`, `presence`; the notes `friends.md` P3 counts as `card` are class `profile`) is set to capacity
minus `unheard`, at least 0 (tokens never rise by this call). To record that, the call adds times `now` to that inbox and class
in the pace record until the bucket counted from the record holds no more than that (`friends.md` P3, P5). `SeedGate` counts
these few added times as sent notes, which only makes a note wait longer. On `Wait` the calling area arms its own timer. The caller of `ask`, `no` or `heard` marks `holm3.json` changed
(`Save(Holm3)`).

**Facts it hears.** Areas of the core do not call each other, so the sending areas reach this area by facts.

| Fact | From | Meaning |
| --- | --- | --- |
| `SendNote { from: area, post, base, topic, note, live, class, friend_on_relay: bool }` | friends, chat, Beam, calls | this area takes its own `OpId`, keeps `from` and `post` with it and sends `Post`. `post` is a number the asking area counts itself, never reused within a run. `friend_on_relay` is set when the receiver is a friend whose card is on the relay (O3) |
| `FetchCards { post, topic }` | friends | this area sends `PollInvite` |
| `SelfNote(Option<NoteText>)` | friends | the answer to `SelfNoteWanted` (Q2) |
| `IdentityHeld(Option<identity handle>)` | friends | the identity became `Loaded` or its handle changed (`Some`), or it stopped being `Loaded` (`None`). The handle opens notes (R6) and gives inbox name, read token and own key |
| `NoteDone(ticket)`, `NoteHeld(ticket)`, `NoteDropped(ticket)` | every area that got a note | `Relay::Done`, `Hold`, `Drop` (R6) |

The relay area also hears `DiskEvent::PermitChanged`, `Data::Loaded` of `Settings`, `Identity` and `Holm3`, the fact
`SettingsChanged`, and the friends facts `SwitchChanged` (Beam) and `FriendsChanged` (who is a friend, R9). On
`Data::Loaded(Settings)` and `SettingsChanged` it compares `FriendsServer` and `AllowLegacyNtfy` with what its followers
run on; a follower whose server is no longer the one wanted is ended with `Unfollow` and the start condition of R1 is
checked at once. A change takes effect without a restart.

**Facts it sends**

| Fact | Heard by | Meaning |
| --- | --- | --- |
| `PostAnswer { to: area, post, answer }` | the area in `to` | `answer` is `Posted`, `Later { at, status }` or `Failed(error)` with the values of the events above. Exactly one per `SendNote` |
| `CardsFetched { post, answer }` | friends | the one answer to `FetchCards`: `answer` is `Cards(list)`, `Later { at, status }` or `Failed(error)`. This area never polls again by itself; friends asks again (`friends.md` C6) |
| `SelfNoteWanted` | friends | build the note of Q2 |
| `NoteToDoor { note: NoteForArea, seen: bool }` | friends only | one opened note (R6 step 4) |
| `RelayState(Off, Connecting, Live, Waiting, Locked, CutOff or Stopped)` | friends, chat | the connection state |
| `CaughtUp` | friends, chat | once per connection (R4) |

## Steps

### G. The gatekeeper (every request)

**G1. Form, before any byte leaves.** For every request to the relay (other servers: O1), in this order; the first that fails ends it with `PostFailed(Bug)`
and an `error.log` line, and nothing is sent:

1. The base address is the relay or, in a `dev` build, the local relay named by `HOLM_DEV_RELAY` (`dialler.md`). A `dev`
   build never connects to `relay.holmnotch.ch`: the dialler refuses it (`LiveInDevBuild`, `ci.md` B1), which counts as
   offline: `PostFailed(Network)`, or `Closed { Network }` with the usual retry. Prereleases are `release` builds and are the approved test builds of SRV-028, SRV-034.
2. The path is one of the three of relay contract 2.5 to 2.7 and nothing else; `/`, `/robots.txt`, `/.well-known/security.txt`
   and `/admin` cannot be built (SRV-001, SRV-015).
3. The topic matches relay contract 2.2 for its kind; a `wnf1` note goes only to an inbox, an `hinv1` card only to an invite
   inbox; `/ws` only on an inbox.
4. A note matches relay contract 2.5, has at most 4,096 characters and no blank or line break at either end.
5. Headers exactly as relay contract 2.4: `User-Agent: Holm-Friends/1`, `X-Holm-Client: holm/<x.y.z>` cut by its rules
   (SRV-013), no header of the forbidden list, the read token only on `/ws` of the own inbox, `Cache: no` only on live-only notes.
   The headers are built once at start from constants; there is no other way to add a header.
6. The dialler opens the connection (`dialler.md`, kind *fixed*); relay traffic never comes from a web view.

**G2. Pace, before sending.** The gatekeeper keeps sliding windows (60 s and 3,600 s) of what this computer sent to the relay:
per topic, per topic and kept or live, all notes, all reads and openings, all requests, and the set of topics used in the
last 24 h. A request is counted **when its permit is given**, before the first byte, whatever the answer: a timed-out post may
have been counted by the relay. The lock of the gatekeeper is held only while a permit is taken or an answer is counted,
never while bytes travel. A job takes the kept connection out of the gatekeeper and gives it back after the answer; without
one it opens its own, and a second idle connection is closed. `SeedGate` fills the windows after a start; a seeded entry counts as kept and as live. A
request goes only if every window stays at or below the reserved limit of *Limits* and no pause of G3 covers it. Otherwise the
answer is `Later { at }`, the moment the first window lets it pass. `Pace` names no server, so after a start posts that went
to an own server or ntfy.sh count too; that only makes a note wait longer. A topic not used by this computer in the last 24 h counts as
new; at most 16 new topics an hour.

When little allowance is left, the classes go in this order (architecture 8.2): chat, files and calls, profile, presence
(column *Share* of the *Pacing table*). A class may take a place in a window only while the window's use after it stays at or
below its share of the reserved limit, rounded down: chat 100 %, files and calls 90 %, profile 75 %, presence 50 % (*proposal*).
The new-topic window is a window too: class `profile` brings it to at most 12 an hour. Follower
openings and invite polls have no class and may use 100 %. The shares do not apply to the hourly window of one invite inbox,
which only cards use (V1).

**G3. Answers.**

| Answer | What the gatekeeper does | Event |
| --- | --- | --- |
| 2xx | nothing more (counted in G2) | `Posted` |
| 429, text "from this address to this inbox" (plain, "kept" or "live") or "this inbox takes no more notes" | pauses that whole topic: 60 s, or 3,600 s when the text names kept or live notes (SRV-027 10) | `Later` |
| 429 "too many new inboxes" | pauses new topics 3,600 s | `Later` |
| 429 "too many followers" | pauses only the own follower (`follow`) 3,600 s | `Closed { Refused(429) }` |
| 429 any other text, or none ("too many notes, wait a minute" included) | pauses everything (`all`) 60 s (SRV-027 10) | `Later`, `Closed` for the follower |
| 400, 403, 404, 405, 413, 426 with the relay's refusal form and a text of relay contract 2.9 | the request was malformed: our mistake. That request kind (post, poll, follow) stops until the program ends; one `error.log` line with the status | `PostFailed(Stopped)`, `Closed` for the follower |
| 401 | only on the own inbox: step Q1 | `Closed { Refused(401) }` |
| any other status (5xx, 3xx, 407, a 403 a company proxy wrote, a 401 on a post or invite poll) | nothing is paused; no redirect is followed | `PostFailed(Status(n))`, `Closed` for the follower |
| no answer in 20 s, network error | nothing is paused | `PostFailed(Network)`, `Closed` for the follower |

A refused request is never repeated at once. When a scope is refused again before any request in it was accepted, its pause
doubles, up to 4 hours (architecture 8.2); an accepted request in that scope sets it back. A 429 is no failure for the area that sent it: it waits and asks again. The core
saves each pause in `RelayPauses`, so a restart does not end it (the date stored is `now.wall + (at - now.mono)`, and
`SeedGate` is given it turned back the same way): from `Later.scope` and `at`, and for the follower from
`Closed`, which carries the same two values when its refusal started a pause.

**G4. Stops.** A stop by G3 (a 4xx our checks did not predict) holds until the program ends: the same mistake would repeat on every
request. A stopped follower is state `Stopped`, and the core remembers it: after Beam off and on, or a new identity, the
state is `Stopped` again, never `Connecting`. A stopped post or poll leaves the follower and `RelayState` as they are. In
all three cases `RelayView.problem` is `Stopped` and the friends page shows *text wanted* "Messages can't be sent right now. Please
update Holm." (log cause `relay.stopped`; no error code, `storage.md` S9 has a fixed set).
`problem` holds one value; when several apply, `Stopped` comes before `CutOff`, `CutOff` before `Locked`. With posting stopped, new chat
messages show "Not sent".

**G5. What the relay can see** (SRV-029). The note keeps the sender's public key in clear text (`formats-notes.md` 2), because old
Holm reads only this format. No text in the app says that the relay sees "only ciphertext" or cannot know who writes to whom. A
text that describes the relay says: the relay cannot read messages, but sees who writes to whom and when. A text that names
how long a note waits says 7 days (SRV-010).

### P. Sending a note

**P1. From an area.** An area (friends, chat, transfer, calls) builds and seals the note (`holm-wire`, `crypto.md` C.2), then asks
the pacer (P2). On `Go` it sends the fact `SendNote`. Live-only (`live: true`, header `Cache: no`): presence (`ping`, `here`) and own-device notes (`device`), SRV-003.
Every other kind is kept, and so is the one `device` note of Q2.

**P2. The pacer.** `ask(to, class, now)` checks the receiver rows of the *Pacing table* (what an old receiver accepts,
FRD-031), counted in the pace record over everything sent to that inbox. `to` is the inbox the note goes to (a card: the
invite inbox). The answer is `Go`, which also writes `now` into the pace record, or
`Wait(at)` with the earliest moment. `chat.md` asks its own buckets first and this pacer last; for class `chat` this pacer only
records. The relay's limits are not asked here: the gatekeeper holds them (G2).

**P3. Posting.** On `SendNote` the relay area sends `Post`; the gatekeeper checks G1 and G2 and posts; the relay area passes the
answer back as `PostAnswer` (after O3, if that applies). Before the write permit is `Open` and before `Settings`, `Identity`
and `Holm3` are loaded it posts nothing and answers `Later { at: now + 10 s }` with no status. `FetchCards` needs no
write permit; before the three are loaded it is answered the same way. Posts run side by side, also two to one inbox; an
area that needs an order waits for the `PostAnswer` before it hands over the next note. A job thread that dies with a
post or poll under way (`WorkerDied`) answers it as `Failed(Network)`, once (the self-note: the same row of Q2). On `Later` the area keeps the note
in its own waiting state, arms a timer for `at`, then asks again; the user sees "Waiting to send…" (`chat.md`). The record of
a note that did not leave stays, which only makes the next one wait longer. On `PostFailed` the area shows its failure.
An offer (class `offer`) is the exception to "a 429 is no failure": on `Later` with a status, or `PostFailed`, the asking
area ends the attempt by its own document (`transfer.md` S.3: `HM-I01` and the number, BEA-023; `streams-and-calls.md`
for streams and calls); `Later` without a status waits.

No area cancels a single post: one that no longer wants it ignores the `PostAnswer`. At `Ending` the relay area calls
`cancel(op)` for every post and poll under way.

**P4. A friend's "no".** `no(friend, now)` records the time and steps the pause of FRD-031: 30, 60, 120, 240, then 300 s; ten
minutes without a "no" start again at 30 s. A "busy" answer to a call is no "no": the 15 s spacing from the sent time is all
(CAL-031). Kept in `LastNo`. This is the sending side only. The pause on the receiving side is the gate of `friends.md` G3;
an offer it drops never reaches an area.

**Pacing table.** *Share* is the column of G2. *Receiver row* counts per inbox; times are spacing with the 2 s reserve of
`friends.md` P2; a row is a bucket that starts full. The class name is the stored `Pace.Kind`.

| `PaceClass` | Notes | Share | Receiver row |
| --- | --- | --- | --- |
| `chat` | `chat`, `react`, `chat-edit`, `group-chat`, `group-react`, `group-leave`, `group-chat-edit`, `group-invite`; own copies of these | chat | none here: the buckets of `chat.md` |
| `offer` | `files`, `stream`, `video-call` | files and calls | to a friend: 2 at once, one back per 32 s, 17 s between two; plus P4 |
| `profile` | `profile`; `added` and `request` to a friend; invite cards | profile | to a friend: 2, one per 202 s (and `friends.md` P3). Cards: none here; the gatekeeper's 4 an hour (V1) |
| `stranger` | `added`, `request`, `cancel-request` to a non-friend | profile | 3, one per 202 s; `cancel-request` takes a token and is never held |
| `answer` | `response`, `removed`, `cancel-request` to a friend | profile | never held |
| `presence` | `ping`, `here`, `waiting` | presence | 4, one per 7 s; `waiting` also as `friends.md` P5 |
| `hello` | `wave`, `device` | presence | none here (`wave`: `friends.md` W1) |

Notes to the own inbox have no receiver row.

**P5. What 200 means.** "Taken by the relay", not "read by the friend" (SRV-002). In state `CutOff` (C2) a 200 proves nothing; new
chat messages then show "Not sent" with the reason of C2.

### V. Invite cards

**V1. Leaving a card.** A sealed card (`hinv1`, `crypto.md` G) goes as a kept note to the invite inbox on the relay, class `profile`, at most 4
an hour to one invite inbox (reserve of 6; the class share of G2 does not apply to this window).

**V2. Fetching cards.** `PollInvite` sends `GET /<invite inbox>/json?poll=1&since=12h` without a read token (relay contract 2.6).
Invite inboxes are only polled, never followed. The own inbox is never polled.

**V3. Reading the answer.** The job reads at most 256 KiB, takes only `message` lines whose text starts with `hinv1 `, keeps the
first 32 such lines in answer order (the oldest) and reverses them, so the newest is first (relay contract 4.2), and sends
`Cards`; the relay area passes them on as `CardsFetched`. Opening and checking them is `friends.md`.

### R. Receiving: the follower

**R1. When it runs.** While an identity is held (`IdentityHeld(Some)`) and Beam is on (FRD-008), and the state is not `Locked` or `Off`. One follower per
computer (SRV-027 11). It starts after the first drawing (architecture 3.7 step 5) and only once `Settings`, `Identity` and
`Holm3` are loaded. An absent or damaged `holm3.json` counts as loaded and empty (`storage.md` S3, step 13); while one of the
three is `Failed`, the state is `Off` and nothing is sent. The start condition is checked again in `Off` after every
`Data::Loaded`, `SwitchChanged`, `SettingsChanged`, `IdentityHeld` and `PermitChanged`. It does not wait for the write permit: while the permit is `Quiet`,
`BackingUp` or `Never` it receives, and positions, handled ids and received messages stay in memory (`first-start.md` P2,
step 3); nothing is posted (P3). A v1 inbox (Q2) needs a post first, so its follower waits for `Open`. With `FriendsServer`
set it follows that server (O2) instead of the relay.

**R2. Opening.** `Follow` with `since` = the inbox position; while `settings.json` holds none, the present time minus 7 days, which is
what the relay keeps (SRV-010, relay contract 3.3). A new or replaced identity writes its own position (`crypto.md` A.7). The relay thread takes a permit for one reading opening from the gatekeeper (G2), opens
`wss://…/<inbox>/ws?since=<n>` with the read token, and waits at most 20 s for `101` (relay contract 3.2).

**R3. Reading.** The relay thread waits on the socket at most 30 s, then sends a protocol ping (on a quiet line every 30 s); no pong within 30 s ends the
connection (`Closed { Network(Timeout) }`). It never sends a text or binary frame. Each message is checked by relay contract 4.2
(text only, at most 64 KiB); a message that is not a JSON object is skipped. `open` gives `Opened`; a `message` whose text starts with
`wnf1 ` gives `Note`; other messages count only for their `time` (relay contract 4.3).

**R4. Catch-up done.** The relay sends the kept notes in one burst right after `open`, and then nothing until a new note comes; it
sends no marker of its own. So the relay thread sends `Quiet` the first time 1 s passes without a message after `open` (*proposal*),
or 30 s after `open` at the latest. The core then sends the fact `CaughtUp` once for this connection. Areas that want to know
whether the backlog is in (presence, the unread count, the notch card for a burst) wait for it.

**R5. A note that waited.** For every note the core computes its relay age, `relay_now` minus its clamped `time` (relay contract 4.3).
`waited` = the relay age is more than 30 s. This is the one name other documents use (`chat.md` step I5: "a note that waited on the
server"). A note with `waited` takes no token in any flood queue and never counts as abuse (FRD-025); its sender does not count as
heard (CHT-004, FRD-013). Age for freshness is `formats-notes.md` 6.6.

**R6. The chain and the position.** For each `Note`, in this order (FRD-012, architecture 4.2):

1. The relay id was seen on this or the previous connection, or an open ticket holds it: dropped.
2. A ticket with the note's clamped `time` is added at the end of the ticket list.
3. `crypto.md` C.3 opens it. `NotForUs`: `NoteDropped`.
4. `seen` = the replay id is in the handled list or on another open ticket. The replay id and the sender key are written on the ticket, and the
   relay area sends the fact `NoteToDoor { note, seen }`.
5. The friends area, which owns friends, blocked keys and the gate, calls `door` (shared folder `inbox` of `holm-social`,
   `friends.md` D1 to D3, G) once, as `door(gate, known, now, note)`, with `seen` as the "replay id known" input and, for a group
   kind, `Member`, `UnknownGroup` or `Refused` from its copy of chat's group membership (chat's fact `GroupsChanged`), or
   `NotYet` before the first such fact (`friends.md` D1). The
   friends area is the one caller, not this area: it owns what the gate reads. `door` does every further check (blocked, time, server, silenced, replay id,
   sorting, gate); this document repeats none. *Drop*: the friends area sends `NoteDropped`. *Queued* in the sender's line: it
   sends `NoteHeld` and hands the note out later. *Pass*, at once or after the wait: it handles a friend kind itself and sends
   every other note as the fact `NoteForArea { area, note }` to chat, Beam or calls (which call it `Opened(NoteForArea)`). No
   other document or area delivers a note, so each is delivered once.
6. The area answers `NoteDone` when what the note caused is on disk (`chats.json`, `settings.json` or `holm3.json` written; for
   a note that changes nothing on disk, such as a `files`, `ping` or `waiting` note: at once), `NoteHeld` while the note waits
   in memory (a group message before its list, parts of an unfinished group list, a message while `chats.json` is not loaded),
   or `NoteDropped`. A held note gets one of the other two later.
7. On `NoteDone`, the replay id enters the handled list, by the pruning rule of R9. On `NoteDropped` the ticket is done, no id
   is added and nothing is marked for saving; the position
   moves in memory and is written with the next save that has another reason (FRD-012).

A dropped note's move of the position stays in the area's memory until the next `NoteDone` writes it. While no identity is
held, `NoteDone` writes nothing: the ids and position of an old identity never reach the settings of a new one.

The position moves only when a ticket is done and never past a ticket that is not: it becomes the clamped `time` of the oldest ticket
not done, or, when all are done, the largest `time` of the done ones (never 0, never back). Each follower has its own position
and counts its own tickets. Because the relay sends notes with `time` ≥ `since`, a note of the same second comes again after a
restart and is caught by step 4 or by its message id. A stored position that counts as none (relay contract 3.3
and 7.3) is dropped from memory when it is read, so the first position saved afterwards replaces it on disk. Position and replay ids reach `settings.json` only after the files of
step 6 hold the note (architecture 4.2 step 6).

**R7. Closes.**

| Close | Then |
| --- | --- |
| after our own `Unfollow` | ignored (the `op` is no longer current) |
| 4001 `rebound` | the inbox was taken back by its owner with its v2 token: connect again after the usual wait (SRV-007) |
| 1000 `idle` 50 to 70 s after opening | C1 |
| 1008, or `Refused` with a 4xx of the G4 row | G4: `Stopped` |
| `Refused(401)` | Q1 |
| `Refused(429, text)` | the pause of G3, at least 60 s; then as a lost connection |
| `NotYet(at)` | `Waiting`, Retry at `at`; the retry wait does not grow |
| any other close or status, network error, ping timeout | a lost connection: R8 |

**R8. Again after a lost connection.** Wait 2 s, then double up to 120 s; the wait goes back to 2 s only after a connection that
held at least 60 s (SRV-027 11). From each wait a random part of 0 to 10 % (uniform, from `Seed`) is taken off, so it is never longer than 2 minutes. `Resumed` ends a running wait at
once, but never sooner than 2 s after the last try; after a network drop the wait of at most 2 minutes brings the follower back
(FRD-008). Notes that came on the lost connection keep their tickets; the new connection starts from the position, so nothing
is lost.

**R9. Renewal and the handled list.**

- **Renewal** (SRV-006): when a connection has held 14 days, the core sends `Unfollow` and at once `Follow` from the position,
  so there is never a second follower. Kept notes of the gap are sent again by the relay, so none is lost. A live-only note
  (presence, own computers) that arrives while the new connection opens is not kept by the relay; its sender's next round
  replaces it. The state stays `Live` until the new connection opens or closes; a close is handled as usual. It applies to the
  relay follower and to the follower of an own server, not to the legacy follower of O3.
- **Handled list** (CRY-013; the pruning order that `crypto.md` C.4 leaves to this document, as 2.10.1 does it): ids are kept with
  the times they were added, oldest first, at most 20,000 in all and 1,500 per sender.
  1. On adding: first every id older than 605,400 s (7 days and 10 minutes, `storage.md` S3.9) is taken from the front. If the sender already has 1,500 ids, that sender's
     own oldest go. If the list still holds 20,000, one id goes: the oldest of the first tracked sender who is not a friend or
     own computer (a friend: a key of the last `FriendsChanged`; an own computer: the own key); else the oldest of the sender with the most ids, if that is more than 750; else the oldest id of the list.
     "First" means tracked longest; of two senders with equally many ids, the one tracked longer.
  2. At most once a minute, and at the first add after a start: ids that are blank or longer than 256 characters go, a second copy
     of an id goes, a time ≤ 0 or more than 300 s ahead becomes now (so ids taken over without a time stay 7 more days, FRD-012),
     ids older than 605,400 s go, and of more than 20,000 the newest 20,000 stay.
  3. Per-sender queues exist only in memory, for at most 256 senders; when full, a sender who is not a friend is forgotten
     first, else the one with the fewest ids. After a start they are empty, so the first rule falls back to the oldest id.

### Q. Refusal of the own inbox

**Q1. 401** (SRV-027 8, FRD-008). The state becomes `Locked`; `RelayQuietUntil` = now + 24 h, and `Save(Holm3)` goes out in the
same call (written 1 s later, `storage.md`). No follower with this token opens before then, across restarts too. The friends page shows *text wanted* "Holm can't fetch your messages right now. It
tries again tomorrow." (log cause `relay.locked`). Sending to friends goes on (posts carry no token). After 24 h one try;
another 401 starts the next 24 h. A new token (a new identity, an account change) ends `Locked` at once (see below the
state tables).

**Q2. Old-style inbox** (SRV-031). The inbox is *v1* when its name differs from the name derived from its token (relay contract 2.2).
For a v1 inbox, before the first opening of each program run, of a new identity and of the one try after a `Locked` day, Holm
leaves one kept note in its own inbox: a `device` note of this computer with `H` null (`formats-notes.md` 5 and 6.5), which own
computers already understand and ignore as a question (P1: it is kept, not live-only). The friends area owns the device id and
the computer name, so it builds and seals the note: the relay area sends `SelfNoteWanted`, friends makes the device id if there
is none and answers `SelfNote(note)`, or `SelfNote(None)` if it cannot (then `Follow` without it). The relay area sends `Post`
itself, class `hello`, without asking the pacer. A `SelfNote` that arrives when the state is no longer `Connecting` is
ignored and nothing is posted. This computer drops the note when it comes back (`friends.md` D3). Only after its `Posted` does the follower open (*proposal* of SRV-031 a, which
a test on a local relay must confirm first; if it fails, the planner takes SRV-031 b: no note, one try a day by Q1). The inbox
name never changes. While the note is under way the state is `Connecting` and there is no follower:

| Answer to the self-note | In `Connecting` | In any other state |
| --- | --- | --- |
| `Posted` | `Follow` | ignored |
| `Later { at }` | `Waiting`, Retry at `at`; then the note is posted again | ignored |
| `PostFailed(Network)` or `Status` | `Waiting`; the retry of R8 posts it again | ignored |
| `PostFailed(Bug)` or `Stopped` | `Follow` without it | ignored |

In `CutOff` it is not posted and the hourly opening goes ahead without it.

### O. Another server (own inbox server, ntfy.sh)

**O1. Sending.** A `Post` whose `base` is not `Relay` is checked by relay contract 7 instead of G1: `Own` is the accepted
`FriendsServer`, `Ntfy` is `https://ntfy.sh` and needs `AllowLegacyNtfy`; the topic is 1 to 64 of `A-Z a-z 0-9 _ -`; the note
matches the inbox pattern; both Holm headers, never the read token; dialler kind *named*. G2, G3, G4 and C2 do not apply:
2xx is `Posted`, anything else `PostFailed`, with no pause and no stop.

**O2. Following.** `GET <base>/<topic>/json[?since=]` (relay contract 7.2, 7.3), one line per message, at most 64 KiB; no line for 100 s is a
lost connection (R8); no ping, no Q or C step. `Opened` is sent when the 200 answer arrives, before any line; `Quiet`
follows R4. Every answer that is not 2xx, 401 and 403
included, is a lost connection; such a server never makes the state `Locked` or `Stopped`. The position is `FriendsSince`. While none is saved, a
reconnect of the same run writes as `since` the largest clamped `time` above 0 of any line received in this run (`open` and
`keepalive` included), kept in memory only; without one, no `since` (relay contract 7.3). An `Own` server takes the relay follower's place and drives `RelayState`.

**O3. Legacy ntfy.sh** (FRD-011). With `AllowLegacyNtfy` and no `FriendsServer`, a second follower of the same code runs on
its own thread, with its own `op`, retry wait and tickets. It is wanted in every connection state but `Off`, so it also
listens while the relay follower is `Waiting`, `Locked`, `CutOff` or `Stopped`: that is what makes it the fallback. While an
own server is followed there is no second follower on ntfy.sh (relay contract 7.3, as 2.10.1); posts are repeated as below
either way. Its position is `FriendsSince`, which no other follower uses then. It changes no state shown and sends no
`CaughtUp`; its `Opened` and `Quiet` change nothing but its own state, and its `Note` goes through R5 and R6. Its states:

| State \ Event | Wanted (main state leaves `Off`, or the settings ask for it) | Not wanted (`Off`, or the settings) | `Closed`, any | `Timer(RetryNtfy)` | `Resumed` | `WorkerDied` (`Ntfy`) | `WorkerBack(Ntfy)` |
| --- | --- | --- | --- | --- | --- | --- | --- |
| None | `Following` (`Follow`, base `Ntfy`, O2) | stays | dropped (late) | ignored | stays | stays | stays |
| Following | stays | `Unfollow`; None | Waiting; `RetryNtfy` armed (R8) | ignored | stays | Waiting; no timer | cannot happen |
| Waiting | stays | `RetryNtfy` disarmed; None | dropped (late) | `Following` | `RetryNtfy` moved to now (at least 2 s after the last try) | stays; `RetryNtfy` disarmed | `RetryNtfy` armed (R8) |

Its tickets are kept in every row. Which posts
are repeated there is `friends.md` S6, and this area does the repeating: a post with
`friend_on_relay` that ends `PostFailed` for any reason, cut off included (not `Later`; a chat message sent while cut off
is never handed over, `chat.md` O2, so none reaches this), of class `chat`, `profile`, `presence`
or `hello`, is posted once more with `base` `Ntfy` under a new `OpId`, and the `PostAnswer` carries only that second result. Classes `offer`, `stranger` and `answer` are never
repeated. Chosen over a repeat in every sending area (fewest parts). A `request` to someone who is already a friend has class
`profile`, so friends hands it over with `friend_on_relay: false` and it is not repeated (`friends.md` S6). Invite cards have
it false too.

### C. Cut off by the relay

**C1. Recognising it** (SRV-012). A close 1000 `idle` 50 to 70 s after opening counts once. Two such closes in a row (no other
close between them) make the state `CutOff`. One alone is treated as a lost connection. The record of the two last closes
is emptied when the state becomes `Off` and on a new token.

**C2. While cut off.** The core sends `SetCutOff(true)` and saves in `RelayCutOffTry` the date at which the second cut
connection was opened, then at each hourly try the date of that try. A start that finds a time there sends `SetCutOff(true)`
right after `SeedGate`, whatever the state (also `Off` or `Locked`), so nothing is posted meanwhile; it begins in `CutOff`
(or `Locked`, state table) and opens no sooner than one hour after that time (SRV-012). The cut-off belongs to the network address, not to the identity: while
`RelayCutOffTry` is set, every step that would lead to `Connecting` (a start, Beam on, the end of a `Locked` day, a replaced
identity) leads to `CutOff` instead, and the core arms `Retry` for one hour after that time, at once if it has passed. The gatekeeper then lets only one follower opening an hour pass and
answers every relay post and invite poll, automatic or started by the user, with `PostFailed(Network)`, so each area shows its
own failure. Chat does not post: new messages show "Not sent" with *text wanted* "The relay isn't letting messages from this
network through." (log cause `relay.cutoff`). The friends page shows *text wanted* "Messages from this computer don't get
through at the moment. Contact the Holm team: holmnotch.ch" (SRV-012: the message names a way to reach the operator). Waiting
messages stay waiting and visible.

**C3. Leaving it.** Only a connection that holds 90 s ends `CutOff`: on `Opened` the core arms `Timer(Held)`, and when it fires
with that connection still open, it sends `SetCutOff(false)`, the message goes, the state becomes `Live`, the retry wait goes
back to 2 s, `RelayCutOffTry` becomes null, `Timer(Renew)` is armed for 14 days after this connection opened (R9) and chat
releases its waiting messages. A failed opening or an early close changes nothing.

### State table of the connection

`Live` includes the catch-up burst. `Waiting`: between tries (R8). `Locked`: after 401 (Q1). `CutOff`: C2. `Stopped`: G4.
`Off`: no identity, Beam off, or `Settings`, `Identity` or `Holm3` not loaded (also a v1 inbox before the permit is `Open`, R1).
The three events that are not in the wide table follow it in a second one.

| State \ Event | Start (identity and Beam on) | Stop (Beam off, identity gone, `Ending`) | `Opened` | `Note` | `Quiet` | Close 4001, lost connection or `NotYet` | Close `idle` at 50–70 s | `Refused(401)` | `Refused(429)` | `Timer(Retry)` | `Timer(Renew)` | `Resumed` | `Timer(Quiet)` (24 h over) | G4 close |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Off` | `Connecting` (R2; Q2 first for v1); `Stopped` if the follower is stopped (G4); else `Locked` and Quiet armed if `RelayQuietUntil` is ahead; else `CutOff` if `RelayCutOffTry` is set (C2) | stays | cannot happen | dropped (late) | dropped | stays | stays | stays | stays | ignored | ignored | stays | `RelayQuietUntil` cleared; stays | ignored |
| `Connecting` | stays | `Unfollow`; `Off` | `Live`; Renew armed 14 d | cannot happen | cannot happen | `Waiting` (R8) | cannot happen | `Locked` (Q1) | `Waiting`, at least the G3 pause | ignored | ignored | stays | ignored | `Stopped` |
| `Live` | stays | `Unfollow`; `Off` | renewal's new connection: Renew armed 14 d | R6 | `CaughtUp` once | `Waiting` (R8); tickets kept | C1: first one `Waiting`, second one `CutOff` | `Locked` (Q1) | `Waiting`, at least the G3 pause | ignored | renewal (R9) | stays | ignored | `Stopped` |
| `Waiting` | stays | Retry disarmed; `Off` | cannot happen | dropped (late) | dropped | dropped (late) | cannot happen | cannot happen | cannot happen | `Connecting` | ignored | Retry moved to now (at least 2 s after the last try) | ignored | cannot happen |
| `Locked` | stays | `Off` (`RelayQuietUntil` kept) | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | ignored | ignored | stays | `Connecting` (Q2 first for v1), or `CutOff` (C2) | cannot happen |
| `CutOff` | stays | `Unfollow`; `Off` | the hour's connection is open; `Timer(Held)` armed | R6 | `CaughtUp` once | stays; Retry armed one hour | stays; Retry armed one hour | `Locked` (Q1) | stays; Retry one hour | the hour's try; state stays `CutOff` | ignored | stays (no earlier try) | ignored | `Stopped` |
| `Stopped` | stays | `Off` | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | ignored | ignored | stays | ignored | cannot happen |

| State \ Event | `Timer(Held)` | `WorkerDied` (relay thread) | `WorkerBack` |
| --- | --- | --- | --- |
| `Off` | cannot happen (disarmed) | stays | stays |
| `Connecting` | cannot happen | `Waiting` | cannot happen |
| `Live` | cannot happen | `Waiting`; tickets kept | cannot happen |
| `Waiting` | cannot happen | stays; Retry disarmed | Retry armed (R8) |
| `Locked` | cannot happen | stays | stays |
| `CutOff` | C3 | stays; connection gone, Retry and Held disarmed | Retry armed one hour after `RelayCutOffTry` |
| `Stopped` | cannot happen | stays | stays |

**A new token.** `IdentityHeld(Some)` with a token other than the last one held in this run means a replaced identity, in any
state, `Off` included: `Unfollow` if a follower is open; tickets, held notes and the seen relay ids are dropped; position and
handled list are read again from the settings copy; `RelayQuietUntil` is cleared; then the start condition is checked (`Off`
row: `Connecting`, `CutOff` or `Stopped`, or `Off` while Beam is off). `IdentityHeld(None)` is the column *Stop*; Beam off
and `None` keep tickets, held notes and seen ids. A `RelayQuietUntil` found at a start runs out by itself.

### State table of one post

| State \ Event | `Go` from the pacer | `Posted` | `Later { at }` | `PostFailed(Network)` or `Status` | `PostFailed(Bug)` or `Stopped` | `Timer(Pace)` | `CutOff` begins | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Asked | Posting | cannot happen | cannot happen | cannot happen | cannot happen | ask again | chat: a waiting message stays waiting and is not posted; only one sent or retried while cut off shows "Not sent" (`chat.md` O2). Every other post goes on and gets `PostFailed(Network)` (C2) | the owning area keeps it by its own document |
| Held (`Wait(at)`) | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | Asked | stays | as above |
| Posting | cannot happen | Done | Held until `at` | the area's failure (chat: "Not sent · Click to try again") | the area's failure; with `Stopped` G4 | cannot happen | the answer counts; chat shows "Not sent" whatever it is | `Cancel(op)`; the area keeps it |

A job thread that dies while a post is Posting counts as the column `PostFailed(Network)` (P3).

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| G1 | a request does not pass the form checks (our mistake) | the area's failure ("Not sent" in chat) | the note in its area | never by itself |
| G2 | the windows are full, also because of other computers at the same address | "Waiting to send…" | the note | at `at` |
| G3 | 429 | "Waiting to send…" | the note | after the named pause, never at once |
| G3, G4 | 400, 403, 404, 405, 413, 426 from the relay, 1008 | "Messages can't be sent right now. Please update Holm." | everything | at the next program start |
| P3 | no answer in 20 s, network error, 5xx or another status | chat: "Not sent · Click to try again" | the note | by the area's document |
| V2 | poll fails | the invite page's own text (`friends.md`) | the code | by `friends.md` |
| R2 to R8 | network gone, relay down until 00:00 UTC (SRV-009), proxy refuses | nothing while it waits; friends go offline by presence's own timeout (`friends.md` O4) | position, tickets, waiting notes | R8 |
| R6 | the disk write of step 6 fails | the area's save text (`storage.md`) | ticket not done; position does not move | the relay delivers it again after a restart |
| R6 | Holm ends between steps 5 and 7 | a card may show again | the note is fetched again; message id and replay id prevent a second copy | at the next start |
| Q1 | 401 | "Holm can't fetch your messages right now. It tries again tomorrow." | everything | after 24 h, once |
| Q2 | the self-note is refused | nothing more than Q1 | the inbox name | by Q1 |
| C1 | cut off | the C2 texts | waiting messages | one opening an hour |
| `WorkerDied` (relay thread) | the follower dies | nothing; `Waiting` | position, tickets | R8 after `WorkerBack` |

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Reserve below every relay limit | 20 %, rounded down | architecture 8.2; other computers at the same address |
| Notes from this computer to one topic | 16 a minute, kept and live together | relay 20 (SRV-009) |
| Kept notes to one inbox | 80 an hour | relay 100 |
| Live-only notes to one inbox | 144 an hour | relay 180 |
| Cards to one invite inbox | 4 an hour | relay 6 |
| Notes in all | 96 a minute | relay 120 |
| Reads and openings | 48 a minute, of these 24 openings | relay 60 and 30 |
| All requests | 240 a minute | relay 300 |
| New topics | 16 an hour; a topic counts as known 24 h after its last use here | relay 20 |
| Shares of a window by class | chat 100 %, files and calls 90 %, profile 75 %, presence 50 % | *proposal*; order of architecture 8.2 |
| Receiver rows of the pacing table | the table of FRD-031, unchanged; each spacing 2 s longer, because the receiver counts whole seconds (*proposal*) | FRD-031, `friends.md` P2 |
| Decline pause | 30, 60, 120, 240, 300 s; reset after 10 min | FRD-025, FRD-031 |
| Pace record | last 24 h | FRD-031 |
| Note length | 4,096 characters | relay contract 2.5 |
| Answer timeout | 20 s; opening 20 s | relay contract 3.2 |
| Kept HTTPS connection | 60 s unused | architecture 8.1 |
| Ping, pong | a ping after 30 s without a message; 30 s to answer | SRV-006, FRD-008 |
| Retry wait | 2 s doubling to 120 s; reset after 60 s held; up to 10 % taken off | SRV-027 11 |
| Catch-up done | 1 s quiet after `open`, at most 30 s | *proposal* (R4) |
| Waited note | relay age over 30 s | CHT-004, R5 |
| Renewal | 14 days | SRV-006 |
| After 401 | 24 h | SRV-027 8 |
| Cut-off sign | two closes `idle` 50 to 70 s after opening, in a row; then one opening an hour; ends only after a connection held 90 s | SRV-012 |
| Relay ids remembered | 2,000 | *proposal*; covers one catch-up of 300 notes many times |
| Handled ids | 20,000; 1,500 per sender; 605,400 s (the note's own window stays 605,100 s); 256 senders tracked | CRY-013, FRD-012 |
| Invite poll answer | 256 KiB, 32 cards | relay contract 4.2 |
| WebSocket message | 64 KiB, 32 fragments | relay contract 4.2 |
| Notes wait on the relay | 7 days; cards 12 h | SRV-010 |
| Followers of one inbox | 8 (own computers online at once) | SRV-006, FRD-020 |

## Windows and Linux

Nothing differs. Both use the same `holm-net` code, the dialler's proxy answer from each backend (`dialler.md`) and the
`Resumed` event of each backend (`platform-windows.md`, `platform-linux.md`). A company proxy with a private
address is allowed for the relay on both (FRD-008). Nothing is hidden.

## Tests

All core tests run as event lists with a fake `Now`; the network tests run against the relay's own code on a local port (8787), or a
small fake server, and never against the live relay (SRV-028).

| Test | Proves |
| --- | --- |
| T1 | a full run of every friend feature against a local relay: no request to `/`, `/robots.txt`, `/.well-known/security.txt`, `/admin` (SRV-001, SRV-015) |
| T2 | the same run, with the relay's fault score read at the end: 0 (SRV-011, SRV-027 acceptance); every request has both headers in the exact form, no forbidden header, the right version text for `3.0.0-beta.2` and for an unknown version (SRV-008, SRV-013) |
| T3 | the refusal vectors X1 to X10 of relay contract 5 are refused before sending (SRV-027 5, 6) |
| T4 | 25 notes to one inbox in one minute: 16 leave, the rest wait and leave later, none lost; a fake 429 for each text of relay contract 2.9 pauses exactly the scope of G3, across a restart too (SRV-009, SRV-027 9, 10) |
| T5 | a local relay answers 401: in an hour one opening only, across a restart too; the text of Q1 shows (SRV-027 8, FRD-008) |
| T6 | one kept note, then connect, then a note left afterwards: each handled once; the last note of the previous connection comes again and is skipped; a 75 s quiet line stays the same connection; at 14 days a renewal loses nothing (SRV-006) |
| T7 | position: a held note (friend flood queue, group message before its list) and a restart: the note is delivered again; 30 waiting messages, ended in the middle and started again, all show once and in order (FRD-025, architecture 4.2) |
| T8 | handled list: 25 rotating strangers do not push out a friend's ids; over 20,000 and over 1,500 per sender the order of R9; old settings without times keep their ids 7 more days (FRD-012, CRY-013); the reference-data job compares with 2.10.1 on the same list |
| T9 | old Holm 2.10.1 and new Holm on one local relay exchange an invite, a request and chat messages; nothing in `relay/`, `firebase/`, `extension/` or `website/` changed for the new app, text corrections of SRV-029 aside (SRV-026) |
| T10 | every text of the app, `relay/README.md` and `website/` is searched: none says "only ciphertext" or that the relay cannot know who writes to whom, and each that names the waiting time says 7 days (SRV-029, SRV-010) |
| T11 | a `dev` build refuses `relay.holmnotch.ch` and needs a local address (SRV-028, SRV-034) |
| T12 | cut-off (also across a restart: no second opening within an hour): a local relay set to cut this client off; after two `idle` closes the friends page shows the C2 text and new messages show "Not sent"; an ordinary lost connection shows nothing; after *Let out* the text goes and waiting messages leave (SRV-012); Beam off and on, a new identity or a `Locked` day while cut off lead back to `CutOff`; after leaving it the renewal is armed |
| T13 | an old-style inbox, empty and unknown to the relay: with the self-note of Q2 the first friend's note arrives within 2 minutes and the score stays 0 for a week of played time (SRV-031) |
| T14 | `CaughtUp` comes once per connection after the burst; notes of the burst have `waited` and take no flood token (R4, R5, CHT-005) |
| T15 | connection state table, legacy follower table and post table: every cell, as events on a fake clock; an invite poll answered `Later` and `PostFailed` reaches friends as `CardsFetched` |
| T16 | own server and ntfy against a local ntfy server: O1 to O3; no read token and no relay pause; default settings never contact ntfy.sh (FRD-009, FRD-011) |

Needs a real system: the proxy test of FRD-008 (`10.0.0.5`), sleep and wake on each system, and how long Cloudflare keeps a quiet
WebSocket (relay contract 6, only with the owner's consent, SRV-034).

## Not in this document

- Opening and sealing a note, the replay id's formula, the time window: `crypto.md`, `formats-notes.md`.
- What each kind of note does, FRD-012's sorting by sender and the flood queue, presence, invites as a feature, own inbox server
  (FRD-009) and ntfy.sh (FRD-011) as features: `friends.md`; their requests are *Steps* O1 to O3; by default ntfy.sh is never
  contacted (SRV-031).
- Chat's own buckets, the Outbox and its "Waiting to send…": `chat.md`. Offers and their waiting list: `transfer.md`.
- The dialler, proxies, certificates: `dialler.md`. The files and their write timing: `storage.md`.
- The operator console *Holm Watch* (SRV-014), the anonymous counts (SRV-013, server side), publishing the relay by hand
  (SRV-016): they belong to the relay, which stays as it is (SRV-026); the app contains nothing for them. The check list the owner
  answers before the first live use (SRV-034) is an operations step; `ci.md` owns the build mark that T11 checks.
- Acceptance lines that are the relay's own behaviour, proven by the tests in `relay/`, which stays as it is: the banner text of
  `/` (SRV-001, first line), the order of polled notes (SRV-005; the app polls only invites and keeps their order, V3), the 403
  for a wrong client (SRV-008, second line), and SRV-014, SRV-016 and the owner's check list of SRV-034.
- The wording of the relay's README and of the website (SRV-029) is not part of the app; correcting it is
  `open-decisions.md` SRV-029, question 13. T10 searches them too.
- Open: the catch-up quiet time of R4, the class shares of G2, the self-note of Q2 and the cut-off texts wait for a test or the
  planner; the texts need entries in `docs/open-decisions.md` and the catalogue of `widgets-and-text.md`.
