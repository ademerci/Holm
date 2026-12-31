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
