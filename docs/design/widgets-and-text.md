# Widgets and text

Conflicts for the planner:

1. **Keyboard in the notch.** OVL-051 gives an acceptance line for Tab and Enter in the notch, but rule R7 of
   `open-decisions.md` says the notch gets names in the first version and keyboard control after it. This document
   designs both and builds the notch keyboard behind one constant `NOTCH_KEYBOARD` in `holm-view`, `false` in the first
   release. The acceptance line "Tab and Enter open the first tool" is therefore tested only when the constant is `true`.
2. **Sliders by keyboard.** HUB-030 asks that everything in the hub works without a mouse; DSN-034 fixes only the name
   and value and lists "no mouse wheel and no keyboard" as old behaviour without deciding it. A slider in the hub cannot
   be used by keyboard without new keys. This document proposes arrow keys (1 step) and Page Up / Page Down (10 steps),
   Home / End, and no mouse wheel. That is a visible extension and needs a line in `open-decisions.md`.
3. **The system language on Linux.** SET-027 says "the system language" without saying where Linux keeps it. This
   document reads `LC_ALL`, then `LC_MESSAGES`, then `LANG` (the order the old runtime uses on Unix, not tried on a real
   desktop). `platform-linux.md` must confirm it.
4. **New texts need translations.** R8 makes every language complete, and `chat.md`, `crypto.md`, `first-start.md` and
   `storage.md` add texts. Nobody is named who writes the German, Spanish, Italian, French and Swiss German lines. Until
   the owner names someone, the check in *Tests* T3 fails the build for every missing entry, on purpose (rule 9 of the
   onboarding: no check is weakened).

## Purpose

Every Holm window draws its controls from one small set of widgets that look as in 2.10.1, can be named by a screen
reader and, in the Holm window, used by keyboard. Every visible text comes from one catalogue in the user's language,
and is drawn with the same fonts on Windows and Linux. Text fields accept every way of typing, including input methods
for Chinese, Japanese and Korean.

## Features

| Feature | Where it is explained |
| --- | --- |
| OVL-044 Languages | *Steps* 1 to 3 (choice and catalogue), *Limits* |
| OVL-051 Keyboard and screen-reader access to notch controls | *Steps* 6 (names), 7 (keyboard, behind `NOTCH_KEYBOARD`) |
| DSN-033 Buttons, rows and pills in the notch | *Steps* 4 (widget table, pointer state table), 6 |
| DSN-034 Slider and progress bar | *Steps* 4, slider rules; 6 |
| DSN-035 Switch | *Steps* 4, switch rules; 6 |
| DSN-036 Battery symbol | *Steps* 4, battery rules |
| DSN-037 Equaliser and volume bar | *Steps* 4, equaliser rules |
| DSN-039 Fonts and text | *Steps* 5 |
| DSN-041 Shared pieces of the Holm window | *Steps* 4, Holm window pieces |
| HUB-030 Hub by keyboard and with a screen reader | *Steps* 6 and 7 |

The colours, corner radii and fine measures of every widget per design are `look.md`'s and the chapter's *Drawing
measures*; this document says how the widgets behave and which numbers they take from the design.

## State

| What | Owner | On disk | At the end of the program |
| --- | --- | --- | --- |
| `Language` setting (`system`, `en`, `de`, `es`, `it`, `fr`, `gsw`) | core, area `Look` | `settings.json`, member `Language` (`formats-files.md`) | kept |
| Active language (one of the six, resolved once at start) | `holm-view`, a value set by the program before the first view update | no | lost |
| Text catalogue: one table per language, key = text id | `holm-view`, compiled into the program | no (inside the program) | — |
| Widget pointer state per widget (S1) | `holm-ui` | no | lost |
| Focus: which widget of which window has it, and whether it came from the keyboard (S2) | `holm-ui` | no | lost |
| Composition: text being composed by an input method, and its cursor (S3) | `holm-ui`, inside the text field | no | lost; the draft is the owning area's |
| Accessibility tree per window | `holm-ui`, built only while a screen reader is connected | no | lost |
| Font set: three built-in families, two system lists, the icon font | `holm-ui`, loaded once | built-in fonts inside the program; system fonts read only | lost |

