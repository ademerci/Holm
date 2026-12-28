# Transfer (Beam)

Merged from three independent drafts (a: from the failure cases, b: from the data and its states, c: from the fewest
parts); c is the base, the failure table comes from a, the state tables of each part from b. Binding: `docs/design/README.md`
sections 3 and 5, `docs/architecture.md`, `docs/open-decisions.md`, `formats-transfer.md`, `formats-channel.md`,
`formats-notes.md`, `formats-files.md`, `events-and-effects.md`, `storage.md`, `dialler.md`. Byte layouts are never repeated
here; a section sign like "transfer 4.4" means that section of `formats-transfer.md`, "channel 5" that of
`formats-channel.md`. Values marked *proposal* are guesses that the planner must confirm.

**Open for the planner**

1. **Clean-up of helper files in Downloads after a crash.** Architecture 4.3 step 7 (binding) writes `<safe name>.<12 hex>.tmp`
   in the target folder and gives the free name after the last byte; transfer 4.5 creates the file "with a free name". The
   bytes on the wire are the same, so this document follows the architecture (R.6, R.7): a crash then leaves a helper file,
   never a half file under a real name. BEA-031 wants left-overs Holm made deleted at the next start, but Downloads is the
   user's folder and deleting by name pattern could hit a user's file. *Proposal:* a new `holm3.json` member `Partial`
   (list of `{ Path, Since }`), written before the first helper file of a batch is created and cleared when the batch
   ends; the next start deletes exactly those paths if they still match the pattern (R.9). Needs a row in `storage.md` S8
   and architecture 7.1; transfer 4.5 needs to say "helper file, free name at the end".
2. **`HM-R01` against `HM-R02`.** BEA-028 wants `HM-R01` on the side where the relay was never reached. `storage.md` S10 checks
   "no partner within the wait" (order 2, `HM-R02`) before "could not connect to the relay" (order 4, `HM-R01`). This
   document keeps S10's order and makes the Session hand over a typed end (M.6): a wait in which no try reached the relay
   ends as the error kind of order 4, never as order 2. S10 row 2 needs to read "no partner within the wait, the relay was
   reached" so nobody reorders it later.
3. **Nearby receiver busy.** transfer 2.6 closes a valid nearby connection without an Answer "if another transfer is already
   running"; BEA-009 and BEA-011 close it only when the running transfer is a nearby one and answer no (`02 00`) for every
   other busy state. Both are accepted by a 2.10.1 sender. The chapter wins (R.2 step 4); transfer 2.6 needs rewording.
4. **Offer above 1 MiB.** transfer 4.3 writes the Offer with the default encoder, which writes every code point from 7F up as
   a 6-byte `\u` escape; 1000 names of 250 Chinese characters then make about 1.5 MB, over the 1 MiB limit, but BEA-023
   wants that send to reach 2.10.1. *Proposal* (P.4): write the default form; only if it exceeds 1,048,576 bytes write the
   same object with non-ASCII as plain UTF-8 (about 0.78 MB in that example). That 2.10.1 reads the plain form follows from
   `formats-basics.md` section 5 (strict reader of any valid JSON) but is not recorded: the reference job of `ci.md` must
   send exactly that Offer to 2.10.1 before this is built; if it fails, the send is refused with the limit text.
5. **The 90 s of BEA-004** (sender ends a met transfer with no Answer after 90 s) is a chapter *proposal*, not in 2.10.1.
   Built (S.6), because a dead connection after `ok` would otherwise hold the one slot for ever. An old receiver sees
   nothing different.
6. **Own computer, repeated offer** (BEA-005): the chapter does not say how the receiver knows a repetition. *Proposal:* the
   repeated `files` note carries the same secret `S`, so the secret identifies the offer (R.2 step 2). Not checked against
   2.10.1; the BEA-005 test settles it. If 2.10.1 makes a new secret, the rule becomes "same device within 45 s".
7. **First silence after the yes.** BEA-023 says 2.10.1 shows `HM-R02` there; BEA-013 and S10 order 3 give `HM-R03`. S10 wins.
8. **Area names.** Architecture 4.3 uses `Beam::Drop` and `Transfer::Phase`; `events-and-effects.md` has one area `Beam` and
   no `Transfer`. Everything here is in `Beam` (`Beam::Event::Phase`).
9. **Places for automatic noes** (BEA-011, CAL-014) are shared with streams and calls; this document owns the counter
   `declines` and `streams-and-calls.md` uses it. If the planner moves it, only the owner changes.
10. **A waiting text** is deleted only after a confirmed send or when its row is removed, never after a try that got a no
    (BEA-017 "after sending" read together with BEA-019 and BEA-031).

## Purpose

Beam moves files, folders and copied text from this Holm to a friend, an own computer, a Holm in the same network, anyone
with a one-time code or a phone's browser, and receives from all of them. The user drops something on the notch, picks a
target, and the other side is asked before a single byte lands in Downloads. What cannot reach an offline friend now waits
and goes by itself later.

## Features

| ID | Explained in |
| --- | --- |
| BEA-001 | State (switch); Steps O.1 to O.3 |
| BEA-002 | Steps D.1 to D.6 (share view, chips, hint lines) |
| BEA-003 | Steps D.7, D.8 (click to choose) |
| BEA-004 | Steps S.1 to S.9, path *friend* |
| BEA-005 | Steps S.1 to S.9, path *own*; R.2 (repetition, auto-accept) |
| BEA-006 | Steps S.1 to S.9, path *code*; K.1 |
| BEA-007 | Steps K.2 to K.5 |
| BEA-008 | Steps N.1 to N.6 |
| BEA-009 | Steps S.3 (path *LAN*), S.4 (fallback); N.7 |
| BEA-010 | Steps R.1 to R.5 |
| BEA-011 | Step R.3 (cannot ask), A.1 to A.3 (automatic no, missed line) |
| BEA-012 | Steps R.2 (pause), N.7 (LAN gate) |
| BEA-013 | Steps S.7, S.8, R.6, C.1 to C.3 |
| BEA-014 | Steps R.5, R.6, R.7 |
| BEA-015 | Step R.8 |
| BEA-016 | Steps P.1 to P.4 |
| BEA-017 | Steps P.5, P.6 |
| BEA-018 | Steps R.4, R.7 (text) |
| BEA-019 | Steps L.1 to L.8; state table *Waiting send* |
| BEA-020 | Steps H.1 to H.6 |
| BEA-021 | Steps H.7 to H.11 |
| BEA-022 | Step R.3 |
| BEA-023 | Section *When something goes wrong* (codes); step M.6 |
| BEA-024 | Step M.1 |
| BEA-025 | Step S.8 |
| BEA-026 | Step S.2 |
| BEA-027 | Steps L.9, L.10 |
| BEA-028 | Steps M.1 to M.7 |
| BEA-029 | Steps H.2, H.3, H.12 |
| BEA-030 | Step R.3 (warning lines) |
| BEA-031 | Steps P.7, L.7, R.7 |
| BEA-032 | Step P.6 (clipboard history button) |
| SRV-030 | Steps M.1 to M.7 |

Statuses: every feature above is built. BEA-024 is kept hidden as in 2.10.1 (owner default a). BEA-030 and BEA-032 are
built by the owner defaults a.

## State

### The five parts

Beam is cut into the fewest parts that cover every feature. Each is one owner; no other part holds Beam state.

| Part | Crate, thread | What it is | Lives |
| --- | --- | --- | --- |
| **Desk** | `holm-social` module `beam`, in the core on the main thread | every decision: the one slot, the share view, the question, cards, the waiting list, spacing requests, missed lines | always |
| **Session** | `holm-net`, two session threads (reader, writer) on one socket | one transfer, either role, on any path: meet, channel, Beam conversation, file reading or writing | one transfer or one automatic no |
| **Nearby** | `holm-net`, the nearby thread | UDP discovery and the TCP listening socket with its gate | while Beam and nearby are on |
| **Phone link** | `holm-net`, one listening thread and one thread per accepted connection | the small HTTP server of BEA-020, BEA-021 | while a QR code shows |
| **Packer** | a job (architecture 3.2) | lists dropped paths, packs folders into ZIPs, writes a beamed text to a file, runs the dangerous-file check | per drop or per received batch |

The Session is the same code for all four ways two Holms meet. Only its first stage, the **meeter**, differs:
`Transit { token, side, wait }` for friend, own computer and code; `LanDial { address, port }` for a nearby send;
`LanAccepted { socket }` for a nearby receive. After the meeter, both roles run the channel (channel 7) and the
conversation (transfer 4) identically.

### Desk state (memory, main thread)

