# Streams and calls

Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md`, `docs/open-decisions.md`, `formats-streams.md`,
`formats-channel.md`, `formats-notes.md`, `crypto.md`, `transfer.md`, `overlay-window.md`, `events-and-effects.md`,
`storage.md`. Byte layouts are never repeated here: "streams 3.4" means that section of `formats-streams.md`, "channel 7"
that of `formats-channel.md`, "transfer M" the step of `transfer.md`. Values marked *proposal* are guesses that the planner
must confirm. Owner decisions follow the planner's default in `open-decisions.md` (CAL-002 a, CAL-003 a, CAL-004 a,
CAL-005 b and a, CAL-006 a, CAL-009 a, CAL-010 a, CAL-014 a, CAL-015 a, CAL-016 a, CAL-018 a, CAL-022 a, CAL-024 a,
CAL-026 a, CAL-027 a, CAL-028 a, CAL-029 as for Beam and a, CAL-031 a and a, CAL-032 b).

**Conflicts for the planner**

1. **Wayland capture.** Architecture 6.3 says screen capture on Wayland "starts with the helper programs and a warning".
   CAL-005 (planner's decision b) says the stream reads the X screen through XWayland, as 2.10.1 does, and that the helper
   programs serve single pictures only (LNX-027), never a stream. The chapter wins here: the stream reads the X screen; the
   warning comes before sharing. Architecture 6.3 needs rewording.
2. **Receiving-side pause (CAL-017).** This document owns CAL-017, but the pause is one record shared with files. It is the
   gate of `friends.md` G3, which drops a note before it reaches this area. This document keeps no pause of its own and only
   reports refusals with the fact `OfferDeclined(key)`.
3. **Automatic noes.** `transfer.md` owns the counter `declines` (0 to 2, its A.1). Streams and calls take
   from it through the fact table: `Beam` answers a fact `TakeDecline` with `DeclineGranted(bool)` in the same batch
   (*proposal*); the pair is in the fact table of `holm-core` and has its rows in `transfer.md` *Inputs and outputs*.
4. **Crossing calls (CAL-016).** The chapter says both new Holms "must pick the same one of the two calls" but not which.
   *Proposal* (step C.9): the call whose caller has the smaller public key (the 91 bytes of formats-identity 3, byte order) is kept. Not
   checked against anything; the CAL-016 test settles that both sides agree.
5. **Capture of other Holm windows (CAL-004).** `overlay-window.md` step 12 excludes the notch, the badge and the Holm
   window, and leaves "all other windows" to CAL-004. With CAL-004 a, every Holm window is excluded, including call,
   viewer, menu, colour picker, QR selection and shortcut windows. Settled: `overlay-window.md` step 12 now covers every Holm window.
6. **Stream picture queue.** `events-and-effects.md` *Limits* proposes 2 pictures per stream in the bounded queue. A viewer
   sends the Ack after handing the picture to the window (streams 3.2 step 4); a dropped picture in that queue is still
   acknowledged by this document (V.4), which matches "skipped but still confirmed" of CAL-007.
7. **Ending wait.** CAL-009 and CAL-024 want the goodbye to get out when Holm quits. `events-and-effects.md` F.3 waits for
   sockets to close, at most 10 s. This document caps each goodbye at 2 s, so quitting never waits longer than that for
   streams and calls.
8. **What `update.md` sees.** `update.md` hears `CallsRunning(bool)` from here.
9. **Two facts named `ShareEnded`.** Here it ends the capture protection of a live stream (`overlay-window.md`). The fact of
   the same name from `notch-cards.md` to `transfer.md` (the drag view closed) is a different fact and is to be renamed
   `ShareViewEnded`; this document neither sends nor hears it.
10. **Loss of 10 s (CAL-018).** A link notices silence after 12 s (CAL-023), so a cut of 10 s may go unnoticed. The
    acceptance line is read as: the reconnect text stays for as long as the loss lasts after it is noticed.
11. **Other documents.** `overlay-window.md` needs the window kinds, the full-screen effect and the fact `NotchAnchor` used
    here; `notch-cards.md` the card kind `CallWait` and the call row; `transfer.md` the fact `ReturnDecline`.

## Purpose

The user can show their screen live to up to 16 friends and make a one-to-one video call with a friend, end-to-end
encrypted, and both work with friends who still run 2.10.1. A dropped connection comes back by itself, a hostile partner
can do no more than end the connection, and Holm's own windows never appear in a stream. Separately, the notch shows calls
in other apps with their time and a mute button, and pauses music for any call.

## Features

| ID | Explained in |
| --- | --- |
| CAL-001 | Steps H.1 to H.6 (asking), state table *Stream host* |
| CAL-002 | Steps V.1 to V.3, state table *Stream invitation* |
| CAL-003 | Steps H.7, H.12 (badge, several viewers, 16 at most) |
| CAL-004 | Step H.8 (capture protection, with `overlay-window.md` step 12) |
| CAL-005 | Steps G.1 to G.4 (what is captured, lock screen, Wayland warning) |
| CAL-006 | Steps G.5 to G.8 and H.9 (quality, one picture per viewer, still screen) |
| CAL-007 | Steps V.4 to V.7 (viewer window) |
| CAL-008 | Steps R.1 to R.5 (stream reconnect) |
| CAL-009 | Step H.11 (stop, Beam off, update, quit) |
| CAL-010 | Step H.13 (activity and achievements) |
| CAL-011 | Steps H.10 and V.5 (limits of streams 3.4 and 3.5) |
| CAL-012 | Steps C.1 to C.4, state table *Call* |
| CAL-013 | Steps C.5 to C.7 (ringing) |
| CAL-014 | Step C.6 (automatic answers and their order) |
| CAL-015 | Step C.8 (missed call card) |
| CAL-016 | Step C.9 (one call at a time, crossing calls) |
| CAL-017 | Step P.2 (receiving gate of `friends.md` G3, shared pause) |
| CAL-018 | Step W.1 to W.4 (call window) |
| CAL-019 | Step W.5 (microphone and camera) |
| CAL-020 | Step S.1 to S.4 (sound) |
| CAL-021 | Step S.5 to S.7 (camera pictures) |
| CAL-022 | Step S.8 (device problems) |
| CAL-023 | Steps R.6 to R.9 (call reconnect) |
| CAL-024 | Step C.10 (hanging up) |
| CAL-025 | Step S.9 (limits of streams 4.2 and 4.6) |
| CAL-026 | Steps X.1 to X.5 (calls in other apps) |
| CAL-027 | Step X.6 (the call facts for `media.md` A1 to A3, which pauses and resumes) |
| CAL-028 | Step D.1 (developer stream and call to oneself) |
| CAL-029 | Step M.1 to M.3 (the connection, relay not reached) |
| CAL-030 | Step C.4 (the caller stays silent while it rings) |
| CAL-031 | Step P.1 (holding back an offer that would be ignored) |
| CAL-032 | **Not built** (planner's decision b): no menu entry for streams. Its acceptance line "the right-click menu has no entry for streams" is checked in *Tests* |

## State

### The parts

| Part | Crate, thread | What it is | Lives |
| --- | --- | --- | --- |
| **Desk** | `holm-social` module `calls`, in the core on the main thread, area `Calls` | every decision: the one stream host, invitations, viewer windows, the one call, app calls, the music pause link | always |
| **Capturer** | `holm-net`, one session thread | runs its own 42 ms clock; takes the screen with the function `grab_frame(screen id)` that the program `holm` hands to `holm-net`, paints the black areas, encodes, gives the bytes to the viewer links | from `CaptureStart` to `CaptureStop` |
| **Viewer link** | `holm-net`, two session threads (reader, writer) per viewer on the streamer | one viewer's channel: Paced, Frames, Alive, Acks, End | one connection |
| **Watch link** | `holm-net`, two session threads per watched stream | the viewer's channel: Watch, Frames, Acks, End; decodes pictures | one connection |
| **Call link** | `holm-net`, two session threads | the call's channel: answer, State, Sound, Video, Receipts, Alive, End | one connection |
| **Devices** | `holm-platform`, one session thread per open device (microphone, speakers, camera) | `AudioStreams` and `Capture` of architecture 6.1 | while a call runs |

`holm-net` depends on neither a backend nor `holm-media` (`crates.md` E1). The program `holm` hands it the functions it
needs (`crates.md` E1 rule 5): `grab_frame(screen id)`, one that takes a picture and encodes it as JPEG, and one that decodes a
received JPEG with the size checks of streams 6.3; there is no edge from `holm-net` to `holm-media` or a backend. Grabbing and
encoding are two functions, not one, because G.7 compares the pixels before encoding. The camera thread gets its
scale-and-encode function the same way.

Every link starts with the meeter `Transit` of `transfer.md` (step M of that document). The link code of
`transfer.md`'s Session is not reused: only its meeter is. A link's channel is `crypto.md` G.3; its secret is the note's
secret on the first connection and `reconnect_secret(n)` (crypto G.2) on attempt `n`.

### What the links and threads do by themselves

The Desk decides what happens; it does not handle single pictures or sound pieces.

- **Viewer link:** after it has read Watch with receipts it sends Paced by itself. It keeps the viewer's *busy* flag, last
  sent bytes and the 3 s Alive clock (streams 3.3). The capturer reads the busy flags of all viewer links and hands each new
  picture to the free ones. A tick with no free viewer takes nothing.
- **Closing time:** a session thread that registers its socket gives this document's goodbye cap as the closing time
  (`events-and-effects.md` E.6): 2 s, for the viewer's End 350 ms.
- **Watch link:** sends one Ack per Frame after Paced.
- **Call link:** sends Alive and Receipt by itself, keeps the send queues and patience clocks of S and R. It writes nothing
  but End, no Alive either, before its first `Send State` on a connection (that effect is its sign that the devices have
  opened or failed, S.8), and no Sound or Video before it has read the first message of the other side on that connection
  (streams 4.3). It holds the smoothed `rtt` and the camera quality of S.6 and hands the quality to the camera thread through a
  shared value of `holm-base`; neither passes through the core.
- **Sound and camera** do not pass through the core. The microphone thread puts 10 ms blocks on a bounded queue; four blocks
  are joined into one 640-sample piece as they arrive, without waiting for the writer, and put on the call link's queue of at
  most 6 pieces (the oldest dropped, streams 4.4). Received sound goes from the link reader to the speakers thread through a
  second queue, with the 240 ms and 60 ms rules of S.3. Microphone queue: blocks of 160 samples, 16 kHz mono 16-bit.
  The camera thread calls the function that `holm` put into the queues of the call (argument `queues` of
  `OpenCallDevices`, not an argument of the backend's `start`, because it fills this call's places with this call's quality)
  with each newest frame (top-down BGRA, width, height); that function
  takes a frame only when the link is ready (S.5), scales, encodes and fills the waiting place and the preview queue. Its
  JPEG goes to the link writer's one waiting place and the same picture, decoded, to the own-preview queue of the window. The
  friend's picture is decoded on the link reader and put on a picture queue of 2. All queues are types of `holm-base`, made by
  `holm` and given to both ends. The UI is the reading end of the two picture queues of a call: a push wakes the main loop,
  and the call window takes the newest picture from the queue and draws it.
- **Clocks in a link** (silence, Ack and send patience, Alive) start only when the exchange has begun: on the viewer when it
  has sent Watch, on the streamer when it has read Watch, on the caller when it has read Accept, on the callee when it has
  sent Accept, on a reconnected call when the relay has paired both. Before that a link waits and only the Desk's timers
  (45 s, 60 s, 70 s) or a closed connection end it. The meeting wait is always the link's own.

### Desk state (memory, main thread)

| Value | Type | Notes |
| --- | --- | --- |
| `host` | `Option<StreamHost>` | the own stream: `phase`, `screen: ScreenId` (fixed when going live), `quality` 30..75, `viewers: Vec<Viewer>` (at most 16), `since: Mono` (set when going live) |
| `Viewer` | struct | `friend`, `op` (of its current link), `paced: bool`, `rtt_ms: f64`, `attempt: u32` (last used), `attempts_left` 5..0, `state` (state table *Viewer on the streamer*) |
| `asking` | `Option<Asking>` | the one invitation that waits for an answer: `friend`, `secret`, `op`, `clicked_at: Mono` |
| `invitation` | `Option<Invitation>` | the one waiting stream invitation: `friend`, `secret`, `op`, `met: bool`, `link_gone: bool` |
| `seen` | list of `(secret, until)`, at most 64 | secrets of stream and call notes taken, kept 11 minutes (*proposal*, longer than the age window of `friends.md` D4); lost at exit |
| `black` | `Vec<Rect>` | the latest `BlackRects` |
| `watching` | `Vec<Watch>` | one per viewer window: `window` (a new `WindowId` each time), `friend`, `op`, `secret`, `attempt`, `attempts_left`, `state`, `fps`, `size`, `last_picture` handle |
| `call` | `Option<Call>` | the one Holm call: `number: u32` (counted up, never reused; names its queues), `friend`, `role` (caller, callee), `secret`, `op` (of the current link), `audio_op`, `camera_op` (of the last `OpenCallDevices` for microphone and speakers, and for the camera), `state` (state table *Call*), `attempt: u32`, `tries_left` 3..0, `mic_on`, `camera` (off, opening, on), `friend_mic`, `friend_camera` (both true, that is unmuted and on, until the first State), `window`, `started: Option<Mono>` (set when `state` first becomes InCall, never reset by a reconnect), `ended: Option<text>` (the reason shown in the window), `problems: Vec<DeviceProblem>`, `held: Option<Held>` (the crossing call of C.9) |
| `app_call` | `Option<AppCall>` | the call in another app now shown: `app`, `kind` (call app, browser), `since: Wall` (that of its recorder in `MicUse`), `muted: Option<bool>` |
| `cancel_guard_until` | `Mono` | 600 ms after the last fact `AcceptClicked`; *Cancel* and *Hang up* on a card do nothing before it. This area raises the fact when the user clicks *Accept*, *Watch* or *Share* on one of its cards, `transfer.md` when the user accepts an offer of its own, and both hear it, so the guard is shared with Beam (CAL-001) |
| `warning` | `Option<(friend, card id)>` | the Wayland warning that waits (H.4) |
| `noes` | list, first in first out | automatic or clicked noes that wait for their `DeclineGranted` (C.6). Facts are handled in order, so each answer belongs to the oldest entry |

`friend` in every struct is the public key and name of a friend; the made-up friend of D.1 has no key, and no fact of P.4 matches it.

### On disk

Nothing of this document is on disk, except that `pacing::ask` and `pacing::no` change the pace record, after which the Desk asks
for `Save(Holm3)`. Settings read here: `AirDrop` (*Beam*), `Relay`, `Calls`, `PauseForCalls`,
`MediaControls`, `ShareActivity`, `QuietHours`, `QuietFrom`, `QuietUntil` (`formats-files.md`, owned by `storage.md`).
Achievement counters (going live, whole minutes streamed, first picture watched) are written by `hub.md` (HUB-024) from
the facts of H.13. The pause and the offer pace per friend are in `holm3.json` `Pace` and `LastNo`, owned by `relay.md`.

Lost at the end of the program: everything above. A running stream, watch or call ends with a goodbye (H.11, C.10). A
restart clears the receiving pause only where `relay.md` says so (CAL-017 "a restart clears everything").

## Inputs and outputs

All types are in area `Calls` of `events-and-effects.md`. `OpId` ties every answer to its effect.

**Intents** (from the UI): `StreamTo(friend)`, `StopStreaming`, `StopWatching(window)`, `ToggleFullScreen(window)`,
`CallFriend(friend)`, `HangUp`, `ToggleMic`, `ToggleCamera`, `AppCallMute(bool)`, `DragWindow(window, Move or edge)` (the top bar or
an edge of a viewer or call window), `BadgeMeasured(window, width, height)` (H.7; sent by the UI after it has laid out the badge,
at first and at each change of size; it needs no `UserAct`). A system close request of such a window is `StopWatching(window)` or `HangUp`. A button on a notch card is not an intent;
it arrives as `CardAnswered`.

**Cards** (`notch-cards.md`). Each card has one `(kind, id)`; a new request with the same pair replaces its content.
`id` is a number the Desk counts up and never reuses: one for each attempt (asking, calling), each invitation, each ringing
call, the Wayland warning and each result that belongs to none of these. When an attempt's card changes kind (`CallWait` to
`CallInfo`), the Desk sends `CardDone` for the old one and the new request in the same turn. Where a text in this document is
written "A / B", A is the card's `title` and B its `line`. The `icon` of a card about a friend is their picture or initials,
except these, each on red `#FF453A`: "You're live" U+E93E, "Cancelled" U+E711, "Call cancelled" U+E717, the HM-S01 card,
"Couldn't stream to" and "Couldn't call" U+E783. The pop-outs about calls have the icon U+E717, the other pop-outs none.

