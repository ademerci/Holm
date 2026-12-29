# Format contract: screen streams and video calls

This contract lays down the messages inside the encrypted channel of a screen stream and of a video call: pictures,
sound, control messages, their order, the limits a receiver enforces, and the reconnect secrets. **State:** every rule
below was read from 2.10.1 and every vector in section 9 is *computed* from the text of this contract, with test
values (hashes and byte strings made on 2026-12-27 by a throwaway Python program). No vector is *recorded* from a running 2.10.1; the
*recorded* vectors of section 9.6 are **missing** and are made by the CI job named there. Until then this contract
is not finished.

Words used below (others as in `formats-basics.md`):

- **Streamer**: the Holm that shows its screen. **Viewer**: a Holm that watches it. Each viewer has its own channel.
- **Caller** and **callee**: the two sides of a video call. After *Accept* both are equal, and are called **sides**.
- **Channel**: the encrypted channel of `formats-channel.md`. Every "message" here is one plaintext message of that
  channel: a byte string of 0 to 1 048 576 bytes (the channel's plaintext limit). Encryption, framing, the transit
  relay greeting and which side is the channel's *initiator* are in `formats-channel.md` and not repeated.
- **Secret**: the 16 random bytes carried in the invitation note (kind `stream`) or call note (kind `video-call`) of
  `formats-notes.md`. The channel key and relay token come from the secret as `formats-channel.md` says.
- **Window**: the one-second counting block of a receiver (section 7.1).
- Bytes are written as ASCII letters where they are letters: `'W'` is 0x57.

## 1. Who reads and writes it

| Part | Written by | Read by |
| --- | --- | --- |
| Stream messages (section 3) | every Holm from 1.9.0; receipts from 1.12 | every Holm that streams or watches |
| Call messages (section 4) | Holm with video calls (2.9.1 and later; 2.10.1 is the reference) | the same |
| Reconnect secrets (section 5) | stream: 2.9.0 and later; call: every Holm with calls | the same |
| Pictures (section 6) | streamer (screen), each call side (camera) | viewer, other call side |

The relay sees only encrypted channel frames. Nothing in this contract is stored on disk.

Channel roles, which decide the channel's nonce direction (`formats-channel.md`):

| Connection | Initiator | Not initiator |
| --- | --- | --- |
| Stream, first connection and every reconnect | streamer | viewer |
| Call, first connection and every reconnect | caller | callee |
| Decline of a stream or call sent from the receiving side | — | the receiving side (it never initiates) |

A silence limit runs only where 3.4 step 5 (viewer) and 4.6 step 5 (call side) start it. A streamer that waits for the
viewer's first message, a callee while it rings and a caller that waits for the answer have none: after meeting, a callee
hears nothing until the caller hangs up, and a streamer hears nothing until the viewer's answer. There only the waits of
`streams-and-calls.md` (meeting: M.2; answer: H.3, C.3 and C.5) and a closed connection end the wait, and a side
must not close and redial because nothing has arrived; a 2.10.1 reads that close as the partner giving up. The attempt
limits of section 5 apply as written there.

## 2. Message overview

Every message starts with one type byte. Payload follows directly; there are no length fields (the channel message
has its length). An empty message (0 bytes) is legal on the wire. In a running stream or call it is counted, then ignored
(3.4, 3.5, 4.6); as the viewer's first message it means "not now" (3.2), to a ringing callee it means "hung up" (4.2
step 2), and the waiting caller counts and ignores it (4.2 step 4).

| Byte | Hex | Stream meaning | Call meaning |
| --- | --- | --- | --- |
| `'W'` | 57 | Watch (viewer) | — |
| `'N'` | 4E | Not now (viewer) | Decline (callee) |
| `'R'` | 52 | second byte of Watch: "I send receipts" | — |
| `'P'` | 50 | Paced: "send receipts" (streamer) | — |
| `'F'` | 46 | Frame: JPEG picture (streamer) | — |
| `'A'` | 41 | Ack: receipt for one frame (viewer) | Accept (callee) |
| `'K'` | 4B | Alive: sign of life (streamer) | Alive (both) |
| `'E'` | 45 | End (both) | End (both) |
| `'V'` | 56 | — | Video: JPEG picture (both) |
| `'S'` | 53 | — | Sound: PCM samples (both) |
| `'M'` | 4D | — | State: camera and microphone (both) |
| `'Q'` | 51 | — | Receipt for one picture (both) |

The same letter means different things in a stream and a call (`'A'`, `'N'`); a receiver interprets a message only
by the kind of connection it is on.

## 3. Screen stream

### 3.1 Messages

