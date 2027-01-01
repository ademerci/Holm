# Findings of package 2.1 (notes and relay protocol, `holm-wire`)

Gaps found while building `holm-wire` from `docs/design/formats-notes.md` and `docs/design/formats-relay.md`. What is
marked *stub* is in the code so that the crate builds and is tested; the planner may confirm or change it.

1. **Server check not reachable from `holm-wire`.** `formats-identity.md` 6.4 puts `check_server` in `holm-base`, but
   it was built in `holm-net` (`dialler/addr.rs`, findings 0.6), and `holm-wire` has no edge to `holm-net`.
   *Stub:* the friend code reader (`code::read`), `note::open`/`note::read` and `group::read_part` take the check as a
   parameter (`ServerCheck`). When `check_server` moves to `holm-base`, the parameter goes and the functions call it.
2. **Three small helpers added to `holm-base` (`text.rs`).** `clusters` (grapheme clusters, for every cut "between
   whole clusters"), `is_letter` (7.4 for a whole character: the reaction rule counts a surrogate pair as one
   character) and `is_decimal_digit` (general category Nd, reaction rule). `holm-wire` may not use
   `unicode-segmentation` or `unicode-general-category` itself (O1). `is_letter_unit` now calls `is_letter`; nothing
   else in `holm-base` changed. This touches another package's crate; noted here as `waves.md` asks.
3. **GIF links are not checked in `holm-wire` yet.** 6.5 makes a `chat` with `G` = `true` a GIF only if the text passes
   checks 1 to 3 of `formats-neighbours.md` 8.1 and then uses its clean form (2.3). The address normalisation of 2.3
   is not in `holm-base` yet. *Stub:* `Body.gif` is `G == true`; the chat area (package 2.4) must run the 8.1 check and
   the clean form before treating it as a GIF.
4. **Friend code reader lives in `holm-wire` (`code::read`).** `crates.md` names the long friend code finder of
   `formats-identity.md` 6.3 as a `holm-wire` function; the note reader needs it for `added`, `request` and
   `cancel-request`. Built with F3 to F8, F12, F13, F15 to F24 as tests. Writing a code (6.2) is not built: no
   document of this package needs it.
5. **Pacing constants.** `relay.md` wants the numbers of both sending paces as constants in `holm-wire`. The relay's
   limits of `formats-relay.md` 2.10 are there (`relay::limits`); the receiver rows belong to `relay.md` /
   `friends.md` (package 2.2) and are not added.
6. **WebSocket framing.** P10 to P12 and P26 are checked on what the WebSocket layer hands over
   (`relay::ws_message(binary, bytes, frames)`); counting frames and closing the TCP connection are `holm-net`'s.
7. **Catch-up point.** 4.3 leaves moving it to step R6 of `relay.md`; `holm-wire` gives the clamp, the relay clock and
   the `since` values of 3.3 and 7.3 only.
8. **`max_age` of 6.6.** `request` is checked "by `T` and by the relay's clock"; `max_age(Request)` gives the one
   number (2 days) and the caller checks both ages against it. Own `device` uses the 30 s row.
9. **Vectors still not recorded** (8 of both contracts): every test here uses the *computed* vectors. V1 and V2 are
   opened byte for byte; writing them byte for byte needs the fixed nonce inside `holm-crypto` (its own tests).
10. **Vector P1 of `formats-notes.md` 7.6 cannot hold as written.** V2's sealed part has a length that leaves a
    remainder of 3 after division by four. With `==` appended the remainder is 1, and basics 6.4 then adds three `=`,
    which 6.2 refuses; so the note does not open and has no replay id. (R4 works because V1's part leaves 2.) The test
    checks P1 with one `=` appended (same replay id as V2) and that `==` is refused. The planner may change P1 to
    "one `=`" or say what 2.10.1 does (the recording job of section 8).