| Value | Type | Notes |
| --- | --- | --- |
| `slot` | `Slot` | the one transfer of the whole app (BEA-013); states in *Steps*, state table *Slot* |
| `share` | `Option<ShareView>` | the open share view: items, title, chips in order, highlighted chip, hint, mode (drag or click) |
| `nearby` | list of `Peer { id, name, address, port, seen: Mono }` | copy of Nearby's table, sent on change |
| `own_codes` | set of code texts | codes made in this run, never offered back (BEA-007) |
| `last_code_offered` | text or none | the last code the notch offered to receive |
| `repeats` | map secret → `Mono` | own `files` secrets seen in the last 45 s (open point 6) |
| `declines` | count 0 to 2 | automatic noes running, shared with streams and calls (BEA-011) |
| `missed` | ordered map sender → name, "(LAN)" flag | missed offers to show once the notch can show (BEA-011) |
| `queue` | list of `WaitingSend` | memory copy of `SendQueue` plus the `Declined` marks |
| `phone` | `Option<PhoneLink>` | the open link, its files or its batches |
| `answered` | map friend key → `Mono` | last `here` sent per friend (BEA-027) |

### On disk

| What | Where | Owner of the format | Written |
| --- | --- | --- | --- |
| Switches `AirDrop` (*Beam*), `SendFolders`, `BeamText`, `SendLater`, setting `Relay` | `settings.json` | `formats-files.md`, `storage.md` | by the Hub; read here |
| `SendQueue` | `settings.json` | transfer 5 | after each change of the queue (queued, asked, noted, removed), through `Disk::Save` |
| Packed folders and texts of waiting sends | `Later/<Id>/` | transfer 5.2, `formats-files.md` 10.3 | when a send is queued |
| `Declined` | `holm3.json` | `storage.md` | when a friend declines a waiting send, cleared on *Try again* or removal |
| Pace of offers per friend, last "no" per friend | `holm3.json` `Pace`, `LastNo` | `relay.md` | by the pacer of `relay.md`; read here |
| ZIPs and texts being sent now | private temporary folder, purpose `Beam` or `Text` (`formats-files.md` 10.4) | this document | by the Packer; deleted when the send ends |
| Received files | Downloads (BEA-014 *Platform*) | transfer 3 | by the Session, step R.7 |
| Helper files of the running receive | `holm3.json` `Partial` (*proposal*, open point 1) | `storage.md` (row to add) | before each helper file is created; cleared when the batch ends; read at start (R.9) |

Lost at the end of the program: the slot, the share view, the nearby table, the phone link, missed lines, own codes,
repetition secrets. A running transfer ends with the program; its receiver keeps nothing (step R.6). A running send to a
friend that was in the queue stays in the queue (BEA-019).

## Inputs and outputs

All types are in area `Beam` of `events-and-effects.md`. `OpId` ties every answer to its effect.

**Intents** (from the UI): `Drop { paths }`, `DragOver { point }`, `DragLeft`, `PickFiles`, `ChipChosen(Chip)`,
`BeamText(Source)` where `Source` is the clipboard or a clipboard-history entry, `Accept`, `Decline`, `Cancel`,
`ReceiveWithCode`, `ReceiveFromPhone`, `PhoneDone`, `PhoneCopyLink`, `PhoneAnswer(bool)`, `Open`, `Show`, `DontSend(Id)`,
`TryAgain(Id)`, `CodeOfferAnswer(bool)`.

**Events** (from workers and other areas):

| Event | From | Meaning |
| --- | --- | --- |
| `Prepared { op, items, left_out, refusal }` | Packer | listed and packed items, or why nothing can go |
| `Checked { op, dangerous: bool }` | Packer | dangerous-file check of a received batch |
| `Phase { op, phase }` | Session | `Connecting`, `RelayReached`, `Met { check_code }`, `Offered`, `Asked(Offer)`, `Answer(bool)`, `Moving`, `Finished` |
| `Progress { op, bytes, total }` | Session | at most 10 a second |
| `Received { op, saved: Vec<path>, text }` | Session | receiver: batch complete; `text` when it was a text kept in memory |
| `Ended { op, end }` | Session | final: `Sent`, `Declined`, `SenderCancelled`, `Cancelled`, `Failed(TransferError)`, `NobodyCame { reached_relay }` |
| `Peers(Vec<Peer>)` | Nearby | the table changed |
| `LanOffer { socket_op, address, name, check_code }` | Nearby | a nearby connection passed the gate and the key exchange; its Session now waits for the Offer |
| `NearbyDown` | Nearby | UDP 47811 could not be bound; nearby is off |
| `PhoneEvent { op, kind }` | Phone link | `Visited`, `FileProgress`, `FileDelivered(i)`, `AskBatch(Batch)`, `UploadProgress`, `Uploaded(path)`, `UploadFailed`, `Left` |
| `Note { from, kind, secret, device, sent_at }` | `relay.md` | an opened `files`, `ping` or `waiting` note (formats-notes 4.1) |
| `FriendOnline(key)` | `friends.md` | presence or `here` from a friend |
| `FriendRemoved(key)`, `FriendsChanged` | `friends.md` | |
| `ClipboardCode(text)` | `tools.md` | a copied text held a Beam code, first in the order of FRD-030 |
| `NotchCanShow(bool)` | `notch-cards.md` | busy, fullscreen, hidden |
| `NetworkChanged` | platform | IP addresses changed |
| `SwitchChanged`, `ProfileNameChanged` | Hub, `friends.md` | |
| `Timer(Beam(key))` | scheduler | keys: `DragGone`, `PickWait`, `Wait(op)`, `NoAnswer(op)`, `QuestionEnd`, `CardEnd`, `CodeOffer`, `Pace(op)`, `QueueAsk(friend)`, `QueueNote(friend)`, `QueueNext`, `QueueExpiry`, `PhoneSoft`, `PhoneHard`, `PhoneDelivered`, `PhoneQuestion` |
| `Ending` | system | |

**Effects:**

| Effect | Target | Meaning |
| --- | --- | --- |
| `Prepare { op, paths, folders_as_zip }`, `PrepareText { op, text }`, `Check { op, paths }` | Job | Packer work |
| `Start { op, role, meeter, offer_or_limits, target_folder }` | Session | start one transfer |
| `Answer { op, yes }` | Session | the person's answer, sent as `02 01` or `02 00` |
| `Cancel(op)` | Session, Job, Phone | shut the socket or stop the job |
| `Nearby(Start { name } / Stop / Query)` | Nearby | |
| `Phone(Open { files } / OpenReceive / Answer { batch, yes } / Close)` | Phone link | |
| `Relay::Post(note)` | relay gatekeeper | `files`, `ping`, `waiting`, `here` notes |
| `Pace::Ask { friend, kind: files }` | `relay.md` pacer | when the next offer may go; answers as `Timer(Pace(op))` |
| `Disk::Save(settings)`, `Disk::Save(holm3)` | Disk | |
| `Platform::SetClipboard(text)`, `OpenFile`, `ShowInFolder`, `FreeSpace(path)` | Platform | |
| `Sound::Chime` | Sound | BEA-022 |
| facts `BeamOff`, `BeamOn`, `SentForAchievements { files, mib }`, `Busy(bool)` | core fact table | heard by relay, friends, chat, calls, hub, notch-cards |

## Steps

### D. The share view (BEA-002, BEA-003)

1. **Open.** `Drop` or `DragOver` with files opens the share view unless refused: a drag off the shelf runs, `slot` is
   not Free, the notch is hidden for fullscreen, a phone link shows, or the drag holds no files (BEA-002). With Beam off
   only the Shelf chip exists and the title is the name alone.
2. **Chips**, in this order: every friend (star badge, green dot when online), own computers (FRD-019), the first 6
   nearby peers as `Name (LAN)`, Phone, Shelf, Code. A peer whose name equals an own computer's name, blanks and case
   ignored, is left out. A peer never gets a friend's picture or colour, only initials (FRD-028).
3. **Ask again.** Opening sends `Nearby(Query)` and asks friends `friends.md`'s presence question for the first 8 friends
   (FRD-013 limits it to once a minute per friend).
4. **Hint line**: the first that matches of BEA-002's five lines, texts as there; the friend count changes live.
5. **Stable chips.** A new chip list replaces the old one only if the set differs by BEA-002's "same" rule; otherwise only
   dots and the count change, so the highlighted chip stays under a still pointer.
6. **Close.** 250 ms after `DragLeft` (timer `DragGone`), or 3 s without any drag sign; moving between chips is not
   leaving. A drop beside the chips: "Drop it on a person or on “Code”". Nothing usable: "Nothing to send".
7. **Click mode.** `PickFiles` opens the system's file dialog (files only, several). Entries without a local path are
   skipped. Then the view opens in click mode with hint 1; it waits 12 s for the pointer (`PickWait`); once the pointer
   was inside, leaving closes it after 900 ms.
8. The same view opens for a screenshot card's *Send* (TLB-008), for `BeamText` (P.5) and for the chat's "+" which skips
   the view and sends to that friend (CHT-032).

### P. Preparing what is sent (BEA-016, BEA-017, BEA-031, BEA-032)

1. A chosen chip sends `Prepare` to the Packer with the dropped paths. Files first, then folders. With `SendFolders` off,
   folders are left out: only folders gives "Folders can't be sent – zip them first"; mixed sends the files and says the
   folders were left out.
