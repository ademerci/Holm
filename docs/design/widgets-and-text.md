# Widgets and text

Conflicts for the planner:

1. **Keyboard in the notch.** OVL-051 gives an acceptance line for Tab and Enter in the notch, but rule R7 of
   `open-decisions.md` says the notch gets names in the first version and keyboard control after it. This document
   designs both and builds the notch keyboard behind one constant `NOTCH_KEYBOARD` in `holm-view`, `false` in the first
   release. The acceptance line "Tab and Enter open the first tool" is therefore tested only when the constant is `true`.
2. **New texts need translations.** R8 makes every language complete, and other documents add texts that 2.10.1 never
   had. Rule of this document (*proposal*): whoever adds a text writes its English and all five translations in the same
   change, so test T3 passes only when all six exist (no check is weakened). No chapter names
   who reviews them as a speaker of the language; that is a question for the owner and does not stop the build.
3. **Timers of the UI.** Architecture 3.5 puts every timer in the scheduler of the core. The tooltip delay, the submenu
   delay and the caret blink are only drawing and would need new messages for each pointer rest. This document keeps them
   in `holm-ui`, which hands the program a deadline (*Steps* 4, *UI deadlines*).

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
| Text catalogue: one table per language, key = the English text | `holm-view`, compiled into the program | no (inside the program) | — |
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
| in | view updates of every area (`view-models.md`) | finished strings, numbers already formatted; for a control without a visible label or tooltip also a name, a finished string like the others |
| in | window input from `winit`: pointer, keys, `Ime` events, focus in and out | raw input of a Holm window |
| in | `accesskit` action requests (`Focus`, `Click`, `SetValue`, `Increment`, `Decrement`) | the screen reader acts on a control |
| in | one-shot `Pasted { field, text }` (step 8.6), `field: FieldId` | the answer to a paste |
| in | the program's call `close_menus()` (*Menus*) | the core asked for it with `CloseMenu` |
| out | calls of the trait `Popups` (*Menus*) | a menu, panel or tooltip window is wanted or finished with |
| in | `add_window(event_loop, WindowId, &Window)`: the program's call for each window it creates itself, before it is first shown (6.1); not for menu, panel and tooltip windows | `holm-ui` sets up the screen reader adapter for it |
| in | the screen reader adapter's events, which arrive through the event loop (the program gives `holm-ui` the loop's proxy at start) | a reader asks for the tree or for an action |
| out | `next_deadline()` (*UI deadlines*) | when the event loop must wake `holm-ui` again |
| out | `Intent`s of the owning area, for example `Hub::Apply`, `Hub::SetLanguage(code)`, `Media::SeekDrag`, `Clipboard::Put(text)`, `Clipboard::PasteInto(field)`, `Notch::FieldFocused { by_user }`, `Notch::Typed`, `Notch::FieldLeft` (when each is sent: 8.8), `Notch::Escape` (to the area `Overlay`) (`hub.md`, `media.md`, `tools.md`, `overlay-window.md`) | what the user did; a widget never decides |
| out | the accessibility tree update to `accesskit` | names, roles, values, states |
| out | pixels to the presenter (architecture 5.2) | drawing |

The core formats every text that holds a value or depends on state. Fixed labels (a button's "Apply", a month name in a
list) the UI looks up itself in `holm-view`. Rule: **the UI never joins pieces of text by hand.** Where it has to build a
text (the names of 6.3 and of the battery, the volume bar's percentage, the menus that `media.md` has the UI build), it
fills a catalogue template with values the view model already carries.

## Steps

### 1. Choosing the language (start)

1. The program reads `settings.json` before the first view update (`storage.md`). `Language` is taken as written. The
   language comes from this first read and stays for the run; a later read that succeeds where the first one failed
   changes it only at the next start.
2. If it is `system` or missing, the program asks the platform for the system language: `locale()` of the `Locale`
   trait and takes the interface language it returns, on Windows the user's interface language (the first of the three
   values of `platform-windows.md`, step 28), on Linux the first non-empty of
   `LC_ALL`, `LC_MESSAGES`, `LANG` (`platform-linux.md`, F.11; an empty variable is skipped). Only the first part before
   `_`, `-`, `.` or `@` counts, in lower case (this is the chapter's "two-letter language"; `gsw`, with three letters,
   is one such part): `de-CH` gives `de`, and `gsw` is chosen only if the system itself says
   `gsw` (`gsw-FR`, Alsatian, therefore gives Swiss German too, as in 2.10.1). `C` and `POSIX` count as `en`. A written value is compared exactly; anything else than the six codes and
   `system` (`"xx"`, `"DE"`) is not sent to the system.
3. If the result, or the written code, is one of `en`, `de`, `es`, `it`, `fr`, `gsw`, it is the active language; else
   English. A written but unknown code thus gives English, not the system language (SET-027 acceptance).
   The program loads the `Catalogue` of this language (a type of `holm-view`) and hands it to
   `holm_view::set_catalogue` once, before the core starts; unset means English. Core and UI look texts up with
   `holm_view::t(english)` and fill templates with `holm_view::fill(template, values)`. A test uses
   `holm_view::with_catalogue(catalogue, closure)`, which replaces the catalogue for the current thread only, so tests of
   several languages and a marked test catalogue run in one process.
4. The setting is never rewritten by this choice: `system` stays `system`, `xx` stays `xx`.
5. The message about a failed settings load (SET-002) uses the system language of step 2, because the setting
   could not be read.

### 2. The catalogue

1. Every visible text is a constant in `holm-view`, one file per area (architecture 2.6), and its **text id is the
   English text itself**, as in 2.10.1. Each file lists its constants in one list, so T3 can walk all of them.
