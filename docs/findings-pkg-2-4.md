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

## Gaps

1. **The core handler is not built.** `holm-core/src/chat` is still the empty stub: no `Chat::*` intents, timers,
   `Disk`/`Relay` effects, views, cards or pop-outs exist, and the facts chat hears (`NoteForArea`, `FriendsChanged`,
   `FriendHeard`, `RelayState`, `HubWindow`, ...) are still `friends::Effect` variants (2.3 finding 10). So B1 (load
   states, side list, replay), B3 (save timing, `SaveTogether`, read again and merge), B5, B6, O1 as a whole, O2's
   wait for the disk and 7-day new id, O4's `WantsToKnow`, O7 building echoes, I5 to I9 tickets, all of Gifs (F2 to F6:
   fetch, walk, decode, store, play, search) and all of Page (P1 to P7) are not built. The pure parts above are what
   that handler calls. The planner should give the handler its own package (or a second round of 2.4) once the
   `Fact` move of 2.3 finding 10 is done.
2. **Tests not written** (they need item 1, the reference side or a real system): CHT-005 line 2, CHT-006 "8 days
   later", CHT-009 locked file and two damaged files, CHT-011, CHT-012 colour rule, CHT-013 against recorded 2.10.1
   rules, CHT-017, CHT-020 "contact nothing", CHT-021 to CHT-035, CHT-038 to CHT-041 with 2.10.1 in CI, and the event
   list rows (tickets, cards, `CaughtUp`, `waiting: true` asks).
3. **The CHT-012 colour rule** is named in `docs/features/chat.md` (P2F-001) but its formula is not in `chat.md`;
   not built.
4. **`Unheard` in `holm3.json`** has no reader or writer in `holm-data` yet (`storage.md`'s part); `pace::Stored` is
   the in-memory form it would carry.
5. **Heard while capped.** The table says "tokens = capacity minus `unheard`, then one per refill time". Read with
   `Bucket::set_left` (which restarts the refill clock) the test "burst of 10 to an online friend, a minute later 10
   more: none waits" fails (only 9). Built as "at most capacity minus `unheard` tokens, the refill keeps its
   schedule" (`Bucket::limit`); the planner should confirm.
6. **Splitting a long cluster.** After a cut at 500 units, the rest of the same cluster is split again by the
   ordinary rule, so the last piece may be more than 500 units (up to 1500 bytes). Built so; the test checks it.
7. **Touching other packages' crates:** `holm-wire` (2.1) gets `chat.rs`, `holm-data` (0.5) gets `chats.rs`, as
   `chat.md` *Where the code lives* asks; `pacing` and `inbox` (2.3) get chat's classes. Needs the note in `waves.md`.
