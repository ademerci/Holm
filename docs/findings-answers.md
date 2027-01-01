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
