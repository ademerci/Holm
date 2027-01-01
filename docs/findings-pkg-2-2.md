# Findings of package 2.2 (relay client, `holm-net`)

Gaps found while building the relay client of `docs/design/relay.md` in `holm-net` (`crates/holm-net/src/relay/`).
Built: the gatekeeper (G1 to G4, C2 gate side, `SeedGate`, `SetCutOff`, `RelayPauses` values), posting to the relay
and to another server (P3, O1), invite polls (V2, V3), the relay follower (R2 to R4, R7 close reporting) and the
own-server follower (O2), and the reconnect values `RetryWait` (R8) and `IdleWatch` (C1). Tests: unit tests of the
gate on a fake clock, and `tests/relay.rs` against a fake relay on loopback.

1. **The core `Relay` area is not in this package.** Waves gives 2.2 the crate `holm-net` only, but most of
   `relay.md` is core state: the connection state table, the post table, the legacy follower table (O3), tickets
   and the position (R6), the handled list and its pruning (R9), renewal, Q1 `Locked`, Q2 self-note, C2/C3 state,
   the facts `SendNote`, `PostAnswer`, `NoteToDoor`, `CaughtUp`. Tests T5 (24 h), T7, T8, T12, T13 and T15 need
   it. The planner should give these to a package with `holm-core` (or add `holm-core` to 2.2).
2. **The pacer (P2, P4, *Pacing table* receiver rows, `Pace`, `LastNo`) is not built.** `relay.md` conflict 1 puts
   `pacing::ask/no/heard` in `holm-social`, which 2.2 does not own. Candidates: 2.3 (friends) or a note in
   `waves.md`. The receiver-row constants were not added to `holm-wire` either (findings 2.1 item 5).
3. **Tests that need the relay's own code** (T1 full friend run, T2 fault score, T9 old Holm 2.10.1, T10 text
   search, T13 a week of played time) cannot run here: the fake relay records requests and checks headers and
   paths only. T11 is covered by the dialler's own tests (`LiveInDevBuild`).
4. **WebSocket fragment count.** Relay contract 4.2 ends the connection on more than 32 fragments; `tungstenite`
   assembles fragments and does not report the count, so only the 64 KiB message and frame sizes are enforced.
   *Stub:* `ws_message(.., frames = 1)`.
5. **The relay thread waits with a short read timeout (200 ms), not with `WSAPoll`/`rustix::poll`** (O1 rows for
   the relay loop, architecture 3.6). `Unfollow` is seen within one tick. shortcut, upgrade when the relay loop of
   `events-and-effects.md` part E is built.
6. **`Cards` carries texts, not `RawNote`.** `holm-wire::relay::read_poll` gives the card texts only (no relay id or
   time). Opening cards (`friends.md`) needs only the text; if it needs the id the reader must change in
   `holm-wire`.
7. **Kept HTTPS connection reused after the server closed it** gives one `PostFailed(Network)` (no request is
   repeated, G3). The 60 s idle limit keeps this rare; the planner may want a check of the socket before reuse.
8. **`Closed` has two fields the document does not name:** `stopped` (G4: the refusal was the relay's own form, or
   close 1008; the core cannot tell a relay 403 from a proxy 403 otherwise) and `relay_now` (the largest clamped
   `time` of the connection, which O2 / relay contract 7.3 needs for the in-memory `since`).
9. **New topics are counted for every request with a topic** (posts, polls, openings). G2 does not say which
   requests make a topic "used"; counting all only makes a request wait longer.
10. **`Answer` is one generic type** for `Posted`/`Cards`, `Later` and `PostFailed` of posts and polls; times are
    Mono milliseconds (`holm-base` `Mono`), pauses for `RelayPauses` are given in Mono ms and the core converts.
