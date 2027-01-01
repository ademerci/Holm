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

| Send later: the waiting list and state table *Waiting send* (L.1 to L.10), asking and notes, 30 s spacing, `here` answers (L.9) | `holm-social` `beam::Later`, `answer_here` | every cell as an event list on fake time with a restart through `write_queue`/`read_queue` between steps (`tests/beam.rs`) |
| Meeter wait loop (M.4 to M.6, M.10): 3 s retries, `Nudge` cuts the pause, `NobodyCame { reached_relay }`, used secret dials nothing, refused address not retried | `holm-net` `beam::meet_within` | loopback: dropped first connection then met, closed port, unpaired relay, used secret, refused address, nudges |

## Not built (left for a follow-up package)

- The rest of the Desk: slot, share view, question, cards, automatic noes, missed lines, repeats, the `used` set
  itself (`meet_within` only takes its answer), and the card texts of L.5/L.6 beyond the row lines. Event-list tests
  for the Slot and Share view tables do not exist yet.
- Meeter: M.7 (receiver's 10 s first-message retry), a `Nudge` during an open try (it only cuts the pause; shutting the
  open connection needs the dialler's `closer`), and the wiring of `Dialler::dial(Transit | OwnTransit)` as `connect`.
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

6. **Expiry check while a try runs (L.7 / table).** Built as the table says: 7 days passing during *Running* removes the
   entry when the try ends, whatever its result (also after *Sent*, where it is removed anyway).
7. **`AskedUtc` missing.** An entry without `AskedUtc` is pinged 15 minutes after the oldest `QueuedUtc`. L.2 always
   writes both, so only hand-edited or 2.10.1 data meets this.
