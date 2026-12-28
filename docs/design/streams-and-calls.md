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
2. **Receiving-side pause (CAL-017).** This document owns CAL-017, but the pause is one record shared with files and
   chat silence: `relay.md` holds `Pace` and `LastNo`, `friends.md` owns CRY-023 and CRY-024, `transfer.md` no longer reads `LastNo` for
   the received side; the received-side pause is the gate of `friends.md` G3. This document reads the same gate and reports refusals to it; it keeps no pause of its own. If `relay.md` names the
   gate differently, only the names here change.
3. **Automatic noes.** `transfer.md` owns the counter `declines` (0 to 2, its A.1). Streams and calls take
   from it through the fact table: `Beam` answers a fact `TakeDecline` with `DeclineGranted(bool)` in the same batch
   (*proposal*); the pair is in the fact table of `holm-core` and has its rows in `transfer.md` *Inputs and outputs*.
4. **Crossing calls (CAL-016).** The chapter says both new Holms "must pick the same one of the two calls" but not which.
   *Proposal* (step C.9): the call whose caller has the smaller 32-byte public identity key (byte order) is kept. Not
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
| CAL-017 | Step P.2 (receiving gate, shared pause) |
| CAL-018 | Step W.1 to W.4 (call window) |
| CAL-019 | Step W.5 (microphone and camera) |
| CAL-020 | Step S.1 to S.4 (sound) |
| CAL-021 | Step S.5 to S.7 (camera pictures) |
| CAL-022 | Step S.8 (device problems) |
| CAL-023 | Steps R.6 to R.9 (call reconnect) |
| CAL-024 | Step C.10 (hanging up) |
| CAL-025 | Step S.9 (limits of streams 4.2 and 4.6) |
| CAL-026 | Steps X.1 to X.5 (calls in other apps) |
| CAL-027 | Step X.6 (music pause) |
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
| **Capturer** | `holm-net`, one session thread | takes the screen, scales, encodes JPEG, hands bytes to the viewer sessions | while live and at least one viewer is connected |
| **Viewer link** | `holm-net`, two session threads (reader, writer) per viewer on the streamer | one viewer's channel: Paced, Frames, Alive, Acks, End | one connection |
| **Watch link** | `holm-net`, two session threads per watched stream | the viewer's channel: Watch, Frames, Acks, End; decodes pictures | one connection |
| **Call link** | `holm-net`, two session threads | the call's channel: answer, State, Sound, Video, Receipts, Alive, End | one connection |
| **Devices** | `holm-platform`, one session thread per open device (microphone, speakers, camera) | `AudioStreams` and `Capture` of architecture 6.1 | while a call runs |

Every link starts with the meeter `Transit` of `transfer.md` (step M of that document). The link code of
`transfer.md`'s Session is not reused: only its meeter is. A link's channel is `crypto.md` G.3; its secret is the note's
secret on the first connection and `reconnect_secret(n)` (crypto G.2) on attempt `n`.

### Desk state (memory, main thread)

| Value | Type | Notes |
| --- | --- | --- |
| `host` | `Option<StreamHost>` | the own stream: `phase`, `monitor` (fixed when going live), `quality` 30..75, `viewers: Vec<Viewer>` (at most 16), `asking: Vec<Asking>`, `since: Mono`, `streamed_ms` |
| `Viewer` | struct | `friend`, `op`, `paced: bool`, `rtt_ms: f64`, `attempt: u32` (last used), `attempts_left` 5..0, `state` (state table *Viewer on the streamer*) |
| `invitation` | `Option<Invitation>` | the one waiting stream invitation: `friend`, `secret`, `op`, `shown_at: Mono`, `met: bool` |
| `watching` | `Vec<Watch>` | one per viewer window: `friend`, `op`, `secret`, `attempt`, `attempts_left`, `state`, `fps`, `size`, `last_picture` handle |
| `call` | `Option<Call>` | the one Holm call: `friend`, `role` (caller, callee), `secret`, `op`, `state` (state table *Call*), `attempt: u32`, `tries_left` 3..0, `mic_on`, `camera` (off, opening, on), `friend_mic`, `friend_camera`, `quality` 30..70, `rtt_ms`, `started: Mono`, `problems: Vec<DeviceProblem>` |
| `app_call` | `Option<AppCall>` | the call in another app now shown: `app`, `kind` (call app, browser), `since: Mono`, `muted: Option<bool>` |
| `paused_player` | `Option<PlayerId>` | the player Holm paused for a call (X.6); shared rule with `media.md` MED-025 |
| `cancel_guard_until` | `Mono` | 600 ms after the user accepted something; *Cancel* does nothing before it (shared with Beam) |

### On disk

Nothing of this document is on disk. Settings read here: `AirDrop` (*Beam*), `Relay`, `Calls`, `PauseForCalls`,
`MediaControls`, `ShareActivity`, `QuietHours`, `QuietFrom`, `QuietUntil` (`formats-files.md`, owned by `storage.md`).
Achievement counters (going live, whole minutes streamed, first picture watched) are written by `hub.md` (HUB-024) from
the facts of H.13. The pause and the offer pace per friend are in `holm3.json` `Pace` and `LastNo`, owned by `relay.md`.

Lost at the end of the program: everything above. A running stream, watch or call ends with a goodbye (H.11, C.10). A
restart clears the receiving pause only where `relay.md` says so (CAL-017 "a restart clears everything").

## Inputs and outputs

