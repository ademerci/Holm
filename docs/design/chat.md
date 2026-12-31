# Chat

Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md` (4.2, 7.1, 7.7), `docs/features/chat.md`,
`docs/open-decisions.md` (questions 11, 12 and the CHT table), `formats-notes.md`, `formats-files.md` 6 and 10.2,
`formats-neighbours.md` 8, `formats-relay.md`, `storage.md`, `events-and-effects.md`, `dialler.md`, `crates.md`. Values marked
*proposal* are guesses that the planner or a test confirms. Texts marked *text wanted* have no wording in the chapter yet.

**Open for the planner**

1. **Changes other documents need** so that this one holds: GIF picture hosts get the public-address rule (`dialler.md`);
   `Post` carries the server, and a cut-off leaves waiting messages waiting in every row (`relay.md`); notes of group members
   who are not friends pass the door and are delayed, not dropped, the ask of O4 is not lost to the once-a-minute rule, and
   `FriendRemoved` carries the name (`friends.md`); the chat card is refused while the notch is busy and reports a click on its
   picture (`notch-cards.md`); `Former` and the GIF file effects (`storage.md`); the edit draft stays until the edit closes
   (`view-models.md`); `PickFiles` names the friend (`transfer.md`); the order for a new group and an added member
   (`architecture.md` 7.7); `ChatHeard`, the third member of `WantsToKnow` and the friends snapshot (`friends.md`); chat hears
   `OpenWindow` and the chat page's `PageShown` (`hub.md`); post times in `Unheard` and the effects for plain GIF files
   (`storage.md`); an unreadable message is kept in the set-aside copy only (`formats-files.md` 6.3);
   group notes pass the door while chat has not yet sent `GroupsChanged`, and removing a friend drops only the items of
   `friends.md` itself (`friends.md`, `relay.md`); the `Owed` kind `chat-delete`, and what `Waiting` holds for a group (`storage.md`).
2. **An online friend who never answers.** CHT-037 (acceptance 4) rests on the friend answering the ask of O4. A friend who
   answers nothing is treated as offline: nothing is lost, messages only wait.
3. **Retry after 7 days.** CHT-006 settles it: a chat with one friend gives the message a new id, a group keeps the id and only
   the note to the missing members takes the present time.
4. **Send later.** `docs/design/README.md` gives CHT-034 and CHT-035 to this document; the chapter says they are built once
   with BEA-019, which `transfer.md` owns. This document owns what the chat shows (P7); the queue, its state table and the Beam
   session are `transfer.md`'s.
5. **One receiving rule.** CHT-007 is owned here, FRD-025 by `friends.md`, and the chapter asks for one common rule. This
   document lays down the chat rows of the receiving table in the shared folder `pacing` (*Sender gate*); `friends.md` adds its
   rows to the same table. The sending buckets of *Recipient pace* are not in it: they are code of the `chat` area.
   A note that waited on the server carries `waited` (`relay.md` R5, step I5).
6. **Members who are not friends.** CHT-013 and CHT-037 hold notes back until the receiver "is heard from", and FRD-013 learns
   that by asking, which only friends answer. For a member who is not a friend, any note of theirs that opens and did not wait on the server counts as heard
   from. CHT-013 and CHT-037 need that sentence.
7. **Texts without wording** (rule 5 of `docs/design/README.md`): a message that waits, a group message some members did not
   get, an edit or reaction the friend did not get, the untrusted server reason, the tooltip under "Sent", the 65th group, a
   member not up to date, "you have to be added again", long names in the group form, the 12-member line, one message that
   cannot be read, GIPHY out of reach, *Delete chat…*, the cut-off and box-off lines, too many waiting messages. Each is marked *text wanted* with an
   English proposal; they need entries in `docs/open-decisions.md` and the text catalogue of `widgets-and-text.md`.
8. **Groups of 13 to 16.** New groups take at most 12 (question 12), but a group that already has 13 to 16 members keeps them.
   The panel's header is "{name} ({count})" for them as for every group (CHT-038); only the new-group form shows "/ 12".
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
| Notes that came while the Book was not `Loaded` | Book | a side list of the notes, replayed at `Loaded` | no | yes; the relay delivers them again (step B1) |
| Outbox entries | Outbox | `OutItem { id, kind, to, chat, item, state, tries, since }` | messages: `chats.json` state plus `holm3.json` `Waiting`; all others: `holm3.json` `Owed` | no |
| Pacing counts | Outbox | per receiver and kind | `holm3.json` `Unheard` with the post times (this document); `Pace` and `LastNo` (owned by `relay.md`) | no |
| Group list parts being put together | Inbox | by (sender, group id, version) | no | yes; their tickets are held, so the relay delivers them again |
| Group messages before their list | Inbox | held notes | no | yes; inbox position does not pass them (step I8) |
| Flood queue per sender | Gate (`friends.md`) | held notes | no | yes; inbox position does not pass them |
| Silence per sender | Gate (`friends.md`) | until when, and the step 5 min / 30 min / 24 h | no | yes (CHT-007: "a restart clears it") |
| Names of former friends whose conversation is kept | Book | key → name | `holm3.json` `Former` (step B6) | no |
| GIFs in memory | Gifs | decoded pictures | no | yes; also freed when the Holm window closes |
| GIF files | Gifs | names | `gifs/` sealed (`storage.md` S8) | no |
| `RecentGifs`, `GifSearchKey`, `QuickReactions`, `ChatPopups`, `SendLater`, `AirDrop` (Beam) | Page, Gifs | snapshot of settings | `settings.json` (`storage.md`) | no |
| `GifAutoLoad` | Gifs | yes | `holm3.json` | no |
| Friends snapshot (names, faces, online, cards, blocked keys, own name, key, device id, copies wanted) | Page, Outbox | yes, as `friends.md` last sent it | no (friends' data) | yes |
| Open and wanted conversation, window in front, edit under way, number of parts of the typed text | Page | yes | no | yes |
| Drafts per conversation, scroll place | UI (`view-models.md` D2) | not in the core | no | yes |

**Outbox entry.** `kind` is one of `message`, `edit`, `reaction`, `group-list`, `group-left`, `own-copy`. `to` is a friend's
key, a group member's key, or "own computers". `item` is the message id, or for a group list the group id. The note itself
is never kept: it is built at the moment of sending from what the Book says then (`architecture.md` 7.1). So an edit sent late
carries the newest text, and a group list the newest members. A `group-left` entry is the exception in one point: the group
record is gone, so it also keeps the member's inbox name and server.

**Where the code lives** (`crates.md`): the pure functions (cleaning, splitting, link cleaning, GIF walk, list parts) in
`holm-wire`; the `chats.json` form in `holm-data`; Book, Outbox, Inbox and groups in the `chat` area of `holm-social`; events,
views and cards in the `chat` area of `holm-core`.

**The text of `Item` in `holm3.json`** says everything needed to build the note again:

| `Kind` | `Item` |
| --- | --- |
| `edit`, `reaction` | the message id; `failed:` before it once both tries failed |
| `group-message` | the message id; `failed:` before it from the moment its post starts (removed again on `Later`) |
| `group-list` | the group version; `first:` before it while no list of this group was accepted for this member (a newer item that replaces one keeps it) |
| `group-left` | the group id |
| `chat-delete` | none: a conversation to delete once the Book is `Loaded` (step B6); `To` null, `Chat` the friend's key; never posted |
| `own-copy` | `msg:<id>`, `edit:<id>`, `react:<id>`, `group:<group id>` (new group or added member) or `leave:<group id>`; `Chat` is the conversation |

**Disk mapping of the Outbox** (`architecture.md` 7.7, `storage.md` `holm3.json`):

| Entry | `chats.json` | `holm3.json` |
| --- | --- | --- |
| 1:1 message waiting on this computer | `State` `Failed` | `Waiting` {`Chat`, `Id`} |
| 1:1 message being posted | `State` `Failed` | nothing |
| 1:1 message accepted | `State` `Sent` | nothing |
| 1:1 message refused or timed out | `State` `Failed` | nothing |
| group message, a member still waiting or being posted | `State` `Failed` (CHT-041: it waits) | `Owed` `group-message` per member still to go (`failed:` once posted or cancelled); once one server took it also `Waiting` {`Chat`, `Id`} |
| group message, nobody waiting, at least one server took it | `State` `Sent` | `Owed` `group-message` `failed:` per member not reached |
| group message, nobody waiting, no server took it | `State` `Failed` | `Owed` `group-message` `failed:` per member not reached |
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
| `Posting` | a post is on its way, at most 30 s | "Sending…", bubble paler | `Failed`, id no longer in `Waiting` (`architecture.md` 7.7) |
| `Sent` | the friend's inbox server took it (all members, in a group) | "Sent" with the tooltip of CHT-040, only under the last message | `Sent` |
| `Partly` | group only: some members took it, others not | "Not sent to {n}: {names} · Click to try again" (*text wanted*) | `Sent`; the missing members in `Owed` `group-message` |
| `Failed` | not taken; a click sends it again | "Not sent · Click to try again", red | `Failed` |
| `Blocked` | the inbox server is not trusted (CRY-026); a retry cannot help | "Not sent · {name}'s server isn't trusted" (*proposal*) | `Failed` |

`Sending` is never written by the new Holm (CHT-041): old Holm would show it for ever. A `Sending` read from the file is
`Failed` (CHT-006, CHT-041).

| State \ Event | Enter / *try again* | Turn comes (pace allows) | Post accepted | Post refused or 30 s | Server untrusted | "Too many" from relay (SRV-027) | Holm ends | Holm starts |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| (new) | `Held` | – | – | – | `Blocked` | – | – | – |
| `Held` | stays | `Posting` | cannot happen | cannot happen | `Blocked` | stays | file: `Failed` + `Waiting` (group: see *Group message*) | `Held` |
| `Posting` | ignored | cannot happen | `Sent` (group: `Sent` or `Partly`) | `Failed` (group: `Partly` if any member took it) | cannot happen | `Held`, not a failure | file: `Failed` | `Failed` (`architecture.md` 7.7; group: the group rule over the rebuilt items) |
| `Sent` | not offered | – | – | – | – | – | `Sent` | `Sent` |
| `Partly` | `Held` for the members whose item is `Failed` | – | – | – | – | – | `Sent` + `Owed` | `Partly` (from the items and "taken") |
| `Failed` | `Held` (O5) | – | – | – | – | – | `Failed` | `Failed` (no `Waiting` entry) |
| `Blocked` | stays; the reason shows again | – | – | – | – | – | `Failed` | `Failed`, then `Blocked` at the first try |

A dash means the event cannot reach that state; the state does not change.

*Cancel* (CHT-037; the menu of a `Held` message, P4) acts on that one message only; other pieces of the same text stay and
go. 1:1: the message becomes `Failed` and its id leaves `Waiting`. In a group its held items become `failed:`, so the record of
who is still owed stays; the state then follows the group rule below. A click then sends to exactly those members. Nothing the
user typed is thrown away.

*Group message.* Its one state follows from its members' items; the first line that applies wins: any item held → `Held`
("Waiting to send…"); else any item posting → `Posting`; else any item failed → `Partly` if at least one server took it,
else `Failed`; else `Sent`. A member on an untrusted server counts as a failed item, so a group message is never `Blocked`.
The file holds `Failed` while any item is held or posting, because a waiting message must not look sent to old Holm (CHT-041);
with no such item it holds `Sent` if at least one server took it, else `Failed`. While the file says `Failed` although a server
took it, the id stands in `Waiting` with the group as `Chat`; this entry only records "taken", makes no Outbox entry, and goes
when the file says `Sent`. So "taken" is: the file says `Sent`, or the id is in `Waiting`.

*No longer owed.* When the entry of a `Held` or `Posting` message goes because it is not needed (the friend removed the user,
the member left), the message becomes `Failed` (group: the rule above over the remaining items; none remaining and one took
it: `Sent`).

*Cut off* (`RelayState` `CutOff`, `relay.md` C2): a message sent or retried now is `Failed` at once, and so is a `Posting` one
when its answer comes, whatever the answer. A `Held` message stays `Held` and goes when the state ends.

**Message (received)**, `Mine` false, state `Received`. It has no transitions of its own. Its text changes by an edit (O6, I3),
its reactions by reactions (O6, I3). It goes when the conversation goes (B6) or when it is the oldest of 300 (B2).

#### Owed item (`holm3.json` `Owed`)

The disk form of an Outbox entry that is not a 1:1 message: it is made again from the store at the moment it goes
(`architecture.md` 7.1). Kinds used by chat: `edit`, `reaction`, `group-message`, `group-list`, `group-left`, `own-copy`.
`To` is the recipient key, null for the own computers; `Chat` the conversation or group id; `Item` as in the table above. Its
states are those of the *State table of an Outbox entry*. An item whose `Item` starts with `failed:` is `Failed` after a
restart, every other is `Waiting`: what never left goes by itself (CHT-037), and what failed or was cut off in a group waits for
a click. An `edit` or `reaction` cut off during its post goes again; the receiver ends with the same text either way.

A newer item replaces an older one of the same kind and recipient for the same message (`edit`, `reaction`) or the same group
(`group-list`; CHT-013: "changes made quickly after each other are sent as one list"). Retry times for automatic kinds
(`group-list`, `group-left`, `own-copy`): 1 min, 5 min, 30 min, then every 6 h, and at once when the recipient is heard from
(FRD-013) or the relay connects again (*proposal*). An `own-copy` older than 7 days by `since` (O7) is gone (FRD-020); a `group-list` or
`group-left` has no end and goes when it is delivered.

#### Recipient pace

The new Holm keeps, per recipient inbox, a copy of what an old receiver allows (CHT-037), so that nothing it sends is dropped
there. `holm3.json` `Unheard` stores per inbox and class the count `unheard` and the times of the last posts (at most as many
as the bucket holds, none older than the time that refills the whole bucket, but the newest one always); it is written with the
save of step O2 and after a reset with the next save. The relay's part (`Pace`) is owned by `relay.md`. Four classes per
recipient:

| Class | Notes in it | Bucket: at once, then at most |
| --- | --- | --- |
| `msg` | `chat` (each part, GIFs, retries) | 10, one per 5 s |
| `group` | `group-chat` to this person, all shared groups together | 12, one per 4 s |
| `small` | `react`, `chat-edit`, `group-react`, `group-chat-edit`, `group-leave` together | 15, one per 4 s |
| `list` | `group-invite` parts, all groups together | 2, one per 20 min 2 s |

The refill times are the old receiver's (*Limits*) plus 2 s of reserve, because it counts from arrival (*proposal*, the reserve
of `friends.md` P2). Each post takes a token; the bucket's content at any moment, also right after a start, is what the stored post times leave of it: they are replayed in order over a full bucket. In `Unheard`, `Inbox` is the recipient's inbox name and `Kind` the class name (`msg`, `group`, `small`, `list`).

Per recipient: four token counts with their refill time, `unheard` (notes posted since this recipient was last heard
from) per class, and in memory only `heard_at`, the time of the last sign of life. A friend is **heard** when `friends.md` says so (`FriendHeard`; for chat kinds chat reports the sign of life
to it, step I4); a group member who is not a friend by any note of theirs that opens and is not `waited` (`relay.md` R5; open
point 6). When the newest post to a recipient is more than 7 days old, `unheard` counts as 0: the relay holds no note that long.
This also frees messages to a silent member who is not a friend.

| State \ Event | Note wants to go, bucket has a token, `unheard` below cap | No token | `unheard` reaches the cap of the class | Recipient heard | Own copy of a note to this recipient arrives from my other computer | Holm starts |
| --- | --- | --- | --- | --- | --- | --- |
| `Open` | post, take a token, `unheard` + 1 | wait until the refill time; `Open` | `Waiting` | `unheard` = 0; tokens are not refilled by this | take a token; `unheard` + 1 if the copy's `T` is later than `heard_at`, or there is none | – |
| `Waiting` (cap reached, not heard since) | not possible | not possible | stays | `Open` with tokens = capacity minus `unheard`, at least 0; `unheard` = 0; then one per refill time | as in `Open` | – |
| (start) | – | – | – | – | – | `unheard` from `Unheard`: at the cap `Waiting`, else `Open`; tokens: the smaller of capacity minus `unheard` and what the post times leave |

The cap of `unheard` equals the bucket capacity of the class (10, 12, 15, 2). So an offline friend gets at most 10 messages in
the inbox; the rest wait here until the friend is heard, then go one by one at the refill time, in order. An own copy of a
group note counts for each member.

#### Sender gate (received notes)

There is one gate and one waiting line per sender, and both are `friends.md`'s (steps G1 to G4): a note reaches chat only when
the gate lets it through, so chat keeps no flood line. What chat relies on: the classes of *Recipient pace* with the numbers of
*Limits* as release rates; notes above the rate are delayed in order, at most 300 per sender; three violations in 10 minutes
silence the sender for 5 min, 30 min, then 24 h; a group list counts once however many parts it has (so a list of 16 arrives
at once; the figure 2 per 20 minutes is the sending side, for old receivers); a note with `waited` takes no token; own computers
are exempt; group members who are not friends are delayed like friends, not dropped. A restart clears it (CHT-007).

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
| `Active` | merged (only additions; name and colour only from a higher version) | shown | list version + 1, `Owed` `group-list` to every member | `Left` | `Orphaned` | the person stays a member and still gets my group notes, as a non-friend; while blocked, their messages are hidden and new ones dropped (CHT-017) |
| `Orphaned` | `Active` if the list now holds my new key | shown, read only | not offered | `Left` | stays | stays |
| `Left` | ignored | ignored | – | – | stays | stays |

Per member of an `Active` group, delivery of the newest list is an `Owed` `group-list` item. A member with such an item is
"not up to date" in the members panel (CHT-038).

#### GIF picture

Per GIF link, in memory, at most 24 pictures and 96 MB (CHT-023). When a new one needs room, the one shown longest ago that
is not visible goes (back to `Unknown`); if all are visible, the new one stands as "GIF" until there is room. `Loading` covers
the store read, the fetch, the walk and the decode.

| State \ Event | Shown in chat, list or card | Click | Fetch done and checked | Fetch failed or check refused | Holm window closes |
| --- | --- | --- | --- | --- | --- |
| `Unknown` | `Loading` (the store is read first; if it has none and the switch "Load GIFs by themselves" is off and the message is not mine: `ClickToLoad`, with no request) | – | – | – | stays |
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
| `Searching` | – | `Typing` (old answer ignored by its `OpId`) | – | `Idle` with up to 24 results | own key removed, `NoKey` until a key is saved or Holm starts again; the built-in key is not tried in between | one line and recent GIFs, `Idle` |

A key typed and saved in the form leads from `NoKey` to `Searching`. *Picker opens* is the intent `SearchGifs` with empty words.

## Inputs and outputs

Types of `events-and-effects.md`. `Op` is an `OpId`.

| In | From | Meaning |
| --- | --- | --- |
| fact `Opened(NoteForArea)`: sender, kind, note, `waited`, ticket, relay age, arrival | friends area (fact `NoteForArea`, `relay.md` R6), after the checks, the door and the gate | one note of a chat kind, already opened and checked by `formats-notes.md` 6 |
| `Relay::Posted(op)`, `Relay::Later { op, at }`, `Relay::PostFailed { op, error }` | relay gatekeeper | answers to a post (`relay.md`) |
| fact `RelayState`, `CaughtUp` | relay area | *Cut off* (O2); cards after catching up (P5) |
| `Chat::Timer(key)` | scheduler | `Try(entry)` (30 s per try), `Retry(entry)`, `Pace(receiver)`, `Ask(friend)`, `PartsOld`, `HeldOld`, `GifSearch`, `GifLoad(link)` |
| fact `FriendHeard(key)`, `FriendRemoved(key, by_me, name)`, `FriendBlocked(key)`, `IdentityChanged` | friends area | step O4, B6, B5 |
| fact `FriendsChanged(snapshot)`: per friend key, name, face, status, online, verified date (present only while the mark counts, `friends.md` B5), card (inbox, server, trusted or not), badge; blocked keys; own name, key and device id; `copies_wanted()` | friends area, once when loaded and on every change | views, sending, hidden messages (B6), own copies (O7) |
| facts `OpenWindow(Hub(Chat, target))`, `PageShown(Chat)`, `PageLeft(Chat)` | notch tool, menu, cards; hub | step P6 |
| facts `CardAnswered(kind, id, Button(n) or Picture)`, `CardRefused(kind, id, why: Refusal)`, `CardTimedOut(kind, id)`, `CardDismissed(kind, id)`, `PopoutRefused(kind, why: Refusal)` | notch cards | step P5 |
| fact `HubWindow(Closed, Locked or Open; minimized)` | hub | B2: the lock state; chat does not ask `Window` |
| fact `AnimationsInForce(bool)` | motion | F5 |
| `DiskEvent::Loaded`, `LoadFailed`, `Written`, `SaveFailed` for `Chats` and `Holm3`; `FileChanged(Chats)`; `DiskEvent::PermitChanged(state)`; the settings snapshot (`AirDrop`, `ChatPopups`, `RecentGifs`, `QuickReactions`, `GifSearchKey`) | disk worker | steps B1, B3, O2 |
| `DiskEvent::GifRead { op, bytes or none }`, `DiskEvent::PlainGif { op, found: Option<(name, bytes)> }` | disk worker | steps F2, F4 |
| `Chat::GifFetched { op, link, result }`, `Chat::GifSearched { op, result }` | net worker | steps F2, F6 |
| `Chat::GifDecoded { op, result: picture handles and delays }`, `Chat::GifChecked { op, result }` | job | steps F3, F4 |
| `SafetyNumber(op, text)` | job (`crypto.md` F14) | step P3 |
| `ClipboardWritten(op, Ok(seq) or Busy)` | platform | step P4 |
| fact `SettingsChanged(names, origin)` with `GifAutoLoad` | hub, after *Apply* on the switch (`hub.md`) | the new value is read from `holm3.json`'s copy in memory; step F2 |
| `Ending` | program | B3; posts under way are cancelled |
| intents `Chat::Send { chat, text }`, `Edit { chat, id, text }`, `BeginEdit { chat, id }`, `CancelEdit`, `React { chat, id, emoji or none }`, `Retry { chat, id }`, `CancelWaiting { chat, id }`, `Open { chat }`, `Front(bool)`, `ShowEarlier { chat }`, `Draft { chat, text }`, `NewGroup { name, members }`, `AddMember { group, key }`, `Leave { group }`, `DeleteConversation { chat }`, `ShowSafety { chat }`, `CopySafety`, `CopyMessage { chat, id }`, `LoadGif { link }`, `SearchGifs { words }`, `Search { text }`, `SetGifKey { key }`, `SetQuickReaction { place, emoji }`, `ResetQuickReactions` | UI | steps B6, P1 to P7 |

A `chat` id in intents, views and `OpenWindow` is the conversation key of `chats.json` (the friend's key, or `group:` and the group id).
`Front(bool)` is sent by the UI whenever the chat page starts or stops being visible in the active Holm window. Whether that window is
locked comes from the fact `HubWindow`.
`Draft` is sent on each change of the message box (`view-models.md` D2): chat keeps no text, it only counts the parts. While `editing` is set it carries the edit text: chat sets no `parts` and no
`Full`, and puts "Too long" in the line of `editing` when the text is over the limits of O6 (as 2.10.1 shows it while typing).
`Search` is sent on each change of the search field of the conversation list: chat keeps the text, filters `rows` by name
with it and reports it as `search`; `known` stays unfiltered. At `PageLeft(Chat)` the search text is cleared, so a page
built anew shows the whole list and an empty field (HUB-004).
`Relay::Post`, `Posted`, `Later` and `PostFailed` here and in the steps are the facts `SendNote` and `PostAnswer` of `relay.md`.
*Mark verified* is `friends.md`'s intent (B5); *Try again* and *Start fresh...* for the file are `storage.md`'s; the "+" button
sends `transfer.md`'s `PickFiles(friend)` (P6).

| Out | To | Meaning |
| --- | --- | --- |
| `Relay::Ask`, then `Post { op, base, topic, note, live: false, class, friend_on_relay }` | relay area; chat builds and seals the note itself (`relay.md` P1) | one note leaves; `base` is the server that `friends.md` S2 allows; `friend_on_relay` is set when the receiver is a friend whose card is on the relay (`relay.md`) |
| `Relay::Done(ticket)`, `Relay::Hold(ticket)`, `Relay::Drop(ticket)` | relay area | step I9 |
| `Disk::Save(Chats)`, `Disk::Save(Holm3)`, `Disk::SaveTogether`, `Disk::SetAside(Chats)` | disk | step B3 |
| `Disk::Save(Settings, change)` with `RecentGifs`, `QuickReactions` or `GifSearchKey` (`storage.md` S4) | disk | steps F1, F6, P4 |
| `Disk::ReadGif { op, link }`, `Disk::WriteGif { link, bytes }` | disk | steps F2, F4 |
| `Disk::NextPlainGif { op, after }`, `Disk::SealGif { name, bytes }`, `Disk::DeleteGif { name }` | disk | step F4, old plain files |
| `Chat::FetchGif { op, link }`, `Chat::SearchGifs { op, words, key }` | net, through the dialler | steps F2, F6 |
| `Chat::Decode { op, bytes, first_only }`, `Chat::CheckGif { op, bytes }`, the safety number job | job | steps F3, F4, P3 |
| fact `MessageCounted`, `ChatHeard(key)`, `WantsToKnow(friend, waiting, after_run)`, `ChatUnread(sum)` | achievements, friends, hub | steps O1, I4, O4, B2 |
| fact `SendFailed(key)`; `DeviceSendFailed(id)` for an own computer | friends area | a post ended `PostFailed` (not `Later`); `friends.md` O4 marks the friend offline, V4 the own computer |
| fact `GroupsChanged(membership)`: per group id, members, left | friends area | once the chats are loaded and on every change; `friends.md` passes it to the door (`relay.md` R6) |
| fact `OpenWindow(Hub(Chat, target))` | hub | step P6, *Reply* and the picture of a card |
| facts `Card(Request)` of kind `Message`, `CardDone(Message, id)`, `Popout(Request)` of the kinds `ChatLine`, `ChatReaction`, `ChatReacted`, `ChatAdded` (all *Friends' chat* in the silence table) | notch cards | step P5 |
| `WriteClipboard(op, content, None)` | platform | step P4 |
| the chat view | UI | below |

**The view** (`view-models.md`, view rules): `rows` (chat id, face, name, group badge, online dot, last text, time, unread),
`search`, `known` (the id of every row the list has with an empty search field: friends, groups and
kept conversations, with or without messages), `loaded`, `taken: u32` for the new-group
form (`view-models.md` D2.4, D2.5); `open`: header, `box` (`On`, `Full` with its line, or `Off` with its line), `parts` (from 2 on), `editing` (message id and refusal line),
`messages` (id, mine, sender name and face, text or GIF handle, full time, time line, state line, reactions with names,
`can_edit`, `can_react`, `can_cancel`), `has_earlier`; the picker (quick reactions, recent and found GIFs, key form); the members panel; the
safety number window.

## Steps

### Book

**B1. Reading.** The Book asks for `chats.json` after `settings.json` (`storage.md` S3, step 10). The file is read by
`formats-files.md` 6.3. Missing or `null` lists count as empty. States are taken in any case and as numbers 0 to 3. Any other
number is a message that cannot be understood (`formats-files.md` 6.3). A message
that cannot be understood alone is left out of the Book, and the part is marked so that the original file is copied aside
before the first write (`storage.md` S6). The message is kept in that copy only: a later save writes only what old Holm
understands (CHT-041), because one unknown state would make old Holm drop the whole history. A damaged file leaves the Book
`Bad` until the set-aside copy is made (the chat area sends `Disk::SetAside(Chats)` once the permit is `Open`, `storage.md`
S6 rule 4); then it is `Loaded` and empty. A busy file leaves it `Busy`; nothing is written over a file without a copy. A sealed file without the identity leaves it `Waiting`; notes that
come meanwhile go to the side list. The Book counts as `Loaded` only when `holm3.json` is read too (a damaged one reads as
empty, `storage.md`). A message that cannot be understood is told once: *text wanted* "One message couldn't be read. The
original file is kept."

At `Loaded`, in this order: `chat-delete` items are carried out (B6), the Outbox is rebuilt from the Book and `holm3.json`, `GroupsChanged` is sent, then the side list is replayed, each note
through I3 to I8 in arrival order, without card and flood count; so a repeat changes nothing, unread counts are added, a
group in `LeftGroups` stays left, and an edit, reaction, list or leaving finds its target. Rebuilding: a `Waiting` id of a 1:1 chat whose message is `Failed` becomes a waiting entry again (of a group it only says "taken"); an id whose message is not `Failed` is dropped; every `Owed` entry becomes
an entry again (`failed:` ones as `Failed`); a group that has a `group-left` entry is removed and its id put in `LeftGroups`
(a stop inside step G5). Then an `Owed` item of another kind whose group is not in the Book is dropped, except `own-copy`
`leave:`. A message whose state is `Sending` (left by old Holm or cut off) becomes `Failed` in memory.
An own group message that is `Failed` and has no `group-message` item (taken over from old Holm, or `holm3.json` lost) gets
none; step O5 makes them at the click.

**B2. Placing a message.** A message is added to its conversation unless one with the same id, compared letter for letter,
is there already. It is placed by its shown time; messages of the same second keep the order of arrival. If the conversation
has 300 messages, the oldest goes first, then the new one is placed, wherever it falls. The unread count rises by one unless
the message is mine, or that conversation is open, `Front` is true and the window is not `Locked` (`HubWindow`; CHT-029).
The oldest that goes is never an own `Held` or `Posting` message: the next oldest goes instead. At most 250 messages of one
conversation may wait (*proposal*): when the waiting ones and the typed parts would be more, `box` is `Full` with *text
wanted* "Too many messages are still waiting.", and the text stays in the box. `Front(true)`, like `Open`, clears the count of
the open conversation.

**B3. Saving.** Any change marks `Chats` as changed. The Book hands a copy to the disk 0.75 s after the last change but never later than 1 s after the first unsaved one (CHT-008), and at once
after a message is sent or retried (O2), after leaving a group, removing a friend or deleting a chat, and at `Ending`. The JSON
is that of `formats-files.md` 6.2 (default encoder, nulls written, the four state names only, lists never `null`, `MyReaction`
and `GroupReactions` both written for own group reactions, at most 300 messages per conversation, 64 groups, 500 left groups),
sealed with the storage key in a job (`crypto.md` F9), then written by the disk thread. A plain file of an older version marks `Chats` as changed once the start has
succeeded and the key is there, so it is sealed without waiting for a message. Nothing is written while the part is not
`Loaded`; `Absent` (no file yet) counts as loaded. `holm3.json` is saved after the `chats.json` it depends on, and the relay
area moves the inbox position only after `Written(Chats)` (`architecture.md` 4.2, step 6, and 7.7). Three changes go the other
way round, `holm3.json` first (`Disk::SaveTogether`): leaving a group (G5), a new group (G1) and an added member (G4), so that
a stop in between cannot leave members whom nobody will tell (step B1 finishes what a stop cut in two).

While the Book is `Busy`, `Bad` or `Waiting`, the box is off. Arriving notes go to the side list; its 1:1 messages show in
the page, count as unread and raise cards as usual (group messages show after the replay).
Until the first `GroupsChanged` the door does not know the groups, so it lets every group note through, without a violation; chat
checks the sender against the Book at the replay (I3) and answers `Drop` to a stranger who is no member (I9). The side list holds at most 500
notes (*proposal*); a further one is held (I9) but not kept, and comes again from the relay after the next start.

*Read again* (`storage.md`, after another program wrote the file): the file's content is the base. The Book remembers which
message ids, conversation counts, groups and left ids changed or went since the last `Written`, and applies only those again:
such a message is taken as it is in memory (added if the file lacks it), a deleted message or conversation is removed again, a
changed unread count and a changed group record are taken from memory (its members are those of both), left ids are both lists
together, and a left group's record goes. Everything else is the file's. Then B2's limit of 300 applies.

**B4. After a restart.** No message stays "Sending…". Waiting messages go on by themselves (O3). Failed ones wait for a click.

**B5. Identity change.** On `IdentityChanged` the Book is sealed again under the new key; the old file is kept until the new
one has been read back (`architecture.md` 7.7). Each group whose member list holds the old key but not the new one gets the
line *text wanted*: "You have a new identity. A member has to add you to this group again." Sending in such a group is off.
A list that adds the new key turns it on again.
If the Book was `Waiting` when `IdentityChanged` came and the following load of `chats.json` answers `Failed(Damaged)`, the
chat area sends `Disk::SetAside(Chats)` itself (`crypto.md` A.7 step 4): the replacement the user chose covers it. The
waiting messages are merged into the empty history.

**B6. Removing, blocking, being removed.** *Remove friend…* and *Block friend…* delete the conversation with that friend at
once and save at once; groups stay, and a blocked person's messages in groups are no longer shown. The views leave them out
(bubbles, last text and time, card) by the blocked keys of the friends snapshot, also after a restart; the stored messages and
the unread count stay as they are, so unblocking shows them again and opening the group clears the count. `FriendRemoved(key, by_me:
false, name)` keeps the conversation: the name goes into `holm3.json` `Former`, it stays in the list with initials, it can be
read, the box is off, and a right-click on it in the list offers *Delete chat…* (*text wanted*), which asks once, then sends
`DeleteConversation`: the conversation, its count and its `Former` entry go, saved at once. A kept conversation whose name is
lost shows the first 8 characters of the key and "…". Adding the person again removes the `Former` entry.

Until the first `FriendsChanged` the view shows no conversation and `loaded` is false, so nobody is taken for a former friend
and no blocked person's message shows. From then on the box is off, with *Delete chat…*, for every 1:1 conversation whose key is not in the friends snapshot, however the friend
went (also by the account merge, `friends.md` B1). The name of a friend with a conversation who leaves the snapshot goes into
`Former`; `DeleteConversation` or a removal by the user takes it out again.

While the Book is not `Loaded`, a removal or block by the user writes a `chat-delete` item to `holm3.json` at once and drops
that sender's notes from the side list (`Done`); the conversation is deleted at `Loaded`, also after a restart. *Delete chat…*
and *Leave group…* are offered only while the Book is `Loaded`. Only the 1:1 entries of a removed or blocked friend are not needed any
more; their entries for groups stay.

### Outbox

**O1. Send.** Intent `Chat::Send { chat, text }` (the UI sends it only while `box` is `On`, so a draft is never cleared for a
refused send):

1. If the Book is not `Loaded`, nothing happens: the box is off with its line (P2). If Beam went off between
   the view and the key press (the Book is loaded), steps 2 to 5 run, but each piece is added in state `Failed` ("Not sent ·
   Click to try again") and saved, with no Outbox entry, so nothing typed is lost (the UI clears the draft when it sends,
   `view-models.md` D2.3). The same holds when the box has become `Off` for this conversation for any other reason (the friend
   is gone, the group's new identity line): the pieces are added in state `Failed`, so nothing typed is lost. A `Send` that
   arrives when the waiting limit of B2 would make the box `Full` is handled like any other: the limit is soft by the parts of
   one text.
2. Clean the text by the message rule of `formats-notes.md` 4.2. Empty after cleaning: nothing happens.
3. If the text, trimmed, is a GIF link or a GIPHY page link that F1 turns into one, it becomes one GIF message.
4. Otherwise split it: a piece takes whole grapheme clusters until the next would pass 1500 bytes or the 41st line break. If the
   piece has fewer than 40 line breaks and its last blank (any Unicode white space, a line break included) ends past half of the
   piece's length in UTF-16 units, the cut is after that blank; a piece with 40 line breaks is cut right before what did not
   fit. Each piece and the rest are trimmed; empty pieces are dropped. All pieces of one text get the same time. A single
   cluster longer than 1500 bytes is cut after at most 500 UTF-16 units, never inside a surrogate pair. While typing,
   the box shows "{n} messages" from 2 on, by the same function.
5. Each piece becomes a message with a fresh id (32 lower-case hex digits, drawn from the random generator that `Seed` feeds,
   *proposal*), `Mine`, the present time, state `Held`. Each counts once for the achievements (`MessageCounted`).
6. Add them to the Book in order, save it at once, and make one Outbox entry per piece and receiver (one for a friend; one
   per other member for a group, O8) and one `own-copy` item per piece (O7).

**O2. One try.** When a message entry's turn comes (O3): first the server check of `friends.md` S2 on the receiver's card (an untrusted server makes it `Blocked` and nothing is posted (a group member's item gets `failed:` and counts as failed, so it waits for a click); an inbox name that S2 refuses makes it `Failed` with the line
"{name} must send you a new code.", kept in memory only: after a restart the bubble says "Not sent" until a click finds it again). The card is the friend's; for a group member who is not a friend it is the inbox and
server of the member entry in the group. Then it is marked as under way (1:1: its id leaves `Waiting`, if it was there; group: its `Item` gets `failed:`)
and `unheard` is counted. The post starts only when the disk has answered for a `chats.json` that holds the message and, if
this step changed `Waiting` or `Owed`, for that `holm3.json`. A failed save (`SaveFailed`) does not stop the post; the worst
case then is that the message goes once more after a restart, under the same id, or is missing from the history. Entries
released together share one save. Other kinds do not wait for the disk; they pass the same server check and the same pacing
(O3). For one receiver only one post runs at
a time. The Outbox builds the note, sends `Post` and arms `Try(entry)` for 30 s. The note's `T` is the message time. A message
whose time is more than 604,800 s past goes with the present time (CHT-006, open point 3): in a chat with one friend as a new
message with a fresh id, also in the Book, moved to the end of its conversation, and every entry, `Waiting` id and `Owed` item
of the old id takes the new one; in a group under its old id, only the note's `T` being new.
Every other waiting piece of the same text (same receiver, same time) gets the same new time (and, in a chat with one friend,
its own new id) at that moment, so the pieces stay one text.
`Posted` sets `Sent`. "Sent" means only that the friend's inbox server took the message; its tooltip says so (*text wanted*:
"Taken by {name}'s inbox server. Holm can't tell whether it was read.", in a group "Taken by every member's inbox server. Holm can't tell whether it was read."). There is no state "delivered" or "read", for any
friend, and no line says that an edit, a reaction, a list or any other new function arrived or worked on the other side
(CHT-040). `Later` is no failure: the entry waits again, its token and its `unheard` count are given back, the id returns to
`Waiting` (group: `failed:` goes), and it asks again at `at` (SRV-027). A `Posted` that arrives after the 30 s timer, for the entry's last post while the message is still `Failed`, sets `Sent` (in a
group that member is delivered); this happens when the post was repeated on ntfy.sh (`relay.md` O3), which can take 40 s.
Any `PostFailed`, and the 30 s timer, set "Not sent · Click to try again", and every later waiting piece of the same text (same receiver, same time) becomes
`Failed` with it. Holm never tries a message again by itself after a failure.

*Cut off.* While `RelayState` is `CutOff` no chat note is posted (`relay.md` C2, P5). A message sent or retried then, and one
under way when its answer comes, becomes `Failed` with *text wanted* "The relay isn't letting messages from this network
through." Messages that were already waiting stay waiting and visible; they and the other owed items go when the state ends.
An edit, reaction, list, leaving or own copy under way when its answer comes is not `Gone`, whatever the answer: it is
`Waiting` again with its tries unchanged. A stopped relay (`Stopped`) answers with `PostFailed`, handled as any other.
`Locked` changes nothing here; while `Off` nothing is posted and entries wait.

**O3. Pacing.** An entry leaves only when both counts allow it, checked in this order:

1. the old receiver's allowance for this receiver and kind (table in *Limits*), counted over everything sent to that person from
   any of the user's computers that this computer knows of;
2. `pacing::ask(to, class)` (`relay.md` P2; `Relay::Ask` above), which checks the pacing table's receiver rows and, for class
   `chat`, only records. The relay's own limits are not asked beforehand: the gatekeeper answers the post with `Later { at }`
   without sending (`relay.md` G2), and the entry waits until `at`.

Entries of one receiver **and one pace class** leave in the order they were made, so the parts of a split text arrive in order;
an entry that waits holds no other class back (a group list that waits 20 minutes delays no message, except as O8 says for a
new member). An edit or reaction for a message that still waits for this receiver waits behind it. While a message entry waits, its bubble says *text wanted*: "Waiting to send…". A waiting edit or reaction shows no line; the
bubble keeps the state of its message. Pacing arms one `Pace(receiver)` timer at the earliest moment a waiting entry
may leave. The two parts of a group list leave only when the class has room for both, one after the other, because an old
receiver forgets a first part after 10 minutes. No list made here has more than two parts. The two parts are one entry with
one try per post: if either fails or is told "later", the entry waits or retries as a whole and both parts go again, under the
same version (a token is given back only for a part that was told "later").

**O4. A receiver who is not heard from.** A receiver is *not heard from* if nothing came from them since the last note this
computer sent them. Then at most 10 messages, 12 group messages, 15 reactions, edits and leavings, and 2 parts of group lists
may stand in their inbox; further entries wait on this computer. On `FriendHeard`, the count starts again from what the
allowance says (the waiting notes used it up: so after 10 messages the next go one at a time). Holm finds out that a friend is
back only by asking (FRD-013), through the fact `WantsToKnow(friend, waiting, after_run)` to `friends.md`, which asks
(`after_run` marks the ask 12 s after a run, which the once-a-minute rule does not hold back):

- `waiting: false`, one ask: when an entry is made for a friend whose `unheard` is above 0; and 12 s after the last post of a
  run to a friend (nothing more due), if nothing was heard since (`Ask(friend)`; 12 s because the friend answers at most once in
  10 s). So an online friend resets the count soon after a burst, and a minute later none of 10 new messages waits (CHT-037).
- `waiting: true`: each time a friend goes from no entry held *by the cap* to at least one, and after a start for each friend
  in that position. An entry that waits only for a token or for `Later` is not held by the cap. `friends.md` then asks every 15 minutes for the first 2 hours, then every hour, and when the relay connects
  again (CHT-035, CHT-037).
- `waiting: false`: when no entry is held by the cap any more (so at once when the friend is heard, even if entries still wait
  for tokens); this ends the repeated asking. The next time the cap holds an entry, `waiting: true` is sent anew.

**O5. Try again and cancel.** A click on a failed message makes it, and every failed message after it with the same time (the
rest of a split text), a waiting entry again, with the same id within 7 days (else O2); the receiver shows it once even if the
first try had arrived (CHT-006). In a group only the members still owed get it (O8). A failed group message with no item at all (step B1) is owed to every current
other member; whoever has it already shows it once, by its id. Each click also makes the message's `own-copy` item anew, if
copies are wanted, with `since` now, under the id the message has then. "The same time" means the failed own messages directly after it that have
its time; two texts sent within one second are retried together. Cancelling: *State*, under the message table.

`Retry { chat, id }` tries again everything of that message that is `Failed`: the message, its edit and its reaction. The
bubble shows one such line at a time: the message's, else the edit's, else the reaction's.

**O6. Edits and reactions.** Applied in the Book at once. One entry per receiver and one own copy. An edit is never split; over 1500
bytes the box says "Too long" and over 40 line breaks the box shows the same "Too long", and the text stays in the box. Saving the same text changes
nothing. An edit that is empty after cleaning does nothing and the edit stays open; one that is a GIF link stays a text.
*Edit* is offered (`can_edit`) on an own message that is no GIF and that at least one server took. *React…* (`can_react`) is offered on every message, as
2.10.1 does; a reaction to a message that still waits goes after it (O3). *Cancel sending* (`can_cancel`) is offered on an own
message with at least one held item.
While the box is `Off`, no *Edit*, *React…*, double click, pill click or click on "Not sent" is offered or acts (*proposal*). An entry gets up to two tries (counted per run: one cut off by the end of Holm
starts again at none); after the second failure the message shows *text wanted*: "{name} still has the old
text · Try again" (edit) or "Reaction not delivered · Try again" (reaction). After a restart such an entry waits for the click.
A newer edit or reaction for the same message and receiver replaces an older entry. In a group the message shows the line while
any member's entry is `Failed` ("{names} still have the old text · Try again", *text wanted*), and a click retries all of them.

**O7. Own copies.** When copies are wanted (`friends.md` V5; in the friends snapshot), every message, GIF, reaction, edit, new group, added member and
leaving done here has one `own-copy` item to the user's own inbox, built as an echo (`formats-notes.md` 5, item 9). A copy of a message whose
time is more than 604,800 s past goes with the present time, as in O2. The item of
a message or GIF is made with the message but goes only once the message is `Sent` or `Partly` (a failed message is not carried
over, CHT-011), and the other computer shows it as mine and `Sent`. It is tried again by itself: after 1, 5 and 30 minutes,
then every 6 hours, and at once after the relay is reachable again (*proposal*), also after a restart, until 7 days have passed since `since`. `since` is the time the item was made; for the copy of a message
or GIF it is set again (and saved in `Owed`) when a server first takes the message, and before that the copy has no age. So a
message that waited for weeks is still copied. Own copies take no recipient bucket; only the relay windows count for them.

**O8. Group messages.** One entry per other member, also for members who are not friends. A member for whom the first list of
this group (`first:`) has not been accepted gets no group message before it; a later list that still waits holds nothing back.
The bubble shows the group message's state (*State*): "Waiting to send…" or "Sending…" while any member is held or posting,
then "Sent", "Not sent · Click to try again" (none took it) or *text wanted* "Not sent to {n}: {names} · Click to try again"
(`Partly`). In a group in which nobody else is left, the box is off. A member on an untrusted server is named like any other.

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

**G4. Add a member.** "+ {name}" in the members panel adds a friend at once. It is offered only while the group has fewer than 12 members and the list with that friend still fits two parts. The version rises by one. Every member is owed the newest list.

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
| `group-chat` | a member of a known group, or own | step I4 in that group; stored with `SenderKey` and `SenderName` (my name for a friend, else the member entry's, else the note's `F`); the name above the bubble is looked up in the same order when shown; own: as mine with my key and no `SenderName`, as every own group message; not unread |
| `group-chat` for a group neither known nor left | anyone not blocked, friend or not | step I8 |
| `group-react`, `group-chat-edit` | a member, or own | as `react` and `chat-edit` in that group; at most 16 reactions per message |
| `group-leave` | a member, or own | the member moves from `Members` to `Gone` (as 2.10.1): no more notes to them, not counted in {n}, not in the panel or the safety number, their items go; from own: the group is left here as in G5, without telling anyone |

A *stranger* is a sender who is no friend, no own computer and no member of the group the note names. Anything else from a
stranger is dropped. Ids are kept letter for letter as they came.

**I4. Time and presence.** The shown time is `T`, held between arrival minus 600 s and arrival; an own copy takes the smaller of
`T` and arrival. A negative relay age counts as 0. A `chat`, `react`, `chat-edit` or group note of a friend whose relay age is at most 30 s (so not `waited`) is a sign of life: chat sends `ChatHeard(key)`, and `friends.md` marks the friend online and answers with `FriendHeard(key)`
(CHT-004; `friends.md` O1). The log
says only that a message came. Then B2.

**I5. Catching up.** After a start or a reconnection, everything the relay delivers is taken, in its order, and none of it counts
for the flood queue. A note that waited is one the relay area marked `waited` (relay age over 30 s, `relay.md` R5).

**I6. Flood queue.** `friends.md` G1 to G4 (*Sender gate*): per sender, for live notes, the allowance of the old receiver (table
in *Limits*) decides what is handed to chat at once; the rest waits in that sender's line, at most 300 notes, and comes as the
allowance comes back, in order. Own computers are exempt.

**I7. Group lists.** Parts are put together by sender, group id and version, in any order; a complete list is acted on. An unfinished list
is forgotten, with all its parts, 10 minutes after its first part arrived here (how parts are put together:
`formats-notes.md` 6.7); at most 4 unfinished lists per sender and 32 in all (the oldest goes). Then, in this order:

1. a list in which I or the sender is missing: ignored;
2. a group id in `LeftGroups`: ignored;
3. a new group: only from a friend or an own computer, and only if fewer than 64 groups exist; otherwise *text wanted* "{name}
   added you to a group, but you have 64 groups.";
4. a known group: only from a member or an own computer; a version more than 100 above the known one is ignored;
5. members are added, never removed; a member in `Gone` is not added; new members are added in list order until the group has
   16, the rest are ignored; an entry already in the group is kept as it is, whatever the list says; in a list that is accepted
   (a new group, a higher version or a new member), every entry of a friend of mine, old or new, is replaced by name, inbox name
   and server from my friends list, and a new entry of anyone else is stored as the list has it;
6. name and colour follow the higher version; the version becomes the higher one.

A new group from a friend shows "Added to group “{name}”" over "{n} members · End-to-end encrypted" for 5 s (`ChatAdded`), if
*Chat pop-outs* is on and it did not come from an own computer. The 64-groups line of rule 3 is the same pop-out.

**I8. A message before its list.** A `group-chat` for a group not known yet is held, at most 10 minutes and at most 64 notes in all
(*proposal*; a 65th drops the oldest). When its list is acted on, it goes through I3 again, sender check included, and is shown. After 10 minutes it is dropped.

**I9. The ticket.** Every note chat gets ends in exactly one `Relay::Done(ticket)`, at once or after `Hold(ticket)`:

| Note | Answer |
| --- | --- |
| changes the Book | `Done` after `Written(Chats)` |
| changes nothing (repeat, unknown id, ignored list), from a friend, own computer or group member | `Done` at once |
| ignored or refused, from a stranger | `Drop` at once: no id is added and nothing is written (FRD-012; `friends.md` D5) |
| a list part of an unfinished list, a group message before its list | `Hold`; `Done` when what it caused is written; if it expires or is pushed out, `Done`, or `Drop` from a sender who is no friend or own computer |
| goes to the side list because the Book is not `Loaded` | `Hold`; `Done` after the merged Book is written |

The inbox position passes no held note, so after a stop the relay delivers it again.

### Gifs

**F1. Links.** A link travels and is used only in the clean form of `formats-neighbours.md` 8.1. A pasted GIPHY page becomes
its picture link. Every other text, and a link of another server, `http`, a port, a user name or an address made of numbers,
goes as plain text. A received GIF that fails the check shows as plain text and is never loaded. The last 24 GIFs sent and
received are `RecentGifs`: only links that pass, the newest first, a link already there moves to the front.

**F2. When to load.** A GIF shown in the chat, the list or the card is loaded if it is in the store (`ReadGif`), or if
`GifAutoLoad` is on. The switch governs received messages only: a GIF in my own message loads always (CHT-022: "a received
GIF"). Off: it shows "GIF" and "Click to load"; in the list and the card only "GIF". `LoadGif` loads one. In the list the GIF
is a 24 by 16 still first picture before "You: GIF", "GIF" or "{name}: GIF". A card whose GIF becomes `Ready` is sent again with
the same `id`. Loading is
`FetchGif` through the dialler: at most 3 redirects, each passing 8.1 again, private and local network addresses refused on the
first request and after every redirect (CHT-023; the rule of `dialler.md` for these hosts), 25 s in all, and 10 s without a
byte ends it too (*proposal*). Failure shows "GIF unavailable".

**F3. Walk and decode.** The bytes go through the walk of `formats-neighbours.md` 8.2 before any decoder: at most 10 MiB, sides at
most 1024, at most 1000 pictures and 40,000,000 pixels of work; a damaged end keeps the good pictures before it. Only what passed
goes to the decoder, in a job, with the memory limits of *Limits*. The job decodes one picture after the other on one canvas and
keeps each at the shown size (220 logical pixels times the screen scale, at most 440 wide, *proposal*). When the kept pictures
would pass 16 MB, every second one is dropped and its delay added to the one before, so a long GIF loses pictures but keeps its
length (CHT-022).

**F4. The store.** With an identity, a GIF that passed is written to `gifs/` sealed (`storage.md` S8, `HMG1`), named by
`formats-files.md` 10.2; the newest 150 are kept. Without the key nothing is stored. A file that does not open is deleted and
the GIF loaded again. Plain files of old Holm are checked and sealed in place one after the other, once the write permit is
open and the key is there, all 150 within a minute: `NextPlainGif` gives the next file not starting with `HMG1`, `CheckGif`
walks it in a job, then `SealGif` or, if it is not a good GIF, `DeleteGif`, then the next one is asked for. Files stay when a conversation is deleted.

**F5. Playing.** A GIF moves only while it is visible, the Holm window is active and `AnimationsInForce` is true; otherwise the first
picture stands and no frame timer runs. At most 25 pictures a second; a delay of 10 ms or less counts as 100 ms; pictures are skipped, never the length.
GIFs are 220 wide. Closing the Holm window frees all decoded GIFs.

**F6. Picker.** *RECENT* and *TRENDING*; typing searches 400 ms after the last key: up to 24 results, PG-13, by
`formats-neighbours.md` 8.3. The user's key comes before the built-in one, which is the
constant `option_env!("GIPHY_API_KEY")` in the chat area (empty or unset: the build has none; tests set it in the area's state);
`SearchGifs` carries the key to use. Without a key the picker asks for a free key and shows
the recent GIFs. A click on a GIF sends `Chat::Send` with its link. Answer 401 or 403: the user's key is removed and the key form shows, whatever the language; with the built-in key there is nothing to remove, the form shows all the same (*GIF search*). Offline, no answer
in 12 s, or another error: one line (*text wanted* "Holm can't reach GIPHY.") and the recent GIFs. A 2xx body that is not JSON is no error: an
empty result and no line (`formats-neighbours.md` 8.3). "Powered by GIPHY" stands
below. A preview moves only under the mouse. Previews and the recent GIFs of the picker are fetched and walked as in F2 and F3
whatever `GifAutoLoad` says; only the first picture is decoded (`first_only`), all pictures only for the one under the mouse.
Previews are not written to `gifs/` and do not count among the 24 pictures in memory (*GIF picture*); they are freed when the
picker closes. A recent GIF that is in the store is read from there.

### Page

**P1. List and conversation.** The list holds friends, groups and kept conversations of former friends (B6), newest first, then by name (conversations without a message come last, by name), with the last text ("You: …"), time
(today the time, last 7 days the weekday, else the date) and unread count up to "99+". Search by name (`Search`); nothing found: "No chat
called …". Without friends and groups: "No friends yet", "Send a friend your invite code, or type in theirs. Then chat here." and *Add a friend*. The page opens on the asked conversation, else the one
with most unread, else the newest. Opening a conversation clears its count. The conversation opens scrolled to the end and shows
the newest 80; "Show earlier
messages" adds 160 and keeps the place; opening another conversation starts at 80 again. Bubbles of one side within 3 minutes join; a time line after 15 minutes and on a new day.
One to three emoji alone are big: the trimmed text is at most
40 UTF-16 units, has 1 to 3 grapheme clusters not counting blanks, and each passes the one-emoji rule of `formats-notes.md` 6.5
and starts with a surrogate pair or a character from U+2190 on. Text can be selected; the tooltip of a bubble
has the full time. In the list a conversation without messages shows "Active now", "Say hi 👋" or the number of members; a group
face has the small people badge, an online friend a green dot; if the last friend goes, the page changes to "No friends yet". A bubble is at most 380 px wide; its text wraps, and a word or link that is too long breaks
inside. A new message scrolls only if the view was at the end. "Sent"
stands only under the last message of the conversation, if it is mine. An empty chat says "Messages are sealed so only the two
of you can read them." and offers "Say hi 👋", which sends 👋; an empty group says "End-to-end encrypted group · {n} members".

**P2. Message box.** "Message…", grows to 120 px. Enter sends, Shift+Enter breaks the line, Enter that confirms an input method
does not send, Esc ends an edit. *Edit* sends `BeginEdit`, which sets the view's `editing`; the
view's `editing` ends on `CancelEdit` (Esc or the cross), on an `Edit` that is accepted or changes nothing, on opening another
conversation, and when the message or conversation goes. The cursor is in the box when a chat opens. Pasted text keeps its line breaks. Each
conversation keeps its own draft; an edit sets the draft aside and brings it back. The edit draft is dropped only when the view's
`editing` ends, so a refused edit keeps its text.

The lines of a box that is `Off` (all *text wanted*): Beam off, "Turn on Beam to send messages"; a former friend, "You're no
longer friends."; a group in which nobody else is left, "Nobody else is left in this group."; a changed identity, the line of
B5; the Book `Bad`, the chats line of `storage.md` S6; the Book `Busy`, `Waiting` or not yet read, "Your chats aren't open yet."

**P3. Header, number, members.** As CHT-030, CHT-031 and CHT-038. An offline friend's header says "Offline · messages wait 7
days" (CHT-005). Two friends of one name: "Duplicate name — check safety number".
The safety number comes from `crypto.md` (CRY-019, CRY-020): the window shows 60 digits in two lines of six groups of five,
the same on both sides; *Copy* copies them; *Mark verified* only with one friend. A group has one number over its member list,
the same whatever the order of the list. The members panel: "{name} ({count})", then myself as "{name} (You)", friends in
normal colour, others dimmed as "{name} (not a friend)"; under "ADD FRIEND" one "+ {name}" per friend who is not a member and
not in `Gone`, left out when nobody can be added (G4) or the group has 12 or more members; the not-up-to-date line of G3; *Leave group* in red.

**P4. Reactions and menu.** The saved `QuickReactions` are read so: every valid emoji once, in order, at most six, then filled
up with the defaults not yet there. Double click toggles ❤️. Choosing the emoji I already have takes it away. With the mouse on a
message, small buttons for reacting and, on own sent texts, editing appear beside it. An emoji in the bar or picker grows to
1.22 times under the mouse, in 180 ms with a slight overshoot, and shrinks back the same way. The bar holds the six `QuickReactions`, "+" opens the 64 emoji below, in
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
tooltip; a click on it takes my own back. Right-click: *React…*, *Edit* (own sent texts, not GIFs), *Copy* or *Copy GIF link*, and on a waiting own message *Cancel
sending* (*text wanted*; CHT-037). A busy
clipboard (`ClipboardWritten` with `Busy`) gives a line that nothing was copied.

**P5. Cards.** A new message sends `Card(Request)` of kind `Message`, with an `id` that chat picks, to `notch-cards.md` (every
answer and `CardDone` carries that `id`): auto-hide 10 s, not waiting, not
running; face, name, first 80 characters (grapheme clusters) or "Sent a GIF" with the GIF moving (the card loads it by F2 even with the Holm window
closed); buttons *Reply* and the first two quick reactions; groups show "{group}" and "{name}: …" (a GIF: "{name}: Sent a GIF") with *Reply* and *Dismiss* and no GIF. A click on the GIF answers the card (`CardAnswered(.., Picture)`) and does what *Reply* does: it opens that chat. A newer
chat card replaces the one shown, and the card stays while the mouse is on it (`notch-cards.md` step 4). `notch-cards.md`
refuses this card while the notch is open, hidden or behind a fullscreen app, while the share or phone view shows, or while
another kind of card shows. `CardDismissed` is handled like `CardTimedOut`. On `CardRefused` chat asks for the 4 s line "Message from {name}" (groups "{group} · {name}") with
`Popout`; that is refused while the notch is open or hidden (`notch-cards.md` 3.2), and then only the count remains. Chat does
not read `NotchCanShow`. No card when that conversation is open with `Front` true and the window not `Locked`, or with *Chat
pop-outs* off. Messages with
`waited` ask for no card as they come; on `CaughtUp` chat asks for one, for the newest of them that is still unread. A reaction
button closes the card, sends the reaction, and "Reacted {emoji}" shows for 2 s only after `Posted`. A friend's reaction to my
1:1 message shows "{name} reacted {emoji}" for 3 s; not when taken back, not in groups, not while that chat is open (the same
condition as for the card), not with *Chat pop-outs* off. Reactions that waited on the server pop out like any other. Opening a chat leaves its card up until its
time ends; chat sends `CardDone` only when that conversation is deleted or its sender blocked. The pop-out kinds: `ChatLine` is "Message from …", `ChatReaction`
"{name} reacted", `ChatReacted` "Reacted", `ChatAdded` "Added to group". A reaction button on a card does not clear the unread
count.

**P6. Ways in and files.** *Chats* in the open notch, *Reply* on a card, *Chat* in the Holm window, *Friends and chat…* in the notch
menu. All of them end in `OpenWindow(Hub(Chat, target))` (chat sends it for *Reply* and the card's picture; `hub.md` opens the
window). Chat hears it and keeps the target as the wanted conversation, which the page opens at `PageShown(Chat)` (P1). A locked
window opens the chat after unlocking; until then `Front` is false, so nothing counts as read. The "+" button (1:1 only) sends `transfer.md`'s `PickFiles(friend)`: the system's file dialog opens and Beam
takes the files; Beam off: "Turn on Beam to send files"; another transfer: "Wait until the current task finishes".

**P7. Send later, as seen here.** When Beam cannot reach the friend, the transfer area queues the files (BEA-019) and shows its
own card "It goes once you're both online" with *Don't send* for 8 s (`transfer.md` S.9); Beam tells chat nothing when it
queues. The queue asks the friend, sends when they are online and gives up after 7 days with a line that says why
(CHT-035; `transfer.md`). Nothing of it stands in the
conversation (CHT-032), and chat messages never use this queue. The queue (`SendQueue` in `settings.json`, so it survives a
restart), its state table, asking, *Try again*, *Don't send* and what happens after 7 days are `transfer.md`'s (*Waiting
send*); *Don't send* takes the item out of the queue and off the list; *Try again* on a declined send makes it due at once (`transfer.md` L.5). The user's own files are never copied or
deleted.

### State table of an Outbox entry

States: **Waiting** (on this computer: pacing, O4, or an own copy whose message is not yet sent), **Posting** (one try running),
**Retrying** (failed, tried again by itself: own copies, lists, leavings), **Failed** (needs a click), **Gone** (delivered or
no longer needed). A dash: cannot happen or nothing changes.

| Event | Waiting | Posting | Retrying | Failed | Gone |
| --- | --- | --- | --- | --- | --- |
| turn comes | `Posting`, `Try` armed; server refused: messages, edits, reactions `Failed`, others `Retrying` | – | – | – | – |
| `Posted` | – | `Gone` | late answer, dropped | a message after the 30 s timer: `Gone`, `Sent` (O2); others: dropped | dropped |
| `Later` | – | `Waiting`, pacing later | dropped | dropped | dropped |
| `PostFailed`, or `Try` timer | – | messages: `Failed`; edits and reactions: after the first try `Waiting`, due at once, after the second `Failed`; others: `Retrying` | dropped | dropped | dropped |
| `Retry` timer | – | – | `Waiting` | – | – |
| click *try again* | – | – | `Waiting` | `Waiting`, tries 0 | – |
| *Cancel* (messages only) | `Failed` | – | – | – | – |
| `FriendHeard(to)` | pacing counts again (O4) | – | `Waiting` | – | – |
| `CutOff` begins | – | a message: `Failed` when the answer comes; others: `Waiting` then | – | – | – |
| newer item replaces it | the newer one takes its place | the newer one waits behind it | the newer one, `Waiting` | the newer one, `Waiting` | – |
| not needed: conversation or message gone, 1:1 friend removed or blocked, receiver left the group, I left (not `group-left`) | `Gone` | `Gone`, answer dropped | `Gone` | `Gone` | – |
| 7 days since `since` (own copies; none before the message is taken, O7) | `Gone` | – | `Gone` | – | – |
| receiver's inbox or server changes | – | – | `Waiting` | – | – |
| restart | `Waiting` (1:1 ids from `Waiting`, the rest from `Owed`) | messages: `Failed`; others: `Waiting` | `Waiting` | `Failed` (`Owed` `failed:`; a 1:1 message has no entry until the click) | `Gone` |
| `Ending` | written as in the disk table | `Cancel`, written as under *restart* | written | written | – |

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
| X10 | G2, G3 | a member does not get the list (offline, limit, untrusted) | "not up to date" in the panel | `Owed group-list` | by itself; untrusted: checked again at each retry time and when their server changes |
| X11 | G5 | leaving without network | group gone here | `Owed group-left` | by itself, also after restart |
| X12 | O2 | no network, timeout 30 s, server error | "Not sent · Click to try again" | message `Failed` | on click only |
| X13 | O2 | friend's server not trusted | "Not sent" with that reason, no retry | message `Failed` | never |
| X14 | O2 | the relay cut this address off (SRV-012) | "Not sent" with the cut-off line for new and posting messages; waiting ones keep waiting | messages `Failed` or waiting | failed: click, once the state is gone; waiting: by themselves |
| X15 | O8 | some group members not reached | "Not sent to {n}: {names}" | `Sent` + `Owed group-message` | on click, only to them |
| X16 | O5, B1 | killed while sending | at next start "Not sent · Click to try again" | `Failed` | on click; same id, receiver shows it once |
| X17 | O6 | edit or reaction not delivered after two tries | "{name} still has the old text · Try again" / "Reaction not delivered · Try again" | `Owed` | on click, also after restart |
| X18 | O7 | own copy not delivered | nothing | `Owed own-copy` for 7 days | by itself |
| X19 | F6 | GIPHY refuses the key | key form, in every language | user key removed | no |
| X20 | I1 | note cannot be opened, repeat, blocked, stranger, time outside the window | nothing | nothing; a counter | no |
| X21 | I1 | the user removed the sender meanwhile | nothing | nothing | no |
| X22 | I1 | the note is of a kind 2.10.1 does not know | nothing | nothing | no |
| X23 | I4, B2 | id in another case than stored | treated as another id, as in 2.10.1 | ids as written | no |
| X24 | I1 | server of the sender blocked | nothing | nothing | no |
| X25 | I6 | burst from a friend | messages a little later, in order | the waiting line | by the throttle |
| X26 | I6 | flood without end | nothing; others still arrive | memory bounded; the line stays and goes on, what comes while silenced is dropped | silence 5 min, 30 min, 24 h |
| X27 | I4, B2 | clock far behind or ahead | shown time clamped to arrival − 600 s .. arrival | the message | no |
| X28 | I4, B2 | history full | oldest message goes | newest 300 | no |
| X29 | I8 | group message before its list | shown when the list comes | held 10 min; position not moved | by the relay after a restart |
| X30 | B1 | `chats.json` locked or busy | the chats come once it is free | file untouched; memory merged | storage: 1, 5, 30 s, then every 5 min |
| X31 | B1 | sealed and no identity yet | new messages only | file untouched (Waiting) | when the identity is loaded |
| X32 | B1 | wrong key, damaged, cut off, bad Base64, invalid JSON | "Holm can't read your chats. The old file is kept." with *Try again* only while no copy exists (no *Start fresh...*; that stays for a file too large) | original bytes in a set-aside copy, never replaced; then an empty history | the copy by itself (`storage.md` S6 rule 4); *Try again* while there is none |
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
| Own messages waiting per conversation | 250 (*proposal*) | CHT-008, CHT-037 |
| Old receiver, per sender (chat sends 2 s slower): messages to one person | 10, then 1 per 3 s | CHT-037 |
| group messages, all shared groups | 12, then 1 per 2 s | CHT-037 |
| reactions, edits, leavings | 15, then 1 per 2 s | CHT-037 |
| parts of group lists | 2, then 1 per 20 min | CHT-037 |
| Relay, per address and inbox | 20 a minute, 100 an hour; keeps 60 per address, 300 per inbox, 7 days | CHT-005, CHT-037 |
| Flood queue | 300 per sender (*proposal*); silence 5 min, 30 min, 24 h | CHT-007 |
| Held group messages | 10 minutes, 64 (*proposal*) | CHT-015 |
| Own copies, lists, leavings | retry after 1, 5, 30 min, then 6 h; own copies up to 7 days, lists and leavings until delivered (*proposal*) | CHT-011, CHT-012, CHT-016, FRD-020 |
| Save wait | 0.75 s, at most 1 s | `architecture.md` 7.1 |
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
| Burst of 10 to an online friend who only answers asks; a minute later 10 more | CHT-037 line 4: none waits |
| Group message cancelled, one member had it; click | CHT-015, CHT-037: only the others get it |
| `group-chat` from a non-friend before the list; then the list | CHT-015 |
| Removed by a friend, restart: name still shown | CHT-017 |
| Group note from a non-friend member while `chats.json` is busy, then loaded; the same from a stranger | CHT-009, CHT-015 |
| Failed group message without `holm3.json`, click: every member gets it once | CHT-041, CHT-015 |
| Second list renames a member who is no friend: entry unchanged | CHT-014 |
| Friend removed while the file is busy, restart, file free: conversation gone | CHT-017 |
| 30 `waited` messages, then `CaughtUp`: one card | CHT-027 |
| 30 messages to an online friend who answers asks: each time the cap holds one, one `waiting: true` goes and none waits 15 minutes | CHT-037 |
| Group message with one member waiting: file says `Failed`; restart: still shown as waiting, then `Sent` | CHT-041, CHT-015 |
| Message waits 8 days, then goes: the own copy is sent | CHT-011 |
| `Posted` after the 30 s timer | CHT-006 |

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
- Settled: `crates.md` M1 has no area `groups`; groups are a private folder of `chat`. (The request to put this in place of
  open point 1 was not followed that way: open point 1 lists other changes, which stay.)
- Left open: the values marked *proposal*; the texts marked *text wanted* (open point 7); whether a real "Delivered" between new
  Holms comes later (CHT-040, option c).
- How this document was chosen: the merge took the structure with the fewest parts (Book, Outbox, Inbox, Gifs, Page) as its
  base, the complete list of failure cases (table in *When something goes wrong*) and the state table of each piece of data
  (*States of the data*). Settled between the three: the 7-day retry gets a new id (two of three, and the chapter's "new
  message"); a stop during a post shows *try again* (the chapter's acceptance line, and `architecture.md` 7.7); groups
  live inside the `chat` area (all three); the flood queue holds 300 notes (two of three); a note counts as waited on the
  server from a relay age of 30 s, the same number that marks a friend online. Left out: a separate overlay store beside the
  Book (the side list of B1 does the same with fewer parts), and module file names inside the area (`crates.md` rule 1 is enough).
