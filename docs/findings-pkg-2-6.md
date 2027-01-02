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

| Call Desk, table *Call* (P.1, P.2, P.3 for calls, P.4, M.2, C.1 to C.10, R.6 to R.9, S.8, CAL-001 guard) | `holm-core` `calls` | `cal_012_*`, `c3_*`, `m2_*`, `cal_013_*`, `cal_014_*`, `c6_*`, `cal_015_*`, `accept_opens_*`, `cal_001_*`, `cal_019_*`, `s8_*`, `cal_022_*`, `cal_027_*`, `cal_023_*`, `cal_016_*`, `p2_*`, `p4_*`, `c7_*`, `p1_refusals` |
| Stream tables *Stream host*, *Viewer on the streamer*, *Stream invitation*, *Watch window* (P.1 and P.2 for streams, H.1 to H.13, G.3, G.5, G.6 effects, V.1 to V.7, R.1 to R.5, P.4, the LIVE badge `Place`/`Show`, H.4 warning); the call Desk now reads asking and invitation from them (the stand-in `InvitationWaits` is gone) | `holm-core` `calls/stream.rs` | `calls::tests::stream::*`: `cal_001_*`, `cal_002_*`, `cal_003_*`, `cal_007_*`, `p4_*`, `r3_*`, `g_*`, `g3_*`, `h4_*`, `h7_*`, `h11_*`, `x25_*`, `p2_stream_note_*` |
| JPEG encoding (G.5, D1 `jpeg-encoder` 0.7.1 under L1 with IJG) | `holm-media` `encode_picture`, `MAX_FRAME_BYTES` | `encode_round_trip_keeps_size_and_colour` |
| Link tests over a local relay: CAL-008, 009, 012, 016, 023, 029, 030 and the link halves of CAL-002, 006, 024 (meeting with the note's secret or `reconnect_secret(n)`, roles, End behind a large Frame or Video within the 2 s cap, two viewers told in parallel) | `holm` `call_links` (`meet_link`, `link_keys`, `send_end`) on the meeter `holm-net::beam::meet_within` | `call_links::tests::cal_*` |
| IJG notice: `jpeg-encoder` 0.7.1's package holds `LICENSE-IJG`, so `xtask licences` of `ci.md` copies it into `THIRD-PARTY.txt` with the crate; `assets.toml` lists only files of `assets/`, so it gets no entry | — | see note 12 |

## Not done

1. Recorded vectors 9.6 (R1 to R5): missing by the contract itself (`ci.md` job).
2. Self-test pictures: nothing of this package draws (the windows are wave 3.8), so no PNGs are attached.
3. The link *threads* (viewer, watch and call links with their own Alive, Ack and patience clocks, the capturer's 42 ms
   clock) are not running code yet: `call_links` holds the meeting, channel and goodbye, and the tests drive the readers
   and `CallSender` of `holm-social` over it. The thread loops come with the calls worker of the program (no worker
   exists yet, as for Beam in `findings-pkg-2-5.md`).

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
6. Call Desk: facts of other areas (`Busy`, `UpdateInstalling`, `FriendRemoved`, `Beam`, quiet hours, capabilities) come
   as events of this area and the facts it raises (`CallsBusy`, `TakeDecline`, `CallStarted`, ...) leave as
   `Effect::Fact`, as `notify` does, until the core fact table carries them. The pace record (`relay.md` P2) is held in
   the area (`shortcut:` comment) until the relay area shares it. Cards, pop-outs and the call window are own effects.
7. Stream Desk: a `stream` note without a whole 16-byte secret shows its card (Round 4), but no watch link starts at
   `CardShown` (the link is marked gone); *Watch* then opens the window straight in *Over* with "Lost connection to
   {name}'s stream · Error HM-P01 · unexpected data from the other side". No reconnect is tried: every attempt's secret
   would be made from the same broken one.
8. H.13 `InCall { app }`: the Desk does not hold the call in another app yet (X.3 is only pure logic in `apps.rs`), so
   `Activity` is `Streaming` or `None` (`shortcut:` comment in `stream.rs`).
9. `LinkEnded { end: Lost(kind) }` is built as two ends: `Lost` and `Closed` (kinds `UnexpectedEof`, `ConnectionReset`),
   which V.2 tells apart. The call Desk treats `Closed` as `Lost`.
10. M.2 for a viewer with `AddressRefused`: the doc says the viewer shows "Couldn't stream to {name}" in place of the
    invitation card; built literally. The planner may want a viewer's own text.
11. `NotchAnchor.scaling` arrives as a percent (`scale_pct`), `Ack.rtt_ms` as whole ms, so the Desk's events keep `Eq`.
12. The links are in the program crate `holm` (module `call_links`), not in `holm-net` as *The parts* says: a link joins
    the readers of `holm-social` (`calls`) to the meeter of `holm-net`, and E1 gives `holm-net` no edge to `holm-social`
    and no development edges. `holm` has both (E1 rule 5, as `phone_inbox`). The planner should say whether the readers
    move down or the links stay in `holm`.
13. IJG: nothing to add by hand while `xtask licences` is not built; that packaging package must check that
    `THIRD-PARTY.txt` holds the text of `LICENSE-IJG` for `jpeg-encoder`.
14. CAL-009 and CAL-024 need the other side's reader running: a 1 MB Frame does not fit the socket buffers, so End
    behind it is only delivered within 2 s while the peer reads (its reader thread always does).