| Name | Bytes | Length | Sent by | When |
| --- | --- | --- | --- | --- |
| Watch | `57 52` | 2 | viewer | first message on every connection, when the user watches |
| Watch, no receipts | `57` | 1 | viewer before 1.12 | the same; new Holm never writes it, but must accept it |
| Not now | `4E` | 1 | viewer | first and only message, when the user declines or the viewer is busy |
| Paced | `50` | 1 | streamer | first message after a Watch that carried `'R'` |
| Frame | `46` + JPEG | 2 to 1 048 576 | streamer | a new picture (section 6) |
| Alive | `4B` | 1 | streamer | instead of a frame when the picture did not change (3.3) |
| Ack | `41` | 1 | viewer | after each frame, only once Paced was received |
| End | `45` | 1 | both | streamer stops; viewer closes the window |

### 3.2 Order

1. The viewer sends Watch or Not now as the first message. A new Holm writes Watch as exactly `57 52`.
2. The streamer sends nothing until it has read the viewer's first message. A viewer that, before it has sent
   Watch, reads any message (whatever its content) or the end of the byte stream (the connection was closed, wherever
   the end falls) treats the invitation as withdrawn: the link has ended cleanly and there is no reconnect. A read
   error (also a reset connection) or a message that fails decryption there is a lost connection instead and withdraws
   nothing. The streamer reads one message, with no length limit
   beyond the channel's, inside its wait for the answer (`streams-and-calls.md` M.2; section 5 on a reconnect).
   It is *watching* when byte 0 is `57`; *with receipts* when, in addition, the message has a byte 1 equal to `52`. Any other first message (also an empty one, or Not now) means "not now": the
   streamer closes the channel. On a reconnect the same holds, and the viewer is removed for good: no further attempt.
   (An attempt on which no first message arrives is a failed attempt, section 5.)
3. Watching with receipts: the streamer sends Paced, then frames. Watching without receipts: frames at once, never
   Paced, and the streamer never reads from this viewer again (an old viewer's End is not read; the streamer notices
   it only when a send fails).
4. The viewer, after Paced, answers every Frame with one Ack once the frame is handed to the window (also when the
   window then skips drawing it). Before Paced it sends no Ack.
5. The streamer stops with End to every viewer. A viewer that closes its window finishes the message it is writing,
   sends End and closes; that message and End together are given at most 350 ms. A viewer's Watch or Ack that takes
   more than 15 s to send means the connection is lost.
   The streamer first finishes the message it is writing, and that message and End together are given at most 2 s per
   viewer. An End is a *clean end*: neither side reconnects.
6. After a reconnect (section 5) the order starts again at step 1 on the new channel.

### 3.3 Writing (streamer)

- Every time on a Frame or a send in 3.3, 3.5 and 4.4 (round trip, 15 s, 8 s, 4 s) counts from the moment the send
  **begins**, not from when the last byte has left. So does the 3 s Alive clock of a stream; the 2 s Alive clock of a
  call (4.3 step 4) counts from the moment the last send has **finished**.
- At most one frame is on its way per viewer. A paced viewer is *busy* from the send of a Frame until its Ack; any
  viewer is busy while a send to it is in progress, and a paced viewer is busy until Paced is sent.
- For each viewer that is not busy, on each new capture: when the JPEG bytes differ from the last ones sent to that
  viewer, send Frame and (paced) wait for its Ack. A viewer that joins or reconnects has no "last bytes", so it gets a
  Frame at once.
- Alive runs on a clock of its own: a viewer that is not busy and has had no message for 3 s gets Alive, whether the
  captures since then gave the same picture or failed (locked screen, password question). Alive is never acknowledged
  and makes nothing wait.
- Any send to any viewer, with or without receipts, that takes more than 15 s drops that viewer, as does a send that
  fails (reconnect as in 3.5).
- Captures come at most every 42 ms (about 24 per second); none is taken while every viewer is busy.
- A JPEG of 1 048 576 bytes or more is not sent; the stream's quality is set to 30 (6.2).
- At most 16 viewers. A 17th Watch is answered by closing its channel.

### 3.4 Reading on the viewer, in this order

For each received message:

1. If 1 s or more has passed since the window started, start a new window (all counters 0).
2. Add the message length to the byte counter. More than 25 165 824 bytes (24 MiB) in the window: refuse.
3. Empty message: add 1 to the control counter; more than 20: refuse. Otherwise ignore.
4. By byte 0:
   - `46` and length 2 or more: add 1 to the frame counter; more than 45: refuse. Hand bytes 1.. to the picture
     check (6.3). If Paced was received, send Ack.
   - `50`: length over 16, or control counter (after adding 1) over 20: refuse. Else remember "paced".
   - `45`: length over 16: refuse. Else clean end.
   - `4B`: length over 16, or control counter over 20: refuse. Else ignore.
   - anything else (also `46` of length 1): add 1 to the control counter; over 20: refuse. Else ignore. No length limit
     of its own: a longer unknown message is ignored, not refused.
