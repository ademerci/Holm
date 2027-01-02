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

| Start page view (S6.6): sections with " (hidden)", eye and mirror only where allowed, chips hidden / switched off with the clipboard and AI hints, `can_reset`; UI page state (chosen chip and its "Show {0} in tool bar" check box, framed section, drag from 4 px, 45 / 40 / 70 %) | `holm-core::hub::view`, `holm-view::hub::StartPage` | `h11_start_check_shows_on`, `start_page_state`, `selftest_start_language_updates` |
| Language page (S6.7): seven entries, tick, banner as UI page state; restart with drafts | `holm-core::hub::view`, `holm-view::hub::HubStore` | `h29_language`, `h29_restart_with_draft` |
| Updates page shell (S6.8): "Holm {version}" and the check box | `holm-core::hub::view`, `holm-ui::hub` | `h30_updates_shell` |
| `OwnCard`, `KeysHeld` line, Beam's name line, Sky colours disabled without a wash, `SetBackdrop` / `SetCorners` at creation | `holm-core::hub` | `view_lines_and_look` |
| `StoreAnswer`, data lines per page, the settings question and `SettingsChoice` (S6.9) | `holm-core::hub` | `data_lines_and_answers` |
| `TypedKey` and `JellyShown` (`motion.md` M7.5) | `holm-core::hub` | `typed_jelly` |
| Shortcut dialog (S6.2): the hub is disabled while it is open, help texts name the new combo | `holm-core::hub` | `h23_shortcut_dialog` |
| H21, H25, H26, H27, H31 (hub halves) | `holm-core::hub` | `h21_lock_not_synced`, `h25_h26_needs_click`, `h27_weather_rows`, `h31_offer_opens_profile`, `h11_check_box_is_no_draft` |

Self-test pictures (vello_cpu, headless), written by `HOLM_UI_PICTURES=<dir> cargo test -p holm-ui hub`:

- `docs/shots/3-7/hub-general.png`: the General page, one draft (Bouncy motion off), footer.
- `docs/shots/3-7/hub-achievements.png`: the Achievements page, two unlocked and four in progress.
- `docs/shots/3-7/hub-start.png`: the Start page, "today" hidden, the shelf framed, the AI chip chosen (disabled check box and hint).
- `docs/shots/3-7/hub-language.png`: the Language page with Deutsch ticked and the restart banner.
- `docs/shots/3-7/hub-updates.png`: the Updates page shell.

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
3. **Not built, owned elsewhere:** the Updates page's status line, buttons and reason (`update.md`; area `update` is still
   empty), the shortcut dialog window and its recording (`overlay-window.md`; the overlay does not yet hear `HubWindow`
   to cancel a recording, OVL-039), the Start page's preview content (the open notch's layout is drawn as bands), the
   texts of the data lines (`storage.md`, `first-start.md`: the hub places what it gets). The settings question's values
   are shown as the route hands them in (JSON text).
4. **Tests only as hub halves:** H23 (recording, taken, K alone: overlay), H25 and H26 (system page, clipboard emptied,
   Handy: notifications, tools, outside), H27 (Add a friend asking for Beam: friends), H29 (one Holm back in German: a
   second process), H30 (`update.md`'s fakes), H31 (the 4 s timer: `account-sync.md` U2). H2, H3, H15, H35 need a real
   desktop or a second process; H19's "hash written by 2.10.1 in CI" has no such hash in `docs/`.
9. **Default of the six tool switches without a hub row** (`Notes`, `Reminders`, `Calculator`, `WebSearch`, `AppVolume`,
   `ColorPicker`): a member missing from the settings the route hands in counts as on for "switched off". `storage.md`
   owns the defaults; the route should hand every member in.
10. **`Hub::Event` size.** `SettingsLoaded` carries a boxed `Settings` so the root input stays small (clippy
    `large_enum_variant`).
5. **Texts.** All hub texts are English; the catalogue files (`assets/lang/`) do not have them yet, and `HubView`
   carries them untranslated. The wait text is one of the texts that stays English in 2.10.1 (*Cross-area
   behaviour*). Needs the owner of the catalogue and a speaker's review.
6. **Text on the pictures** is a stand-in bar, as in 3.3 and 3.4: `paint.rs` draws no glyphs yet. Row icons and
   tile symbols are drawn as squares.
7. **Card `line`.** S8.5 says the line is "the heading and only the first title"; the joining of the two is not
   written. Built as "{heading} {title}". Planner: give the exact text.
8. **`StreakDay` "later" in a second `Loaded` and a sync** is compared as text, as `holm-account`'s merge does; an
   unusable day text (2.10.1's other calendar) can win by text order. `account-sync.md` owns the usable-day rule.