All types are in area `Calls` of `events-and-effects.md`. `OpId` ties every answer to its effect.

**Intents** (from the UI): `StreamTo(friend)`, `Watch`, `NotNow`, `StopStreaming`, `CancelAsking(friend)`,
`StopWatching(window)`, `ToggleFullScreen(window)`, `CallFriend(friend)`, `AcceptCall`, `DeclineCall`, `HangUp`,
`ToggleMic`, `ToggleCamera`, `DismissMissed`, `AppCallMute(bool)`.

**Events:**

| Event | From | Meaning |
| --- | --- | --- |
| `Note { from, kind: Stream / VideoCall, secret, sent_at }` | `relay.md` | an opened invitation or call note (formats-notes) |
| `Posted { op }` / `PostFailed { op, code }` | `relay.md` | the note went out or not |
| `LinkPhase { op, phase }` | any link | `RelayReached`, `Met`, `Watching { paced }`, `NotNow`, `Answer(Accepted / Busy / NoAnswer / Declined / HungUp)` |
| `LinkEnded { op, end }` | any link | `Clean` (End read or sent), `Lost(ErrorKind)`, `Refused` (limit, streams 3.4), `Dropped` (limit, streams 3.5), `NobodyCame { reached_relay }` |
| `Ack { op, rtt_ms }` | viewer link | a paced viewer confirmed; it is free |
| `PictureShown { op, width, height }` | watch link | for the fps line and the first-picture achievement |
| `PeerState { op, camera, mic }` | call link | State read |
| `Captured { op, size }` / `CaptureFailed { op, kind }` | capturer | a picture was encoded / could not be taken |
| `DeviceOpened { op, device }` / `DeviceFailed { op, device, problem }` | devices | microphone, speakers, camera |
| `MicUse(Vec<MicUser>)` | platform `Privacy` | apps recording now, with start time and program or package name |
| `MicMuted(Option<bool>)` | platform `AudioControl` | the system microphone mute |
| `CaptureResult` | `overlay-window.md` | exclusion worked or was refused, per window |
| `NotchCanShow(bool)`, `TaskCardBusy(bool)` | `notch-cards.md` | full screen, hidden, a task card runs |
| `DeclineGranted(bool)` | `transfer.md` | answer to `TakeDecline` (conflict 3) |
| `PaceAnswer { friend, may_send_in_s }` | `relay.md` | when the next offer to this friend may go |
| `Gate { friend, open: bool }` | `relay.md` | receiving gate for an offer from this friend (P.2) |
| facts `BeamOff`, `BeamOn`, `UpdateInstalling(bool)` | core fact table | `UpdateInstalling(true)` refuses new streams and calls (steps 10, 11); `UpdateInstalling(false)` ends that refusal |
| `BlackRects(Vec<Rect>)` | `overlay-window.md` step 12 | desktop device px, replaces the current list; the capturer paints these black in each picture until the next fact. It arrives in the same batch as `ShareStarted`, before the first `CaptureTick`, also while an exclusion is not yet answered |
| `MediaPlaying { player, playing }` | `media.md` | for X.6 |
| `Timer(Calls(key))` | scheduler | keys: `AskEnd`, `InviteEnd`, `CardEnd`, `Ring`, `RingEnd`, `AnswerEnd`, `Reconnect(op)`, `CaptureTick`, `Alive(op)`, `Fps(window)`, `GuardEnd`, `CloseWindow` |
| `Ending` | system | |

**Effects:**

| Effect | Target | Meaning |
| --- | --- | --- |
| `Relay::Post(note)` | relay gatekeeper | `stream` or `video-call` note with a fresh 16-byte secret |
| `Pace::Ask { friend, kind }` | `relay.md` pacer | P.1 |
| `Pace::Refused { friend }` | `relay.md` | the user refused or did not answer (starts the pause there) |
| `Start { op, link, meeter, secret, attempt }` | Session | `link` is `Viewer`, `Watch`, `Call(role)` or `AutoNo(reason)` |
| `Send { op, what }` | Session | `End`, `Answer(Accept / Decline(reason))`, `State`, `Picture(bytes handle)`, `Alive` |
| `Cancel(op)` | Session | shut the socket at once (after the message being written, channel 7) |
| `CaptureStart { op, monitor, every_ms: 42 }` / `CaptureStop(op)` / `CaptureQuality(q)` | Capturer | |
| `Device(Open / Close, device)` | Devices | |
| `ExcludeFromCapture` (through fact `ShareStarted` / `ShareEnded`) | `overlay-window.md` | H.8 |
| `Sound::Chime` | Sound | ring, BEA-022 |
| `Platform::SetMicMute(bool)` | `AudioControl` | X.4 |
| `Media::Pause(player)` / `Media::Play(player)` | `media.md` | X.6 |
| facts `Busy(bool)`, `Activity(Streaming { viewers } / None)`, `WentLive`, `StreamedMinutes(n)`, `FirstPictureWatched`, `TakeDecline` | core fact table | heard by notch-cards, friends, hub, transfer |

## Steps

### P. Before anything is sent or shown

1. **Sending gate (CAL-031).** `StreamTo` and `CallFriend` first check, in this order: Beam off ("Turn on Beam to stream" /
   "Turn on Beam to call"); for a stream, the friend already watches ("{name} is watching already") or 16 viewers
   (H.12); for a call, a call exists ("You're in a call already"); a task card runs ("Busy with another transfer / Try
   again in a moment"); a second click while asking sends nothing. Then `Pace::Ask { friend, kind }`. If the pacer says
   the friend's Holm would ignore the offer (15 s between offers, on average one per 30 s, plus 2 s reserve; the pause
   after a refusal of 30, 60, 120, 240, 300 s), nothing is sent and the card says "You can call {name} again in {n} s"
   (for a stream: "You can stream to {name} again in {n} s", *proposal* for the text). Offers are not queued.
