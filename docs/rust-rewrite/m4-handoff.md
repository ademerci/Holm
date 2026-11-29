# Milestone M4 Handoff Report (`crates/holm-ui/`)

**Type:** Soft (Shutdown Checkpoint)  
**Status:** **IN_PROGRESS** (Layer 1 + `holm-platform` wiring **DONE & VERIFIED**; Layer 2 **PAUSED with WIP backup**)

---

## Sub-Layer Summary

| Layer | Scope | Status | Verification & Notes |
|---|---|---|---|
| **Layer 1 + `holm-platform` wiring** | `Cargo.toml`, vendored `Inter 12.1.6` (6 static weights) + `HolmIcons.ttf` + `IBMPlexMono` + `Spectral` + `AiLauncher/*.png`, `adapters.rs` (wired to `holm_platform::*` + `RwhPlatformWindow`), `display_list.rs`, `fonts.rs`, `text.rs` (`parley`/`fontique`/`swash` unhinted A8), `scene.rs` (`taffy` `Display::None`), `renderer/{mod,wgpu_renderer,cpu_renderer,shaders/*.wgsl}`, `engine.rs` (`MotionScheduler` idle-CPU=0) | **DONE & VERIFIED** | **9/9** `tests/layer1_tests.rs` passing, `0` clippy warnings, `0` active `ring`, zero Linux `-dev` C header dependencies. |
| **Layer 2 (Theme, MediaService, GIF player & 13 Controls)** | `theme.rs`, `media_service.rs`, `gif.rs`, `controls/{mod,aero_scenery,battery_glyph,design_detail,dot_matrix,mini_slider,notch_button,prism_glass,sky_layer,toggle_switch,update_badge,usage_ring,verity}.rs`, `lib.rs` re-exports | **PAUSED cleanly (WIP backed up)** | Written on disk before shutdown, had 5 compile errors (`gen` keyword in Rust 2024 & `jiff::Span::as_nanos` in `media_service.rs`, borrow conflict in `gif.rs`). Backed up in `docs/rust-rewrite/wip/m4-layer2/` so `holm-ui` remains verified (`9/9`). |
| **`holm-gif` direct wiring, `layer2_tests.rs` & M4 Verification Wave** | Replace mirrored GIF traits in `adapters.rs` with `holm_gif::*`, add `tests/layer2_tests.rs`, run Reviewer + Challenger + Auditor | **NOT STARTED** | Queued immediately on resume. |

---

## Resume Instructions

1. Restore `docs/rust-rewrite/wip/m4-layer2/src/*` (`theme.rs`, `media_service.rs`, `gif.rs`, `controls/`, `lib.rs.with-layer2` -> `lib.rs`) into `crates/holm-ui/src/`.
2. Fix the 3 compile issues (`let generation = ...` in `media_service.rs`, `SignedDuration` / `Timestamp::duration_since` in `media_service.rs`, borrow split in `gif.rs`) and any clippy diagnostics.
3. Replace mirrored GIF traits in `src/adapters.rs` with direct `holm_gif::{GifCache, GifAnimation, GifFrame, GifPlaybackState, PixelFormat}` integration in `src/gif.rs`.
4. Add `crates/holm-ui/tests/layer2_tests.rs` covering `RwhPlatformWindow`, `Look`/`HubTheme` across all 24 designs + JSON, `MediaService` debounce/fast-path/`CoverMath`, `GifPlayer` 25 fps cap & gating, and all 13 procedural controls (2× offscreen PNG + interactions).
5. Run `cargo test -p holm-ui --offline`, `cargo clippy -p holm-ui --all-targets --offline -- -D warnings`, `cargo tree -i ring --target all --offline`, and the **M4 Parallel Verification Wave** (Reviewer + Challenger + Forensic Auditor).