2. **Packing a folder** into the private temporary folder `Beam`: entry names `<folder>/<relative path>` cleaned of
   invisible and direction characters and of any `..`; links skipped, a linked folder refused; empty folders kept; dates
   before 1980 or after 2107 become now. Limits per folder: 32 levels, 10,000 files, 10 GiB, each still allowed exactly;
   over any, also while packing, nothing is sent and the card names the limit. A file that cannot be read, or fails
   halfway, is left out whole; the Packer counts what was left out. Card "Packing X… / As a ZIP, to send" with percent
   and *Cancel*; *Cancel* deletes the partial ZIP.
3. **ZIP names**: `<folder>.zip`; a second of the same name `<folder> (2).zip`, then `(3)`; a drive root `E.zip`; an
   unusable name `Folder.zip`.
4. **Send limits** (transfer 4.3): 1 to 1000 items (a ZIP is one), total at most 100 GiB, Offer at most 1 MiB (written as open point 4: default
   form, plain UTF-8 only when the default form is over 1,048,576 bytes; over 1 MiB in both forms is over the limit). Over one:
   a plain message naming the limit (BEA-023), no connection is made. `Prepared` lists name and size of each item, sizes
   taken now.
5. **Beam text** (BEA-017): the text from the clipboard or a clipboard-history entry (BEA-032; the history page shows the
   button only on texts, only with Beam on). Private content: "That's private (a password?) – not beamed"; only blanks:
   "Copy some text first"; over 1,048,576 bytes as UTF-8: "That text is too long to beam / Send it as a file". The
   Shelf chip refuses: "A text can't go on the shelf".
6. `PrepareText` writes the exact UTF-8 bytes into the temporary folder `Text` as `beam-<random>.txt` (random part as in
   vector M2) and returns it as one item with `text: true`. Sending a text does not depend on `BeamText`. The text is
   never logged; this computer's clipboard is not touched.
7. **Cleaning up** (BEA-031): a ZIP or text the Packer made is deleted when its send ends in any way, unless the send was
   queued (L.2). At start, the folders `Beam` and `Text` of the private temporary folder are emptied (links not followed).
   A path outside these folders and `Later/` is never deleted.

### S. Sending (BEA-004, BEA-005, BEA-006, BEA-009, BEA-013, BEA-025, BEA-026)

1. **Claim the slot.** Only from Free. The Desk takes a new `op` and shows "Asking X…" (friend), the code card (code), or
   the LAN card.
2. **Spacing** (BEA-026, friend only, also queued tries and a LAN send that fell back to a friend): `Pace::Ask`. If the
   pacer names a later time, the card says the send waits, with *Cancel*; `Timer(Pace(op))` continues. Own computers and
   LAN peers skip this.
3. **Meet**, by path:
   - *friend*: 16 random secret bytes from `holm-crypto`; note `files` with `S` posted through the gatekeeper. Inbox
     refused or unreachable: "Couldn't send" with `HM-I01` and the inbox's number; **not** queued. Then
     `Start { meeter: Transit { wait: 40 s } }`. "Checking if X is available…".
   - *own*: the same note with `D` and `N` for the chosen device. If not met after 10 s, the same note is posted once
     more (same secret). Wait 40 s.
   - *code*: 16 random bytes made into a Beam code (channel 4); `Platform::SetClipboard("Holm Beam code: <code>")`; card
     "Code copied – paste it to your friend", or "Send this code to your friend" if the clipboard failed. Wait 15
     minutes, which ends when the partner is met. The slot stays taken for the whole wait.
   - *LAN*: `Start { meeter: LanDial }`; the Session connects and runs the key exchange of channel 6 within 8 s together.
4. **LAN fallback** (BEA-009): if the LAN dial fails, takes 8 s, or the receiver hangs up before the key is agreed, and
   exactly one friend has the peer's name (blanks around it and case ignored; an empty name matches nobody), the send
   starts again as path *friend* to that friend, from step 2. A wrong key from the peer (`HM-P01`) does not fall back.
   No match: "X isn't available / Offline, Holm closed, or the offer didn't reach them" with `HM-R02`.
5. **Offer.** On `Met` the Session sends the Offer at once (transfer 4.2 step 1). Card "X's notch is open / Waiting for
   them to accept…"; LAN adds "Check code 123456 ·" with the six digits; code "Your friend is connected / Waiting…".
6. **Answer.** No: "X declined" (5 s); a friend's no is told to the pacer (`relay.md` `LastNo`). *Proposal of BEA-004*:
   no Answer 90 s after `Met` ends as `NobodyCame { reached_relay: true }`.
7. **Data** after a yes: each item in offer order, exactly its offered bytes in pieces of at most 65,536 bytes, never 30
   s between two messages; a file that ends early fails ("which file" in plain words, BEA-023); bytes it gained are left
   out. Then `04`, then wait for `05` without a time limit (the relay may hold 10 MB, so 100 % can stand a while).
   Card "Sending to X · n%" with *Cancel*.
8. **End.** `05`: "Sent to X" (5 s); fact `SentForAchievements` with the item count and whole MiB of all bytes (only files
   below 1 MiB; not for the phone). The side that sent the last message closes at once; the other reads what has come
   first (transfer 4.2 step 4).
9. **Nobody came** within the wait: friend with `SendLater` on → queued (L.2), card "Couldn't reach X right now / It
   goes once you're both online" with *Don't send*; friend with it off → "X isn't available / They're offline or Holm is
   closed"; own computer → "X isn't available / Holm isn't open there right now" with `HM-R02` and the own computers are
   asked to report again; code → "The code expired / No one used it within 15 minutes". If no try ever reached the relay,
   the text says the network blocks the connection (M.6) with `HM-R01`; a friend's send is still queued.

### M. Meeting on the transit relay (BEA-024, BEA-028, SRV-030)

1. **Address.** `Relay` if set and readable as `host:port`, else `transit.magic-wormhole.io:4001`. `Relay` is a *named*
   host for `dialler.md` (public addresses only); a refused one ends the meeting at once with "this relay address is not
   allowed", not retried. The default is *fixed*. No proxy, no TLS, for either.
2. **Side.** 8 random bytes made once per meeting, kept for every try (channel 5.1 step 3).
3. **One try:** resolve once; each address 5 s, IPv4 before IPv6; TCP keep-alive 60 s; send the greeting; read the
   answer (channel 5.2). `ok` is `Met`. Anything else, a hang-up, or a closed connection is a failed try.
4. **Retry** 3 s after any failed try, until the wait (40 s friend or own sender, 25 s friend or own receiver, 15 minutes
   code sender, 3 minutes code receiver) is over. The wait covers everything until `Met`, never the transfer.
5. `NetworkChanged` or `Resumed` (after sleep) while waiting: the open try is shut and a new one starts at once, same side.
6. **Classifying the end.** The Session records whether any try got a TCP connection to the relay (a try that failed in
   connecting does not count; one that connected and then waited does). At the end of the wait it sends
   `NobodyCame { reached_relay }`. `false` is handed to S10 as the error kind "could not connect to the relay" (order 4,
   `HM-R01`) with BEA-028's text on this side; `true` is "no partner within the wait" (order 2): the path's "not available"
   or "expired" text, `HM-R02` where the chapter shows one (open point 2). A friend's send is queued either way; the text
   never blames the friend.
7. **After `ok`, receiver:** no first message within 10 s → close and try again inside the same wait (a lost connection
   of ours may have met the partner); only when the wait is over is it `NobodyCame`.
8. What the relay answers is never shown (BEA-024); the log keeps only its printable ASCII, at most 120 characters.
9. The end of a transfer is known from the messages (`05`, a no, `06`), never from the hang-up.

### R. Receiving (BEA-005, BEA-010, BEA-011, BEA-012, BEA-014, BEA-015, BEA-018, BEA-022, BEA-030)

1. **Trigger.** A friend's `files` note (formats-notes: younger than 45 s, not from a stranger, clock at most 5 minutes
   ahead; otherwise ignored, no answer), an own `files` note naming this device, a `LanOffer`, or a code to receive (K).
2. **Gate, in this order** (first that matches wins):
   1. Beam off: nothing listens; nothing happens.
   2. Own `files` note whose secret is in `repeats`: ignored (BEA-005). Otherwise the secret is remembered 45 s.
   3. Friend in the pause after a no (`relay.md` `LastNo`: 30, 60, 120, 240, then 300 s; restart at 30 s after 10
      minutes) or over the offer rate (FRD-031): held back, no answer, the pacer counts it against the friend
      (CRY-022). LAN address declined in the last 60 s: closed by Nearby before this point (N.7).
   4. The notch cannot ask (slot not Free, fullscreen, hidden by the user): automatic no (A.1); a LAN connection while
      the slot holds a LAN receive is closed instead (open point 3).
   5. Otherwise the slot is claimed for receiving.
