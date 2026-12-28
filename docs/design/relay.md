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
   wants "one table in `holm-wire`" for both paces. This document lays down the **pacing table** (both kinds of row), the
   stored counts and the one function that answers "when may this note go". `friends.md` keeps FRD-031 (what the user sees,
   the decline pause as a feature); `chat.md` keeps its own per-recipient buckets in memory and asks this pacer last.
2. **Names of answers.** `transfer.md` uses
   `Pace::Ask` and `Timer(Pace(op))`; `architecture.md` 4.2 uses `Inbox::Note` and `Relay::Post`. This document defines the
   `Relay` area's types in *Inputs and outputs*; the mapping is: `Inbox::Note` = `Relay::Note`, `Pace::Ask` = `Relay::Ask`. The other
   documents take these names in the same commit as the code.
3. **Where the gatekeeper runs.** `architecture.md` 3.2 lists one relay thread that waits on the socket, and 8.1 lets notes go by
   `POST` on a kept connection "used by the relay gatekeeper". A `POST` waits up to 20 s for its answer; done on the relay thread it
   would hold back the keep-alive of the follower. This document keeps the gatekeeper as **one object in `holm-net` behind one lock**:
   the relay thread asks it for the follower's permits, and posts and invite polls run on the job threads, each after taking a
   permit from the same object. Nothing else can build a relay request (architecture 8.2 holds). No new thread is added.