| Card | Kind | Flags | Buttons (`Button(n)`) |
| --- | --- | --- | --- |
| Stream invitation | `StreamOffer` | waits | 1 *Watch*, 2 *Not now* |
| Ringing | `Call` | waits | 1 *Accept*, 2 *Decline* |
| Asking, calling, ringing out | `CallWait` | running | 1 *Cancel* or *Hang up* |
| Wayland warning | `CallWait` | waits | 1 *Share*, 2 *Cancel* |
| Result, error, missed call | `CallInfo` | hides after 5 s or 10 s | missed call: 1 *OK* |

The number is the button's `id`; button 1 is the main one. `CallWait` takes the card slot also over a
fullscreen app, with the notch hidden by choice, in quiet hours and with *Mute pop-outs*, like the card of an own
transfer. Over a fullscreen app it is drawn when that ends (`notch-cards.md` 4.8).

**When a card does not show or goes away.** `CardRefused` on the ringing card or the stream invitation: C.6 and V.1. On a
`CallWait` card of an invitation or call (the slot is taken): the attempt goes on and ends by its own times, without a card;
*Accepted* still opens the call window. On the Wayland warning: nothing is sent, and the pop-out "Busy with another transfer /
Try again in a moment" shows. (`CallWait` always takes the card slot, so these two come only if `notch-cards.md` cannot show
it at all.) On a result card: nothing. `CardDismissed` (a drag of the notch) on the ringing card, the stream
invitation: the Desk asks for the same card (same `id`) again at once, without a second chime
start and without a second link: the watch link (V.1) and the callee link (C.5) start at the first `CardShown` of that `id`
only. A `CardRefused` for the ringing card or the invitation asked for again is answered as C.6 and V.1 say, on the link that
exists. On the
Wayland warning it counts as *Cancel*. `CardTimedOut` comes only for cards that hide by themselves and is ignored.

Short messages are pop-outs: the P.1 refusals, "Stream ended" and "Couldn't reach {name}" as `Status`; "Call ended",
"{name} hung up" and the other ends of a call as `CallEnded`, 4 s for a Holm call and 3 s for a call in another app. Their look, and the
length of a `Status` pop-out, are those of their kind in `notch-cards.md`.

**Events:**

