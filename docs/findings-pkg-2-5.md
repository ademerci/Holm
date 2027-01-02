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
| Slot (state table *Slot*, BEA-013) | `holm-social` `beam::slot` | every cell as an event list, both roles, n/a cells dropped and counted late (`tests/slot.rs`) |
| Share view (D.1 to D.7, state table *Share view*): chip order, peer hiding and cap, hint lines, title, "same" rule | `holm-social` `beam::share` | chip order, hint lines, highlight kept when a friend comes online, 250 ms / 900 ms close, Beam off, Closed and Open rows, click mode (`tests/share.rs`) |
| `used` set (M.10, channel 7.5.3) and M.7 receiver's 10 s first-message retry | `holm-net` `beam::Used`, `meet_as_receiver` | loopback: silent partner then a talking one (two tries, full 10 s), past the wait → `NobodyCame { reached_relay: true }`, used secret dials nothing |

| Nearby threads (N.1 to N.7): UDP schedule (`query`, 900 ms, every 30 s), `hello` answers, `Peers` on change, rename (`bye`, new `Id`), `bye` at stop; TCP accept with the gate of 2.6, key exchange and Offer within 20 s, `take`/`drop_conn`/`declined`; the sender's `dial` within 8 s | `holm-net` `nearby` | gate unit test; loopback: schedule, rename, bye, N1 answer and table, Offer with equal check codes, drop closes without Answer, invalid first frame, 60 s pause, 4 silent connections then a real sender after 20 s (`tests/nearby.rs`) |
| Packer (P.1 to P.3, P.6, P.7, R.8): list, folder plan with cleaned and de-duplicated entry names, links skipped, empty folders kept, limits 32 levels / 10,000 files / 10 GiB (exactly allowed), ZIP names, text file, start clean-up, dangerous check. **Writing the ZIP is not built** (finding 13) | `holm-net` `packer` | `tests/packer.rs`: `Trip/a/b.jpg` with a link left out, colliding names, 32 levels, 10,000 files, names, list, text bytes and clean-up, check on `setup.exe`, `README`, renamed program, deleted file, both orders |

| Rest of the Desk, receiving side (R.1 to R.8, A, K, M.6/M.7 as shown): note age and clock, own repeats 45 s, gate with `CallsBusy`, card before `Start`, question with warnings, chime and 60 s, accept guard 600 ms, R.5 Downloads / free space / `Partial` before the yes, saved card after `Ended` and `Checked` in either order, automatic noes and `declines` (2, shared by `TakeDecline`/`ReturnDecline`), missed lines, code offer and code by hand | `holm-social` `beam::desk` | event lists on fake time (`tests/desk.rs`): a met try without an Offer shows nothing and ends "X is gone" (M.7, F12), the Offer after a retry asks once, code `NobodyCame` true/false, K.2/K.3, two noes then a closed LAN connection, missed lines on `NotchCanShow(true)` |
| Sender's side (S.1 to S.9, C.1, state table *Outgoing transfer*): cards, spacing, own repeat, code, LAN with the S.4 fallback to exactly one friend, early relay close and 90 s as nobody came, `06` on cancel after the Offer, shrunk file named, `HM-P01` for messages out of order, achievements | `holm-social` `beam::send` | every phase as event lists on fake time (`tests/send.rs`) |
| Phone link (H) state table and the send link's server; the switch (O); `Partial` entries | `holm-social` `beam::phone`, `beam::switch`; `holm-net` `phone`; `holm-wire` | `tests/phone.rs` over loopback |
| Wiring to the core | `holm-core` area `beam` | the Desk's events in, its outputs as effects, `QuestionEnd` as a core timer, `PermitOpen` fact (unit test through `Ctx`) |