3. **Question.** Friend or own: "X is sending you something / Connecting…" while meeting (25 s; not met: "X is gone /
   They cancelled or went offline"). Code: "Connecting… / Waiting for the sender". When the checked Offer arrives:
   "X wants to send you", `name · size` or `name +n more · size` with safe names (transfer 3), *Accept*, *Decline*,
   `Sound::Chime` once (also in quiet hours). Lines added before *Accept* (BEA-030): "includes a program" naming the first
   dangerous name (by `storage.md` S11 rules on names) wherever it is in the list; for LAN "nearby, not verified" and
   the check code. The name is the friend's or computer's name known here; LAN and code use the cleaned `Sender`
   (`Someone` if empty). A second click within 600 ms after *Accept* is ignored. 60 s without an answer (`QuestionEnd`)
   is a no. A `06` or a hang-up closes the question: "Sender cancelled / They cancelled before you responded".
4. **Own computer** accepts by itself, without question or chime, unless a name is dangerous or has no extension. A text
   from an own computer goes to the clipboard without asking. **Text offers** (exactly 1 file of at most 1 MiB with
   `Text`): with `BeamText` on the question is "Text from X / Copy it to your clipboard?" with *Copy* and *Decline*.
5. **Before a yes** the Desk asks `Platform::FreeSpace` for the drive of Downloads, and the Session checks that Downloads
   is not a link and that a helper file can be created and deleted there. Space not more than total + 50 MiB: "Not
   enough space" with the size needed, Answer no. Not writable or a link: told, Answer no. Space that cannot be read
   counts as enough. Then `Answer { yes }`; a no gives "Declined / Nothing was saved from X".
6. **Data.** Each message completely within 30 s; `06` → "Sender cancelled"; any other wrong message or extra byte →
   error. File content goes to a helper file `<safe name>.<12 hex>.tmp` in Downloads, created when its first byte is due
   (size 0 at once), never through a link; before the first helper file of a batch its path is added to `holm3.json`
   `Partial` through `Disk::Save` (*proposal*, open point 1), and every later one is added before it is created; on Windows its `:Zone.Identifier` mark is written at creation. A text with
   `BeamText` on is kept in memory, never on disk. Card "Receiving X · n%" with *Cancel*. Any failure, cancel or end of
   the program deletes every helper file of the batch: nothing of the batch stays.
7. **Complete.** After `04`: each helper file gets its free name (transfer 3.3) in offer order and is renamed; a rename
   that fails deletes the files of the batch already renamed and fails the batch (`HM-F01`). A free name taken between
   choice and rename gives the next number (transfer 3.3), never a replacement. When the batch ends in any way, its
   entries leave `Partial`. Then `05` is sent. A text
   in memory: decoded as UTF-8, a leading byte order mark dropped, bad bytes replaced; set on the clipboard ("Text from
   X copied / Paste it with Ctrl+V"); if the clipboard fails it is saved as `.txt` by transfer 3.2 and 3.3 ("From X
   (clipboard busy) · in Downloads"). With `BeamText` off a text is saved as such a file from the start.
8. **Open or show** (BEA-015): `Check` runs the one dangerous-file check of `storage.md` S11 on every saved file; a file
   that cannot be read counts as dangerous. Card "Saved X (+n more) / From S · in Downloads" for 8 s with *Show*, and
   *Open* only if no file is dangerous. Both act on the first file; a missing file gives a short message.
9. **At start** (*proposal*, open point 1), after the storage permit is open: every path in `Partial` that still exists and
   still matches `<name>.<12 hex>.tmp` is deleted, links not followed; then `Partial` is emptied. No other file in
   Downloads is ever deleted.

### A. Automatic no and missed lines (BEA-011)

1. If `declines` is 2, nothing is answered. Otherwise `declines` +1 and a Session starts in role receiver with the flag
   `auto_no`: one try only, all of meeting, reading the Offer and sending `02 00` within 5 s together; then it ends.
   Streams and calls take from the same `declines` (`streams-and-calls.md`).
2. An automatic no does not start the pause of R.2 and sends no chime.
3. The sender is added to `missed` (friends by key; LAN by name with "(LAN)"; not if in the pause). When
   `NotchCanShow(true)` comes, one quiet line per sender: "X wanted to send you something"; then `missed` is cleared.

### K. Codes (BEA-006, BEA-007)

1. A made code goes into `own_codes`.
2. `ClipboardCode(text)` while Beam is on, the slot is Free, no card shows and the notch is visible, for a code not in
   `own_codes` and not `last_code_offered`: card "Holm code copied / Get the file your friend is sending?" with
   *Receive* and *Not now* for 20 s (`CodeOffer`). Not made up later. Private clipboard content is never read by the
   automatic way (TLA-017).
3. `ReceiveWithCode` reads the clipboard and searches only for a code (channel 4.3): none (an invite or friend code counts
   as none) → "Copy your friend's Holm code first"; own code → "That's your own code – send it to a friend"; slot not Free
   → "Wait until the current task finishes". Nothing connects in these cases.
4. *Receive*: claim the slot, `Start { role: receiver, meeter: Transit { wait: 3 minutes } }`, then R.3.
5. Nobody: "No sender found / The code expired or was already used" (or `HM-R01` text by M.6).

### N. Nearby (BEA-008, BEA-009, BEA-012)

1. Started with the profile name (or `Holm`) when Beam is on; packets, timing and reading exactly as transfer 2.
2. Port 47811 not free: `NearbyDown`; nearby is off, everything else works.
3. `NetworkChanged`: adapter list read again, `query` at once. Share view opening: `query`.
4. A changed profile name (a different text, not the same saved again): `bye`, new `Id`, `query`.
5. Nearby sends `Peers` to the Desk when the table changes; entries older than 3 minutes drop.
6. Without a profile name the Beam settings page suggests setting one (text owned by `hub.md`).
7. **TCP gate** (transfer 2.6), checked by Nearby before any key exchange: source address local; not declined in the
   last 60 s; at most 4 connections before their Offer; at most 1 per address (4 for loopback). A passing connection
   runs the key exchange and then waits for the Offer within 20 s of connecting; then `LanOffer` to the Desk, which
   applies R.2. A Desk no by the person or by the 60 s starts the 60 s for that address; an automatic no does not.

### C. Cancel (BEA-013)

1. Sender *Cancel* before `05`: the Session sends `06` if the channel is up, then closes. Card "Cancelled", no code.
2. Receiver *Cancel*: the Session shuts the socket (no message exists); helper files deleted; the sender sees `HM-R03`.
3. Cancel during packing or spacing: the job or wait ends, nothing was sent. Cancel while a queued send runs keeps it
   queued (BEA-019).

### L. Send later (BEA-019, BEA-027)

1. Only sends to friends (also a LAN send that fell back). Not after `HM-I01`.
2. **Queue.** A new entry `Id` (32 lower-case hex), friend key and name, paths, `Text`, `QueuedUtc` = `AskedUtc` = now.
   A ZIP or text is moved into `Later/<Id>/` first; if that fails the user reads that it could not be kept and no row
   appears. `Disk::Save(settings)`.
3. **Asking.** Per friend with waiting sends: a `ping` every 15 minutes for the first 2 hours after `QueuedUtc` of the
   oldest, then hourly (`QueueAsk`); a `waiting` note about 5 s after the first queueing and then every 6 hours, one per
   friend however many sends wait (`QueueNote`). Both obey the gatekeeper and FRD-031.
4. **Due.** `FriendOnline(key)` makes the friend's sends due; they start one at a time, 30 s apart (`QueueNext`), each
   as an ordinary new send from S.2 with a new secret, text still as text. Slot taken or notch hidden: again 30 s later.
5. **Results.** Sent: removed. A no (any no, also automatic): kept, marked in `holm3.json` `Declined`, row "X declined"
   with *Try again* and *Don't send*; never tried by itself again, also not after a restart. Failed without a no, or
   cancelled by the user: stays, unchanged.
6. **Files.** Paths are read when the try starts. Some missing: the rest go and the user is told which are missing. All
   missing: "Not sent to X: the files are gone", removed.
7. **Removal**: *Don't send*, sent, friend removed ("Not sent: X is no longer a friend"), 7 days after `QueuedUtc`
   ("Couldn't reach X within a week"), checked at start and hourly (`QueueExpiry`). Removal deletes `Later/<Id>/`
   (only for a 32-hex id, links not followed) and its `Declined` mark.
8. **Switch off**: rows show "Paused (Send later is off)"; no ask, note or try; a try already due is not started.
9. **Answering** (BEA-027): a friend's `ping` younger than 30 s or `waiting` younger than 24 hours is answered with
   `here`, at most once per friend every 10 s; strangers and Beam off get nothing.
10. Rows in the open notch: "For X: name / Goes when their Holm is back" with *Don't send* (view owned by `notch-cards.md`).

### H. Phone link (BEA-020, BEA-021, BEA-029)

1. **Open.** Drop on *Phone* or `ReceiveFromPhone`. Pick the address of the first adapter that is up, not loopback, not
   virtual or VPN, with a private IPv4 address; none: "Connect to Wi-Fi first / Your phone needs the same network" (a ZIP
   made for it is deleted). Listen on that address, a port the system picks; failure: "Couldn't open a link for your
   phone". A new link closes the old one. The QR view holds the notch (OVL-027).
2. **Address** `http://<ip>:<port>/<token>/`, `token` 16 random bytes as base64url without padding. A request whose path
   does not start with `/<token>/` gets 404 and nothing else; whose `Host` is not exactly `<ip>:<port>` gets 400; a
   `POST` whose `Origin` is present and not `http://<ip>:<port>` gets 403.
3. **Every answer**, errors included, carries `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`,
   `Referrer-Policy: no-referrer`, `X-Frame-Options: DENY` and a `Content-Security-Policy` with `frame-ancestors 'none'`;
   a served file also `sandbox`. Files are named only by their index in the list; no other path exists.
4. **Send page** ("Files from Holm"): name, size, *Download*; *Open* (inline) only for common pictures, video, sound,
   PDF and `.txt`; everything else, web pages included, is sent as an attachment. A send link takes no upload. `Range`
   requests are served, so video can seek. A file deleted meanwhile: "This file is no longer there".
5. **Delivered** when every byte of a file has gone out, counting the union of all ranges sent. Line beside the code by
   BEA-020's sequence. All delivered: close 15 s later (`PhoneDelivered`), "All files are on your phone".
6. **Ends**: *Done*; all delivered + 15 s; 10 minutes after opening (`PhoneSoft`), when no new request starts but a running
   download finishes; 30 minutes after opening (`PhoneHard`) everything ends. Not all delivered: "The link for your
   phone expired". *Copy link*: "Link copied – it works on this Wi-Fi only" or "Clipboard busy, try again".
7. **Receive page** ("Send to your computer"): one button to pick photos and files. The page first posts the batch
   (count, total size, names) to `/<token>/ask`; the request stays open until the answer.
8. **Question** (one at a time in the whole app, one open per device): "<device> wants to send <first> +n more · <size>.
   Accept only if it's yours.", chime, 60 s counted only while visible; covered by another card it comes back after;
   the phone leaving the page withdraws it. Device name by BEA-021's list from `User-Agent`. Over 10 batches per device
   or 32 per link (open or declined), or a repeated batch already declined: refused without a question.
9. **A yes** holds for that device's address and that batch: count, total, first name and, up to 32 files, every name
   compared after cleaning (case ignored on Windows, exact on Linux). Each upload is one `POST` of one file with its
   exact `Content-Length`; more bytes, another name, or more files are refused; a later dangerous or extensionless file
   is refused unless the first had the same ending ("Not accepted on the computer"). If the first file fails, the rest
   are refused. The yes is used up when the announced files are there.
10. **Saving** as in R.6 and R.7, but each file on its own: a failed upload leaves nothing of itself and can be tried
    again; others stay. Free space checked before the yes as R.5. Upload idle 60 s ends it. Lines "Receiving X · n%",
    "Received X · in Downloads"; at the close "Saved X (+n more) / From your phone · in Downloads" with R.8's buttons.
11. Answers to the phone: "Declined on the computer", "Not enough space on the computer", "Not sent. Still on the same
    Wi-Fi?". The link's ends are those of H.6 with "accepted batch" in place of "download".
12. **Connection limits:** 16 at once; per address 4 before the token was seen and 6 after; request head 16 KiB within
    5 s; a write that stands 10 s ends the connection. Over a limit the connection is closed.

### O. The switch (BEA-001)

1. *Beam* off: `Cancel` the slot's op, `Nearby(Stop)` (with `bye`), `Phone(Close)`, fact `BeamOff` (heard by relay,
   friends, chat, calls, which end their part). The Beam tool, *Beam text*, *Receive with copied code* and *Receive from
   phone…* are hidden; Shelf stays.
2. *Beam* on: `Nearby(Start)`, fact `BeamOn`, queue resumes.
3. Preparing an update (UPD-006) does the same as off until it is done or given up, without changing the setting.

### State table: Slot

States: **Free**; **Preparing** (Packer runs); **Spacing** (pacer wait); **Meeting** (either role, before `Met` or before
the Offer); **Deciding** (sender: Offer out, no Answer; receiver: question shown); **Moving** (data, and the sender's
wait for `05`); **Completing** (receiver: renaming and `05`).

| State \ Event | Send intent | Incoming offer | Job answer | `Met` / Offer read | Answer yes | Answer no or 60 s | Progress | `Ended` ok | `Ended` failed | User *Cancel* | Wait timer over | Beam off / update | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Free | → Preparing | R.2; → Meeting or auto no | late, dropped | late, dropped | late, dropped | late, dropped | late, dropped | late, dropped | late, dropped | nothing | nothing | nothing more | Exit |
| Preparing | refused (busy) | auto no (A) | ok → Spacing or Meeting; refusal → Free + message | n/a, dropped | n/a | n/a | packing % | n/a | Free + message | job cancelled, ZIP deleted → Free | n/a | job cancelled → Free | job cancelled |
| Spacing | refused | auto no | n/a | n/a | n/a | n/a | n/a | n/a | n/a | → Free, items deleted unless queued | `Pace` due → Meeting | → Free | → Free |
| Meeting | refused | auto no (LAN: closed if slot is a LAN receive) | n/a | sender → Deciding (Offer sent); receiver → Deciding (question) or Moving (own auto-accept) | n/a | n/a | n/a | n/a | S.4 fallback or S.9 / M.6 → Free | `Cancel` → Free, "Cancelled" | `NobodyCame` → S.9 or R.3 text → Free | `Cancel` → Free | `Cancel` |
| Deciding | refused | auto no | n/a | n/a | sender → Moving; receiver: R.5 then → Moving | sender: "X declined" → Free; receiver: Answer no → Free | n/a | n/a | → Free + error (receiver: "Sender cancelled" if `06`) | sender `06` → Free; receiver Answer no → Free | sender 90 s (S.6) → S.9 | `Cancel` → Free | `Cancel` |
| Moving | refused | auto no | n/a | n/a | n/a | n/a | card % | sender: `05` → "Sent" → Free; receiver: `04` → Completing | → Free + error, helper files deleted | C.1 or C.2 → Free | n/a | `Cancel` → Free | `Cancel`, helper files deleted |
| Completing | refused | auto no | `Checked` → card → Free | n/a | n/a | n/a | n/a | `05` sent → R.8 | rename failed → batch deleted → Free + `HM-F01` | ignored (renaming is short) | n/a | finishes, then Free | finishes the renames, then ends |

"n/a" cells cannot happen by the order of the protocol; if one comes, it is dropped and counted as late
(`events-and-effects.md` A.1).

The tables below follow each part of the Desk and the Session through its own states (from draft b). "n/a" means the
order of the protocol cannot produce that event there; if it comes anyway it is dropped and counted as late
(`events-and-effects.md` A.1), and a Session event the protocol rules out ends the transfer as `HM-X00`.

### State table: Share view

`ShareView { items, mode: Drag | Click, chips, highlighted, opened_at, pointer_seen }`; a chip is `Friend(key)`,
`OwnComputer(device)`, `Lan(peer)`, `Phone`, `Shelf` or `Code`.

| State \ Event | drag enters / files chosen | pointer over chip | drop or click on chip | drop beside chips | pointer leaves | no drag sign 3 s | `DragGone` / `PickWait` timer | presence or peer change | Beam off | incoming question takes the slot |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Closed | refused by D.1, else Open | nothing | nothing | nothing | nothing | nothing | nothing | nothing | nothing | nothing |
| Open | stays Open, items replaced | highlight that chip | Closed; S.1 | "Drop it on a person or on “Code”"; stays Open | arm 250 ms (drag) or 900 ms (click, after the pointer was inside) | Closed, nothing sent | Closed, nothing sent | chips updated in place by D.5 | chips reduced to Shelf | Closed, nothing sent |

In click mode `PickWait` is armed with 12 s at opening and re-armed with 900 ms after the first entry and leave (D.7).

### State table: Prepared batch

`Batch { items: [{ path, name, size, made_by_holm }], text, left_out }`.

| State | Meaning | Next |
| --- | --- | --- |
| Listing | the Packer reads names and sizes, follows no link | Packing if a folder is packed, else Ready or Refused |
| Packing `{ folder, done, total }` | the Packer writes `<folder>.zip` (P.2) | Ready, Refused, Cancelled |
| Ready | every item has its final size; the Offer fits (P.4) | used by S or H, or moved into the waiting list (L.2) |
| Refused(reason) | a limit of BEA-016 or BEA-023; the card names it; ZIPs made so far deleted | gone |
| Cancelled | *Cancel* while packing; the half ZIP deleted | gone |

The batch holds the slot from Packing on.

### State table: Outgoing transfer

`Outgoing { op, kind, target, batch, secret, side, phase, met_at, reached_relay }`; `kind` is `Friend`, `OwnComputer`, `Code`,
`Nearby` or `NearbyToFriend` (the fallback of S.4).

| Phase | Card (sender) | Entered when |
| --- | --- | --- |
| Spacing `{ until }` | the BEA-026 wait text with *Cancel* | the pacer names a later time (S.2) |
| Asking | "Asking X…" | the `files` note goes to the gatekeeper |
| Checking | "Checking if X is available…" | the gatekeeper took the note; the Session meets (M) |
| CodeShown | "Code copied – paste it to your friend" or "Send this code to your friend" | kind `Code`: code made, meeting started |
| Connecting | as Checking | nearby: TCP connect and key exchange |
| WaitAnswer | "X's notch is open / Waiting for them to accept…"; nearby adds "Check code 123456 ·"; code "Your friend is connected / Waiting…" | met and the Offer written |
| Sending `{ sent, total }` | "Sending to X · n%" | the Answer was yes |
| WaitReceived | "Sending to X · 100%" | `04` written |
| Ended(result) | S.6, S.8, S.9 and *When something goes wrong* | any end |

| Phase \ Event | met (`ok`) | try failed | wait over | Answer yes | Answer no | `05` | closed / error | user *Cancel* | Beam off | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Spacing | n/a | n/a | n/a | n/a | n/a | n/a | n/a | Ended(cancelled), nothing sent | Ended(cancelled) | Ended; not queued unless it came from the queue |
| Asking | n/a | n/a | n/a | n/a | n/a | n/a | inbox refused: Ended(`HM-I01`), not queued | Ended(cancelled) | Ended(cancelled) | Ended |
| Checking, CodeShown, Connecting | WaitAnswer, Offer written at once | new try after 3 s, same side (M.4) | S.9 by M.6; nearby: S.4 fallback | n/a | n/a | n/a | as try failed | Ended(cancelled); a queue row stays | Ended(cancelled) | Ended |
| WaitAnswer | n/a | n/a | 90 s after met: as wait over (S.6) | Sending | Ended "X declined"; queue row Declined | `HM-P01` | `HM-R03` by S10 | `06`, Ended(cancelled) | `06`, Ended | `06`, Ended |
| Sending | n/a | n/a | n/a | `HM-P01` | `HM-P01` | `HM-P01` | S10 code; shrunk file: plain text | `06`, close, Ended(cancelled) | as cancel | as cancel |
| WaitReceived | n/a | n/a | n/a (no limit) | `HM-P01` | `HM-P01` | Ended(sent), S.8 | read what has come first; `05` among it is sent, else `HM-R03` | `06`, Ended(cancelled) | as cancel | as cancel |
| Ended | dropped | dropped | dropped | dropped | dropped | dropped | dropped | nothing | nothing | nothing |

### State table: Incoming transfer

`Incoming { op, kind, from, secret, phase, offer, deadline }`; `from` is a friend key, a device, or for LAN and code the
cleaned `Sender`.

| Phase | Card (receiver) | Holds the slot |
| --- | --- | --- |
| Meeting | friend or own: "X is sending you something / Connecting…"; code: "Connecting… / Waiting for the sender" | yes |
| WaitOffer | as Meeting | yes |
| Asking `{ since }` | the question (R.3) | yes |
| Checking | the question stays, buttons inactive (R.5, *proposal*: at most 1 s) | yes |
| Receiving `{ got, total }` | bar with percent and *Cancel* | yes |
| Finishing | bar at 100 % (R.7) | yes |
| AutoNo | none; counted in `declines` (A.1) | no |
| Ended(result) | result card | no |

| Phase \ Event | met / keys agreed | Offer valid | Offer invalid, or none in 10 s (LAN 20 s from connect) | *Accept* | *Decline* or 60 s | `06` | other message while asking | data | `04` | closed / error | own *Cancel* | Beam off |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Meeting | WaitOffer | n/a | n/a | n/a | n/a | n/a | n/a | n/a | n/a | new try within the wait (M.4); wait over: "X is gone…" (friend) or "No sender found…" (code), `HM-R01` text if never reached | Ended(cancelled) | Ended, no card |
| WaitOffer | n/a | own and no danger: Checking (no question); else Asking, chime | closed without Answer, nothing shown; within the wait: new try (M.7) | n/a | n/a | n/a | n/a | n/a | n/a | M.7 retry within the wait, else as Meeting | Ended(cancelled) | Ended |
| Asking | n/a | n/a | n/a | Checking | `02 00`, "Declined / Nothing was saved from X"; pause starts | "Sender cancelled / They cancelled before you responded" | `HM-P01` | `HM-P01` | `HM-P01` | question closes, no error card | as *Decline* | `02 00`, Ended |
| Checking | n/a | n/a | n/a | ignored (600 ms) | 60 s still counts: no | "Sender cancelled" | `HM-P01` | `HM-P01` | `HM-P01` | Ended, no error card | `02 00`, Ended | `02 00` |
| Receiving | n/a | n/a | n/a | n/a | n/a | "Sender cancelled", batch deleted | `HM-P01`, batch deleted | written; beyond the offered size: `HM-P01`, batch deleted | Finishing if every file is complete, else `HM-P01` | S10 code, batch deleted | close, "Cancelled", batch deleted | as own cancel |
| Finishing | n/a | n/a | n/a | n/a | n/a | `HM-P01` | `HM-P01` | `HM-P01` | `HM-P01` | rename failed: `HM-F01`, batch deleted; after `05` went out: not an error | button gone | finishes R.7 (under 1 s), then stops |
| Ended | dropped | dropped | dropped | dropped | dropped | dropped | dropped | dropped | dropped | dropped | nothing | nothing |

In Receiving, "no message complete within 30 s" is an error of the Session (`HM-R03`, S10 order 3). Each file of the batch
goes Pending → Writing (helper file open) → Complete → Placed (free name); any failure deletes every helper file and every
placed file of the batch, in that order, and clears its `Partial` entries.

### State table: Code offer from the clipboard

States None and Shown (20 s, *Receive* / *Not now*, K.2). Shown goes to None on either button, after 20 s, or when the
slot is taken. `own_codes` and `last_code_offered` keep a code from being offered twice.

### State table: Nearby

| State \ Event | Beam on / start | port 47811 taken | addresses change | profile name changes | share view opens | Beam off / `Ending` |
| --- | --- | --- | --- | --- | --- | --- |
| Off | Starting | n/a | nothing | nothing | nothing | nothing |
| Starting | n/a | Off (`NearbyDown`); the rest of Beam works | restart | restart | nothing yet | Off |
| Running | n/a | n/a | `query` at once | if the cleaned name differs: `bye`, new `Id`, `query` | `query` | `bye`, Off |

The Nearby worker also holds the TCP gate's counts and the address pauses of N.7 (60 s after a person's no or the 60 s
question limit; not after an automatic no or a failure).