2. The five other languages are five JSON files, each one flat object `{"English text": "translation"}` in UTF-8 (a
   byte order mark is accepted), parsed once when the catalogue is loaded:
   `assets/lang/de.json`, `es.json`, `it.json`, `fr.json`, `gsw.json` (`assets/` as in `look.md` S12). They start as
   **unchanged copies of the five translation files of the tag `v2.10.1`** (1163 entries each; JSON files named French,
   German, Italian, Spanish and SwissGerman, one of each; all five have the same keys), so a German user reads the same
   words as before. Nobody translates them anew. The tag is in the public repository (`git fetch origin tag v2.10.1`); the
   files are found by name with `git ls-tree -r --name-only v2.10.1`, read with `git show v2.10.1:<path>` and committed
   under the new names by whoever writes the catalogue, as the first piece of that work.
   New entries are added to these files (conflict 2). That covers texts 2.10.1 showed in English in every language,
   templates for titles it joined from parts, and the new texts the design documents name.
3. A template has numbered holes `{0}`, `{1}`, as in the chapters (`"{0} is taken by another app"`). Where a chapter or
   design document writes a hole as a name (`{name}`, `{n}`, `{title}`), the catalogue text has a number instead,
   counted from 0 in the order the holes stand in the English text. Some copied entries write a hole with a number format
   (`{0:N0}`, `{0:0}`): it is filled like `{0}`, the value arrives already formatted. Filling a hole
   inserts the value's text unchanged. A template whose translation lacks a hole or has an extra one is refused by T3 at
   build time, never at run time.
4. Lookup at run time: the active language's entry; if missing, the English text (OVL-044: "never an empty text").
5. Names of designs stay English (R8); they are not ids.
6. Dates: names of days and months are a fixed table in `holm-view`, below; they are what 2.10.1 took from the
   system's culture data for Holm's language (printed with .NET 10 on Windows; `gsw` as `gsw-CH`). The order of day
   and month follows the language (patterns in `tools.md`). The clock has 24 hours in every language (TLA-009).
   Percentages are written `24%` in every language, without the region's form. No locale library is used: the table
   has 38 entries per language, and the region must not change anything (OVL-044).

| Lang | Days, Sunday first: long / short | Months: long / short (the short form beside a day number) |
| --- | --- | --- |
| `en` | Sunday Monday Tuesday Wednesday Thursday Friday Saturday / Sun Mon Tue Wed Thu Fri Sat | January February March April May June July August September October November December / Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec |
| `de` | Sonntag Montag Dienstag Mittwoch Donnerstag Freitag Samstag / So Mo Di Mi Do Fr Sa | Januar Februar März April Mai Juni Juli August September Oktober November Dezember / Jan. Feb. März Apr. Mai Juni Juli Aug. Sept. Okt. Nov. Dez. |
| `es` | domingo lunes martes miércoles jueves viernes sábado / dom lun mar mié jue vie sáb | enero febrero marzo abril mayo junio julio agosto septiembre octubre noviembre diciembre / ene feb mar abr may jun jul ago sept oct nov dic |
| `it` | domenica lunedì martedì mercoledì giovedì venerdì sabato / dom lun mar mer gio ven sab | gennaio febbraio marzo aprile maggio giugno luglio agosto settembre ottobre novembre dicembre / gen feb mar apr mag giu lug ago set ott nov dic |
| `fr` | dimanche lundi mardi mercredi jeudi vendredi samedi / dim. lun. mar. mer. jeu. ven. sam. | janvier février mars avril mai juin juillet août septembre octobre novembre décembre / janv. févr. mars avr. mai juin juil. août sept. oct. nov. déc. |
| `gsw` | Sunntig Määntig Ziischtig Mittwuch Dunschtig Friitig Samschtig / Su. Mä. Zi. Mi. Du. Fr. Sa. | Januar Februar März April Mai Juni Juli Auguscht Septämber Oktoober Novämber Dezämber / Jan Feb Mär Apr Mai Jun Jul Aug Sep Okt Nov Dez |

7. New texts of `first-start.md` (*proposals*; each needs all six languages). The names `first.…` are that document's
   labels, not catalogue keys: the key is the English text, as for every text. They are `first.already-running` (three texts),
   `first.lock-lost`, `first.no-window`, `first.store-offer`, `first.store-both` (a question), `first.store-failed`, `first.store-gone` ("The data of the Microsoft Store version is no longer there."), `first.not-yet`, and
   `first.backup-failed` with its five causes; buttons *Use it*, *Start new*, *Use the Store data* and *Keep this data*. There is no `first.folder-problem`: the
   texts of `storage.md` S6 are used. Further new texts: those `look.md` S1 and S6 name (among them the four
   replaced descriptions of S1 step 6 and "The chosen design could not be loaded."), the names of the eight accent
   dots, "Sky colours need a design with cover colours.", "Holm couldn't save the design.", "Replace the design
   “{0}”?", "Replace", "Cancel", and "An app is using the microphone" beside the camera line
   (`notifications.md`).
8. New texts of `relay.md`. All four are *proposals* **awaiting the owner's wording**; each needs all six languages.
   “Messages can't be sent right now. Please update Holm.” (`relay.stopped`); “Holm can't fetch your messages right
   now. It tries again tomorrow.” (`relay.locked`); “The relay isn't letting messages from this network through.”
   (`relay.cutoff`, chat); “Messages from this computer don't get through at the moment. Contact the Holm team:
   holmnotch.ch” (`relay.cutoff`, friends page). The names `relay.…` are log causes, not catalogue keys.

### 3. The language list in Settings

