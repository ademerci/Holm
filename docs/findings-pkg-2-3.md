# Findings of package 2.3 (friends, presence, own computers, blocking, `holm-social`)

Built in `holm-social` (M1): the shared folder `inbox` (`door` of D1 to D4, fork hosts S7, freshness L1, the
receiving class of L2), the shared folder `pacing` (gate G1 to G4 with C8 and G3, token buckets of L2 and L3,
sending pace P1 to P4 with the reserve of P2) and the area `friends` (default face F5, profile hash F3, shortened
key B3/G4, presence O1 to O4, wave limits W1/W2, own devices V3/V4/T5, incoming and own request lists R2 to R4, R8,
T1/T2, shown invite code C1, proof timing C7, same names R4). Tests: `crates/holm-social/tests/friends.rs`, fake clock.

1. **The event handler is not built.** Almost every step of `friends.md` is a reaction to facts, timers, jobs and
   disk answers of `events-and-effects.md` (`NoteToDoor`, `PostAnswer`, `Friends::Timer`, `Data::Loaded`, `ViewUpdate`,
   cards). None of those types exist in `holm-core` or `holm-view` yet (`holm-core/src/friends` is a stub), and
   `holm-social` may not name `holm-core`. Not built therefore: identity I1 to I3, codes C2 to C6, C9, C10, requests
   R1, R5 to R7, R9, R10, D5 tickets, O2 schedules, O5 to O7, F1, F2, F4, F6, V1, V2, V5, V6, B1 to B5 as actions,
   S1 to S6, S8, N1 to N4, K1, and state tables T3, T6 as machines. The planner should give them to a package that
   owns the core `friends` area (or the core types first).
2. **Tests that need the reference side** (2.10.1 on a local relay, `architecture.md` 10.1) or the core are not run:
   FRD-001 to FRD-011, FRD-014 to FRD-016, FRD-018, FRD-020 to FRD-024, FRD-027, FRD-029 to FRD-032. Covered here:
   FRD-012 (door order, 25 strangers), FRD-013/T4, FRD-017, FRD-019/T5, FRD-025 (stranger flood), FRD-026,
   FRD-028, CRY-022 to CRY-024, P2 to P5 numbers, C1, C7, R2 to R4, R8.
3. **`holm-wire` re-exports `KeyText` and `sha256`** of `holm-crypto` (one line in `holm-wire/src/lib.rs`), so that
   `holm-social` reaches SHA-256 (F3, B3, G4) through `holm-wire` as `crates.md` conflict 2 allows. Package 2.1's
   crate; the planner may want a note in `waves.md`.
4. **`default_face` is in `holm-social`, not `holm-base`.** F5 and `view-models.md` D3.1 place it (and the F1
   cleaning) in `holm-base`, which 2.3 does not own. Moving it is a cut and paste; `holm-ui` needs it there.
5. **Chat's gate classes** (`msg`, `group`, `small`, `list`, CHT-007) are not in `pacing`: their numbers are
   `chat.md`'s (package 2.4). `door` passes chat and group kinds as class `Free` for now; 2.4 must add its rows.
6. **The badge table F6** (six keys copied from 2.10.1 by the reference-data job of `ci.md`) is not in `docs/`, so
   F6 and its test are not built.
7. **Wrong-proof limits (C8) never bind before the stranger bucket** (3, one per 200 s, plus 15 a minute in all):
   5 per sender in 10 min is at most reached, never passed, while the stranger token is also needed. Built as
   written; the planner may want to know the rule is only a second fence.
8. **G2 line for `msg`/`group`/`small`/`list`** belongs to chat's classes (item 5); only the `card` order waits here.
   The 300 bound counts both orders as G2 says.
9. **The unused `holm-data` edge** of `holm-social` (E1) gives a cargo warning; it stays, since removing it would be
   a `missing edge` of the table.

## Round 4: the core handler

