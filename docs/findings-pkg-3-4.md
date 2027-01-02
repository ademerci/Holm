# Findings of package 3.4 (look: designs, colours, contrast, artwork, cover colours, icons)

Builder, wave 3. Source: `docs/design/look.md`, `docs/features/designs.md` (DSN-001 to DSN-015, DSN-024, DSN-038,
DSN-040, *Drawing measures*) and `docs/design/formats-neighbours.md` 2.2 and 4 only. Painter: `vello_cpu` 0.5.0.

## Built, with the tests of the document

| Part | Module | Tests |
| --- | --- | --- |
| Design record, 25 built-in designs (S1 steps 1 to 6), derived colours, `Colours`, stops, window corners | `holm-view::design` | `dsn001_table`, `dsn001_on_accent_and_ratio_columns` (the table's "On accent" and "Ink:panel" columns checked against the computation), `dsn001_derived_and_stops` |
| Contrast, text on accent, `text_on` (S1 step 5, S5) | `holm-view::design` | `dsn006_text_on_accent`, `dsn006_s5_pairs` (every pair of the S5 table, exactly; all pass, no data change) |
| Fixed colours as named constants (S4 step 5) | `holm-view::design::fixed` | `holm-ui::look::tests::no_colour_literal_in_holm_ui` (scans `holm-ui` sources for hex colour literals and `from_rgba8` with number arguments); the literals of 3.3 in `paint.rs` and `widgets.rs` moved to `fixed` |
| Which design runs (S2), accent (S3), `RunningLook` with backdrop and corners (S4.3) | `holm-view::design::choose`, `holm-core::look` | `dsn003_which_design_runs`, `look::tests::dsn003_start` |
| Accent dots, hex field, picked colour (S6 steps 4 and 5) | `design::{commit_hex, chosen_dot, dot_text}`, `look` | `dsn004_accent`, `look::tests::dsn004_accent_intents` |
| Menus, tooltips, fields, missing cover of DSN-011, dialog colour, Brutalist frame values (DSN-005) | `Colours::of` | `dsn005_dsn011_frame_and_parts` |
| Colour text of 4.3 | `design::parse_colour` | `co_vectors` (CO1 to CO6) |
| Design reader (2.2 item 1: comments, comma at the end, 8 levels) | `holm-base::json::parse_design` | through `de_vectors` (DE1, DE12, DE17, one 9-level case) |
| Import parser 4.2 to 4.5, refusal texts, size after decoding | `design::parse_import`, `clean`, `slug_id`, `Refusal::message` | `de_vectors` (DE1 to DE25 and the order of step 7), `dsn007_base_with_artwork` |
| Folder loading (128 / 64, a bad file hides none, one id offered once) | `design::load_folder` | `dsn007_folder` |
| AI prompt (S8) | `design::ai_prompt` | `dsn007_prompt` |
| Design page view, banner of S6 step 6, marked tile | `look::State::page`, `restart_due` | `dsn002_choose_neon`, `dsn002_banner_cases` |
| Import state table, replace question, `WorkerDied` in every state, clipboard | `look::State` | `s8_import`, `s8_import_refused_when`, `state_table_worker_died`, `s8_copy_prompt` |
| Restart (S7, OVL-043 core part) | `look::State` | `s7_restart` (one successor, a failed start keeps Holm running) |
| Sky kind table and `SkyStep` hours (S11) | `look::sky`, `next_sky_step`, colours in `fixed::SKY` | `dsn024_sky` (22:00 clear, sunny day, cloudy vs partly cloudy, no-wash) |
| Dot Matrix mapping and letters (S10 step 3, DSN-014) | `design::{dot_matrix, dot_columns}` | `dsn014_dot_matrix` (`09:41`, `Ü`) |
| Icon enum, 86 code points (S12 step 1, DSN-040, SRV-022) | `design::Icon` | `icons_are_the_86_in_use`; `holm-ui::look::tests::every_used_icon_is_in_the_font` (each code point laid out in the bundled `HolmIcons.ttf`, glyph not 0) |
| Tile of the Design page with fill (vertical, diagonal, conic), edge, marked border, Dot Matrix grid, Blueprint grid, Margin Notes lines, Command Deck cursor | `holm-ui::look` | `tile_pixels`, `selftest_tiles` |

Self-test picture (vello_cpu, headless): `docs/shots/3-4/design-tiles.png`, the 25 built-in tiles, Classic marked.
Written by `HOLM_UI_PICTURES=<dir> cargo test -p holm-ui look`.

## Gaps (not built; planner)

1. **Wiring of `Look` into the program.** `Started` has no fields yet, `Setting::Set`, `Disk::Load(Designs)`,
   `PageShown(Design)`, `Capability(FileChooser)`, `WeatherNow`, `SettingsChanged(SkyColors)` and the hub's facts do
   not exist as messages. As area `outside` does, the area takes them as its own events and sends facts as
   `Effect::Raise`; the route file that turns them into the real messages waits for `storage.md`, `hub.md` and
   `tools.md`. Also unbuilt for that reason: the `Look(SkyStep)` timer (needs the local offset from
   `holm-platform`), `SkyView`, `LookView`, the `ReplaceAnswered` end-of-program "no", and `WorkerBack(Disk)` re-send
   is built but untested.
2. **Artwork not drawn:** Prism Glass rim, highlight, lens and tray (DSN-012, S10 steps 4 to 6), Frutiger Aero sun,
   hills, bubbles and glossy surfaces (DSN-013; the hill outlines of *Drawing measures* were not reached), Dot
   Matrix letters as dots on the notch (only the mapping and the tile grid), the notch edge and glow along the moving
   outline (DSN-010, needs `overlay-window.md`'s outline), the cover wash (S9, needs `Media`), the weather, media and
   update-badge outlines (DSN-038), the AI marks and messenger marks (S12 steps 3 to 5: the Simple Icons paths must be
   fetched once by a person and written as constants; no build may download, and no agent may fetch here), the five
   AI pictures of S12 step 4 (not copied into `assets/`). The `design-<id>.png` pictures against 2.10.1 references
   (`ci.md`) need those references; none are in `docs/`.
3. **Text on tiles** is a stand-in bar (as in `paint.rs` of 3.3): `paint.rs` has no glyph drawing yet.
4. **DSN-011 ring track**: the document says only "ink with alpha". `Colours::ring_track` is ink `26` like the missing
   cover, marked `shortcut:` in the code. Planner: name the alpha.
5. **DSN-002 tile measures**: "Name … 9 px from the bottom. Under it, 5 px away, the accent bar" leaves no room for
   the bar under a name that ends 9 px above the bottom. Read as: name, 5 px, bar, and the bar ends 9 px above the
   bottom. Planner: confirm or correct.
6. **`Cf` table**: 4.5 cleaning uses the general category of the `unicode-general-category` crate already in
   `holm-base` (new `text::is_control_or_format_unit`), not a table of .NET 10's Cf; the two may differ for rare
   characters (DSN-007 allows this).
7. **Catalogue**: the refusal texts, page messages, dot names and descriptions are English here; adding them to the
   five catalogue files (`assets/lang/`) is left to the owner of the Design page's UI (`hub.md`), with a speaker's
   review.
8. **End to end in CI** (DSN-002 restart, OVL-043 language change): needs the program; not built.

## Notes for the reviewer

- `dsn002_banner_cases`: a dot equal to Classic's own accent (`#0A84FF`) shows the banner, because S3 turns the
  toggle from green to that accent (DSN-004: "switches take it"); this is S6 step 6 as written.
- Local Windows run: the three desktop tests of `holm-platform-windows` (clipboard, app volume, screen grab) fail on
  this machine's desktop session only; CI runs them.