Seven entries in this order. The first label is the catalogue text "System default", looked up like every text. The six
others are not looked up and read the same in every language: "English", "Deutsch", "Español", "Italiano", "Français",
"Schwiizerdütsch". Choosing one sends
`Hub::SetLanguage(code)`; the restart banner is `hub.md`'s (HUB-019, OVL-043).

### 4. The widget set

Every widget is drawn by `holm-ui` from the design of `holm-view`, only through the small drawing module of
architecture 5.4, so the choice of painter does not touch a widget. "Ink `NN`" is the design's ink colour with alpha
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
| Check box (Start page, Updates, account consent) | check box, with checked state | hub |
| Choice: language entry with a tick, design tile, colour dot | radio button, checked = the chosen one; name = language label, design name, colour name | hub |
| Chip (reaction, tool chip, device or friend chip) | button | chat, Start page, notch |
| Chat bubble; draggable Start page row | list item; name = sender, text and state, or the section's name | chat, Start page |
| Password field | password input; the value is never given to the reader | lock screen, lock page, account |
| Sidebar entry, header button (Holm window) | button; the open page's entry has the selected state | hub |
| Selectable text: read-only text that can be marked | label | the text of a chat bubble (`chat.md` P1) |
| Link: underlined accent text that acts like a button | link | the release page on the Updates page (HUB-020) |
| Text, scrolling list, menu, tooltip, picture | label; list; menu with menu items; tooltip; image (a clickable picture is a button with a name) | everywhere |
| AI ring; cover and title that open the player (MED-028) | button; name of 6.3, or "Open the player" | notch |
| Ring drawn around the update button (`update.md`) | no node of its own; it is part of that button | hub |

A choice, a chip, a link and a sidebar entry are buttons to the pointer (state table S1). A **chat bubble** is not: a
single click does nothing, a double click toggles the heart (`chat.md` P4; on a word it also marks the word), and a right
click opens its menu. A right click acts when the right button is let go inside the control it was pressed on.
**Selectable text** marks by dragging, word by double click, all by triple click, within that one text; marking in
another text or a press elsewhere ends it. Ctrl+C and Ctrl+A act on the text last pressed; a copy sends
`Clipboard::Put`. Chat text holds no clickable links, as in 2.10.1. A Start page row is moved by dragging from
4 px (`hub.md` S6.6); without a mouse its arrow, eye and mirror buttons do the same. A **check box** is a 20 px box, in
the accent colour with a tick when checked, its label beside it and part of it (*proposal*; the chapter has no measures,
the picture comparison decides).

**Pointer shape.** The arrow everywhere, except: a text bar over text fields, password fields and selectable text; a
hand over the Holm window's buttons, sidebar entries, header buttons, links, switch rows, check boxes, choices, chips and
clickable rows and tiles (as 2.10.1); in the notch a hand only where a chapter or design document says so for that piece
(AI usage, cover and title, large clock, shelf, weather, Verity, winter), so notch buttons, rows and pills keep the
arrow. Over anything disabled, the arrow (*proposal*). Resize and drag shapes are their owners'.

**Notch buttons, rows, pills (DSN-033).** Button: see-through, ink `1F` under the pointer, ink `33` pressed, content
scaled to 86 % while pressed. Row: ink `14` at rest, `24` under the pointer, `33` pressed, content 98 %; instrument
layout: a hairline on top instead of a surface, ink `0D` under the pointer, `1A` pressed. Pill: 26 px high, at least
54 wide, text 12 px semibold with 12 px at each side, 82 % opacity under the pointer, 94 % size while pressed. The
open tool's button stays lit with ink `29` (Frutiger Aero: the glossy selected surface). Disabled content is drawn at
30 %. They act on letting go of the left button inside them; letting go outside cancels (state table S1).

**Tool bar (OVL-032, TLA-001).** Classic layout: buttons 32×32 with 2 px at each side; with more than 9 visible buttons
0 px. Instrument layout: words, 28 px high, 4 px at each side of the word; more than 9: 2 px. If the bar is still wider
than its room (the space between clock and weather in Classic), the whole bar is scaled down evenly until it fits; it is
never scaled up.

**Slider (DSN-034).** A rounded bar 4 px thick, 7 px while pointed at or dragged, in a control 16 px high, normally
100 wide. Empty part ink `38`; filled part ink or the colour of its use. Value `v` from 0 to 1 =
`clamp((x - left) / width, 0, 1)`. Pressing starts a drag and reports `v`; each move reports a changed `v`; letting go
reports the final `v`, marked final, also when it equals the last one, and says whether the pointer moved, which means that some report during the drag had a `v` other than the one of the
press. The owner of
the use turns these into its intents (`media.md`: volume `VolumeDrag` for each report and
`VolumeRelease` for the final one; seek `SeekDrag` while dragging, `SeekRelease` at the end, `SeekClick` without a move;
mixer `MixerDrag` and `MixerRelease` the same way). While a drag runs, the bar shows the drag's own value and ignores the view's; after
the release it shows the view's again. Leaving the bar during a drag does not end it (the pointer is
captured). If the drag is interrupted (the window loses the pointer capture, or the view update removes the slider), the
last reported value counts and is sent as final. Empty shows no fill; otherwise the fill is at least as long as the bar
is thick. A volume slider with `level: None` is disabled (S1), shows no fill, is drawn at 35 % (`media.md`) and has no
value for the reader. A bar that cannot act, such as the seek bar while `can_seek` is false, is a progress bar, also for
the reader. Prism Glass knob and winter frost are `look.md` and `winter-and-verity.md`. As a progress bar it has no pointer
handling. No page of the hub has a slider, and the mouse wheel does not move one.