5. No message for 20 s: the connection is lost (reconnect, section 5). The 20 s start when Watch has been written, and
   start again with every message read.

*Refuse* means: the viewer stops watching for good, says nothing to the streamer and does not reconnect. A channel
message that fails decryption is a lost connection, not a refusal.

### 3.5 Reading on the streamer (paced viewers only), in this order

1. New window when 1 s or more has passed.
2. Length over 16, or messages in this window (after adding 1) over 45: drop the viewer.
3. Empty: *unasked* counter plus 1; over 15: drop. Otherwise ignore.
4. Byte 0 `45`: drop the viewer as a clean end.
5. Byte 0 not `41`: unasked plus 1; over 15: drop. Otherwise ignore.
6. `41` while no Ack is awaited: unasked plus 1; over 15: drop. Otherwise ignore; it changes no quality.
7. `41` while awaited: the viewer is free; the time since that Frame's send began is a round trip (6.2).
8. A paced viewer whose Ack (or whose Paced send) is outstanding for more than 15 s, or any send that takes more than
   15 s, is dropped.

Every drop except the one on End (step 4) is followed by the reconnect attempts of section 5: a limit of steps 2, 3,
5 or 6, the patience of step 8 and a failed send alike. Viewers without receipts are never read; only the send rules of
3.3 drop them.

## 4. Video call

### 4.1 Messages

| Name | Bytes | Length | Sent by |
| --- | --- | --- | --- |
| Accept | `41 01` | 2 | callee; `01` is the call protocol version |
| Decline | `4E` + reason | 2 | callee; reason `00` declined by the user, `01` busy, `02` no answer |
| Video | `56` + JPEG | 2 to 1 048 576 | both |
| Sound | `53` + samples | 3 to 16 001 | both; samples as in 4.5 |
| State | `4D` + flags | 2 | both; flags bit 0 (`01`) camera on, bit 1 (`02`) microphone on, other bits 0 |
| Receipt | `51` | 1 | both |
| Alive | `4B` | 1 | both |
| End | `45` | 1 | both |

### 4.2 Before the answer

1. The caller connects and then **sends nothing** until it gets the answer, except End when the user hangs up or 60 s
   (ring 45 s plus 15 s), counted from the moment both met on the relay, pass without an answer. The new Holm gives the message it is writing and End together at most 2 s.
2. The callee's Holm treats the first message it receives while ringing, of any kind, and a closed connection as
   "the caller hung up" (missed call). So the caller must not send Alive here. Once the user has clicked Accept, what
   arrives is no longer read this way, even if Accept has not gone out yet: it is the first message of the call (4.3),
   so an End there means "hung up". Accept is still written, also when that message is an End. The message is then
   checked by 4.6 as the first of the call and counts in the first window, which like the 12 s of silence starts when
   Accept has been written, however long ago the message was read. A
   connection that fails between the click and the moment Accept has been written means the caller could not be reached,
   and there is no reconnect. Once Accept is written, a failure is *lost* (4.6).
3. The callee answers with exactly one message: Accept `41 01`, or Decline `4E` with a reason. A callee that cannot
   ring connects only to send Decline, as non-initiator; which cases these are, and which send nothing at all, is
   `streams-and-calls.md` C.6.
4. The caller reads messages until an answer, in this order:
   - empty, or byte 0 `4B` with length up to 8: ignored, counted; the 61st such message ends the attempt with
     error HM-P01;
   - length over 16: ends the attempt with HM-P01;
   - byte 0 `41`: accepted (byte 1 is not checked);
   - byte 0 `45`: the callee hung up (shown as "didn't answer");
   - byte 0 `4E`, length 2 or more, byte 1 `01`: busy; byte 1 `02`: no answer;
   - anything else: declined.

   A connection that closes or fails before an answer ends the attempt with the error text of that failure, without a
   reconnect. 60 s without an answer (step 1): the caller sends End and shows "didn't answer".
5. After Accept the call runs (4.3) on the same channel. The callee's first message read after Accept belongs to the
   call.

### 4.3 During the call

1. Each side, at the start of every connection (after Accept, and after each reconnect), sends State first. Camera
   counts as off until it has opened; a missing microphone counts as off.
