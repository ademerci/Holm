# M3.2 Linux Backend (`crates/holm-platform-linux/`) — WIP Shutdown Backup

Saved at shutdown (`2026-11-29T21:05Z`) so the committed workspace compiles and passes `clippy -D warnings` + `cargo test --workspace --offline` 100% cleanly.

## Contents
- `Cargo.toml` (pure-Rust `wayland-client`, `wayland-protocols`, `wayland-protocols-wlr`, `x11rb`, `zbus 5.19.0`, `libloading`, `png`, `reqwest` `rustls-no-provider`, etc.)
- `src/` — all 28 modules + unit tests written by M3.2 Worker `a79d838f` (plus 4 compile fixes verified during checkpoint stabilization: `foreground.rs:11` unused `delegate_noop`, `window.rs:188` `Anchor::Top`, `screen.rs` `let header = msg.header()` & `.repeat(4)` inference, `connectivity.rs:245` `bus_cb` clone).

## Exact State at Checkpoint
- 46/47 unit tests passed after fixing the 4 initial compile errors.
- **1 failing unit test**: `screen::tests::decodes_indexed_and_16bit_png_safely` at `src/screen.rs` (`decode_image` checked `info.color_type` read before `next_frame` rather than `out_info.color_type` after `EXPAND`).
- **15 `clippy -D warnings` lints** across `bluetooth.rs` (`sort_by_key`), `bus.rs` (`map_err(Into::into)`), `drives.rs` (`?`), `foreground.rs` (`as_chunks::<4>()`), `notifications.rs` (type alias), `pulse/abi.rs` (`#[derive(Default)]`), `screen_grabber.rs` (`too_many_arguments` + `Box<RustConnection>`), `x11.rs` (`contains`), and `lib.rs` (`new_ret_no_self`).

## Remaining Work on Resume
1. Restore `Cargo.toml` and `src/` from this directory into `crates/holm-platform-linux/`.
2. Fix `out_info.color_type` in `src/screen.rs` and the 15 clippy lints.
3. Verify `cargo test -p holm-platform-linux --offline` (47/47) and `cargo clippy -p holm-platform-linux --all-targets --offline -- -D warnings` (0 warnings).
4. Run the M3.2 Parallel Verification Wave (Reviewer + Challenger + Auditor).