| Core ops (round 2): Sessions and checks as core `OpId`s (a Desk Session and its dangerous check are two ops; `Ended`/`Checked` are last answers), `beam::send::Outgoing` wired (`NewSend`, `Send(op, ..)`, timers `Pace`/`OwnRepeat`/`NoAnswer` per op, op forgotten at *Ended*) | `holm-core` `beam` | `question_timer_runs_through_the_core`, `outgoing_runs_on_core_ops` |
| Meeter M.1 to M.5 (round 2): `transit_connect` dials `Transit`/`OwnTransit` through `Dialler::dial` (deadline, a nudge sets the dial's cancel flag, refused address → not retried); a `Nudge` or cancel during an open try ends it at once (the answer is read in 50 ms steps, because a shut socket does not wake a blocked read on Windows) | `holm-net` `beam` | `nudge_shuts_the_open_try`, `transit_connect_meets_through_the_dialler` (dev dialler on loopback) |
| S.7 write stall (round 2): `WRITE_STALL` 90 s is the connection's write timeout set by `transit_connect`, restarting whenever a byte moves; a stalled write fails the send (`HM-R03`) | `holm-net` `beam` | `a_write_that_moves_nothing_ends_the_send` (the same path with a 0.5 s timeout) |
| Phone receive link (round 2): `Link::open_receive`, page and `app.js` (CSP `script-src 'self'`), `POST ask` (at most 64 KiB, held open until answered, `left()` when the phone closes it), `POST up/<batch>/<index>?name=` (411 without a readable `Content-Length` or with `Transfer-Encoding`, only the length is read, 60 s idle, 403 "Not accepted on the computer", 507), the yes and saving delegated to the caller's `Inbox` | `holm-net` `phone` | `receive_routes`, `receive_page_script_ask_and_upload`, `leaving_the_page_withdraws_the_question`, `oversized_ask_is_refused` |

## Round 3 (planner answers of 2027-01-02 applied)

| Part | Where | Tests |
| --- | --- | --- |
| Finding 11: `Connection::split` (plain only; TLS `Unsupported`), `nearby::lan_dial` through the dialler's `Nearby` row, key exchange as initiator within 8 s | `holm-net` `dialler`, `nearby` | `lan_dial_goes_through_the_dialler` (AirDrop off: refused) |
| Finding 10: `SO_REUSEPORT` on the UDP socket on Linux | `holm-net` `nearby` | Linux only: `port_47811_is_shared_in_both_orders` (another socket with address and port reuse, as 2.10.1's runtime, then Holm, and the other way) |
| Phone receive `Inbox`: `/ask` body read strictly, `Batches` (403/429), free space before the yes (507), one question at a time, `Left`; uploads through `Yes` with names cleaned, helper file created before the yes is taken (a refused upload takes nothing), R.7 naming per file, nothing of a failed upload stays; `Inbox::end` now answers whether the file got its name (else 403) | `holm` `phone_inbox`, `holm-net` `beam::phone_helper`/`phone_keep` | `phone_inbox::tests` (free name beside an own file, other name, over length, used up, failed first upload ends the yes, no, repeat, bad body, 1001 files, 507, left, 429) |
| Finding 1: lone surrogate refused by the strict reader | already so (`read_offer`) | unchanged |
| S.2 / S.7 card texts | as built | unchanged |

## Not built

- **Writing the ZIP (finding 13).** Built and tested on the parked branch `feature/rust-pkg-2-5-zip` (`packer::pack`:
  fastest deflate, times outside 1980 to 2107 become now, a file failing is left out whole, cancel deletes the partial
  ZIP, an existing file is never overwritten), but **`zip` 8.6.0 fails `cargo deny`**: RUSTSEC-2026-0367, -0368, -0369,
  -0429, -0545, -0546, -0547 (patched only from 9.0.0) and -0548 (from 9.0.5). No advisory may be ignored. On crates.io,
  `zeroize` is optional in every `zip` 9.0.0 to 9.4.1 and required with `derive` from 9.4.2. Tried locally: 9.4.1 with
  `deflate` passes `cargo deny` (advisories, bans, licences, sources ok) but its `deflate` feature also pulls `zopfli`
  (and `bumpalo`, `log`, `simd-adler32`), and its writer API differs (the parked tests do not compile unchanged).
  The planner decides: `zip` 9.4.1 (with `deflate-flate2` instead of `deflate`?) in the O1 row, or another way.
- The `Partial` entry of a receive link (H.10, written before the first yes) and the question card itself are the
  Desk's; the `PhoneInbox` takes the folder and token it was opened with and blocks on an `Ask` callback. The worker
  that carries the core's Beam effects to these parts is still not there (`holm` has no workers yet), so
  `phone_inbox` is used only by its tests (`dead_code` allowed outside tests, marked `shortcut:`).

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
8. **Slot cells read as built.** *Free* × Incoming offer "R.2; → Meeting or auto no": a LAN connection R.2 refuses is
   closed (A.1), a relay one gets an automatic no. *Meeting* × Incoming offer "(LAN: closed if slot is a LAN
   receive)": built as only a LAN offer while the slot is a LAN receive is closed. *Deciding* receiver × Wait timer
   and *Completing* × Beam off have no action in the table: dropped as late / the renames finish and `Checked` frees.
9. **Share view "drop beside" in click mode.** The table says Closed with the D.6 text; D.7 says a click beside the
   chips does nothing. Built as D.7 for click mode.
7. **`AskedUtc` missing.** An entry without `AskedUtc` is pinged 15 minutes after the oldest `QueuedUtc`. L.2 always
   writes both, so only hand-edited or 2.10.1 data meets this.

10. **`SO_REUSEPORT` on Linux (2.1).** `socket2` exposes it only with its `all` feature, which `crates.md` O1 does not
    give. Built without it; two programs on 47811 on Linux (open point of formats-transfer 6) need a decision: allow the
    feature, or accept it.
11. **Nearby's sender dial (`LanDial`).** Every TCP connect must go through the dialler (dialler test T1), and its
    `Connection` cannot be split into the channel's reader and writer halves. The LAN meeter waits for a way to split
    (or clone) a plain `Connection`; tests dial by hand.
12. **10 GiB folder limit** is tested only by code reading (a 10 GiB test folder is too big for CI); levels and files
    are tested exactly.
13. **`zip` 9.10 cannot be added.** It depends on `zeroize` with `derive` unconditionally, which pulls a second `syn`
    (cargo deny `bans` fails; `crates.md` O1 row `zeroize` forbids `derive` for that reason). So the Packer plans
    each ZIP (names, limits, left-out count) but does not write it; cancel, progress, entry times and a file failing
    halfway come with the writer. The planner decides: a D1 row for `syn` 2, another `zip` version, or another crate.
