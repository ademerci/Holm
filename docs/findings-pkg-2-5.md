# Findings of package 2.5 (Beam: nearby, transit relay, send later)

Builder, 2027-01-01. Branch `feature/rust-pkg-2-5`. Sources: `transfer.md`, `formats-transfer.md`, `formats-channel.md`.

## Built

| Part | Where | Tests |
| --- | --- | --- |
| Nearby packet, table, answer limits, broadcast targets (transfer 2.2 to 2.4) | `holm-wire` `transfer` | N1 to N23 (`tests/transfer.rs`) |
| Safe name, text name, free name with the Linux 255-byte rule (transfer 3) | `holm-wire` `transfer` | F1 to F22, T1 to T4, U1, U2, L1 to L3 |
| Messages, Offer writing and reading, Answer (transfer 4) | `holm-wire` `transfer` | M1 to M6, R1 to R16, accepted edges, writing limits |
| `SendQueue` reading and writing, `Later` folder rules (transfer 5) | `holm-wire` `transfer` | W1 to W10, 5.4 |
| Greeting and its answer (channel 5.1 step 3, 5.2) | `holm-wire` `transfer`, `holm-net` `beam::meet` | G1 to G8 |
| Session conversation, both roles: helper files, free names by hard link, nothing of a failed batch stays, text in memory, R.9 clean-up | `holm-net` `beam` | two Sessions through a loopback test relay (`tests/beam.rs`): accept with identical bytes, decline, file ending early, growing file, text, wrong messages, R9 |

The channel, the nearby key exchange and the Beam code were already in `holm-crypto`; `holm-wire::transfer`
re-exports them (channel 2).

## Not built (left for a follow-up package)

- The Desk (`holm-social` area `beam`): slot, share view, question, cards, automatic noes, missed lines, repeats,
  `used` secrets, the waiting-send state machine (L.1 to L.10) and every card text. None of the event-list tests of
  *Tests* that need the Desk exist yet.
- The meeter's wait loop (retry every 3 s, waits per path, `Nudge`, `NobodyCame { reached_relay }`, M.7 receiver retry)
  and its use of `Dialler::dial(Transit | OwnTransit)`; `meet` is one try over a given stream.
- The nearby threads (UDP socket, TCP listener with the gate of 2.6, key exchange within 8 s / 20 s), the Packer (ZIP,
  dangerous-file check, beamed text file), the phone link (H), and the switch (O).
- Progress events, the 30 s / 10 s timeouts (left to the caller's socket timeouts), `Partial` in `holm3.json`.

## Gaps and questions for the planner

1. **Lone surrogate in an offered name.** transfer 3.1 step 2 turns a lone surrogate into `_`, but the strict reader of
   `formats-basics.md` 5 refuses a text with a lone-surrogate escape, so `read_offer` refuses such an Offer (closed
   without an Answer). Which wins?
2. **Answer window of nearby (2.4 step 9).** "A query that gets no answer counts for neither limit": built so that every
   `query` may start a new 1 s window, but only answered ones count. Please confirm.
3. **Times in `SendQueue`.** 5.1 says UTC times written ending in `Z`; a stored text without a zone is read as a
   `DateTime` without zone by `formats-basics.md` 4. Built: written as the stored clock ticks with `Z`. Please confirm
   that a zoneless value read from 2.10.1 is never written back shifted.
4. **Helper file name cut (R.6).** "the name part is cut at a character boundary so the whole is at most 255 bytes":
   built on both systems, not only Linux.
5. **Zone mark of the renamed file.** R.6 writes `:Zone.Identifier` on the helper at creation; a hard link shares the
   stream, a rename keeps it. Not tested on a drive without streams.