2. **Receiving gate (CAL-017).** A `Note` of kind `stream` or `video-call` is dropped without answer when: the sender is
   no friend; it is older than 60 s (stream) or 30 s (call); the call note lacks a whole 16-byte secret; the secret was
   seen before (repeated); `relay.md` reports the gate closed (pause after a no, offer rate, CRY-024 silence). A dropped
   note starts no pause and is counted by `relay.md`. An automatic answer starts no pause; *Decline*, *Not now*, 45 s
   without a click, and a call that rang in vain report `Pace::Refused` to `relay.md` on the receiving side.
3. **What counts as a refusal on the sending side** (CAL-031): "can't watch now" and "didn't answer" count as a refusal;
   "busy" and a call the user cancelled start only the 15 s. The pacer keeps this across restarts (`holm3.json`).

### M. Meeting and the relay (CAL-029)

1. Every link meets on the transit relay with the meeter of `transfer.md` step M: address `Relay` or
   `transit.magic-wormhole.io:4001`, 3 s between tries, the token and side as in channel 5. There is no direct connection.
2. Waits: streamer and caller, at most 60 s after `Posted` and 70 s after the click; viewer 25 s; callee 20 s; reconnects
   as in R. A link that ends with `NobodyCame { reached_relay: false }` is shown as "Couldn't reach the relay" with
   `HM-R01` (storage S10 order 4), never as "didn't answer" (CAL-029 a).
3. Channel roles: streamer and caller are initiators; viewer and callee are not (streams 1).

### H. Hosting a stream

1. **Asking (CAL-001).** After P.1 the Desk makes a secret, posts the `stream` note and starts a viewer link. Card texts in
   order: "Asking {name} to watch… / Sending the invitation" (until `Posted`), "Waiting for {name}… / Invitation sent · their
   notch shows Watch" (until `Met`), "{name}'s notch is open / Waiting for them to click Watch…" (after `Met`), each with
   *Cancel*. Nothing is captured before `Watching`.
2. **The answer.** The link reads the first message (streams 3.2 step 2). `Watching { paced }`: the viewer is added, the
   card says "You're live / {name} is watching your screen · Stop in the red badge" for 5 s, the badge shows (H.7).
   `NotNow`: "{name} can't watch now / They clicked Not now, or are busy", 5 s.
3. **Ends of asking.** 70 s after the click without an answer: "{name} didn't answer / Error HM-R02 · offline, Holm closed,
   or the invitation didn't reach them", 10 s, unless M.2 gives HM-R01. *Cancel* (after the 600 ms guard): `Cancel(op)`,
   "Cancelled", 5 s; no message goes to the viewer. Beam off: "Cancelled". Any other failure: "Couldn't stream to {name}"
   with its code, 10 s. A friend older than 1.9 never answers: "didn't answer".
4. **Wayland warning (CAL-005).** On Linux when the session is Wayland, the first `StreamTo` of a stream shows before
   anything is sent: "Only some windows will be visible to {name} on this desktop" (*proposal* for the text) with *Share*
   and *Cancel*; *Share* continues with P.1.
5. **Going live.** At the first `Watching`: `monitor` and its size are fixed (the monitor of the notch), fact `ShareStarted`
   (H.8), `CaptureStart`, fact `WentLive`, `since` = now.
6. **While live, more friends** can be invited from the chat header or *Active now*; each runs H.1 to H.3 into the same
   `host`. A second invitation to the same friend while asking sends nothing.
7. **Badge (CAL-003).** Red "● LIVE" over the notch window, top 40 units below the notch's top edge, always on top:
   "{name} is watching", "{n} watching" (names in the tooltip), "Waiting for viewers…" while only invitations run,
   "Reconnecting…" when nobody is connected and a viewer reconnects. *Stop* ends the stream (H.11).
8. **Holm windows out of the picture (CAL-004).** `ShareStarted` makes `overlay-window.md` exclude every Holm window from
   capture, and every window opened while live from its first picture. Where exclusion is refused or the system has none
   (Linux), `overlay-window.md` hands the capturer one rectangle per Holm window (the notch: its visible shape plus 8 units)
   and the capturer paints them black in each picture before encoding. If one window is refused, all are painted.
   `ShareEnded` gives the windows back to other recorders.
9. **Pictures to viewers (CAL-006).** On each `CaptureTick` (every 42 ms), if at least one connected viewer is free, the
   capturer captures and encodes once at `quality` (G.5). For each free viewer: bytes differ from that viewer's last bytes
   → Frame; equal and 3 s since the last message to that viewer → Alive. A paced viewer is busy until its `Ack`; any viewer
   is busy while a send to it runs. A joining or reconnected viewer gets a Frame at once. Nothing is captured while every
   viewer is busy or none is connected.
10. **Viewer limits (CAL-011).** The viewer link applies streams 3.5 in that order. Going over a limit ends the link as
    `Dropped` without a word; unasked Acks change no quality. No Ack for 15 s, or a send over 15 s: `Lost` (R.1).
