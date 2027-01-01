# Findings of package 2.9 (tools without a window)

Builder's gaps and choices, for the planner. Source: `docs/design/tools.md` and `docs/features/tools-a.md` only.

## What was built

The pure functions of `holm-tools`, one area folder per tool (`crates.md` M1): `calculator` (typed evaluator,
shown value, keypad machine with the scientific keys), `notes` (cut, note card), `timers` (timer state table, restore
from `holm3.json`, time text, length in words), `clipboard` (marks, history, preview, ages, wipe table, `KeyTaken`),
`reminders` (parser, "when", ring order, snooze, idle item, today card), `shelf` (path equality per system, add, drag
check, names, chips, open refusals), `clock` (style, colour, date patterns, wake-ups), `picker` (hex code), and the
shared `common` (local calendar on `Wall` with `offset_at`).

## Not built (needs other crates or packages)

1. **The core area `Tools`** (`holm-core`): events, scheduler keys, effects, cards, views, A4 (settings not read), the
   C1 order, the picker and shelf drag tables. Package 2.9 names only `holm-tools`; these rows of *Tests* need the
   core and `notch-cards.md`/`overlay-window.md`: settings read again, tool bar, keyboard, picker `NotchScreen`, done
   card with the card queue, large clock pinned, music bar, real clipboard copies, snip, Wayland capture, alarm sound,
   real drag and drop, at-rest wake-ups. Planner: give them a package (core `Tools` area) or name one.
2. **Magnifier, pixel read, arrow moves** are `holm-view`'s (M1 note); not in this package.
3. **Dangerous-file check of I3** is `storage.md` S11; `shelf::refused_at_once` covers only the network and length rule.

## Gaps and choices

1. **Mark classifier location.** `tools.md` C1 step 3 puts the function in `holm-base` (shared with `transfer.md` P.5).
   This package may touch only `holm-tools`, so it is `holm_tools::clipboard::classify`. Planner: move it to
   `holm-base` with the transfer package, or allow the edge.
2. **Calculator reference vectors** of `ci.md` are not recorded yet; the tests cover both switch points with own
   values (`1E+12`, `999999999999`, `0.0001`, `1E-05`). Where the vectors differ, they win.
3. **Typed calculator, non-finite in between.** TLA-013 refuses "a result that is not a finite number". The evaluator
   refuses as soon as any step is not finite (so `1/10^400` has no result), as the keypad does (E2).
4. **Keypad "fresh 0".** Taken as: nothing waiting, nothing typed, 0 shown, and `(` would not join. `±` does not
   change the lit operator (only a number does).
5. **Reminder grammar, white space.** "optional `in` / `um` / `at` and a space" and "(with or without a space)" before
   `uhr`/`am`/`pm` read as exactly one white-space character. A relative number must start with a digit (`.5 h` is not
   one).
6. **Digits of another script** are found with Rust's `char::is_numeric` (Nd, Nl and No), so also `²` or `½` in a
   time position refuse the input. `holm-tools` may not name `unicode-general-category` (O1); planner: accept, or
   allow it for `tools`.
7. **Reminder `text` when nothing is left** is `None`; the core writes the translated "Reminder".
8. **Timer conflict 1** of `tools.md` (Mono while running, wall on disk) is built as the draft says; awaiting the
   planner's confirmation.
9. **Shelf, Windows equality.** "simple upper-case form": a character whose upper case is more than one character
   (`ß`) is compared as itself.
