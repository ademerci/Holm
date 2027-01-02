# Findings of package 3.7 (hub: window, pages, drafts with Apply, lock, achievements)

Builder, wave 3. Source: `docs/design/hub.md`, `docs/features/hub.md` (*Navigation tree*, *Switches*, *Achievements*),
`docs/design/formats-files.md` 9 and A1. Painter: `vello_cpu` 0.5.0.

## Built, with the tests of the document

| Part | Module | Tests |
| --- | --- | --- |
| Switch table (row ids, where each row is stored, page, default, help, icon), draft pages | `holm-view::rows` | `rows::tests::page_counts` (14, 16, 13, 8, 5, 5, 2; Start 5), `h24_no_windows_on_linux` (Linux only, English) |
| UI store: drafts, the question queue, close question, reset (S4, S5.1 to S5.4) | `holm-view::hub::{HubStore, Questions}` | `tests::hub_store::h8_discard`, `h9_reset`, `h10_sync_keeps_draft`, `h13_queue` |
| `HubView` types (rows, lock, achievements, tiles, badges) | `holm-view::hub` | through the core tests |
| Achievements: the 22, counters (S8.2), streak and night owl (S8.3), unlock (S8.4), waiting facts (S8.1), merge (S8.7), page order (S8.6) | `holm-tools::achievements` | `h32_streak_and_night`, `h32_unlock_stays_and_jumps`, `counting_rules`, `h33_waiting`, `h38_merge`, `page_order` |
| Window life, `PendingOpen`, size and place, min size, maximize, minimize, hide for a picker, trim (S2) | `holm-core::hub` | `h1_open_again`, `h4_size`, `h14_trim`, `h44_apply_and_lost`, `h46_hide_and_second_load` |
| Brand row, badges, history and back, page life (S3) | `holm-core::hub` | `h5_brand`, `h6_badges`, `h7_history` |
| *Apply* (S5.5): table order, members, winter bits, Beam tool, `GifAutoLoad`, one save, `SettingsChanged`, `ProfileApplied`, `ApplyError` rule | `holm-core::hub` | `h12_sign_in_refused`, `h42_animations_and_check_box`, `h44_apply_and_lost` |
| Sign-in row (S5.6): permit, self-test run, refused, worker death, other state read back | `holm-core::hub` | `h12_sign_in_refused` (H12, H22, H41), `sign_in_waits_for_permit` |
| Rows hidden by capability, sync passed on (S5.7, S5.8) | `holm-core::hub` | `h24_rows_and_sync` |
| Language, restart waiting for the sign-in answer, restart line, replace question and its "no" at the end (S4.6, S6.7) | `holm-core::hub` | `restart_and_replace` |
| Settings lock (S7): screen, forms and their checks, wait 5 to 300 s, cut at load and clock change, failed `holm3.json`, damaged hash, orphaned jobs, job errors | `holm-core::hub::lock` | `h16_h39_lock_screen`, `h17_h18_wait`, `wait_cut`, `h20_h43_damaged_and_failed`, `h37_orphaned`, `lock_forms`; H19 and the crypto half of H20 are `holm-crypto`'s `lock_hash_f3` |
| Achievements in the core: load, second load with `Unsaved`, save after 5 s, card (S8.5), popups off, sync, `TrophiesChanged` / `KeptChanged` | `holm-core::hub::trophy` | `h32_streak_in_core`, `h33_h40_load`, `h34_card_and_page`, `popups_off`, `h36_a1_roundtrip`, `h38_sync`, `h45_change_saved`, `h46_hide_and_second_load` |
| Start page editor (S6.6 steps 1, 2, 4): `StartLayout(change)`, normalising, the five lists saved at once, switching a shown tool's feature on, one `SettingsChanged`, reset | `holm-core::hub::start` | `start::tests::normalise`, `h28_start_page` (the core half of H28) |
| Drawing the window (frame 980 × 740, sidebar 232, round buttons 30, rows 40 / 56 with switches, footer, tiles 203) | `holm-ui::hub` | `hub::tests::selftest_hub` |

Self-test pictures (vello_cpu, headless), written by `HOLM_UI_PICTURES=<dir> cargo test -p holm-ui hub`:

- `docs/shots/3-7/hub-general.png`: the General page, one draft (Bouncy motion off), footer.
- `docs/shots/3-7/hub-achievements.png`: the Achievements page, two unlocked and four in progress.

## Gaps (not built; planner)

1. **Wiring.** As areas `look` and `outside` do, the hub takes the facts of other documents and the settings as its
   own events and sends facts as `Effect::Raise`; the route file that turns them into the real messages waits for
   `storage.md` (`Setting::Set`, `SettingWritten`, `KeptChanged(Setting)`, `Disk::Save` with due), the fact table of
   `events-and-effects.md` (`OpenWindow`, `HubWindow`, `PageShown` / `PageLeft`, `SettingsChanged`, the counter
   facts of S8.2) and `overlay-window.md` (`Create`, `Place`, `SetMinSize`, `Activate`, window state). `Started` has no
   fields, so the version, island, local offset and "sign-in allowed" come as `hub::Event::Started`.
2. **`lock_is_damaged` outside the core.** `holm-core` may not name `holm-crypto` (crates.md E1). The damaged mark is
   therefore a field of the settings the route hands in (`Settings::lock_damaged`). After a new hash the core sets it
   false. Planner: confirm, or add the edge.
3. **Not built:** Start page UI (S6.6: preview, drag, framing on pointer, 45 % / 40 % / 70 % dimming, the chosen chip's
   check box and hint); `TypedKey` and `Jelly`'s hidden word (`motion.md` M7.5: the row is marked `hidden` from the real value
   only); `KeysHeld` line; Beam's "Set a name in your profile" line (needs `ProfileName`); the "Sky colours" disabled
   reason from `RunningLook.wash`; `SetBackdrop` / `SetCorners` from `RunningLook`; `OwnCard`; `StoreAnswer`;
   `NeedsClick` is kept and shown but "Allow here" only raises `SettingsChanged`; the data lines of S6.9; the
   Updates and Language page contents; the shortcut dialog (S6.2, `overlay-window.md`).
4. **Tests not built:** H2, H3, H15, H35 (real desktop or a second process), H11, H21, H23, H25 to H31 (need the
   other areas and the Start page editor), H19's "hash written by 2.10.1 in CI" (no such hash in `docs/`).
5. **Texts.** All hub texts are English; the catalogue files (`assets/lang/`) do not have them yet, and `HubView`
   carries them untranslated. The wait text is one of the texts that stays English in 2.10.1 (*Cross-area
   behaviour*). Needs the owner of the catalogue and a speaker's review.
6. **Text on the pictures** is a stand-in bar, as in 3.3 and 3.4: `paint.rs` draws no glyphs yet. Row icons and
   tile symbols are drawn as squares.
7. **Card `line`.** S8.5 says the line is "the heading and only the first title"; the joining of the two is not
   written. Built as "{heading} {title}". Planner: give the exact text.
8. **`StreakDay` "later" in a second `Loaded` and a sync** is compared as text, as `holm-account`'s merge does; an
   unusable day text (2.10.1's other calendar) can win by text order. `account-sync.md` owns the usable-day rule.