2. After a reconnect there is no Accept and no ringing: both sides start at step 1 at once. Every connection starts with
   nothing to send and nothing on its way: queued Sound, a waiting or unreceipted Video, due Receipts, a waiting State
   and the round trip of the old connection are all dropped. Sound captured while there is no connection is dropped.
3. A side sends State again on each change; only the newest waiting State is sent.
4. When nothing went out for 2 s, a side sends Alive. Both the State of step 1 and this 2 s clock start only when the
   side's microphone and speakers have opened or failed (at most 10 s); until then it sends nothing (the callee's
   Accept has gone before). The other side's 12 s of silence (4.6) allow for this.
   On each connection the new Holm also sends no Sound and no Video before it has read the first message of the running
   call from the other side on it. Accept is not that message: on the first connection the caller waits for the first
   message after Accept (normally the callee's State, up to 10 s later). Any message counts as that one, of any kind,
   also an empty or unknown one. State and Alive are not held back.
5. For each Video received, a Receipt is due. Several due Receipts that have not gone out yet become one.
6. Hanging up sends End, also while the devices are still opening (End is the one message step 4 does not hold back).
   The new Holm finishes the message being sent first (CAL-024) and gives that message and End together at most 2 s. End
   goes before everything that waits; what waits is thrown away. End read
   from the other side ends the call as "hung up", without reconnect.

### 4.4 Sending order and pacing (writing)

When a side can send, it picks the next message in this order: State, then Receipt, then the oldest Sound, then
Video. Accept has gone before this order starts, End is 4.3 step 6, and Alive is sent only when nothing waits that may be
sent now: Sound and Video held by 4.3 step 4 do not count. Rules:

- Sound waits in a queue of at most 6 messages (240 ms); a 7th pushes out the oldest. Captured sound that is cut into
  pieces but not yet being sent counts as waiting, whichever part of the program holds it.
- At most one Video is on its way. It is free again when its Receipt arrives, or 4 s after its send began. A Receipt
  names no picture: it counts for the Video on its way at that moment, also if it was meant for an older one. The 4 s
  only free the place and give no round-trip sample.
- A camera picture is taken for sending (one quality step of 6.2, then encoding) only when no Video waits to be sent,
  none is on its way, and 66 ms or more have passed since the last picture taken. Every other camera picture is not
  encoded for the other side. So at most one Video waits, and it is never replaced.
- A JPEG of 1 048 576 bytes or more is not sent, does not count as on its way and changes no quality.
- The 66 ms are spacing between pictures taken; the writer adds no spacing of its own.
- A send that takes more than 8 s means the connection is lost.

### 4.5 Sound

- Signed 16-bit samples, little-endian, one channel, 16 000 samples a second, not compressed.
- The new Holm writes pieces of exactly 640 samples (40 ms), so a Sound message is 1 281 bytes.
- While muted no sound is sent, not even silence: no new sound is captured for sending, and a piece not yet full and
  the pieces waiting (4.4) are thrown away. A piece already being sent is finished.
- A Video that already waits when the camera is switched off is still sent, after the State.
- Valid on reading: length 3 or more, length minus 1 even, at most 8 000 samples (16 001 bytes). Any other Sound
  message is ignored, but counts toward the limits.
- Playing: with `waiting` all received sound not yet played when the piece arrives (in Holm's own queues and in the
  device buffer together), a piece is dropped whole, never cut,
  when `waiting` + its length is more than 240 ms (so a valid piece longer than 240 ms is never played). Otherwise, if
  `waiting` is 0, 60 ms of silence are queued first, then the piece. The silence does not count in the 240 ms test of
  the piece it is put before: a 200 ms piece arriving at an empty speaker is played. For every later piece, silence not
  yet played counts in `waiting` like sound.

### 4.6 Reading during the call, in this order

1. New window when 1 s or more has passed.
2. Add 1 to the total counter and the length to the byte counter. Total over 120 or bytes over 8 388 608 (8 MiB):
   lost.
3. Empty: *other* counter plus 1; over 15: lost. Otherwise ignore.
4. By byte 0:
   - `56` with length 2 or more: video counter over 30: lost. Else a Receipt becomes due and bytes 1.. go to the
     picture check (6.3).
   - `53`: sound counter over 60: lost. Else check as in 4.5 and play.
   - `4D`: length over 8, or state counter over 15: lost. Length 2 or more: bits as in 4.1, other bits
     ignored; length 1: ignored.
   - `51`: length over 8, or receipt counter over 40: lost. If a Video is on its way, it is free and the time since
     its send began is a round trip (6.2); otherwise ignored.
   - `45`: length over 8: lost. Else "hung up".
   - `4B`: length over 8, or alive counter over 15: lost. Else ignore.
   - anything else (also `56` of length 1): other counter over 15: lost. Else ignore.
5. No message for 12 s: lost. The 12 s start when this side starts to read the connection (the callee when it has
   written Accept, the caller when it has read it, after a reconnect when the relay has paired both), and start again
   with every message read.

*Lost* starts the reconnect of section 5. A side that goes over a limit says nothing to the other.

## 5. Reconnect secrets

A dropped connection that did not end cleanly is met again on the transit relay without a new note. Attempt `n`
(1, 2, 3, …) uses:

```
reconnect_secret(n) = SHA-256( secret || label(n) )        32 bytes
label(n), stream = UTF-8 "holm-stream-reconnect:" + decimal n
label(n), call   = UTF-8 "holm-call-reconnect:"   + decimal n
```

`secret` is the 16-byte secret of the note, `||` joins bytes, decimal `n` has ASCII digits without sign, leading
zeros or separators. The channel key and relay token of attempt `n` are derived from `reconnect_secret(n)` exactly as
`formats-channel.md` derives them from a secret (there the input is 16 bytes, here 32; the derivation takes any
length). Channel roles stay those of section 1.

Attempt numbers:

| | Stream | Call |
| --- | --- | --- |
| Counter | per viewer, over the whole stream; never starts again | per call; never starts again |
| A failed attempt | uses up its number | uses up its number |
| Limit | 5 attempts in all per viewer | 3 tries in a row; a successful reconnect gives 3 new tries, the number keeps counting |
| Time to meet on the relay | 12 s per attempt | 18 s per attempt |
| Outer limit of an attempt | streamer: 15 s from its start, meeting included; it must have read Watch by then. Viewer: only the 12 s to meet, then 3.4 | the 18 s to meet, inside 20 s for the whole attempt up to pairing (never reached); after pairing 4.6 applies |
| Pause between attempts | 1 s: the viewer waits before every attempt, the first included; the streamer starts its first at once and waits after each failed one | none |

The viewer starts counting at the first loss of the first connection; the streamer starts at the attempt after the
one the viewer last joined on, meaning the number of the attempt on which the streamer last read Watch (0 for the
first connection). Both must reach the same `n` for the same drop. A call reconnect is *successful* as soon as the relay
has paired the two, before any message; if that connection is lost in turn, there are 3 tries again. After meeting, the
silence limits of 3.4 and 4.6 apply.

## 6. Pictures

### 6.1 Size

- Stream: the whole monitor, scaled to `scale = min(1, 1280 / max(w, h))`, width `max(1, round(w × scale))`, height
  `max(1, round(h × scale))`.
- Call: `scale = min(1, 640 / max(1, w), 480 / max(1, h))`, width `max(2, round(w × scale) with bit 0 cleared)`,
  height the same with `h`.
- `round` is round half to even (Rust `f64::round_ties_even`), computed in `f64`.

### 6.2 Quality

JPEG quality, an integer. The round trip `rtt` is smoothed: the first sample is taken as it is, then
`rtt = 0.6 × rtt + 0.4 × sample`. A quality step with `rtt = 0` (no samples) only clamps.

| | Start | Range | Step | Over → minus | Over → minus | Under → plus |
| --- | --- | --- | --- | --- | --- | --- |
| Stream | 60 | 30..75 | once per new Ack, from the largest `rtt` of all viewers | 700 ms → 10 | 400 ms → 4 | 200 ms → 3 |
| Call | 55, also when the camera is switched on | 30..70 | before each picture, from this call's `rtt` | 500 ms → 10 | 250 ms → 4 | 150 ms → 2 |

A stream's quality is shared by all viewers. Its largest `rtt` is taken over the viewers connected now: one that is
reconnecting does not count, and after its reconnect its `rtt` starts at 0 again. A call keeps its quality over a
reconnect, but its `rtt` starts at 0 again. "Before each picture" means once for each picture taken for sending (4.4).

A stream picture whose JPEG is 1 048 576 bytes or more (3.3) sets the stream's quality to 30; the steps go on from there.

### 6.3 Reading a picture

The payload after the type byte must be a JPEG. The new Holm decodes JPEG only; other data is skipped. The size is
read from the header before any pixel memory is taken. A picture that cannot be decoded, or is larger than the
limits, is skipped and is not an error (in a stream it is still acknowledged).

| Receiver | Largest side | Largest pixel count |
| --- | --- | --- |
| Stream viewer | 2 560 | 4 194 304 |
| Call side | 4 096 | 33 554 432 (never reached: the side limit allows at most 16 777 216) |

2.10.1 writes pictures with its image library's default settings: baseline JPEG, 8 bits, three components (Y'CbCr),
chroma subsampled 4:2:0 (read from the library's defaults, not measured; section 10). The new Holm writes the same. A
reader must decode baseline 8-bit Y'CbCr JPEG. Other JPEG forms (progressive, greyscale, CMYK, 12-bit) are written by
no Holm: decoding them within the limits above and skipping them are both correct.

## 7. Limits

### 7.1 Counting

Every connection, also a reconnected one, starts with all counters 0; its first window starts when the receiver starts
reading there (streamer: once Paced is sent). A new window starts with a message that arrives 1 s or more after the start of the current window; then all counters of
that receiver are 0. A stream viewer's first window starts when Watch has been written; a call side's when it starts to
read (4.6 step 5). The clock of a window is read when a message has been read completely. Counters count the message that is being checked, so "over 20" means the 21st in a window is
refused.

### 7.2 Table

| Limit | Value |
| --- | --- |
| Message | 1 048 576 bytes (channel) |
| Stream viewer: bytes per window | 25 165 824 |
| Stream viewer: frames per window | 45 |
| Stream viewer: control (empty, Paced, Alive, unknown) per window | 20 |
| Stream viewer: length of Paced, Alive, End (unknown messages: none) | 16 |
| Stream viewer: silence | 20 s |
| Streamer, per paced viewer: messages per window / unasked / length | 45 / 15 / 16 |
| Streamer: Ack or send patience | 15 s |
| Streamer: viewers | 16 |
| Call: total messages / bytes per window | 120 / 8 388 608 |
| Call: video / sound / state / receipt / alive / other per window | 30 / 60 / 15 / 40 / 15 / 15 |
| Call: control message length (State, Receipt, Alive, End; empty and unknown messages: none) | 8 |
| Call: silence / send patience / alive every | 12 s / 8 s / 2 s |
| Call: before the answer, ignored messages / answer length | 60 / 16 |
| Call: ring | 45 s |

## 8. Compatibility notes

- A new viewer writes Watch with `'R'` and must work with a streamer that never sends Paced (it then sends no Ack).
- A new streamer must accept a one-byte Watch and then never wait for receipts from that viewer.
- Bytes after the documented ones are ignored by 2.10.1 in Watch, Accept, Decline, State, End, Alive and Not now
  (within the length limits, where 3.4, 3.5, 4.2 or 4.6 set one). The new Holm writes exactly the lengths of sections 3.1 and 4.1.
- The new Holm sends nothing from the caller before the answer except End (CAL-030).
- 2.9.1 writes the same messages as 2.10.1, but sends State and Receipt in the order they arise and one Receipt per
  Video, without joining them (4.3 step 5, 4.4). A receiver must accept both orders.
- 2.10.1 still sends the Sound pieces that wait when the user mutes. The new Holm throws them away (4.5, CAL-019); a
  receiver sees no difference in the format.

## 9. Vectors

All *computed* with `secret = 00 01 02 … 0F` (16 bytes).

### 9.1 Reconnect secrets

| Id | Case | reconnect_secret (hex) |
| --- | --- | --- |
| K1 | Stream, n = 1 | `d106b8d7fd0dbed3ed6073952d9dd105c0fa11dce9104f79ed4cc6bc8683bd80` |
| K2 | Stream, n = 2 | `76d0f4982c39720cac52e2104ba4989f629b947cf55170ae7a004d97f3c3d283` |
| K3 | Stream, n = 10 (label ends `:10`) | `37c6ab3a182409c562dcc781a03b777ceff828bacc37c188ae71b8a6edd5e81d` |
| K4 | Call, n = 1 | `7f699244207d5aa255452c2f4047a04470f25d270aeb6281ec50381ca07eabda` |
| K5 | Call, n = 2 | `144baf33b6672e1f5d39698ad2e316194e2b58bf353c9ea4c8491d465636e0c9` |
| K6 | Call, n = 10 | `58777896019ae9edf7b0f02d87c85ef9ab66b31a8507a763f661ed9d7fa76e1f` |

From stream n = 1, with HKDF-SHA256, no salt, info as in `formats-channel.md` (`WinNotch transfer key v1`,
`WinNotch relay token v1`), 32 bytes:

| Id | Output | Hex |
| --- | --- | --- |
| H1 | Channel key | `972491f32ea5bb4c502459fc35d6e3b1dc610cd7ab63b31edfea9b222c359f89` |
| H2 | Relay token | `9ca231bc767aadead0d15cf18dde1c1efec90a2aea43f0905f4a40a155758fad` |

Attempt numbers (section 5), checked by link tests; no recording of 9.6 holds a stream reconnect:

| Id | Case | Both sides next use |
| --- | --- | --- |
| N1 | Stream, first loss of the first connection | 1 |
| N2 | Stream, attempt 1 fails, the viewer joins on 2, that connection is lost | 3 |

### 9.2 Messages

| Id | Message | Bytes (hex) |
| --- | --- | --- |
| M1 | Watch | `5752` |
| M2 | Watch, no receipts | `57` |
| M3 | Receipt | `51` |
| M4 | Video with payload `ff d8 ff d9` (the writer does not look inside) | `56ffd8ffd9` |
| M5 | Not now | `4e` |
| M6 | Paced / Ack / Alive / End | `50` / `41` / `4b` / `45` |
| M7 | Accept | `4101` |
| M8 | Decline busy / no answer / by user | `4e01` / `4e02` / `4e00` |
| M9 | State, camera off, microphone on | `4d02` |
| M10 | Sound, samples 0, 1, −2 | `5300000100feff` |
| M11 | Frame with payload `ff d8 ff d9` | `46ffd8ffd9` |

### 9.3 Answers read by the caller (4.2 step 4)

| Id | Message | Result |
| --- | --- | --- |
| A1 | `4101` or `41` | accepted |
| A2 | `4e01` | busy |
| A3 | `4e02` | no answer |
| A4 | `4e00`, `4e`, `4e07`, `58` | declined |
| A5 | `45` | hung up |
| A6 | 60 × `4b`, then `4101` | accepted |
| A7 | 61 × `4b` | refused, HM-P01 |
| A8 | 17 bytes `41` + 16 × `00` | refused, HM-P01 |

### 9.4 Refusals

| Id | Receiver | Input within one window | Result |
| --- | --- | --- | --- |
| X1 | Stream viewer | 21 × `4b` | refused, no reconnect |
| X2 | Stream viewer | `4b` + 16 × `00` (17 bytes) | refused |
| X3 | Stream viewer | 46 Frames | refused |
| X4 | Stream viewer | 21 empty messages | refused |
| X5 | Stream viewer | `46` alone, 20 times | accepted (counts as control) |
| X6 | Streamer, paced viewer | 16 × `41` with no Frame waiting | viewer dropped, no quality change |
| X7 | Stream viewer | 25 Frames of 1 048 576 bytes | refused at the 25th (24 are exactly the byte limit) |
| X8 | Stream viewer | 17 bytes of unknown type `58` | ignored |
| X9 | Streamer, paced viewer | 17-byte message | viewer dropped |
| X10 | Streamer, paced viewer | 31 awaited Acks and 15 empty messages | viewer dropped at the 46th message |
| X11 | Streamer, paced viewer | 16 empty messages | viewer dropped |
| X12 | Call | 16 × `4b` | lost |
| X13 | Call | `4d` + 8 × `00` (9 bytes) | lost |
| X14 | Call | 121 messages of any kind | lost |
| X15 | Call | 9 Video messages of 1 048 576 bytes | lost at the 9th (8 are exactly the byte limit) |
| X16 | Call | 31 Video, or 61 Sound, or 41 Receipt | lost |
| X17 | Call | 16 State, or 16 empty, or 16 of unknown type | lost |
| X18 | Call | `53 00 00 01` (odd sample bytes) | ignored, call goes on |
| X19 | Call | `53` + 16 002 bytes (8 001 samples) | ignored, call goes on |
| X20 | Stream viewer | `50` or `45` + 16 × `00` (17 bytes) | refused |
| X21 | Call | `51`, `4b` or `45` + 8 × `00` (9 bytes) | lost |
| X22 | Streamer, paced viewer | 16 × `58` | viewer dropped |
| X23 | Streamer, first message | empty, `4e` or `50` | not now, channel closed |
| X24 | Streamer, first message | `5700` | watching without receipts (no refusal) |
| X25 | Streamer, 16 viewers | a 17th Watch | its channel closed |
| X26 | Stream viewer | picture 2 561 × 1 or 2 049 × 2 048 (4 196 352 pixels) | picture skipped, still acknowledged |
| X27 | Stream viewer | picture 2 048 × 2 048 (4 194 304 pixels) | shown |
| X28 | Call | picture 4 097 × 1 | picture skipped, Receipt still due |
| X29 | Stream viewer, call | a payload that starts with the PNG signature | picture skipped |
| X30 | Stream viewer | 20 s without a message | connection lost |
| X31 | Call | 12 s without a message | lost |
| X32 | Streamer | Ack or send outstanding for more than 15 s | viewer dropped |
| X33 | Call | a send takes more than 8 s | lost |
| X34 | Stream viewer | 20 × `4b` at 0 ms of the window, one more at 999 ms | refused |
| X35 | Stream viewer | 20 × `4b` at 0 ms of the window, one more at 1 000 ms | accepted (new window) |

### 9.5 Sizes and quality

| Id | Input | Output |
| --- | --- | --- |
| Q1 | Stream 2560 × 1440 / 1024 × 768 / 5120 × 1440 / 1366 × 768 | 1280 × 720 / 1024 × 768 / 1280 × 360 / 1280 × 720 |
| Q2 | Stream 2560 × 1441 (720.5 rounds to even) | 1280 × 720 |
| Q3 | Call 1280 × 720 / 480 × 640 / 320 × 240 | 640 × 360 / 360 × 480 / 320 × 240 |
| Q4 | Call 641 × 481 / 333 × 251 / 1 × 1 | 640 × 480 / 332 × 250 / 2 × 2 |
| Q5 | Stream quality, every Ack after 800 ms | 60 → 50 → 40 → 30 → 30 |
| Q6 | Stream quality, every Ack after 100 ms | 60 → 63 → 66 → 69 → 72 → 75 → 75 |
| Q7 | Call quality, rtt 600 ms | 55 → 45 → 35 → 30 |
| Q8 | Call quality, rtt 300 ms / 200 ms / 100 ms | 55 → 51 / 55 → 55 / 55 → 57 |

### 9.6 Missing: recorded vectors

**Missing.** The job *reference data* (`ci.md`) makes them with the recorder, which runs 2.10.1's stream and call logic
without a window, a screen, a camera or a sound device:

- The recorder makes the channels itself from the test secret above and hands them to 2.10.1's logic. Both ends meet on the
  local transit relay through a small forwarding proxy inside the recorder, which keeps every channel frame with its time;
  the recorder decrypts the frames with the test secret.
- Pictures are made-up pixels encoded by 2.10.1's own picture encoders (screen and camera). Sound is a made-up signal fed
  in blocks of 160 samples through 2.10.1's own piece cutter, so the piece size on the wire is 2.10.1's.
- 2.10.1 as viewer always writes `5752`, so for the one-byte Watch the recorder plays the viewer, writes `57` and records
  what a 2.10.1 streamer sends.
- "Reconnect at attempt 2": the proxy cuts the call once, and the recorder builds the channels of the next connection
  from 2.10.1's own reconnect secret for `n = 2` (attempt 1 is skipped, as after a failed attempt).
- Each recording lasts a few seconds (at most 5 s of running stream or call per connection).

| Id | Recording |
| --- | --- |
| R1 | stream, paced viewer |
| R2 | stream, one-byte Watch |
| R3 | accepted call, reconnect at attempt 2 |
| R4 | declined call |
| R5 | the reconnect secrets K1 to K6 as 2.10.1 computes them |

Files, one per recording: `reference/<System>/formats-streams/R1.json` to `R5.json` (`ci.md` V2). R1 to R4 are a JSON
array, one object per plaintext message, in the order the proxy forwarded them:

| Member | Type | Value |
| --- | --- | --- |
| `t` | integer | milliseconds since the first message of the recording |
| `conn` | integer | 0 for the first connection, else the reconnect attempt `n` |
| `from` | text | `streamer`, `viewer`, `caller` or `callee` |
| `hex` | text | the whole message, lower-case hex, empty for an empty message |

R5 is one JSON object with the members `K1` to `K6`, each the secret as lower-case hex.

A test does not compare a whole recording byte for byte (pictures, sound and timing differ on every run). For each
`conn` and each receiving side it gives the recorded messages, in order, to the new reader with `t` as its clock (the
first window and the silence limit start at the `t` of the first message given to that reader), and
checks that none is refused; that every message other than Frame, Video and Sound equals what the new writer makes for
the same meaning (except the one-byte Watch of R2, which the new Holm never writes); that each Frame and Video payload is
a JPEG and each Sound payload is valid by 4.5; and that the order rules of 3.2, 4.2 and 4.3 hold, without the new Holm's
own hold of 4.3 step 4. How many Alive, State and Receipt messages there are is not compared. R5 equals K1 to K6.

## 10. Open points

| Point | Test that settles it |
| --- | --- |
| Whether 2.10.1 ever writes a Sound piece other than 640 samples (device callbacks are cut into 640-sample pieces; no other writer was found) | the recorded call of 9.6, whose sound goes through 2.10.1's piece cutter |
| The JPEG form 2.10.1 writes (6.3) | read the headers of the recorded frames of 9.6 |