The language is read once at start and never changes in a run: a new choice applies after the restart of OVL-043
(`look.md`). This keeps one rule: a finished string in a view model (architecture 5.1) never has to be built again.

## Inputs and outputs

This document adds no `Event` or `Effect`. It works inside `holm-ui` and `holm-view`:

| Direction | Type | Meaning |
| --- | --- | --- |
| in | view updates of every area (`view-models.md`) | finished strings, numbers already formatted, plus for each control a `Name` (text id resolved) and a role |
| in | window input from `winit`: pointer, keys, `Ime` events, focus in and out | raw input of a Holm window |
| in | `accesskit` action requests (`Focus`, `Click`, `SetValue`, `Increment`, `Decrement`) | the screen reader acts on a control |
| out | `Intent`s of the owning area, for example `Setting::Set(name, value)`, `Media::Seek`, `Notch::FieldFocused { by_user }`, `Notch::Typed`, `Notch::FieldLeft` (`events-and-effects.md`, `overlay-window.md`) | what the user did; a widget never decides |
| out | the accessibility tree update to `accesskit` | names, roles, values, states |
| out | pixels to the presenter (architecture 5.2) | drawing |

The core formats every text. Rule: **no string is built in the UI**, except the screen reader names of 6.3, which are
built from catalogue templates with values the view model already carries.

## Steps

### 1. Choosing the language (start)

1. The program reads `settings.json` before the first view update (`storage.md`). `Language` is taken as written.
2. If it is `system`, missing or not one of the six codes, the program asks the platform for the system language:
   Windows the user's interface language, Linux the variables of conflict 3. Only the first part before `_`, `-`, `.`
   or `@` counts, in lower case. `C` and `POSIX` count as `en`.
3. If the result is one of `en`, `de`, `es`, `it`, `fr`, `gsw`, it is the active language; else English. A written but
   unknown code (`"xx"`) gives English, not the system language (SET-027 acceptance).
4. The setting is never rewritten by this choice: `system` stays `system`, `xx` stays `xx`.
5. The message about a failed settings load (SET-002) uses the system language of step 2, because the setting
   could not be read.

### 2. The catalogue

1. Every visible text has a **text id**: a constant in `holm-view`, one file per area (architecture 2.6). The English
   text is part of the id's entry, so English never needs a lookup that can fail.
2. The five other languages are tables `id -> text`. Their first content is the 2.10.1 translation of the same English
   text (1163 entries per language), so a German user reads the same words as before. Texts the chapters list as
   "English in every language" get new entries (conflict 4).
3. A template has numbered holes `{0}`, `{1}`, as in the chapters (`"{0} is taken by another app"`). Filling a hole
   inserts the value's text unchanged. A template whose translation lacks a hole or has an extra one is refused by T3 at
   build time, never at run time.
4. Lookup at run time: the active language's entry; if missing, the English text (OVL-044: "never an empty text").
5. Names of designs stay English (R8); they are not ids.
6. Dates: names of days and months come from the catalogue (7 + 12 entries, short and long, per language), in the
   order of the language: `de`, `gsw`, `es`, `it`, `fr` day before month, `en` month before day. The clock has 24
   hours in every language (TLA-009). Percentages are written `24%` in every language, without the region's form.
   No locale library is used: six languages need 38 entries, and the region must not change anything (OVL-044).
7. New ids of `first-start.md` (*proposals*; each needs all six languages): `first.already-running` (three texts),
   `first.lock-lost`, `first.no-window`, `first.store-offer`, `first.store-both`, `first.store-failed`, and
   `first.backup-failed` with its five causes; buttons *Use it* and *Start new*. There is no `first.folder-problem`: the
   texts of `storage.md` S6 are used.