4. **Architecture 4.2 step 7** says "ten at once, then 20 a minute" for chat messages. `chat.md` and FRD-031 say 10 at once and one
   per 3 s; the relay contract allows 20 a minute per inbox before the reserve. With the reserve of this document (16 a minute)
   one per 3 s (20 a minute) is impossible to one inbox over a full minute; the stricter number wins (FRD-031: "the stricter one
   counts"), so the real pace after the first burst is 16 a minute. The sentence in 4.2 needs
   "at most" in front.
5. **Own inbox server and ntfy.sh** (FRD-009, FRD-011) use the same follower with another base address and without a read
   token. `friends.md` owns when they are used; this document's follower and gatekeeper serve them unchanged, except that the
   relay's limits (relay contract 2.10) are not applied to another server and the read token never goes there.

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
| Connection state (table in *Steps*) | core, `Relay` | one value | no | yes; a start begins at `Off` |
| Retry wait: the next wait (2 s to 120 s) and when the current connection opened | core | yes | no | yes |
| Two last closes, each with its code, reason and how long the connection held (for C1) | core | yes | no | yes |
| Relay ids seen on this and the previous connection | core | set of at most 2,000 ids, oldest out | no | yes; the replay ids cover restarts |
| Tickets: every delivered note not yet done, with its relay `time` | core | ordered list | no | yes; the position has not passed them, so the relay delivers them again |
| Inbox position (catch-up point, relay contract 4.3) | core | Unix seconds | `settings.json` `FriendsRelaySince` | no |
| Handled note ids with their times | core | list plus a set, and per sender a queue (memory only, at most 256 senders) | `settings.json` `FriendsSeen`, `FriendsSeenTimes` | the per-sender queues are; the list is not |
| Pace record: per inbox and class, the times notes went, last 24 h | core, pacer | yes | `holm3.json` `Pace` | no |
| Last "no" per friend and kind, with its step | core, pacer | yes | `holm3.json` `LastNo` | no |
| Relay quiet: until when nothing automatic goes to the own inbox (after 401) | core | yes | `holm3.json` `RelayQuietUntil` | no |
| Pauses after 429: per inbox, per inbox and kept/live, "unknown inboxes", "all notes", "everything" | gatekeeper | until-times | no | yes; at most one hour is lost, and the pace record covers the hour after a start (G2) |
| Sliding windows of the relay's limits (relay contract 2.10) | gatekeeper | arrival times, last hour | no; seeded from `Pace` at start | yes |
| Stopped for a malformed answer (G4) | gatekeeper | one flag per request kind | no | yes |
| The kept HTTPS connection | gatekeeper | at most one, closed after 60 s unused | no | yes |
| Inbox name, read token, base address | core, from identity (`crypto.md`) and settings | yes | owned by `storage.md` and `formats-identity.md` | no |

`FriendsRelaySince`, `FriendsSeen` and `FriendsSeenTimes` are written 1.5 s after the last change (`storage.md`), and only by the
rule of step R6.

## Inputs and outputs

Types follow `events-and-effects.md`. `Topic` is an inbox or invite inbox name already checked by `holm-wire`; `NoteText` is a
note already checked against relay contract 2.5; `RawNote { relay_id, time, text }` is the one typed value the relay reader makes
(architecture 8.5).

**Effects of the `Relay` area**

| Effect | Target | Meaning |
| --- | --- | --- |
| `Follow { op, base, inbox, token, since, pace: PaceSeed }` | `Net` (relay thread) | open one follower; `PaceSeed` is the last hour of the pace record |
| `Unfollow(op)` | `Net` | close the follower with code 1000 |
| `Post { op, topic, note: NoteText, live: bool, class: PaceClass }` | `Net` (job) | one `POST` through the gatekeeper |
| `PollInvite { op, topic }` | `Net` (job) | one poll of an invite inbox |
| `Save(Holm3)`, `Save(Settings)` | `Disk`, through `storage.md` | the stored members of *State* |

**Events of the `Relay` area**

| Event | From | Meaning |
| --- | --- | --- |
| `Opened { op, relay_now }` | relay thread | the `open` message came (relay contract 2.7) |
| `Note { op, note: RawNote }` | relay thread | one `message` line whose text starts with `wnf1 ` |
| `Quiet { op }` | relay thread | no message for 1 s after `open` (R4) |
| `Closed { op, code, reason, held_ms }` | relay thread | the follower ended; `code` is a close code, `Refused(status, text)` or `Network(error)` |
| `Posted(op)` | job | the relay answered 2xx |
| `Later { op, at: Mono, scope, status: Option<u16> }` | job (gatekeeper) | not sent; the gatekeeper's windows or a 429 say "not before `at`"; `status` is set when the answer is the server's own 429, unset when the gatekeeper's windows hold the note back |
| `PostFailed { op, error: Network \| Status(u16) \| Bug }` | job | not sent and not to be sent again by itself: a malformed answer, a stop, a network error, the 20 s timeout |
| `Cards { op, cards: Vec<RawNote> }` | job | invite poll answer, already cut to 32 cards, newest first |
| `Timer(Relay(Retry | Renew | Quiet | Pace(PaceKey)))` | main loop | scheduler entries of this area |

**Asked by other areas** (calls inside the core, no queue): `Relay::Ask { to, class } -> Go | Wait(at)` (the pacer, P2);
`Relay::Done(ticket)` and `Relay::Hold(ticket)` (an area finished or keeps a delivered note, R6); `Relay::No { friend, kind }`
(a friend declined, P4).

**Facts it sends**: `RelayState(Off | Connecting | Live | Waiting | Locked | CutOff)` for the friends page and the chat
bubbles; `CaughtUp` once per connection (R4); `Opened(NoteForArea)` with `waited: bool` for every note that passed the chain (R5).

## Steps

### G. The gatekeeper (every request)

**G1. Form, before any byte leaves.** For every request, in this order; the first that fails ends it with `PostFailed(Bug)`
and an `error.log` line, and nothing is sent:

1. The base address is the relay or, in a development build, the address of a local relay from the build's configuration.
   The live address `relay.holmnotch.ch` is compiled in only when the build is marked *release* or *approved test build*
   (SRV-028, SRV-034); every other build refuses it.
2. The path is one of the three of relay contract 2.5 to 2.7 and nothing else; `/`, `/robots.txt`, `/.well-known/security.txt`
   and `/admin` cannot be built (SRV-001, SRV-015).
3. The topic matches relay contract 2.2 for its kind; a `wnf1` note goes only to an inbox, an `hinv1` card only to an invite
   inbox; `/ws` only on an inbox.
4. A note matches relay contract 2.5, has at most 4,096 characters and no blank or line break at either end.
5. Headers exactly as relay contract 2.4: `User-Agent: Holm-Friends/1`, `X-Holm-Client: holm/<x.y.z>` cut by its rules
   (SRV-013), no header of the forbidden list, the read token only on `/ws` of the own inbox, `Cache: no` only on live-only notes.
   The headers are built once at start from constants; there is no other way to add a header.
6. The dialler opens the connection (`dialler.md`, kind *fixed*); relay traffic never comes from a web view.

**G2. Pace, before sending.** The gatekeeper keeps sliding windows (by arrival, 60 s and 3,600 s) of what this computer sent to
the relay: per topic, per topic and kept or live, all notes, all reads and openings, all requests, and the set of topics used in the
last 24 h. At start it is seeded with the last hour of `Pace`, so a restart does not reset it. A request goes only if every window
stays at or below the reserved limit of *Limits* and no pause of G3 covers it. Otherwise the answer is `Later { at }`, the moment
the first window lets it pass. A topic not used by this computer in the last 24 h counts as new; at most 16 new topics an hour.

When little allowance is left, the classes go in this order (architecture 8.2): chat (messages, edits, reactions, group notes,
own copies), files and calls, profile and "added you", presence. A class may take a place in a window only while the window's use
after it stays at or below its share of the reserved limit: chat 100 %, files and calls 90 %, profile 75 %, presence 50 %
(*proposal*).

**G3. Answers.**

| Answer | What the gatekeeper does | Event |
| --- | --- | --- |
| 2xx | counts it in the windows | `Posted` |
| 429 with a text of relay contract 2.9 | sets the pause the text names: "this inbox" texts pause that topic 60 s; "kept" and "live" texts pause that topic and kind 3,600 s; "too many new inboxes" pauses new topics 3,600 s; "too many notes, wait a minute" pauses all notes 60 s; "too many requests" and "too many WebSocket connections" pause everything 60 s; any other text pauses everything 60 s | `Later { at }`; never sent again before `at` (SRV-027 10) |
| 400, 403, 404, 405, 413, 426 | the request was malformed: our mistake. That request kind (post, poll, follow) stops until the program ends; one `error.log` line with the status | `PostFailed(Bug)` |
| 401 | only on the own inbox: step Q1 | `Closed { Refused(401) }` |
| 500, other 5xx, no answer in 20 s, network error | nothing is paused | `PostFailed(Network)` for posts and polls, `Closed` for the follower |

A refused request is never repeated at once. A 429 is no failure for the area that sent it: it waits and asks again.

**G4. Stops.** A stop by G3 (a 4xx our checks did not predict) holds until the program ends: the same mistake would repeat on every
request. The friends page then shows *text wanted* "Messages can't be sent right now. Please update Holm." (error code `HM-L01`,
*proposal*). New chat messages show "Not sent".

**G5. What the relay can see** (SRV-029). The note keeps the sender's public key in clear text (`formats-notes.md` 2), because old
Holm reads only this format. No text in the app says that the relay sees "only ciphertext" or cannot know who writes to whom. The
texts of `widgets-and-text.md` that describe the relay say: the relay cannot read messages, but sees who writes to whom and when.

### P. Sending a note

**P1. From an area.** An area (friends, chat, transfer, calls) builds and seals the note (`holm-wire`, `crypto.md` C.2), then asks
the pacer (P2). Live-only (`live: true`, header `Cache: no`): presence (`ping`, `here`) and own-device notes (`device`), SRV-003.
Every other kind is kept.

**P2. The pacer.** `Ask { to, class }` looks up the class in the pacing table and checks, in this order: (1) the receiver rows
(what an old receiver accepts, FRD-031), counted in the pace record over everything sent to that person; (2) the relay rows, with
the reserve. The answer is `Go`, or `Wait(at)` with the earliest moment both allow. The caller arms `Pace(key)` at `at` and asks
again then. `chat.md` asks its own buckets first and this pacer last.

**P3. Posting.** On `Go`, the area sends `Post`. The gatekeeper checks G1 and G2 again (another computer of the user, or the
household, may have used places since) and posts. On `Posted` the pacer adds the time to the pace record (saved with the next
`holm3.json` write, at most 2 s later, *proposal*). On `Later` the area keeps the note in its own waiting state and asks again at
`at`; the user sees "Waiting to send…" (`chat.md`). On `PostFailed` the area shows its failure.
A `files` offer is the exception to "a 429 is no failure": on `Later` with a status, or `PostFailed`, `transfer.md` S.3 ends the
send with `HM-I01` and the number (BEA-023); `Later` without a status waits.

**P4. A friend's "no".** `No { friend, kind }` records the time and steps the pause of FRD-031: 30, 60, 120, 240, then 300 s; ten
minutes without a "no" start again at 30 s. A "busy" answer to a call records only the 15 s hold (CAL-031). Kept in `LastNo`.

**P5. What 200 means.** "Taken by the relay", not "read by the friend" (SRV-002). In state `CutOff` (C2) a 200 proves nothing; new
chat messages then show "Not sent" with the reason of C2 and are not posted.

### V. Invite cards

**V1. Leaving a card.** A sealed card (`hinv1`, `crypto.md` G) goes as a kept note to the invite inbox, class `profile`, at most 4
an hour to one invite inbox (reserve of 6).

**V2. Fetching cards.** `PollInvite` sends `GET /<invite inbox>/json?poll=1&since=12h` without a read token (relay contract 2.6).
Invite inboxes are only polled, never followed. The own inbox is never polled.

**V3. Reading the answer.** The job reads at most 256 KiB, takes only `message` lines whose text starts with `hinv1 `, keeps at most
32, newest first (relay contract 4.2), and sends `Cards`. Opening and checking them is `friends.md`.

### R. Receiving: the follower

**R1. When it runs.** While an identity exists and Beam is on (FRD-008), and the state is not `Locked` or `Off`. One follower per
computer (SRV-027 11). It starts after the first drawing (architecture 3.7 step 5).

**R2. Opening.** `Follow` with `since` = the inbox position; with none yet (a new identity), the present time minus 7 days, which is
what the relay keeps (SRV-010). The relay thread takes a permit for one reading opening from the gatekeeper (G2), opens
`wss://…/<inbox>/ws?since=<n>` with the read token, and waits at most 20 s for `101` (relay contract 3.2).

**R3. Reading.** The relay thread waits on the socket at most 30 s, then sends a protocol ping; no pong within 30 s ends the
connection (`Closed { Network(Timeout) }`). It never sends a text or binary frame. Each message is checked by relay contract 4.2
(text only, at most 64 KiB); a message that is not a JSON object is skipped. `open` gives `Opened`; a `message` whose text starts with
`wnf1 ` gives `Note`; other messages count only for their `time` (relay contract 4.3).

**R4. Catch-up done.** The relay sends the kept notes in one burst right after `open`, and then nothing until a new note comes; it
sends no marker of its own. So the relay thread sends `Quiet` the first time 1 s passes without a message after `open` (*proposal*),
or 30 s after `open` at the latest. The core then sends the fact `CaughtUp` once for this connection. Areas that want to know
whether the backlog is in (presence, the unread count, the notch card for a burst) wait for it.

**R5. A note that waited.** For every note the core computes its relay age, *relay now* minus its clamped `time` (relay contract 4.3).
`waited` = the relay age is more than 30 s. This is the one name other documents use (`chat.md` step I5: "a note that waited on the
server"). A note with `waited` takes no token in any flood queue and never counts as abuse (FRD-025); its sender does not count as
heard (CHT-004, FRD-013). Age for freshness is `formats-notes.md` 6.6.

**R6. The chain and the position.** For each `Note`, in this order (FRD-012, architecture 4.2):

1. The relay id was seen on this or the previous connection: dropped.
2. A ticket with the note's `time` is added at the end of the ticket list.
3. `crypto.md` C.3 opens it. `NotForUs`: ticket done, nothing stored.
4. Sender blocked; time outside −605,100 s and +300 s (`formats-notes.md` 6.4); sender's server blocked; sender set aside
   (`friends.md`): ticket done, nothing stored.
5. Replay id (`formats-notes.md` 6.8) already in the handled list: ticket done.
6. Sorted as own computer, friend or stranger and handed to its area as `Opened(NoteForArea)` with `waited`, the sender key, the
   kind, the ticket and the relay age.
7. The area answers `Done(ticket)` when what the note caused is on disk (for chat: `chats.json` written; for an "added you"
   offer: `holm3.json` written; for a note that changes nothing on disk, such as a `files`, `ping` or `waiting` note: at once), or `Hold(ticket)` while the note waits in
   memory (a friend's flood queue, a group message before its list, parts of an unfinished group list, a message while `chats.json` is not
   loaded). A held note is answered `Done` later, or after it is dropped.
8. On `Done`, the replay id of that note (if it opened) enters the handled list, by the pruning rule of R9.

The position moves only on `Done` and never past a ticket that is not done: it becomes the `time` of the oldest ticket not done,
or, when all are done, the largest `time` of the done ones (never 0, never back). Because the relay sends notes with `time` ≥
`since`, a note of the same second comes again after a restart and is caught by step 5 or by its message id. Position and replay
ids reach `settings.json` only after the files of step 7 hold the note (architecture 4.2 step 6).

**R7. Closes.**

| Close | Then |
| --- | --- |
| 1000 `bye` after our own `Unfollow` | `Off` or the next follower (R8) |
| 4001 `rebound` | the inbox was taken back by its owner with its v2 token: connect again after the usual wait (SRV-007) |
| 1000 `idle` 50 to 70 s after opening | C1 |
| 1008 | our mistake (we never send data): G4 stop for the follower |
| `Refused(401)` | Q1 |
| `Refused(429, text)` | the pause of G3, at least 60 s; then as a lost connection |
| any other close, network error, ping timeout, 5xx | a lost connection: R8 |

**R8. Again after a lost connection.** Wait 2 s, then double up to 120 s; the wait goes back to 2 s only after a connection that
held at least 60 s (SRV-027 11). Each wait gets a spread of up to 10 % from `Seed`. `Resumed`, and a change of network the backend
reports, end a running wait at once, but never sooner than 2 s after the last try. Notes that came on the lost connection keep their
tickets; the new connection starts from the position, so nothing is lost.

**R9. Renewal and the handled list.**

- **Renewal** (SRV-006): when a connection has held 14 days, a second follower is opened; when its `Opened` came, the old one is
  closed with 1000. Notes that both deliver are caught by step R6.1. A failed second follower leaves the first as it is and tries
  again after R8's wait.
- **Handled list** (CRY-013; this settles `crypto.md` conflict 7 with the order 2.10.1 uses, read from its code): ids are kept with
  their times, oldest first, at most 20,000 in all and 1,500 per sender.
  1. On adding: first every id older than 605,400 s (7 days and 10 minutes, `storage.md` S3.9) is taken from the front. If the sender already has 1,500 ids, that sender's
     own oldest go. If the list still holds 20,000, one id goes: the oldest of the first tracked sender who is not a friend or
     own computer; else the oldest of the sender with the most ids, if that is more than 750; else the oldest id of the list.
  2. At most once a minute, and at the first add after a start: ids that are blank or longer than 256 characters go, a second copy
     of an id goes, a time ≤ 0 or more than 300 s ahead becomes now (so ids taken over without a time stay 7 more days, FRD-012),
     ids older than 605,400 s go, and of more than 20,000 the newest 20,000 stay.
  3. Per-sender queues exist only in memory, for at most 256 senders; when full, a sender who is not a friend is forgotten
     first, else the one with the fewest ids. After a start they are empty, so the first rule falls back to the oldest id.

### Q. Refusal of the own inbox

**Q1. 401** (SRV-027 8, FRD-008). The state becomes `Locked`; `RelayQuietUntil` = now + 24 h, saved at once. No follower with this
token opens before then, across restarts too. The friends page shows *text wanted* "Holm can't fetch your messages right now. It
tries again tomorrow." (error code `HM-L02`, *proposal*). Sending to friends goes on (posts carry no token). After 24 h one try;
another 401 starts the next 24 h. A new token (a new identity, an account change) ends `Locked` at once.

**Q2. Old-style inbox** (SRV-031). The inbox is *v1* when its name differs from the name derived from its token (relay contract 2.2).
For a v1 inbox, before the first opening of each program run and before the one try after a `Locked` day, Holm leaves one kept
note in its own inbox: a `device` note of this computer with `H` false (`formats-notes.md` 6.5), which own computers already
understand and ignore as a question. Only after its `Posted` does the follower open (*proposal* of SRV-031 a, which a test on a
local relay must confirm first; if it fails, the planner takes SRV-031 b: no note, one try a day by Q1). The inbox name never
changes.

### C. Cut off by the relay

**C1. Recognising it** (SRV-012). A close 1000 `idle` 50 to 70 s after opening counts once. Two such closes in a row (no other
close between them) make the state `CutOff`. One alone is treated as a lost connection.

**C2. While cut off.** One opening an hour, nothing else: no automatic note (presence, profile, own copies, announcements), no
invite poll. New chat messages are not posted and show "Not sent" with *text wanted* "The relay isn't letting messages from this
network through." (error code `HM-L03`, *proposal*). The friends page shows *text wanted* "Messages from this computer don't get
through at the moment. Contact the Holm team: holmnotch.ch" (SRV-012: the message names a way to reach the operator). Waiting
messages stay waiting and visible.

**C3. Leaving it.** A connection that holds more than 90 s, or ends in any other way than `idle`, ends `CutOff`: the message goes,
the state becomes `Live` or `Waiting`, the retry wait goes back to 2 s, and waiting messages are released by the pacer in order.

### State table of the connection

`Live` includes the catch-up burst. `Waiting`: between tries (R8). `Locked`: after 401 (Q1). `CutOff`: C2. `Off`: no identity or
Beam off.

| State \ Event | Start (identity and Beam on) | Stop (Beam off, identity gone, `Ending`) | `Opened` | `Note` | `Quiet` | Close 4001 or lost connection | Close `idle` at 50–70 s | `Refused(401)` | `Refused(429)` | `Timer(Retry)` | `Timer(Renew)` | `Resumed` or network change | `Timer(Quiet)` (24 h over) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Off` | `Connecting` (R2; Q2 first for v1); `Locked` if `RelayQuietUntil` is ahead | stays | cannot happen | dropped (late) | dropped | stays | stays | stays | stays | ignored | ignored | stays | `RelayQuietUntil` cleared; stays |
| `Connecting` | stays | `Unfollow`; `Off` | `Live`; Renew armed 14 d | cannot happen | cannot happen | `Waiting` (R8) | cannot happen | `Locked` (Q1) | `Waiting`, at least the G3 pause | ignored | ignored | stays | ignored |
| `Live` | stays | `Unfollow`; `Off` | second follower of a renewal only: close the old one | R6 | `CaughtUp` once | `Waiting` (R8); tickets kept | C1: first one `Waiting`, second one `CutOff` | `Locked` (Q1) | `Waiting`, at least the G3 pause | ignored | second follower (R9) | stays; a ping at once | ignored |
| `Waiting` | stays | Retry disarmed; `Off` | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | `Connecting` | ignored | Retry moved to now (at least 2 s after the last try) | ignored |
| `Locked` | stays | `Off` (`RelayQuietUntil` kept) | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | ignored | ignored | stays | `Connecting` (Q2 first for v1) |
| `CutOff` | stays | `Unfollow`; `Off` | the hour's connection is open; stays until C3 | R6 | `CaughtUp` once | `CutOff`; Retry armed one hour (C3 if not `idle`) | stays; Retry armed one hour | `Locked` (Q1) | stays; Retry one hour | `Connecting` for the hour's try, state stays `CutOff` | ignored | stays (no earlier try) | ignored |

A new token (identity change) in any state but `Off`: `Unfollow`, `RelayQuietUntil` cleared, `Connecting`.

### State table of one post

| State \ Event | `Go` from the pacer | `Posted` | `Later { at }` | `PostFailed(Network)` | `PostFailed(Bug)` | `Timer(Pace)` | `CutOff` begins | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Asked | Posting | cannot happen | cannot happen | cannot happen | cannot happen | ask again | Held (chat: "Not sent") | the owning area keeps it by its own document |
| Held (`Wait(at)`) | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | Asked | stays | as above |
| Posting | cannot happen | Done; pace recorded | Held until `at` | the area's failure (chat: "Not sent · Click to try again") | the area's failure, kind stopped (G4) | cannot happen | the answer still counts | `Cancel(op)`; the area keeps it |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| G1 | a request does not pass the form checks (our mistake) | the area's failure ("Not sent" in chat) | the note in its area | never by itself |
| G2 | the windows are full, also because of other computers at the same address | "Waiting to send…" | the note | at `at` |
| G3 | 429 | "Waiting to send…" | the note | after the named pause, never at once |
| G3, G4 | 400, 403, 404, 405, 413, 426, 1008 | "Messages can't be sent right now. Please update Holm." (`HM-L01`) | everything | at the next program start |
| P3 | no answer in 20 s, network error, 5xx | chat: "Not sent · Click to try again" | the note | by the area's document |
| V2 | poll fails | the invite page's own text (`friends.md`) | the code | by `friends.md` |
| R2 to R8 | network gone, relay down until 00:00 UTC (SRV-009), proxy refuses | nothing while it waits; `RelayState(Waiting)` greys presence (`friends.md`) | position, tickets, waiting notes | R8 |
| R6 | the disk write of step 7 fails | the area's save text (`storage.md`) | ticket not done; position does not move | the relay delivers it again after a restart |
| R6 | Holm ends between steps 6 and 8 | a card may show again | the note is fetched again; message id and replay id prevent a second copy | at the next start |
| Q1 | 401 | "Holm can't fetch your messages right now. It tries again tomorrow." (`HM-L02`) | everything | after 24 h, once |
| Q2 | the self-note is refused | nothing more than Q1 | the inbox name | by Q1 |
| C1 | cut off | the C2 texts (`HM-L03`) | waiting messages | one opening an hour |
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
| Receiver rows of the pacing table | the table of FRD-031, unchanged; leave 1 s extra between notes the receiver counts in whole seconds | FRD-031 |
| Decline pause | 30, 60, 120, 240, 300 s; reset after 10 min | FRD-025, FRD-031 |
| Pace record | last 24 h | FRD-031 |
| Note length | 4,096 characters | relay contract 2.5 |
| Answer timeout | 20 s; opening 20 s | relay contract 3.2 |
| Kept HTTPS connection | 60 s unused | architecture 8.1 |
| Ping, pong | every 30 s; 30 s to answer | SRV-006, FRD-008 |
| Retry wait | 2 s doubling to 120 s; reset after 60 s held; spread 10 % | SRV-027 11 |
| Catch-up done | 1 s quiet after `open`, at most 30 s | *proposal* (R4) |
| Waited note | relay age over 30 s | CHT-004, R5 |
| Renewal | 14 days | SRV-006 |
| After 401 | 24 h | SRV-027 8 |
| Cut-off sign | two closes `idle` 50 to 70 s after opening, in a row; then one opening an hour; ends after 90 s held | SRV-012 |
| Relay ids remembered | 2,000 | *proposal*; covers one catch-up of 300 notes many times |
| Handled ids | 20,000; 1,500 per sender; 605,400 s (the note's own window stays 605,100 s); 256 senders tracked | CRY-013, FRD-012 |
| Invite poll answer | 256 KiB, 32 cards | relay contract 4.2 |
| WebSocket message | 64 KiB, 32 fragments | relay contract 4.2 |
| Notes wait on the relay | 7 days; cards 12 h | SRV-010 |
| Followers of one inbox | 8 (own computers online at once) | SRV-006, FRD-020 |

## Windows and Linux

Nothing differs. Both use the same `holm-net` code, the dialler's proxy answer from each backend (`dialler.md`) and the
`Resumed` and network-change events of each backend (`platform-windows.md`, `platform-linux.md`). A company proxy with a private
address is allowed for the relay on both (FRD-008). Nothing is hidden.

## Tests

All core tests run as event lists with a fake `Now`; the network tests run against the relay's own code on a local port (8787), or a
small fake server, and never against the live relay (SRV-028).

| Test | Proves |
| --- | --- |
| T1 | a full run of every friend feature against a local relay: no request to `/`, `/robots.txt`, `/.well-known/security.txt`, `/admin` (SRV-001, SRV-015) |
| T2 | the same run, with the relay's fault score read at the end: 0 (SRV-011, SRV-027 acceptance); every request has both headers in the exact form, no forbidden header, the right version text for `3.0.0-beta.2` and for an unknown version (SRV-008, SRV-013) |
| T3 | the refusal vectors X1 to X10 of relay contract 5 are refused before sending (SRV-027 5, 6) |
| T4 | 25 notes to one inbox in one minute: 16 leave, the rest wait and leave later, none lost; a fake 429 for each text of relay contract 2.9 pauses exactly the scope of G3 (SRV-009, SRV-027 9, 10) |
| T5 | a local relay answers 401: in an hour one opening only, across a restart too; the text of Q1 shows (SRV-027 8, FRD-008) |
| T6 | one kept note, then connect, then a note left afterwards: each handled once; the last note of the previous connection comes again and is skipped; a 75 s quiet line stays the same connection; at 14 days a renewal loses nothing (SRV-006) |
| T7 | position: a held note (friend flood queue, group message before its list) and a restart: the note is delivered again; 30 waiting messages, ended in the middle and started again, all show once and in order (FRD-025, architecture 4.2) |
| T8 | handled list: 25 rotating strangers do not push out a friend's ids; over 20,000 and over 1,500 per sender the order of R9; old settings without times keep their ids 7 more days (FRD-012, CRY-013); the reference-data job compares with 2.10.1 on the same list |
| T9 | old Holm 2.10.1 and new Holm on one local relay exchange an invite, a request and chat messages; nothing in `relay/` changed (SRV-026) |
| T10 | every text of the app is searched: none says "only ciphertext" or that the relay cannot know who writes to whom (SRV-029) |
| T11 | a build not marked release or approved test build refuses `relay.holmnotch.ch` and needs a local address (SRV-028, SRV-034) |
| T12 | cut-off: a local relay set to cut this client off; after two `idle` closes the friends page shows the C2 text and new messages show "Not sent"; an ordinary lost connection shows nothing; after *Let out* the text goes and waiting messages leave (SRV-012) |
| T13 | an old-style inbox, empty and unknown to the relay: with the self-note of Q2 the first friend's note arrives within 2 minutes and the score stays 0 for a week of played time (SRV-031) |
| T14 | `CaughtUp` comes once per connection after the burst; notes of the burst have `waited` and take no flood token (R4, R5, CHT-005) |
| T15 | connection state table: every cell, as events on a fake clock |

Needs a real system: the proxy test of FRD-008 (`10.0.0.5`), sleep and wake on each system, and how long Cloudflare keeps a quiet
WebSocket (relay contract 6, only with the owner's consent, SRV-034).

## Not in this document

- Opening and sealing a note, the replay id's formula, the time window: `crypto.md`, `formats-notes.md`.
- What each kind of note does, FRD-012's sorting by sender and the flood queue, presence, invites as a feature, own inbox server
  (FRD-009) and ntfy.sh (FRD-011): `friends.md`. With `AllowLegacyNtfy` on, `friends.md` uses this follower and gatekeeper with the
  ntfy.sh base address, no token and no relay limits (conflict 5); by default ntfy.sh is never contacted (SRV-031).
- Chat's own buckets, the Outbox and its "Waiting to send…": `chat.md`. Offers and their waiting list: `transfer.md`.
- The dialler, proxies, certificates: `dialler.md`. The files and their write timing: `storage.md`.
- The operator console *Holm Watch* (SRV-014), the anonymous counts (SRV-013, server side), publishing the relay by hand
  (SRV-016): they belong to the relay, which stays as it is (SRV-026); the app contains nothing for them. The check list the owner
  answers before the first live use (SRV-034) is an operations step; `ci.md` owns the build mark that T11 checks.
- Open: the catch-up quiet time of R4, the class shares of G2, the self-note of Q2 and the cut-off texts wait for a test or the
  planner; the texts need entries in `docs/open-decisions.md` and the catalogue of `widgets-and-text.md`.
