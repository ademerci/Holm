# Milestone M3 Handoff Report (`holm-platform`, `holm-platform-linux`, `holm-platform-windows`)

**Type:** Soft (Shutdown Checkpoint)  
**Status:** **IN_PROGRESS** (M3.1 **DONE / Gate PASS**; M3.2 **PAUSED with WIP backup**; M3.3 **IN_PROGRESS clean on disk**)

---

## Sub-Milestone Summary

| Sub-Milestone | Scope | Status | Verification & Notes |
|---|---|---|---|
| **M3.1 (`crates/holm-platform/`)** | 23 domain traits, DTOs, `PlatformServices`, `No*` fallbacks, `NativeWindow`, `UiDispatcher`, `ScreenGrabber`, `AnimationTimingLease`, `DictationTicker`, `UnixIdentityPlatform` (`0x01` envelope) | **DONE (Gate PASS)** | **17/17** unit tests passed, `0` clippy warnings; Reviewer `APPROVE`, Challenger `APPROVE` (`11/11` probes), Auditor `CLEAN`. |
| **M3.2 (`crates/holm-platform-linux/`)** | Pure-Rust Wayland (`wayland-client` + `wayland-protocols-wlr`), X11 (`x11rb`), D-Bus (`zbus 5.19.0`), `libloading` `libpulse.so.0`, `/proc`/`inotify`, `statx`, XDG (28 modules + `Cargo.toml`) | **PAUSED cleanly (WIP backed up)** | Backed up in `docs/rust-rewrite/wip/m3_2-linux/`; crate restored to clean placeholder (`0` tests) for checkpoint. After 4 compile fixes (`Anchor::Top`, `delegate_noop`, `header`, `.repeat(4)`, `bus_cb`), 46/47 tests passed; 1 test failed (`screen.rs` `info.color_type` vs `out_info.color_type`) and 15 `clippy -D warnings` lints remain. |
| **M3.3 (`crates/holm-platform-windows/`)** | `Cargo.toml` (`windows-sys 0.61.2`, `windows-core 0.62.2`, `libloading 0.8.9`), 16 cross-OS `src/logic/*.rs` modules, 5 `src/win32/` foundational modules (`dll_security`, `async_bridge`, `native`, `msg_loop`, `winrt_abi` — unreferenced by `lib.rs`) | **IN_PROGRESS (Clean on disk)** | **24/24** `logic::*` tests passed, `0` clippy warnings, `0` `ring`/`hex`. Remaining: 11 `src/win32/` modules + 23 service adapters + `screen_grabber.rs` + `store_instance.rs` + `#[cfg(target_os = "windows")]` `lib.rs` exports. |

---

## Resume Instructions

1. **M3.2 (`crates/holm-platform-linux/`)**:
   - Restore `Cargo.toml` and `src/` from `docs/rust-rewrite/wip/m3_2-linux/` (note `zbus 5.19.0`, `zvariant 5.15.1`, `wayland-protocols 0.32.13`, `wayland-protocols-wlr 0.3.12` are already in the Cargo offline cache).
   - Fix `out_info.color_type` in `src/screen.rs` and the 15 clippy lints across `bluetooth.rs`, `bus.rs`, `drives.rs`, `foreground.rs`, `notifications.rs`, `pulse/abi.rs`, `screen_grabber.rs`, `x11.rs`, `lib.rs`.
   - Run `cargo test -p holm-platform-linux --offline` (47/47), `cargo clippy -p holm-platform-linux --all-targets --offline -- -D warnings`, and the M3.2 Parallel Verification Wave (Reviewer + Challenger + Auditor).
2. **M3.3 (`crates/holm-platform-windows/`)**:
   - Implement the remaining 11 `src/win32/` modules, 23 service adapters + `screen_grabber.rs` + `store_instance.rs`, `#[cfg(target_os = "windows")]` `lib.rs` exports, and Windows test skeletons.
   - Run `cargo test -p holm-platform-windows --offline`, `cargo clippy -p holm-platform-windows --all-targets --offline -- -D warnings`, and the M3.3 Parallel Verification Wave.
3. Run final cross-crate M3 verification (`holm-platform`, `holm-platform-linux`, `holm-platform-windows`).