### 3. The language list in Settings

Seven entries, in this order and with these fixed labels, in every language: the translation of "System default",
"English", "Deutsch", "Español", "Italiano", "Français", "Schwiizerdütsch". Choosing one sends
`Setting::Set(Language, code)`; the restart banner is `look.md`'s (OVL-043).

### 4. The widget set

Every widget is drawn by `holm-ui` from the design of `holm-view`. "Ink `NN`" is the design's ink colour with alpha
`NN` (hex), as in the chapter.

| Widget | Role for the screen reader | Used in |
| --- | --- | --- |
| Button (notch), DSN-033 | button | tool bar, player, timer, shelf, clipboard |
| Row (notch), DSN-033 | button | lists in the notch |
| Pill (notch), DSN-033 | button | actions on cards |
| Slider / progress bar, DSN-034 | slider (progress bar: progress indicator, no actions) | volume, seek, timers |
| Switch, DSN-035 | switch, with checked state | settings rows |
| Battery symbol, DSN-036 | image, name "Battery {0}%" (translated) | notch, devices |
| Equaliser and volume bar, DSN-037 | equaliser: hidden from the reader; volume bar: label with the shown text | closed notch, volume peek |
| Holm window button, text field, icon tile, face, rank pill, question card, DSN-041 | button; text input; image; image with the person's name; label; dialog | every hub page |
| Text, list with scrolling, menu, tooltip, picture | label; list; menu with menu items; tooltip; image | everywhere |

**Notch buttons, rows, pills (DSN-033).** Button: see-through, ink `1F` under the pointer, ink `33` pressed, content
scaled to 86 % while pressed. Row: ink `14` at rest, `24` under the pointer, `33` pressed, content 98 %; instrument
layout: a hairline on top instead of a surface, ink `0D` under the pointer, `1A` pressed. Pill: 26 px high, at least
54 wide, text 12 px semibold with 12 px at each side, 82 % opacity under the pointer, 94 % size while pressed. The
open tool's button stays lit with ink `29` (Frutiger Aero: the glossy selected surface). Disabled content is drawn at
30 %. They act on letting go of the left button inside them; letting go outside cancels (state table S1).

**Slider (DSN-034).** A rounded bar 4 px thick, 7 px while pointed at or dragged, in a control 16 px high, normally
100 wide. Empty part ink `38`; filled part ink or the colour of its use. Value `v` from 0 to 1 =
`clamp((x - left) / width, 0, 1)`. Pressing sets `v` and starts a drag; moving reports `v`; letting go reports the
final `v` once. Each use says whether it acts during the drag (volume) or only at the end (seek): the view model
carries `live: bool`. Leaving the bar during a drag does not end it (the pointer is captured). If the drag is
interrupted (the window loses the pointer capture, or the view update removes the slider), the last reported value
counts and is sent as final. Empty shows no fill; otherwise the fill is at least as long as the bar is thick. Prism
Glass knob and winter frost are `look.md` and `winter-and-verity.md`. As a progress bar it has no pointer handling.

**Switch (DSN-035).** Sizes per layout are the chapter's (Classic 40×24 with a 20 px knob; Instrument 32×18 outline
1.5 px, square 11 px knob; Prism Glass 34×11 rail and 23×21 lens; Frutiger Aero glossy, off `5584A0`). It slides in
240 ms with a small overshoot (the spring of `motion.md`); with animations off it changes at once. The whole settings
row flips it; a button inside the row does not (HUB-005). Knob colour: white, unless the contrast of white against the
toggle colour is under 1.3, then `0B0B0C`. Contrast is the usual ratio `(L1 + 0.05) / (L2 + 0.05)` of relative
luminances, the same formula `look.md` uses.

