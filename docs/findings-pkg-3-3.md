# Findings of package 3.3 (widgets and text, `holm-ui`)

Builder, wave 3. Source: `docs/design/widgets-and-text.md` only. Painter: `vello_cpu` 0.5.0 (crates.md O1 row).

## Built, with the tests of the document

| Part | Module | Tests |
| --- | --- | --- |
| Step 1 language choice | `lang.rs` (`resolve`, `system_part`, the seven Settings labels) | T1 |
| S1 pointer state, slider drag, reader steps (6.6) | `pointer.rs` | T4 (every cell of S1; 25 to 60 drag; release outside sends nothing) |
| S2 focus, question card, ring visibility | `focus.rs` | T4 (every cell of S2), T10 as data (Tab reaches every stop) |
| S3 composition, commit-then-Enter in one turn | `compose.rs` | T4 (every cell of S3) |
| Password field 8.7 | `password.rs` (`Zeroizing` buffer) | T16 password part |
| Reader names (6.2 to 6.4), the `accesskit` tree as data, reader actions (6.6), Space/Enter act (7.2) | `a11y.rs` (`accesskit` 0.25.2) | T5 (English and a test German catalogue), T6, T13 as data |
| Menus: `Popups` trait, key walk, `close_menus` | `menu.rs` | T16 menu part |
| Text field logic: undo 100 states, one-line rule, clipboard path (8.6), composition kept out of the draft | `text.rs` | T15 data part, T16 paste part |
| Switch knob, accent text, initials, battery, speaker, volume text, slider fill, tool bar gaps and scale | `widgets.rs` | T7, T8, T9 (symbol, "Muted"), T11 (colour rule) |
| UI deadlines (tooltip, submenu, caret) | `lib.rs` `Deadlines::next_deadline` | none at rest |
| Drawing with `vello_cpu`, headless | `paint.rs` | T8 and T11 on pixels, T9 two identical frames |

## Part 1 of 3 (planner's D1 rows of 2027-01-02)

- `parley` 0.14.0 and `winit` 0.30.13 (default off, `x11`, `rwh_06`) are in `holm-ui`; `deny.toml` skips the sixteen
  second versions `Cargo.lock` now holds, each a D1 row (`windows-sys` 0.52.0 through `winit` is a third version next
  to 0.61 and 0.101). `cargo deny check` and `xtask edges` pass.
- Fonts: Plex Mono, Spectral and Holm Icons with their licence texts copied byte for byte from tag `v2.10.1` into
  `assets/fonts/`; `fonts.rs` registers them before the system's fonts and lays text out with `parley`.
- T12 (`fonts::tests`): Plex digits come from the built-in file; Cyrillic never draws a box; emoji draws no box when the
  system has an emoji font (Windows must have Segoe UI Emoji), else only the emoji may be a box (failure table row 5).
- T14 (`a11y::tests::t14_…`): the data part (notes button found by its bounds and named, "Animations" a switch with
  on/off). Reading with Narrator and Orca stays by hand, once per release on both systems.
- **Still a gap: `accesskit_winit` 0.34.3 (even default off) pulls `accesskit_windows`, which reaches `windows` 0.62.2
  by a path without `fontique`, so `xtask edges` says `forbidden in tree`. Not added; the rule was not weakened.**
  Planner: name that path above table D1 (or choose another version); the adapter of 6.1 waits for it.
