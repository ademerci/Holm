# Planner answers to the package findings

Settled 2026-12-31 from the design documents. A question not listed here stays open.

## Crate rules (`crates.md`)

- **`zeroize` without `derive`.** The `derive` feature pulls a second `syn`, which D1 does not allow. The row has no
  features; a type implements `Zeroize` and `ZeroizeOnDrop` by hand, calling `zeroize` on each field. `deny.toml` is
  not loosened.
- **0.6 finding 1 (`aws-lc-rs` below `rustls-webpki`).** `crypto.md` and architecture 8.4 pick `aws-lc-rs`; reaching it
  through `rustls-platform-verifier -> rustls-webpki` is that same library. F1 now lists `rustls-webpki` under
  *Allowed below* for the `aws-lc-rs` row.
- **0.6 finding 2 (`ring` below `rustls-webpki`).** `ring` stays forbidden everywhere. `rustls` keeps
  `default-features = false` with only `aws_lc_rs`. The edge checker follows only edges cargo builds: an optional
  dependency whose feature is off is not an edge (fix in `xtask`, package 0.1's code; `cargo tree -i ring` is the
  reference). If `ring` is ever compiled, F1 fails.

## Package 0.6 (dialler)

- 3, 4: `check_server` and base64 move to `holm-base` once package 0.2 lands; the local copies are marked `shortcut:`.
- 5: `std::thread::spawn` stands until `holm` builds the dialler; `crates.md` says `spawn` is given there.
- 6: the proxy rules stay pure functions in `holm-net`; the Linux backend gets the proxy answer, not the rules, so no
  new edge.
- 7 to 10: accepted as built (narrowest reading).

## Round 3 (settled 2027-01-01)

- **`windows-link` twice (Windows backends).** `windows-sys` 0.61 (through `socket2` and `rustls-platform-verifier`)
  takes `windows-link` 0.2.1, O1's `windows` 0.101 takes 0.100. O1 keeps `windows` 0.101: going back to 0.62 would
  rewrite the backends' calls. D1 gains one `windows-link` row and `deny.toml` skips exactly `windows-link@0.2.1`;
  `multiple-versions` stays `deny`, so any other duplicate still fails.
- **2.10: 60 minutes (AI-006).** Yes, "1-hour limit": the name says the hours the window has. A window of whole hours reads "<hours>-hour limit" (60: "1-hour limit", 300:
  "5-hour limit"); 1440 and 10080 keep "Daily limit" and "Weekly limit". Other lengths keep "90-minute limit" style
  ("<minutes>-minute limit"). A test pins 60, 300 and 90.
- **2.10: twin rule of 9.9 without a reset.** When the named window (`five_hour` or `seven_day`) has no `resets_at`,
  the reset test (within 1 s) cannot match and is skipped; a twin is then only a `limits` item whose kind is one of
  the matching ids or whose name is the same. Percent alone never makes a twin. A test pins a named window without
  reset next to an item of the same kind (one limit) and next to an item of another kind with the same percent (two).

## Package 2.5 (Beam), settled 2027-01-02

- **8: Slot cells.** Accepted as built, the narrowest reading of the table. *Free* × incoming offer: R.2 decides; a LAN
  connection R.2 refuses is closed (A.1), a relay offer gets an automatic no. *Meeting* × incoming offer: only a LAN
  offer while the slot is a LAN receive in *Meeting* is closed (transfer 2.6); in every other busy cell an automatic
  no. *Deciding* receiver × wait timer has no action (the question ends by `QuestionEnd`, not by the meeting wait):
  dropped and counted late. *Completing* × Beam off: the renames finish, then the slot is Free once `Ended` and
  `Checked` have both come (R.7). The Desk's event lists (`holm-social/tests/desk.rs`) pin the receiver's side.
- **9: "drop beside" in click mode.** D.7 wins: in click mode a click beside the chips does nothing and the view stays
  open; the table's *drop beside chips* cell (Closed with the D.6 text) is the drag mode only. There is no drop in
  click mode, so the two texts do not conflict.

## Round 4 (settled 2027-01-02): packages 2.5 and 2.6

### Package 2.4 (chat), round 2

- **5 Heard while capped.** Confirmed as built (`Bucket::limit`): at most capacity minus `unheard` tokens, the refill keeps
  its schedule. The last four of 15 messages to an offline friend taking over a minute after `FriendHeard` is the meant
  pace; the 300 s wait of the test stays.
- **6 Long cluster.** Accepted as built: after the cut at 500 UTF-16 units the rest of the cluster is split again by the
  ordinary rule, so the last piece may reach 1500 bytes; the test stays.

### Package 2.5 (Beam)

- **1 Lone surrogate in an Offer.** The strict reader of `formats-basics.md` 5 (J20) wins: such an Offer is refused and
  closed without an Answer. transfer 3.1 step 2 applies to names that reach it as text (file system, lossy decoding);
  old Holm writes a lone unit as `\uFFFD` (E14), so no Offer of a real Holm carries one.
- **2, 3, 4, 6, 7, 8, 9.** Accepted as built. For 3: a zoneless time read from 2.10.1 is taken as UTC ticks and written
  back with `Z` unchanged, never shifted by the local offset. For 4: the 255-byte cut holds on both systems.
- **5 Zone mark.** Accepted; a drive without streams writes no mark and is not an error (no test needed in CI).
- **10 `SO_REUSEPORT`.** `formats-transfer.md` 2.1 asks for it on Linux: `socket2` gets its `all` feature (O1 row), used
  only for that call. The open Linux CI step of formats-transfer 6 (both start orders) stays required.
- **11 Nearby's sender dial.** The dialler's `Connection` gets a `split()` into a reader and a writer half over the same
  socket (in `holm-net`, `TcpStream::try_clone`), so `LanDial` keeps going through the dialler (test T1 unchanged).
- **12 10 GiB limit.** Accepted: levels and files tested exactly; the byte limit is a constant the test reads, with a
  test at the limit through a smaller constant only if the Packer takes its limits as a value.
- **13 ZIP writing.** `zip` is pinned to 9.10.1 (O1 row, planner 2027-01-02): 8.6.0 fails `cargo deny` with eight
  advisories that 9.10.1 fixes. Its `zeroize_derive` uses the `syn` 2.0.119 already in D1, so the `syn` row gains `zip`
  and no third version comes in; `aes-crypto` stays off. The Packer writes the ZIPs with the `deflate` feature; cancel, progress, entry times and a file failing
  halfway come with it.
- **S.2 card (BEA-026 wait):** "Waiting to send to X" / "Holm sends it in a moment": confirmed.
- **S.7 shrunk file:** "<file> changed while it was sent": confirmed.

### Package 2.6 (streams and calls)

- **JPEG encoding.** L1 gains `IJG`, only for `jpeg-encoder` 0.7.1 (kept: no older version under another licence is
  taken, the licence of 0.6 was later corrected upstream). `deny.toml` `allow` gains `IJG` with it, so the L1 test
  still matches; the IJG notice goes into the release licence files.
- **1 `picture.rs` in `holm-base`:** accepted (`crates.md` asks for it).
- **2 Store package names:** accepted; `MicUse` says whether its `key` is a package family name or a program.
- **3 Stream note without a whole secret:** built as P.2 says (not dropped by P.2); it fails when the channel opens.
- **4, 5, 6:** accepted as built.