**Battery (DSN-036).** 25×12: outline 21×11, corners 3.2, ink `73`; tip 1.8×4; fill 8 px high, 2 px inside the outline,
corners 1.6, length `max(2, 18 × p / 100)` px with `p` clamped to 0..100. Colour: charging green `30D158` with the white
bolt outlined black 0.9 px (path in the chapter); else `p <= 20` red `FF453A`; else ink. Charging wins.

**Equaliser and volume bar (DSN-037).** Four bars 3×14 px growing from their middle; motion is `media.md`'s (MED-008).
With animations off they stand at 45, 85, 60 and 75 % of their height. They are drawn moving only while visible and
the notch is at rest. Speaker symbol in four steps: muted or under 0.5 %, under 34 %, under 67 %, louder; the text is
the percentage or the translation of "Muted".

**Holm window pieces (DSN-041).** Button at least 32 px high, 12 px semibold, 14 px at each side; the main one in the
accent colour with whichever of black or white text reads better; 82 % opacity under the pointer, 40 % disabled.
Text field: hint in the faint colour, accent border while focused. Icon tile 30 px, corners 27 %, symbol 47 %. Face:
picture or initials at 38 % of its size, black or white by the better contrast. Rank pill "Dev" (accent) or "Admin"
(gold) beside the name, ring of a twentieth of the face size, at least 2 px. A long name is cut by visible characters
(`unicode-segmentation`) and ends in "…"; the rank pill keeps its place. The fine measures are the chapter's.

### 5. Fonts and drawing text (DSN-039)

1. Built-in, loaded from the program at start: Inter (`sans`), IBM Plex Mono (`plex`), Spectral (`spectral`), Holm
   Icons (`look.md`). Their licence files ship next to the program.
2. `mono`: the first installed of Cascadia Mono, Consolas, Menlo, DejaVu Sans Mono, Liberation Mono. `serif`: the first
   of Georgia, Cambria, DejaVu Serif, Liberation Serif. If none is installed, `sans` is used. The five designs Paper,
   Terminal, Dot Matrix, Hardware and Pocket therefore look different on the two systems; that is accepted.
3. One-time codes always use IBM Plex Mono.
4. Fallback: for a character the chosen font lacks, `parley` asks the system's fonts (Windows: the system font list;
   Linux: fontconfig through `fontique`). Built-in fonts are always asked first. The rule tested is: a character the
   system can show never shows as an empty box.
5. Text is drawn greyscale-antialiased, without hinting, glyphs placed where the layout puts them, on both systems.
6. Right-to-left text and mixed text (an Arabic name in a German sentence) is laid out by `parley` in its own order.
   Control and direction marks are already removed from names by the core (`look.md`, cleaned text of `holm-base`).
7. Emoji: colour glyphs from the system's emoji font (Windows Segoe UI Emoji, Linux the fontconfig choice).

### 6. Screen reader (HUB-030, OVL-051, DSN-033..035)

1. `holm-ui` builds an `accesskit` tree per window, **only after** the adapter reports that a screen reader asked for
   it. Without one no tree exists, so a normal user pays nothing at rest.
2. Every control has a name. Order of sources: its label; else its tooltip text; else a name text id the view model
   carries. A control with none of the three fails test T5; there is no run-time fallback.
3. Names with values, all from the catalogue: slider "{name}" with value "{0}%"; switch name plus checked state, which
   the reader says as on or off in its own language; play button "Play" or "Pause" by state; sidebar entry its page
   name, "{0} unread" when it has a badge, and the selected state for the open page; ring "{tool} usage {percent}"
   (AI-021, unknown: "–"); reminder remove "Remove reminder: {0}".
4. The notch controls named (OVL-051): each tool button, sleep, shuffle, previous, play or pause, next, repeat, clear
   notifications, timer pause and stop, clear shelf, clear clipboard list, Bluetooth, output, mute, AI button,
   remove reminder. Previous, play and next also get tooltips with the same text.
5. Every view update that changes a name, value or state sends the changed nodes to `accesskit` in the same frame.
6. Actions from the reader become the same intents as a click: `Click` = a click; `SetValue`, `Increment`,
   `Decrement` on a slider = one final value; `Focus` moves the focus.
