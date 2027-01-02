# Findings of package 2.4 (chat engine, `holm-social`)

Built, with tests in `crates/holm-social/tests/chat.rs` (fake clock, 24 tests):

- `holm-wire::chat`: cleaning and splitting of O1 steps 2 to 4 (clusters, 1500 bytes, 41st line break, the blank
  rule, one long cluster cut at 500 UTF-16 units), `parts` for "{n} messages", GIF links of F1 / `formats-neighbours.md`
  8.1 (received and typed, GIPHY page to picture link).
- `holm-data::chats`: the JSON of `chats.json` (`formats-files.md` 6.2, 6.3 items 3 to 5, 5.9): states by name in any
  case and as numbers 0 to 3, a message that cannot be understood left out and counted, a wrong type outside a message
  refuses the file, `null` lists, 64 groups, 500 left groups, 300 messages, canonical member keys; writing with the
  default encoder, nulls written, the four names only.
- `holm-social::chat`: `book` (B2 placing, 300 limit sparing `Held`/`Posting`, same-second order, unread, "99+",
  the 250 waiting limit), `outbox` (entry state table: turn, `Posted`, late `Posted`, `Later` with token back,
  `PostFailed`/timer per kind, two tries for edits and reactions, retry times of automatic kinds, click, cancel, not
  needed, own copies' 7 days from `since`, restart, cut off; O3 order per receiver and class, one post per receiver,
  edit or reaction behind its message, first list before group messages; the group rule and the file state),
  `pace` (*Recipient pace*: four classes, caps, 7-day rule, heard, own copies, restore from `Unheard`), `groups`
  (I7 rules 1 to 6, `Gone`, 16 accepted, 100 jump, 64 groups line, G4 offer, G5 leave), `inbox` (I4 time and sign of
  life, I3 edit owner), `reactions` (P4 quick reactions, picker, toggle).
- `pacing`: chat's receiving rows (`msg` 10 then 1/3 s, `group` 12 then 1/2 s, `small` 15 then 1/2 s; lists `Free`),
  delayed in order per class in the sender's line, as finding 5 of package 2.3 asked. `door` now uses them.

Round 2, the core handler (`crates/holm-core/src/chat/`: `mod.rs`, `view.rs`, `gifs.rs`, 55 event-list tests in
`tests.rs`, fake clock, fake disk, fake relay):

- Book: B1 (load states `Busy`, `Bad`, `Waiting`, set-aside at `PermitOpen`, the side list of 500 held and
  replayed at `Loaded` without cards, `Sending` read as `Failed`, the "one message couldn't be read" line once,
  the Outbox rebuilt from `Waiting` and `Owed`, a stop inside G5 finished, `chat-delete` carried out), B2, B3
  (0.75 s / 1 s save timer, at once after send, retry, leave, remove and `Ending`; `SaveTogether` for G1, G4,
  G5; tickets `Done` after `Written(Chats)`), B5 (the new-identity line, box off), B6 (remove, block, being
  removed, `Former`, *Delete chat…*, blocked senders hidden in the view).
- Outbox: O1 to O8 (waiting for the disk before a message post, the server check and "must send you a new
  code", the 7-day rule with a fresh 1:1 id, `Later`, the 30 s timer and a late `Posted`, cut off, the pieces of
  one text failing together, `WantsToKnow` with `waiting` true/false and `after_run`, retry and cancel, edits and
  reactions with two tries, own copies as echoes once the message is taken, group messages with the `first:`
  rule, `Partly`, and the "taken" `Waiting` entry). `Unheard` is read and written as chat's part of `holm3.json`
  (the `Holm3` struct the disk hands over and takes back, like `friends::Book`).
- Groups G1 to G5 with the CHT-012 colour rule of `docs/features/chat.md` (`group_colour`); Inbox I3 to I9
  (kinds, strangers dropped, lists put together with 4 / 32 unfinished, 10 minutes, held group messages 64 /
  10 minutes, every ticket ends in one `Done` or `Drop`).
- Gifs F1, F2, F4, F6 (store first, `ClickToLoad`, fetch, decode verdict, write to the store with a key,
  window close frees, 24 in memory, search with 400 ms, key refused, offline line, built-in key not tried after
  a refusal); Page P1 to P5 (list, search, known, open at 80 / +160, box lines, parts, edit line, header lines,
  members panel, bubble lines, reactions with names, cards, *Reply*, picture, reaction button and "Reacted",
  refused card line, `CaughtUp` card, reaction pop-out, `ChatAdded`, clipboard busy line).

## Gaps

1. **Wiring to the other areas.** The handler's inputs and outputs are its own `Event` and `Effect` variants
   (as `friends` does); the facts of `friends.md`, `relay.md`, `hub.md` and `notch-cards.md` are not yet routed
   between areas (2.3 finding 10). `NoteForArea` carries only the ticket today; chat's `Event::Note` needs the
   opened body too.
2. **Not built here:** F3 (the walk and decode) and the plain-file sealing of F4 run in jobs the core only
   orders (`Decode`); `CheckGif`, `NextPlainGif`, `SealGif`, `DeleteGif` are not ordered yet. F5 (frame timers)
   and the GIF previews of the picker belong to the UI side. P3's safety number (`crypto.md` F14 job), P6's
   `PickFiles` and P7 are other areas'. *Read again* after another program wrote the file (B3, X39) is not
   built. The side list's 1:1 messages are not shown before the replay (B3 second paragraph).
