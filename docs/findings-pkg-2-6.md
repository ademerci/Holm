# Findings of package 2.6 (streams and calls)

Branch `feature/rust-pkg-2-6`, cut from `feature/rust-app`. Documents: `design/streams-and-calls.md`,
`design/formats-streams.md`. Crates: `holm-social` (area `calls`), `holm-media`, and `holm-base` (see note 1).

## Done

| Part | Where | Tests |
| --- | --- | --- |
| Picture sizes 6.1 and quality 6.2 (Q1 to Q8, rtt smoothing) | `holm-base` `picture` | `picture::tests` |
| Picture check 6.3: JPEG only, size from the header before any pixels, limits per receiver (X26 to X29) | `holm-media` | `tests` in `lib.rs` |
| Messages 9.2 (M1 to M11) | `calls` `msg` | `m1_to_m11_messages` |
| Streamer reads the first message (3.2; X23, X24) | `first_message` | `x23_x24_first_message` |
| Viewer reader 3.4 with window, byte, frame and control counters, 20 s silence (X1 to X8, X20, X30, X34, X35) | `ViewerReader` | `cal_011_viewer_refusals_*`, `x30_x34_x35_viewer_clock` |
| Streamer reader 3.5, 15 s patience, round trip (X6, X9 to X11, X22, X32) | `StreamerReader` | `x6_x9_x10_x11_x22_x32_streamer` |
| Caller's answer 4.2 step 4 (A1 to A8) | `Answer::read` | `a1_to_a8_answers` |
| Call reader 4.6, 12 s silence (X12 to X19, X21, X31) | `CallReader` | `cal_025_*`, `x14_call_total_limit_only` |
| Sound validity and playout 4.5 (240 ms, 60 ms silence) | `sound_valid`, `playout` | `sound_valid_and_playout_cal_020` |
| Send order 4.4 and holds 4.3 (State, joined Receipts, Sound, one Video on its way, 4 s, 66 ms, Alive after 2 s, nothing before devices, no Sound/Video before the friend was heard, new connection empties) | `CallSender`, `SoundQueue` | `call_sender_order_and_holds`, `sound_queue_pushes_out_oldest` |
| Reconnect numbers, section 5 (N1, N2, 5 in all; call 3 tries, renewed when paired) | `StreamReconnect`, `CallTries` | `n1_n2_stream_attempts_cal_008`, `cal_023_call_tries` |
| P.1 check order, texts; C.6 automatic answer order; C.9 crossing rule; P.2 note age, secret, `seen` (64, 11 min); H.7 badge; H.13 activity; C.10 duration; V.4 fps line; CAL-031 wait text | `desk.rs` | `cal_001_*`, `cal_014_*`, `cal_016_*`, `p2_notes_dropped`, `cal_003_*`, `cal_024_duration`, `v4_fps_line`, `cal_031_wait_text` |
| Picture decoding 6.3: header check first, decoder capped at the receiver's side, BGRA out, size must match the header | `holm-media` `decode_picture` (`zune-jpeg`, D1) | `decode_keeps_size_and_colour`, `decode_skips_over_limit_and_truncated` |
| Call send patience 4.4 (X33): a send over 8 s is lost | `CallSender::send_overdue` | `x33_call_send_over_8_s_is_lost` |
| X.1, X.2 calls in other apps (names, Linux names, packages, order) | `apps.rs` | `cal_026_app_calls` |

Reconnect secrets K1 to K6 are already tested in `holm-crypto` (F15); nothing added there.

## Not done (package not finished)

1. **The Desk as an event handler.** The state tables *Stream host*, *Viewer on the streamer*, *Stream invitation*,
   *Watch window* and *Call* with their events and effects (cards, timers, `Start`/`Send`/`Cancel`, windows, facts) are
   not built. Correction to the first round: `holm-core/src/calls/mod.rs` already exists as an empty area ("empty until
   its package fills them"), so no new holm-core types need a planner decision; the work is filling that area from the
   Inputs and outputs tables and steps P to X of `streams-and-calls.md` (about 470 lines of steps). It is the largest
   part of the package and was not started. Core tests of CAL-001, 002, 007, 012, 013, 015, 018, 019, 022, 027, P.4 and
   C.6 wait for it.
2. **Links, capturer, devices** live in `holm-net` and `holm-platform` (part table of the document), not in this
   package's crates. The readers and `CallSender` here are what the links run. Link tests over a local relay (CAL-008,
   009, 012, 016, 023, 029, 030) are not written.
3. **JPEG encoding** is blocked by licence table L1: D1's `jpeg-encoder` 0.7.1 is `(MIT OR Apache-2.0) AND IJG`, and
   `cargo deny` refuses IJG. Not added to `deny.toml` (that would weaken the check). The planner must either add IJG to
   L1 or pick another encoder. Decoding (`zune-jpeg`) is built. The two test pictures in `holm-media/tests/data` were
   written once by that encoder outside the tree. Self-test pictures: nothing of this package draws yet (the windows
   are wave 3.8), so no PNGs are attached.
4. Recorded vectors 9.6 (R1 to R5): missing by the contract itself (`ci.md` job).

## Notes and gaps for the planner

1. `holm-base` got `picture.rs` (6.1, 6.2) as `crates.md` asks ("`holm-base` also holds the picture size and quality
   functions"). Touches a crate of another package; only adds a module.
2. X.1 says call apps match "by part of a Store package name". A program is told from a package here by the `_` of a
   package family name (`shortcut:` comment in `apps.rs`), else `zoomit` would count as Zoom. `MicUse` should say which
   of the two a `key` is.
3. P.2 drops "a call note without a whole 16-byte secret" but says nothing of a stream note without one. Built: such a
   stream note is not dropped by P.2 (it cannot open a channel later). The planner should say whether it is dropped too.
4. 3.4 step 4 for `45`: an End longer than 16 bytes is refused; X20 confirms. 3.4 does not count End in the control
   counter; built so.
5. 4.6: an empty message and an unknown one share the *other* counter (15 together), read from the text; X17 lists them
   separately with 16 each, which holds either way.