11. **Stop (CAL-009).** *Stop*, Beam off, `UpdateInstalling(true)`, and `Ending` do the same: `CaptureStop`, `Send End` to every
    viewer link in parallel (each link finishes the message it is writing, then End, at most 2 s, then shuts), cancel
    every asking link, fact `ShareEnded`, remove the badge, card "Stream ended". The same card shows when the last viewer
    left and no invitation or reconnect is left (the stream ends by itself). Viewers that are reconnecting are not reached.
12. **The 17th (CAL-003).** With 16 viewers, `StreamTo` stops at P.1 with "The stream is full · 16 friends watch already"
    (*proposal* for the text); no invitation goes out. A 17th Watch that still arrives (a late answer) is answered by
    closing its channel.
13. **Activity and achievements (CAL-010).** With `ShareActivity` on and at least one viewer connected: fact
    `Activity(Streaming { viewers: n })`; friends read "Streaming their screen" and "to {n} friends" (to one: "to one
    friend"), never names; it goes before any other activity. Facts: `WentLive` once per stream; `StreamedMinutes(whole
    minutes)` at the end, none under a minute, also when Holm quits.

### G. Capturing (Capturer)

1. **What (CAL-005).** The whole monitor fixed at H.5, with the pointer, scaled by streams 6.1 (at most 1280 on the longer
   side, never enlarged). The pointer is drawn scaled, but at least 12 pixels for a 32-pixel pointer (factor `max(scale,
   12/32)`); a pointer picture that is broken or larger than 256 × 256 is skipped (*proposal* for 256).
2. **A picture can't be taken** (lock screen, password question): `CaptureFailed { kind: Skipped }`; the tick goes on. The
   viewer links still send Alive every 3 s (CAL-005 a), so viewers stay connected.
3. **No monitor or no screen at all** at `CaptureStart`: `CaptureFailed { kind: NoScreen }` → H.3 "Couldn't read the screen
   / Error HM-S01 · the screen couldn't be captured", 5 s, and the stream ends.
4. **Partial screen** (CAL-005 proposal): when the backend reports `Limited(partial)` and it is not the Wayland case of H.4,
   the stream does not start and the user reads HM-S01.
5. **Encoding.** JPEG at `quality`. A JPEG of 1 048 576 bytes or more is not sent; `quality` = 30.
6. **Quality steps.** On each new `Ack`: the viewer's `rtt` is smoothed (streams 6.2), then `quality` steps once by the
   largest `rtt` of all viewers: over 700 ms −10, over 400 ms −4, under 200 ms +3, kept in 30..75. A new quality is sent to
   the capturer.
7. **Still screen (CAL-006 a).** The capturer keeps a 64-bit hash of the last captured pixels (after black areas) and the
   quality of its last encoding. Same pixels and same quality: the last bytes are reused without encoding. The same screen
   is encoded again when the quality changed, so it still sharpens up to 75 (six pictures from 60).
8. Capturing runs only while one viewer is connected and free (H.9); a tick with no free viewer takes nothing.

### V. Watching

1. **Invitation (CAL-002).** After P.2, if `invitation` exists, the older one is declined (by its link, Not now) and
   replaced; that starts no pause. Automatic Not now (A.1) when: Beam off, a task card busy, an update installs, or the
   notch cannot show. Otherwise the card "{name} is streaming / Watch their screen?" with *Watch* and *Not now*, no sound,
   also in quiet hours and with *Mute pop-outs*. It shows during a Holm call and while streaming or watching. A watch link
   starts at once (meeting 25 s), so the streamer sees "{name}'s notch is open".
2. **The card holds** like any task card while it waits: a file offered meanwhile gets the automatic no of `transfer.md` A
   (CAL-002 a). The card goes, without a window, when: 45 s pass (link sends Not now if met; `Pace::Refused`); the
   streamer's link ends before the answer (CAL-002 a); Beam is switched off (Not now is sent if met, else the link waits
   until met, at most the rest of the 25 s, to send it; CAL-002 a).
3. ***Watch*** sends Watch `57 52` (or waits for `Met`, then sends it) and opens the viewer window. ***Not now*** sends Not now,
   `Pace::Refused`. If the link has not met when *Watch* is pressed, the window shows "Connecting to {name}…" and the
   link keeps waiting until the 25 s are over.
4. **Window (CAL-007).** Dark, 1100 × 700, at least 420 × 280, titled "{name}'s screen", centred, in front, no system title
   bar; the friend's face, red LIVE, "{n} fps · {width}×{height}" updated every 2 s, *Full screen* ("Full screen
   (double-click)"), *Stop watching* ("Stop watching (Esc)"). Double-click or F11 toggles full screen; Esc leaves full
   screen, else stops watching. The top bar moves the window except when maximised or full screen. The picture keeps its
   shape. Several windows can exist. The window stays when the Holm window closes and when Beam goes off.
5. **Reading (CAL-011).** The watch link applies streams 3.4 in that order. A refusal ends the link as `Refused`: the
   window says "Stopped watching {name}'s stream", no reconnect. A decryption failure is `Lost` (R.1). A Frame is checked
   (streams 6.3: JPEG only, header size first, at most 2560 per side and 4 194 304 pixels), decoded on the link's reader
   thread and handed to the bounded picture queue (2 per stream); after the hand-over the Ack goes out if paced, also when
   the picture is later dropped from the queue or not drawn (conflict 6). A damaged or too large picture is skipped and
   still acknowledged.
6. **Texts.** Before the first picture "Connecting to {name}…"; while reconnecting the last picture at 45 % and "Connection
   lost · Reconnecting to {name} (n/5)…"; at the end the last picture at 25 % and "{name} stopped streaming" (End read),
   "Lost connection to {name}'s stream · Error HM-… · reason" (attempts used up), or "Stopped watching {name}'s stream"
   (refused, or the user stopped). The window then stays until closed.
7. **Stop watching** (Esc, button, closing the window): `Send End` (finish the message being written, End given 350 ms),
   then shut. The first `PictureShown` of each window gives fact `FirstPictureWatched`.

### R. Reconnecting

Stream (CAL-008):

1. A viewer link that ends `Lost` (20 s silence, read or write failure, decryption failure) is reconnected; `Clean`,
   `Refused` and `Dropped` (on the viewer side: never) are not.
2. **Viewer:** waits 1 s, `attempt` += 1, starts a watch link on `reconnect_secret(attempt)` with a 12 s meeting wait, and
   sends Watch first. Up to 5 attempts per window in all; a success gives none back. Then V.6 "Lost connection".
3. **Streamer:** on a viewer link ending `Lost` or `Dropped`-not-clean, starts at once with `attempt` = the attempt the viewer
   last joined on + 1, meeting wait 12 s, 15 s with the viewer's Watch; 1 s pause between its attempts; 5 in all per
   viewer. The viewer stays in `host` as *reconnecting*; the badge counts it as H.7 says.
4. Every attempt, also a failed one, uses up its number; the numbers never start again. A new viewer link after a
   reconnect starts at streams 3.2 step 1 (Watch, Paced).
5. An attempt needs no note and is not paced (P does not apply).

Call (CAL-023):

6. A call link ends `Lost` after 12 s without a message, a send over 8 s, a read or write failure, a decryption failure,
   or a limit of streams 4.6.
7. Both sides: `attempt` += 1 and start at once (no pause) a call link on `reconnect_secret(attempt)` with an 18 s meeting
   wait, 20 s in all. Up to 3 tries in a row; a successful reconnect gives 3 new tries, `attempt` keeps counting (4, 5, …).
8. While reconnecting: microphone and camera stay open; the window shows "Reconnecting (n/3)…" in place of the duration
   until the call is back (CAL-018 a), the last picture at 40 %; the duration counts on. After the last try: "The
   connection was lost".
9. After a reconnect there is no ringing and no answer; both send State first (streams 4.3).

### C. Calling

1. **Start (CAL-012).** After P.1: secret, `video-call` note, call link as caller. Card: "Calling {name}… / Sending the call"
   (until `Posted`), "Calling {name}… / Their notch rings once the call reaches it" (until `Met`), both with *Cancel*; then
   "Ringing {name}… / Waiting for them to answer" with *Hang up*. No dial tone. Fact `Busy(true)`.
2. **Answer.** The link reads streams 4.2 step 4. Accepted: the card goes, the call window opens (W), `state` = InCall.
   Texts otherwise: "{name} is busy / They're in another call or can't take calls now" (5 s, no pause), "{name} declined the
   call" (5 s), "{name} didn't answer" (no-answer reason, or End read; 5 s), "Call cancelled" (5 s), "Couldn't call
   {name}" with its code (10 s; HM-P01 for streams 4.2 refusals). No answer at all: "{name} didn't answer / Error HM-R02 ·
   offline, Holm closed, or the call didn't reach them", 10 s (or HM-R01 by M.2).
3. **Times.** Meeting at most 70 s after the click (60 s after `Posted`); the answer at most 60 s after `Met`, then the link
   sends End (the ringing there stops) and the card says "didn't answer". *Hang up* while ringing sends End. *Cancel* before
   `Met` cannot be told: the friend's notch rings up to 20 s, then shows a missed call. A friend older than 2.9.1:
   "didn't answer" with HM-R02.
4. **Silence while ringing (CAL-030).** From `Met` to the answer the caller's link writes nothing except End. It accepts up
   to 60 Alive or empty messages from the callee (streams 4.2). After Accept, State goes first.
5. **Ringing (CAL-013).** After P.2 and C.6, the card "{name} is calling / Video call" with *Accept* and *Decline*; the
   chime at once and every 3 s for 45 s, silent in quiet hours; *Mute pop-outs* has no effect; no other card can replace
   it. A call link starts at once as callee (meeting 20 s). *Accept* sends Accept once met; before `Met` it waits for the
   rest of the 20 s with no window; then "Couldn't reach {name}", 4 s. The first message read after Accept belongs to the
   call. Ringing stops as a missed call (C.8) when: any message or a close arrives while ringing; the link does not meet
   within 20 s; the link is lost. 45 s without a click: Decline with reason "no answer" (`02`), `Pace::Refused`.
6. **Automatic answers (CAL-014),** in this order: Beam off → none can listen, so nothing (the caller reads "didn't answer");
   busy (a Holm call exists in any state, a task card is busy, an update installs, a stream invitation waits) → Decline
   `01`; the notch cannot show, or the system has neither microphone, speakers nor camera capability → Decline `02`.
   Waiting for a friend request does not count as busy (CAL-014 a); a call in another app, streaming and watching do not
   either. An automatic answer first sends fact `TakeDecline`; with `DeclineGranted(false)` nothing is answered (at most
   two automatic answers at once, together with files and streams). It runs as link `AutoNo(reason)`: one try, meet,
   send the Decline, shut, all within 5 s. A clicked *Decline* or *Not now* needs a place too. A refusal with no or an
   unknown reason is read as "declined".
7. **Beam off while ringing:** the ringing stops, no missed call shows, the caller reads "didn't answer".
8. **Missed call (CAL-015).** "Missed call from {name}" on the card for 10 s, *OK* closes it. Nothing is kept: no chat line,
   no unread count. A call that never rang leaves no trace.
9. **One call, crossing calls (CAL-016).** Any `video-call` note while `call` exists is answered busy (C.6), except a
   note from the friend that `call` is calling while `call` is still before the answer (*proposal*, conflict 4). That note
   never rings; its callee link starts and is held, and:
   - if this side's 32-byte public identity key is larger than the friend's, this side gives up its own call (its link
     sends End if met, else is cancelled; no card text) and accepts the held call at once;
   - otherwise this side keeps its own call. When its own call is accepted, the held link answers busy. When its own
     call is answered busy, the held call is accepted at once: this is the case of a friend on old Holm, which answers
     every call busy while it calls itself.
   Neither side reads "is busy". A note from anyone else is answered busy as before.
10. **Hanging up (CAL-024).** The button, closing the window, Beam off, `UpdateInstalling(true)` and `Ending` hang up: the link
    finishes the message it is writing, sends End (at most 2 s in all), shuts; the camera is closed even while opening.
    Both notches show for 4 s "Call ended" (this side) or "{name} hung up" (End read), "The connection was lost" or "The
    call stopped because of an error", with the length as m:ss, from an hour h:mm:ss. Hanging up while reconnecting
    cannot be told to the friend. Fact `Busy(false)`.

### W. The call window

1. Dark, 960 × 620, at least 480 × 360, titled "Video call with {name}", centred, in front, not always on top. The friend's
   picture large keeping its shape; the own picture 208 × 128 at the bottom right, mirrored, only shown locally.
2. Top left: name, a red mark when the friend is muted, the duration (or the reconnect text of R.8). Bottom: *Mute*, *Camera*, *Hang up*;
   top right: *Full screen*. Keys M, V, F11, double-click; Esc leaves full screen, else nothing. Tooltips "Mute (M)" /
   "Unmute (M)", "Turn camera off (V)" / "Turn camera on (V)", "Hang up", "Full screen (F11)". *Mute* and *Camera* turn
   white with a crossed-out sign while off. Two quick clicks on a button are not a double-click on the picture.
3. Without a friend picture: their face with "Connecting…", "Waiting for their camera…" (camera on, no picture yet) or
   "Camera off".
4. Pictures over 4096 on a side or 33 554 432 pixels are not shown, but receipted. At the end the reason shows and the
   window closes after 3 s. Closing the window hangs up.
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
   4.5).
4. A device unplugged: the device thread reopens the new default device (Windows by itself; Linux leaves it to the sound
   server).
5. **Pictures (CAL-021).** Camera frames scaled by streams 6.1 (within 640 × 480, even sides, never enlarged), unmirrored,
   at most every 66 ms. One Video on the way; free at its Receipt or after 4 s; one waiting, a newer picture drops it.
6. Quality 55 at the start and when the camera is switched on, 30..70, stepped before each picture by the smoothed `rtt`:
   over 500 ms −10, over 250 ms −4, under 150 ms +2; kept over a reconnect.
7. Camera choice: the front camera if the system names one, else the first usable; on Windows shared with another app if
   possible.
8. **Device problems (CAL-022 a).** Nothing is sent until microphone and speakers have opened or failed (at most 10 s,
   under the partner's 12 s). Each failed device is listed, also one lost during the call without replacement:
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
2. **Which.** Call apps before browsers, then the longest running. The time counts from the start of its current recording;
   a new recording or another app starts at 0:00 without "Call ended" for the first.
3. **Shown.** Closed notch: the logo (green phone for browsers and unknown logos) and the time in green, 190 × 32, a red
   mark while muted. Open notch: row "{app} call" or "Call in {browser}" with time and *Mute* / *Unmute*. At the end "Call
   ended" with the length. Order among views: `notch-cards.md` (after hover, sharing, task cards, phone link, volume,
   pop-outs, dictation; before downloads, media, timer). Fact `Activity(InCall)` for friends.
4. **Mute** sets the system microphone mute for every app. An unknown mute state shows as not muted.
5. `Calls` off: everything hidden at once, no "Call ended", no "In a call" activity. A Holm call never shows here
   (CAL-026 a).
6. **Music pause (CAL-027 a).** When an app call or a Holm call (from Accept or from the friend's Accept) starts while a
   named player plays, and `PauseForCalls` and `MediaControls` are on: `Media::Pause(player)`, "Music paused for the call",
   `paused_player` = it. At the end: `Media::Play` only if the same player is still paused. A user play, another player,
   or a switch going off forgets `paused_player`; a "playing" report within 1 s after the pause does not count as the user
   (*proposal* for 1 s). Changing from one call app to another is one call. A player without a name is never paused. Works
   with `Calls` off.

### D. Developer builds

1. **CAL-028.** Only in developer builds: `HOLM_DEV_STREAM=1` starts a stream to a viewer window of the same Holm,
   `HOLM_DEV_CALL=1` a call to an echo that sends back the pictures and keeps the sound. Both connect the two links over an
   in-memory pipe in place of the meeter; no network. Release builds do not read the variables.

### State table: Stream host

States: **None**; **Asking** (only invitations, nobody connected yet); **Live** (at least one viewer connected or
reconnecting); **Ending** (goodbyes running).

| State \ Event | `StreamTo` | `Watching` | `NotNow` / ask ends | viewer `Lost` | viewer `Clean` / `Dropped` | last viewer and invitation gone | `CaptureFailed NoScreen` | *Stop* / Beam off / update / `Ending` | links all shut |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| None | P.1 → Asking | late, dropped | late, dropped | late, dropped | late, dropped | nothing | late, dropped | nothing | nothing |
| Asking | P.1, same host | H.5 → Live | text; if none left → None | n/a (not connected) | n/a | → None, no "Stream ended" | n/a | cancel links → None | nothing |
| Live | P.1, H.12 | add viewer | text | R.3 | remove; badge | H.11 → Ending | H.3 → Ending | H.11 → Ending | n/a |
| Ending | refused ("Stream ended" first) | channel closed | ignored | not reconnected | ignored | ignored | ignored | ignored | `ShareEnded` → None |

### State table: Viewer on the streamer

| State \ Event | Watching | Frame sent | Ack | 15 s no Ack / send | Lost | End or limit | Stop |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Meeting | → Pacing (paced) or Free | n/a | n/a | n/a | R.3 or asking failure | closed | `Cancel` |
| Pacing | n/a | n/a | n/a | → Lost | R.3 | removed | End |
| Free | n/a | → Busy | unasked, counted | n/a | R.3 | removed | End |
| Busy | n/a | n/a | → Free, quality step | → Lost | R.3 | removed | finish, End |
| Reconnecting | → Pacing or Free | n/a | n/a | n/a | next attempt or removed after 5 | removed | not reached, removed |

### State table: Stream invitation

| State \ Event | `Met` | *Watch* | *Not now* | 45 s | streamer ends | newer invitation | Beam off | automatic reasons |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Shown, not met | → Shown, met | window "Connecting…", wait | Not now when met; card goes | card goes; Not now if met later | card goes | Not now; replaced | card goes; Not now if met within 25 s | checked only on arrival (V.1) |
| Shown, met | n/a | Watch; window | Not now; card goes | Not now; card goes | card goes | Not now; replaced | Not now; card goes | as above |

### State table: Call

States: **None**; **Calling** (note, meeting); **Ringing out** (met, waiting for the answer); **Ringing in**; **Accepting**
(clicked, not met); **InCall**; **Reconnecting**; **Ended** (card or window closing).

| State \ Event | `CallFriend` | note from friend | `Met` | answer read | message while ringing | 20 s / 45 s / 60 s / 70 s | *Hang up* / *Cancel* / window closed | `Lost` | Beam off / update / `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| None | P.1 → Calling | P.2, C.6 → Ringing in or auto answer | late | late | late | nothing | nothing | late | nothing |
| Calling | refused | C.9 | → Ringing out | n/a | n/a | 70 s: "didn't answer" → Ended | `Cancel` → "Call cancelled" → Ended | failure text → Ended | `Cancel` → Ended |
| Ringing out | refused | C.9 | n/a | C.2 → InCall or Ended | Alive counted (C.4) | 60 s: End → Ended | End → Ended | failure text → Ended | End → Ended |
| Ringing in | refused | busy | stays (link waits) | n/a | missed → Ended | 20 s not met or 45 s: missed or `02` → Ended | *Decline*: `00` → Ended | missed → Ended | no missed card → Ended |
| Accepting | refused | busy | Accept → InCall | n/a | n/a | 20 s: "Couldn't reach {name}" → Ended | link cancelled → Ended | "Couldn't reach" → Ended | → Ended |
| InCall | refused | busy | n/a | n/a | n/a | n/a | C.10 → Ended | R.7 → Reconnecting | C.10 → Ended |
| Reconnecting | refused | busy | → InCall, State first | n/a | n/a | try over: next try or "connection lost" → Ended | shut, not told → Ended | next try | shut → Ended |
| Ended | refused until the card is gone ("You're in a call already") | busy | late | late | late | card/window timer → None | closes card | late | → None |