Built in `holm-core/src/friends` (tests in `friends/tests.rs`, fake clock, 20 tests): the door with its tickets
(D1 to D5: `NoteDone` only after `Written` when a write was caused, `NoteDropped` for strangers, `NoteHeld` in a gate
line and for the first 300 notes while `Settings` is not loaded, run again on `Loaded`), `GateRelease`, D4 routing
(`NoteForArea` to chat, Beam, calls), R3, R4 (listing, card, same-name warning, untrusted server, repair from a
friend), R5 (answer only on `Posted`, T2 `Answering`, late answer after withdrawal does nothing), R6 both sides (friend
made by the "yes" undone without `FriendRemoved`), R8, R10 (offer, *Add back* without a note, handled after the
write), B1 (question, `removed`, "Couldn't notify" dialog, received `removed`), B2 to B4 (question, nothing sent,
own key refused, gate cleared on unblock), F4, O1, O3, O4 (`here` every 10 s, `PresenceEnd`, `SendFailed`), W1, W2,
V2 to V4, G3 input (`OfferDeclined`).

10. **Outgoing facts are effects of the area for now.** `FriendHeard`, `FriendOnline`, `FriendRemoved`, `FriendBlocked`,
    `RequestsWaiting`, `DeviceGone`, `NoteForArea` and the ticket answers are `friends::Effect` variants, and the
    facts it hears (`ChatHeard`, `SendFailed`, `OfferDeclined`, `NotchCanShow`, ...) are `friends::Event` variants, because
    `facts::Fact` holds none of them yet and the relay, chat, Beam and calls areas that raise or hear them are stubs.
    When those areas land, the planner should move them into `Fact` (one edit per name, no logic change).
11. **Still not built** (no types for them yet in the core or the needed jobs): identity I1 to I3, codes C2 to C6, C9,
    C10, sending a request R1 and the 25 s result, "added you" sending R9, profile F1 to F3, F5 view, F6 (item 6), V1,
    V5, V6, O2, O5 to O7, S1 to S8 as behaviour of this area, K1, N1 buttons (`CardAnswered`) and N3, N4, the views
    (`FriendsView`), and sending pace P1 to P5 in the handler (the pacer is the relay area's).
12. **`SendNote` carries kind, receiver, `R` and `A` only.** The relay area builds the note (`relay.md` P1); class and
    `base` are for it to add, since `relay.md`'s `Pacer` does not exist yet.
13. **Tests not written** (need the items of 11 or the reference side): FRD-001 to FRD-004, FRD-007 to FRD-011, FRD-014
    to FRD-016, FRD-018, FRD-020, FRD-021, FRD-024, FRD-026 to FRD-031 as end to end; CRY-023 at the handler level
    rests on the gate tests of round 3.

## Round 5: codes typed and the long code

Built: C9 writing (`holm-wire` `code::write`, 6.2, vector F1 and the name rules), C5 in `holm-social`
(`friends::typed`: long code first, refused server, own long or invite code, blocked, friend, else long or invite,
with the 2.10.1 lines and `can_add`), C3 texts (`invite_message`, `Copied`, `FEEDBACK_SECS`), and in the core
handler `Intent::AddCode` with R1 (entry saved before the note, same id for the same person, entry made by the try
removed on a failed post, `Posting` to `Sent`) and C10 (25 s `RequestTimeout` from `Posted`; a "yes" or "no" within
it stands under the field, not as a line). `SendNote` carries the other's card (`card`) for a receiver who is not a
friend. Tests: `friend_code_written_f1` (holm-wire), `typed_codes_in_the_order_of_c5` (holm-social), three handler
tests in `holm-core/src/friends/tests.rs`.

14. **6.4 `check_server` lives in `holm-net`**, not in `holm-base` as `formats-identity.md` 6.4 places it, and the core
    has no `holm-net` edge. The handler checks a typed card's server with S2's `trusted` (stricter: a valid but
    untrusted server reads "That code isn't valid."). Moving `check_server` to `holm-base` fixes it (a `shortcut:`
    comment marks the place).
15. **`FriendInvites` is not in the core's `Book`**, so a typed own invite code is not yet recognised in the handler
    (the pure `typed` takes the list); C1, C2, C4, C6, C7 in the handler wait for it and for `crypto.md` F jobs.
16. **Failed request post:** the *Reasons* words (after S8) are not built; the field reads one general line
    "Couldn't send the request to {name}. Check your connection and try again." (*text wanted*).
17. **Still not built:** identity I1 to I3, codes C1, C2, C4, C6, C3 as clipboard effects and the `FeedbackBack`
    timer, B4 question for a typed blocked long code, R9, F1 to F3, F5 view, F6, V1, V5, V6, O2, O5 to O7, S1 to S8,
    K1, N1, N3, N4, `FriendsView`, P1 to P5 in the handler, and FRD-001 to FRD-003, FRD-007 to FRD-011, FRD-014 to
    FRD-016, FRD-018, FRD-020, FRD-021, FRD-024, FRD-026 to FRD-031 end to end.

## Round 5

Built: B4's question for a typed long code of a blocked key ("{name} is blocked. Unblock and send a request?",
*text wanted*): nothing is sent before *Unblock*; *Unblock* removes the block, clears the gate and sends the request
(test `blocked_long_code_asks_before_sending`). Still not built, as item 11: identity I1 to I3, invite codes C1 to C4,
C6, R9, F1 to F3, F5, F6, V1, V5, V6, O2, O5 to O7, S1 to S8, K1, N1, N3, N4, `FriendsView`, P1 to P5 in the handler,
and the FRD tests that need them. This round was too short for the rest; the planner should split it into
smaller packages (identity and codes; servers S1 to S8; pace P1 to P5; views and cards).