| Event | From | Meaning |
| --- | --- | --- |
| `Opened(NoteForArea)` or fact `NoteForArea { area: calls, note }`: sender, kind `stream` or `video-call`, note, age, `ticket` | `relay.md` R6, or `friends.md` after its gate held it (G2) | an opened invitation or call note (formats-notes). The Desk answers `Relay::Done(ticket)` at once for every such note, also a dropped one: nothing of it goes to disk |
| facts `FriendRemoved(key, by_me, name)`, `FriendBlocked(key)`, `IdentityChanged` | `friends.md` | P.4 |
| fact `PostAnswer { post, answer: Posted, Later { at, status } or Failed(error) }` | `relay.md` | the note went out or not. Below, `Posted`, `Later` and `PostFailed` name these three answers; `PostFailed` includes `Stopped` |
| `LinkPhase { op, phase }` | any link | `RelayReached`, `Met`, `Watching { paced }`, `NotNow`, `Answer(Accepted / Busy / NoAnswer / Declined / HungUp)`, `AcceptSent` (callee link: Accept has been written). A progress event of the operation; `LinkEnded` is its one final event (`events-and-effects.md` D) |
| `LinkEnded { op, end }` | any link | `Clean` (End read or sent), `Lost(ErrorKind)` (the other side closing the connection without End gives the kind `UnexpectedEof` or `ConnectionReset`; also a message the protocol refuses before the answer, kind *data not understood*, `HM-P01`), `Refused` (limit, streams 3.4), `Dropped` (limit, streams 3.5), `NobodyCame { reached_relay }`, `AddressRefused` (`transfer.md` M.1, `formats-channel.md` 5.1) |
| `Ack { op, rtt_ms }` | viewer link | a paced viewer confirmed |
| `Picture { op, picture, width, height }` (bounded picture queue, 2 per stream) | watch link | `picture` is a handle to the decoded pixels; it goes into `StreamView`, is counted for the fps line, and the first one gives the achievement |
| `PeerState { op, camera, mic }` | call link | State read |
| `CaptureFailed { op, kind: Skipped, NoScreen or TooLarge }` | capturer | a picture could not be taken, or was too large to send (G.5) |
| `CallDevice(OpId, device, Opened or Blocked or Missing or InUse or Failed)`, `CallDeviceSwitched(device)` | devices (`platform-windows.md`, `platform-linux.md`) | `device`: microphone, speakers, camera; one answer per device named in `OpenCallDevices`, a progress event: the Desk ends the number with `forget` when it closes those devices, so a late answer is dropped. A later failure for an open device adds its line (S.8). `CallDeviceSwitched` changes nothing shown |
| fact `MicUse(list of Recorder { name, key, since })` | `notifications.md`, from the platform's `Recording` | the microphone list: apps recording now; `key` is the program or package name, `name` the shown name, `since` the start time |
| `MicMuted(Option<bool>)` | platform `AudioControl` | the system microphone mute |
| `Capability(name, Available, Missing(reason) or Limited(what))` | platform (`System`) | `ScreenShare`, `CallSound` (microphone and speakers), `Camera` |
| `NetworkChanged`, `Resumed` | platform | addresses changed, the computer woke: `Nudge(op)` for every link that has not met yet |
| `WindowCreated(op, ok)`, `WindowLost(window)` | `OverlayWindow` | viewer, call and badge windows. Lost: `Destroy`, `Create`, then place and show again. A failed create is logged; for a viewer or call window it stops watching or hangs up |
| facts `CardShown`, `CardRefused(kind, id, verdict)`, `CardAnswered(kind, id, Button(n))`, `CardTimedOut`, `CardDismissed` | `notch-cards.md` | the answers to this area's cards |
| `DeclineGranted(bool)` | `transfer.md` | answer to `TakeDecline` (conflict 3) |
| facts `Busy(bool)`, `UpdateInstalling(bool)` | core fact table | `Busy` is `transfer.md`'s "the Beam slot is taken". `UpdateInstalling(true)` ends streams and calls (H.11, C.10) and refuses new ones (P.1, V.1, C.6); `UpdateInstalling(false)` ends that refusal |
| fact `BlackRects(Vec<Rect>)` | `overlay-window.md` step 12 | desktop device px, replaces the current list. It arrives in the same batch as `ShareStarted`, also when empty |
| fact `NotchScreen { id, rect }` | `overlay-window.md` | the monitor the notch is on: its id and its box in desktop device px |
| fact `NotchAnchor { cx, top, scaling }` | `overlay-window.md` | the notch's centre and top edge in desktop device px and the scaling there, after each placement; for the badge and for new windows |
| facts `FriendsChanged(snapshot)`, `IdentityHeld(Option<the identity>)` | `friends.md` | the Desk keeps the latest of each. From the snapshot: friend name, face, public key and card (inbox, server, trusted or not), own name, public key and device id. The identity handle (`crypto.md`) is what seals a note; `SendNote`'s `base` and `friend_on_relay` follow from the card as for chat (`chat.md`) |
| `Started`, `SettingsChanged(names, origin)` | program, `hub.md` | the values of *Settings read here*. "Beam" in this document is the setting `AirDrop`; the facts `BeamOff` and `BeamOn` of `transfer.md` are not used, because `BeamOff` also comes with an update |
| `DiskEvent::PermitChanged` | disk | P.1 |
| `MicMuteDone { op, result }` | platform `AudioControl` | answer to `MuteMic`; nothing is done with it, `MicMuted` carries the state really read |
| `Timer(Calls(key))` | scheduler | keys: `AskEnd` (the 70 s of asking, and of calling), `InviteEnd`, `Ring`, `RingEnd`, `AnswerEnd`, `BusyHold`, `Devices` (10 s), `Repost(op)`, `Reconnect(op)`, `GuardEnd`, `CloseWindow(window)`, `Second` (every 1 s with no tolerance while a Holm call is InCall or Reconnecting: rebuilds `CallView`) |
| `Ending` | system | |

**Effects:**

| Effect | Target | Meaning |
| --- | --- | --- |
| fact `SendNote { from: Calls, post, note, class, .. }` (below also `Relay::Post`) | `relay.md` | `stream` or `video-call` note with a fresh 16-byte secret |
| `Relay::Done(ticket)` | `relay.md` | the note is handled |
| `Save(Holm3)` | `storage.md` | after every `pacing::ask` and `pacing::no`, which change the pace record (`relay.md` P2) |
| fact `IdentityNeed` | `friends.md` | P.1 without an identity handle |
| `Start { op, link, meeter, secret, attempt, wait }` | Session | `link` is `Viewer`, `Watch`, `Call(Caller, Callee or Echo)` or `AutoNo(reason)`. Every `Start` takes a fresh `op`, a reconnect too; `Send`, `Cancel` and `Nudge` name the current one, which the Desk keeps. A `Call(Caller, Callee)` link also carries the call's `number` |
| `Send { op, what }` | Session | `Watch`, `NotNow`, `Answer(Accept / Decline(reason))`, `State`, `End`. A `Watch`, `NotNow` or `Answer` given before the relay paired both is sent as soon as it has |
| `Cancel(op)` | Session | as `events-and-effects.md` E.6: the receiving side is shut at once, the link writes nothing after the message it is writing and closes; the whole socket is shut at the closing time at the latest. No goodbye is owed |
| `Nudge(op)` | Session | drop the open try to the relay and start a new one at once (`transfer.md` M.5) |
| `CaptureStart { op, screen: ScreenId }` / `CaptureMask(Vec<Rect>)` / `CaptureQuality(q)` / `CaptureStop(op)` | `Capture` (capturer thread) | quality starts at 60 at each `CaptureStart`. It takes no picture before its first `CaptureMask`. `CaptureMask` does not wait in the capturer's queue: the program writes the list into a shared value of `holm-base` as it dispatches the effect. `CaptureStop` is followed by `forget(op)` |
| `OpenCallDevices(OpId, devices, call number)` / `CloseCallDevices(devices)` | `Devices` | `devices` is any of microphone, speakers, camera; also how the camera is switched off and on. A call opens with two effects, one for microphone and speakers (`audio_op`) and one for the camera (`camera_op`); the camera switched on again takes a new number. The program `holm` makes one set of queues and one shared quality value for each call number at its first `Start`, hands them to every link of that number and adds the queues to `OpenCallDevices` when it passes it to the backend |
| `DropCallQueues(number)` | `Program` | at the end of every call and held call, also one that never opened a device; for a call that did, after `CloseCallDevices` |
| `MuteMic(OpId, bool)` | `AudioControl` | X.4 |
| `Create(op, window, kind: Badge, Viewer or Call)`, `Place`, `Show`, `Activate`, `SetFullscreen(window, bool)`, `BeginDrag(window, Move or edge)`, `Destroy(window)` | `overlay-window.md`'s window trait | LIVE badge, viewer windows, call window. A viewer or call window is placed in the middle of the `NotchScreen` box; every new one gets a new `WindowId` |
| fact `WindowShowing(WindowId, Rect)` | `overlay-window.md` | sent in the same batch as each `Show` above |
| view updates `StreamView`, `CallView` | UI | the *Views* below |
| `Sound::Chime` | Sound | ring, BEA-022 |
| facts `Card(Request)`, `CardDone(kind, id)`, `Popout(Request)` | `notch-cards.md` | the cards and pop-outs above |
| facts `ShareStarted` / `ShareEnded` | `overlay-window.md` | H.8 |
| fact `SourceChanged(Call(Option<{ logo, title, started, muted }>))` | `notch-cards.md` | the call in another app (X.3); on every change of the app call shown; `None` when it ends, with `Calls` off, and for a Holm call |
| facts `CallHeard(key)`, `SendFailed(key)` (a post or session to that friend ended failed, not `Later`) | `friends.md` | P.2, M.2 |
| facts `CallsRunning(bool)`, `ReturnDecline`, `CallsBusy(bool)`, `CallStarted`, `CallEnded`, `Activity(Streaming { viewers } / InCall { app } / None)`, `OfferDeclined(key)`, `WentLive`, `StreamedMinutes(n)`, `FirstPictureWatched`, `TakeDecline`, `CallApp(Option<program>)`, `AcceptClicked` | core fact table | heard by transfer, notch-cards, media, friends, hub; `CallApp` by `notifications.md`; `CallsRunning` by `update.md`; `ReturnDecline` by `transfer.md` |

`CallsBusy(true)` holds while an invitation of this side waits for its answer, a stream invitation waits for the user, or a
call is before its answer (calling, ringing, accepting). `CallsRunning(true)` holds while a stream is live, an invitation of
this side waits, or a call exists in any state, from the first ring; it does not depend on `ShareActivity`. This area uses
`Busy` only; it ignores `NotchCanShow` and `TaskCardBusy` (a finished card does not make a friend's offer busy). While `CallsBusy` holds, `transfer.md` answers a file offer with the
automatic no, and a drag on the notch is ignored. A running call or stream does not set it.

`pacing::ask(to, class) -> Go | Wait(at)` (the pacer of `relay.md` P2, class `offer`) and `pacing::no(friend)` (P4) are calls
inside the core, not effects. A refusal by this side's user is not one of them: it is the fact `OfferDeclined(key)` (P.2).

**Views.** `StreamView`: the badge (text and tooltip of H.7, or none) and for each viewer window its title, face, latest
picture, fps line, the text over the picture, the picture's opacity and *full screen*. `CallView`: name, face, *friend muted*,
duration or reconnect text, *ended* (the reason text, or none), *friend camera*, *connected* (true from the first InCall on), *mic on*, *camera on*, the device lines of S.8 and
*full screen*. The badge window exists whenever the view has a badge (H.7). The call's pictures are not in the view: the UI takes them from the two queues and chooses the text of W.3.

## Steps

### P. Before anything is sent or shown

1. **Sending gate (CAL-031).** While the write permit is not `Open` (`PermitChanged`) calls and streams are off and nothing is
   sent to friends: `StreamTo`, `CallFriend`, *Watch* and *Accept* show `first.not-yet` (`first-start.md` P2, step 3).
   Without an identity handle nothing is sent: the Desk sends the fact `IdentityNeed`, `friends.md` does what its I1 and I3
   say, and the user clicks again. `StreamTo` and `CallFriend` then check, in this order: Beam off ("Turn on Beam to stream" /
   "Turn on Beam to call"); for a stream, the friend already watches, a reconnecting viewer included ("{name} is watching already"), 16 viewers (H.12), an
   invitation to the same friend still waits (nothing happens), or screen capture is not available (H.4, G.4); for a call, a
   call exists ("You're in a call already"); `Busy(true)`, an invitation of this side that waits, or a call before its answer
   or an update installs ("Busy with another transfer / Try again in a moment"). These are what "another task card is running"
   means in CAL-001 and CAL-012; a card that only waits for a click (a stream invitation, a friend request) is not one. So only
   one invitation or call waits at a time. Then
   `pacing::ask(to, class)`. On `Wait(at)` the friend's Holm would ignore the offer (15 s between offers, on average one per
   30 s, plus 2 s reserve; the pause after a refusal of 30, 60, 120, 240, 300 s): nothing is sent and the user reads "You can
   call {name} again in {n} s" (CAL-031; `n` is the seconds up to `at`, rounded up, at least 1; for a stream "You can stream to {name} again in {n} s", *proposal*). Offers are not
   queued.
2. **Receiving gate (CAL-017).** The gate of `friends.md` (G1 to G4) has already dropped what comes from no friend, from a blocked key, inside the
   pause after a decline (30, 60, 120, 240, then 300 s: after one *Decline* a note 25 s later is dropped and one 31 s later
   rings) or above the offer rate; none of these start a pause and none reaches this area. Every `stream` or `video-call` note of a
   friend that reaches this area and is not `waited` gives the fact `CallHeard(key)` (a sign of life, `friends.md` O1), also
   one that is then dropped or answered busy. This area drops without answer a note
   whose age is over 60 s (stream) or 30 s (call), a call note without a whole 16-byte secret, and a secret in `seen`.
   A click on *Decline* or *Not now* and 45 s without a click give the fact `OfferDeclined(key)`. An automatic
   answer gives none, and neither does a ringing call that ends before the 45 s (the caller hung up, no meeting in 20 s).
