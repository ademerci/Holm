# Transfer (Beam)

Merged from three independent drafts (a: from the failure cases, b: from the data and its states, c: from the fewest
parts); c is the base, the failure table comes from a, the state tables of each part from b. Binding: `docs/design/README.md`
sections 3 and 5, `docs/architecture.md`, `docs/open-decisions.md`, `formats-transfer.md`, `formats-channel.md`,
`formats-notes.md`, `formats-files.md`, `events-and-effects.md`, `storage.md`, `dialler.md`. Byte layouts are never repeated
here; a section sign like "transfer 4.4" means that section of `formats-transfer.md`, "channel 5" that of
`formats-channel.md`. Values marked *proposal* are guesses that the planner must confirm.

**Open for the planner**

1. **Texts with no wording in a chapter or in 2.10.1** (owner): the spacing wait (S.2; `friends.md` P4 proposes "Sending in
   {n} s"), the file that shrank or vanished (S.7, *proposal* "“{name}” changed while it was being sent"), the missing files
   of a waiting send (L.6, *proposal* "Not sent, the files are gone: {names}"), the count of files left out of a ZIP (P.2,
   *proposal* "{n} files were left out"), the blocked relay (M.6, *proposal* "This network blocks the connection that
   transfers need – try another network, or send to someone nearby"), the profile name suggestion on the Beam settings page (N.6), the question's warning lines (R.3, *proposals*
   "Includes a program: {name}" and "Nearby, not verified").
   Also *proposals*: folders left out with `SendFolders` off "Folders weren't sent – zip them first" (P.1); over the send
   limits "Too many files / At most 1000 at once", "Too big / At most 100 GB at once", "Too many long names / Send fewer
   files at once" (P.4); over a folder limit "“{name}” is too big to send / At most 32 levels, 10,000 files and 10 GB"
   (P.2); "Couldn't keep it for later" (L.2); "It may be lost if Holm restarts" (F36); "That file is no longer there"
   (R.8); "Not enough space / {size} needed", size = the offered total (R.5).
2. **The 90 s of BEA-004** (the sender ends a met transfer with no Answer) is a chapter *proposal*, not in 2.10.1. Built (S.6),
   because a dead connection after `ok` would otherwise hold the one slot for ever. An old receiver sees nothing different.
3. **BEA-010 and BEA-028 disagree for a friend or own computer.** BEA-010 wants the notch free once a receiver has heard
   nothing for 10 s; BEA-028 wants it to close and try again. Built as BEA-028 (M.7): the connection ends after 10 s, the
   notch is free when the wait is over (25 s; a code receiver 3 minutes). For a LAN receive there is no retry: the
   connection ends 20 s after connecting (R.3) and the notch is free at once.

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
| BEA-003 | Steps D.7 to D.9 (click to choose, Beam page) |
| BEA-004 | Steps S.1 to S.9, path *friend* |
| BEA-005 | Steps S.1 to S.9, path *own*; R.2 (repetition, auto-accept) |
| BEA-006 | Steps S.1 to S.9, path *code*; K.1 |
| BEA-007 | Steps K.2 to K.5 |
| BEA-008 | Steps N.1 to N.6 |
| BEA-009 | Steps S.3 (path *LAN*), S.4 (fallback); N.7 |
| BEA-010 | Steps R.1 to R.5 |
| BEA-011 | Step R.2 (cannot ask), A.1 to A.3 (automatic no, missed line) |
| BEA-012 | Steps R.2 (pause), R.3 (what counts as a no), N.7 (LAN gate) |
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
| BEA-027 | Steps L.9, L.10 (`here` is sent by `friends.md` O3) |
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
| **Nearby** | `holm-net`, the nearby thread (UDP), an accept thread and one thread per gated connection (at most 4) | UDP discovery and the TCP listening socket with its gate | while Beam is on |
| **Phone link** | `holm-net`, one listening thread and one thread per accepted connection | the small HTTP server of BEA-020, BEA-021 | while a QR code shows |
| **Packer** | a job (architecture 3.2), code of `holm-net` (`crates.md` E1 rule 7) | lists dropped paths, packs folders into ZIPs, writes a beamed text to a file, runs the dangerous-file check | per drop or per received batch |

The Session is the same code for all four ways two Holms meet. Only its first stage, the **meeter**, differs:
`Transit { secret, wait }` for friend, own computer and code; `LanDial { address, port }` for a nearby send;
`LanAccepted { conn }` for a nearby receive. After the meeter, both roles run the channel (channel 7) and the
conversation (transfer 4) identically, except `LanAccepted`: there Nearby has already agreed the key and read the Offer.
`holm-net` keeps, under the number `conn`, the socket, the channel with its keys and message counters, and the bytes read
past the Offer. `Start` takes them out; the Session neither agrees a key nor reads an Offer again and begins by waiting for
`Answer`. `Nearby(Drop { conn })` removes and closes them.

### Desk state (memory, main thread)

| Value | Type | Notes |
| --- | --- | --- |
| `slot` | `Slot` | the one transfer of the whole app (BEA-013); states in *Steps*, state table *Slot* |
| `share` | `Option<ShareView>` | the open share view: items, title, chips in order, highlighted chip, hint, mode (drag or click) |
| `nearby` | list of `Peer { id, name, address, port, seen: Mono }` | copy of Nearby's table, sent on change |
| `own_codes` | set of code texts | codes made in this run, never offered back (BEA-007) |
| `last_code_offered` | text or none | the last code the notch offered to receive |
| `repeats` | map secret → `Mono` | own `files` secrets seen in the last 45 s (BEA-005: a repetition carries the same secret, as 2.10.1 sends it) |
| `used` | set of secrets (hashes suffice) | secrets with which this run has started to write a frame (`formats-channel.md` 7.5.3); memory only, kept until Holm ends; the Sessions read and add to it |
| `declines` | count 0 to 2 | automatic noes running, shared with streams and calls (BEA-011). A place for Beam's own Session is freed at its `Ended`; a place granted to streams or calls is freed by their fact `ReturnDecline` |
| `picking` | none, or the friend or nobody a file dialog was opened for | one dialog at a time; `PickFiles` while set is ignored |
| `saved` | card `id`, paths, dangerous or not | what *Open* and *Show* of the last saved card act on; kept after the slot is free, until the next one |
| `missed` | ordered map sender → name, "(LAN)" flag | missed offers to show once the notch can show (BEA-011) |
| `queue` | list of `WaitingSend` | memory copy of `SendQueue` plus the `Declined` marks |
| `phone` | `Option<PhoneLink>` | the open link, its files or its batches; it does **not** take the slot |

### On disk

| What | Where | Owner of the format | Written |
| --- | --- | --- | --- |
| Switches `AirDrop` (*Beam*), `SendFolders`, `BeamText`, `SendLater`, setting `Relay` | `settings.json` | `formats-files.md`, `storage.md` | by the Hub; read here |
| `SendQueue` | `settings.json` | transfer 5 | after each change of the queue (queued, asked, noted, removed), through `Disk::Save` |
| Packed folders and texts of waiting sends | `Later/<Id>/` | transfer 5.2, `formats-files.md` 10.3 | by the disk thread, when a send is queued (`Disk::KeepLater`) |
| `Declined` | `holm3.json` | `storage.md` | when a friend declines a waiting send, cleared on *Try again* or removal |
| Pace of offers per friend, last "no" per friend | `holm3.json` `Pace`, `LastNo` | `relay.md` | by the pacer of `relay.md`; read here |
| ZIPs and texts being sent now | private temporary folder, purpose `Beam` or `Text` (`formats-files.md` 10.4) | this document | by the Packer; deleted when the send ends |
| Received files | Downloads (BEA-014 *Platform*) | transfer 3 | by the Session, step R.7 |
| Running receives and phone links, for clean-up | `holm3.json` `Partial`: list of `{ Folder, Token, Since }`, `Token` 12 random hex digits | `storage.md` S8 | entry written before the yes goes out; removed when the batch or link ends; read at start (R.9) |

Lost at the end of the program: the slot, the share view, the nearby table, the phone link, missed lines, own codes,
repetition secrets. A running transfer ends with the program; its receiver keeps nothing (step R.6). A running send to a
friend that was in the queue stays in the queue (BEA-019).

## Inputs and outputs

All types are in area `Beam` of `events-and-effects.md`. `OpId` ties every answer to its effect.

**Intents** (from the UI): `ChipHovered(chip or none)` (during a drag the UI hit-tests the point of `DragOver` against the
chips it draws; the point is in device pixels from the notch window's top left), `ChipChosen(Chip)` (click mode), `PickFiles { to: friend key or none }` (with `to`, the chat's "+", the picked files go to that
friend, D.8), `Picked { paths }` (no paths: the dialog was cancelled or could not open), `BeamText(clipboard)` (the menu
entry), `ReceiveWithCode`, `ReceiveFromPhone`, `PhoneDone`,
`PhoneCopyLink`, `DontSend(Id)`, `TryAgain(Id)`. The buttons of a card (*Accept*, *Copy*, *Decline*, *Cancel*, *Receive*,
*Not now*, *Open*, *Show*, *Don't send*, *OK*) arrive as `CardAnswered(kind, id, n)`.

**Events** (from workers and other areas):

| Event | From | Meaning |
| --- | --- | --- |
| `Platform::DragEntered { paths, from_holm }` | `DragDrop` | a drag reached the notch, once per drag, with the paths (none for a drag without files) |
| `Platform::DragOver { point }`, `DragLeft`, `DropOffered { paths, from_holm }` | `DragDrop` | the drag moved, left, was dropped; the target of a drop is the highlighted chip, none = beside the chips (a `point` that a backend adds to the drop is not used) |
| fact `SendFiles { paths }` | `tools-outside.md` | *Send* on a screenshot card (TLB-008); opens the share view in click mode (D.8) |
| fact `BeamEntry(text)` | `tools.md` | the Beam button of a clipboard-history entry (BEA-032) was pressed; same way as *Beam text* (P.5) |
| `DiskEvent::PermitChanged` | disk thread | whether the write permit is `Open` (O.4) |
| fact `CallsBusy(bool)` | `streams-and-calls.md` | an invitation or a call waits for its answer; while true the notch cannot ask (R.2) |
| fact `AcceptClicked` | `streams-and-calls.md`, and this document | an offer, stream or call was accepted: *Cancel* on a card does nothing for 600 ms after the last one (CAL-001) |
| `TextSaved(op, path or none)` | Job | answer to `SaveText` |
| `UpdateInstalling(bool)` | `update.md` | O.3 |
| `Prepared { op, items, left_out, missing, refusal }` | Packer | listed and packed items, or why nothing can go; `left_out` is a count, `missing` the names of given paths that do not exist |
| `Packing { op, name, done }` | Packer | at most 10 a second while packing; `name` is the folder's name, or "{n} folders"; `done` 0 to 1 over all folders of the send |
| `DownloadsFolder { op, path }` | Job | answer to `Downloads(op)` |
| `Cleaned(op)` | Job | answer to `CleanStart` |
| `DiskEvent::Kept { op, paths }` | disk thread | files were moved into `Later/<id>/`: their new paths in the order of `files`, which the queue entry stores; none: they could not be |
| `Checked { op, dangerous: bool }` | Packer | dangerous-file check of a received batch |
| `Phase { op, phase }` | Session | `Connecting`, `RelayReached`, `Met { check_code }`, `Offered`, `Asked(Offer)`, `Answer(bool)`, `Moving`, `Finished` |
| `Progress { op, bytes, total }` | Session | at most 10 a second |
| `Received { op, saved: Vec<path>, text }` | Session | receiver: batch complete; `text` when it was a text kept in memory |
| `Ended { op, end }` | Session | final: `Sent`, `Received` (receiver, after the event `Received`), `BadOffer` (receiver: the Offer broke transfer 4.4; the card goes without a word), `Declined`, `SenderCancelled`, `Cancelled`, `Failed(TransferError)`, `NobodyCame { reached_relay }`, `DialFailed` (LAN, S.4), `AddressRefused` (M.1); `TransferError` is `Stalled` (30 s without data after `Met`, S10 row 3), `Reset` (5), `BadTag` (6), `BadData` (7), `Closed` (8), `NoPermission` (12), `DiskFull` (13), `Io` (15), `Other(name)` (16), `FileChanged(name)` (S.7, plain words) and `Folder` (Downloads is a link or not writable, shown as row 12) |
| `Peers(Vec<Peer>)` | Nearby | the table changed |
| `LanOffer { conn, address, name, check_code, offer }` | Nearby | a nearby connection passed the gate, agreed the key and sent a valid Offer; `conn` is Nearby's own number for the waiting connection |
| `NearbyDown` | Nearby | UDP 47811 could not be bound or the TCP listener could not be opened; nearby is off |
| `PhoneEvent { op, kind }` | Phone link | `Listening { url }`, `OpenFailed(NoNetwork / CannotListen)`, `Visited`, `FileProgress`, `FileDelivered(i)`, `AskBatch(Batch)`, `UploadProgress`, `Uploaded(path)`, `UploadFailed`, `Left` |
| `NoteForArea { note: files, sender, secret, device, sent_at, ticket, waited }` | `friends.md` D4 | an opened `files` note; `ping` and `waiting` are answered by `friends.md` |
| `Posted`, `Later { at, status }`, `PostFailed(Network / Status(n) / Bug / Stopped)` | `relay.md` | the answers of the fact `PostAnswer` to `SendNote` (written `Relay::Post` here); `status` is set when the inbox itself answered so |
| `Written`, `SaveFailed` | Disk | answer to the save of `Partial` |
| `ClipboardFormats`, `ClipboardRead`, `ClipboardWritten`, `PathExists`, `FreeSpace(Option<bytes>)` | Platform | answers to the Platform effects (`tools.md` names the clipboard and path ones) |
| `FriendHeard(key)` | `friends.md` | any sign of life from a friend |
| `FriendRemoved(key)`, `FriendsChanged` | `friends.md` | friend list, status, online dot and own computers are read from that state in the core; `FriendsChanged` also covers a change of those |
| `TakeDecline` (answered with `DeclineGranted(bool)`) | core fact table | streams and calls ask for a place of `declines`; Beam grants or not |
| fact `ReturnDecline` | `streams-and-calls.md` | an automatic or clicked no of a stream or call has ended; `declines` -1 |
| fact `TidyDone(moved)` | `first-start.md` | the send queue may start (L.4) |
| `ClipboardCode(text)` | `tools.md` | a copied text held a Beam code, first in the order of FRD-030 |
| `NotchCanShow(bool)`, `ShareViewEnded`, `CardShown(kind, id, sound)`, `CardRefused(kind, id, why: Refusal)`, `CardAnswered(kind, id, n)`, `CardTimedOut(kind, id)`, `CardDismissed(kind, id)`, `CardVisible(kind, id, bool)` | `notch-cards.md` | whether a queued send or a code offer may show; the share view ended; the card was shown, refused or answered; a phone question stopped or started being drawn |
| `NetworkChanged`, `Resumed` | platform | IP addresses changed; the computer woke |
| `SettingsChanged(names, origin: User or Synced)`, `ProfileNameChanged` | Hub (`hub.md`), `friends.md` | |
| `Timer(Beam(key))` | scheduler | keys: `NoAnswer(op)`, `QuestionEnd`, `OwnRepeat(op)`, `Pace(op)`, `QueueAsk(friend)`, `QueueNote(friend)`, `QueueNext`, `QueueExpiry`, `PhoneSoft`, `PhoneHard`, `PhoneDelivered`, `PhoneQuestion` |
| `Ending` | system | |

Meeting waits are timed by the Session's own clock; the share view's 250 ms, 3 s, 900 ms and 12 s and the hiding of cards by
`notch-cards.md`.

**Relay tickets.** A `files` note changes nothing on disk, so the Desk answers `Relay::Done(ticket)` in the same call that
handles it, whatever it decides (also ignored or automatic no). It never uses `Hold`: a note older than 45 s is worthless, and a
send that was lost this way is repeated by its sender.

**Effects:**

| Effect | Target | Meaning |
| --- | --- | --- |
| `Prepare { op, paths, folders_as_zip, sender }`, `PrepareText { op, text, sender }`, `Discard { paths }` (temporary folders only), `Check { op, paths }`, `SaveText { op, text, token, folder, from }`, `CleanStart { op, partial }`, `Downloads(op)` | Job | Packer work; `SaveText` writes a received text by R.7; `CleanStart` is R.9 and the emptying of `Beam` and `Text`; `Downloads` asks the backend's `known_folder` for Downloads (the core cannot) |
| `Start { op, role, meeter }` | Session | start one transfer. `role` is `Send { items, text, sender }` or `Receive { helper_token, text_to_memory, auto_no }`; `sender` is the Offer's `Sender` (transfer 4.3: the profile name, or `Holm`); `meeter` is `Transit { secret, wait, relay }` (`relay`: the setting `Relay` as stored; `secret`: 16 bytes the Desk makes, `crypto.md` F15; the Session derives the relay token from it and makes the 8-byte `side` itself), `LanDial { address, port }` or `LanAccepted { conn }`; developer builds also `Pipe(other op)` (M.3) |
| `Answer { op, yes, folder }` | Session | `folder` is the Downloads folder, with a yes only; `02 01` or `02 00`; a no may be given before the Offer is read and is sent once it is |
| `Stop(op)` | Session | say goodbye and close: a sender whose Offer is out sends `06`, a receiver that has not said yes sends `02 00`, if the channel is up. When the session thread registers its socket it gives the closing time: the goodbye cap, 2 s (`events-and-effects.md` E.6) |
| `Cancel(op)` | Session, Job, Phone | shut the socket or stop the job |
| `Disk::KeepLater { op, id, files }`, `Disk::DropLater { id }` | Disk | move files into `Later/<id>/` (copy, then delete, where it is another file system); delete that folder (L.7). Only the disk thread writes the data folder (`storage.md` S2) |
| `Nudge(op)` | Session | the network changed: drop the open try and start a new one now |
| `Nearby(Start { name } / Stop / Rename { name } / Query / Declined { address } / Drop { conn })` | Nearby | |
| `Phone(Open { files, secret } / OpenReceive { folder, token, secret } / Answer { batch, answer: Yes / Declined / NoSpace } / Close)` (`secret`: the 16 bytes of the address, H.2; `token`: that of `Partial`) | Phone link | |
| `Relay::Post(note)`, the fact `SendNote` | relay gatekeeper | the `files` note, class `offer` |
| `Disk::Save(settings)`, `Disk::Save(holm3)` | Disk | |
| `ReadClipboardFormats`, `ReadClipboard`, `WriteClipboard(.., None)`, `Open(path)`, `ShowInFolder(path)`, `CheckPaths(paths)`, `FreeSpace(folder)` | Platform | |
| `PickFiles(op)` | UI | the system's file dialog; its result is the intent `Picked` |
| `Sound::Chime` | Sound | BEA-022 |
| facts `Card(Request)`, `CardDone(kind, id)`, `Popout(Request)`, `PhoneLink(..)`, `ShareDrag(Over { from_shelf }, Left, Dropped)`, `TargetPicking(Some { after_dialog } or None)` | `notch-cards.md`; `PhoneLink` also `update.md` and `tools-outside.md` | task cards, quiet lines and short messages, the phone view, the share view |
| fact `ShelfAdd(paths)` | `tools.md` | the Shelf chip was chosen (its step I1) |
| fact `ShareViewOpened` | `friends.md` | the share view opened (D.3) |
| facts `BeamOff`, `BeamOn`, `SentForAchievements { files, mib }`, `Busy(bool)`, `OfferDeclined(key)`, `AskFriend(key)`, `TellWaiting(key)`, `DevicesWanted`, `DeclineGranted(bool)`, `SendFailed(key)`, `DeviceSendFailed(id)`, `AcceptClicked` | core fact table | heard by relay, friends, chat, calls, streams, hub, notch-cards (`AcceptClicked`: here and `streams-and-calls.md`); `Busy` also by `update.md` and `tools-outside.md` |

The pacer is asked inside the core (`Relay::Ask { to, class } -> Go | Wait(at)`, `relay.md` P2); a friend's no is told with `no(friend, now)` on the handed `Pacer` (P4; files, streams and calls share one pause). `Busy(true)` means the slot is not Free.

**Views** (shape rules in `view-models.md`; every row and chip carries its id, never its position):

| View | Holds |
| --- | --- |
| Share view | title, hint line, chips `{ id, kind, label, tooltip, initials or picture, online dot, highlighted }` |
| Card | kind, title, second line, percent or none, buttons (table *Cards* below) |
| Waiting rows | `{ send id, title "For X: name", second line, buttons }` (L.10) |
| Beam page | `{ can_pick }`, the capability `FileChooser`; the texts are fixed (D.9) |
| Phone view | QR code of the link, title, second line, status line, *Done*, *Copy link* (H.13) |

**A card that cannot show.** `CardRefused` for a sender's card, or for any card of a transfer the user started (also a
receive by code), stops nothing: the Desk sends the current card again with every change and on the next
`NotchCanShow(true)`. A running card that a call card replaces comes back by itself (`notch-cards.md` 4.2). A question for
an offer from somebody else is refused as in R.2.

**Cards.** Every card fact carries the `id`; one `id` per transfer, so its progress and result use the same one.
`CardDismissed` is handled as `CardTimedOut`: the card is gone and nothing else changes (a question still ends by its
timer, a running transfer goes on). A change of kind sends `CardDone` for the old card, then the new request, in the same call, so no queued card gets between (`notch-cards.md` 4.7). A second `CardShown` for an `op` that already has a Session starts nothing.

| Card | Kind | Buttons | `waits` / `running` | Stays |
| --- | --- | --- | --- | --- |
| Sender: packing, spacing, asking, checking, code (second line: the code itself), notch open, sending | `Transfer` | *Cancel* | no / yes | while it runs |
| Receiver before the question, offer from a friend, own computer or LAN | `FileOffer` | *Cancel* | no / yes | while it runs |
| Receiver by code, before the question and the question | `Transfer` | *Cancel*; question *Accept* (*Copy*), *Decline* | question yes / no; before: no / yes | until answered |
| Question, friend or LAN (own computer only when it asks) | `FileOffer` | *Accept* (*Copy*), *Decline* | yes / no | until answered |
| Receiving (percent); renaming (no button) | `Transfer` | *Cancel* | no / yes | while it runs |
| Result, error | `Transfer` | *OK* | no / no | 5 s; error 10 s |
| Saved | `Transfer` | *Open*, *Show* (R.8); if a file is dangerous no *Open*, and *OK* beside *Show* | no / no | 8 s |
| Queued for later (S.9), also with a blocked or refused relay (texts: M.6) | `Transfer` | *Don't send*, *OK* | no / no | 8 s; with a blocked or refused relay 10 s |
| Code copied | `CodeOffer` | *Receive*, *Not now* | no / no | 20 s |
| Phone question | `PhoneQuestion` | *Accept*, *Decline* | yes / no | 60 s visible |

**Icon and buttons.** The `icon` of a card about a friend or own computer is that friend's picture or initials in their colour
(own computer and LAN or code sender: initials), on the question and while asking, meeting and moving. Otherwise a symbol:
folder (packing), Beam (code, LAN send), check (success), cross (failure, declined), clock (queued). No Beam button is marked
`stays`: the next state arrives as a new card request. The second line of *Asking*, *Sent* and *declined* cards is the summary
`name · size`, or `n files · size`; of *Checking* "Waiting for their notch to answer".

**Line or card.** `Popout`s of kind `TransferLine` are the messages that start nothing or have no transfer card: the
missed line (A.3), "Drop it on …", "A text can't go on the shelf", "Nothing to send", "Folders can't be sent – zip them
first", "Wait until the current task finishes", the text refusals of P.5, the phone link failures of H.1 and the removal
messages of L.5 to L.7. A limit of P.2 or P.4, a packing error and "Couldn't keep it for later" are error cards
(`Transfer`, *OK*, 10 s). A peek is not drawn while a card shows (`notch-cards.md` 3.3), so what concerns a running send
stands on its cards: the second line of every later card of that send, after the summary, gets " · " and "{n} files were
left out", "Folders weren't sent – zip them first" or "Not sent, the files are gone: {names}".

## Steps

### D. The share view (BEA-002, BEA-003)

1. **Open.** `DragEntered` with files opens the share view and sends `ShareDrag(Over)` (title `Send “name”` or
   `Send N files`; with Beam off only the name). `ShareDrag` goes out only for drags with files; `from_shelf` is
   `from_holm`. No view opens when refused: `from_holm` (a drag off the shelf), `slot` is not Free, `CallsBusy` is true, a phone link shows, or the drag holds no files (BEA-002). A notch hidden for fullscreen has no window, so no drag reaches it.
   With Beam off only the Shelf chip exists. The Shelf chip, on a drop or clicked after picking files, sends `ShelfAdd(paths)` and closes the view: no `Prepare`, no
   slot. This document owns the share view and the drop with Beam on and off.
2. **Chips**, in this order: every friend (star badge, green dot when online; in the order of `Friends` in the file),
   own computers (FRD-019; by name, letter case ignored, then device id), 6 nearby
   peers as `Name (LAN)`, Phone, Shelf, Code. A peer whose name equals an own computer's name, blanks and case
   ignored, is left out first; of the rest the first 6 by name (letter case ignored) show. A peer never gets a friend's picture or colour, only initials (FRD-028).
   Tooltips: a friend's status text; "Your device, signed in to your Holm account"; "Unverified device on this local network
   — check the 6-digit code when sending".
3. **Ask again.** Every opening sends `Nearby(Query)` and the fact `ShareViewOpened`, on which `friends.md` (O2) asks the
   first 8 friends for their presence (FRD-013 limits it to once a minute per friend).
4. **Hint line**: the first that matches of BEA-002's five lines, texts as there; the friend count changes live.
5. **Stable chips.** A new chip list replaces the old one only if the set differs by BEA-002's "same" rule; otherwise only
   dots and the count change, so the highlighted chip stays under a still pointer.
6. **Close.** Beam passes each `DragOver`, `DragLeft` and drop on as `ShareDrag(Over, Left, Dropped)`. `notch-cards.md` ends the view 250 ms after `DragLeft`, or after 3 s without any drag sign (moving between
   chips is not leaving), and reports `ShareViewEnded`. A drop beside the chips closes the view and shows "Drop it on a person or
   on “Code”" (Beam off: "Drop it on “Shelf” to keep it here"). Nothing usable: "Nothing to send". Nothing is sent in either case.
7. **Click mode.** `PickFiles` opens the system's file dialog (files only, several) and sends no fact yet. When `Picked`
   brings paths, the view opens in click mode and `TargetPicking(Some { after_dialog: true })` is sent, so the 12 s of
   BEA-003 start when the dialog has closed. Where the capability `FileChooser` is `Missing`, `PickFiles` is not offered. Entries without a local path are
   skipped. The view shows hint 1. When it closes without a pointer is timed by `notch-cards.md` (its share step).
   A closed click-mode view sends `TargetPicking(None)`; a cancelled dialog sends nothing. A click beside the chips does
   nothing. Opened from the right-click menu with the pointer off the notch, the view closes after 900 ms unless the
   pointer arrives, as 2.10.1.
8. The same view opens for `SendFiles` (screenshot card) and for a beamed text (P.5; title "Send the copied text", with Beam
   off "the copied text"), in click mode, with
   `TargetPicking(Some { after_dialog: false })`. The chat's "+" is
   `PickFiles(friend)`: on `Picked` no view opens, no `TargetPicking` is sent and the send to that friend starts at P.1
   (CHT-032). `PickFiles` without a friend, `SendFiles` and a beamed text do nothing while D.1 would refuse a view (a taken
   slot, `CallsBusy`, a phone link), as 2.10.1; the chat's "+" answers as P.1 says.
9. **The Beam page** (tool page `Beam` of the open notch; `notch-cards.md` owns the button and the page frame, this document
   the content). Two columns. *Send*: a dashed drop zone "Drag files here, or click to upload." with the tooltip "Choose
   files to send"; a click sends `PickFiles(none)`; without `FileChooser` it is not clickable; a drop on it is an ordinary
   drop on the notch (D.1). *Receive*: "From your phone" / "iPhone or Android, with a QR code" (`ReceiveFromPhone`) and
   "With a copied code" / "Copy a friend's code, then click" (`ReceiveWithCode`).

### P. Preparing what is sent (BEA-016, BEA-017, BEA-031, BEA-032)

1. A chosen friend, computer, peer or Code chip claims the slot (only from Free; a second send is refused, the chat's "+" with
   "Wait until the current task finishes"; the Phone chip holds it only while packing, the Shelf chip never) and sends `Prepare` to the Packer with the dropped paths. Files first, then folders. A dropped link to a file is
   followed; a dropped linked folder is refused and counted as left out. With `SendFolders` off,
   folders are left out: only folders gives "Folders can't be sent – zip them first"; mixed sends the files and says on
   the card that the folders were left out (*Cards*, *Line or card*). If nothing is left to send, whatever the reason: "Nothing to send" (with the count of files left
   out as second line), slot Free, nothing connects.
2. **Packing a folder** into the private temporary folder `Beam`: entry names `<folder>/<relative path>` cleaned per path
   part of invisible and direction characters; a `\` in a part (possible on Linux) becomes `_`, and a part that is then
   empty, `.` or `..` becomes `_` (`a..b` stays) (two names that become equal: the later one gets ` (1)` before the
   ending); links skipped, a linked folder refused; empty folders kept; dates
   before 1980 or after 2107 become now. Limits per folder: 32 levels, 10,000 files, 10 GiB, each still allowed exactly;
   the dropped folder is level 0 (32 levels of folders below it are allowed) and only files count towards the 10,000; over any, also while packing, nothing is sent and the card names the limit. A file or folder that cannot be read, or a
   file that fails halfway, is left out whole; the Packer counts them and the sender is told the count (open point 1). Card "Packing X… / As a ZIP, to send", then "Packing X" with the
   percent of `Packing`, and *Cancel*; X is the name of `Packing`, the percent the bytes read of the bytes to pack. Compression is the fastest
   level. *Cancel* deletes the partial ZIP.
3. **ZIP names**: `<folder>.zip`; a second of the same name in one send `<folder> (2).zip`, then `(3)`; a drive root `E.zip`; an
   unusable name `Folder.zip`. On Linux the whole name, `.zip` and ` (n)` included, is at most 255 bytes of UTF-8, cut as
   `formats-transfer.md` 3.3 cuts.
4. **Send limits** (transfer 4.3; not for the Phone chip, which has only the folder limits of step 2, as 2.10.1): 1 to 1000 items (a ZIP is one), total at most 100 GiB, Offer at most 1 MiB. The Offer is
   written with the default encoder (every code point from 7F up escaped); only if that exceeds 1,048,575 bytes (the
   kind byte makes the message 1,048,576) the same object is written with plain UTF-8 (transfer 4.3; about 0.78 MB for 1000 names of 250 Chinese characters), which the standard JSON
   reader of 2.10.1 reads; over 1 MiB in both forms is over the limit. Over one:
   a plain message naming the limit (BEA-023), no connection is made. `Prepared` lists name and size of each item, sizes
   taken now.
5. **Beam text** (BEA-017). `BeamText(clipboard)` asks `ReadClipboardFormats`, classes them by the function of `tools.md` C1
   step 3 (in `holm-base`, so this area may use it), and reads the text only if it is not Private. `BeamEntry(text)` brings the
   text of a history entry (BEA-032; `tools.md` shows the button only on texts, only with Beam on). All checks happen now,
   before the share view opens; `PrepareText` runs when a chip is chosen. Private content: "That's private (a password?) – not beamed"; only blanks:
   "Copy some text first"; over 1,048,576 bytes as UTF-8: "That text is too long to beam / Send it as a file". The
   Shelf chip refuses: "A text can't go on the shelf".
6. `PrepareText` writes the exact UTF-8 bytes into the temporary folder `Text` as `beam-<random>.txt` (transfer 4.3) and returns it as one item with `text: true`. Sending a text does not depend on `BeamText`: with it off, the right-click menu entry *Beam copied
   text…* stays usable (BEA-017); only *Beam* off disables it. The text is never logged; this computer's clipboard is not touched.
7. **Cleaning up** (BEA-031): a ZIP or text the Packer made is deleted when its send ends in any way, unless the send was
   queued (L.2). A ZIP or text for the phone is deleted when its link ends (H.6). At start, the folders `Beam` and `Text` of the private temporary folder are emptied (links not followed).
   A path outside these folders and `Later/` is never deleted. In `Later/` only folders named by a
   32-hex id that no queue entry names are deleted, after the settings loaded (`storage.md` S8); any other folder stays.

### S. Sending (BEA-004, BEA-005, BEA-006, BEA-009, BEA-013, BEA-025, BEA-026)

1. **Start.** The slot is already claimed (P.1). The Desk takes a new `op` and shows "Asking X…" (friend and own computer),
   the code card (code, step 3), or for a LAN peer "Checking if X is available…" with the second line "Waiting for their
   notch to answer".
2. **Spacing** (BEA-026, friend only, also queued tries and a LAN send that fell back to a friend): `Relay::Ask` with class
   `offer`. On `Wait(at)` the card says the send waits, with *Cancel*; `Timer(Pace(op))` asks again. A `Later` without a status
   from `Relay::Post` waits the same way. The `files` note is built and sealed after each `Go`, also after a wait
   (`formats-notes.md` 5, item 4); a sealed note is never kept to be posted again. Own computers skip
   `Relay::Ask`, but a `Later` without a status on their first post is waited out the same way (the second post of step 3
   is just dropped then). The wait has no upper limit; *Cancel* ends it. LAN peers post nothing.
3. **Meet**, by path:
   - *friend*: a new secret; note `files` with `S`. This area builds and seals it (`holm-wire`, `crypto.md` C.2; keys and inbox
     name from the friends state of the core) and sends `SendNote` with `base` and `friend_on_relay` by `friends.md` S2,
     `topic` the receiver's inbox, `live: false`, `class: offer` (`relay.md` P1). Random bytes (secrets, queue `Id`, `Partial`
     `Token`, link secret) come from the helpers of `crypto.md`, re-exported by `holm-wire` (`crates.md`).
     `PostFailed`, or `Later` with a status: "Couldn't send" with `HM-I01` (S10 orders 9 and 10, with the inbox's number where
     there is one); **not** queued. On the first `Posted`: `Start { meeter: Transit { wait: 40 s } }`, "Checking if X is available…"; the
     40 s count from here.
   - *own*: the same note with `D` and `N` for the chosen device; a first post that fails is "Couldn't send" with `HM-I01`, as for a friend. If not met after 10 s (`OwnRepeat(op)`), a note with the same
     secret is built and sealed again (new `J`, nonce and `T`, `formats-notes.md` 5, item 4) and posted once more (posting
     the same bytes would be dropped by the receiver as a replay); a failure of this second post is ignored. The Session starts
     on the first `Posted`; both the 10 s and the 40 s count from there.
   - *code*: a new Beam code (channel 4); `WriteClipboard("Holm Beam code: <code>")`; card
     "Code copied – paste it to your friend", or "Send this code to your friend" if the clipboard failed, with the code as its second line. Wait 15
     minutes, which ends when the partner is met. The slot stays taken for the whole wait.
   - *LAN*: `Start { meeter: LanDial }`; the Session connects and runs the key exchange of channel 6 within 8 s together.
4. **LAN fallback** (BEA-009, FRD-007): if the LAN dial fails, takes 8 s, or the receiver hangs up before the key is agreed, and
   exactly one friend has the peer's name (blanks around it and case ignored; an empty name matches nobody), the send
   starts again as path *friend* to that friend, from step 2. A wrong key from the peer (`HM-P01`) does not fall back. A peer that hangs up after the key is
   agreed (busy with another nearby transfer) ends as `HM-R03`.
   No match: "X isn't available / Offline, Holm closed, or the offer didn't reach them" with `HM-R02`.
5. **Offer.** On `Met` the Session sends the Offer at once (transfer 4.2 step 1). Card "X's notch is open / Waiting for
   them to accept…"; LAN "X's notch is open / Check code 123456 · waiting for them to accept…"; code "Your friend is
   connected / Waiting for them to accept…".
6. **Answer.** No: "X declined" (code: "Your friend declined"), 5 s; a friend's no is told with `no(friend, now)`. A sender never
   meets again with the same secret once it has written a frame (`formats-channel.md` 7.5). If the relay path closes within
   10 s of `ok` before any message of the partner, the try ends as nobody came: friend (queued, a later try has a new secret)
   and own computer by S.9, code and LAN as `HM-R03`. *Proposal of BEA-004*: no Answer 90 s after `Met` (`NoAnswer(op)`) ends as nobody came for
   friend (queued) and own computer, and as `HM-R03` for code and LAN.
7. **Data** after a yes: each item in offer order, exactly its offered bytes in pieces of at most 65,536 bytes, never 30
   s between two messages; a file that ends early fails: the sender closes without a message (the receiver reads `HM-R03`; `06` would claim a person
   cancelled) and is told which file (open point 1); bytes it gained are left out. A write that moves no byte for 90 s ends as `HM-R03` (*proposal*: a receiver gone without a goodbye). Then `04`, then wait for `05` without a time limit (the relay may hold 10 MB, so 100 % can stand a while).
   Card "Sending to X · n%" with *Cancel* (code: "Sending · n%"); a batch of total 0 (only empty files) shows 100 %, on
   both sides.
8. **End.** `05`: "Sent to X" (code: "Sent") (5 s); fact `SentForAchievements` with the number of items (a ZIP is one) and the bytes of
   all of them divided by 1,048,576, rounded down (so a send under 1 MiB adds files only). The phone never counts. The side that sent the last message closes at once; the other reads what has come
   first (transfer 4.2 step 4).
9. **Nobody came** within the wait (when a send to a friend or own computer ends here or in `PostFailed`, or `Later`
   with a status, the Desk sends the fact `SendFailed(key)` or `DeviceSendFailed(id)`; never for a `Later` without one): friend with `SendLater` on → queued (L.2), card "Couldn't reach X right now / It
   goes once you're both online" with *Don't send* (8 s; chat is told nothing); friend with it off → "X isn't available / They're offline or Holm is
   closed"; own computer → "X isn't available / Holm isn't open there right now" with `HM-R02` and the fact
   `DevicesWanted` asks the own computers to report again; code → "The code expired / No one used it within 15 minutes". If no try ever reached the relay,
   the text says the network blocks the connection (M.6) with `HM-R01`; a friend's send is still queued, and that card carries
   *Don't send*.

### M. Meeting on the transit relay (BEA-024, BEA-028, SRV-030)

1. **Address.** The address is picked from `Relay` as `formats-channel.md` 5.1 step 1 says (split at the last `:`,
   blanks around the port ignored, brackets around an IPv6 address removed, unreadable counts as none). For `dialler.md` a `Relay` value is the service `OwnTransit` and the
   default is `Transit`. Both take only public addresses (`formats-channel.md` 5.1); a refused one ends the meeting at once
   with "this relay address is not allowed", not retried. No proxy, no TLS, for either.
2. **Side.** 8 random bytes the Session makes once per meeting (`crypto.md` D20), kept for every try and every `Nudge`
   (channel 5.1 step 4).
3. **One try:** resolve once (a failed lookup is a failed try; one that hangs ends with the wait); each address 5 s, IPv4 before IPv6; TCP keep-alive 60 s; send the greeting; read the
   answer (channel 5.2). `ok` is `Met`. Anything else, a hang-up, or a closed connection is a failed try. The meeter
   (`holm-net`) reads the `relay` of its meeter by `formats-channel.md` 5.1, writes the greeting, and takes the token with
   `ChannelKeys::meeting_token()` (re-exported by `holm-wire`) before `Channel::new` consumes the keys. One more meeter,
   `Pipe(other op)`, is for developer builds only (`streams-and-calls.md` D.1): an in-memory byte pipe to the link of the
   other op, paired at once; no relay.
4. **Retry** 3 s after any failed try, until the wait (40 s friend or own sender, 25 s friend or own receiver, 15 minutes
   code sender, 3 minutes code receiver) is over. The wait limits the tries until `ok`, never the transfer. A receiver
   whose `ok` comes within the wait always gets the full 10 s of step 7, also past the end of the wait.
5. `NetworkChanged` or `Resumed` (after sleep) while waiting: the Desk sends `Nudge(op)`; the Session shuts the open try (it sets the
   `cancel` flag of `dial`, or uses the connection's `closer`) and starts a new one at once, same side.
6. **Classifying the end.** The Session records whether any try got a TCP connection to the relay (a try that failed in
   connecting does not count; one that connected and then waited does). At the end of the wait it sends
   `NobodyCame { reached_relay }`. The system error name of S10 row 4 is not shown here: BEA-028 has its own sentence.
   `false` is handed to S10 as the error kind "could not connect to the relay" (order 4, `HM-R01`), shown as "Couldn't send"
   or "Couldn't receive" with the BEA-028 sentence (open point 1); it is never order 2. `true` is "no partner within the
   wait" (order 2): the path's "not available" or "expired" text, `HM-R02` where the chapter shows one. A friend's send is queued either way; the text
   never blames the friend. The card for `false` has the title "Couldn't send" or "Couldn't receive" and as second line
   the BEA-028 sentence followed by "(HM-R01)"; queued, it is the same card with *Don't send*, and the line about going
   once both are online is not shown. A refused address (step 1) is the same card with "This relay address is not
   allowed" and no code.
7. **After `ok`, receiver:** no first message within 10 s → shut the try the same way (M.5) and try again inside the same wait (a lost connection
   of ours may have met the partner); if the wait has passed by then, it is `NobodyCame` (`reached_relay` true).
8. What the relay answers is never shown (BEA-024) and never logged; the log gets a fixed text that the try failed
   (`storage.md` S9 takes no free text).
9. The end of a transfer is known from the messages (`05`, a no, `06`), never from the hang-up.
10. **A used secret.** Before the first try the secret is looked up in `used`. If it is there, no connection is made and the
    operation ends at once as `NobodyCame { reached_relay: true }`. A Session adds its secret to `used` before its first
    `send`.

### R. Receiving (BEA-005, BEA-010, BEA-011, BEA-012, BEA-014, BEA-015, BEA-018, BEA-022, BEA-030)

1. **Trigger.** A friend's `files` note (formats-notes; younger than 45 s, not from a stranger, clock at most 5 minutes
   ahead; otherwise ignored, no answer), an own `files` note naming this device, a `LanOffer`, or a code to receive (K).
2. **Gate, in this order** (first that matches wins). While the write permit is not `Open` (O.4), nothing is answered and
   only the `first.not-yet` line shows. A friend's offer in the pause after a no or over the offer rate never
   arrives: `friends.md` G1 to G3 drop it, so it gets no answer and no missed line. A LAN address declined in the last 60 s is
   closed by Nearby (N.7).
   1. Beam off: nothing listens; nothing happens.
   2. Own `files` note whose secret is in `repeats`: ignored (BEA-005). Otherwise the secret is remembered 45 s.
   3. The slot is not Free, or `CallsBusy` is true: automatic no (A.1); a LAN connection while the slot holds a LAN receive is closed instead
      (transfer 2.6).
   4. Otherwise the slot is claimed for receiving, an open phone question is put away (`CardDone`), and the card is asked
      for. No Session starts before `notch-cards.md` answers, in the same turn of the core: `CardShown` → `Start`;
      `CardRefused` (fullscreen, hidden by the user, or another card waits, such as a ringing call) → slot free and an
      automatic no (A.1). `NotchCanShow` is not used here: it is also false under a result card that the offer replaces.
   A phone view or an open phone link does not count: the offer's card covers it. An open phone question is put away with its
   remaining time and comes back when the slot is free again (H.8).
3. **Question.** Friend or own: "X is sending you something / Connecting…" with *Cancel* while meeting (25 s; not met: "X is gone /
   They cancelled or went offline"). Code: "Connecting… / Waiting for the sender". When the checked Offer arrives (for a LAN offer it has arrived
   already: the first card is the question, and `QuestionEnd` and the chime go with its `CardShown`):
   "X wants to send you", `name · size` or `name +n more · size` with safe names (transfer 3), *Accept*, *Decline*,
   `Sound::Chime` once (also in quiet hours), sent with this change of the card, not at "Connecting…", and only if the
   card's `CardShown` said `sound`. Sizes are written as 2.10.1 does: `B` below 1024, `KB` and `MB` with at most one
   decimal, `GB` with at most two, in steps of 1024. LAN: the sender is shown as `Name (LAN)`. The card has one second line, made of
   these parts in this order, joined by " · ": "Includes a program: {name}" if any safe name is dangerous by `storage.md` S11
   rules 1 to 3 (the first such, cut to 24 visible characters); for LAN "Nearby, not verified" and "Code 123456"; then
   `name · size` (BEA-030). The warnings come first so that a long name can never cut them off. The name is the friend's or computer's name known here; LAN and code use the cleaned `Sender`
   (`Someone` if empty). Every *Accept* (also *Copy*) of an offer raises the fact
   `AcceptClicked`; *Cancel* on a card does nothing for 600 ms after the last `AcceptClicked`, so a second click is ignored
   (one guard for Beam, streams and calls, CAL-001). 60 s without an answer (`QuestionEnd`)
   is a no. A `06` or a hang-up closes the question: "Sender cancelled / They cancelled before you responded". A no by the
   person or by the 60 s starts the pause of BEA-012: fact `OfferDeclined(key)` for a friend, `Nearby(Declined { address })`
   for LAN. An automatic no starts none.
4. **Own computer** accepts by itself, without question or chime, unless a name is dangerous or has no extension. A text
   from an own computer goes to the clipboard without asking (with `BeamText` off it is saved as a file, R.7). **Text offers** (exactly 1 file of at most 1 MiB with
   `Text`): with `BeamText` on the question is "Text from X / Copy it to your clipboard?" with *Copy* and *Decline*; from a LAN peer
   "Text from Name (LAN) / Nearby, not verified · Code 123456 · Copy it to your clipboard?".
5. **Before a yes**, in this order (a text kept in memory skips the free-space check and the folder probe; it still gets
   `Downloads` and its `Partial` entry, for the fallback of R.7): the Desk asks `Downloads(op)`, then `FreeSpace` for that folder; space not more than total + 50 MiB: "Not enough
   space" with the size needed, `Answer { no }`. Space that cannot be read counts as enough. Then it adds `{ Folder, Token,
   Since }` to `Partial`, saves `holm3.json` at once (`storage.md` S4 writes `Partial` without the usual 1 s) and waits for `Written` (on `SaveFailed` it goes on: only the clean-up
   after a crash is lost), then `Answer { yes }`. Before it writes `02 01` the Session (unless `text_to_memory`) checks that Downloads is not a link and
   that a helper file can be created and deleted there; if not it sends `02 00` and ends `Failed(Folder)`, and the user is told:
   "Couldn't receive" with `Error HM-F01 · no permission to write the file` (S10 row 12).
   A person's no, or the 60 s, gives "Declined / Nothing was saved from X". The no for too little space or a bad folder shows
   only its own card and starts no pause of BEA-012. These rows apply to an own computer's automatic yes too.
6. **Data.** Each message completely within 30 s; `06` → "Sender cancelled"; any other wrong message or extra byte →
   error. File content goes to a helper file `<index>-<safe name>.<Token>.tmp` in Downloads (architecture 4.3 step 7 names
   `name.<12 hex>.tmp`; `<index>`, the place in the offer, is added so that equal names differ; the name part is cut at a character boundary so the
   whole is at most 255 bytes of UTF-8), created new when its first byte is due (size 0 at once), never through a link; on
   Windows its `:Zone.Identifier` mark is written at creation. A text with
   `BeamText` on is kept in memory, never on disk. Card "Receiving from X / Saving to Downloads · n%" (a text: "Copying it") with *Cancel*. Any failure, cancel or end of
   the program deletes every helper file of the batch: nothing of the batch stays.
7. **Complete.** After `04`: each helper file gets its free name (transfer 3.3, with its Linux rule) in offer order and is renamed. A `06` read
   before `05` is written is "Sender cancelled" and deletes the batch. A rename
   that fails deletes the files of the batch already renamed and fails the batch (`HM-F01`). A free name taken between
   choice and rename gives the next number (transfer 3.3), never a replacement. A plain rename replaces on both systems, so
   a file gets its name by `std::fs::hard_link` (fails if the name is taken) and then loses its helper name; where the
   file system has no hard links, the name is first taken with `create_new` and the helper is renamed over that own empty
   file. `SaveText` and phone uploads name their files the same way. When the batch ends in any way, its
   entry leaves `Partial`. Then `05` is sent. The Session reports `Received`, then
   `Ended(Received)`; the Desk sends `Check` on `Received`, and the slot is Free once `Ended` and `Checked` have both
   come (a text in memory: see below). Once every file is renamed the batch is received: a `05` that cannot be sent, or
   a closed connection, changes nothing (the card shows the saved files). `05` does not wait for the clipboard. A text
   in memory: decoded as UTF-8, a leading byte order mark dropped, bad bytes replaced; set on the clipboard ("Text from
   X copied / Paste it with Ctrl+V"); if the clipboard fails the Desk sends `SaveText`: the job writes a helper file
   in the Downloads folder with this batch's token (the Windows mark included) and renames it by transfer 3.2 and 3.3 ("From X (clipboard busy) · in
   Downloads"). The `Partial` entry of a text in memory leaves only after the clipboard or that job has answered. A text in
   memory has no `Check` before its end: the slot is Free at `Ended`, and the clipboard and `SaveText` answers are handled by
   their `op` afterwards. After `TextSaved` with a path the Desk sends `Check` and shows the *Saved* card of R.8 with that
   second line. If that file cannot be written either: "Couldn't receive" with `HM-F01`.
   BEA-018's "Couldn't read the text" cannot happen here: a text to be copied is never read back from disk.
   With `BeamText` off a text is saved as such a file from the start. The switch *Beamed text goes to the clipboard* is on
   the Beam settings page and in the right-click menu under *Beam text* (BEA-018).
8. **Open or show** (BEA-015): `Check` runs the one dangerous-file check of `storage.md` S11 on every saved file; a file
   that cannot be read counts as dangerous. Card "Saved X (+n more) / From S · in Downloads" for 8 s with *Show*, and
   *Open* only if no file is dangerous. Both act on the first file of `saved`; a missing file gives a short message. Holm never unpacks a
   received ZIP, also not on *Open*.
9. **At start**, once `holm3.json` is loaded and `DiskEvent::PermitChanged` allows writing: `CleanStart` gets the entries
   `Partial` holds then; for each, the files in its `Folder` whose name ends in `.<Token>.tmp` are deleted, links not
   followed. On `Cleaned` exactly those entries leave `Partial`; one added meanwhile stays. The token is random, so no file of the user
   matches. No other file in Downloads is ever deleted.

### A. Automatic no and missed lines (BEA-011)

1. If `declines` is 2, nothing is answered (a LAN connection is closed; the missed line of step 3 still counts). Otherwise `declines` +1 and a Session starts in role receiver with the flag
   `auto_no`: one try only, all of meeting, reading the Offer and sending `02 00` within 5 s together; then it ends.
   Streams and calls take from the same `declines` and give a place back with `ReturnDecline`
   (`streams-and-calls.md`).
2. An automatic no does not start the pause of R.2 and sends no chime.
3. The sender is added to `missed` (friends and own computers by key; LAN by name with "(LAN)"; an offer in the pause never arrives, R.2). At once if the last `NotchCanShow` was true, else when the
   next `NotchCanShow(true)` comes, one quiet line per sender: "X wanted to send you something"; then `missed` is cleared.

### K. Codes (BEA-006, BEA-007)

1. A made code goes into `own_codes`.
2. `ClipboardCode(text)` while Beam is on, the slot is Free, no card shows and the notch is visible, for a code not in
   `own_codes` and not `last_code_offered`: card "Holm code copied / Get the file your friend is sending?" with
   *Receive* and *Not now* as a card of 20 s (`CodeOffer`). Not made up later. Private clipboard content is never read by the
   automatic way (TLA-017).
3. `ReceiveWithCode` reads the clipboard (`ReadClipboard(PasteText)`, `tools.md`, so marked content is read too) and searches only for a code (channel 4.3): none (an invite or friend code counts
   as none) → "Copy your friend's Holm code first"; own code → "That's your own code – send it to a friend"; slot not Free
   → "Wait until the current task finishes". Nothing connects in these cases.
4. *Receive*: claim the slot, `Start { role: receiver, meeter: Transit { wait: 3 minutes } }`, then R.3.
5. Nobody: "No sender found / The code expired or was already used" (or `HM-R01` text by M.6).

### N. Nearby (BEA-008, BEA-009, BEA-012)

1. Started with the profile name (or `Holm`) when Beam is on; packets, timing and reading exactly as transfer 2.
2. Port 47811 not free, or no TCP listener: `NearbyDown`; nearby is off, everything else works.
3. `NetworkChanged`: adapter list read again (H.1), `query` at once. Share view opening: `query`.
4. A changed profile name (the packet's `Name` as transfer 2.2 writes it differs): the Desk sends `Nearby(Rename)`; Nearby
   sends `bye`, takes a new `Id` and begins the schedule again as at start (`query`, 900 ms, every 30 s). Waiting
   connections stay.
5. Nearby sends `Peers` to the Desk when the table changes; entries older than 3 minutes drop.
6. Without a profile name the Beam settings page shows "Set a name in your profile so others can recognise this computer."
   (*proposal*, as `hub.md`, which owns the page).
7. **TCP gate** (transfer 2.6), checked by Nearby before any key exchange: source address local; not declined in the
   last 60 s; at most 4 connections before their Offer; at most 1 per address (4 for loopback). A passing connection
   runs the key exchange and reads the Offer within 20 s of connecting (an invalid one closes it); then `LanOffer` to the
   Desk, which applies R.2 and either starts a Session on the connection (`Start { meeter: LanAccepted { conn } }`) or sends
   `Drop { conn }`. `Nearby(Declined { address })` starts the 60 s for that address.

### C. Cancel (BEA-013)

1. Sender *Cancel* before `05`: `Stop(op)`; the Session sends `06` if its Offer is out, then closes (before the Offer it only
   closes, transfer 4.2). Card "Cancelled", no code.
2. Receiver *Cancel* before its yes: `Stop(op)`, the Session sends `02 00` if the channel is up (transfer 4.2). After the yes:
   `Cancel(op)`, the Session shuts the socket (no message exists); helper files deleted; the sender sees `HM-R03`.
3. Cancel during packing or spacing: the job or wait ends, nothing was sent. Cancel while a queued send runs keeps it
   queued (BEA-019).

### L. Send later (BEA-019, BEA-027)

1. Only sends to friends (also a LAN send that fell back). Not after `HM-I01`.
2. **Queue.** A new entry `Id` (32 lower-case hex), friend key and name, paths, `Text`, `QueuedUtc` = `AskedUtc` = now.
   A ZIP or text is moved into `Later/<Id>/` first (`Disk::KeepLater`, which waits for the write permit); if that fails the error card "Couldn't keep it for later" replaces the
   *Queued* card and no row appears. `Disk::Save(settings)`.
3. **Asking.** Per friend with waiting sends that are not declined (the oldest of these sets the times): a `ping` when the time since `AskedUtc` is 15 minutes in the first 2 hours after
   `QueuedUtc` of the oldest, then 1 hour (`QueueAsk`; after a restart an overdue one goes at once); a `waiting` note about 5 s after the first queueing and then every 6 hours, one per
   friend however many sends wait (`QueueNote`). This document only sets the times (facts `AskFriend`, `TellWaiting`);
   `friends.md` builds and posts the notes, under the gatekeeper and FRD-031. A ping or note stamps
   `AskedUtc` or `NotedUtc` in every entry of that friend; the last time is the latest among them (transfer 5.1).
4. **Due.** No queued send starts before the fact `TidyDone(moved)` (`first-start.md` P2, step 9); paths in `moved`
   replace those of the entries. `FriendHeard(key)` makes the friend's waiting sends due; they start one at a time, 30 s apart across all friends (`QueueNext`),
   each as an ordinary new send from P.1 with a new secret, text still as text (`Send { text }` comes from the entry's `Text`).
   Slot taken or `NotchCanShow(false)`: again 30 s later.
   After a failed try the next one waits for the next `FriendHeard`.
5. **Results.** Sent: removed. A no (any no, also automatic): kept, marked in `holm3.json` `Declined`, row "X declined"
   with *Try again* and *Don't send*; never tried by itself again, also not after a restart. Failed without a no, or
   cancelled by the user: stays, unchanged. A try shows the ordinary cards, except that nobody coming closes the card without
   a word, as 2.10.1 does. *Try again* makes the send due at once.
6. **Files.** Paths are read when the try starts. Some missing (`Prepared.missing`): the rest go, the send's cards name them (*Line or card*; open point 1) and the stored
   paths stay as they are. All
   missing: "Not sent to X: the files are gone", removed.
7. **Removal**: *Don't send*, sent, friend removed ("Not sent: X is no longer a friend"), 7 days after `QueuedUtc`
   ("Couldn't reach X within a week"), checked at start and hourly (`QueueExpiry`). Removal sends `Disk::DropLater`, which deletes `Later/<Id>/`
   (only for a 32-hex id, links not followed) and its `Declined` mark.
8. **Switch off**: rows show "Paused (Send later is off)"; no ask, note or try; a try already due is not started.
9. **Answering** (BEA-027, sent by `friends.md` O3): a friend's `ping` younger than 30 s or `waiting` younger than 24 hours
   is answered with `here`, at most once per friend every 10 s; strangers and Beam off get nothing.
10. Rows in the open notch, in the section `Live` (`notch-cards.md` 10): "For X: name / Goes when their Holm is back" with
    *Don't send*. `name` is "a text" for a text, the file name for one path, else "{n} files"; a long title is cut with an
    ellipsis. Declined and paused rows keep the title and change only the second line (state table *Waiting send*).
    Beam off does not change the rows; nothing is sent until it is on again.

### H. Phone link (BEA-020, BEA-021, BEA-029)

1. **Open.** Drop on *Phone* or `ReceiveFromPhone`. The adapter list (up, not loopback, not virtual, addresses and
   masks) comes from a function of the backend's `Connectivity` trait that the program hands to `holm-net`; nearby uses
   the same. Pick the address of the first adapter that is up, not loopback, not
   virtual or VPN, with a private IPv4 address (10/8, 172.16/12, 192.168/16); none: "Connect to Wi-Fi first / Your phone needs the same network" (a ZIP
   made for it is deleted). Listen on that address, a port the system picks; failure: "Couldn't open a link for your
   phone". A receive link first asks `Downloads(op)`, writes its `Partial` entry and sends `OpenReceive`. The adapter pick and the
   listening happen in the Phone link, which answers `Listening { url }` (the QR view shows now) or `OpenFailed`.
   A new link closes the old one. The QR view holds the notch (OVL-027). The link does not take the slot:
   sends from the share view are refused while it shows (D.1), other transfers run as usual.
2. **Address** `http://<ip>:<port>/<token>/`, `token` 16 random bytes as base64url without padding. A request whose path
   does not start with `/<token>/` gets 404 and nothing else; whose `Host` is not exactly `<ip>:<port>` gets 400; a
   `POST` whose `Origin` is present and not `http://<ip>:<port>` gets 403.
3. **Every answer**, errors included, carries `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`,
   `Referrer-Policy: no-referrer`, `X-Frame-Options: DENY` and a `Content-Security-Policy` with `frame-ancestors 'none'`;
   a served file also `sandbox`. Files are named only by their index in the list; no other path exists.
4. **Send page** (title "Files from Holm", a line "1 file" or "{n} files" · total size, at the end "This page only works on
   the same Wi-Fi as the PC, and only until you're done there."): name, size, *Download*; *Open* (inline) only for common pictures, video, sound,
   PDF and `.txt`; everything else, web pages included, is sent as an attachment. *Open* exists for exactly these endings
   (case ignored), served with these types: `jpg`, `jpeg` `image/jpeg`; `png` `image/png`; `gif` `image/gif`; `webp`
   `image/webp`; `heic` `image/heic`; `mp4` `video/mp4`; `m4v` `video/x-m4v`; `mov` `video/quicktime`; `mp3` `audio/mpeg`;
   `m4a` `audio/mp4`; `pdf` `application/pdf`; `txt` `text/plain; charset=utf-8`. Every other file, and every download, is
   `application/octet-stream`; SVG is not among them. The two pages are `text/html; charset=utf-8`. A send link takes no upload. `Range`
   requests are served, so video can seek. A file deleted meanwhile: "This file is no longer there".
5. **Delivered** when every byte of a file has gone out, counting the union of all ranges sent. Line beside the code by
   BEA-020's sequence. All delivered: close 15 s later (`PhoneDelivered`), "Sent to your phone" for one file, "All files are on your phone"
   for several.
6. **Ends**: *Done*; all delivered + 15 s; 10 minutes after opening (`PhoneSoft`), when no new request starts but a running
   download finishes, and an accepted batch still takes its uploads; 30 minutes after opening (`PhoneHard`) everything ends. When `PhoneSoft` or `PhoneHard`
   ends it and not all was delivered: "The link for your phone expired"; *Done*, a new link and *Beam* off say nothing. *Copy link*: "Link copied – it works on this Wi-Fi only" or "Clipboard busy, try again".
7. **Receive page** (title "Send to your computer", a line "Photos, videos and files go to its Downloads folder.", one
   button "Choose photos or files", at the end "This page only works on the same Wi-Fi as the computer, and only until
   you're done there."; a row per file reads "Waiting for OK on the computer", "n %", "On the computer ✓", "Declined on
   the computer" or "Not sent. Still on the same Wi-Fi?"). The page first posts the batch
   (`{ count, total, names }`, body at most 64 KiB; `names` holds every name up to 32 files, else only the first) to
   `/<token>/ask`; the request stays open until the answer: 200 `{ batch }`, 403 declined, 507
   no space, 429 refused. A batch of more than 1000 files or 100 GiB is refused without a question with 403, as 2.10.1. A refused upload is 403
   with the body "Not accepted on the computer", no room at upload time 507. Each file is then `POST`ed
   to `/<token>/up/<batch>/<index>?name=` with the bytes as the body; a sent file is `GET /<token>/f/<index>` (`?open` for
   inline). A saved upload is 200; an upload with `Transfer-Encoding` or without a readable `Content-Length` 411; a file
   that was deleted 410. Page and server are both ours, so only this behaviour binds: layout and script are free. All page
   texts and the phone's answer bodies are in Holm's language (SET-027), which `<html lang>` names. The
   `Content-Security-Policy` of a page is `default-src 'none'; style-src 'unsafe-inline'; script-src 'self'; connect-src
   'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`, of a served file `default-src 'none'; sandbox;
   frame-ancestors 'none'` (a script is served by the link under `/<token>/`).
8. **Question** (one at a time in the whole app, one open per device: another device's `/ask` waits, its request open,
   until the question before it is answered; a second `/ask` of a device that has one open or waiting gets 429): "<device> wants to send <first> +n more · <size>.
   Accept only if it's yours.", chime, 60 s counted only while visible: `PhoneQuestion` is armed with what is left on
   `CardVisible(true)` and disarmed, keeping the rest, on `CardVisible(false)` (another card, fullscreen) or when the Desk puts
   the card away (R.2), after which it comes back. The chime plays once per batch, at its first `CardShown` with `sound`,
   not when it comes back. The phone leaving the page withdraws it: its `/ask` connection closes
   before the answer, and the link reports `Left`. Device name by BEA-021's list from `User-Agent`. Over 10 batches per device
   or 32 per link (open or declined), or a repeated batch already declined: refused without a question.
9. **A yes** holds for that device's address and that batch: count, total, first name and, up to 32 files, every name
   compared after cleaning (case ignored on Windows, exact on Linux). Each upload is one `POST` of one file with a
   `Content-Length`; the yes holds a count and a byte total, and each upload takes one and its length from them (the sum need
   not be reached). An upload longer than what is left, another name, or more files are refused; body bytes past the length
   are not saved (a `Content-Length` of 11 against 10 left saves nothing; a body longer than its `Content-Length` of 10 saves
   10). A refused upload takes nothing from the yes and does not end it. A later dangerous or extensionless file
   is refused unless the first had the same ending ("Not accepted on the computer"). If the first accepted upload does not end saved, whatever the reason, also a broken connection, the yes
   ends and the rest are refused (the user picks again, a new batch); a later file that fails gives its count and bytes back. The yes is used up when the announced files are there.
10. **Saving** as in R.6 and R.7 (one `Partial` entry per link, written before the first yes), but each file on its own: a failed upload leaves nothing of itself and can be tried
    again; others stay. Free space checked before the yes as R.5. Before each upload is written, the Phone link checks
    that Downloads is not a link and that the file can be created there; if not, or if writing fails later, the phone gets
    403 "Not accepted on the computer" (disk full: 507) and the notch the card "Couldn't receive" with the `HM-F01` line
    of R.5 (disk full: "the disk is full"), from `UploadFailed`. Upload idle 60 s ends it. Lines "Receiving X · n%",
    "Received X · in Downloads"; at the close "Saved X (+n more) / From your phone · in Downloads" with R.8's buttons.
11. A failed or refused upload is shown on the phone's row. Answers to the phone: "Declined on the computer", "Not enough space on the computer", "Not sent. Still on the same
    Wi-Fi?". The link's ends are those of H.6 with "accepted batch" in place of "download", except that a receive link on which nothing
    arrived closes without a message.
12. **Connection limits:** 16 at once; per address 4 before the token was seen and 6 after; request head 16 KiB within
    5 s; a write that stands 10 s ends the connection. Over a limit the connection is closed.
13. **The phone view**, texts of 2.10.1. Title (both directions) "Scan with your phone's camera". Second line: send
    `name · size` or `n files · size`; receive "Send photos and files to this computer". Status line, starting with "Use the
    same private Wi-Fi. The link is unencrypted.": after the first visit "Your phone is connected" (receive: "Your phone is
    connected. Choose photos or files there."); "Sending {name} · {n}%", "Sent {name}", the two success texts of H.5;
    "Receiving {name} · {n}%", "Received {name} · in Downloads" or "Received {name} ({n} files) · in Downloads".

### O. The switch (BEA-001)

1. *Beam* off: `Stop` the slot's op (goodbye first, whatever its state; `Ending` does the same), `Cancel` for each running automatic no (A.1; nothing is
   declined with Beam off), `Nearby(Stop)` (with `bye`), `Phone(Close)`, fact `BeamOff` (heard by relay,
   friends, chat, which end their part). The Beam tool button is hidden; the menu entries *Beam text*, *Receive with
   copied code* and *Receive from phone…* are disabled (`notch-cards.md` 13); Shelf stays.
2. *Beam* on: `Nearby(Start)`, fact `BeamOn`, queue resumes.
3. The fact `UpdateInstalling(true)` (from `update.md`, UPD-006) does the same as off, the fact `BeamOff` included, until `UpdateInstalling(false)`, without
   changing the setting.
4. While the write permit is not `Open`, nearby discovery, the phone link and Beam codes are off; starting or accepting
   one, or a file offer, shows `first.not-yet` (`first-start.md` P2, step 3). The Desk checks this when the chip or menu
   entry is chosen: the line shows at once, the slot is not claimed and nothing is posted. The Shelf chip works. A queued
   send that is due tries again 30 s later.

### State table: Slot

States: **Free**; **Preparing** (Packer runs); **Spacing** (pacer wait); **Meeting** (either role, before `Met` or before
the Offer); **Deciding** (sender: Offer out, no Answer; receiver: question shown); **Moving** (data, and the sender's
wait for `05`); **Completing** (receiver: renaming and `05`).

| State \ Event | Send intent | Incoming offer | Job answer | `Met` / Offer read | Answer yes | Answer no or 60 s | Progress | `Ended` ok | `Ended` failed | User *Cancel* | Wait timer over | Beam off / update | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Free | → Preparing | R.2; → Meeting or auto no | late, dropped | late, dropped | late, dropped | late, dropped | late, dropped | late, dropped | late, dropped | nothing | nothing | nothing more | Exit |
| Preparing | refused (busy) | auto no (A) | ok → Spacing or Meeting (Phone chip: link opens → Free); refusal → Free + message | n/a, dropped | n/a | n/a | packing % | n/a | Free + message | job cancelled, ZIP deleted → Free | n/a | job cancelled → Free | job cancelled |
| Spacing | refused | auto no | n/a | n/a | n/a | n/a | n/a | n/a | n/a | → Free, items deleted unless queued | `Pace` due → post again, Meeting | → Free | → Free |
| Meeting | refused | auto no (LAN: closed if slot is a LAN receive) | n/a | sender → Deciding (Offer sent); receiver → Deciding (question) or Moving (own auto-accept) | n/a | n/a | n/a | n/a | S.4 fallback or S.9 / M.6 → Free | `Stop` → Free, "Cancelled" | `NobodyCame` → S.9 or R.3 text → Free | `Stop` → Free | `Stop` |
| Deciding | refused | auto no | n/a | n/a | sender → Moving; receiver: R.5 then → Moving | sender: "X declined" → Free; receiver: Answer no → Free | n/a | n/a | → Free + error (receiver: "Sender cancelled" if `06`) | sender `06` → Free; receiver Answer no → Free | sender 90 s → S.6 | `Stop` → Free | `Stop` |
| Moving | refused | auto no | n/a | n/a | n/a | n/a | card % | sender: `05` → "Sent" → Free; receiver: `04` → Completing | → Free + error, helper files deleted | C.1 or C.2 → Free | n/a | `Stop` → Free | `Stop`, helper files deleted |
| Completing | refused | auto no | `Checked` → card → Free | n/a | n/a | n/a | n/a | `05` sent → R.8 | rename failed → batch deleted → Free + `HM-F01` | ignored (renaming is short) | n/a | finishes, then Free | finishes the renames, then ends |

"n/a" cells cannot happen by the order of the protocol; if one comes, it is dropped and counted as late
(`events-and-effects.md` A.1).

The tables below follow each part of the Desk and the Session through its own states (from draft b). "n/a" means the
order of the protocol cannot produce that event there; if it comes anyway it is dropped and counted as late
(`events-and-effects.md` A.1), and a Session event the protocol rules out ends the transfer as `HM-X00`.

### State table: Share view

`ShareView { items, mode: Drag | Click, chips, highlighted, opened_at, pointer_seen }`; a chip is `Friend(key)`,
`OwnComputer(device)`, `Lan(peer)`, `Phone`, `Shelf` or `Code`.

| State \ Event | drag enters / files chosen | pointer over chip | drop or click on chip | drop beside chips | pointer leaves | no drag sign 3 s | `ShareViewEnded` | presence or peer change | Beam off | incoming question takes the slot |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Closed | refused by D.1, else Open | nothing | nothing | nothing | nothing | nothing | nothing | nothing | nothing | nothing |
| Open | stays Open, items replaced | highlight that chip | Closed; P.1 | Closed, the text of D.6 | `notch-cards.md` arms 250 ms (drag) or 900 ms (click) | Closed, nothing sent | Closed, nothing sent | chips updated in place by D.5 | chips reduced to Shelf | Closed, nothing sent |

The timers of the columns *pointer leaves* to *timer* are those of `notch-cards.md` (D.6, D.7).

### State table: Prepared batch

`Batch { items: [{ path, name, size, made_by_holm }], text, left_out }`.

| State | Meaning | Next |
| --- | --- | --- |
| Listing | the Packer reads names and sizes, follows no link inside a folder (a dropped link to a file is followed, P.1) | Packing if a folder is packed, else Ready or Refused |
| Packing `{ folder, done, total }` | the Packer writes `<folder>.zip` (P.2) | Ready, Refused, Cancelled |
| Ready | every item has its final size; the Offer fits (P.4) | used by S or H, or moved into the waiting list (L.2) |
| Refused(reason) | a limit of BEA-016 or BEA-023; the card names it; ZIPs made so far deleted | gone |
| Cancelled | *Cancel* while packing; the half ZIP deleted | gone |

The batch holds the slot from Packing on.

### State table: Outgoing transfer

`Outgoing { op, kind, target, batch, secret, phase, met_at, reached_relay }`; `kind` is `Friend`, `OwnComputer`, `Code`,
`Nearby` or `NearbyToFriend` (the fallback of S.4).

| Phase | Card (sender) | Entered when |
| --- | --- | --- |
| Spacing `{ until }` | the BEA-026 wait text with *Cancel* | the pacer names a later time (S.2) |
| Asking | "Asking X…" | the `files` note goes to the gatekeeper |
| Checking | "Checking if X is available…" | `Posted`; the Session meets (M) |
| CodeShown | "Code copied – paste it to your friend" or "Send this code to your friend" | kind `Code`: code made, meeting started |
| Connecting | as Checking | nearby: TCP connect and key exchange |
| WaitAnswer | "X's notch is open / Waiting for them to accept…"; nearby adds "Check code 123456 ·"; code "Your friend is connected / Waiting…" | met and the Offer written |
| Sending `{ sent, total }` | "Sending to X · n%" | the Answer was yes |
| WaitReceived | "Sending to X · 100%" | `04` written |
| Ended(result) | S.6, S.8, S.9 and *When something goes wrong* | any end |

| Phase \ Event | met (`ok`) | try failed | wait over | Answer yes | Answer no | `05` | closed / error | user *Cancel* | Beam off | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Spacing | n/a | n/a | n/a | n/a | n/a | n/a | n/a | Ended(cancelled), nothing sent | Ended(cancelled) | Ended; not queued unless it came from the queue |
| Asking | n/a | n/a | n/a | n/a | n/a | n/a | `PostFailed` or `Later` with status: Ended(`HM-I01`), not queued; `Later` without status: Spacing (S.2) | Ended(cancelled) | Ended(cancelled) | Ended |
| Checking, CodeShown, Connecting | WaitAnswer, Offer written at once | relay: new try after 3 s, same side (M.4); Connecting (nearby): S.4 fallback or end | S.9 by M.6; nearby: S.4 fallback | n/a | n/a | n/a | as try failed | close only, no `06` (C.1); Ended(cancelled); a queue row stays | Ended(cancelled) | Ended |
| WaitAnswer | n/a | n/a | 90 s after met: S.6 | Sending | Ended "X declined"; queue row Declined | `HM-P01` | relay path within 10 s of `ok`: ends as nobody came (S.6); else `HM-R03` by S10 | `06`, Ended(cancelled) | `06`, Ended | `06`, Ended |
| Sending | n/a | n/a | n/a | `HM-P01` | `HM-P01` | `HM-P01` | S10 code; shrunk file: close, plain text | `06`, close, Ended(cancelled) | as cancel | as cancel |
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
| Checking | the question stays, buttons inactive (R.5); no time limit of its own | yes |
| Receiving `{ got, total }` | bar with percent and *Cancel* | yes |
| Finishing | bar at 100 % (R.7) | yes |
| AutoNo | none; counted in `declines` (A.1) | no |
| Ended(result) | result card | no |

| Phase \ Event | met / keys agreed | Offer valid | Offer invalid, or none in 10 s (LAN 20 s from connect) | *Accept* | *Decline* or 60 s | `06` | other message while asking | data | `04` | closed / error | own *Cancel* | Beam off |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Meeting | WaitOffer | n/a | n/a | n/a | n/a | n/a | n/a | n/a | n/a | new try within the wait (M.4); wait over: "X is gone…" (friend) or "No sender found…" (code), `HM-R01` text if never reached | Ended(cancelled) | Ended, no card |
| WaitOffer | n/a | own and no danger: Checking (no question); else Asking, chime | invalid: closed without Answer, card removed, slot free; none in 10 s: connection closed, new try within the wait (M.7) | n/a | n/a | n/a | n/a | n/a | n/a | M.7 retry within the wait, else as Meeting | Ended(cancelled) | Ended |
| Asking | n/a | n/a | n/a | Checking | `02 00`, "Declined / Nothing was saved from X"; pause starts | "Sender cancelled / They cancelled before you responded" | `HM-P01` | `HM-P01` | `HM-P01` | as `06` | as *Decline* | `02 00`, Ended |
| Checking | n/a | n/a | n/a | ignored (600 ms) | n/a (*Accept* disarmed `QuestionEnd`) | "Sender cancelled" | `HM-P01` | `HM-P01` | `HM-P01` | "Sender cancelled" | `02 00`, Ended (after the 600 ms guard) | `02 00` |
| Receiving | n/a | n/a | n/a | n/a | n/a | "Sender cancelled", batch deleted | `HM-P01`, batch deleted | written; beyond the offered size: `HM-P01`, batch deleted | Finishing if every file is complete, else `HM-P01` | S10 code, batch deleted | close, "Cancelled", batch deleted | as own cancel |
| Finishing | n/a | n/a | n/a | n/a | n/a | before `05`: "Sender cancelled", batch deleted | `HM-P01` | `HM-P01` | `HM-P01` | renamed batch is kept (R.7) | button gone | finishes R.7 (under 1 s), then stops |
| Ended | dropped | dropped | dropped | dropped | dropped | dropped | dropped | dropped | dropped | dropped | nothing | nothing |

In Receiving, "no message complete within 30 s" is an error of the Session (`HM-R03`, S10 order 3). Each file of the batch
goes Pending → Writing (helper file open) → Complete → Placed (free name); any failure deletes every helper file and every
placed file of the batch, in that order, and clears its `Partial` entry.

### State table: Code offer from the clipboard

States None and Shown (20 s, *Receive* / *Not now*, K.2). Shown goes to None on either button, after 20 s, or when the
slot is taken. `own_codes` and `last_code_offered` keep a code from being offered twice.

### State table: Nearby

| State \ Event | Beam on / start | port 47811 taken or no TCP listener | addresses change | profile name changes | share view opens | Beam off / `Ending` |
| --- | --- | --- | --- | --- | --- | --- |
| Off | Starting | n/a | nothing | nothing | nothing | nothing |
| Starting | n/a | Off (`NearbyDown`); the rest of Beam works | restart | restart | nothing yet | Off |
| Running | n/a | n/a | `query` at once | if the cleaned name differs: `bye`, new `Id`, `query`, `query` after 900 ms | `query` | `bye`, Off |

The Nearby worker also holds the TCP gate's counts and the address pauses of N.7 (60 s after a person's no or the 60 s
question limit; not after an automatic no or a failure).

### State table: Waiting send

Row state is derived; only `Declined` is stored.

| State | Condition | Row |
| --- | --- | --- |
| Waiting | in `SendQueue`, not declined, `SendLater` on | "For X: name / Goes when their Holm is back" with *Don't send* |
| Due | Waiting and the friend was heard | as Waiting |
| Running | a send was started from it | the transfer card |
| Declined | `Id` in `holm3.json` `Declined` | "X declined" with *Try again* and *Don't send* |
| Paused | `SendLater` off | "Paused (Send later is off)" |

| State \ Event | `FriendHeard` | `QueueAsk` / `QueueNote` | try sent | try no | try failed or cancelled | *Don't send* | *Try again* | friend removed | 7 days | `SendLater` off | `SendLater` on | all files gone | restart |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Waiting | Due (on `FriendHeard`) | `ping` / `waiting` sent (L.3) | n/a | n/a | n/a | removed (L.7) | n/a | removed, "Not sent: X is no longer a friend" | removed, "Couldn't reach X within a week" | Paused | stays | checked when due | Waiting |
| Due | stays | as Waiting | n/a | n/a | n/a | removed | n/a | removed + message | removed + message | Paused, not started | stays | removed, "the files are gone" | Waiting |
| Running | stays | as Waiting | removed; files Holm made deleted | Declined (saved) | Waiting | try cancelled, removed | n/a | try cancelled, removed | runs to its end, then removed | runs to its end, then Paused | stays | not checked during a try | Waiting (the try did not finish) |
| Declined | nothing | nothing sent | n/a | n/a | n/a | removed | Due, mark cleared | removed + message | removed + message | Paused, mark kept | stays | removed when due | Declined |
| Paused | nothing | nothing sent | n/a | n/a | n/a | removed | n/a | removed + message | removed + message | stays | Waiting, or Declined if marked | removed when due | Paused |

### State table: Phone link

| State \ Event | open | request | progress | all delivered | *Done* | 10 min | 30 min | 15 s after all delivered | new link / Beam off | phone leaves page |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Closed | Open if a private network exists, else "Connect to Wi-Fi first…" (H.1) | refused, no listener | n/a | n/a | n/a | n/a | n/a | n/a | nothing | n/a |
| Open | n/a | served by H.2 to H.12; first one: "Your phone is connected" | "Sending X · n%" / "Receiving X · n%" | Delivered | Closed | Draining if a download or accepted batch runs, else Closed, "The link for your phone expired" | n/a | n/a | Closed | question withdrawn |
| Draining | n/a | new ones 404, except uploads of an accepted batch; running ones go on | continues | Delivered | Closed | n/a | Closed | n/a | Closed | question withdrawn |
| Delivered | n/a | served | served | n/a | Closed | Closed, success text | Closed | Closed, "All files are on your phone" | Closed | nothing |

Receive batches: `{ device, announced: { count, total, first name, up to 32 names }, state: Asked | Accepted | Declined | Done
| Failed }`; one question in the whole app, one open per device, at most 10 open-or-declined per device and 32 per link (H.8).

### State table: Meeting on the transit relay

Owned by the Session; the Desk sees only `Phase` and the end.

| State \ Event | start | resolved | connect ok | connect fails / 5 s per address | `ok` | other answer, close, 200 bytes without LF | `NetworkChanged` / `Resumed` | wait over | `Cancel` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Idle | Resolving | n/a | n/a | n/a | n/a | n/a | nothing | n/a | Gone |
| Resolving | n/a | Connecting (first IPv4 address) | n/a | Pausing | n/a | n/a | restart Resolving | Failed (M.6) | Gone |
| Connecting | n/a | n/a | Greeting; `reached_relay` = true | next address; none left: Pausing | n/a | n/a | Pausing (0 s) | Failed | Gone |
| Greeting | n/a | n/a | n/a | n/a | Met | Pausing | Pausing (0 s) | Failed | Gone |
| Pausing (3 s) | n/a | n/a | n/a | n/a | n/a | n/a | Resolving at once | Failed | Gone |
| Met | n/a | n/a | n/a | n/a | n/a | receiver, no first message in 10 s: Pausing, or Failed if the wait has passed (M.7) | the 30 s rule of R.6 decides | not limited | Gone |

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
| F17 | S.7 | a file shrinks or vanishes | which file, in plain words; the receiver `HM-R03` | nothing at the receiver | by the user |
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
| F28 | N.2 | UDP 47811 taken or no TCP listener | nothing; nearby is off | friends and codes work | at the next Beam on or start |
| F29 | R.6, R.7 | disk full or no permission while writing or renaming | `HM-F01` with the reason | no file of the batch | no |
| F30 | R.6 | more bytes than offered, a wrong message, 30 s without a message | `HM-P01` or `HM-R03` | no file of the batch | no |
| F31 | any | the Session worker dies | `HM-X00` | friend: the queue entry; receiver: nothing (R.9 at the next start) | queue rules |
| F32 | R.7 | the free name is taken between choice and rename | nothing; the next number | — | at once, within transfer 3.3 |
| F33 | R.6, R.7 | Holm is killed or the power fails while receiving | nothing | helper files with the token of a `Partial` entry; no file under a real name, except in the instant of R.7, where already named files are complete and stay | helper files deleted at the next start (R.9) |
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
F17, F27) and hands M.6's typed end to S10.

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
| Phone batch | 1000 files, 100 GiB | BEA-021 |
| File name on Linux | 255 bytes of UTF-8, also the helper file | file system |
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
| Threads | 2 per transfer, 2 per automatic no, 1 + up to 16 for the phone link, nearby 2 + up to 4 | architecture 3.2 |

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
| A code receive that has written its answer, then the same code entered again: ends as nobody came, the fake relay sees no connection | `formats-channel.md` 7.5 |
| Code in `hey, holm beam code: wn-…` offered once; `XWN-…` not; by hand with ordinary text and while busy | BEA-007 |
| Nearby: transfer 2.5 vectors; 3 peers from one address → 2; name change → new entry in 2 s | BEA-008 lines 3, 4 |
| Packet capture without profile name has neither full nor login name | BEA-008 line 2 |
| LAN with blocked port and one friend " lena " → friend path; two friends "Noah" → none | BEA-009 line 2 |
| 60 s question → sender "declined", Downloads unchanged; `06` closes question; R1 to R9 offers → no question; LAN 20 s without offer → free, relay closed after 10 s and free when the wait ends; `holiday`+U+202E name | BEA-010 lines 1 to 3, 5, 6 |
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
| Four sends to a 2.10.1 friend, each started as soon as the slot is free → offers at about 0, 17, 34 and 64 s (the pacer of `relay.md`; never before 0, 15, 30, 60), chat after still arrives | BEA-026 |
| 2.10.1 with a waiting file, new app starts → asked within a minute; 25 h `waiting` or stranger → no `here` | BEA-027 |
| Test relay: port blocked → `HM-R01` text on both sides and for codes; drops first connection → succeeds; sender loses network while waiting with a code, then back → file arrives, card never says someone is there | BEA-028, SRV-030 |
| Phone link: wrong token, foreign `Origin`, wrong `Host`, upload to a send link, `..` and index 2 of 1, headers on every answer, `page.html` only as attachment, idle connections then a real phone | BEA-029 |
| Question with `photo.jpg` + `setup.exe` warns; LAN says not verified | BEA-030 |
| Folder `notes` in `Later` stays, unused 32-hex folder goes; killed while beaming text → no copy left in `Text` | BEA-031 |
| Clipboard history Beam button → friend offered that text, local clipboard unchanged | BEA-032 |
| Beam off during a transfer: transfer ends, no Holm port open, phone link stops loading; UDP 47811 taken → friend and code work | BEA-001 |
| 200-character Chinese name on Linux: received, saved under a cut name | R.6, R.7 |
| `files` note: ticket done at once, the inbox position moves | `relay.md` R6 |
| Kill during a receive: next start deletes only files with the token | R.9 |
| Every path against 2.10.1 in both directions (friend, own, code, LAN, text, cancel) | BEA-004..010, 013, 017 compatibility lines, **two real systems** with the reference job of `ci.md` |

