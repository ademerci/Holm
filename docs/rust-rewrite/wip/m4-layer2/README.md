# M4 Layer 2 (`crates/holm-ui/`) — WIP Shutdown Backup

Saved at shutdown (`2026-11-29T21:05Z`) because Layer 2 was written right before shutdown without compiling/testing, while Layer 1 + `holm-platform` wiring in `crates/holm-ui/` is verified (`9/9` tests passing, `0` clippy warnings).

## Contents (`src/`)
- `theme.rs` (`Look`, `HubTheme`, `CoverWashController`, `SkyFadeController`)
- `media_service.rs` (`MediaService`, `MediaInfo`, `MediaBitmap`, `DecodedCover`, `decode_cover`)
- `gif.rs` (`GifPlayer`, `PlayBrush`, `GifStopHandle`, `effective_frame_delay_ms`, `fit_gif_height`, `release_decoded`)
- `controls/` (`mod.rs` + 12 submodules implementing all 13 procedural controls)
- `lib.rs.with-layer2` (copy of `crates/holm-ui/src/lib.rs` with Layer 2 module declarations & re-exports)

## Compile Diagnostics Observed at Checkpoint
1. `media_service.rs:305,315`: `gen` is a reserved keyword in Rust 2024 edition (`let generation = ...`).
2. `media_service.rs:113`: `jiff::Span` has no `as_nanos()` method (use `SignedDuration` / `Timestamp::duration_since`).
3. `gif.rs:294`: borrow conflict on `g.animation` vs `g.current_frame` mutation.

## Remaining Work on Resume
1. Restore these files into `crates/holm-ui/src/` and re-export in `src/lib.rs`.
2. Fix the 3 compile issues above + any clippy diagnostics.
3. Replace mirrored GIF traits in `src/adapters.rs` with direct `holm_gif::{GifCache, GifAnimation, GifFrame, GifPlaybackState, PixelFormat}` wiring in `src/gif.rs`.
4. Add `crates/holm-ui/tests/layer2_tests.rs`.
5. Run `cargo test -p holm-ui --offline`, `cargo clippy -p holm-ui --all-targets --offline -- -D warnings`, and the M4 Parallel Verification Wave (Reviewer + Challenger + Auditor).