3. **What counts as a refusal on the sending side** (CAL-031): the Desk calls `pacing::no(friend)` on "can't watch
   now", on "declined the call" and on "didn't answer" (with or without `HM-R02`). "Busy", a call or invitation the user
   cancelled and `HM-R01` call nothing; only the 15 s apply. `relay.md` keeps this across restarts.

4. **A friend goes.** `FriendRemoved` (by either side) and `FriendBlocked` end at once everything with that key: the
   friend's viewer in the own stream (`Send End`, removed, no reconnect), an invitation of this side (`Cancel`), their stream
   invitation (card goes, link cancelled, no Not now), windows watching them (`Send End`, window destroyed), and a call or
   held call (hang up as C.10; "Call ended"). `IdentityChanged` does this for every friend. None of this starts a pause.

### M. Meeting and the relay (CAL-029)

1. Every link meets on the transit relay with the meeter of `transfer.md` step M: address `Relay` or
   `transit.magic-wormhole.io:4001`, 3 s between tries, the token and side as in channel 5. There is no direct connection.
2. Waits: streamer and caller start their link on `Posted`, with the wait min(60 s, 69 s minus the time since the click), so
   the link reports 1 s before the Desk's 70 s timer; viewer 25 s; callee 20 s; reconnects as in R. If `Posted` has not come when
   the 70 s end, the user reads "didn't answer". `Later` without a status arms `Repost` for `at` within the same 70 s; `Later`
   with a status, or `PostFailed`, ends the attempt with "Couldn't stream to {name}" / "Couldn't call {name}" and its code.
   `Repost` follows `relay.md` P3: the Desk calls `pacing::ask` again; `Go` sends the `SendNote` again with the same secret,
   `Wait(at)` arms `Repost` for `at` if that is still within the 70 s, else nothing more is sent and the 70 s end the attempt.
   A streamer's or caller's link that ends with `NobodyCame { reached_relay: false }` shows "Couldn't stream to {name}" /
   "Couldn't call {name}" with the line of `HM-R01` (storage S10 order 4), 10 s, never "didn't answer" (CAL-029 a). With
   `reached_relay: true` it shows "didn't answer" with `HM-R02` at once, without waiting for the 70 s timer. For a watch link this is V.2 and R.1; for a callee it is
   a missed call while ringing and "Couldn't reach {name}" after *Accept* (C.5).
   A link that ends `AddressRefused` ends the attempt at once, is not reconnected, and shows "Couldn't stream to {name}" /
   "Couldn't call {name}" (viewer and callee: in place of the card that was waiting) with the line "this relay address is
   not allowed" (BEA-024); never "didn't answer" and never `HM-R01`. A failed post or link also gives `SendFailed(key)`.
3. Channel roles: streamer and caller are initiators; viewer and callee are not (streams 1).
4. `transfer.md` M.7 (10 s for a first message) does not apply to stream and call links: the other side may stay silent for
   as long as the waits of step 2 and the silence limits of streams 3.4 and 4.6 allow. A callee and a streamer's link hear
   nothing by design until the answer.

### H. Hosting a stream

1. **Asking (CAL-001).** After P.1 the Desk makes a secret and posts the `stream` note; on `Posted` it starts a viewer link.
   Card texts in order: "Asking {name} to watch… / Sending the invitation" (until `Posted`), "Waiting for {name}… / Invitation
   sent · their notch shows Watch" (until `Met`), "{name}'s notch is open / Waiting for them to click Watch…" (after `Met`),
   each with *Cancel*. Nothing is captured before `Watching`.
2. **The answer.** The link reads the first message (streams 3.2 step 2). `Watching { paced }`: the viewer is added, the
   card says "You're live / {name} is watching your screen · Stop in the red badge" for 5 s, the badge shows (H.7).
   `NotNow`: "{name} can't watch now / They clicked Not now, or are busy", 5 s.
3. **Ends of asking.** 70 s after the click without an answer: "{name} didn't answer / Error HM-R02 · offline, Holm closed,
   or the invitation didn't reach them", 10 s, unless M.2 gives HM-R01. *Cancel* (after the 600 ms guard): `Cancel(op)`,
   "Cancelled", 5 s; no message goes to the viewer. Beam off: "Cancelled". *Stop*, an update and `Ending`: `Cancel(op)` and
   `CardDone` for the asking card, no text. Any other failure: "Couldn't stream to {name}"
   with its code, 10 s. A friend older than 1.9 never answers: "didn't answer".
4. **Wayland warning (CAL-005).** When the capability `ScreenShare` is `Limited("X11 windows only")` (Linux under
   Wayland) and no stream is live, `StreamTo` shows, after the local checks of P.1 and before `pacing::ask`: "Only some windows
   will be visible to {name} on this desktop" (*proposal* for the text) with *Share* and *Cancel*. *Share* runs the local checks of
   P.1 again and continues at `pacing::ask`; *Cancel* sends nothing. A ringing or invitation card puts the warning back in the
   queue of `notch-cards.md`, from where it returns. A waiting warning is not an invitation that waits (P.1, C.6): a second
   `StreamTo` replaces it, and Beam off, `UpdateInstalling(true)`, `Ending` and P.4 for that friend drop it with `CardDone`.
5. **Going live.** At the first `Watching`: the screen is fixed (the id of the last `NotchScreen`), `black` is emptied, `quality` is 60, fact
   `ShareStarted` (H.8), `CaptureStart`, fact `WentLive`, `since` = now, badge window. The first `CaptureMask` goes out only
   when the `BlackRects` that answers `ShareStarted` arrives, so no picture is taken with an old or missing list. From here the stream is *live* until it is
   stopped or ends by H.11, also while nobody is connected and only an invitation or a reconnect is left.
6. **While live, more friends** can be invited from the chat header or *Active now*, one waiting invitation at a time; each
   runs H.1 to H.3 into the same `host`.
7. **Badge (CAL-003).** A window of its own, centred on `NotchAnchor.cx`, top 40 units (times `scaling`) below
   `NotchAnchor.top`, moved when the anchor changes, always
   on top, without system title bar, not in the task bar, never taking the keyboard. It shows also while the notch is hidden. The window is exactly
   as large as the box: after `Create` succeeded the UI lays the box out from `StreamView` and sends `BadgeMeasured` (width and
   height in device-independent units); only then the Desk sends `Place` (size times `scaling`) and `Show`, and `Place` again
   at each new size or anchor. A rounded box (radius 16, fill `#141416`
   at 95 %, 1-unit edge `#FF453A` at 40 %, padding 6 by 5) holding: "● LIVE" 11 bold on a red pill (radius 5, padding 7, 2,
   7, 3); the text, 12, with 8 units before and 10 after; *Stop*, 12 semibold, on a pill of radius 10 (padding 10, 2, 10, 3).
   The red is `#FF453A`, all text is white, the *Stop* pill has the running design's `selected` fill (`look.md`).
   The text is
   "{name} is watching", "{n} watching" (names in the tooltip;
   names and `n` count connected viewers only), "Waiting for viewers…" while only invitations run,
   "Reconnecting…" when nobody is connected and a viewer reconnects. *Stop* ends the stream (H.11).
8. **Holm windows out of the picture (CAL-004).** `ShareStarted` makes `overlay-window.md` exclude every Holm window from
   capture, and every window opened while live from its first picture. Where exclusion is refused or the system has none
   (Linux), `overlay-window.md` reports one rectangle per Holm window (the notch: its visible shape plus 8 units) with
   `BlackRects`, again whenever one changes; the Desk passes each list on with `CaptureMask` (also an empty one), and the capturer paints the
   latest list black in each picture before encoding. The capturer reads the shared list before it takes a picture and again
   after, and paints the rectangles of both, so a window reported while the picture was being taken is covered. If one window
   is refused, all are painted.
   `ShareEnded` gives the windows back to other recorders.