## Round 6

Built: V5 `copies_wanted(signed_in)` on the core `State` (true when signed in to an account or an own computer was
heard from in this run; test `copies_wanted_after_sign_in_or_an_own_computer_v5`). V1 is not built: the core has no
random source yet, so `DeviceId` must come from a job. Everything else of item 17 stays open; this package is too large
for one builder round and should be split as round 5 says.

## Round 7: identity and codes (part 1 of 3)

Built in `holm-core/src/friends/codes.rs`: identity I1 to I3 with the state table of `crypto.md` A (needs only from
user intents, `MakeIdentity` job, `SaveIdentity` order, `Loaded` only after `Written`, the waiting action goes on,
failure leaves `Absent` and shows W3; `Unopenable` shows the choice page with the cause, only *Try again* for
`KeyFileRefused`/`SettingsUnreadable`, *Make a new identity…* asks once more, message once per cause, retries 1, 5,
30 s then every 5 min, `Resumed`), C1 to C4 (code shown with more than 1 hour left, made in a job and saved only after
`Posted`, short `Later` reposted, refusal "No code yet", Beam off, copy feedback back 3 s after the last copy, renew
revokes only after the new code is posted, `InviteRenew` in the last hour), C6 (derive, `FetchCards`, once more after
2 s, `Later` within 25 s, open cards, own/blocked/friend, request with `X` and `by_invite`, C6 result texts), C9 copy.
Tests: eight in `friends/tests.rs` (FRD-001 to FRD-003, C2, C6, C9).

16. **Not built here:** the write permit of `first-start.md` (A.3 waits for `PermitChanged(Open)`), `Replacing(account)`
    and `TakeIdentity` (V6, later part), another key found by a re-read while `Loaded` (A.7 step 3), `InboxMove.HideInvites`
    (S5) in C1, the status number of *Reasons* (post answers carry none), *Cancel* of N4, C7/C8 matching against the
    revoked list (the list is kept in memory for it). `Posted::Later` now carries the relay's `at` (C2 needs it).

## Round 8: profile, "added you", device id, merge, asking (part 2 of 3)