**Switch (DSN-035).** Sizes per layout are the chapter's (Classic 40×24 with a 20 px knob; Instrument 32×18 outline
1.5 px, square 11 px knob; Prism Glass 34×11 rail and 23×21 lens; Frutiger Aero glossy, off `5584A0`). It slides in
240 ms with a small overshoot (back ease-out, `motion.md` M10); with animations off it changes at once. The whole
settings row flips it; a button inside the row does not (HUB-005). The row is one focus stop and one reader node with
the role switch. Knob colour: Classic is white, unless the contrast of white against the toggle colour is under 1.3,
then `0B0B0C`. Instrument: knob and outline are both `5C5E63` when off and the toggle colour when on. Prism Glass draws
its clear lens and Frutiger Aero its glossy knob as *Drawing measures* say. Contrast is the usual ratio
`(L1 + 0.05) / (L2 + 0.05)` of relative luminances, the same formula `look.md` uses.

**Battery (DSN-036).** 25×12: outline 21×11, corners 3.2, ink `73`; tip 1.8×4; fill 8 px high, 2 px inside the outline,
corners 1.6, length `max(2, 18 × p / 100)` px with `p` clamped to 0..100. Colour: charging green `30D158` with the white
bolt outlined black 0.9 px (path in the chapter); else `p <= 20` red `FF453A`; else ink. Charging wins.

**Equaliser and volume bar (DSN-037).** Four bars 3×14 px growing from their middle; motion is `media.md`'s (MED-008).
With animations off they stand at 45, 85, 60 and 75 % of their height. They are drawn moving only while visible and
the notch is at rest. Speaker symbol in four steps: muted or under 0.5 %, under 34 %, under 67 %, louder; the text is
the percentage or the translation of "Muted". The four symbols are, in that order, `E74F` (crossed speaker), `E993`,
`E994` and `E995` of Holm Icons (`look.md` S12).

**Holm window pieces (DSN-041).** Button at least 32 px high, 12 px semibold, 14 px at each side; the main one in the
accent colour with the text colour "on accent" of `look.md` (white if its contrast is at least 3, else `0B0B0C`); 82 % opacity under the pointer, 40 % disabled.
Text field: hint in the faint colour, accent border while focused. Icon tile 30 px, corners 27 %, symbol 47 %. Face:
picture or initials at 38 % of its size, black or `FFFFFF`, whichever contrasts more. Rank pill "Dev" (accent) or "Admin"
(gold) beside the name, ring of a twentieth of the face size, at least 2 px. A long name is cut by visible characters
(a function of `holm-base`, which may use `unicode-segmentation`; `holm-ui` calls it) where the space ends and then ends in "…"; the rank pill keeps its place. The fine measures are the chapter's.

**Menus** (colours and measures: DSN-011). A menu is a borderless window of its own, at the pointer (right click) or
under its button, moved so that it stays on the screen; a submenu opens beside its entry on a click, or when the pointer
rests 400 ms on the entry (*proposal*). An open submenu closes when the pointer rests 400 ms on another entry of its
parent menu, or that entry is clicked (*proposal*). `holm-ui` cannot make windows, so it declares a small trait, as for the presenter
(architecture 5.2), which the program implements:

- `Popups::open(kind, owner: WindowId, anchor, size) -> Option<WindowId>`, `kind` one of `Menu`, `Panel`, `Tooltip`;
  `anchor` is a rectangle in the owner's own coordinates (for a right click an empty one at the pointer). It makes the
  window, **still hidden**. A menu gets `WindowId::Menu(depth)`: 0, or for a submenu its owner's depth + 1; a panel
  `WindowId::Panel`, a tooltip `WindowId::Tooltip`.
- `Popups::window(WindowId) -> Option<(&ActiveEventLoop, &Window)>`, what the screen reader adapter needs. `None` in
  tests, then no adapter is made.
- `Popups::show(WindowId)`.
- `Popups::close(WindowId)`.

The order is always `open`, then `holm-ui` attaches the adapter itself through `window` (the same code as
`add_window`), then `show`. So the program never calls back into `holm-ui` from inside a `Popups` call.

In `open` the program creates the hidden `winit` window with the kinds of `overlay-window.md`, connects the presenter and
places it below the anchor (beside it for a submenu; above or to the left where the work area of the anchor's screen
ends). In `show` it sends `WindowShowing(WindowId, Rect)` (`overlay-window.md`) in the same batch and before the first
picture, and shows it. Its input goes to the UI like that of
every window. A notch menu or panel also sends `Menu::Opened` when `open` succeeded and `Menu::Closed` when the last one
closes. Which window takes the keyboard follows from the owner, so `open` needs no flag: the first menu or panel whose
owner is an ordinary window (the Holm window, a viewer, the call window) takes it; a submenu never takes it, and
`holm-ui` passes the keys of the first menu on to the deepest open submenu. A menu opened from inside a panel (the
right-click menu of its search field) has a menu window as owner, so it is handled like a submenu: the panel keeps the
keyboard, its keys go to that menu while it is open, and a press in that menu is not a press outside the panel. A menu or panel of the notch and a tooltip
never take it (`overlay-window.md`). The effect `CloseMenu` (target `Program`) is carried out by calling `close_menus()` of `holm-ui`, which closes
them all the same way. A menu closes on a pick, on Escape (one level), on a press outside it, when it loses the keyboard it had, and
with its owner. A press on the button that opened a menu closes it and does not open it again. A menu that took the
keyboard gives the focus back on closing. While the notch itself holds the keyboard (only with `NOTCH_KEYBOARD`), the
keys reach the notch window and `holm-ui` passes them to its open menu. Keys: Up and Down (wrapping, skipping separators and disabled entries), Home, End,
Right or Enter opens a submenu, Left or Escape closes it, Enter or Space picks. On a focused control that has a
right-click menu (a chat bubble, a chat in the list) the Menu key and Shift+F10 open it. A **panel** opened from a
button (emoji picker, GIF picker, group panels of `chat.md`) behaves as a menu window, but holds ordinary controls: Tab
moves inside it, Escape closes it and the focus goes back to the button.

