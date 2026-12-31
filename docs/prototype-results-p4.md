# Prototype results: P4, the text field (candidate 1, vello_cpu)

Branch `feature/rust-proto-p4`, CI run [52985537808](https://github.com/ademerci/Holm/actions/runs/52985537808)
(both jobs green). Run with `shell --piece p4`; `--pose hold` keeps the window open for the hand checks.

## What P4 is

A 980 x 740 window (Classic) with one field named `Test`, edited with parley 0.14's `PlainEditor` and drawn
with `paint-vello` (selection, composed text underlined, caret). The same handlers serve the system
(winit `Ime` and key events: arrows, Ctrl word moves, Shift selection, Home/End, Backspace/Delete, Ctrl+A)
and the CI script, which sends `Ime` events itself: a runner has no input method. The screen reader tree
(accesskit) is the window, the field (`TextInput`, value = its text) and one `TextRun` with the text, which
AT-SPI needs for its Text interface. The field left P7's tree; step 5 now checks both windows.

## CI pass lines, both systems

| Check | Windows | Linux (Xvfb) |
| --- | --- | --- |
| German word stops (Ctrl+Right), Ctrl+A, Shift+Ctrl+Left | passed: Grüße / aus / Zürich / , / schöne / Äpfel | passed, same |
| Japanese word stops | passed: one stop per kanji/kana, katakana run テスト is one word | passed, same |
| Arabic (right to left, word moves visual: Ctrl+Left goes forward) | passed: three words | passed, same |
| composed text (にほんご, then 日本語) at the cursor | passed | passed |
| candidate box sent equals `ime_cursor_area` | passed (122 x 24 device px at scale 1.5) | passed (137 x 26) |
| final value `Grüße, 日本語, مرحبا بالعالم`, no glyph without a font | passed, 0 missing | passed, 0 missing (needs `fonts-noto-cjk`, `fonts-noto-core`) |
| screen reader reads name and value (UIA / AT-SPI), vello and skia builds | passed | passed |

Code size of the test window: `pieces/src/p4.rs` 330 lines (limit 3,000 for shell, text, layout, screen reader and P4).

## Findings

- parley 0.14 has no Japanese dictionary: word movement stops at every kanji and kana (`テスト` stays one).
  That is "word borders as parley gives them", so it passes, but a Japanese user gets character steps.
- The screen reader tree must be built from the current value when a reader turns the adapter on; a tree
  fixed at start showed an empty value in both systems (first CI run 52972267533 failed on this).
- On AT-SPI the value is only readable as text when the field has a `TextRun` child.

## Still open

- Hand checks (required by prototype.md): real Japanese input method on Windows 11, GNOME and KDE
  (composing, candidate box position), Narrator and Orca reading the field. Not done.
- P4 with candidate 2 (skia) was not run as a piece; only its screen reader tree was checked.
- Selection inside the screen reader tree (text selection, caret) is not exposed.