Built in `holm-core/src/friends/share.rs` (tests in `friends/tests.rs`: eight new, FRD-010, FRD-013 to FRD-016,
FRD-031 parts) and `holm-social` (`clean_profile` F1, `Badge`/`badge` F6, `Doing`/`activity` O6, `Presence::last`
and `next_ask`): F1 (clean and cut, empty name sends the account name), F2 in the handler (job `ShrinkPicture`,
candidate numbers from 1, `Use(n)` only for the last candidate, dropped on `HubClosed`, size and unreadable texts),
F3 (`Owed` `profile` checked at load, identity `Loaded`, `ApplyProfile`, a friend added or sending their profile;
the note made from the current profile when it goes; `ProfileSent` only on `Posted`; a picture over 1500 bytes is
not sent), R9 (`Owed` `inbox-move` → `added`; the relay area fills `C`), V1 (`DeviceId` from the call's seed before
the first note to an own computer, saved), V6 (`FriendsMerged`: identity taken clears incoming and fetches 7 days,
added entries checked by key and inbox name, `tell` owes `inbox-move`, removed without `FriendRemoved`,
`FriendsChanged`, quiet `FriendsCount`), O2 (share view first 8, `WantsToKnow` with the 15 min / hourly schedule,
relay reconnect, `AskFriend`, `TellWaiting`, `OwedAsk` every 6 min, once-a-minute held asks sent later,
`after_run`, `DevicesWanted`, only with Beam on and the identity `Loaded`), O5 (10 per 30 s above 20), O6 (first that
applies, `Z` kept, all null with sharing off), O7 (ask at open, online again 90 s after, offline in rounds,
`ActiveView` every minute, unknown `Y` shown as just online, closing cancels).

18. **P3 pacing is simplified:** owed items go when the friend is heard (or at once when online), one in flight per
    item. The paced queue of P1 to P5 stays open (part 3).
19. **F6's table is empty** (`BADGES`, `shortcut:` comment): the six keys are still not in `docs/` (item 6). The
    "all keys valid" test runs over the table and passes vacuously until they land.
20. **O6 `{time}`** is written `m:ss` or `h:mm:ss`; `friends.md` gives no format (*text wanted*). The picture texts
    for "nothing fits" are *text wanted* too.
21. **Not built here:** OwnCard, `KeptChanged`, `ProfilePictureSaved`, the colour click-back (view), shrinking an old
    picture over 1500 bytes before sending (it is left out instead), V2 hello on relay connect and `DeviceHello`
    repeat, S1 to S8, K1, N1, N3, N4, P1 to P5.

## Round 9: servers, start tidying, pace, cards, view (part 3 of 3)

Built in `holm-core/src/friends/route.rs` and `cards.rs` (tests in `friends/tests.rs`: ten new, FRD-007, FRD-009
to FRD-011, FRD-026, FRD-027, FRD-029, FRD-030, FRD-031 parts, FRD-032 parts), and `holm-view/src/friends.rs`:
S1/S2/S6/S7 as `route()` (relay, own server, ntfy.sh only with `AllowLegacyNtfy`, `wnf-` check gives `NewCode`, fork
and other servers refused), S4 `own_server` (the relay's or ntfy.sh's host counts as not set), S6 `ntfy_again`, S8
`card_server`; K1 `tidy` (after `PermitOpen` and `Loaded`: double entries in both key spellings, own card, blocked
keys canonical and once, unsafe `FriendsServer` cleared with `FriendsRelay` true, invalid keys kept); S5 once after
K1 and the identity `Loaded` (`inbox-move` owed to all or to cards without server, `FriendsRelay` only after
`Written`); P1 in one place (`out`: classes of L3, answers, `removed` never held, a withdrawal takes a stranger token,
held `ping`/`here` thrown away, the rest posted at `at` by `TimerKey::Paced`); P3 (2 `card` notes to a friend not
heard, 7 days lapse, `Pacer::heard` before clearing); P4 "no" into the pace; P5 (`waiting` 6 h / 4 per 24 h from
`Unheard` in the Book, `talk` after four unheard); N1 (silenced request card asked again on `NotchCanShow(true)`,
buttons by number); N3 (invite code with `HOLM`, else long code; own, friend, blocked and the last offered skipped;
only while the notch can show); N4 (*Cancel* drops the attempt first; a posted request is withdrawn, one still
posting is withdrawn on `Posted`); `FriendsView` with `add` (state, busy, offers, incoming with R4 warning, sent) and
`blocked`.

22. **S1/S2 are not enforced in this area:** the relay area builds and routes notes (`relay.md` P1) and must call
    `friends::route` for the receiver; friends made by *Accept* carry no inbox in the Book yet (`InRequest` has none).
    The "{name} must send you a new code." line is for the relay area to show on `Route::NewCode`.
