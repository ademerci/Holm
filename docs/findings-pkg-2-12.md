# Findings of package 2.12 (media logic)

Built: the `Media` area of `holm-core` (`crates/holm-core/src/media/`) for `media.md` steps M2, M3 (cleaning), M5 and M6
facts, M7, P2, P3, P4, V2, V3, K1 to K3, O1 to O3, B1 to B6 (without views), L1, L3 to L5 (logic), S1 to S3, A1 to A3, and
the E2 level rule. Tests: `media/tests.rs` (T1, T5 core part, T6 facts, T7, T8, T10 to T12, T14, T15, T17 to T22, T24,
T25, T28, T31 lyrics part, T32).

## Gaps for the planner

1. **Facts from other areas.** Calls (`call started/ended`), `NotchOpened`/`Closed`, `NotchVisibility` and the settings
   come as own `media::Event` variants (`CallStarted`, `NotchOpened`, `Visibility`, `Settings`, ...) because their
   senders and the `Fact` variants do not exist yet. When `notch-cards.md`, `streams-and-calls.md` and `storage.md` are
   built, these become `Input::Fact` arms.
2. **Facts sent.** `Fact::Media(MediaFact)` is new in `facts/mod.rs` (the shared module; the edge check forbids `facts`
   naming an area). Hearer is `Overlay` only for now; `friends.md`, `hub.md` and `winter-and-verity.md` hear some of them
   when their areas exist.
3. **`Setting::Set(SleepTimer, ..)`** is the stand-in effect `SetSleepTimerSetting(bool)` until the `Data` area's setting
   effect exists (storage package).
4. **Not built in this package:** covers (M4, the cover state table, MED-031 web covers: need `holm-net` dialler and
   `holm-media` decoding, C1/C2 wash and accent), the equalizer timer and bars (E1, E3, E4), the mixer (X1 to X4), the
   view `MediaView` (needs `holm-view`), the progress and lyrics frame timers, `PowerRead`, `SleepLabel`, `SleepMenu`,
   and the Windows app id table (M1, a pure part of `holm-platform-windows`, T1 second half). L2 title cleaning is
   `formats-neighbours.md` 7 (`holm-tools`); only the first-artist rule is here.
5. **`holm-media`** stays empty: its jobs (cover decode, wash, accent) need an image decoding library, which `crates.md`
   L1 has to name first.
6. **Doc question (B6):** "the answer of the reading asked at 10 s is the last one". A reading started by another cause
   after 10 s also ends the wait here; the doc does not say which reading counts when several run.