### State table: Waiting send

Row state is derived; only `Declined` is stored.

| State | Condition | Row |
| --- | --- | --- |
| Waiting | in `SendQueue`, not declined, `SendLater` on | "For X: name / Goes when their Holm is back" with *Don't send* |
| Due | Waiting and the friend was seen online | as Waiting |
| Running | a send was started from it | the transfer card |
| Declined | `Id` in `holm3.json` `Declined` | "X declined" with *Try again* and *Don't send* |
| Paused | `SendLater` off | "Paused (Send later is off)" |

| State \ Event | `FriendOnline` | `QueueAsk` / `QueueNote` | try sent | try no | try failed or cancelled | *Don't send* | *Try again* | friend removed | 7 days | `SendLater` off | `SendLater` on | all files gone | restart |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Waiting | Due | `ping` / `waiting` sent (L.3) | n/a | n/a | n/a | removed (L.7) | n/a | removed, "Not sent: X is no longer a friend" | removed, "Couldn't reach X within a week" | Paused | stays | checked when due | Waiting |
| Due | stays | as Waiting | n/a | n/a | n/a | removed | n/a | removed + message | removed + message | Paused, not started | stays | removed, "the files are gone" | Waiting |
| Running | stays | as Waiting | removed; files Holm made deleted | Declined (saved) | Waiting | try cancelled, removed | n/a | try cancelled, removed | runs to its end, then removed | runs to its end, then Paused | stays | not checked during a try | Waiting (the try did not finish) |
| Declined | nothing | nothing sent | n/a | n/a | n/a | removed | Due, mark cleared | removed + message | removed + message | Paused, mark kept | stays | removed when due | Declined |
| Paused | nothing | nothing sent | n/a | n/a | n/a | removed | n/a | removed + message | removed + message | stays | Waiting, or Declined if marked | removed when due | Paused |