- **Blocker, Linux CI red: `parley`'s default `system` feature links fontconfig** (`yeslogic-fontconfig-sys` runs
  `pkg-config fontconfig` at build time; the runners have no `fontconfig.pc`). Opening it at run time needs `fontique`'s
  `fontconfig-dlopen` feature (`RUST_FONTCONFIG_DLOPEN` alone does not set `fontique`'s own cfg), and `fontique` as a
  direct dependency is `outside crate not allowed` by O1. Not worked around: linking fontconfig (a `-dev` package in CI)
  would make a missing library stop the program. Planner: an O1 row `fontique` 0.14.0, ui, Linux only, feature
  `fontconfig-dlopen` (or another choice); then part 2 adds it and Linux goes green.

## Part 3 (planner decisions of 2027-01-02 applied)

- `fontique` 0.14.0 (Linux only, `fontconfig-dlopen`) is in `holm-ui`: fontconfig is opened at run time, the Linux
  build needs no `fontconfig.pc`. `accesskit_winit` 0.34.3 (default off, `rwh_06`) is back with `reader.rs` and the
  `reader_window` test; `cargo deny check` and `xtask edges` pass, no skip added.
- Catalogue (step 2) in `holm-view::catalogue`: the five files of tag `v2.10.1` copied under `assets/lang/`, parse
  (byte order mark accepted), lookup with English fallback, `fill` (`{0}` and `{0:N0}`), `holes`, the day and month
  table (38 entries per language), `WIDGET_TEXTS` (this area's list). Tests: T3 (every listed text in all five, same
  holes in every entry), same keys in all five, fallback, fill, dates.
- New texts added to all five files (conflict 2), written by this builder, not yet reviewed by a speaker: "Play",
  "Pause", "Next", "Previous", "Volume", "Output device".
- Percentages of reader values are `42%` in every language (2.6), no longer a catalogue template.
- T5 translated names use the real German catalogue ("Wiedergabe", "Lautstärke").
- T15 Arabic part (`fonts::tests::t15_arabic_keeps_its_order`): Arabic is a right-to-left run in logical order.
- Linux CI installs `libxkbcommon-x11-0` (winit opens it at run time; every desktop has it) and
  `fonts-noto-color-emoji` (T12 then checks emoji on Linux too).

### Still open

- T2 (start page, timer menu, display list built with `de`): those views are not in `holm-view` yet; their packages
  add their texts to the catalogue and T2 then runs over them.
- New texts of `first-start.md`, `look.md`, `notifications.md`, `relay.md` (2.7, 2.8): added by the packages that
  show them (conflict 2); the relay texts await the owner's wording.
- T15 real input methods (German and Japanese on both systems) and T14 (Narrator, Orca): by hand, once per release.

## Self-test pictures (rendered headless with `vello_cpu`, scale 2)

Made by `HOLM_UI_PICTURES=<dir> cargo test -p holm-ui selftest_pictures`.
Row 1: notch button idle, hover, pressed (86 %), disabled (30 %), keyboard focus ring. Row 2: slider 25 %, active
60 % in accent, empty. Row 3: Classic switch off and on. Row 4: battery 20 % red, 21 % ink, 5 % charging, 100 %.
Row 5: equaliser with animations off. Row 6: main button, and under the pointer (82 %).

![Classic](findings-pkg-3-3/widgets-classic.png)
![Neon](findings-pkg-3-3/widgets-neon.png)

## Gaps (back to the planner)

1. **Catalogue lives in `holm-view`** (`set_catalogue`, `t`, `fill`, `with_catalogue`, the day and month table, the five
   JSON files copied from tag `v2.10.1`). `holm-view` is not this package's crate in `waves.md`, so it was not touched.
   T2, T3 and the translated names of T5 wait for it. Needs a note in `waves.md` naming who writes it.
2. **`parley`, `winit`, `accesskit_winit` cannot enter the tree yet: table D1 lacks rows.** With them `cargo deny
   check bans` fails on duplicates that D1 does not list, and D1 gets a row "only with the planner's word", so they were
   not added (no skip written). `parley` 0.14.0 alone adds: `libloading` (0.8.9 via `dlib`/fontconfig), `syn` (2.0.119
   via `windows-implement`), `windows-collections`, `windows-future`, `windows-numerics` (the `windows` 0.62 family of
   `fontique`). `winit` 0.30.13 and `accesskit_winit` 0.34.3 add `thiserror` and `thiserror-impl` 1.0.69 (via
   `calloop`), `zbus` and `zbus_macros` (an older `zbus` via `accesskit_unix`), besides the D1 rows already there
   (`windows*`, `windows-sys`, `x11rb*`, `rustix`, `linux-raw-sys`). Planner: add these nine rows to D1 (or choose
   other versions); then this package wires them. Still open until then (`PlainEditor` and `ime_cursor_area` are in `text.rs` since part 2; caret
   drawing and passing the area to the window wait for `add_window`), fonts (step 5; the files are ready: Plex, Spectral
   and Holm Icons from tag `v2.10.1`, Inter from the `v3.19` release), `add_window` and the adapter (6.1), the
   `Popups::window` method (needs `winit` types), T12, T14 (by hand), the real-system parts of T15
   (Arabic drawn right to left, real input methods). `accesskit` alone passes `cargo deny` and is in.
3. **Battery bolt path**: "path in the chapter" is not in `docs/`; a plain bolt stands in (marked `shortcut:` in
   `paint.rs`). The picture comparison of 4.1 will show the difference.
4. **T7 for "all built-in designs and the eight accent dots"**: the toggle colours of the designs and the dot colours are
   `look.md`'s data (package 3.4). T7 here checks white gives `0B0B0C` and eight saturated accents keep white; 3.4
   should run `classic_knob` over its real table.
5. **Neon colours** in the picture test are stand-ins (`00F0FF` accent); the design table is 3.4's.
6. **Rounding of the volume percentage** is not said (DSN-037 "the percentage"); rounded to nearest here.
7. **Switch off-track colour and notch button corner radius** are "Drawing measures" of the chapter, not in `docs/`;
   `787880` and 8 px stand in.