**Right click in a text field** opens a menu with *Cut*, *Copy*, *Paste* (translated); an entry that cannot act is
disabled (*Cut* and *Copy* without a selection and always in a password field). Selectable text outside a bubble has the
same menu with *Copy* only.

**Tooltips** (DSN-011). After the pointer rests 400 ms on a control (*proposal*, the old toolkit's default), a small
window below the pointer, kept on the screen. It never takes the pointer or the keyboard, sends `WindowShowing` like a
menu, and goes when the pointer leaves, on a press or a key, and when a menu opens. One at a time.

**UI deadlines.** `holm-ui` owns three delays: tooltip, submenu and caret blink. `holm-ui::next_deadline()` returns the
earliest one, or nothing. The program's event loop sleeps no longer than that and than the core's wake time, and then
calls `holm-ui` again. With no pointer resting on a control or a submenu entry and no focused text field there is no
deadline, so nothing wakes at rest.

**Scrolling lists and pages.** The wheel scrolls what is under the pointer; a scroll bar shows while the content is
higher than the space, and its thumb can be dragged. One wheel notch scrolls 50 px; the bar is 6 px wide, its thumb ink
`38` and at least 24 px long (*proposals*). A touchpad that reports pixels scrolls by those pixels. Focusing a control scrolls it into view. In the Holm window Up, Down, Page Up,
Page Down, Home and End scroll the page, or the list the focus is in, while no text field has the focus (*proposal*).

### 5. Fonts and drawing text (DSN-039)

1. Built-in, loaded from the program at start: Inter (`sans`) in Light, Regular, Medium, SemiBold and Bold, from the
   official Inter release 3.19 (tag `v3.19` of `github.com/rsms/inter`), static TrueType files `Inter-Light.ttf`,
   `Inter-Regular.ttf`, `Inter-Medium.ttf`, `Inter-SemiBold.ttf`, `Inter-Bold.ttf` (the version 2.10.1 got with its
   toolkit); IBM Plex Mono (`plex`)
   and Spectral (`spectral`), Regular and SemiBold (`IBMPlexMono-Regular.ttf`, `IBMPlexMono-SemiBold.ttf`,
   `Spectral-Regular.ttf`, `Spectral-SemiBold.ttf`), and Holm Icons (`look.md`), taken byte for byte from the tag
   `v2.10.1` with their licence texts. All lie in `assets/fonts/`. A weight a family lacks takes the nearest
   one. Their licence texts go into the package's `THIRD-PARTY.txt` (`ci.md`, *Licence files*).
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

1. The program creates every window hidden and hands it to `holm-ui` before it first shows it; `holm-ui` attaches the
   `accesskit_winit` adapter then, because the adapter cannot be attached to a shown window. `holm-ui` builds an
   `accesskit` tree per window, **only after** the adapter reports that a screen reader asked for
   it. Without one no tree exists, so a normal user pays nothing at rest.
2. Every control has a name. A control named in points 3 and 4 takes the name given there, whatever its tooltip says.
   Any other control takes, in this order: its label; else its tooltip text; else a name the view model
   carries, finished and used as it is (it is never looked up again). Where a tooltip exists and differs from the name
   (the output button's device name, "Pauses the music in …" on the moon), it is the node's description. The UI names fixed controls itself from the catalogue, without a view member: volume slider "Volume", seek
   bar "Playback position", timer progress bar "Timer". A mixer slider carries the app's name from the mixer view, its
   mute button "{0}: {1}" (app, "Mute" or "Unmute"). A control with no name fails test T5; there is no run-time fallback. Every node also carries its rectangle
   in window coordinates, so a reader finds the control under the pointer.
3. Names with values, all from the catalogue: a slider has its name and the value "{0}%"; switch name plus checked state, which
   the reader says as on or off in its own language; progress bar "{0}%"; a chat bubble "{0}: {1}" (sender, or "You" for
   an own message; the text, or "GIF"), and where it shows a state line "{0}, {1}" (that name, the state line) (*proposal*);
   a Start page row the section's name; play button "Play" or "Pause" by state; sidebar entry its page
   name, with the description "{0} unread" (Chat) or "{0} friend requests" (Add a friend, *proposal*) when it has a
   badge, and the selected state for the open page; ring "{0} usage {1}" (tool, percentage; AI-021, unknown: "–").
4. The notch controls named (OVL-051), English texts; where 2.10.1 has a tooltip it is that text:

| Control | Name |
| --- | --- |
| Tool buttons | the table below |
| Sleep | "Sleep timer" |
| Shuffle, previous, play or pause, next, repeat | "Shuffle", "Previous", "Play" or "Pause", "Next", "Repeat" |
| Clear notifications | "Clear message notifications" |
| Timer | "Pause timer" or "Resume timer", "Stop timer" |
| Clear shelf; clear clipboard list | "Clear the shelf (the files stay where they are)"; "Clear the list" |
| Bluetooth | "Bluetooth" or "Bluetooth is off" |
| Output; mute | "Output device"; "Mute" or "Unmute" |
| AI button | "Open {0}" |
| Remove reminder | "Remove reminder: {0}" |

   Previous, play and next also get tooltips with the same text.

   Tool buttons (tool ids of `notch-cards.md` step 11). The name is also the tooltip, in both layouts; the word is what
   the instrument layout shows on the button:

| Tool id | Name and tooltip | Word |
| --- | --- | --- |
| `notes` | "Notes" | "Notes" |
| `reminders` | "Reminders" | "Reminders" |
| `calculator` | "Calculator" | "Calc" |
| `search` | "Search the web" | "Search" |
| `chats` | "Chats" | "Chats" |
| `totp` | "Authenticator" | "2FA" |
| `beam` | "Beam: send and receive files" | "Beam" |
| `clipboard` | "Clipboard history" | "Clipboard" |
| `mixer` | "Volume per app" | "Mixer" |
| `ai` | "AI usage" | "AI" |
| `color` | "Pick a color from the screen (Esc cancels)" | "Color" |
| `settings` | "Settings" | "Settings" |
5. Every view update that changes a name, value or state sends the changed nodes to `accesskit` in the same frame.
6. Actions from the reader become the same intents as a click: `Click` = a click, and counts as a button release, also
   for the permission proof of `view-models.md` (intent rule 4): what a click may open, the reader may open. `SetValue`
   (clamped to 0..1), `Increment`,
   `Decrement` on a slider = one final value, sent as a click without a move (seek `SeekClick`; volume `VolumeRelease`;
   mixer `MixerRelease`); `Increment` and `Decrement` step by 0.05 (*proposal*); `Focus` moves the focus.
7. The notch window must not take the keyboard because the reader focuses a notch control: the reader reads it by
   pointer or by its own review cursor (OVL-001 and OVL-033 stay as `overlay-window.md` says).

### 7. Keyboard and focus (HUB-030; notch part of OVL-051)

1. **Focus order** is the order on screen as `holm-ui` lays the controls out, also where one page is built from the
   views of several areas: in the Holm window sidebar top to bottom, header buttons left to right, page row by row from
   the top and left to right within a row, footer. The call window and stream viewers use the same row order and table S2.
   The shortcut dialog gets every key press itself (`overlay-window.md`), and the picker windows have no focusable
   controls. Tab moves forward, Shift+Tab back, wrapping at the ends, and skips
   disabled and hidden controls. A focused control that becomes disabled (a field while its job runs) keeps the focus.
2. Space or Enter acts, on the key press and once per press, on a focused button (sidebar entry and header button
   included), link, row, pill, switch, check box, choice, chip or list item, and does what one left click does. Every
   chat bubble is a focus stop (*proposal*). One click on a bubble does nothing, so Space and Enter do nothing either,
   except where a click acts ("Not sent · Click to try again", `chat.md`); hearting, copying and the rest are in its
   menu (Menu key, Shift+F10). Text is not marked by keyboard. Enter in a one-line field does what the chapter or design document of that field says (for example *Apply* in
   Profile, HUB-005); where it says nothing, Enter does nothing.
   The chat box and the note have several lines: in the chat box Enter sends and Shift+Enter breaks the line
   (`chat.md` P2), in the note Enter breaks the line.
3. The focus ring is drawn only when the focus came from the keyboard (S2 `Keyboard`); a click focuses without a ring.
   The ring is 2 px in the accent colour outside the control, with the control's corners plus 2.
4. The lock screen covering the hub is a page change for S2 (F3): its controls are then the only ones, and its start is
   the password field. An open question card or the lock screen keeps the focus inside itself: Tab wraps within it, and the page behind
   cannot be focused. A question's focus starts on its safe button, the one that changes nothing (*Cancel*, *Keep editing*),
   wherever it stands among the buttons. The question card takes from the code that builds it which button that is, or
   none. With none (for example "Which friend code?") the card itself is focused: Space and Enter do nothing, and Tab
   goes to the first button. `AskReplace` and every question with *Cancel* or *Keep editing* have one. The lock screen's focus starts in its password field. On closing, the focus goes back to the control that opened it, or to the
   first of the page if that is gone.
5. When the page changes, the focus goes to the control the page names as its start (the message box when a chat opens,
   `chat.md` P2; the password field of a lock page), else to the first control of the new page, without a ring unless the
   change came from a key. In S2 "first of page" means this control. A text field shows focus by its accent border and gets
   no ring besides.
6. Notch (only with `NOTCH_KEYBOARD`; the functions that depend on it take it as a parameter, the program passes the
   constant to `Core::new` and to `holm-ui` at start, and tests pass `true`): when the shortcut opens the notch, `overlay-window.md` (step 8) sends `TakeKeyboard`
   and enters `Asked`, as for a clicked field. While it holds the keyboard, Tab and
   Shift+Tab go through all controls of the open notch in the row order of point 1, starting at the first tool button (no control has the focus until the first Tab; a first
   Shift+Tab goes to the last control), wrapping; Space
   or Enter acts; Left and Right
   move a focused slider by 0.05 and report it as a reader step does (6.6) (*proposal*). When the notch is
   opened by the mouse it never takes the keyboard for this.
7. Escape, Alt+Left and the back keys stay as HUB-005 and OVL-033 say, after an open menu or panel had its turn. In a
   notch that holds the keyboard (with `NOTCH_KEYBOARD`), Escape sends `Notch::Escape` whatever control has the focus.

### 8. Text fields and input methods

1. A text field is `parley`'s `PlainEditor`: caret by click, selection by drag, word by double click, all by triple
   click, word movement (Ctrl+Left/Right), Shift with a movement key or a click extends the selection, Home/End, Ctrl+A, copy, cut and paste; in a field of several lines also Up
   and Down. A one-line field scrolls sideways to keep the caret visible; the chat box grows to 120 px and then scrolls.
   Ctrl+Z and Ctrl+Y undo and redo, as in 2.10.1; the field keeps up to 100 earlier states, one for each change: a key
   press that changes the text, a commit, a paste, a cut (*proposal*). The caret blinks, 500 ms on and 500 ms off, while
   the field and its window have the focus, and is steady for 500 ms after a key or click. Line breaks pasted or typed
   into a one-line field are removed at both ends; each run of them inside becomes one blank (*proposal*). Fields of
   several lines keep them.
2. While the field is focused the UI turns on input-method events of the window and tells the system where the cursor
   is (`ime_cursor_area`), so the candidate window appears beside it. The `winit` events map to S3 like this:
   `Ime::Enabled` does nothing (it only says that input methods are on); `Ime::Preedit` with a non-empty text is I1;
   `Ime::Commit` is I2; `Ime::Preedit` with an empty text and `Ime::Disabled` are I3. `winit` sends an empty preedit just
   before a commit, so the commit then arrives in `Plain` and is inserted. While `Composing`, key presses that still
   reach the window do nothing. An Enter or Escape press that arrives in the same turn of the event loop as a `Commit`
   does nothing either (*proposal*; T15 checks it on both systems).
3. Composing text (S3) is shown underlined in the field, without the hint, and is **not** part of the draft: no
   `Notch::Typed`, no `Chat::Send`, no length check counts it. Enter while composing goes to the input method, not to the
   field's action. In a notch field the start of a composition sends `Notch::FieldFocused { by_user: true }`, so the
   notch stays open while the user composes.
4. A commit inserts the text at the cursor and then counts as typing (`Notch::Typed`). Escape typed in a text field of
   the notch, outside a composition, sends `Notch::Escape` to the area `Overlay` (`overlay-window.md`).
5. Every draft change is sent to the owning area as its intent where that area lists one (`view-models.md` D2);
   otherwise it stays in the UI until it is sent. The length limits are the area's.
6. **Clipboard.** There is one clipboard path, through the core; the UI has no clipboard of its own. Copy and cut send
   `Clipboard::Put(text)`, which has no answer; a cut removes the text at once. Paste sends `Clipboard::PasteInto(field)`, where `field` is a `FieldId(u32)` of `holm-base` that the UI gives every
   text field, password fields included, when it makes it; the core never reads it and only sends it back. The core reads the clipboard's text, also text
   marked private since the user asked for it, and answers once with `Pasted { field, text }`, which the UI inserts at
   the cursor if that field is still focused. A busy or empty clipboard pastes nothing.
7. **Password field** (lock screen, lock page, account). It is not a `PlainEditor`: it holds a string and shows one `•`
   per character, as 2.10.1. Typing, Backspace, Delete, Left, Right, Home, End, Ctrl+A and paste work; copy and cut do
   nothing. Input methods are off while it is focused. It has no draft outside the page: the string stays after a refused try (on
   the lock screen it is then selected whole, as 2.10.1) and is wiped when the try succeeds and when the page or window
   goes (`view-models.md` D2.6).
8. **The notch's keyboard intents** (`overlay-window.md` step 8 acts on them).
   - `Notch::FieldFocused { by_user: false }`: a notch page shows and gives its field the focus by itself.
   - `Notch::FieldFocused { by_user: true }`: the user presses in a notch field (also one that already has the focus),
     moves to it by Tab (`NOTCH_KEYBOARD`), or starts a composition in it.
   - `Notch::Typed`: each change of a notch field's text by the user (key, delete, cut, paste, commit, undo).
   - `Notch::FieldLeft`: sent once when the notch stops showing the field that last had the focus and no other notch
     field gets the focus in the same update: back to home, a tool page without a field, the large clock, colour picking,
     the calculator's keypad. A press on a button or slider of the same page does not send it, although the focus moves
     there (S2): the field is still shown and the notch keeps the keyboard. A closing notch needs none.

**S1 pointer state of a button, row, pill, switch, check box, choice, chip or slider.** Events: E1 pointer enters, E2
pointer leaves, E3 left press inside, E4 left release inside, E5 left release outside, E6 the window loses the pointer
(capture lost, window hidden), E7 the view update disables the widget (a removed widget has no state any more; a removed
slider sends as E6), E8 another mouse button pressed.

| State \ Event | E1 | E2 | E3 | E4 | E5 | E6 | E7 | E8 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Idle` | `Hover` | `Idle` | `Pressed` (slider: `Dragging`, value sent) | `Idle` | `Idle` | `Idle` | `Disabled` | `Idle` |
| `Hover` | `Hover` | `Idle` | `Pressed` (slider: `Dragging`) | `Hover` | `Hover` | `Idle` | `Disabled` | `Hover` |
| `Pressed` | `Pressed`, drawn pressed | `Pressed`, drawn as hover | `Pressed` | act once, `Hover` | cancel, `Idle` | cancel, `Idle` | cancel, `Disabled` | `Pressed` |
| `Dragging` (slider) | `Dragging` | `Dragging` | `Dragging` | final value, `Hover` | final value, `Idle` | last value as final, `Idle` | last value as final, `Disabled` | `Dragging` |
| `Disabled` | `Disabled` | `Disabled` | `Disabled` | `Disabled` | `Disabled` | `Disabled` | stays; enabled again: `Hover` if the pointer is inside, else `Idle` | `Disabled` |

**S2 focus of a window.** Events: F1 Tab or Shift+Tab, F2 left press on a focusable control, F3 page change, F4 question
opens, F5 question closes, F6 the focused control vanishes from the view model, F7 the window loses system focus, F8 a
press on empty space or on a control that takes no focus (the focus stays where it is, *proposal*; a text field thus
"loses focus" only when another control or page takes it, or the window closes). "Safe button" is the one of 7.4;
without one it means the card itself. In F3,
"first of page" is `Keyboard` if the change came from a key, else `Pointer`.

| State \ Event | F1 | F2 | F3 | F4 | F5 | F6 | F7 | F8 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `None` | first control, with Shift+Tab the last (notch: 7.6), `Keyboard` | that control, `Pointer` | first of page | safe button of the question, `Pointer` | `None` | `None` | `None` | `None` |
| `Pointer(c)` | next of `c`, `Keyboard` | that control, `Pointer` | first of page | safe button of the question, `Pointer`, `c` remembered | — cannot happen outside a question; stays | next control after `c`'s place, `Pointer` | `Pointer(c)`, no ring drawn | stays |
| `Keyboard(c)` | next of `c`, `Keyboard` | that control, `Pointer` | first of page | safe button of the question, `Keyboard`, `c` remembered | — as left | next control after `c`'s place, `Keyboard` | `Keyboard(c)`, ring hidden until the window has focus again | stays |
| inside a question | next inside the question | inside: that control; outside: ignored | ignored | — only one question at a time | what was remembered, as `Pointer(c)` or `Keyboard(c)` as it was; else (nothing remembered, or gone) first of page | next inside the question | kept | stays |

**S3 composition of a text field.** Events (8.2): I1 preedit with text, I2 commit, I3 preedit empty or input methods
off, I4 the field loses focus, I5 Enter or Escape.

| State \ Event | I1 | I2 | I3 | I4 | I5 |
| --- | --- | --- | --- | --- | --- |
| `Plain` | `Composing(text)`; composition starts (8.3) | insert, `Plain` | `Plain` | `Plain` | field's action (Enter) or the window's (Escape); nothing if a commit was handled in the same turn of the event loop (8.2) |
| `Composing(t)` | `Composing(new)` | remove `t`, insert committed, `Plain` | remove `t`, `Plain` | remove `t`, `Plain`, input method told to reset | to the input method, no field action |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| 1 | The platform gives no system language | English | the setting as written | next start |
| 2 | A translation file cannot be read as JSON (damaged build; T3 prevents it) | English | the setting | — |
| 2 | An entry is missing in a translation | the English text | — | never; T3 prevents it in a release |
| 5 | A built-in font cannot be loaded (damaged program) | no window and no message (there is no font to draw one): the program does not start; `holm-ui` returns the error and the program writes it: `Log::Error("ui", none, "HM-UI-FONT")` | everything on disk | next start |
| 5 | No `mono` or `serif` font installed | text in Inter | — | next start |
| 5 | No system font has a character | the font's missing-glyph box for that character only | — | — |
| 6 | The screen reader adapter cannot start (Linux: no accessibility bus) | Holm works without a reader. The adapter may report nothing; only where it reports an error, `Log::Diag("ui", "HM-UI-A11Y", code)` | — | next start |
| 4 | A menu, panel or tooltip window cannot be made | it does not open; `Log::Diag("ui", "HM-UI-POPUP", code)`; no `Menu::Opened` | — | at the next click |
| 7 | The focused control vanishes | focus moves as in S2 F6 | — | — |
| 8 | The clipboard is busy or holds no text | nothing is pasted or copied; a cut has still removed the text | the clipboard as it was; a cut text comes back with Ctrl+Z | by the user |
| 8 | The input method stops in the middle of a composition | the composed text vanishes (S3 I3), the draft is unchanged | the draft | — |
| 4 | A slider drag is cut by a hidden window | the last value is applied (S1 E6) | the value | — |

## Limits

| What | Value | Why |
| --- | --- | --- |
| Languages | 6 (`en`, `de`, `es`, `it`, `fr`, `gsw`) plus `system` | OVL-044, SET-027 |
| Entries per language at the start | 1163 copied from 2.10.1, plus new ones | OVL-044 |
| Tooltip delay | 400 ms | *proposal* |
| Submenu delay | 400 ms | *proposal* |
| Caret blink | 500 ms on, 500 ms off | *proposal*, the old toolkit's default |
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
| System language | the user's interface language | `LC_ALL`, `LC_MESSAGES`, `LANG` |
| Font fallback | system font list | fontconfig through `fontique` |
| Emoji font | Segoe UI Emoji | the fontconfig choice; if none is installed, the missing-glyph box of the failure table |
| Input methods | IMM / TSF through `winit` | XIM through `winit` (IBus and Fcitx offer XIM); under XWayland whatever the compositor passes on (not tried) |
| System fonts of five designs | Consolas, Georgia, Cambria | DejaVu, Liberation |

Nothing is hidden on either system. Where no reader or input method runs, those parts are simply never used.

## Tests

| Test | Proves | Needs a real system |
| --- | --- | --- |
| T1 language choice: `"xx"` and `"DE"` give `en`; `system` with Portuguese, `C` or nothing gives `en`; `system` with `de-CH` gives German, with `gsw-FR` Swiss German; `de` gives German; `gsw` gives Swiss German | OVL-044, SET-027 acceptance | no (scripted platform) |
| T2 German pass: the start page, the timer menu and the display list are built with `de`: every text is the German file's entry (which may equal the English, as "Chat" does); again with a marked test catalogue: no text on them is unmarked, except design names, the labels of step 3 and values | OVL-044 acceptance | no |
| T3 catalogue check: every listed text has all five translations; every translation has the same holes as the English | OVL-044, R8 | no |
| T4 every cell of S1, S2 and S3; for S1: press at 25 % of a 100 px slider, drag to 60, release: values on the way, one final 0.60; press and release outside on a button: no intent | DSN-034, DSN-033 acceptance | no |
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
| T16 menu walked by keys, password field copies nothing and shows `•`, paste inserts at the cursor | HUB-030, HUB-010 | no |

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