### State table: Phone link

| State \ Event | open | request | progress | all delivered | *Done* | 10 min | 30 min | 15 s after all delivered | new link / Beam off | phone leaves page |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Closed | Open if a private network exists, else "Connect to Wi-Fi first…" (H.1) | refused, no listener | n/a | n/a | n/a | n/a | n/a | n/a | nothing | n/a |
| Open | n/a | served by H.2 to H.12; first one: "Your phone is connected" | "Sending X · n%" / "Receiving X · n%" | Delivered | Closed | Draining if a download or accepted batch runs, else Closed, "The link for your phone expired" | n/a | n/a | Closed | question withdrawn |
| Draining | n/a | new ones 404; running ones go on | continues | Delivered | Closed | n/a | Closed | n/a | Closed | question withdrawn |
| Delivered | n/a | served | served | n/a | Closed | Closed, success text | Closed | Closed, "All files are on your phone" | Closed | nothing |

Receive batches: `{ device, announced: { count, total, first name, up to 32 names }, state: Asked | Accepted | Declined | Done
| Failed }`; one question in the whole app, one open per device, at most 10 open-or-declined per device and 32 per link (H.8).

### State table: Meeting on the transit relay

Owned by the Session; the Desk sees only `Phase` and the end.

| State \ Event | start | resolved | connect ok | connect fails / 5 s per address | `ok` | other answer, close, 200 bytes without LF | `NetworkChanged` / `Resumed` | wait over | `Cancel` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Idle | Resolving | n/a | n/a | n/a | n/a | n/a | nothing | n/a | Gone |
| Resolving | n/a | Connecting (first IPv4 address) | n/a | n/a | n/a | n/a | restart Resolving | Failed (M.6) | Gone |
| Connecting | n/a | n/a | Greeting; `reached_relay` = true | next address; none left: Pausing | n/a | n/a | Pausing (0 s) | Failed | Gone |
| Greeting | n/a | n/a | n/a | n/a | Met | Pausing | Pausing (0 s) | Failed | Gone |
| Pausing (3 s) | n/a | n/a | n/a | n/a | n/a | n/a | Resolving at once | Failed | Gone |
| Met | n/a | n/a | n/a | n/a | n/a | M.7 (receiver) | the 30 s rule of R.6 decides | not limited | Gone |