"Late" and "n/a" events are dropped and counted as late (`events-and-effects.md` A.1).

## When something goes wrong

| Step | What fails | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| P.1 | the pacer says wait | "You can call {name} again in {n} s" | nothing sent | by the user |
| M | relay not reachable | "Couldn't reach the relay", HM-R01 | nothing | 3 s between tries within the wait |
| H.3, C.2 | nobody came | "didn't answer", HM-R02 | nothing | by the user |
| H.2, C.2 | answer over 16 bytes or 61 ignored messages | "Couldn't call {name}", HM-P01 | nothing | no |
| G.3 | no monitor | HM-S01 card | nothing | by the user |
| G.2 | one picture fails | nothing; Alive keeps viewers | the stream | next tick |
| G.5 | picture over 1 MiB | nothing; quality 30 | the stream | next tick |
| H.8 | exclusion refused | nothing; all Holm windows painted black | the stream | at each `ShareStarted` |
| H.10, V.5 | partner over a limit | viewer: "Stopped watching {name}'s stream"; streamer: badge count drops | the rest of the stream | streamer: R.3; viewer: never |
| R.2, R.7 | attempts used up | "Lost connection to {name}'s stream · Error HM-R03 · reason" / "The connection was lost" | window with last picture | no |
| S.8 | device missing, blocked, in use, failed | the device line in the call window | the call | at camera *on* only |
| C.10, H.11 | goodbye cannot be written in 2 s | nothing more; the other side reconnects and ends with its own text | nothing | no |
| V.5 | picture damaged or too large | nothing | the stream | next picture |
| any | a session thread dies (`WorkerDied`) | as `Lost` of that link | Desk state | by R |
| any | sleep (`Resumed`) | links read silence as `Lost` | Desk state | by R |

