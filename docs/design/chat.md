# Chat

Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md` (4.2, 7.1, 7.7), `docs/features/chat.md`,
`docs/open-decisions.md` (questions 11, 12 and the CHT table), `formats-notes.md`, `formats-files.md` 6 and 10.2,
`formats-neighbours.md` 8, `formats-relay.md`, `storage.md`, `events-and-effects.md`, `dialler.md`, `crates.md`. Values marked
*proposal* are guesses that the planner or a test confirms. Texts marked *text wanted* have no wording in the chapter yet.

**Open for the planner**

1. **Groups as an area.** `crates.md` (Table M1) lists `chat`, `groups` and `send_later` as separate areas of `holm-social` and
   lets an area use only shared folders and `friends`. A group message needs the member list to be sent and to be shown
   (CHT-014, CHT-015), and the Outbox serves both. This document puts groups as a private folder inside the `chat` area.
   `crates.md` has to drop the area `groups` (or allow `groups -> chat`) in the same commit as the code.
2. **A message caught by the end of the program.** CHT-006 (acceptance 2, decision a) says it offers *try again* at the next
   start; `architecture.md` 7.7 says "a stop between sending and saving sends the message once more". The chapter wins here
   (README rule): a message whose turn has come leaves `Waiting` in `holm3.json` before it is posted (step O2), so a stop
   during the post leaves it `Failed` with *try again*; a message that still waited for its turn goes by itself (CHT-037).
   The extra write is one `holm3.json` save per batch of released messages (*proposal*). The sentence in 7.7 needs
   changing to match. A group message follows the same rule (Owed item table).
3. **Retry after 7 days.** CHT-006 says such a retry "goes as a new message with the present time". In a chat with one friend
   this document gives it a new id as well, in `chats.json` too. In a group it keeps the id, because other members already have
   the message under it, and only the note to the missing members takes the present time. CHT-006 needs that sentence.
4. **Send later.** `docs/design/README.md` gives CHT-034 and CHT-035 to this document; the chapter says they are built once
   with BEA-019, which `transfer.md` owns. This document owns what the chat shows (P7); the queue, its state table and the Beam
   session are `transfer.md`'s.
5. **One receiving rule.** CHT-007 is owned here, FRD-025 by `friends.md`, and the chapter asks for one common rule. This
   document lays down the chat rows of the table in the shared folder `pacing`; `friends.md` adds its rows to the same table.
   A note that waited on the server carries `waited` (`relay.md` R5, step I5).
6. **Members who are not friends.** CHT-013 and CHT-037 hold notes back until the receiver "is heard from", and FRD-013 learns
   that by asking, which only friends answer. For a member who is not a friend, any note of theirs that opens counts as heard
   from. CHT-013 and CHT-037 need that sentence.
7. **Texts without wording** (rule 5 of `docs/design/README.md`): a message that waits, a group message some members did not
   get, an edit or reaction the friend did not get, the untrusted server reason, the tooltip under "Sent", the 65th group, a
   member not up to date, "you have to be added again", long names in the group form, the 12-member line, one message that
   cannot be read, GIPHY out of reach, *Delete chat…*, the cut-off and box-off lines. Each is marked *text wanted* with an
   English proposal; they need entries in `docs/open-decisions.md` and the text catalogue of `widgets-and-text.md`.
8. **Groups of 13 to 16.** New groups take at most 12 (question 12), but a group that already has 13 to 16 members keeps them.
   *Proposal:* its members panel shows no count; the form only ever shows "/ 12".
9. **History in memory.** `architecture.md` 7.6 plans a compact form only after a measurement. This document keeps all as values
   (at most 300 messages per conversation, 64 groups plus the friends).

## Purpose

The user writes to friends and groups from the Holm window, sees answers, reactions, edits and GIFs, and is told in the notch
when something comes. Nothing is lost on the way, also not when old Holm is on the other side, when the network is gone or
when Holm is ended in the middle. The history stays on the user's computers, sealed, and old Holm can still read it.

## Features

The whole area rests on five parts. Every feature is explained in the part named here.

| Part | What it is |
| --- | --- |
| **Book** | the conversations, groups, left groups and unread counts in memory: the content of `chats.json` |
| **Outbox** | every note chat has to send, one entry per note and receiver, with its state, until it is gone or given up |
| **Inbox** | what chat does with a note that the relay area has opened and let through: checks, time, groups, flood queue |
| **Gifs** | GIF links, loading, the safety walk, the sealed store, playing, the picker |
| **Page** | the view models of the chat page, the members panel, the cards, and the intents that come back |

| ID | Explained in |
| --- | --- |
| CHT-001 | Steps O1, O2 (Outbox) |
| CHT-002 | Steps O1 (cleaning before sending), I2 (on arrival) |
| CHT-003 | Steps O1 (splitting), O3 (parts in order) |
| CHT-004 | Steps I1 to I4 (Inbox), B2 (placing in the Book) |
| CHT-005 | Steps I5 (catching up), O4 (offline rule); *Limits* |
| CHT-006 | Steps O2, O5 (try again), B4 (after a restart); state table |
| CHT-007 | Step I6 (flood queue) |
| CHT-008 | Steps B1, B2, B3 (Book, saving) |
| CHT-009 | Steps B1, B3, B5 (reading, sealing, identity change) |
| CHT-010 | Steps O6 (edit), I3 (edit arriving) |
| CHT-011 | Steps O7 (own copies), I3 (own copy arriving) |
| CHT-012 | Steps G1, G2 (create a group) |
| CHT-013 | Steps G2 to G4 (lists out), I7 (lists in); *Limits* |
| CHT-014 | Step I7 (who may change a group), B5 (identity change) |
| CHT-015 | Steps O8 (group message), I8 (message before its list) |
| CHT-016 | Step G5 (leave) |
| CHT-017 | Step B6 (removing, blocking, being removed) |
| CHT-018 | Steps O6 (reaction), I3; P4 (bar and pill) |
| CHT-019 | Step P4 (picker, `QuickReactions`) |
| CHT-020 | Steps F1 (link), O1 (a link alone goes as a GIF) |
| CHT-021 | Step F6 (picker and search) |
| CHT-022 | Steps F2 (when to load), F5 (playing) |
| CHT-023 | Steps F3, F4 (walk, sealed store) |
| CHT-024 | Step P2 (message box and drafts) |
| CHT-025 | Step P1 (conversation view) |
| CHT-026 | Step P1 (list) |
| CHT-027 | Step P5 (card) |
| CHT-028 | Step P5 (reaction line) |
| CHT-029 | Steps B2 (counting), P1 (clearing) |
| CHT-030 | Step P3 (header) |
| CHT-031 | Step P3 (safety number) |
| CHT-032 | Step P6 (files from the chat) |
| CHT-033 | Step P6 (three ways in) |
| CHT-034 | Step P7 (what the user sees; the queue is `transfer.md`'s, open point 4) |
| CHT-035 | Step P7 (same) |
| CHT-036 | not built: a kept number with nothing to build (`docs/design/README.md` 3, *Decided against*) |
| CHT-037 | Steps O3, O4 (spaced sending, offline rule) |
| CHT-038 | Step P3 (members panel), G3 (who is not up to date) |
| CHT-039 | Step P4 (menu, copy) |
| CHT-040 | Step O2 (what "Sent" means), state table |
| CHT-041 | Steps B1, B3 (old file in, old file out) |

## State

Everything lives in the `Chat` area of the core on the main thread.

| What | Part | In memory | On disk | Lost at the end |
| --- | --- | --- | --- | --- |
| Conversations: key → messages, oldest first | Book | yes | `chats.json` `Chats` | no |
| Unread: key → count | Book | yes | `chats.json` `Unread` | no |
| Groups and left groups | Book | yes | `chats.json` `Groups`, `LeftGroups` | no |
| Load state of `chats.json` | Book | `Absent`, `Loaded`, `Busy`, `Bad`, `Waiting` (`storage.md`) | no | yes |
| Messages that came while the Book was not `Loaded` | Book | a side list, merged at `Loaded` | no | yes; the relay delivers them again (step B1) |
| Outbox entries | Outbox | `OutItem { id, kind, to, chat, item, state, tries, since }` | messages: `chats.json` state plus `holm3.json` `Waiting`; all others: `holm3.json` `Owed` | no |
| Pacing counts | Outbox | per receiver and kind | `holm3.json` `Unheard` (this document); `Pace` and `LastNo` (owned by `relay.md`) | no |
| Group list parts being put together | Inbox | by (sender, group id, version) | no | yes; their tickets are held, so the relay delivers them again |
| Group messages before their list | Inbox | held notes | no | yes; inbox position does not pass them (step I8) |
| Flood queue per sender | Inbox | held notes | no | yes; inbox position does not pass them |
| Silence per sender | Gate (`friends.md`) | until when, and the step 5 min / 30 min / 24 h | no | yes (CHT-007: "a restart clears it") |
| GIFs in memory | Gifs | decoded pictures | no | yes; also freed when the Holm window closes |
| GIF files | Gifs | names | `gifs/` sealed (`storage.md` S8) | no |
| `RecentGifs`, `GifSearchKey`, `QuickReactions`, `ChatPopups`, `SendLater`, `AirDrop` (Beam) | Page, Gifs | snapshot of settings | `settings.json` (`storage.md`) | no |
| `GifAutoLoad` | Gifs | yes | `holm3.json` | no |
| Drafts per conversation, open conversation, window in front, scroll place, edit under way | Page | yes | no | yes (*proposal*; `view-models.md` owns drafts) |

**Outbox entry.** `kind` is one of `message`, `edit`, `reaction`, `group-list`, `group-left`, `own-copy`. `to` is a friend's
key, a group member's key, or "own computers". `item` is the message id, or for a group list the group id. The note itself
is never kept: it is built at the moment of sending from what the Book says then (`architecture.md` 7.1). So an edit sent late
carries the newest text, and a group list the newest members. A `group-left` entry is the exception in one point: the group
record is gone, so it also keeps the member's inbox name and server.

**The text of `Item` in `holm3.json`** says everything needed to build the note again:

| `Kind` | `Item` |
| --- | --- |
| `edit`, `reaction` | the message id; `failed:` before it once both tries failed |
| `group-message` | the message id; `failed:` before it from the moment its post starts (removed again on `Later`) |
| `group-list` | the group version; `first:` before it while no list of this group was accepted for this member |
| `group-left` | the group id |
| `own-copy` | `msg:<id>`, `edit:<id>`, `react:<id>`, `group:<group id>` (new group or added member) or `leave:<group id>`; `Chat` is the conversation |

**Disk mapping of the Outbox** (`architecture.md` 7.7, `storage.md` `holm3.json`):

| Entry | `chats.json` | `holm3.json` |
| --- | --- | --- |
| 1:1 message waiting on this computer | `State` `Failed` | `Waiting` {`Chat`, `Id`} |
| 1:1 message being posted | `State` `Failed` | nothing |
| 1:1 message accepted | `State` `Sent` | nothing |
| 1:1 message refused or timed out | `State` `Failed` | nothing |
| group message, no member got it yet | `State` `Failed` | `Owed` `group-message` per member still to go (`failed:` once posted) |
| group message, at least one member got it | `State` `Sent` | `Owed` `group-message` per member still to go |
| edit, reaction, group list, leaving, own copy still to go | as the Book says | `Owed` with the kind |

`Sending` is never written. One known state for old Holm (CHT-041) is enough: old Holm shows a `Failed` message as "Not sent ·
Click to try again", which is exactly what a message that is cut off by the end of the program has to show (CHT-006).

### States of the data

Each piece below has its own table; the steps only perform these transitions. Every cell is filled; "–" means the event
cannot reach that state and nothing changes.

#### Message

One entry of a conversation list (`formats-files.md` 6.2). Its id is kept letter for letter as it came (CHT-004); all
comparisons of ids are ordinal. Its time `Sent` is Unix seconds.

**Message (own)**, `Mine` true. The core keeps a richer state than the file. The file form is in the last column.

| State | Meaning | Shown under the bubble | Written to `chats.json` as |
| --- | --- | --- | --- |
| `Held` | waits on this computer for its turn (*Recipient pace*) | "Waiting to send…" (*text wanted*) | `Failed`, id in `holm3.json` `Waiting` |
| `Posting` | a post is on its way, at most 30 s | "Sending…", bubble paler | `Failed`, id no longer in `Waiting` (open point 2) |
| `Sent` | the friend's inbox server took it (all members, in a group) | "Sent" with the tooltip of CHT-040, only under the last message | `Sent` |
| `Partly` | group only: some members took it, others not | "Not sent to {n}: {names} · Click to try again" (*text wanted*) | `Sent`; the missing members in `Owed` `group-message` |
| `Failed` | not taken; a click sends it again | "Not sent · Click to try again", red | `Failed` |
| `Blocked` | the inbox server is not trusted (CRY-026); a retry cannot help | "Not sent · {name}'s server isn't trusted" (*proposal*) | `Failed` |

`Sending` is never written by the new Holm (CHT-041): old Holm would show it for ever. A `Sending` read from the file is
`Failed` (CHT-006, CHT-041).

| State \ Event | Enter / *try again* | Turn comes (pace allows) | Post accepted | Post refused or 30 s | Server untrusted | "Too many" from relay (SRV-027) | Holm ends | Holm starts |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| (new) | `Held` | – | – | – | `Blocked` | – | – | – |
| `Held` | stays | `Posting` | cannot happen | cannot happen | `Blocked` | stays | file: `Failed` + `Waiting` | `Held` |
| `Posting` | ignored | cannot happen | `Sent` (group: `Sent` or `Partly`) | `Failed` (group: `Partly` if any member took it) | cannot happen | `Held`, not a failure | file: `Failed` | `Failed` (open point 2) |
| `Sent` | not offered | – | – | – | – | – | `Sent` | `Sent` |
| `Partly` | `Held` for the missing members only | – | – | – | – | – | `Sent` + `Owed` | `Partly` |
| `Failed` | `Held` (O5) | – | – | – | – | – | `Failed` | `Failed` (no `Waiting` entry) |
| `Blocked` | stays; the reason shows again | – | – | – | – | – | `Failed` | `Failed`, then `Blocked` at the first try |

A dash means the event cannot reach that state; the state does not change. `Held` messages can be cancelled (CHT-037): the
message becomes `Failed` ("Not sent · Click to try again") and leaves `Waiting` or `Owed`; nothing the user typed is thrown
away. A group message that waits for some members shows "Waiting to send…" until none is held back.

**Message (received)**, `Mine` false, state `Received`. It has no transitions of its own. Its text changes by an edit (O6, I3),
its reactions by reactions (O6, I3). It goes when the conversation goes (B6) or when it is the oldest of 300 (B2).

#### Owed item (`holm3.json` `Owed`)

Something that has to go out besides a message, and that is made again from the store at the moment it goes
(`architecture.md` 7.1). Kinds used by chat: `edit`, `reaction`, `group-message`, `group-list`, `group-left`, `own-copy`.
`To` is the recipient key, null for the own computers; `Chat` the conversation key; `Item` the message id or the group
version.

| State | Meaning |
| --- | --- |
| `Due` | waits for its turn (*Recipient pace*) or its retry time |
| `Posting` | a post is on its way |
| `Stuck` | needs a click: an `edit` or `reaction` after 2 failed tries (CHT-010, CHT-018), a `group-message` after its one post failed (CHT-015) |
| (gone) | delivered, or no longer needed |

| State \ Event | Turn comes | Post accepted | Post failed, try 1 | Post failed, try 2 | Click *try again* | Not needed any more (B6) | Holm starts |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `Due` | `Posting` | cannot happen | cannot happen | cannot happen | stays | gone | `Due` |
| `Posting` | cannot happen | gone | `edit`, `reaction`: `Due` at once; `group-message`: `Stuck`; others: `Due` at the next retry time | `edit`, `reaction`: `Stuck`; others: `Due` at the next retry time | ignored | gone after the answer | `Due` (`group-message`: `Stuck`) |
| `Stuck` | cannot happen | cannot happen | cannot happen | cannot happen | `Due`, tries 0 | gone | `Stuck` |

A newer item of the same kind, recipient and item replaces an older one: a later reaction or edit to the same message, a newer
group list (CHT-013: "changes made quickly after each other are sent as one list"). Retry times for automatic kinds
(`group-list`, `group-left`, `own-copy`): 1 min, 5 min, 30 min, then every 6 h, and at once when the recipient is heard
from (FRD-013) or the relay connects again (*proposal*). An `own-copy` older than 7 days is gone (FRD-020); a `group-list` or
`group-left` has no end and goes when it is delivered. After a restart an item whose `Item` starts with `failed:` is `Stuck`
and every other is `Due`: what never left goes by itself (CHT-037), and what failed or was cut off in a group waits for a
click. An `edit` or `reaction` cut off during its post goes again; the receiver ends with the same text either way.

#### Recipient pace

The new Holm keeps, per recipient inbox, a copy of what an old receiver allows (CHT-037), so that nothing it sends is dropped
there. Only `unheard` is stored (`holm3.json` `Unheard`: inbox, class, count; written with the save of step O2); the relay's part (`Pace`) is owned by `relay.md`. Four classes per recipient:

| Class | Notes in it | Bucket: at once, then at most |
| --- | --- | --- |
| `msg` | `chat` (each part, GIFs, retries) | 10, one per 4 s |
| `group` | `group-chat` to this person, all shared groups together | 12, one per 3 s |
| `small` | `react`, `chat-edit`, `group-react`, `group-chat-edit`, `group-leave` together | 15, one per 3 s |
| `list` | `group-invite` parts, all groups together | 2, one per 20 min 1 s |

The refill times are the old receiver's (*Limits*) plus 1 s of reserve, because it counts from arrival (*proposal*, the reserve
`relay.md` takes).

Per recipient: four token counts with their refill time, and `unheard` (notes posted since this recipient was last heard
from) per class. A friend is **heard** by the signs of life of `friends.md` O1 (`FriendHeard`); a member who is not a friend
by any note of theirs that opens (open point 6). Whenever an entry is made for a friend whose `unheard` is above 0, chat also
asks whether they are there, so a friend who is online answers before the cap is reached.

| State \ Event | Note wants to go, bucket has a token, `unheard` below cap | No token | `unheard` reaches the cap of the class | Recipient heard | Own copy of a note to this recipient arrives from my other computer | Holm starts |
| --- | --- | --- | --- | --- | --- | --- |
| `Open` (heard recently) | post, take a token, `unheard` + 1 | wait until the refill time; `Open` | `Waiting` | `unheard` = 0; tokens are not refilled | take a token (CHT-037: own computers share the limits) | – |
| `Waiting` (cap reached, not heard since) | not possible | not possible | stays; `friends.md` asks (fact `WantsToKnow(friend)`) | `Open` with tokens = capacity minus `unheard`, at least 0; `unheard` = 0; then one per refill time | take a token | – |
| (start) | – | – | – | – | – | `unheard` from `Unheard`: at the cap `Waiting`, else `Open` with capacity minus `unheard` tokens |

The cap of `unheard` equals the bucket capacity of the class (10, 12, 15, 2). So an offline friend gets at most 10 messages in
the inbox; the rest wait here until the friend is heard, then go one by one at the refill time, in order. While something waits
for a friend, `friends.md` asks every 15 minutes for the first 2 hours, then every hour (as for waiting files, CHT-035), and
also when Holm starts and the relay connects again. Before a post leaves, chat asks `Relay::Ask` (`relay.md` P2), which may
answer `Wait(at)`; the item then stays `Held` or `Due`.

#### Sender gate (received notes)

There is one gate per sender and it is run where `friends.md` (steps G1 to G4) says, before a note reaches chat. This document
adds only the classes of *Recipient pace*, with the numbers of *Limits* as release rates. It is in memory, lost at the end (a
restart clears silence, CHT-007). A note with `waited` (`relay.md` R5) takes no token.

| State \ Event | Note, token free | Note, no token | 301st waiting note | Release time | Third violation within 10 minutes | Own computer |
| --- | --- | --- | --- | --- | --- | --- |
| `Open` | handled now | `Delaying`, into the line; ticket held | cannot happen | – | `Silenced` | always handled, never counted |
| `Delaying` | into the line behind the others (order kept) | into the line | one violation; the line is dropped, its tickets done; `Open` | release the head when its class has a token; `Open` when empty | `Silenced`, line dropped | as above |
| `Silenced` | dropped, ticket done | dropped | – | – | – | as above |
| `Silenced`, time over | `Open` | `Open` then as above | – | – | – | – |

The silences are 5 min, 30 min, then 24 h (`friends.md` G4). Live offers (files, stream, call) are not chat; `friends.md` drops
them above their limit (FRD-025).

#### Group

A group record as in `formats-files.md` 6.2: id, name, colour, version, members, `Gone`, created. In the store. Its local
state is derived, not stored:

| State | Condition |
| --- | --- |
| `Active` | the user's key is a member and the id is not in `LeftGroups` |
| `Orphaned` | the user's key is not among the members (the identity changed, CHT-014) |
| `Left` | the id is in `LeftGroups` (at most 500); the record is gone |

| State \ Event | Incoming list (I7 passes) | Group message from a member | I add a friend | I leave | Identity changes | Friend removed or blocked |
| --- | --- | --- | --- | --- | --- | --- |
| (unknown) | `Active` if it comes from a friend or own computer and holds me; else ignored | held 10 min (step I8) | – | – | – | – |
| `Active` | merged (only additions; name and colour only from a higher version) | shown | list version + 1, `Owed` `group-list` to every member | `Left` | `Orphaned` | stays; while they are blocked their stored messages are hidden and new ones dropped (CHT-017) |
| `Orphaned` | `Active` if the list now holds my new key | shown, read only | not offered | `Left` | stays | stays |
| `Left` | ignored | ignored | – | – | stays | stays |

Per member of an `Active` group, delivery of the newest list is an `Owed` `group-list` item. A member with such an item is
"not up to date" in the members panel (CHT-038).

#### GIF picture

Per GIF link, in memory, at most 24 pictures and 96 MB (CHT-023).

| State \ Event | Shown in chat, list or card | Click | Fetch done and checked | Fetch failed or check refused | Holm window closes |
| --- | --- | --- | --- | --- | --- |
| `Unknown` | in cache: `Ready`; else switch "Load GIFs by themselves" on: `Loading`; off: `ClickToLoad` | – | – | – | stays |
| `ClickToLoad` | stays ("GIF", "Click to load"; list and card: "GIF") | `Loading` | – | – | stays |
| `Loading` | stays ("GIF") | ignored | `Ready`, cached | `Unavailable` | fetch cancelled, `Unknown` |
| `Ready` | moves while visible, window active and *Animations* on | – | – | – | memory freed, `Unknown` (a GIF the card shows stays until the card goes) |
| `Unavailable` | "GIF unavailable" | – | – | – | `Unknown` |

#### GIF search

| State \ Event | Picker opens | Key typed | 400 ms after the last key | Answer | Key refused | No answer in 12 s, offline, error |
| --- | --- | --- | --- | --- | --- | --- |
| `NoKey` | recent GIFs and the key form | – | – | – | – | – |
| `Idle` | *RECENT*, and `Searching` with no words (*TRENDING*) | `Typing` | – | – | – | – |
| `Typing` | – | stays | `Searching` | – | – | – |
| `Searching` | – | `Typing` (old answer ignored by its `OpId`) | – | `Idle` with up to 24 results | own key removed, `NoKey`; the built-in key is not tried again in this run | one line and recent GIFs, `Idle` |

A key typed and saved in the form leads from `NoKey` to `Searching`.
## Inputs and outputs

Types of `events-and-effects.md`. `Op` is an `OpId`.

| In | From | Meaning |
| --- | --- | --- |
| fact `Opened(NoteForArea)`: sender, kind, note, `waited`, ticket, relay age, arrival | relay area (`relay.md` R6), after the checks, the door and the gate | one note of a chat kind, already opened and checked by `formats-notes.md` 6 |
| `Relay::Posted(op)`, `Relay::Later { op, at }`, `Relay::PostFailed { op, error }` | relay gatekeeper | answers to a post (`relay.md`) |
| fact `RelayState`, `CaughtUp` | relay area | step O2, *CutOff* |
| `Chat::Timer(key)` | scheduler | `Try(item)` (30 s per try), `Retry(item)`, `Pace(receiver)`, `PartsOld`, `HeldOld`, `GifSearch` |
| fact `FriendHeard(key)`, `FriendRemoved(key, by_me)`, `FriendBlocked(key)`, `IdentityChanged` | friends area | step O4, B6, B5 |
| fact `CardAnswered(kind, n)`, `CardRefused(kind)`, `CardTimedOut(kind)`, `PopoutRefused(kind)` | notch cards | step P5 |
| `Data::Loaded(Chats)`, `Data::Written(Chats)`, `Data::Written(Holm3)`, `Data::Failed(..)` | disk worker | step B1, B3, O2 |
| `Chat::GifFetched { op, link, result }`, `Chat::GifSearched { op, result }` | net worker | step F2, F6 |
| `Chat::Copied { op, ok }` | platform | step P4 |
| intents `Chat::Send`, `Edit`, `React`, `Retry`, `CancelWaiting`, `Open`, `Front(bool)`, `ShowEarlier`, `Draft`, `NewGroup`, `AddMember`, `Leave`, `DeleteConversation`, `ShowSafety`, `CopySafety`, `CopyMessage`, `LoadGif`, `SearchGifs`, `SetGifKey`, `SetQuickReaction`, `ResetQuickReactions`, `SendFiles` | UI | steps B6, P1 to P7 |

`Front(bool)` is sent by the UI whenever the chat page starts or stops being visible in the active, unlocked Holm window.
*Mark verified* is `friends.md`'s intent (B5); *Try again* and *Start fresh...* for the file are `storage.md`'s.

| Out | To | Meaning |
| --- | --- | --- |
| `Relay::Ask`, then `Post { op, topic, note, live: false, class }` | relay area; chat builds and seals the note itself (`relay.md` P1) | one note leaves |
| `Relay::Done(ticket)`, `Relay::Hold(ticket)` | relay area | step I9 |
| `Data::Save(Chats)` | disk, 0.75 s after the last change, at once after leaving a group, removing a friend or deleting a chat | step B3 |
| `Data::Save(Holm3)` | disk | after `chats.json` is written, never before (7.7) |
| `Chat::FetchGif { op, link }`, `Chat::SearchGifs { op, words, key }` | net, through the dialler (kind *fixed*) | step F2, F6 |
| `Chat::Decode { op, bytes }` | job | step F3 |
| fact `MessageCounted`, `FriendOnline(key)`, `WantsToKnow(friend)`, `ChatUnread(sum)` | achievements, friends, hub | steps O1, I4, O4, B2 |
| facts `Card(Request)`, `CardDone(kind)`, `Popout(Request)` | notch cards | step P5 |
| `Ui(Clipboard::Put)` | platform | step P4 |

## Steps

### Book

**B1. Reading.** The Book asks for `chats.json` after `settings.json` (`storage.md` S3, step 10). The file is read by
`formats-files.md` 6.3. Missing or `null` lists count as empty. States are taken in any case and as numbers 0 to 3. A message
that cannot be understood alone is left out of the Book but kept in the file's raw text, and the part is marked so that the
original file is copied aside before the first write (`storage.md` S6). A file that cannot be opened or read at all leaves the
Book `Bad` or `Busy`, and nothing is ever written over it. A sealed file without the identity leaves it `Waiting`; messages that
come meanwhile go to the side list. When the part becomes `Loaded`, the side list is merged: by message id, nothing twice, unread
counts added, a group in `LeftGroups` stays left. A message that cannot be understood is told once: *text wanted* "One message couldn't be
read. The original file is kept." Then the Outbox is rebuilt from the Book and `holm3.json`: a `Waiting` id whose
message is `Failed` becomes a waiting entry again; an id whose message is not `Failed` is dropped; every `Owed` entry becomes an
entry again (`failed:` ones as `Stuck`). A message whose state is `Sending` (left by old Holm or cut off) becomes `Failed` in memory.

**B2. Placing a message.** A message is added to its conversation unless one with the same id, compared letter for letter,
is there already. It is placed by its shown time; messages of the same second keep the order of arrival. If the conversation
has 300 messages, the oldest goes first, then the new one is placed, wherever it falls. The unread count rises by one unless
the message is mine, or that conversation is open and `Front` is true (CHT-029). `Front(true)`, like `Open`, clears the count of
the open conversation.

**B3. Saving.** Any change marks `Chats` as changed. 0.75 s after the last change, or at once after leaving a group or removing
a friend, the Book hands a copy to a job that writes the JSON (`formats-files.md` 6.2: default encoder, nulls written, the four
state names only, lists never `null`, `MyReaction` and `GroupReactions` both written for own group reactions, at most 300 messages
per conversation, 64 groups, 500 left groups) and seals it with the storage key. A plain file of an older version marks `Chats`
as changed once the start has succeeded and the key is there, so it is sealed without waiting for a message. Nothing is written while the part is not `Loaded`. Only after `Data::Written(Chats)`
does the Outbox ask for `holm3.json` and the relay area move the inbox position (`architecture.md` 4.2, step 6). At `Ending`
the change is written at once.

**B4. After a restart.** No message stays "Sending…". Waiting messages go on by themselves (O3). Failed ones wait for a click.

**B5. Identity change.** On `IdentityChanged` the Book is sealed again under the new key; the old file is kept until the new
one has been read back (`architecture.md` 7.7). Each group whose member list holds the old key but not the new one gets the
line *text wanted*: "You have a new identity. A member has to add you to this group again." Sending in such a group is off.
A list that adds the new key turns it on again.

**B6. Removing, blocking, being removed.** *Remove friend…* and *Block friend…* delete the conversation with that friend at
once and save at once; groups stay, and a blocked person's messages in groups are no longer shown. `FriendRemoved(key, by_me:
false)` keeps the conversation: it can be read, the box is off, and a right-click on it in the list offers *Delete chat…*
(*text wanted*), which asks once, then sends `DeleteConversation`: the conversation and its count go, saved at once.

### Outbox

**O1. Send.** Intent `Chat::Send { chat, text }`:

1. If Beam is off, or the Book is not `Loaded`, nothing happens: the box is off (for the Book with the line of `storage.md` S10).
2. Clean the text by the message rule of `formats-notes.md` 4.2. Empty after cleaning: nothing happens.
3. If the text, trimmed, is a GIF link or a GIPHY page link that F1 turns into one, it becomes one GIF message.
4. Otherwise split it: a piece takes whole grapheme clusters until the next would pass 1500 bytes or the 41st line break. If the
   piece ended on the byte limit and its last space lies past the middle of the piece, the cut is after that space. If it ended
   on the 40th line break, the cut is there. The space or line break at a cut belongs to neither piece. All pieces of one text
   get the same time. A single cluster longer than 1500 bytes is cut between characters. While typing,
   the box shows "{n} messages" from 2 on, by the same function.
5. Each piece becomes a message with a fresh id (32 lower-case hex digits, drawn from the random generator that `Seed` feeds,
   *proposal*), `Mine`, the present time, state `Held`. Each counts once for the achievements (`MessageCounted`).
6. Add them to the Book in order and one Outbox entry per piece and receiver (one for a friend; one per other member for a group,
   O8; one `own-copy` per piece, O7).

**O2. One try.** When pacing releases a message entry (O3), it is first marked as under way (1:1: its id leaves `Waiting`;
group: its `Item` gets `failed:`; `unheard` is counted); the post starts after `Data::Written(Holm3)` (open point 2), and also
after `Data::Failed(Holm3)`: the worst case then is that the message goes once more after a restart, under the same id.
Entries released together share one save. Other kinds post at once. For one receiver only one post runs at a time, so notes
arrive in the order they were made. The Outbox builds the note, sends `Post` and arms `Try(item)` for 30 s. The note's `T` is
the message time. A message older than 7 days goes with the present time (CHT-006, open point 3): in a chat with one friend as
a new message with a fresh id, also in the Book, moved to the end of its conversation; in a group under its old id, only the
note's `T` being new. `Posted` sets `Sent`. "Sent" means only that the friend's inbox server took the message; its tooltip says
so (*text wanted*: "Taken by {name}'s inbox server. Holm can't tell whether it was read."). There is no state "delivered" or
"read", for any friend. `Later` is no failure: the entry waits again and pacing starts later (SRV-027). A server that is not
trusted (CRY-026) sets "Not sent" with that reason and no *try again*. Any other `PostFailed`, and the 30 s timer, set "Not
sent · Click to try again", and every later waiting piece of the same text to that receiver becomes `Failed` with it. Holm
never tries a message again by itself after a failure.

*CutOff.* While `RelayState` is `CutOff` no chat note is posted (`relay.md` P5). Every waiting message, and one under way when
its answer comes, becomes `Failed` with *text wanted* "The relay isn't letting messages from this network through." Owed items
stay and go when the state ends.

**O3. Pacing.** An entry leaves only when both counts allow it, checked in this order:

1. the old receiver's allowance for this receiver and kind (table in *Limits*), counted over everything sent to that person from
   any of the user's computers that this computer knows of;
2. the relay's allowance for the receiver's inbox (`relay.md`).

Entries of one receiver leave in the order they were made; the parts of a split text therefore arrive in order. While an entry
waits, its bubble says *text wanted*: "Waiting to send…". Pacing arms one `Pace(receiver)` timer at the moment the next entry may
leave. The two parts of a group list leave only when the class has room for both, one after the other, because an old receiver
forgets a first part after 10 minutes. No list made here has more than two parts.

**O4. A receiver who is not heard from.** A receiver is *not heard from* if nothing came from them since the last note this computer
sent them. Then at most 10 messages, 12 group messages, 15 reactions, edits and leavings, and 2 parts of group lists may stand in
their inbox; further entries wait on this computer. On `FriendHeard`, the count starts again from what the allowance says (the
waiting notes used it up: so after 10 messages the next go one at a time). Holm finds out that a friend is back only by asking
(FRD-013, *Recipient pace*).

**O5. Try again and cancel.** A click on a failed message makes it, and every failed message after it with the same time (the
rest of a split text), a waiting entry again, with the same id within 7 days (else O2); the receiver shows it once even if the
first try had arrived (CHT-006). In a group only the members still owed get it (O8). A waiting message can be cancelled: it
becomes "Not sent · Click to try again".

**O6. Edits and reactions.** Applied in the Book at once. One entry per receiver and one own copy. An edit is never split; over 1500
bytes the box says "Too long" and over 40 line breaks it says so too, and the text stays in the box. Saving the same text changes
nothing. An entry gets up to two tries; after the second failure the message shows *text wanted*: "{name} still has the old
text · Try again" (edit) or "Reaction not delivered · Try again" (reaction). After a restart such an entry waits for the click.
A newer edit or reaction for the same message and receiver replaces an older entry.

**O7. Own copies.** When copies are wanted (`friends.md` V5), every message, GIF, reaction, edit, new group, added member and
leaving done here has one entry `own-copy` to the user's own inbox, built as an echo (`formats-notes.md` 5, item 9). It is tried again by itself: after 1, 5 and 30 minutes, then
every 6 hours, and at once after the relay is reachable again (*proposal*), also after a restart, until 7 days have passed.

**O8. Group messages.** One entry per other member, also for members who are not friends. A member for whom the first list of
this group (`first:`) has not been accepted gets no group message before it; a later list that still waits holds nothing back.
The bubble says "Sent" if at least one member's server took it, "Not sent" if none did, and *text wanted* "Not sent to {n}:
{names} · Click to try again" while some are owed. In a group in which nobody
else is left, the box is off. A member on an untrusted server is named like any other.

### Groups

**G1. Create.** *New group chat* opens the form: a name (cleaned by the rule of `formats-notes.md` 6.7 item 4) and the friends to
tick, "{n} / 12 members", where the user counts too. Without friends: "Add friends first to create a group." and the button off;
it is also off without a name and one friend. Ticking stops at 12 with *text wanted* "12 members are the most for now.", and earlier if the list,
written by `formats-notes.md` 5.1, would need a third part; the form then says *text wanted* "Long names: at most {n} members fit".
With 64 groups the form says *text wanted* "You have 64 groups, the most Holm keeps." The group gets a fresh id (32 lower-case hex
digits), version 1, the colour by the rule of CHT-012, and the time. It is opened at once.

**G2. Telling the members.** Every member is owed the list (`group-list`). Quick changes are one list: the entry carries only the
group id, and the list is built when it leaves.

**G3. Who is up to date.** A member is up to date when their newest list was accepted by their server. The members panel shows
*text wanted* "Not up to date yet: {names}" for the others, and the group header shows the same while any member waits. List parts
are paced as in O3 (2, then one per 20 minutes, for all groups together, per receiver). A member not heard from gets at most 2
parts on the way; the newest list waits until they are heard from.

**G4. Add a member.** "+ {name}" in the members panel adds a friend at once, if the group has fewer than 12 members and the list
still fits two parts. The version rises by one. Every member is owed the newest list.

**G5. Leave.** *Leave group…* asks once. Then: `holm3.json` gets a `group-left` entry for every other member, each with that
member's inbox name and server, and one own copy if wanted;
after that is written, `chats.json` loses the group and its history, and the id goes to `LeftGroups` (the last 500 are kept). The
entries are tried again by themselves at the retry times of O7, without an end, until each member's server took it.

### Inbox

**I1. What arrives.** Only notes the relay area has already let through: opened, not blocked, within -605,100 s and +300 s,
sender's server not blocked, replay id new, sender sorted as own computer, friend or stranger, rate allowed (`friends.md` door
and gate). Chat never sees a refused note.

**I2. Text.** The message text was cleaned and checked by `formats-notes.md` 6.5. A note whose text is empty, over 1500 bytes or
over 40 line breaks was refused there and is not shown.

**I3. By kind.**

| Kind | From | Then |
| --- | --- | --- |
| `chat` | a friend | step I4, conversation of the sender |
| `chat` | own computer | as mine, conversation of `C`, if `C` is a friend here; not unread |
| `react` | friend or own | the reaction of that person on the message with that id in that conversation; `M` null takes it away; none if no such message |
| `chat-edit` | friend or own | new text and `Edited` on that message, only if it was written by that sender; none if no such message |
| `group-invite` | step I7 | |
| `group-chat` | a member of a known group, or own | step I4 in that group; the sender's name above the bubble, my name for a friend wins; own: as mine, not unread; unknown group: step I8 |
| `group-react`, `group-chat-edit` | a member, or own | as `react` and `chat-edit` in that group; at most 16 reactions per message |
| `group-leave` | a member, or own | the member goes to `Gone`; from own: the group is left here as in G5, without telling anyone |

Anything from a stranger is dropped. Ids are kept letter for letter as they came.

**I4. Time and presence.** The shown time is `T`, held between arrival minus 600 s and arrival; an own copy takes the smaller of
`T` and arrival. A negative relay age counts as 0. A message at most 30 s old marks the friend as online (`FriendOnline`). The log
says only that a message came. Then B2.

**I5. Catching up.** After a start or a reconnection, everything the relay delivers is taken, in its order, and none of it counts
for the flood queue. A note that waited is one the relay area marked `waited` (relay age over 30 s, `relay.md` R5).

**I6. Flood queue.** The gate of *Sender gate*: per sender, for live notes, the allowance of the old receiver (table in
*Limits*) decides what is acted on at once; the rest waits in that sender's line, at most 300 notes, and is acted on as the
allowance comes back, in order. Own computers are exempt.

**I7. Group lists.** Parts are put together by sender, group id and version, in any order; a complete list is acted on. A part
older than 10 minutes is forgotten; at most 4 unfinished lists per sender and 32 in all (the oldest goes). Then, in this order:

1. a list in which I or the sender is missing: ignored;
2. a group id in `LeftGroups`: ignored;
3. a new group: only from a friend or an own computer, and only if fewer than 64 groups exist; otherwise *text wanted* "{name}
   added you to a group, but you have 64 groups.";
4. a known group: only from a member or an own computer; a version more than 100 above the known one is ignored;
5. members are added, never removed; a member in `Gone` is not added; for my friends, my name and inbox win over the list;
6. name and colour follow the higher version; the version becomes the higher one.

A new group from a friend shows "Added to group …" for 5 s, if *Chat pop-outs* is on and it did not come from an own computer.

**I8. A message before its list.** A `group-chat` for a group not known yet is held, at most 10 minutes and at most 64 notes in all
(*proposal*; a 65th drops the oldest). When its list is acted on, it is shown. After 10 minutes it is dropped.

**I9. The ticket.** Every note chat gets ends in exactly one `Relay::Done(ticket)`, at once or after `Hold(ticket)`:

| Note | Answer |
| --- | --- |
| changes the Book | `Done` after `Data::Written(Chats)` |
| changes nothing (repeat, unknown id, ignored list, stranger) | `Done` at once |
| waits in the flood line, a list part of an unfinished list, a group message before its list | `Hold`; `Done` when what it caused is written, or when it is dropped |
| goes to the side list because the Book is not `Loaded` | `Hold`; `Done` after the merged Book is written |

The inbox position passes no held note, so after a stop the relay delivers it again.

### Gifs

**F1. Links.** A link travels and is used only in the clean form of `formats-neighbours.md` 8.1. A pasted GIPHY page becomes
its picture link. Every other text, and a link of another server, `http`, a port, a user name or an address made of numbers,
goes as plain text. A received GIF that fails the check shows as plain text and is never loaded. The last 24 GIFs sent and
received are `RecentGifs`: only links that pass, the newest first, a link already there moves to the front.

**F2. When to load.** A GIF shown in the chat, the list or the card is loaded if it is in the store, or if `GifAutoLoad` is on.
Off: it shows "GIF" and "Click to load"; in the list and the card only "GIF". `LoadGif` loads one. Loading is `FetchGif` through
the dialler: at most 3 redirects, each passing 8.1 again, private and local addresses refused, 25 s in all, and 10 s without a
byte ends it too (*proposal*). Failure shows "GIF unavailable".

**F3. Walk and decode.** The bytes go through the walk of `formats-neighbours.md` 8.2 before any decoder: at most 10 MiB, sides at
most 1024, at most 1000 pictures and 40,000,000 pixels of work; a damaged end keeps the good pictures before it. Only what passed
goes to the decoder, in a job, with the memory limits of *Limits*.

**F4. The store.** With an identity, a GIF that passed is written to `gifs/` sealed (`storage.md` S8, `HMG1`), named by
`formats-files.md` 10.2; the newest 150 are kept. Without the key nothing is stored. A file that does not open is deleted and
the GIF loaded again. Plain files of old Holm are checked and sealed in place one after the other, once the write permit is open;
one that is not a good GIF is deleted. Files stay when a conversation is deleted.

**F5. Playing.** A GIF moves only while it is visible, the Holm window is active and *Animations* is on; otherwise the first
picture stands. At most 25 pictures a second; a delay of 10 ms or less counts as 100 ms; pictures are skipped, never the length.
GIFs are 220 wide. Closing the Holm window frees all decoded GIFs.

**F6. Picker.** *RECENT* and *TRENDING*; typing searches 400 ms after the last key: up to 24 results, PG-13, by
`formats-neighbours.md` 8.3. The user's key comes before the built-in one. Without a key the picker asks for a free key and shows
the recent GIFs. Answer 401 or 403: the user's key is removed and the key form shows, whatever the language. Offline, no answer
in 12 s, or another error: one line (*text wanted* "Holm can't reach GIPHY.") and the recent GIFs. "Powered by GIPHY" stands
below. A preview moves only under the mouse.

### Page

**P1. List and conversation.** The list holds friends and groups, newest first, then by name, with the last text ("You: …"), time
(today the time, last 7 days the weekday, else the date) and unread count up to "99+". Search by name; nothing found: "No chat
called …". Without friends and groups: "No friends yet" and *Add a friend*. The page opens on the asked conversation, else the one
with most unread, else the newest. Opening a conversation clears its count. The conversation opens scrolled to the end and shows
the newest 80; "Show earlier
messages" adds 160 and keeps the place. Bubbles of one side within 3 minutes join; a time line after 15 minutes and on a new day.
One to three emoji alone are big. A bubble is at most 380 px wide; its text wraps, and a word or link that is too long breaks
inside. A new message scrolls only if the view was at the end. "Sent"
stands only under the last message of the conversation, if it is mine. An empty chat says "Messages are sealed so only the two
of you can read them." and offers "Say hi 👋", which sends 👋; an empty group says "End-to-end encrypted group · {n} members".

**P2. Message box.** "Message…", grows to 120 px. Enter sends, Shift+Enter breaks the line, Enter that confirms an input method
does not send, Esc ends an edit. Each conversation keeps its own draft; an edit sets the draft aside and brings it back.

**P3. Header, number, members.** As CHT-030, CHT-031 and CHT-038. An offline friend's header says "Offline · messages wait 7
days" (CHT-005). Two friends of one name: "Duplicate name — check safety number".
The safety number comes from `crypto.md` (CRY-019, CRY-020); a group has one number over its member list.

**P4. Reactions and menu.** Double click toggles ❤️. The bar holds the six `QuickReactions`, "+" opens the 64 emoji below, in
this order, eight to a line here:

    ❤️ 😂 😮 😢 😡 👍 🔥 😍
    🥰 😘 😊 😁 🤣 😅 😭 🥺
    😎 🤔 🙄 😴 🤯 😱 🥳 😇
    😈 💀 🤡 👀 👏 🙌 🙏 💪
    👎 👌 ✌️ 🤝 💯 ✨ 🎉 💔
    💕 💙 💚 💜 🖤 🤍 ⭐ ⚡
    ✅ ❌ ❓ ‼️ 😬 🫠 🫡 🤗
    🤩 😤 🤤 🤪 😜 🐐 🍕 ⚽

*Customize
reactions* swaps places; *Reset* gives ❤️ 😂 😮 😢 😡 👍. A pill shows the reactions with their number from 2 on and names in the
tooltip; a click on it takes my own back. Right-click: *React…*, *Edit* (own sent texts, not GIFs), *Copy* or *Copy GIF link*. A busy
clipboard (`Copied` with `ok` false) gives a line that nothing was copied.

**P5. Cards.** A new message sends `Card(Request)` to `notch-cards.md`: auto-hide 10 s, not waiting, not running; face, name,
first 80 characters or "Sent a GIF" with the GIF moving (the card loads it by F2 even with the Holm window closed); buttons
*Reply* and the first two quick reactions; groups show "{group}" and "{name}: …" with *Reply* and *Dismiss* and no GIF. A click
on the GIF does what *Reply* does: it opens that chat. A newer chat card replaces the one shown, and the card stays while the
mouse is on it (`notch-cards.md` step 4). On `CardRefused` chat asks for the 4 s line "Message from {name}" (groups "{group} ·
{name}") with `Popout`; if that is refused too, only the count remains. No card when that conversation is open with `Front`
true, or with *Chat pop-outs* off. A reaction button closes the card, sends the reaction, and "Reacted {emoji}" shows for 2 s
only after `Posted`. A friend's reaction to my 1:1 message shows "{name} reacted {emoji}" for 3 s; not when taken back, not in
groups, not while that chat is open.

**P6. Ways in and files.** *Chats* in the open notch, *Reply* on a card, *Chat* in the Holm window, *Friends and chat…* in the notch
menu. A locked window opens the chat after unlocking. The "+" button (1:1 only) opens the system's file dialog and gives the files
to Beam; Beam off: "Turn on Beam to send files"; another transfer: "Wait until the current task finishes".

**P7. Send later, as seen here.** When Beam cannot reach the friend, the transfer area queues the files (BEA-019) and the chat
shows "It goes once you're both online" with *Don't send* for 8 s. Chat messages never use this queue. The queue (`SendQueue` in
`settings.json`, so it survives a restart), its state table, asking, *Try again*, *Don't send* and what happens after 7 days are
`transfer.md`'s (*Waiting send*); *Try again* on a declined send makes it due at once (`transfer.md` L.5). The user's own
files are never copied or deleted.

### State table of an Outbox entry

States: **Waiting** (on this computer, by pacing or O4), **Posting** (one try running), **Sent**, **Failed** (needs a click),
**Retrying** (failed, tried again by itself: own copies, lists, leavings), **Untrusted**, **Gone**.

| Event | Waiting | Posting | Sent | Failed | Retrying | Untrusted | Gone |
| --- | --- | --- | --- | --- | --- | --- | --- |
| pacing releases | Posting, `Try` armed | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | nothing |
| `Posted` | cannot happen | Sent; entry removed | late answer, dropped | late answer, dropped | late answer, dropped | late answer, dropped | dropped |
| `Later` | cannot happen | Waiting, pacing later | dropped | dropped | dropped | dropped | dropped |
| server not trusted | cannot happen | Untrusted | dropped | dropped | dropped | dropped | dropped |
| other failure, or `Try` timer | cannot happen | edits and reactions with one try: Posting again, with two: Failed; messages: Failed; others: Retrying | nothing | nothing | nothing | nothing | nothing |
| `Retry` timer | nothing | nothing | nothing | nothing | Waiting | nothing | nothing |
| user clicks *try again* | nothing | nothing | nothing | Waiting | Waiting | nothing | nothing |
| user cancels | Failed | nothing | nothing | nothing | nothing | nothing | nothing |
| `FriendHeard(to)` | pacing counts again (O4) | nothing | nothing | nothing | Waiting | nothing | nothing |
| receiver removed, blocked, or left the group | Gone | Gone, answer dropped | nothing | Gone | Gone | Gone | nothing |
| 7 days since `since` (own copies only) | Gone | nothing | nothing | nothing | Gone | nothing | nothing |
| receiver's inbox or server changes | nothing | nothing | nothing | nothing | nothing | Waiting (Retrying kinds), Failed (messages) | nothing |
| restart | Waiting (message ids from `Waiting`, rest from `Owed`) | messages: Failed; others: Waiting | Sent | Failed | Waiting | Untrusted | Gone |
| `Ending` | written as in the disk table | `Cancel`, written as Failed | written | written | written | written | nothing |


## When something goes wrong

Every failure the design was built from. The step column names the step that handles it.

| No. | Step | What fails | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- | --- |
| X1 | O1 | text of white space only | nothing | the box | no |
| X2 | O1 | text over 1500 bytes or 40 LF | "{n} messages" while typing; parts in order | all parts | no need |
| X3 | O1 | one cluster longer than a message | it is cut inside, Holm stays usable | the text | no |
| X4 | O3, O4 | over an old receiver's or the relay's limit | "Waiting" | message `Failed` + `Waiting` | by itself at its time |
| X5 | O3, O4 | friend offline and 10 already on their way | "Waiting" | as X4 | when heard from, then paced |
| X6 | O3, O4 | user's other computers share the limits | "Waiting" | as X4 | by itself |
| X7 | O2, O5 | waited more than 7 days | goes with the present time | new id (group: same id) | at once |
| X8 | O3, O4 | household shares the relay limits; 429 although counted right | "Waiting" | the note | after pacing's wait; never at once |
| X9 | G1, O8 | 65th group, or no friend left in the group | the reason; button off | nothing new | no |
| X10 | G2, G3 | a member does not get the list (offline, limit, untrusted) | "not up to date" in the panel | `Owed group-list` | by itself; untrusted: once their server changes or at the next start |
| X11 | G5 | leaving without network | group gone here | `Owed group-left` | by itself, also after restart |
| X12 | O2 | no network, timeout 30 s, server error | "Not sent · Click to try again" | message `Failed` | on click only |
| X13 | O2 | friend's server not trusted | "Not sent" with that reason, no retry | message `Failed` | never |
| X14 | O2 | the relay cut this address off (SRV-012) | "Not sent" with the cut-off line, also waiting messages | messages `Failed` | after the user's click, once the state is gone |
| X15 | O8 | some group members not reached | "Not sent to {n}: {names}" | `Sent` + `Owed group-message` | on click, only to them |
| X16 | O5, B1 | killed while sending | at next start "Not sent · Click to try again" | `Failed` | on click; same id, receiver shows it once |
| X17 | O6 | edit or reaction not delivered after two tries | "The friend still has the old text" / reaction marked not sent | `Owed` | on click, also after restart |
| X18 | O7 | own copy not delivered | nothing | `Owed own-copy` for 7 days | by itself |
| X19 | F6 | GIPHY refuses the key | key form, in every language | user key removed | no |
| X20 | I1 | note cannot be opened, repeat, blocked, stranger, time outside the window | nothing | nothing; a counter | no |
| X21 | I1 | the user removed the sender meanwhile | nothing | nothing | no |
| X22 | I1 | the note is of a kind 2.10.1 does not know | nothing | nothing | no |
| X23 | I4, B2 | id in another case than stored | treated as another id, as in 2.10.1 | ids as written | no |
| X24 | I1 | server of the sender blocked | nothing | nothing | no |
| X25 | I6 | burst from a friend | messages a little later, in order | the waiting line | by the throttle |
| X26 | I6 | flood without end | nothing; others still arrive | memory bounded; line dropped | silence 5 min, 30 min, 24 h |
| X27 | I4, B2 | clock far behind or ahead | shown time clamped to arrival − 600 s .. arrival | the message | no |
| X28 | I4, B2 | history full | oldest message goes | newest 300 | no |
| X29 | I8 | group message before its list | shown when the list comes | held 10 min; position not moved | by the relay after a restart |
| X30 | B1 | `chats.json` locked or busy | the chats come once it is free | file untouched; memory merged | storage: 1, 5, 30 s, then every 5 min |
| X31 | B1 | sealed and no identity yet | new messages only | file untouched (Waiting) | when the identity is loaded |
| X32 | B1 | wrong key, damaged, cut off, bad Base64, invalid JSON | "Holm can't read your chats. The file is kept and nothing is written over it." with *Try again* and *Start fresh...* | original bytes; a set-aside copy each time, never replaced | *Try again* |
| X33 | B1 | one message with an unknown state or a wrong type | the other messages and one line that says so | the message raw; a set-aside copy | no |
| X34 | B1 | `null` lists, changed line ends, end line break | nothing | — | no |
| X35 | B1 | `holm3.json` lost or damaged | waiting messages show "Not sent"; nobody learns what was owed | `chats.json` | no |
| X36 | B5 | killed during identity change | history opens at next start | old file until the new one is read back | at next start |
| X37 | B1 | old Holm wrote since | waiting messages show "Not sent" | `Owed` kept, `Waiting` dropped | owed items by themselves |
| X38 | B3 | disk full, no rights | the storage message once | the change in memory | storage retry timer |
| X39 | B3 | another program wrote the file meanwhile | nothing; it is read again and merged | both by message id | at once |
| X40 | B1 | 2.10.1 opens a file the new Holm wrote | the full history, waiting messages as "Not sent" | only the four states and known types | — |
| X41 | F2, F3 | GIF fetch fails, redirects elsewhere, private address, too big, bad structure | "GIF unavailable" | nothing loaded | after the Holm window was closed and opened |
| X42 | F4 | a stored GIF does not open (identity changed) | the GIF loads again | file deleted | at once |
| X43 | P4 | clipboard busy | "Nothing was copied" | — | by the user |
| X44 | P7 | files gone, friend removed, 7 days over, declined | a line naming it | declined items stay | by the user: *Try again* on a declined send makes it due at once (`transfer.md` L.5) |
| X45 | any | worker dies during a send | as X12 | message `Failed` | on click |
| X46 | any | Beam switched off | sending off; nothing received | everything waits | when Beam is on |
| X47 | B3 | stop after `chats.json`, before `holm3.json` | a message whose turn had come shows "Not sent · Click to try again" | message `Failed` | by click |
| X48 | B3 | stop before `chats.json` | nothing | notes come again from the relay; ids stop copies | at the next start |
| X49 | I7, I8 | list parts or held messages never complete | nothing | nothing after 10 minutes | the sender's next list repairs it |
| X50 | F4 | GIF store cannot be written | nothing | GIF in memory | at the next load |
| X51 | F6 | GIF search offline or no answer in 12 s | one line and the recent GIFs | the typed words | on the next search |

Error codes: the user texts above use the codes of `storage.md` S10 for file failures and `dialler.md` for network failures; chat adds
none of its own.

## Limits

| Limit | Value | Source |
| --- | --- | --- |
| Message | 1500 bytes of UTF-8, 40 line breaks | CHT-002, `formats-notes.md` 4.2 |
| One try | 30 s | CHT-001 |
| Tries for edits and reactions | 2 | CHT-010, CHT-018 |
| Retry after 7 days | new id and present time | CHT-006, CHT-037 |
| Messages per conversation | 300 | CHT-008 |
| Groups, left groups | 64, 500 | CHT-012, CHT-016 |
| Members: new or added, accepted | 12, 16 | CHT-013, question 12 |
| Group list part | 1600 bytes, 2 parts for new groups | CHT-013, `formats-notes.md` 5.1 |
| Group name, member name | 40 characters | CHT-012 |
| Group list pieces waiting | 10 minutes; 4 per sender, 32 in all | CHT-013 |
| Version jump | 100 | CHT-014 |
| Reactions per group message | 16 | CHT-018 |
| Shown time | arrival minus 600 s to arrival | CHT-004 |
| Online from a message | 30 s | CHT-004 |
| Old receiver, per sender (chat sends 1 s slower): messages to one person | 10, then 1 per 3 s | CHT-037 |
| group messages, all shared groups | 12, then 1 per 2 s | CHT-037 |
| reactions, edits, leavings | 15, then 1 per 2 s | CHT-037 |
| parts of group lists | 2, then 1 per 20 min | CHT-037 |
| Relay, per address and inbox | 20 a minute, 100 an hour; keeps 60 per address, 300 per inbox, 7 days | CHT-005, CHT-037 |
| Flood queue | 300 per sender (*proposal*); silence 5 min, 30 min, 24 h | CHT-007 |
| Held group messages | 10 minutes, 64 (*proposal*) | CHT-015 |
| Own copies, lists, leavings | retry after 1, 5, 30 min, then 6 h; own copies up to 7 days, lists and leavings until delivered (*proposal*) | CHT-011, CHT-012, CHT-016, FRD-020 |
| Save wait | 0.75 s | `architecture.md` 7.1 |
| Conversation view | 80, then +160; bubble 380 px; box 120 px | CHT-025, CHT-024 |
| Card | 10 s, 80 characters; line 4 s; "Reacted" 2 s; reaction line 3 s | CHT-027, CHT-028 |
| GIF link | 600 characters | CHT-020 |
| GIF file | 10 MiB, 1024 × 1024, 1000 pictures, 40,000,000 pixels | CHT-023 |
| GIF loading | 3 redirects, 25 s, 10 s without a byte (*proposal*) | CHT-023 |
| GIF memory | 24 GIFs, 96 MB, 16 MB for one | CHT-023 |
| GIF store | 150 files | CHT-023 |
| GIF playing | 25 pictures a second, delay at least 100 ms if 10 ms or less, 220 wide | CHT-022 |
| GIF search | 400 ms after typing, 24 results, PG-13, 12 s | CHT-021 |
| Recent GIFs | 24 | CHT-020 |

## Windows and Linux

The chat is the same on both. What differs lies in other documents: how `chats.json` and `gifs/` are sealed and protected
(`storage.md`), the input method that confirms with Enter, the clipboard, and how emoji look (system font). Call and screen
sharing in the header show only where `streams-and-calls.md` says they work.

## Tests

All core tests are event lists with a fake `Now` and `Seed`, a fake relay and a fake disk.

| Test | Proves |
| --- | --- |
| Send "hello" to a fake relay that accepts | CHT-001 line 1: "Sending…" then "Sent", one note |
| Send spaces | CHT-001 line 2 |
| Hidden direction character, family emoji with a line break, 41 line breaks | CHT-002 |
| 3200 letters, 200 family emoji, one letter with 2000 accents | CHT-003 |
| The same note twice; clock a day slow; 50 s ahead; log has no text | CHT-004 |
| Relay delivers 30 notes after a start | CHT-005 line 1, not silenced |
| Offline header | CHT-005 line 2, CHT-030 line 2 |
| No network, then click; kill while posting; click 8 days later | CHT-006 |
| 13 notes in one second; endless flood | CHT-007 |
| 301 messages; 40 of one second; quit at once and restart | CHT-008 |
| Locked file; unknown state; number as text; two damaged files; `null` groups; text not in file | CHT-009 |
| Edit "helo"; edit claimed by another member; no network; 41 line breaks | CHT-010 |
| Two cores with one identity; B off while A writes 50 | CHT-011 |
| Create "Trip" with two friends: colour equals the CHT-012 rule; one unreachable, later reachable; 65th group | CHT-012 |
| Group of 12 against recorded 2.10.1 receiver rules; add two within 5 minutes; list of 16 in shuffled parts; 13th member refused; long names | CHT-013 |
| List from a stranger; from a non-member friend; list missing a member; identity changed | CHT-014 |
| Group of three with one unreachable member, retry; group of 16 with 10 messages a minute | CHT-015 |
| Leave, then an old list; leave offline | CHT-016 |
| Remove a friend; being removed | CHT-017 |
| Double click; two 🔥; no network | CHT-018 |
| 👍 on place 1; *Reset* | CHT-019 |
| GIPHY page link; the four bad received links contact nothing | CHT-020 |
| Fake GIPHY: "cat"; 401 in German; offline | CHT-021 |
| Switch off: no request; window inactive: no frames, no processor time; *Animations* off | CHT-022 |
| Walk vectors GF1 to GF6; 1025 wide; 60 pictures of 1024 × 1024 claiming size 0; cut file; stored file does not start with `GIF8`; old plain files sealed; redirect outside | CHT-023 |
| Drafts per conversation; edit and cancel; paste two lines | CHT-024 |
| 300 messages open at 80; arrival while scrolled up; 200 letters without a space | CHT-025 |
| New message from Ben on top; no friends | CHT-026 |
| Card with *Reply*; click on GIF; click ❤️; pop-outs off | CHT-027 |
| Reaction from friend; to their own message | CHT-028 |
| Count while behind another window | CHT-029 |
| Two friends "Ben" | CHT-030 |
| Same digits as recorded 2.10.1; group in two orders | CHT-031 |
| Two files to Beam; no "+" in a group | CHT-032 |
| *Chats* opens the page | CHT-033 |
| Send later lines (with `transfer.md`'s tests) | CHT-034, CHT-035 |
| 30 messages to a 2.10.1 receiver; 15 to an offline one; waiting not "Sent" and survives restart; 10 after a quiet minute; 10 offline, restart, one more waits | CHT-037 |
| Every note ends in one `Done`; a restart with held notes gets them again | CHT-004, CHT-007, CHT-015 |
| Leave offline with a member who is not a friend, restart, network back | CHT-016 |
| Panel: non-friend dimmed; left friend not offered; member not up to date | CHT-038 |
| *Copy GIF link*; no *Edit* on friend's text; busy clipboard | CHT-039 |
| Accepted, friend offline: only "Sent"; a function 2.10.1 does not know claims nothing | CHT-040 |
| Recorded old files in, file out read by 2.10.1 code in CI; unchanged sealed file stays byte for byte | CHT-041 |

Needs a real system: the 2.10.1 receiver and writer in CI (`architecture.md` 10, local relay), GIF playing cost on both systems,
input method Enter, clipboard busy.

## Not in this document

- Opening, checks of FRD-012, replay ids, inbox position, the relay gatekeeper and its pacing table: `relay.md`.
- Friends, presence, asking whether a friend is back, own computers: `friends.md`.
- Sealing of notes and files, the chats' storage key, the GIF key, safety numbers: `crypto.md`.
- Atomic writes, the layout of `holm3.json`, error lines of parts: `storage.md`.
- Card choice and silence: `notch-cards.md`, `notifications.md`.
- The send later queue and its Beam session: `transfer.md` (open point 4).
- Drafts and view models in detail: `view-models.md`.
- CHT-036: nothing is built.
- Left open: the values marked *proposal*; the texts marked *text wanted* (open point 7); whether a real "Delivered" between new
  Holms comes later (CHT-040, option c).
- How this document was chosen: the merge took the structure with the fewest parts (Book, Outbox, Inbox, Gifs, Page) as its
  base, the complete list of failure cases (table in *When something goes wrong*) and the state table of each piece of data
  (*States of the data*). Settled between the three: the 7-day retry gets a new id (two of three, and the chapter's "new
  message"); a stop during a post shows *try again* (the chapter's acceptance line wins over `architecture.md` 7.7); groups
  live inside the `chat` area (all three); the flood queue holds 300 notes (two of three); a note counts as waited on the
  server from a relay age of 30 s, the same number that marks a friend online. Left out: a separate overlay store beside the
  Book (the side list of B1 does the same with fewer parts), and module file names inside the area (`crates.md` rule 1 is enough).