`side` is made once at start and kept for every try; keep-alive 60 s on every connection.

## When something goes wrong

Codes and their reasons are those of `storage.md` S10; the line `Error <code> · <reason>` shows for 10 s under "Couldn't
send" or "Couldn't receive". What the user can solve gets words instead of a code (BEA-023).

Every failure case this design is built around (F1 to F40 from draft a, F41 to F47 added from the others).

| # | Step | What fails | User sees | Kept | Tried again |
| --- | --- | --- | --- | --- | --- |
| F1 | D.1 | a drop while the slot is taken | no share view | the running transfer | no |
| F2 | P.2 | a file in a folder cannot be read, or fails halfway | the send goes; "n files were left out" | the other files | no |
| F3 | P.2 | a folder over 32 levels, 10,000 files or 10 GiB, also while packing | the card names the limit | nothing sent; ZIP deleted | by the user |
| F4 | P.4 | 1001 items, over 100 GiB, an Offer over 1 MiB in both forms | the limit in plain words | nothing sent | by the user |
| F5 | P.2 | disk full while packing | `HM-F01 · the disk is full` | nothing sent; ZIP deleted | no |
| F6 | S.2 | a second send to one friend within the spacing | the card says it waits, *Cancel* | the send | by itself at the release time |
| F7 | S.3 | the inbox refuses or cannot be reached | "Couldn't send", `HM-I01` with the number | not queued | by the user |
| F8 | S.9, M.6 | the friend's Holm is closed or Beam is off there | "Couldn't reach X right now" (queued) or "isn't available" | the queue entry | L.3, L.4 |
| F9 | M.6 | port 4001 blocked here | `HM-R01`, this network blocks transfers | the queue entry | queue rules, from another network |
| F10 | M.4 | the relay hangs up while waiting or answers something else | nothing | the wait | after 3 s, same side |
| F11 | M.5 | network change or sleep while waiting | nothing | the wait | at once, same side |
| F12 | M.7 | our own lost connection was met | nothing; never "X's notch is open" for the receiver without an Offer | the wait | at once |
| F13 | S.6 | met, then no Answer for 90 s | as F8 | the queue entry | queue rules |
| F14 | S.6, A.1 | a no, also an automatic one | "X declined" | queue entry marked Declined | only by *Try again* |
| F15 | C.2 | the receiver cancels or drops | `HM-R03` | nothing on either side | no |
| F16 | S.7 | a file grows while sent | nothing; the offered size arrives | — | — |
| F17 | S.7 | a file shrinks or vanishes | which file, in plain words | nothing at the receiver | by the user |
| F18 | S.7 | a slow line (10 KB/s) | a slow bar | — | pieces of at most 64 KiB keep each under 30 s |
| F19 | S.7 | the relay holds up to 10 MB, the bar stands at 100 % | nothing | — | no time limit |
| F20 | C.1 | own *Cancel* while sending | "Cancelled"; the receiver reads "Sender cancelled" | nothing at the receiver | no |
| F21 | R.1 | a note older than 45 s, from a stranger, unreadable, clock over 5 minutes ahead | nothing, no Answer | — | the sender's own rules |
| F22 | R.2 | a friend pesters | nothing | — | after the friend's pause |
| F23 | R.2, A | busy, fullscreen, notch hidden | later "X wanted to send you something" | — | — |
| F24 | R.2 | an own computer repeats its note | nothing; the first transfer goes on | the first transfer | — |
| F25 | R.3 | an Offer that breaks transfer 4.4 | nothing; closed without Answer | — | — |
| F26 | R.3 | names with direction marks, reserved names, paths | the safe name | — | — |
| F27 | R.5 | not enough space, Downloads a link or not writable | "Not enough space" with the size, or the folder problem; the sender gets a no | Downloads unchanged | by the sender |
| F28 | N.2 | UDP 47811 taken | nothing; nearby is off | friends and codes work | at the next Beam on or start |
| F29 | R.6, R.7 | disk full or no permission while writing or renaming | `HM-F01` with the reason | no file of the batch | no |
| F30 | R.6 | more bytes than offered, a wrong message, 30 s without a message | `HM-P01` or `HM-R03` | no file of the batch | no |
| F31 | any | the Session worker dies | `HM-X00` | friend: the queue entry; receiver: nothing (R.9 at the next start) | queue rules |
| F32 | R.7 | the free name is taken between choice and rename | nothing; the next number | — | at once, within transfer 3.3 |
| F33 | R.6 | Holm is killed or the power fails while receiving | nothing | no file under a real name; helper files listed in `Partial` | deleted at the next start (R.9, *proposal*) |
| F34 | R.8 | a saved file is moved or deleted before *Open* | a short line; Holm runs on | — | — |
| F35 | R.7 | clipboard busy for a received text | "From X (clipboard busy) · in Downloads" | the text as `.txt` | no |
| F36 | L.2 | the queue cannot be saved | the row, and a line that it may be lost at a restart | in memory | at the next save |
| F37 | L.6 | some queued files are gone | which ones are missing | the others are sent | — |
| F38 | H.1 | no network or no port for the phone | the H.1 texts | ZIP deleted | by the user |
| F39 | H.2, H.12 | a foreign page, wrong `Host`, wrong token, flood | the phone page does not load for them | the link | — |
| F40 | M.1 | `Relay` names a private address | "this relay address is not allowed" | queue entry if friend | not until the setting changes |
| F41 | S.4 | a LAN peer sends a wrong key | `HM-P01` | nothing | no fallback |
| F42 | R.6 | the tag of a message fails | `HM-C01` | nothing of the batch | no |
| F43 | S.7, R.6 | sleep while moving | the 30 s rule ends it: `HM-R03` | receiver nothing | no |
| F44 | L.2 | a ZIP or text cannot be moved into `Later` | "couldn't be kept" | no row | by the user |
| F45 | L | crash while a queued send runs | nothing | the entry stays in `SendQueue` | at the next due time |
| F46 | P.7 | crash while beaming or receiving a text | nothing | no copy: `Beam` and `Text` emptied at the next start | — |
| F47 | any | old Holm on the other side | same codes; it sees `06` or a hang-up as before | — | — |

The code table (BEA-023) is `storage.md` S10; this document adds only plain texts for causes the user can solve (F3, F4,
F17, F27) and hands M.6's typed end to S10 (open point 2).

## Limits

| What | Value | Source |
| --- | --- | --- |
| Items per send, total, Offer size | 1 to 1000, 100 GiB, 1 MiB | BEA-010, transfer 4.3 |
| Data piece | at most 65,536 bytes | transfer 4.1 |
| Gap between messages after a yes | under 30 s | BEA-013 |
| Free space margin | total + 50 MiB on the Downloads drive | BEA-014 |
| Question | 60 s; double click guard 600 ms | BEA-010 |
| Receiver waits for the Offer | 10 s after `ok`; LAN 20 s from connecting | BEA-010 |
| Sender waits for an Answer after `Met` | 90 s (*chapter proposal*) | BEA-004 |
| Meeting waits | friend/own sender 40 s, receiver 25 s, code sender 15 min, code receiver 3 min | BEA-028 |
| Retry, per address, keep-alive | 3 s, 5 s, 60 s | BEA-028 |
| LAN connect + key | 8 s | BEA-009 |
| Own repeat | once, after 10 s | BEA-005 |
| Automatic noes | 2 at once, 5 s each, one try | BEA-011 |
| Friend pause after a no | 30, 60, 120, 240, 300 s; reset after 10 min | BEA-012 |
| Offer spacing to a friend | 15 s, then on average one per 30 s, plus 2 s margin (*proposal*) | BEA-026, FRD-031 |
| LAN gate | 4 before Offer, 1 per address (4 loopback), 60 s after a no, 1 nearby transfer | BEA-012 |
| Nearby | 64 peers, 2 per address, 3 min age, 6 chips, answers 1 per address per 2 s and 10 per s | BEA-008, transfer 2 |
| Folder | 32 levels, 10,000 files, 10 GiB | BEA-016 |
| Text | 1,048,576 bytes | BEA-017 |
| Cards | result 5 s, saved 8 s, error 10 s; code offer 20 s | BEA-013, BEA-007 |
| Code text search | 10,000 characters | BEA-007 |
| Send later | ask every 15 min for 2 h, then hourly; note after 5 s, then 6 h; tries 30 s apart; 7 days | BEA-019 |
| Answering | `ping` 30 s, `waiting` 24 h, once per friend per 10 s | BEA-027 |
| Phone link | 10 min soft, 30 min hard, 15 s after all delivered; 16 connections, 4/6 per address; head 16 KiB in 5 s; write 10 s; upload idle 60 s; 10 batches per device, 32 per link; token 16 bytes | BEA-020, BEA-021, BEA-029 |
| Progress events | 10 a second | architecture 4.3 |
| Threads | 2 per transfer, 2 per automatic no, 1 + up to 16 for the phone link | architecture 3.2 |