7. The notch window must not take the keyboard because the reader focuses a notch control: the reader reads it by
   pointer or by its own review cursor (OVL-001 and OVL-033 stay as `overlay-window.md` says).

### 7. Keyboard and focus (HUB-030; notch part of OVL-051)

1. **Focus order** is the order of the view model: in the Holm window sidebar top to bottom, header buttons left to
   right, page top to bottom and left to right, footer. Tab moves forward, Shift+Tab back, wrapping at the ends.
2. Space or Enter acts on a focused button, row, pill or switch. On a slider: conflict 2. Enter in a single-line field
   does what its view model says (for example *Apply* in Profile, HUB-005; send in Chat, `chat.md`).
3. The focus ring is drawn only when the focus came from the keyboard (S2 `Keyboard`); a click focuses without a ring.
   The ring is 2 px in the accent colour outside the control, with the control's corners plus 2.
4. An open question card or the lock screen keeps the focus inside itself: Tab wraps within it, and the page behind
   cannot be focused. On closing, the focus goes back to the control that opened it, or to the first of the page if
   that is gone.
5. When the page changes, the focus goes to the first control of the new page, without a ring unless the change came
   from a key.
6. Notch (only with `NOTCH_KEYBOARD`): only when the notch was opened by the shortcut and holds the keyboard
   (`overlay-window.md`, S4 `Held` or `Asked`), Tab enters the tool bar at its first button. When opened by the
   mouse the notch never takes the keyboard for this.
7. Escape, Alt+Left and the back keys stay as HUB-005 and OVL-033 say; this document does not catch them.

### 8. Text fields and input methods

1. The field is `parley`'s `PlainEditor`: selection, word movement (Ctrl+Left/Right), Home/End, Ctrl+A, copy, cut and
   paste through the window's clipboard (`winit` gives no clipboard; the program wires the platform clipboard to the UI
   as a trait the UI declares, like the presenter of architecture 5.2).
2. While the field is focused the UI turns on input-method events of the window and tells the system where the cursor
   is (`ime_cursor_area`), so the candidate window appears beside it.
3. Composing text (S3) is shown underlined in the field and is **not** part of the draft: no `Notch::Typed`, no
   `Chat::Send`, no length check counts it. Enter while composing goes to the input method, not to the field's action.
4. A commit inserts the text at the cursor and then counts as typing (`Notch::Typed`).
5. Every draft change is sent to the owning area as its intent; the length limits are the area's.

**S1 pointer state of a button, row, pill, switch or slider.** Events: E1 pointer enters, E2 pointer leaves, E3 left
press inside, E4 left release inside, E5 left release outside, E6 the window loses the pointer (capture lost, window
hidden), E7 the view update disables or removes the widget, E8 another button pressed.

