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
| Switch knob, accent text, initials, battery, speaker, volume text, slider fill, tool bar gaps and scale | `widgets.rs` | T7, T8, T9 (symbol, "Muted"), T11 (colour rule) |
| UI deadlines (tooltip, submenu, caret) | `lib.rs` `Deadlines::next_deadline` | none at rest |
| Drawing with `vello_cpu`, headless | `paint.rs` | T8 and T11 on pixels, T9 two identical frames |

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
2. **`parley`, `accesskit`, `accesskit_winit`, `winit` not wired.** Text fields (8.1 `PlainEditor`, undo 100 states,
   line-break rule), fonts (step 5, needs the font files of `v2.10.1` in `assets/fonts/`), the reader tree (step 6),
   menus and the `Popups` trait, `add_window` and IME cursor area are not built. T5, T6 (tree part), T12, T13, T14, T15
   and the menu part of T16 are open. The logic they drive (S1, S2, S3, slider reports, reader steps) is done and tested.
3. **Battery bolt path**: "path in the chapter" is not in `docs/`; a plain bolt stands in (marked `shortcut:` in
   `paint.rs`). The picture comparison of 4.1 will show the difference.
4. **T7 for "all built-in designs and the eight accent dots"**: the toggle colours of the designs and the dot colours are
   `look.md`'s data (package 3.4). T7 here checks white gives `0B0B0C` and eight saturated accents keep white; 3.4
   should run `classic_knob` over its real table.
5. **Neon colours** in the picture test are stand-ins (`00F0FF` accent); the design table is 3.4's.
6. **Rounding of the volume percentage** is not said (DSN-037 "the percentage"); rounded to nearest here.
7. **Switch off-track colour and notch button corner radius** are "Drawing measures" of the chapter, not in `docs/`;
   `787880` and 8 px stand in.