23. **`safe_server` keeps only HTTPS and S7** of 6.4 (item 14: `check_server` is in `holm-net`); a `shortcut:` marks it.
24. **P4 times are in memory only** (`holm3.json` last 24 h not written), and "Sending in {n} s" is the transfer area's.
25. **N3/N4 results** come as the field's `Typed` lines, not as the same card `id` (5 s result card); the 50 s
    re-ask of "Asking…" and the 2 min wait are not built. `HideInvites` (S5, C1) is not kept.
26. **`FriendsView` members not built:** `active` (the `ActiveView` effect stands in), `profile`, `identity` (the
    `IdentityPage` effect), `question` (the `Question` effect), and the code fields of `add` (the `CodeView` effect).
27. **Tests not written:** the 2.10.1 reference-side rows (FRD-003, FRD-008, FRD-010 both directions, FRD-031 with
    2.10.1) and quiet hours of FRD-029 (the notch cards' rule).

## Round 10: card results, re-ask and 2 min wait

Built (test `asking_card_again_every_50_s_then_result_on_the_same_card_n1_n3`): while an N3 card waits, every
result meant for the code field ends the card as `CardResult` on the same `id` (no buttons, 5 s), "Asking…" /
"Adding your friend…" is asked again every 50 s (`TimerKey::CardAgain`) until the card ends, and a request sent
from a card waits 2 min instead of C10's 25 s. Item 25 is closed except `HideInvites`.

28. **Still open, and not closable by this package alone** (for the planner):
    - S1/S2 enforcement (item 22) needs the relay area's note builder (`relay.md` P1), package of the relay.
    - `check_server` (items 14, 23) needs moving to `holm-base`, which 2.3 does not own.
    - P4 on disk (item 24) needs `holm3.json`'s owner to give the 24 h field a place.
    - F6 (items 6, 19): the six badge keys are still not in `docs/` (the "gap goes back to the planner" rule).
    - The 2.10.1 reference-side rows FRD-003, FRD-008, FRD-010, FRD-031 need the local 2.10.1 relay harness
      of `architecture.md` 10.1, which no package has built yet.
    - Quiet hours of FRD-029 are `notch-cards.md`'s gate; this area asks for every friend card without a quiet
      check, so the test belongs to the notch-cards package once it exists.
    - `FriendsView` members `active`, `profile`, `identity`, `question` and the code fields (item 26) still go
      out as effects; `holm-view`'s page types for them are not defined in `view-models.md` detail enough to fill.

## Round 11: HideInvites

`InboxMove.HideInvites` (S5, C1) is kept: the Book has `hide_invites` (`InboxMove.At` when set), S5 sets it when
`FriendsRelay` is false, and C1 passes it to `shown_code`, so a code from before the move is honoured but not shown.
No store glue reads or writes `InboxMove` yet (the flag neither); it must carry `hide_invites` too. Open: item 26 (`FriendsView` members as view members
instead of effects) and the blocked items of round 10, item 28.

## Round 12: FriendsView members (item 26)

`FriendsView` now has `active`, `profile`, `identity`, `question` and the code fields of `add` (`code`, `under_code`,
`expires`, `copy_on`, `renew`, `result`, `taken`), built by `view(s, now, Pages)` from what the area last showed
(tests `friends_view_carries_question_identity_profile_and_active_members`, `since_follows_hub_027`). The effects
stay as before. Item 26 is closed; left as gaps:

29. **`under_code` holds only a note;** the expiry line of C2 is left to the view from `expires` (it needs the local
    time zone), so that one text is not finished in the core.
30. **`Face.picture`, `FriendRow.badge` and `achievements` are not members:** no `PixelsId` type exists yet and
    F6's badge table is empty (item 19); achievement counts are not received by this area.
31. **Button words** "Make new" (I3), "Not ready, trying again…" and the empty title on "Refreshes every few
    minutes." are *text wanted*; the Active-now strip label of an unknown kind never shows (filtered out in O7).
32. **Review fix:** `AddState::NoIdentity` now carries `{ line, try_again }` as *Views* says, taken from the identity
    page (`line: None` before one shows).
