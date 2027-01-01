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