9. **Pictures to viewers (CAL-006).** Every 42 ms, if at least one connected viewer is free, the capturer takes and encodes
   one picture at the current quality. For each free viewer: bytes differ from that viewer's last bytes → Frame; equal and 3 s
   since the last message to that viewer → Alive (the link's own clock also sends it when captures fail). A paced viewer is
   busy until its `Ack`; any viewer is busy while a send to it runs. A joining or reconnected viewer gets a Frame at once.
10. **Viewer limits (CAL-011).** The viewer link applies streams 3.5 in that order. Going over a limit ends the link as
    `Dropped` without a word; unasked Acks change no quality. No Ack for 15 s, or a send over 15 s: `Lost`. Both are followed
    by the reconnect of R.3, as streams 3.5 says; only an End from the viewer is a clean end.
11. **Stop (CAL-009).** *Stop*, Beam off, `UpdateInstalling(true)`, and `Ending` do the same: `CaptureStop`, `Send End` to every
    viewer link in parallel (each link finishes the message it is writing, then End, at most 2 s, then shuts), cancel the
    asking link (card as H.3), fact `ShareEnded`, destroy the badge, pop-out "Stream ended". The same happens when the last viewer left and
    no invitation or reconnect is left (the stream ends by itself). Viewers that are reconnecting are not reached.
12. **The 17th (CAL-003).** With 16 viewers, `StreamTo` stops at P.1 with "The stream is full · 16 friends watch already"
    (*proposal* for the text); no invitation goes out. The 16 are the connected and the reconnecting viewers. A 17th Watch
    that still arrives (a late answer) is answered by closing its channel.
13. **Activity and achievements (CAL-010).** This area sends one `Activity` at a time, on each change the first that holds:
    `Streaming { viewers: n }` (`ShareActivity` on, at least one viewer connected), else `InCall { app }` (X.3), else `None`.
    For a stream, `friends.md` O6 turns it into the note members: friends read "Streaming their
    screen" and "to {n} friends" (to one: "to one friend"), never names; it goes before any other activity. Facts: `WentLive` once per stream; `StreamedMinutes(whole
    minutes)` at the end, none under a minute, also when Holm quits.

### G. Capturing (Capturer)

1. **What (CAL-005).** The whole screen fixed at H.5, as large as it is at each picture, with the pointer, scaled by streams 6.1 (at most 1280 on the longer
   side, never enlarged). The pointer is drawn scaled, but at least 12 pixels for a 32-pixel pointer (factor `max(scale,
   12/32)`); a pointer picture that is broken or larger than 256 × 256 is skipped (*proposal* for 256).
   `grab_frame(screen id)` answers `Ok(picture)` with the box of the screen in desktop device px at that moment, or
   `Err(Unavailable)` or `Err(NoScreen)`. The black rectangles are placed with that box, so a changed screen size or
   position needs no message; a viewer takes pictures of any size.
2. **A picture can't be taken** (lock screen, password question; `Err(Unavailable)`, and `Err(NoScreen)` after a first
   picture was taken): `CaptureFailed { kind: Skipped }`; the tick goes on. The
   viewer links still send Alive every 3 s (CAL-005 a), so viewers stay connected.
3. **No screen at all:** there is no `NotchScreen` when going live, or the first `grab_frame` of a `CaptureStart` answers
   `Err(NoScreen)` (the system knows no such screen or no display can be opened): `CaptureFailed { kind: NoScreen }`: the card "Couldn't read the
   screen / Error HM-S01 · the screen couldn't be captured", 5 s, replaces "You're live" (the same card kind and `id`), and the stream ends as H.11 without
   the pop-out, so viewers read that it stopped.
4. **Partial or no screen** (CAL-005 proposal): when the capability of screen capture is `Missing`, or `Limited` for any
   reason but the Wayland one of H.4 (capability `ScreenShare`), P.1 shows the HM-S01 card and nothing is sent.
5. **Encoding.** JPEG at `quality`. A JPEG of 1 048 576 bytes or more is not sent: `CaptureFailed { kind: TooLarge }`; the
   Desk sets its `quality` to 30 and sends `CaptureQuality(30)`.
6. **Quality steps.** On each new `Ack`: the viewer's `rtt` is smoothed (streams 6.2), then `quality` steps once by the
   largest `rtt` of all viewers: over 700 ms −10, over 400 ms −4, under 200 ms +3, kept in 30..75. A new quality is sent to
   the capturer.
7. **Still screen (CAL-006 a).** The capturer keeps a 64-bit hash of the last captured pixels (after black areas) and the
   quality of its last encoding. Same pixels and same quality: the last bytes are reused without encoding. The same screen
   is encoded again when the quality changed, so it still sharpens up to 75 (six pictures from 60).
8. The capturer takes a picture only while one viewer is connected and free (H.9).

### V. Watching

1. **Invitation (CAL-002).** After P.2: automatic Not now (C.6 says how) when Beam is off, `Busy(true)`, an invitation of
   this side waits, a call is before its answer, or an update installs. Otherwise, if `invitation` exists, the older one gets
   an automatic Not now and is replaced (no pause): the Desk sends `CardDone` for its card and asks for a new card with a new
   `id` in the same turn, so the newer invitation gets its own `CardShown` or `CardRefused` and its own link. The card is "{name} is streaming / Watch their
   screen?" with *Watch* and *Not now*, no sound, also in quiet hours and with *Mute pop-outs*. It shows during a Holm call and
   while streaming or watching. The Desk asks for the card first; `notch-cards.md` answers in the same turn of the core.
   On `CardShown` a watch link starts (meeting 25 s), so the streamer sees "{name}'s notch is open". On `CardRefused` (full
   screen, hidden by choice) no watch link starts and the answer is an automatic Not now.
2. **The card holds** while it waits: a file offered meanwhile gets the automatic no of `transfer.md` A (CAL-002 a). The card
   goes, without a window, when: 45 s pass (Not now if the link lives; `OfferDeclined`); the watch link ends `Clean`: before Watch it
   read any message or the end of the byte stream (streams 3.2 step 2) (CAL-002 a); Beam is switched off (Not now is sent, at once or if met within 5 s; CAL-002 a). A link that ends
   `Lost` with `UnexpectedEof` or `ConnectionReset` after `Met` is the streamer's close: the card goes (the streamer's *Cancel* only
   closes). `NobodyCame` or any other `Lost` while the card waits sets `link_gone` and leaves the card.
   `UpdateInstalling(true)` does to a waiting card what Beam off does; `Ending` cancels its link.
3. ***Watch*** sends Watch `57 52` (at once, or when met) and opens the viewer window with "Connecting to {name}…". ***Not
   now*** sends Not now and gives `OfferDeclined`. If the watch link is gone, or ends `NobodyCame` or `Lost` after *Watch*, the
   window goes through the reconnects of R.2 (CAL-007).
4. **Window (CAL-007).** Dark, 1100 × 700, at least 420 × 280, titled "{name}'s screen", centred, in front, no system title
   bar; the friend's face, red LIVE, "{n} fps · {width}×{height}" updated every 2 s, *Full screen* ("Full screen
   (double-click)"), *Stop watching* ("Stop watching (Esc)"). Double-click or F11 toggles full screen; Esc leaves full
   screen, else stops watching. The top bar moves the window except when maximised or full screen. The picture keeps its
   shape. Several windows can exist. The window stays when the Holm window closes, when Beam goes off and
   while an update installs; `Ending` does V.7 for every window.
   The fps line is made at the first `Picture` that comes 2 s or more after the last line: the pictures since then divided by
   the seconds, rounded to the nearest whole number, with the size of this picture. It stays while no picture comes.
5. **Reading (CAL-011).** The watch link applies streams 3.4 in that order. A refusal ends the link as `Refused`: the
   window says "Stopped watching {name}'s stream", no reconnect. A decryption failure is `Lost` (R.1). A Frame is checked
   (streams 6.3: JPEG only, header size first, at most 2560 per side and 4 194 304 pixels), decoded on the link's reader
   thread and handed to the bounded picture queue (2 per stream); after the hand-over the Ack goes out if paced, also when
   the picture is later dropped from the queue or not drawn (conflict 6). A damaged or too large picture is skipped and
   still acknowledged.
6. **Texts.** Before the first picture "Connecting to {name}…"; while reconnecting the last picture at 45 % and "Connection
   lost · Reconnecting to {name} (n/5)…"; at the end the last picture at 25 % and "{name} stopped streaming" (End read),
   "Lost connection to {name}'s stream · Error HM-… · reason" (attempts used up), or "Stopped watching {name}'s stream"
   (a refusal of V.5). The window then stays until the user closes it.
7. **Stop watching** (Esc outside full screen, the button, closing the window): `Send End` (finish the message being written,
   then End; both together given 350 ms), shut, and destroy the window. The first `Picture` of each window gives fact `FirstPictureWatched`.
8. **Look of the window:** background `#101012`; top bar 44 high, `#18181A`, with the face, the name, "LIVE" 11 bold on a red
   box (radius 4), the fps line 11 faint, and the two buttons (30 high, label 12). The face is 26 and sits 12 from the left;
   the name is semibold with 10 units on each side; 10 units before the fps line. The buttons have radius 6, padding 10 at the
   sides, glyph 12 (U+E740 *Full screen*, U+E711 *Stop watching*), 6 units, the label; white at 13 % under the pointer; 2
   apart, 6 from the right. All text on the window is white unless named otherwise; the text before and over the picture is
   15, `dim`, centred.

### R. Reconnecting

Stream (CAL-008):

1. A watch link that ends `Lost` (20 s silence, read or write failure, decryption failure) or `NobodyCame` after *Watch* is
   reconnected; `Clean` and `Refused` are not. A viewer link that ends `Lost` or `Dropped` is reconnected; `Clean` is not.
2. **Viewer:** waits 1 s, `attempt` += 1, starts a watch link on `reconnect_secret(attempt)` with a 12 s meeting wait, and
   sends Watch first. Up to 5 attempts per window in all; a success gives none back. Then V.6 "Lost connection".
3. **Streamer:** starts at once with `attempt` = the number of the attempt on which it last read Watch (0 for the first
   connection) + 1; 1 s pause after each failed one; 5 in all per viewer. Each attempt has a meeting wait of 12 s; Watch must
   have been read within 15 s of the attempt's start (streams 5).
   The link keeps both times itself from `wait` and ends `Lost` or `NobodyCame`; the Desk has no timer for them. The viewer stays in `host` as *reconnecting*; the badge
   counts it as H.7 says.
4. Every attempt, also a failed one, uses up its number; the numbers never start again. A new viewer link after a
   reconnect starts at streams 3.2 step 1 (Watch, Paced).
5. An attempt needs no note and is not paced (P does not apply).

Call (CAL-023):

6. A call link ends `Lost` after 12 s without a message, a send over 8 s, a read or write failure, a decryption failure,
   or a limit of streams 4.6.
7. Both sides: `attempt` += 1 and start at once (no pause) a call link on `reconnect_secret(attempt)` with an 18 s meeting
   wait (the link keeps it itself and ends `NobodyCame`); 20 s is the outer limit of the whole attempt up to pairing, which the
   18 s always reach first. A reconnect is *successful* as soon as the relay has paired both,
   before any message (streams 5). Up to 3 tries in a row; a successful one gives 3 new tries, `attempt` keeps counting
   (4, 5, …).
8. While reconnecting: microphone and camera stay open; the window shows "Reconnecting (n/3)…" in place of the duration
   until the call is back (CAL-018 a), the last picture at 40 %; the duration counts on. After the last try: "The
   connection was lost".
9. After a reconnect there is no ringing and no answer; both send State first (streams 4.3).

### C. Calling

1. **Start (CAL-012).** After P.1: secret, `video-call` note; on `Posted` a call link as caller. Card: "Calling {name}… /
   Sending the call" (until `Posted`), "Calling {name}… / Their notch rings once the call reaches it" (until `Met`), both with
   *Cancel*; then "Ringing {name}… / Waiting for them to answer" with *Hang up*. No dial tone.
2. **Answer.** The link reads streams 4.2 step 4. Accepted: the card goes, the call window opens (W), the devices open,
   `state` = InCall. The callee's window and devices open when its link reports `AcceptSent`, and `state` becomes InCall then. Texts otherwise: "{name} is busy / They're in another call or can't take calls now" (5 s, no pause),
   "{name} declined the call" (5 s), "{name} didn't answer" (no-answer reason, or End read; 5 s), "Call cancelled" (5 s),
   "Couldn't call {name}" with its code (10 s; HM-P01 for streams 4.2 refusals). No answer at all: "{name} didn't answer /
   Error HM-R02 · offline, Holm closed, or the call didn't reach them", 10 s (or HM-R01 by M.2).
3. **Times.** Meeting at most 70 s after the click (60 s after `Posted`); the answer at most 60 s after `Met` (`AnswerEnd`),
   then the Desk sends End (the ringing there stops) and the card says "didn't answer". *Hang up* while ringing sends End.
   *Cancel* before `Met` cannot be told: the friend's notch rings up to 20 s, then shows a missed call. A friend older than
   2.9.1: "didn't answer" with HM-R02.
4. **Silence while ringing (CAL-030).** From `Met` to the answer the caller's link writes nothing except End. It accepts up
   to 60 Alive or empty messages from the callee (streams 4.2). After Accept, State goes first.