Codes and their order are `storage.md` S10. No step writes a file; a full disk changes nothing here.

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
| Ring | 45 s, chime every 3 s; callee meeting 20 s | CAL-013 |
| Note age | stream 60 s, call 30 s | CAL-002, CAL-013 |
| Automatic answers | 2 at once with files, 5 s each | CAL-014, `transfer.md` A |
| Cards | 5 s results, 10 s errors and missed call, 4 s call end and "Couldn't reach" | CAL-001, CAL-012, CAL-015, CAL-024 |
| Goodbye | at most 2 s per link; viewer End 350 ms | CAL-009, CAL-024, streams 3.2 |
| Cancel guard | 600 ms | CAL-001 |
| Viewer picture | 2560 px side, 4 194 304 px | CAL-007 |
| Call picture | 640 × 480 sent; 4096 px, 33 554 432 px shown | CAL-018, CAL-021 |
| Sound | 16 kHz mono, 640-sample pieces, 6 waiting, 240 ms at the speaker, 60 ms cushion | CAL-020 |
| Video | one on the way, 4 s, one waiting, 66 ms | CAL-021 |
| Message limits | streams 7.2 | CAL-011, CAL-025 |
| Device opening | 10 s (*proposal*, under the partner's 12 s) | CAL-022 |
| Picture queue | 2 per stream | `events-and-effects.md` |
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
| CAL-007 (Esc, stopped streaming) | window test; End within 350 ms | no |
| CAL-008 (brief cut, attempt 3, sixth drop) | link test over a local relay; reconnect vectors streams 9.1; recorded run against 2.10.1 (`ci.md`) | local relay |
| CAL-009 (stop, Beam off, quit) | link test: End delivered while a Frame is being written; two viewers told in parallel | no |
| CAL-010 (count, no names) | fact test: `Activity(Streaming { viewers: 1 })` has no names | no |
| CAL-011 (25 Alive, 20 unasked Acks, PNG) | refusal vectors streams 9.4; picture check skips PNG | no |
| CAL-012 (accept, hang up while ringing) | core and link test; old Holm on the other side in `ci.md` | local relay |
| CAL-013 (quiet hours, 45 s) | core test: chime effects only outside quiet hours; `02` after 45 s | no |
| CAL-014 (in a call → busy, friend request → rings) | core test of the order in C.6 | no |
| CAL-015 (missed 10 s) | core test | no |
| CAL-016 (new–new, new–old) | two cores with scripted links and keys in both orders; old Holm in `ci.md` | local relay |
| CAL-017 (25 s nothing, 31 s rings) | gate test with `relay.md`'s pacer and a fake clock | no |
| CAL-018 (camera off, Esc, reconnect text 10 s) | window test | no |
| CAL-019 (V, M) | core test: State `4d02` and `4d01`; camera `Close` effect | camera light on both |
| CAL-020 (1 s pause, headset) | playout test with scripted pieces; unplugging | both, real devices |
| CAL-021 (sizes) | vectors streams 9.5 | no |
| CAL-022 (no camera, two missing) | scripted `DeviceFailed`; window lists both | no |
| CAL-023 (10 s, attempt 2, 3 tries) | link test over a local relay with a cut; recorded run against 2.10.1 | local relay |
| CAL-024 (1:05, hang up mid-picture) | duration formatter; link test End after a large Video | no |
| CAL-025 (20 Alive, odd sound) | vectors streams 9.4 | no |
| CAL-026 (3:00, order, 0:00) | core test with scripted `MicUse` | both, a real call app once |
| CAL-027 (pause once, user play, Holm call) | core test against `media.md`'s scripted player | no |
| CAL-028 (developer build) | developer build test with the variables, network off | no |
| CAL-029 (port 4001 blocked, old and new) | link test with a refused local port → HM-R01; `ci.md` both directions | local relay |
| CAL-030 (old Holm rings 40 s) | link test: caller writes nothing between `Met` and the answer; `ci.md` with 2.10.1 | local relay |
| CAL-031 (5 s after decline, five redials) | pacer test with a fake clock against the gate of P.2 | no |
| CAL-032 (no menu entry) | menu test: the right-click menu has no stream entry | no |

## Not in this document

- Byte layouts, limits per message, reconnect secrets: `formats-streams.md`; channel and relay greeting:
  `formats-channel.md`; notes: `formats-notes.md`; keys: `crypto.md`.
- The meeter, the shared `declines` counter and the switch Beam: `transfer.md`. The pacer and the pause on disk:
  `relay.md`; the silence of CRY-024: `friends.md`.
- Window exclusion and black rectangles: `overlay-window.md`; which card wins in the notch: `notch-cards.md`; the
  microphone dot and its record: `notifications.md`; players: `media.md`; system calls: `platform-windows.md`,
  `platform-linux.md`; error codes: `storage.md` S10; recorded runs against 2.10.1: `ci.md`.
- Left open: a lasting trace for missed calls (CAL-015 b, later); the desktop portal on Wayland (LNX-029); another relay
  port for company networks (CAL-029, decided with BEA-028); the crossing-call rule (conflict 4).
- CAL-032 is not built (planner's decision b).