## Not in this document

- Byte layouts: `formats-transfer.md`, `formats-channel.md`, `formats-notes.md`, `formats-files.md`.
- The pacer, `Pace` and `LastNo`, strikes against a friend and silencing (CRY-022 to CRY-024, FRD-031): `relay.md`,
  `friends.md`; this document only asks and reports.
- Presence, `here` handling beyond BEA-027, own-device reports: `friends.md`.
- Streams and calls, which share the transit relay, the automatic-no places and spacing: `streams-and-calls.md`.
- The dangerous-file list, error code table, private temporary folders, `Later` start-up clean-up order: `storage.md`.
- Dialling, address rules: `dialler.md`. Card layout, which card wins: `notch-cards.md`. The Beam settings page: `hub.md`.
- Left open: the margin of the spacing (*proposal* 2 s, the pacer's); a way over port 443
  (BEA-028 option b, a later project; the meeter is the one place it would be added).
- **Shared asks, choices.** One name for the screenshot send, `SendFiles` (as `tools-outside.md`), and for the shelf,
  `ShelfAdd` (as `tools.md`, which owns the shelf). A sender's lost relay connection ends the try instead of meeting again (`formats-channel.md` 7.5: no
  secret is used twice; 2.10.1 can receive it either way). No separate Linux `Drop`, `DragOver`, `DragLeft` intents: both backends send the
  `Platform` events of *Inputs and outputs* (`platform-linux.md`, `platform-windows.md`), so there is one path.
- **Why this merge.** Draft c is the base: five parts and one slot cover every feature with the fewest pieces. Draft a
  brought the failure list (F1 to F40), the `Resumed` retry, the relay log rule and the plain UTF-8 Offer; draft b the state
  table of every part, the `Partial` member and the shared `declines` owner. Not taken: a's own `ReceivingIn` member and b's list of helper paths (one `{ Folder, Token }` per batch cleans up the same
  files with one save and no save per file);
  b's 120 s memory of seen secrets
  (a note older than 45 s is ignored anyway, so c's 45 s is enough); a's separate outgoing and incoming tables (b's cover
  the same cells with the card texts). Order of choice by ONBOARDING section 5: no data lost, works with 2.10.1, looks as
  2.10.1, fewest parts.