5. **Ringing (CAL-013).** After P.2 and C.6, the card "{name} is calling / Video call" with *Accept* and *Decline*, up to
   45 s. If `CardShown` says `sound`, the chime plays at once and every 3 s (never in quiet hours); *Mute pop-outs* has no
   effect; no other card can replace it. On `CardShown` a call link starts as callee (meeting 20 s). *Accept* gives the link `Send Answer(Accept)`, which
   it writes once met, and `state` = Accepting; when it reports `AcceptSent` the window and devices open (before that: no
   window, no camera light). A link that ends before `AcceptSent`, or no meeting within the 20 s: "Couldn't reach {name}", 4 s,
   and no reconnect (streams 4.2 step 2).
   The first message read after Accept belongs to the call. What arrives between the click and the sent Accept is
   the first message of the call: Accept is still written (streams 4.2 step 2). Until the user clicks *Accept* the callee
   link takes any message as the caller
   hanging up: it ends itself (`Clean` for End, else `Lost`), as it does on a close. Ringing stops as a missed call (C.8) on
   any `LinkEnded` while ringing (except `AddressRefused`, M.2): a message or close, no meeting within 20 s, the link lost. 45 s without a click: Decline with reason "no
   answer" (`02`), `OfferDeclined`, and the missed call of C.8.
6. **Automatic answers (CAL-014),** in this order: Beam off, or the capabilities `CallSound` and `Camera` are both
   `Missing` → Decline `02`; busy (a call exists in any state, `Busy(true)`, an invitation of this side waits, an update
   installs, a stream invitation waits) → Decline `01`; `notch-cards.md` answers the ringing card with `CardRefused` (full
   screen or hidden by choice) → Decline `02`. Waiting for a friend request does not count as busy (CAL-014 a); a call in
   another app, streaming and watching do not either. An automatic answer first sends fact `TakeDecline`; with
   `DeclineGranted(false)` (matched by order, `noes` in *Desk state*) nothing is answered (at most two at once, together with files and streams). It runs as link
   `AutoNo(reason)`: one try, meet, send the Decline (Not now for a stream), shut, all within 5 s. On its `LinkEnded` the
   Desk sends `ReturnDecline`, once for every place granted. Every other *Decline* or *Not now*
   of this side takes a place the same way, whatever its cause (a click, 45 s, Beam off, a replaced or refused invitation);
   without one its link is cancelled and nothing is sent. With one, the link has 5 s from then to meet, send and shut, and
   the Desk sends `ReturnDecline` on its `LinkEnded`. A refusal with no or an unknown
   reason is read as "declined".
7. **Beam off or `UpdateInstalling(true)` while ringing:** the ringing stops, no missed call shows, the link sends Decline `02`.
8. **Missed call (CAL-015).** "Missed call from {name}" on a card for 10 s, *OK* closes it. Nothing is kept: no chat line,
   no unread count. A call that never rang leaves no trace. The call is over as soon as the card is asked for: a new call in
   either direction is not held up by it.
9. **One call, crossing calls (CAL-016).** A `video-call` note while `call` exists is answered busy (C.6), except a note from
   the friend that this side is calling while that call is still before the answer (*proposal*, conflict 4). That note never
   rings; its callee link starts (meeting 20 s) and is kept as `held`, silent:
   - if this side's public key (the 91 bytes of formats-identity 3, compared byte by byte) is larger than the friend's, this side gives up its own call (its link
     sends End if met, else is cancelled; no card text) and accepts the held call at once;
   - otherwise this side keeps its own call. When its own call is accepted, the held link answers busy. When its own call
     ends as busy, "didn't answer" or a failure, the held call is accepted at once, without a card for the own call: this is
     the case of a friend on old Holm, which answers every call busy while it calls itself.

   An End, a close, `NobodyCame` or `Lost` on the held link before it is accepted drops `held` and shows nothing. *Cancel* or
   *Hang up* of the own call makes the held link answer busy. A friend's busy answer can arrive before their note: after
   `Answer(Busy)` with no `held` the Desk drops its own call link (every later event of it is late), arms `BusyHold` for 3 s
   (*proposal*) and keeps the calling card (state *Busy hold* of the call table); a `video-call` note from that friend in this
   time is accepted at once; when it fires, "{name} is busy" shows. The same holds for `declined` and "didn't answer" answers:
   once an answer is read that is not Accept, the link's later events are late (`cancel(op)`). Only after busy does the Desk
   wait the 3 s. `pacing::no` of P.3 is called also when the held call is then accepted. Neither side reads "is busy". A note from
   anyone else is answered busy as before.
10. **Hanging up (CAL-024).** The button, closing the window, Beam off, `UpdateInstalling(true)` and `Ending` hang up: the link
    finishes the message it is writing, sends End (at most 2 s in all: every stream and call link registers this closing time
    with its socket, `events-and-effects.md` E.6, so it also holds at `Ending`), shuts; the program starts that closing time when it passes on `Send End`
    (as `events-and-effects.md` E.6), so a write that hangs is cut too; the devices close, the camera even while
    opening. Both notches show for 4 s "Call ended" (this side) or "{name} hung up" (End read), "The connection was lost" or
    "The call stopped because of an error" (`WorkerDied` naming the call link or a device thread), with the length as m:ss,
    from an hour h:mm:ss. Hanging up while reconnecting cannot be told to the friend.

### W. The call window

1. Dark, 960 × 620, at least 480 × 360, titled "Video call with {name}", centred, in front, not always on top. The friend's
   picture large keeping its shape; the own picture 208 × 128 at the bottom right, mirrored, only shown locally.
   Look: background `#101012`, white text. "Overlay" below is `#101012` at 60 %, the red is `#FF453A`, "faint" and "dim" are
   the running design's colours (`look.md`). Top left a pill: overlay, radius 16, padding 6, 5, 14, 5, 14 from the edges, with
   the face 24, 8 units, the name 13 semibold, the muted mark (glyph U+EC54, 13, red), 10 units, the duration 12 faint. Top
   right: a round button of 34 (glyph U+E740, 13), 14 from the edges. Bottom centre, 22 from the edge: three round buttons of
   54, 18 apart: microphone (U+E720, muted U+EC54, 20), camera (U+E714, 20), hang up (U+E717, 22, turned by 135 degrees, on
   red). Round buttons are white at 20 %, at 33 % under the pointer; an off button is white at 93 % with `#101012` glyph.
   The own picture: radius 12, a 1-unit edge of white at 25 %, 16 from the right, 92 from the bottom, on overlay; camera off:
   glyph U+E714, 22, faint. The device lines of S.8: white 12, wrapped at 460 wide, on overlay (radius 10, padding 12, 6, 12,
   7), centred, 92 from the bottom. The placeholder of step 3 is centred: the face 112, the name 20 semibold, the line 13
   faint, 12 apart.
2. Top left: name, a red mark when the friend is muted, the duration (or the reconnect text of R.8). Bottom: *Mute*, *Camera*, *Hang up*;
   top right: *Full screen*. Keys M, V, F11, double-click; Esc leaves full screen, else nothing. Tooltips "Mute (M)" /
   "Unmute (M)", "Turn camera off (V)" / "Turn camera on (V)", "Hang up", "Full screen (F11)". *Mute* and *Camera* turn
   white with a crossed-out sign while off. Two quick clicks on a button are not a double-click on the picture.
3. While `friend_camera` is false no picture of the friend is drawn, even if one is held; switched on again, the held one
   shows until a newer one comes. Without a picture to draw: their face with "Connecting…", "Waiting for their camera…" (camera on, no picture yet) or
   "Camera off".
4. Pictures over 4096 on a side are not shown, but receipted (streams 6.3; its pixel limit is never reached). At the end the reason (the text of C.10)
   stands in place of the duration and under the face, no picture is drawn, and the window closes after 3 s. If closing the
   window ended the call, it is destroyed at once. Closing the window hangs up.
5. **Microphone and camera (CAL-019).** Both start on. *Mute* stops sending Sound (the device stays open) and sends State.
   *Camera* off closes the camera (its light goes out), on opens it again; while opening it counts as off. A camera that
   cannot open counts as off. Without a microphone *Mute* does nothing and the State says muted. State goes first on
   every connection and on each change (streams 4.3). This mute is not the system mute of X.4.

### S. Sound and pictures of a call

1. **Sound (CAL-020).** Microphone and speakers are the system's communication devices; no choice in Holm; echo
   suppression is asked of the system. Capture at 16 kHz mono 16-bit; pieces of exactly 640 samples (40 ms).
2. Sending: at most 6 Sound messages wait; a 7th pushes out the oldest. Sending order State, Receipt, oldest Sound, Video
   (streams 4.4). Nothing is sent while muted.
3. Playing: a piece that would leave more than 240 ms waiting is dropped; after a gap 60 ms of silence first (streams
   4.5). Waiting sound counts the queue between link reader and speakers thread and the device buffer together (streams 4.5).
4. A device unplugged: the device thread reopens the new default device (Windows by itself; Linux leaves it to the sound
   server).
5. **Pictures (CAL-021).** Camera frames scaled by streams 6.1 (within 640 × 480, even sides, never enlarged), unmirrored,
   One Video on the way; free at its Receipt or after 4 s. A camera picture is scaled and encoded only when none waits and none
   is on the way, and 66 ms or more after the last one taken (streams 4.4).
6. Quality 55 at the start and when the camera is switched on, 30..70, stepped by the call link before each picture by the smoothed `rtt`
   (one step each time the link says it is ready for a picture; the camera thread then encodes the next frame with that
   quality):
   over 500 ms −10, over 250 ms −4, under 150 ms +2; kept over a reconnect. The link sets it back to 55 when it is given a `Send State` that turns the camera from off to on. The call link holds `quality` and steps it; camera pictures do not pass through the core.
7. Camera choice: the front camera if the system names one, else the first usable; on Windows shared with another app if
   possible.