## Windows and Linux

- Downloads: Windows the user's known folder wherever it was moved; Linux `XDG_DOWNLOAD_DIR`, else `~/Downloads`. Free
  space is measured on the drive that holds it on both.
- The `:Zone.Identifier` mark exists only on Windows.
- *Show* selects the file; a Linux file manager that cannot select opens the folder (`platform-linux.md`).
- Clipboard and the marks for private content differ by system (`platform-windows.md`, `platform-linux.md`).
- Chime: Windows falls back to a system sound; Linux without a sound player is silent.
- Firewalls: Windows may ask once for the nearby and phone ports; on Linux an active firewall must allow them. Holm
  cannot see a blocked phone link.
- Drag and drop from Wayland file managers: not known in 2.10.1; the UI toolkit test of `overlay-window.md` decides.
- Nothing in this document is hidden on one system.

## Tests

Core tests are event lists with fake time (no sleeping). Session tests run two Sessions over a local socket pair or a
local test relay that pairs like the published source (architecture 8.1). Never the public relay.

| Test | Proves |
| --- | --- |
| Slot table: every cell as an event list | state table *Slot*; BEA-013 "one at a time" |
| Waiting send table: every cell, with a restart between steps | BEA-019 acceptance lines 1, 2, 5 |
| Fixture `SendQueue` written by 2.10.1, also with a text | BEA-019 lines 3, 4 |
| Share view: chip order, hint lines, highlight kept when a friend comes online, 250 ms close, Beam off | BEA-002 all lines |
| Click mode: two files to a friend; enter and leave → closed after 900 ms | BEA-003 |
| Two Sessions, friend path, accept: identical bytes in Downloads | BEA-004 line 1 |
| Test relay where nobody comes: queued after 40 s with the text; clock 6 min fast: receiver ignores | BEA-004 lines 2, 3 |
| Own computers: `photo.jpg` saved without asking, `setup.exe` asks; receiver reaches relay after 12 s, repeated note ignored, transfer succeeds | BEA-005 lines 1, 2 |
| Code: send and receive; 15 minutes pass → "The code expired" | BEA-006 |
| Code in `hey, holm beam code: wn-…` offered once; `XWN-…` not; by hand with ordinary text and while busy | BEA-007 |
| Nearby: transfer 2.5 vectors; 3 peers from one address → 2; name change → new entry in 2 s | BEA-008 lines 3, 4 |
| Packet capture without profile name has neither full nor login name | BEA-008 line 2 |
| LAN with blocked port and one friend " lena " → friend path; two friends "Noah" → none | BEA-009 line 2 |
| 60 s question → sender "declined", Downloads unchanged; `06` closes question; R1 to R9 offers → no question; 10 s without offer → free; `holiday`+U+202E name | BEA-010 lines 1 to 3, 5, 6 |
| Fullscreen receiver: automatic no within 5 s, missed line after; Beam off: sender queued after 40 s | BEA-011 |
| LAN no then resend in 60 s → nothing; silent connections fill 4 places, real sender after 20 s; second peer turned away | BEA-012 |
| Receiver cancel → no files, sender `HM-R03`; sender cancel → "Sender cancelled"; silent sender → error after 30 s; growing log file sends offered size; confirm and hang up at once → "Sent" | BEA-013 lines 1, 3, 5, 6 |
| Transfer 3.4 vectors on both systems; file 3 of 5 breaks → none stays; 11 of 10 bytes; link `a.txt` | BEA-014 lines 1 to 6 |
| Linux full `/home`, empty `/` → "not enough space" | BEA-014 line 7, **real system** |
| Dangerous check on `setup.exe`, `README`, renamed program, mixed batch both orders; deleted file *Open* | BEA-015 |
| ZIP of `Trip` with `a/b.jpg` → `Trip/a/b.jpg`, link left out; 1 locked of 10 → 9 and a count; cancel → no ZIP; ZIP with `../evil.txt` not unpacked | BEA-016 |
| Text "hello" to clipboard; `BeamText` off still allows sending; umlauts, emoji, CR LF and LF | BEA-017, BEA-018 |
| Phone: two files downloaded → "All files are on your phone", closed 15 s later; download started at minute 9 finishes | BEA-020 lines 1, 2 |
| iPhone plays and seeks a video | BEA-020 line 3, **real phone** |
| Phone receive: every BEA-021 line with a test HTTP client (yes for 10 bytes, `evil.exe` second, other device, second batch, 12-minute upload, user agents) | BEA-021 |
| Chime once per question, also in quiet hours | BEA-022 |
| Error mapping: inbox 429, 1001 files, 1000 files of 250 Chinese characters to a 2.10.1 receiver, deleted file | BEA-023 |
| `Relay` `10.0.0.5:4001` → not allowed; test relay by name on both sides works | BEA-024 |
| Achievements: 3 files 2 MiB → +3, +2; declined → nothing | BEA-025 |
| Three sends to a 2.10.1 friend at once → 0, 15, 30 s, fourth at 60 s, chat after still arrives | BEA-026 |
| 2.10.1 with a waiting file, new app starts → asked within a minute; 25 h `waiting` or stranger → no `here` | BEA-027 |
| Test relay: port blocked → `HM-R01` text on both sides and for codes; drops first connection → succeeds; sender loses network while waiting with a code, then back → file arrives, card never says someone is there | BEA-028, SRV-030 |
| Phone link: wrong token, foreign `Origin`, wrong `Host`, upload to a send link, `..` and index 2 of 1, headers on every answer, `page.html` only as attachment, idle connections then a real phone | BEA-029 |
| Question with `photo.jpg` + `setup.exe` warns; LAN says not verified | BEA-030 |
| Folder `notes` in `Later` stays, unused 32-hex folder goes; killed while beaming text → no copy left in `Text` | BEA-031 |
| Clipboard history Beam button → friend offered that text, local clipboard unchanged | BEA-032 |
| Beam off during a transfer: transfer ends, no Holm port open, phone link stops loading; UDP 47811 taken → friend and code work | BEA-001 |
| Every path against 2.10.1 in both directions (friend, own, code, LAN, text, cancel) | BEA-004..010, 013, 017 compatibility lines, **two real systems** with the reference job of `ci.md` |

## Not in this document

- Byte layouts: `formats-transfer.md`, `formats-channel.md`, `formats-notes.md`, `formats-files.md`.
- The pacer, `Pace` and `LastNo`, strikes against a friend and silencing (CRY-022 to CRY-024, FRD-031): `relay.md`,
  `friends.md`; this document only asks and reports.
- Presence, `here` handling beyond BEA-027, own-device reports: `friends.md`.
- Streams and calls, which share the transit relay, the automatic-no places and spacing: `streams-and-calls.md`.
- The dangerous-file list, error code table, private temporary folders, `Later` start-up clean-up order: `storage.md`.
- Dialling, address rules: `dialler.md`. Card layout, which card wins: `notch-cards.md`. The Beam settings page: `hub.md`.
- Left open: the exact random part of a beamed text's file name (vector M2 shows one form; not checked against 2.10.1);
  the `Partial` member (open point 1); the plain UTF-8 Offer (open point 4); the margin of the spacing (*proposal* 2 s); a way over port 443
  (BEA-028 option b, a later project; the meeter is the one place it would be added).
- **Why this merge.** Draft c is the base: five parts and one slot cover every feature with the fewest pieces. Draft a
  brought the failure list (F1 to F40), the `Resumed` retry, the relay log rule and the plain UTF-8 Offer; draft b the state
  table of every part, the `Partial` member and the shared `declines` owner. Not taken: a's own `ReceivingIn` member
  (one folder only, so it cannot clean a batch that spans folders; b's path list can); b's 120 s memory of seen secrets
  (a note older than 45 s is ignored anyway, so c's 45 s is enough); a's separate outgoing and incoming tables (b's cover
  the same cells with the card texts). Order of choice by ONBOARDING section 5: no data lost, works with 2.10.1, looks as
  2.10.1, fewest parts.