| State \ Event | E1 | E2 | E3 | E4 | E5 | E6 | E7 | E8 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Idle` | `Hover` | `Idle` | `Pressed` (slider: `Dragging`, value sent) | `Idle` | `Idle` | `Idle` | `Disabled` | `Idle` |
| `Hover` | `Hover` | `Idle` | `Pressed` (slider: `Dragging`) | `Hover` | `Hover` | `Idle` | `Disabled` | `Hover` |
| `Pressed` | `Pressed`, drawn pressed | `Pressed`, drawn as hover | `Pressed` | act once, `Hover` | cancel, `Idle` | cancel, `Idle` | cancel, `Disabled` | `Pressed` |
| `Dragging` (slider) | `Dragging` | `Dragging` | `Dragging` | final value, `Hover` | final value, `Idle` | last value as final, `Idle` | last value as final, `Disabled` | `Dragging` |
| `Disabled` | `Disabled` | `Disabled` | `Disabled` | `Disabled` | `Disabled` | `Disabled` | stays, or `Idle` when enabled again | `Disabled` |

**S2 focus of a window.** Events: F1 Tab or Shift+Tab, F2 click on a focusable control, F3 page change, F4 question
opens, F5 question closes, F6 the focused control vanishes from the view model, F7 the window loses system focus.

| State \ Event | F1 | F2 | F3 | F4 | F5 | F6 | F7 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `None` | first control, `Keyboard` | that control, `Pointer` | `None` | first control of the question, `Pointer` | `None` | `None` | `None` |
| `Pointer(c)` | next of `c`, `Keyboard` | that control, `Pointer` | first of page, `Pointer` | first of the question, `Pointer`, `c` remembered | — cannot happen outside a question; stays | next control after `c`'s place, `Pointer` | `Pointer(c)`, no ring drawn |
| `Keyboard(c)` | next of `c`, `Keyboard` | that control, `Pointer` | first of page, `Keyboard` | first of the question, `Keyboard`, `c` remembered | — as left | next control after `c`'s place, `Keyboard` | `Keyboard(c)`, ring hidden until the window has focus again |
| inside a question | next inside the question | inside: that control; outside: ignored | ignored | — only one question at a time | remembered control, or first of page | next inside the question | kept |

**S3 composition of a text field.** Events: I1 input method starts, I2 preedit changes, I3 commit, I4 input method ends
without commit, I5 the field loses focus, I6 Enter or Escape.

| State \ Event | I1 | I2 | I3 | I4 | I5 | I6 |
| --- | --- | --- | --- | --- | --- | --- |
| `Plain` | `Composing("")` | `Composing(text)` | insert, `Plain` | `Plain` | `Plain` | field's action (Enter) or the window's (Escape) |
| `Composing(t)` | `Composing(t)` | `Composing(new)` | remove `t`, insert committed, `Plain` | remove `t`, `Plain` | remove `t`, `Plain`, input method told to reset | to the input method, no field action |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| 1 | The platform gives no system language | English | the setting as written | next start |
| 2 | An entry is missing in a translation | the English text | — | never; T3 prevents it in a release |
| 5 | A built-in font cannot be loaded (damaged program) | the program does not start; `error.log` line with code `HM-UI-FONT` (`events-and-effects.md`, `Log`) | everything on disk | next start |
| 5 | No `mono` or `serif` font installed | text in Inter | — | next start |
| 5 | No system font has a character | the font's missing-glyph box for that character only | — | — |
| 6 | The screen reader adapter fails to start (Linux: no accessibility bus) | Holm works without a reader; `diag.log` line `HM-UI-A11Y` | — | when the reader asks again |
| 7 | The focused control vanishes | focus moves as in S2 F6 | — | — |
| 8 | The input method stops in the middle of a composition | the composed text vanishes (S3 I4), the draft is unchanged | the draft | — |
| 4 | A slider drag is cut by a hidden window | the last value is applied (S1 E6) | the value | — |

## Limits

| What | Value | Why |
| --- | --- | --- |
| Languages | 6 (`en`, `de`, `es`, `it`, `fr`, `gsw`) plus `system` | OVL-044, SET-027 |
| Entries per language at the start | 1163 taken from 2.10.1, plus new ones | OVL-044 |
| Slider control | 16 px high, bar 4 px, 7 px active, normally 100 wide | DSN-034 |
| Switch slide | 240 ms | DSN-035, HUB-005 |
| Knob contrast threshold | 1.3 | DSN-035 |
| Battery red | 20 % and below, not charging | DSN-036 |
| Pressed scales | 86 % button, 98 % row, 94 % pill | DSN-033 |
| Focus ring | 2 px, accent | this document (HUB-030 asks only "visibly marked") |
| Settings rows | at least 40 px, 56 with help text | HUB-005 |
| Accessibility tree | built only while a reader is connected | cost at rest |

## Windows and Linux

| Topic | Windows | Linux |
| --- | --- | --- |
| Screen reader | Narrator, through UI Automation (`accesskit_winit`) | Orca, through AT-SPI on the accessibility bus (`accesskit_unix` with `zbus`, the `async-io` executor) |
| System language | the user's interface language | conflict 3 |
| Font fallback | system font list | fontconfig through `fontique` |
| Emoji font | Segoe UI Emoji | the fontconfig choice; if none is installed, the box of step 5.5 |
| Input methods | IMM / TSF through `winit` | XIM through `winit` (IBus and Fcitx offer XIM); under XWayland whatever the compositor passes on (not tried) |
| System fonts of five designs | Consolas, Georgia, Cambria | DejaVu, Liberation |

Nothing is hidden on either system. Where no reader or input method runs, those parts are simply never used.

## Tests

| Test | Proves | Needs a real system |
| --- | --- | --- |
| T1 language choice: `"xx"` gives `en`; `system` with Portuguese gives `en`; `de` gives German; `gsw` gives Swiss German | OVL-044, SET-027 acceptance | no (scripted platform) |
| T2 German pass: the start page, the timer menu and the display list are rendered with `de`; no shown string equals its English text, except names of designs and the fixed labels of step 3 | OVL-044 acceptance | no |
| T3 catalogue check at build time: every id has all five translations; every translation has the same holes as the English | OVL-044, R8 | no |
| T4 S1 table: press at 25 % of a 100 px slider, drag to 60, release: values on the way, 0.60 once at the end; press and release outside on a button: no intent | DSN-034, DSN-033 acceptance | no |
| T5 every control in every self-test view model has a name; the play button's name is "Play" or "Pause" in the active language; volume says "Volume" and the percentage | DSN-033, DSN-034, OVL-051 | no (tree checked as data) |
| T6 switch: focused row plus Space flips it; tree says name and on/off before and after | DSN-035, HUB-030 acceptance | no |
| T7 knob: accent `FFFFFF` in Classic gives knob `0B0B0C`; all built-in designs and the eight accent dots keep white | DSN-035 acceptance | no |
| T8 battery: 20 % red, 21 % ink, 5 % charging green with bolt | DSN-036 acceptance | no |
| T9 equaliser: animations off, two frames are identical; 0 % shows the crossed speaker; muted shows "Muted" | DSN-037 acceptance | no |
| T10 Tab through the hub reaches every sidebar entry, Enter opens it; a question keeps the focus | HUB-030 acceptance | no |
| T11 Neon main button cyan with near-black text; yellow face has black initials | DSN-041 acceptance | no (picture comparison, architecture 5.3) |
| T12 Blueprint without Plex installed still draws Plex; a name with emoji and Cyrillic shows no box | DSN-039 acceptance | yes, both systems' fonts |
| T13 notch opened by shortcut, Tab and Enter open the first tool (only with `NOTCH_KEYBOARD`) | OVL-051 acceptance, second part | no |
| T14 Narrator and Orca read the notes button by pointer, and "Animations" with on/off | OVL-051, HUB-030 | yes, by hand, once per release on both systems |
| T15 German and Japanese input in a text field: composing text is not sent; Arabic text keeps its order | step 8, architecture 5.5 | yes, both systems |

## Not in this document

- Colours, contrast, designs, accent, the icon font and its symbols, the restart after a language change: `look.md`
  (OVL-043, DSN-040).
- Springs and their timing: `motion.md`. Winter decorations on widgets: `winter-and-verity.md`.
- Which keys the notch takes and when it holds the keyboard: `overlay-window.md` (OVL-001, OVL-033).
- Back navigation and Escape in the hub: `hub.md` (HUB-005). The fields and limits of each page: their owners.
- Which texts exist and their English wording: the feature chapters; this document only says how they are stored and
  looked up.
- Left open: mouse wheel on sliders (DSN-034 records it as missing and nobody asked for it); the order of system
  fonts for fallback beyond "built-in first" (DSN-039 leaves it unspecified).