8. **Device problems (CAL-022 a).** Nothing is sent until microphone and speakers have opened or failed: the Desk sends the
   first `Send State` when both have answered `CallDevice`, or when `Devices` fires after 10 s (under the
   partner's 12 s). On each connection no Sound and no Video is sent before the first message from the friend has been read
   on it; State and Alive are not held back. End on hang-up is never held back. Each failed device is listed, also one lost during the call without replacement:
   "{device}: none found", "{device}: blocked by the system's privacy settings", "{device}: another app is using it",
   "{device}: couldn't be opened", for "Microphone", "Speakers", "Camera". The call goes on with what works.
9. **Limits (CAL-025).** The call link applies streams 4.2 (before the answer) and 4.6 (during). Going over is `Lost` (R.6);
   a bad Sound message is ignored but counted. The partner cannot switch on this side's devices or see anything before
   *Accept*. *Hang up* always works.

### X. Calls in other apps

1. **Who (CAL-026).** From `MicUse` (same record as the microphone dot, NTF-014; `Privacy` off does not stop it). Call
   apps by program name, any case: `Discord`, `DiscordPTB`, `DiscordCanary`, `Teams`, `ms-teams`, `Zoom`, `slack`,
   `Telegram`, `Signal`, `Skype`, `WhatsApp`, `WhatsApp.Root`, `CiscoCollabHost`, `webexmta`, `Webex`; by part of a Store
   package name: `WhatsAppDesktop`, `MSTeams`, `MicrosoftTeams`, `SkypeApp`, `TelegramDesktop`, `Zoom`. Browsers: `chrome`,
   `msedge`, `firefox`, `brave`, `opera`, `librewolf`, `vivaldi`. Camera alone is no call. Holm itself never counts.
   Linux binaries are first brought to these names: `google-chrome`, `google-chrome-stable` → `chrome`; `brave-browser` →
   `brave`; `microsoft-edge` → `msedge`; `firefox-bin`, `firefox-esr` → `firefox`; `zoom`, `ZoomWebviewHost` → `Zoom`;
   `teams`, `teams-for-linux` → `Teams`; `discord` → `Discord`; `telegram-desktop` → `Telegram`; `signal-desktop` →
   `Signal`; `skypeforlinux` → `Skype`; `whatsapp-for-linux` → `WhatsApp`.
2. **Which.** Call apps before browsers, then the longest running. The time counts from the start of its current recording;
   a new recording or another app starts at 0:00 without "Call ended" for the first.
3. **Shown.** The shown name is `name` of `MicUse`, which the backend makes as for the microphone line: a known program gets
   its usual name (Chrome, Edge, Firefox, Brave, Opera, LibreWolf, Discord, Teams for `Teams`, `ms-teams`, `MSTeams` and
   `MicrosoftTeams`, Zoom, Slack, Telegram, Signal, Skype, WhatsApp, Webex for `CiscoCollabHost` and `webexmta`). The logo is
   the bundled messenger mark when the program or package matches Discord, WhatsApp, Telegram, Signal or Slack by the
   messenger table of `notifications.md` N2, else a green phone (every browser too). Closed notch: the logo and the time in
   green, 190 × 32, a red mark while muted. Open notch: row "{app} call" or "Call in {app}" for a browser, with time and
   *Mute* / *Unmute*. While the call is shown, fact `CallApp(Some(program))` (the `key` of its recorder), else `CallApp(None)`,
   to `notifications.md` (NTF-015, NTF-016). The Desk hands this to the notch with `SourceChanged(Call(..))`: `logo`, `title`
   (the row text above), `started` (the recorder's `since`) and `muted`; `notch-cards.md` draws closed and open form and
   counts the time, and its *Mute* button is the intent `AppCallMute`. At the end "Call ended" with the length. Order among views: `notch-cards.md` (after hover, sharing, task
   cards, phone link, volume, pop-outs, dictation; before downloads, media, timer). Activity for friends: H.13.
4. **Mute** sets the system microphone mute for every app. An unknown mute state shows as not muted.
5. `Calls` off: everything hidden at once, no "Call ended", no "In a call" activity. A Holm call never shows here
   (CAL-026 a).
6. **Music pause (CAL-027 a).** `media.md` pauses and resumes (A1 to A3, its state table), this area only tells it when calls
   run: fact `CallStarted` when the first of these begins and `CallEnded` when none is left: a call app or browser recording
   (also with `Calls` off), or a Holm call from *Accept* or from the friend's Accept. So changing from one call app to another
   is one call. `notifications.md` therefore keeps the topic `Privacy` wanted while `PauseForCalls` is on, also with `Calls`
   and `Privacy` off. What the player then does (resume only what Holm paused, the user's own play wins, the switches) is
   `media.md` A1 to A3, which holds the cases of `CallPauseTests`.

### D. Developer builds

1. **CAL-028.** Only in developer builds, the program reads two variables once and, after `Started`, sends the core the event
   `DevSwitch(Stream or Call)`, which starts it without any check of P; a stream or call that already exists refuses it.
   `HOLM_DEV_STREAM=1` starts a stream to a viewer window of
   the same Holm, `HOLM_DEV_CALL=1` a call to an echo. `Start` then carries the meeter `Pipe(op of the other end)` (an
   in-memory byte pipe that is paired at once) in place of `Transit`; the secret is fresh as always. The friend is a made-up
   one named "Test" with no key; no network, note or pacer. Stream: a viewer link and a watch link, Watch sent without a
   card. Call: a caller link and a second call link of role `Call(Echo)`, which does all of this by itself in the link, nothing through
   the core: it answers Accept and State with camera on, sends every Video it reads back unchanged, receipts it, drops Sound
   and opens no device. Release builds do not read the
   variables.

### State table: Stream host

States: **None**; **Asking** (the first invitation waits, nothing captured, no badge); **Live** (from the first `Watching`
until the stream ends, also with nobody connected).

| State \ Event | `StreamTo` | `Watching` | `NotNow` / ask ends | viewer `Lost` / `Dropped` | viewer `Clean` | last viewer, invitation and reconnect gone | `CaptureFailed NoScreen` | *Stop* / Beam off / update / `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| None | P.1 → Asking | late, dropped | late, dropped | late, dropped | late, dropped | nothing | late, dropped | nothing |
| Asking | refused (P.1) | H.5 → Live | card text → None | n/a (not connected) | n/a | → None, no "Stream ended" | n/a | cancel link → None |
| Live | P.1 (one waiting invitation at a time) | add viewer | card text | R.3 | remove; badge | H.11 → None | G.3 → None | H.11 → None |

After H.11 the links still writing their goodbye are no longer part of the host; their `LinkEnded` is late, and a new
`StreamTo` starts a new host.

### State table: Viewer on the streamer

*Meeting* is the asking link, before the Desk holds a viewer. *Pacing*, *Free* and *Busy* are states of the viewer link in
`holm-net`; the Desk only knows a viewer as connected or reconnecting.

| State \ Event | Watching | Frame sent | Ack | 15 s no Ack / send | `Lost` / `Dropped` | End read | Stop | first message not Watch |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Meeting | → Pacing (paced) or Free | n/a | n/a | n/a | asking failure | n/a | `Cancel` | "can't watch now", removed |
| Pacing | n/a | n/a | n/a | → Lost | R.3 | removed | End | n/a |
| Free | n/a | → Busy | unasked, counted | n/a | R.3 | removed | End | n/a |
| Busy | n/a | n/a | → Free, quality step | → Lost | R.3 | removed | finish, End | n/a |
| Reconnecting | → Pacing or Free | n/a | n/a | n/a | next attempt, or removed after 5 | removed | not reached, removed | removed for good |

### State table: Stream invitation

| State \ Event | `Met` | *Watch* | *Not now* | 45 s | streamer ends | `NobodyCame` / `Lost` | newer invitation | Beam off |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Shown, not met | → Shown, met | window, Watch once met | Not now when met; card goes | card goes; Not now if met within 5 s | card goes | → Link gone | Not now; replaced | card goes; Not now if met within 5 s |
| Shown, met | n/a | Watch; window | Not now; card goes | Not now; card goes | card goes (End or close) | → Link gone | Not now; replaced | Not now; card goes |
| Link gone | n/a | window; R.2 | card goes | card goes | n/a | n/a | replaced | card goes |

### State table: Watch window

| State \ Event | first picture | `Lost` / `NobodyCame` | End read | `Refused` | Esc / button / closed |
| --- | --- | --- | --- | --- | --- |
| Connecting | → Showing | → Reconnecting | → Over | → Over | End, destroy |
| Showing | stays | → Reconnecting | → Over | → Over | End, destroy |
| Reconnecting | → Showing | next attempt; after 5 → Over | → Over | → Over | cancel, destroy |
| Over | late | late | late | late | destroy |

Beam off, an update and closing the Holm window change nothing here (CAL-007); `Ending` is the last column in every state.

### State table: Call

States: **None**; **Calling** (note, meeting); **Ringing out** (met, waiting for the answer); **Ringing in**; **Accepting**
(clicked, not met); **Busy hold** (C.9); **InCall**; **Reconnecting**. When a call ends the state is None at once; the cards, and the call window
with its reason for 3 s (`CloseWindow`), run out by themselves.

| State \ Event | `CallFriend` | note from friend | `Met` | answer read | *Accept* / *Decline* | link ends while ringing | 20 s / 45 s / 60 s / 3 s | *Hang up* / *Cancel* / window closed | `Lost` | Beam off / update / `Ending` | End read |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| None | P.1 → Calling | P.2, C.6 → Ringing in or auto answer | late | late | late | late | nothing | nothing | late | nothing | late |
| Calling | refused | C.9 | → Ringing out | n/a | n/a | n/a | 70 s: "didn't answer" → None | `Cancel`, "Call cancelled" → None | failure text → None | `Cancel`, "Call cancelled" (not at `Ending`) → None | n/a |
| Ringing out | refused | C.9 | n/a | C.2 → InCall or None (busy: C.9) | n/a | Alive counted (C.4) | 60 s: End → None | End, "Call cancelled" → None | failure text → None | End, "Call cancelled" (not at `Ending`) → None | "didn't answer" → None |
| Ringing in | refused | busy | stays (link waits) | n/a | *Accept*: → Accepting. *Decline*: `00` → None | missed → None | 20 s not met: missed; 45 s: missed, `02` → None | n/a | missed → None | Beam off: `02` → None; else no card → None | missed → None |
| Accepting | refused | busy | stays; `AcceptSent` → InCall | n/a | n/a | n/a | 20 s: "Couldn't reach {name}" → None | link cancelled, "Call cancelled" → None | "Couldn't reach" → None | link cancelled, "Call cancelled" (not at `Ending`) → None | n/a |
| Busy hold | refused | from that friend: accept → Accepting; else busy | late | n/a | n/a | n/a | 3 s: "{name} is busy" → None | "Call cancelled" → None | late | "Call cancelled" (not at `Ending`) → None | late |
| InCall | refused | busy | n/a | n/a | n/a | n/a | n/a | C.10 → None | R.7 → Reconnecting | C.10 → None | "{name} hung up" → None |
| Reconnecting | refused | busy | → InCall, State first | n/a | n/a | n/a | try over: next try or "connection lost" → None | shut, not told → None | next try | shut → None | "{name} hung up" → None |

"Late" and "n/a" events are dropped and counted as late (`events-and-effects.md` A.1). The facts of P.4 apply in every
state of all five tables. So does `LinkEnded(AddressRefused)`, with the texts of M.2: an invitation or a call before its
answer goes to None; a viewer on the streamer is removed; a watch window goes to Over; a call in Accepting, InCall or
Reconnecting goes to None; on a reconnect no further attempt is made. The card events are under *Inputs and outputs*.

## When something goes wrong

| Step | What fails | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| P.1 | the pacer says wait | "You can call {name} again in {n} s" | nothing sent | by the user |
| M | relay not reachable | "Couldn't reach the relay", HM-R01 | nothing | 3 s between tries within the wait |
| H.3, C.2 | nobody came | "didn't answer", HM-R02 | nothing | by the user |
| C.2 | answer over 16 bytes or 61 ignored messages | "Couldn't call {name}", HM-P01 | nothing | no |
| G.3 | no monitor | HM-S01 card | nothing | by the user |
| G.2 | one picture fails | nothing; Alive keeps viewers | the stream | next tick |
| G.5 | picture over 1 MiB | nothing; quality 30 | the stream | next tick |
| H.8 | exclusion refused | nothing; all Holm windows painted black | the stream | at each `ShareStarted` |
| H.10, V.5 | partner over a limit | viewer: "Stopped watching {name}'s stream"; streamer: badge count drops | the rest of the stream | streamer: R.3; viewer: never |
| R.2, R.7 | attempts used up | "Lost connection to {name}'s stream · Error HM-… · reason" (code and reason by `storage.md` S10 for how the last attempt ended) / "The connection was lost" | window with last picture | no |
| S.8 | device missing, blocked, in use, failed | the device line in the call window | the call | at camera *on* only |
| C.10, H.11 | goodbye cannot be written in 2 s | nothing more; the other side reconnects and ends with its own text | nothing | no |
| V.5 | picture damaged or too large | nothing | the stream | next picture |
| any | a session thread dies (`WorkerDied`) | a stream: a link as `Lost` of that link; the capturer as G.3 (HM-S01, the stream ends); a call: it ends with "The call stopped because of an error" | Desk state | stream: by R; call: no |
| any | sleep (`Resumed`) | links read silence as `Lost` | Desk state | by R |

Codes and their order are `storage.md` S10. The only thing saved for this area is the pace record in `holm3.json` (`Save(Holm3)`, `relay.md`); a full disk changes nothing in a running
stream or call.

## Limits

| What | Value | Source |
| --- | --- | --- |
| Viewers | 16 | CAL-003, streams 7.2 |
| Capture | every 42 ms, longer side 1280 px | CAL-005, CAL-006 |
| Stream quality | 60, 30..75, steps −10/−4/+3 at 700/400/200 ms | CAL-006 |
| Call quality | 55, 30..70, steps −10/−4/+2 at 500/250/150 ms | CAL-021 |
| rtt smoothing | 0.6 old + 0.4 new | streams 6.2 |
| Alive | stream 3 s per viewer; call 2 s | CAL-006, CAL-023 |
| Ack patience, send patience | stream 15 s; call 8 s | CAL-006, CAL-023 |
| Silence | viewer 20 s; call 12 s | CAL-008, CAL-023 |
| Reconnect | stream 5 in all, 12 s (15 s), 1 s pause; call 3 in a row, 18 s (20 s), no pause | CAL-008, CAL-023 |
| Asking, calling | 70 s after the click, 60 s after the note; answer 60 s | CAL-001, CAL-012 |
| Invitation card | 45 s; viewer meeting 25 s | CAL-002 |
| Busy answer held back | 3 s (*proposal*) | CAL-016 |
| Seen secrets | 11 minutes, 64 entries (*proposal*) | CAL-002, CAL-013 |
| Ring | 45 s, chime every 3 s; callee meeting 20 s | CAL-013 |
| Note age | stream 60 s, call 30 s | CAL-002, CAL-013 |
| Automatic answers | 2 at once with files, 5 s each | CAL-014, `transfer.md` A |
| Cards | 5 s results, 10 s errors and missed call, 4 s call end and "Couldn't reach" | CAL-001, CAL-012, CAL-015, CAL-024 |
| Goodbye | at most 2 s per link; viewer End 350 ms | CAL-009, CAL-024, streams 3.2 |
| Cancel guard | 600 ms | CAL-001 |
| Viewer picture | 2560 px side, 4 194 304 px | CAL-007 |
| Call picture | 640 × 480 sent; 4096 px per side shown | CAL-018, CAL-021 |
| Sound | 16 kHz mono, 640-sample pieces, 6 waiting, 240 ms at the speaker, 60 ms cushion | CAL-020 |
| Video | one on the way, 4 s, one waiting, 66 ms | CAL-021 |
| Message limits | streams 7.2 | CAL-011, CAL-025 |
| Device opening | 10 s (*proposal*, under the partner's 12 s) | CAL-022 |
| Picture queue | 2 per stream | `events-and-effects.md` |
| Picture sizes | sent: stream 1280 px, camera 640 × 480; accepted from a friend: more, as above (older and other Holms) | streams 6 |
| Threads | capturer 1; 2 per viewer (32 at most); 2 per watch; 2 per call plus 1 per open device | architecture 3.2 |
| Offer pace | 15 s, one per 30 s, 2 s reserve; pause 30, 60, 120, 240, 300 s in 10 min | CAL-017, CAL-031 |

## Windows and Linux

- **Screen:** Windows captures the monitor of the notch; Linux reads the X screen, also under XWayland, with the warning
  of H.4 before sharing on Wayland. Wayland without XWayland: Holm does not start. The desktop portal is a later second
  implementation of `Capture` (LNX-029).
- **Capture protection:** Windows excludes Holm windows (Windows 10 2004 or newer, else black); Linux always paints black
  (`overlay-window.md`).
- **Camera:** Windows names a front camera and can share a camera with another app; Linux finds only cameras that appear as
  ordinary video devices (V4L2), takes the first usable, never shares.
- **Sound:** Windows communication devices, switching to a new default by itself; Linux `libpulse` loaded at run time, the
  sound server moves streams. Without `libpulse` microphone and speakers are "none found" (S.8); the button stays.
- **App calls:** Windows from the consent record and sound sessions; Linux from recording streams (`platform-*.md`).
- Nothing in this document is hidden on one system; the stream and call buttons are always there.

## Tests

| Acceptance | Proven by | Needs a real system |
| --- | --- | --- |
| CAL-001 (watch, not now, cancel) | core test with a scripted link: phases → texts; nothing captured before `Watching` | no |
| CAL-002 (45 s, full screen, Beam off, cancel) | core test of the invitation table; link test that Not now goes out after Beam off when met | no |
| CAL-003 (two viewers, 17th) | core test: badge text, end by itself; P.1 refuses the 17th | no |
| CAL-004 (chat, call window not seen) | overlay test: `ShareStarted` excludes every window kind; picture test that black rectangles cover them | Windows and Linux for the real capture |
| CAL-005 (sizes, lock, Wayland) | vectors streams 9.5; capturer test with failing captures: Alive every 3 s, viewer not lost after 60 s; Wayland warning shown | lock screen on both |
| CAL-006 (slow and fast, still screen, 800 ms) | link test with two scripted viewers; quality vector 60 → 50 → 40 → 30; still screen: encoder called once per quality | no |
| CAL-007 (Esc, stopped streaming) | window test; End within 350 ms; a link with `NobodyCame` after *Watch* reconnects | no |
| CAL-008 (brief cut, attempt 3, sixth drop) | link test over a local relay; reconnect vectors streams 9.1; recorded run against 2.10.1 (`ci.md`) | local relay |
| CAL-009 (stop, Beam off, quit) | link test: End delivered while a Frame is being written; two viewers told in parallel | no |
| CAL-010 (count, no names) | fact test: `Activity(Streaming { viewers: 1 })` has no names | no |
| CAL-011 (25 Alive, 20 unasked Acks, PNG) | refusal vectors streams 9.4; picture check skips PNG | no |
| CAL-012 (accept, hang up while ringing) | core and link test; old Holm on the other side in `ci.md` | local relay |
| CAL-013 (quiet hours, 45 s) | core test: chime effects only outside quiet hours; `02` after 45 s | no |
| CAL-014 (in a call → busy, friend request → rings) | core test of the order in C.6 | no |
| CAL-015 (missed 10 s) | core test | no |
| CAL-016 (new–new, new–old) | two cores with scripted links and keys in both orders; busy answer before and after the other note; old Holm in `ci.md` | local relay |
| CAL-017 (25 s nothing, 31 s rings) | gate test of `friends.md` G3 with `OfferDeclined` from this area and a fake clock | no |
| CAL-018 (camera off, Esc, reconnect text 10 s) | window test: a held picture is hidden at `PeerState` camera off; after `Lost` the reconnect text stays over ten `Second` ticks (the 10 s count from the moment the loss is noticed, R.6) | no |
| CAL-019 (V, M) | core test: State `4d02` and `4d01`; `CloseCallDevices` effect for the camera | camera light on both |
| CAL-020 (1 s pause, headset) | playout test with scripted pieces; unplugging | both, real devices |
| CAL-021 (sizes) | vectors streams 9.5 | no |
| CAL-022 (no camera, two missing) | scripted `CallDevice(.., Missing)` answers; window lists both | no |
| CAL-023 (10 s, attempt 2, 3 tries) | link test over a local relay with a cut; recorded run against 2.10.1 | local relay |
| CAL-024 (1:05, hang up mid-picture) | duration formatter; link test End after a large Video | no |
| CAL-025 (20 Alive, odd sound) | vectors streams 9.4 | no |
| CAL-026 (3:00, order, 0:00) | core test with scripted `MicUse` | both, a real call app once |
| CAL-027 (pause once, user play, Holm call) | core test: `CallStarted` and `CallEnded` once per call; `media.md` T22 for the player | no |
| CAL-028 (developer build) | developer build test with the variables, network off | no |
| CAL-029 (port 4001 blocked, old and new) | link test with a refused local port → HM-R01; `ci.md` both directions | local relay |
| CAL-030 (old Holm rings 40 s) | link test: caller writes nothing between `Met` and the answer; `ci.md` with 2.10.1 | local relay |
| CAL-031 (5 s after decline, five redials) | core test: `pacing::no` calls of P.3; pacer test of `relay.md` with a fake clock | no |
| CAL-032 (no menu entry) | menu test: the right-click menu has no stream entry | no |
| H.5, H.8 (first picture) | capturer test on the black-paint path: the first picture holds no Holm window | no |
| P.4 (friend removed or blocked) | core test: stream, watch, invitation and call with that key end | no |
| H.8 with a file drag during a stream | core test: capture protection stays | no |
| C.6 (places returned) | core test with `transfer.md`: after automatic answers end, `declines` is 0 again | no |

## Not in this document

- Byte layouts, limits per message, reconnect secrets: `formats-streams.md`; channel and relay greeting:
  `formats-channel.md`; notes: `formats-notes.md`; keys: `crypto.md`.
- The meeter, the shared `declines` counter and the switch Beam: `transfer.md`. The pacer: `relay.md`; the receiving
  gate, the pause and the silence of CRY-024: `friends.md`.
- Window exclusion and black rectangles: `overlay-window.md`; which card wins in the notch: `notch-cards.md`; the
  microphone dot and its record: `notifications.md`; players and the pause for calls: `media.md`; system calls: `platform-windows.md`,
  `platform-linux.md`; error codes: `storage.md` S10; recorded runs against 2.10.1: `ci.md`.
- Left open: a lasting trace for missed calls (CAL-015 b, later); the desktop portal on Wayland (LNX-029); another relay
  port for company networks (CAL-029, decided with BEA-028); the crossing-call rule (conflict 4).
- CAL-032 is not built (planner's decision b).
- Separate capability names `Microphone` and `Speakers`: this document keeps `CallSound` (`platform-windows.md`), one name
  for both (fewest parts); `platform-linux.md` has to use it.
- `SourceChanged(Call(..))` without `title`: kept, because the open notch row shows that text, as in 2.10.1 (X.3).