3. **Shortcuts in code:** the 24 pictures in memory drop the one shown longest ago even if visible (the view
   does not report visibility yet); a group member who is not a friend counts as on a trusted server; a member's
   server in a received list must start with `https://`, the rest is the dialler's check; note ids come from the
   call's seed and a counter (no secret needed); the note's `J` is left for the relay area to add when sealing.
4. **Tests still missing:** CHT-013 against recorded 2.10.1 receiver rules, CHT-023 vectors (job side),
   CHT-031 (safety number), CHT-032 to CHT-035, CHT-041 with 2.10.1 in CI, CHT-011 with two cores.
5. **Heard while capped:** settled (`findings-answers.md`, *Package 2.4, round 2*, item 5): the meant pace, the
   300 s wait stays.
6. **Long cluster:** settled (same section, item 6): accepted as built, the test stays.
7. **Crossing crates:** the note is now in `docs/waves.md` (*Notes: a package that touches another package's
   crate*).

Round 3:

- Routing: chat now hears the shared fact `PermitOpen` (architecture 2.6), the same as its own `Event::PermitOpen`.
  The facts of `friends.md` and `relay.md` (notes, `Posted`, `FriendsChanged`, `FriendHeard`) still come as chat's own
  events: those areas raise no facts yet, so gap 1 stays for them.
- GIF job orders (F4, old plain files): `NextPlainGif`, `CheckGif`, `SealGif`, `DeleteGif` are ordered once the permit is
  open and the key is there (a friends snapshot), one file after the other, once per run; an answer with a stale op is
  ignored. Tests: `old_plain_gifs_are_checked_then_sealed_or_deleted_one_after_the_other`,
  `without_the_key_no_plain_gif_is_sealed`. The walk itself (`CheckGif`, `Decode`) is the job side, not built here.
- CHT-011 "two cores with one identity; B off while A writes 50": `two_cores_with_one_identity_b_off_while_a_writes_fifty`
  (two `State`s; A's 50 own copies fed to B in order: all mine, `Sent`, same ids, no unread).

Gaps of round 3:

8. **Stuck message: settled by reviewer 1, not a bug.** At one message every 3 s the 5 s `msg` refill (3 s plus
   the 2 s reserve) falls behind, so a backlog is still waiting when the loop ends. Ben is not heard after the loop,
   so those posts raise `unheard` to the cap of 10 and the rest wait for Ben, as O3/O4 say (no `Pace` timer while
   capped, a `WantsToKnow { waiting: true }` is emitted). The CHT-011 test now runs at 3 s, checks that ask, hears
   Ben and then sees all 50 sent.
9. **Still not built:** CHT-013 against recorded 2.10.1 receiver rules and CHT-041 read by 2.10.1 code in CI (both need
   recordings of old Holm, which the docs do not hold; not made from old code), CHT-031 (the safety number job, `crypto.md` F14), CHT-032 to CHT-035 (`transfer.md`'s `PickFiles` and
   *Send later*), CHT-011 "waits 8 days, then the own copy is sent".
10. **CHT-023 walk built:** `holm_wire::chat::gif_walk` (`formats-neighbours.md` 8.2) with GF1 to GF6, 60 pictures of
    1024 × 1024 on a 0 × 0 canvas (38 kept), a cut second picture and a non-`GIF8` file (`holm-wire/tests/gif_walk.rs`).
    Not yet called by the `Decode`/`CheckGif` job, which no crate answers yet.

Round 4:

- **F3/F4 wired to the walk:** `holm_core::chat::job` answers `Decode` and `CheckGif` with `holm_wire::chat::gif_walk`
  (`GifDecoded`/`GifChecked`, `ok` false when the walk refuses). Tests: `the_decode_and_check_jobs_answer_with_the_walk`,
  `a_plain_gif_answered_by_the_job_is_sealed_and_a_bad_one_deleted`.
- **CHT-031:** the open chat's view carries `safety` (F14 of `holm-crypto`, re-exported by `holm-data::chats`, as
  crates.md rule 2 asks), `can_verify` (1:1 with a friend) and *Copy* (`Intent::CopySafetyNumber`). The group number is
  taken over the member list with myself, the same in any order. Test:
  `the_safety_number_is_the_same_on_both_sides_and_for_a_group_in_any_order`.
- **CHT-032:** `Intent::PickFiles` gives `Effect::PickFiles(friend)` (`transfer.md`'s `PickFiles { to }`), nothing in a
  group (`files` false in the view), "Turn on Beam to send files", and "Wait until the current task finishes" while
  Beam's fact `Busy(true)` stands (`Event::BeamBusy`). Test: `the_plus_asks_beam_for_files_and_not_in_a_group`.
- **CHT-033:** `chats_opens_the_page_at_the_wanted_conversation` (`OpenWindow` then `PageShown`).
- **CHT-011, 8 days:** `a_message_that_waits_eight_days_still_gets_its_own_copy`.

Gaps of round 4:

11. **Still not built:** CHT-013 against recorded 2.10.1 receiver rules and CHT-041 read by 2.10.1 code in CI, and
    CHT-031 "same digits as recorded 2.10.1" beyond the Y vectors of `holm-crypto`: they need recordings of old Holm,
    which the docs do not hold (and the rules forbid taking them from old code). A planner must supply recordings.
12. **CHT-034/CHT-035:** chat shows nothing of *Send later* (P7); the queue and its lines are `transfer.md`'s and are
    tested there. *Mark verified* (the green lock and its date) is `friends.md`'s state; chat only offers it.
13. **Routing:** `BeamBusy` and `PickFiles` are chat's own event and effect until the core routes Beam's `Busy` fact and
    Beam's intent (gap 1). `Decode` answers only the walk's verdict; the pixel decoder of F3 (16 MB, 440 px) is open.
