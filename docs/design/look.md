# Look: designs, colours, contrast, artwork, cover colours and icons

Design document, one draft (Phase 2, step 6). Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md`
(chapters 2.6, 5.3, 7.1 and 13), `docs/open-decisions.md`, and the contracts `formats-neighbours.md` (section 4, imported
designs) and `formats-files.md` (the members `Design`, `AccentColor`, `SkyColors`, `InstrumentLook` and the folder
`designs/`). The numbers of every design, every colour and every outline are in `docs/features/designs.md` (tables of
DSN-001, DSN-009, *Drawing measures*); this document points to them and does not copy them.

## Purpose

The user picks one of 25 built-in designs or an own design from a JSON file, and an accent colour, and every surface of
Holm (notch, window, menus, switches) then shows it, readable in light and dark. While music plays, the cover's colours
flow into the notch in the designs that have that wash, and symbols look the same on Windows and Linux. This document
fixes what a design is as data, how the running design is chosen at start, how an import is checked, which colours are
derived and which stay fixed, and how artwork, cover colours and icons are drawn from those values.

## Features

| ID | Explained in |
| --- | --- |
| DSN-001 | *State* (the design record) and S1 (built-in table, derived values) |
| DSN-002 | S6 (Design page, tiles, banner) |
| DSN-003 | S2 (which design runs, `InstrumentLook`) |
| DSN-004 | S3 (accent) and S6 (dots, hex field) |
| DSN-005 | S4 (window colours, corners, glass, shadow) |
| DSN-006 | S5 (contrast rules) and *Tests* |
| DSN-007 | S8 (import), S2 (loading the folder) |
| DSN-008 | S9 (cover wash) |
| DSN-009 | S4 (the two layouts) |
| DSN-010 | S10 (edge and glow) |
| DSN-011 | S4 (parts that follow the design, fixed colours) |
| DSN-012 | S10 (Prism Glass artwork) |
| DSN-013 | S10 (Frutiger Aero artwork) |
| DSN-014 | S10 (Dot Matrix letters) |
| DSN-015 | S10 (surface details) |
| DSN-024 | S11 (sky) |
| DSN-038 | S12 (drawn symbols) |
| DSN-040 | S12 (icon font); the five unused symbols are not built (decision R4) |
| OVL-043 | S7 (restart for design, accent and language) |
| SRV-022 | S12 (the font file is taken over; its build script stays for new symbols, decision a) |

## State

| What | Type | Owner | On disk | Lost at the end |
| --- | --- | --- | --- | --- |
| Built-in designs | `[Design; 25]`, constant, in the order of DSN-001 | `holm-view` (`view::design`) | no, compiled in | no |
| Loaded own designs | `Vec<(file name, Design)>` in file-name order, at most 64 from the folder (an import can add more until the next read); none until the first list has arrived | `Look` area | `designs/<id>.json`, text as the user gave it (`formats-neighbours.md` 4) | the list yes, the files no |
| Saved choice | `Design` text, `AccentColor` text | settings (`storage.md`) | `settings.json` | no |
| Running look | `Running { design: Design, accent: Argb, toggle: Argb, start_id: String (`Design` after the empty rule of S2), load_failed: bool }` | `Look` area, fixed at start | no | yes |
| Sky picture state | `Sky { kind, stars }` (the fade is the UI's) | `Look` area | no | yes |
| Wash state | current and fading cover picture, shade | `Media` area makes it (MED-006, MED-007); `Look` only reads the design factor | no | yes |
| Restart asked | `Option<OpId>` of `StartSuccessor`, kept after a successful start (S7) | `Look` area | no | yes |
| Import in progress | state of the table below: `Option<OpId>`, the read text, the parsed design | `Look` area | no | yes |
| An import changed the file behind `start_id` or the running id | `bool`, for the banner (S6 step 6) | `Look` area | no | yes |

The types of this document live in `holm-view` (`view::design`), the rules of the `Look` area in `holm-core`. A `Design` holds: id, name, description, layout (`Classic` or `Instrument`), fill colours (1 to 8) with stops and kind
(`Vertical`, `Diagonal`, `Conic`; a fill of one colour paints plain whatever the kind, so the tables' "solid" is stored as `Vertical`, which an import on such a base inherits), edge colour and width, glow, ink, accent, on-accent, toggle, the ten window
colours of the DSN-001 table, corners, font (`Sans`, `Mono`, `Serif`, `Plex`, `Spectral`), caps, glass, hard shadow, wash
(`coverColors`) and wash factor (`coverShade`), and an `artwork` tag that only the built-in ids `liquid`, `aero`,
`dotmatrix`, `blueprint`, `marginnotes` and `commanddeck` carry. Every "not set" cell is `None` in the record; the derived
value is computed when the colour is asked for (S1, step 3), never stored. The running look never changes while Holm runs
(OVL-043).

## Inputs and outputs

Events (`Event::Look(look::Event)`):

| Event | Sent by | Meaning |
| --- | --- | --- |
| `FilePicked { op, path: Option<PathBuf> }` | `Ui` | the file picker closed |
| `ImportRead { op, text: Result<String, ReadFail> }` | `Disk` worker | the picked file, read by `formats-neighbours.md` 4.4 steps 1 and 2 |
| `DesignWritten { op, result: Result<(), WriteFail> }` | `Disk` worker | answer to `WriteDesign`; `WriteFail` is `Exists`, `NoPermit` or `Failed(SaveError)` (`storage.md`) |
| `ClipboardWritten(op, Ok(seq) or Busy)` | `Platform` | answer to `WriteClipboard` (names of `tools.md`): the AI prompt is on the clipboard, or the clipboard was busy |
| `DesignsLoaded(Vec<(file name, text)>)` | `Disk` worker | `DiskEvent::Loaded(Designs, ..)` of `storage.md`, turned into this event by the program's route file |
| `DesignsLoadFailed(reason)` | `Disk` worker | `DiskEvent::LoadFailed(Designs, reason)`, likewise; counts as an empty list |

`ReadFail` is `Link`, `Missing`, `TooBig` or `Io(text)`, the cases of `formats-neighbours.md` 4.4 step 1.

The texts of `designs/` come as pairs (file name, decoded text) in the order and within the limits of
`formats-neighbours.md` 4.4 ("Loading the folder"): in `Started` (S2 step 3) or as `DesignsLoaded`, the answer to
`Disk::Load(Designs)` (`storage.md`). The one parser of design texts is a pure function in `holm-view`; the disk thread hands over text and does
not parse, because the checks need the built-in designs.

Facts and events heard: `Started` (`System`), `PageShown(Design)` (`Hub`: the Design page shows), `Capability(FileChooser, ..)` (`System`), the weather
(`Outside`: `WeatherNow(Option<(code, is_day)>)`, `None` with weather off or no forecast), `SettingsChanged(names, origin)`
naming `SkyColors` (`hub.md`; origin `User` after *Apply*, `Synced` after the account brought it), `RestartRequested` (`Hub`, S7), `SuccessorStarted { op, ok }` (`Program`), `System::ClockChanged`,
`System::Resumed`, `System::WorkerDied` and `System::WorkerBack` (state table), the timer `Look(SkyStep)` (S11), `AccentPicked(Argb)` (`Tools`),
and `ReplaceAnswered(bool)` (`hub.md`, the answer to the replace question). Facts raised: `RunningLook { wash: bool, accent: Argb, dark: bool,
instrument: bool, backdrop: Blur, Acrylic or None, window_corners: Option<radius> }`, once, while `Started` is handled, heard by
`Media` (MED-006, MED-007: whether there is a wash, the accent, the ice colour), `Overlay` (`notch-cards.md` needs the
layout) and `Hub` (the window's backdrop and corners, S4.3; `wash` for the sky switch, S11), since no area reads another's
state;
`PickAccent` (to `Tools`), `AskReplace { name }` and `RestartFailed` (to `Hub`), `SettingsChanged([name], User)` with
`name` `Design` or `AccentColor`, after `Setting::Set` has saved it.

Intents (`Event::Ui(Intent::Look(..))`): `ChooseDesign(id)`, `ChooseAccent(AccentChoice)` where
`AccentChoice` is `Own`, `Dot(n)` (n counts from 0 in the order of DSN-004, as does `DesignPageView.dot`) or `Hex(String)`, `PickAccentFromScreen`, `ImportDesign`, `CopyAiPrompt`.
*Restart now* is not a `Look` intent (S7). The Prism Glass highlight needs no intent (S10 step 4).

Effects:

| Effect | Target | Meaning |
| --- | --- | --- |
| `Disk::Load(Designs)` | `Disk` | list and read `designs/` (`storage.md`) |
| `Setting::Set(Design or AccentColor, text)` | core function, not an effect of its own | save the choice (`storage.md` S4: it adds the `Disk::Save` effect); called wherever this document says a value is saved |
| `PickDesignFile(OpId)` | `Ui` | the system file dialog for one file, filter `*.json`; as for `transfer.md`'s `PickFiles`, the program carries it out through the backend and answers `FilePicked`; a dialog that cannot open answers with no path |
| `ReadDesignFile(OpId, PathBuf)` | `Disk` | read one picked file |
| `WriteDesign(OpId, file name, text, replace: bool)` | `Disk` | atomic write into `designs/` by `storage.md` S5; with `replace` false an existing file answers `Exists`; without the write permit it answers `NoPermit` at once |
| `WriteClipboard(OpId, Text(prompt), None)` | `Platform` | the AI prompt |
| `Program::StartSuccessor(OpId)` | `Program` | start Holm anew with `--restart` (S7) |
| `RequestEnd(EndReason::Restart)` | `Program` | after the new process has started (S7) |

View updates:

- `LookView { design: Design, accent: Argb, colours: Colours, backdrop: Blur, Acrylic or None, window_corners: Option<radius>, wash: bool, shade: f32 (the design's wash factor) }`, read by every painter.
- `DesignPageView { tiles: list of { id, name, description, the tile design }, marked: Option<id>, accent_text: String, dot: Option<n>, restart_due: bool, load_failed: bool, can_import: bool, message: Option<Text> }`.
- `SkyView { kind: Option<{ left, right, stars }> }`; `None` means no sky.

`Colours` (in `view::design`, every field an `Argb` with the derived value already filled in): `ink`, `dim_notch`,
`faint_notch`, `accent`, `on_accent`, `toggle`, `edge` (`Option`), `panel`, `panel_opaque`, `sidebar`, `card`,
`card_strong`, `hover`, `selected`, `line`, `window_edge`, `dim`, `faint`, `dialog`, `menu`, `menu_border`,
`menu_hover`, `field_border`, `field_focus`, `missing_cover`, `ring_track`. Fill, stops and glow are read from `design`.
Text on a badge or initials depends on the colour behind it, so it is a function `text_on(Argb)` of the same module.

## Steps

**S1. The design record.**
1. The 25 built-in designs are constants in `holm-view`, written from the tables of DSN-001 in that order. The id is the
   key; Prism Glass is `liquid`, Frutiger Aero is `aero`, Festive is `festive` (DSN-001 edge cases).
2. Gradient stops are even, except `aero` and `liquid` (DSN-001, under the fill table). Vertical runs top to bottom,
   diagonal from the top left to the bottom right corner. The conic fill is centred and started as DSN-001 says; 0° is
   twelve o'clock and angles run clockwise.
3. A colour that is `None` is derived on request, by the rule under the window-colour table of DSN-001 (card = ink with
   alpha `14`, and so on; toggle = accent; window edge = edge colour if any, else ink `2E`). A design is dark when its ink
   has a relative luminance over 0.5. The edge width of a design that states none is 1.5 (also of an own design that sets
   `edge` on a base without one); it is drawn only where there is an edge colour. "The opaque panel" is the panel colour
   with alpha `FF`. A mixed colour ("8 % toward the ink", "+16 % white") is mixed channel by channel and rounded to the
   nearest number; the result is opaque.
4. In the notch, secondary text is ink `A6` and faint text ink `66` in every design; only `liquid` uses its own dim and
   faint colours there too (DSN-001 edge cases).
5. Text on the accent is white if white reaches a contrast of 3 against it, else `0B0B0C`. Text on badges and initials is
   black or white, whichever contrasts more (DSN-006). Both are always computed; the column "On accent" of the table only
   checks the computation.
6. Four built-in descriptions promise things that are not drawn and are replaced (decision DSN-001 (a); wording
   *proposal*): `retro98` "Plain grey, navy accent and square corners"; `material` "Soft pastel surfaces and very round
   corners"; `mica` "Tinted like Windows 11, with small corners"; `dotmatrix` "Black and white, dot letters and a red
   accent". All other descriptions are those of DSN-001. The "tiny labels" of `hardware` are the small words in capitals
   of the instrument layout; nothing extra is drawn for them.

**S2. Which design runs** (at `Started`, before the first picture).
1. Read `Design` and `AccentColor` from the settings already loaded by `storage.md`.
2. If `Design` is empty: `InstrumentLook` true gives `instrument`, false gives `classic` (DSN-003). A value of
   `InstrumentLook` that arrives later through the account never changes the running look or the saved `Design`. It also
   cannot after a restart: on every start that is not `Same` (also a `New` one, not only a take-over) `first-start.md` P2
   step 9 writes the result of this rule into an empty `Design` as soon as the write permit opens, so before anything can
   come from the account. From then on the rule no longer applies on that computer. If `Started` carries the reason why the settings could
   not be loaded instead, both texts count as empty, `InstrumentLook` as false and `load_failed` stays false; settings
   read later change the saved values only.
3. If the saved id starts with `custom-` (that exact case), the disk thread reads `designs/` right after `settings.json`
   and before the program sends `Started`, which carries the texts. So the first picture already has the own design; Holm
   never draws Classic first and then switches. The core parses each text by `formats-neighbours.md` 4.2 to 4.5, keeps at
   most 64 good designs, and of two with the same id keeps the first. In every run, also after such a start read, the
   folder is read again each time the Design page shows (the fact `PageShown(Design)`: `Disk::Load(Designs)`, not sent
   while one is unanswered), so files added by hand appear, as in 2.10.1; the answer replaces the list, never the running
   look. Until the first list has arrived the page shows the built-in tiles.
4. The running design is the first, among built-in then loaded designs, whose id equals `Design` without regard to
   letter case. None found, or the chosen file broken, too big or missing: Classic runs, `Design` keeps its text, and
   `load_failed` is set so that the Design page says "The chosen design could not be loaded."
5. An own design based on an artwork id takes the base's colours, corners and font but no artwork; its fill stops are
   spread evenly over the number of colours it has (`liquid` has three, so 0, .5, 1; `aero` four, so 0, .33, .67, 1); one
   based on `liquid` never gets the Prism window: it has the window that its own `glass` says, the ordinary glass window
   (the value of the base) or, with `"glass": false`, the ordinary opaque one (DSN-007 edge cases).
6. The accent is applied by S3. The result is frozen as `Running` for the run, and `RunningLook` is raised.

**S3. Accent** (DSN-004). `AccentColor` empty or unreadable: the design's own accent and toggle. Otherwise it is read by
the colour rule of `formats-neighbours.md` 4.3, made opaque, replaces the accent, and the toggle becomes that accent (so
Classic's green switches take it). In wash designs the equaliser and seek bar keep the cover's colour (S9).

**S4. Surfaces that follow the design.**
1. *Layout* (DSN-009): every part in the table of DSN-009 takes the classic or instrument column. Layout and corners are
   independent. Capitals apply to page titles, tool-row words and the design's name on its own tile (DSN-002)
   only.
2. *Holm window* (DSN-005): corners are the design's. `corners` shapes the window, what is in it and the picker tile,
   never the notch: the notch outline has the sizes of `notch-cards.md` in every design, as in 2.10.1. Every other corner
   in the window, in both layouts, is min(c, c × corners / 14), where c is the size the element has in Classic: 7 for
   buttons, 8 for text fields and navigation rows, for every other element the size its own document or *Drawing measures*
   gives. The corner sizes in the table of DSN-009 are those of the notch's parts; in the window only its icon tile (3 in
   the instrument layout) replaces the formula. So Instrument's window buttons have corners 2. A design with an edge
   colour has a border in that colour, `edgeWidth` wide (0 gives none); one without has a 1 px border in the window edge
   colour. Shadow: soft (4 px down, blur 28, half black)
   inside a 16 px margin, or hard (7 px right and down, no blur) when the design has a hard shadow colour. Dialogs use the
   opaque panel mixed 8 % toward the ink. Maximised: no margin, no round corners.
3. *Glass* designs: no shadow margin, see-through window, blurred desktop where the system allows (*Windows and Linux*),
   square corners; Prism Glass instead has corners 36, no border and the floating sidebar of DSN-005. The painter draws
   these round corners on both systems; only the cut of the native window differs (*Windows and Linux*). The notch is never
   blurred. `hub.md` creates the window and takes `backdrop` and `window_corners` from `RunningLook`: it sends `SetBackdrop` with `Blur` for `liquid`, `Acrylic` for
   every other glass design and `None` for the rest, and `SetCorners` with 36 only for `liquid` (`platform-windows.md`). On Linux
   `SetBackdrop` does nothing (`overlay-window.md`), so a glass window is plainly see-through there.
4. *Parts that follow the design* (DSN-011, decision (a)): menus, tooltips, text-field borders in the notch, their focus
   ring, the missing-cover tile and the empty part of the usage ring take the colours of *Drawing measures* DSN-011. The
   "Classic" menu colour `F7202022` belongs to the running id `classic` alone; every other design, also an own design based
   on `classic`, takes its opaque panel.
5. *Fixed colours*: the colours with a meaning that do not follow the design are the list of DSN-011 (status green, red
   and gold; usage ring colours; battery; brand marks; update badge blue; timer and microphone orange; call and device
   green and red; the large clock's four). No painter holds a colour literal. Every colour that a chapter fixes (these, the
   classic reminder, note and rain colours of DSN-009, the artwork, sky, winter, shadows, the Classic menu `F7202022`) is a named constant in one colour module
   of `holm-view`, and a test fails on a colour literal in `holm-ui`.

**S5. Readability** (DSN-006). The contrast is the WCAG ratio, computed as in `formats-neighbours.md` 4.4 step 8. The rules
for built-in designs are checked by a test over all 25 records, never at run time. Imported designs pass only the checks
of S8 step 3. The test checks exactly these pairs; where no laying over is named, the alpha of a colour is ignored:

| Designs | Text colour | Surfaces | At least |
| --- | --- | --- | --- |
| all 25 | ink | panel; card if opaque | 4.5 |
| all 25 | ink | first fill colour; selected row if opaque | 3 |
| `aero` | ink | every fill colour, panel, sidebar, card, all of them opaque | 4.5 |
| the eight listed in DSN-006 | ink | every fill colour, sidebar, card, selected row | 4.5 |
| `frosted` | ink | panel laid over black and over white | 4.5 |
| `liquid` | ink, dim, faint | every fill colour and the panel, each laid over black and over white | 4.5 |

A see-through colour is laid straight over black or white, not over another surface of the design.

Parts keep their text readable by taking it from the pair the test covers: check boxes of the start page, account details
and chat shortcuts write in ink on the card or panel; text in initials and unread badges follows S1 step 5. In `aero`
these surfaces are opaque.

**S6. Design page** (DSN-002, DSN-004). Order: banner; built-in tiles then own tiles; accent; own designs with *Import a
design…*, *Copy AI prompt* and the message line.
1. A tile is 132×84 in the design's colours and artwork, as *Drawing measures* DSN-002 says; pointing shows the description;
   the screen-reader name is the design name. Names are English in every language; descriptions are translated.
2. The marked tile is always the saved `Design` (compared without letter case; an empty one counts as `start_id`, as in
   step 6), also after the page was left. A tile's
   accent bar and artwork use the tile design's own colours; only the 2.5 px border of the marked tile uses the running
   accent.
3. `ChooseDesign` from the left button only: set `Design`, mark the tile, send `Setting::Set`, raise `SettingsChanged`.
4. Accent: button "The design's own" saves an empty text; a dot saves its colour; the hex field applies on Enter or when
   it loses focus, adds a missing `#`, takes exactly six hex digits, saves them in capitals; an empty field saves empty;
   anything else brings the old text back. The input is trimmed of white space first. `accent_text` is the saved text
   unchanged; after every commit of the field the UI puts `accent_text` back into it, so a refused input disappears
   although the view did not change. The chosen dot has a 2 px ring in ink; dots are 28 px, 10 px apart; their names
   are translated and given to screen readers. The chosen dot is the one whose colour equals the saved text read by the
   rule of S3.
5. "Pick from screen" raises `PickAccent`. `Tools` captures the screen and opens the picker of TLA-022, but the Holm window
   stays where it is, there is no 250 ms wait, nothing goes on the clipboard, no card shows and nothing is counted. A pick
   comes back as `AccentPicked` and is saved as `#RRGGBB`; cancel changes nothing; a screen that cannot be read is reported
   as any failed pick is (`tools.md` F2 and F5: "Can't pick colors right now"), not on the Design page. A second click while the picker is open does nothing.
6. The banner "Restart Holm to apply your changes." with **Restart now** shows while a restart would change the look: the
   saved `Design` (empty counts as `start_id`) equals neither `start_id` nor the running id, without letter case; or S3
   applied to the saved `AccentColor` and the running design gives another accent or toggle than the running ones; or an
   import wrote the design whose id is `start_id` or the running id. So an unknown or broken saved design shows no banner
   until the user changes something. It is computed from these values, so it is still there after leaving the page and
   coming back (DSN-002). The language banner is `hub.md`'s (HUB-019).
7. The message line is emptied by the next `ImportDesign` or `CopyAiPrompt` and by `PageShown(Design)`.

**S7. Restart** (OVL-043, decision: keep the banner). There is one restart path for design, accent and language. **Restart
now** sends the intent `Hub::Restart` (`view-models.md`); with unapplied drafts the question of HUB-006 comes first and
*Keep editing* stops it (HUB-019). `Hub` then raises `RestartRequested`, and `Look` does the rest:
1. It sends `Program::StartSuccessor(OpId)`: the program starts itself with `--restart` while it still runs, and answers
   `SuccessorStarted { op, ok }`. A `RestartRequested` that comes while this is open, or after a successful answer until
   the program ends, is ignored, so only one successor is ever started.
2. Not started: `Look` raises `RestartFailed`, on which the hub shows "Holm couldn't restart. Quit it and start it again."
   (*proposal*). Holm keeps running.
3. Started: `RequestEnd(EndReason::Restart)`. The program ends as in `first-start.md` P3, pending saves first; it starts no
   second process there. The new process waits for the lock (50 tries, 200 ms apart; after 10 s it acts as a normal second
   start) and reads design, accent and language once.

**S8. Import** (DSN-007).
1. `ImportDesign`: ignored while an import runs, while no list of own designs has arrived (S2 step 3; a failed load
   counts as an empty list) and without the capability `FileChooser`; else `PickDesignFile`. No path: nothing.
   `can_import` is false without the capability, and the page then has no *Import a design…* button.
2. `ReadDesignFile`: the disk worker refuses a link, a missing file or a file over 65,536 bytes before reading
   (`formats-neighbours.md` 4.4 step 1).
3. Parse by `formats-neighbours.md` 4.4 steps 3 to 8, in that order; the first failure gives one line with its reason
   (translated, DSN-007) and nothing is written. After all of these have passed, a decoded text of more than 65,536 bytes
   as UTF-8 is refused as too big. The readability checks are exactly those of step 8 (decision: as before, not stricter).
4. Id: by `formats-neighbours.md` 4.5. The target file is that of the first loaded design with this id, else `<id>.json`,
   so that no older file of the same id hides the new one. If a loaded design has the id, raise `AskReplace { name }`; else
   `WriteDesign` with `replace` false, and if that answers `Exists`, raise `AskReplace`.
5. The question is a card of the Holm window in its queue (HUB-007): "Replace the design “{name}”?" (`{name}` is the new
   file's cleaned name) with *Replace* and
   *Cancel* (*proposal*). Esc, *Cancel*, or the end of the program mean no: nothing changes. *Replace* sends `WriteDesign` with
   `replace` true.
6. `WriteDesign` writes the decoded text, UTF-8 without byte order mark. On success the design takes its place in the
   loaded list (file-name order, replacing the entry of that id) and gets a tile, `Design` = id is saved, and the page shows
   "“{name}” is imported and chosen." with the banner. As in 2.10.1, an import is taken although 64 designs are loaded.
   A later start finds it only if it is among the first 64 good files by name; else Classic runs with the page message.
7. `CopyAiPrompt`: `WriteClipboard` with the prompt below; `ClipboardWritten` with `Ok` shows "Copied. Paste it into your AI and describe
   the look you want.", with `Busy` "The clipboard is busy; try again."
8. There is no button to remove a design (decision: none for now).

The prompt is English in every language. `{ids}` is the 25 built-in ids in order, joined by ", ". The text ends after
"The design I want:" and a line break. Lines end with LF on both systems (*proposal*).

```text
Write a design for Holm, a notch app for Windows and Linux, as one JSON object. Holm imports it in Settings › Design.
Only "name" is required. Colours are "#RGB", "#RRGGBB" or "#AARRGGBB" (alpha first). Keys:
- "name": up to 40 characters; "description": one short line
- "base": the built-in design to start from: {ids}
- "layout": "classic" (icons, round) or "instrument" (tools as words, small corners)
- "fill": the notch's colour, or a list of 2-8 colours for a gradient; "fillKind": "vertical", "diagonal" or "conic"
- "edge": a line around the notch and window; "edgeWidth": 0-4; "glow": true to make the edge glow
- "ink": text and icons; "accent": buttons, switches, progress; "toggle": switches when on, if not the accent
- "panel", "sidebar", "card", "cardStrong", "hover", "selected", "line", "windowEdge", "dim" (secondary text), "faint": the Holm window
- "corners": 0-30; "glass": true for a frosted window; "shadow": a hard shadow colour
- "font": "sans", "mono", "serif", "plex" (IBM Plex Mono) or "spectral" (Spectral serif); "caps": true for headings in capitals
- "coverColors": true to wash the notch in the playing song's cover colours; "coverShade": 0.2-1.5, how strongly that wash is darkened
Keep "ink" readable on "fill" and "panel". Answer with the JSON only.
The design I want:
```

**S9. Cover wash** (DSN-008). Only designs with wash (`classic`, `festive`, `album`, own designs with `coverColors`). The
blurred cover and its black layer come from `Media` (MED-006, MED-007); `Media` hears `RunningLook` for this; the
UI, which draws the wash (`motion.md`), multiplies the layer's opacity by `LookView.shade` (1, `album` 0.55, own designs
`coverShade`). Fade in 700 ms (sine, slowing down), out 500 ms (linear); with
animations off at once. Layer order: fill, grids and surface details, cover, edge and rim. Equaliser, seek bar and lit
shuffle or repeat take the cover colour in wash designs, the accent in others; in December, with `MediaColors` on,
`MediaView.colour.ice` carries both ice mixes and in all designs the UI takes the one for the design (MED-007, `media.md`
C4). The volume slider in the open notch is ink
in wash designs and accent in all others from the first frame (decision (a)). The closed volume pop-out is the seek-bar
colour while music plays, else ink.

**S10. Edge, glow and artwork.**
1. Edge (DSN-010): a line 2 × `edgeWidth` wide along the notch outline, clipped to the shape, so `edgeWidth` shows inside
   it; over fill and cover, recomputed from the same outline as the shape in every frame. With glow, the line also throws
   a shadow in the edge colour with offset 0 and blur radius 10, under the same clip.
2. Artwork is chosen by the `artwork` tag, never by the name. Each is drawn from *Drawing measures*: Prism Glass rim,
   highlight under the pointer and lens knobs (DSN-012, with S10 step 5). Artwork in the accent colour (Margin Notes,
   Command Deck) takes the running accent on the running surfaces and the tile design's own accent on a tile; Aero sky, hills and bubbles, with hills and bubbles at opacity
   (height − 44) / 42 clamped to 0..1 in the notch (DSN-013); Dot Matrix letters and grid (DSN-014); Blueprint grid, Margin
   Notes lines, Command Deck cursor that does not blink, nothing on surfaces under 20 px wide or under 12 px high (DSN-015).
3. Dot Matrix text: every character mapped first (small letters to capitals; U+2013 and U+2014 to `-`; U+2022 to `·`,
   U+00B7; U+2009, U+202F and U+00A0 to a space; nothing else);
   if one has no dots, the whole text is drawn in the normal font (decision (a)). Digits are equally wide.
4. The Prism highlight is the only artwork that needs input. The UI takes the pointer's x from the window system and
   keeps it itself; the core does not hear it. Leaving the notch clears it. It costs a redraw only while the pointer moves
   over the notch.
5. Prism Glass, what the measures leave out. On the notch outline, with d the rim depth: shade 2d wide, then the inner lip
   with the same colour stops as the shade, 1.3d wide, then the fringe 0.75d wide, then the reflection 1.6 px. The highlight
   is a 2.5 px line along the outline painted with a gradient transparent, white, transparent that runs from
   (c − 0.18, 0.38) to (c + 0.18, 0.62) in parts of the notch's box, c the pointer's x in those parts. The tool tray is a
   pill with corners 17 around the tool row, centred, with 2 px at each side of the row, filled with the floating surface
   gradient of DSN-012 (own colour = card) and the static rim of DSN-012; it is hidden with the row.
6. The "own colour" of the floating surface gradient (DSN-012) is the sidebar colour for the sidebar and the card colour
   for the tool tray and buttons. Every measure of *Drawing measures* for DSN-012 to DSN-015 is built, also those S10 does not name (Prism Glass
   sidebar, tray and buttons; Aero glossy surfaces, full-ink tool icons and white fields). Where one states a corner size
   or a colour for its design (Prism Glass rows 18, buttons 16), it wins over S4. A Dot Matrix line is 9 rows high with the
   7 rows of the letters in the middle.

**S11. Sky** (DSN-024). Only in wash designs and with `SkyColors` on; else `SkyView.kind` is `None`. The kind is the first
match of the DSN-024 table; `code` maps to rain, drizzle, thunder, snow, fog or cloudy by the code table of TLB-001 as
`tools-outside.md` uses it, and day or night come from `WeatherNow`, else 7:00 to 18:59 is day; only "cloudy" counts as
cloudy. `Look` computes it, reading `SkyColors` from the core's copy of the settings, at `Started`, on each of its inputs
and on the timer `Look(SkyStep)`, armed at the next 7:00,
9:00, 17:00 or 19:00 wall time (tolerance 5 s). The core does not look at the song: the UI draws the sky behind every view
of the open notch, the tool pages too, and only while `MediaView.player` is `None` (`media.md`), which also gives "a
paused song counts" and, with *Media controls* off, the sky during music. Fade in 520 ms after 60 ms, out 160 ms; with animations off at once. The picture is
still: after the fade no redraw. In designs without wash (`RunningLook.wash` false, as `hub.md` reads it) the switch on the Weather page is shown
disabled with the reason "Sky colours need a design with cover colours."

**S12. Icons and drawn symbols.**
1. Icon font (DSN-040, SRV-022): `HolmIcons.ttf` and `HolmIcons-LICENSE.txt` are taken byte for byte from the released
   2.10.1 (the repository's tag `v2.10.1`; `git ls-tree -r --name-only v2.10.1` shows where a file of a given name lies) and shipped with the program. The files
   taken over from that tag lie under `assets/` at the root of the repository, fonts in `assets/fonts/`
   (`widgets-and-text.md`), pictures in `assets/`; `holm-ui` embeds the font. Code points come from the DSN-040 table. Every code point the
   program uses is a value of one `Icon` enum in `holm-view`, and a unit test in `holm-ui`, which can read fonts, fails if
   the font has no glyph for one of them. The five symbols marked "no" are not in the enum; the font file is not cut.
2. Weather, media and the update badge are drawn from the outlines of *Drawing measures* DSN-038. Weather and media are
   in ink (dim beside the idle clock); the update badge keeps its own colours (blue disc, white arrow, progress ring). Clear and partly cloudy take the day or the night outline by the weather's day flag; every other kind has
   one outline for both.
3. AI marks (AI-016), all on a 24×24 grid, in ink, so readable in light and dark designs:
   - Claude: 13 round-capped strokes of width 2.35 from the centre (12, 12), each from radius 1.2 to radius r at angle a
     (degrees clockwise from twelve o'clock), as (a, r): (−4, 10.6), (27, 8.4), (52, 10.2), (83, 9.0), (113, 10.8),
     (141, 8.2), (168, 10.4), (197, 9.4), (226, 10.9), (254, 8.0), (284, 10.1), (313, 8.8), (338, 9.7).
   - Codex: the filled `openai` icon of Simple Icons release 11.15.0 (CC0): the one path of the release's file
     `icons/openai.svg`, on its 24×24 grid.
   - Antigravity: the filled one-colour mark of Lobe Icons (MIT), 24×24, this path:
     `M21.751 22.607c1.34 1.005 3.35.335 1.508-1.508C17.73 15.74 18.904 1 12.037 1 5.17 1 6.342 15.74.815 21.1c-2.01 2.009.167 2.511 1.507 1.506 5.192-3.517 4.857-9.714 9.715-9.714 4.857 0 4.522 6.197 9.714 9.715z`
   - Cursor: a plain cube, not the brand's logo. Stroke 1.9, round joins and caps:
     `M12,2.5 L20.5,7.25 L20.5,16.75 L12,21.5 L3.5,16.75 L3.5,7.25 Z M3.5,7.25 L12,12 L20.5,7.25 M12,12 L12,21.5`; top face
     filled: `M12,2.5 L20.5,7.25 L12,12 L3.5,7.25 Z`.
   - Pi: the letter "π" semibold. An unknown tool: "AI" at 0.7 of the size. Both in the running design's font, as other
     text.
4. Pictures on a white tile (corners 28 %, picture 76 %): `chatgpt.png`, `claude.png`, `copilot.png`, `gemini.png`,
   `github-copilot.png` of the released 2.10.1 with their `LICENSE.txt`, taken byte for byte from the AI launcher asset folder of
   the tag into `assets/`. `holm` embeds them, decodes them once with `holm-media` before it makes the UI and gives
   `holm-ui` the five `PixelsId` handles when it makes it; a view names a picture by an enum value, so no message or job is
   needed and the UI decodes nothing.
5. Messenger marks (NTF-003): a white mark on a tile in the brand colour, corners 28 %; the mark is scaled to fit a box of
   66 % of the tile (Discord 76 % wide, 58 % high). Outlines are those of Simple Icons release 11.15.0 (CC0), the one path
   of `icons/<icon>.svg` of that release. The release is the npm package `simple-icons` 11.15.0; whoever builds this fetches
   it once and writes the paths as constants in `holm-view` (also the `openai` path of step 3), so no build or run downloads
   anything. The licence of Lobe Icons is in the
   `LICENSE.txt` of step 4; it and the CC0 entry for Simple Icons are listed in `assets.toml` (`ci.md`), so they ship in
   `THIRD-PARTY.txt`.

   | Messenger | Icon | Tile |
   | --- | --- | --- |
   | WhatsApp | `whatsapp` | `25D366` |
   | Discord | `discord` | `5865F2` |
   | Outlook | `microsoftoutlook` | `0F6CBD` |
   | Telegram | `telegram` | `2AABEE` |
   | Signal | `signal` | `3A76F0` |
   | Slack | `slack` | `E01E5A` |

   A messenger without a mark shows the app's own icon; without one, the chat or mail symbol of the icon font in white on
   its brand colour (`5B5FC7` if it has none).

State table of the Design page (the only part with states; the running look has one state for the whole run). The state
belongs to the run, not to the open page: leaving the page changes nothing, and the answers are handled as below.
`ChooseDesign`, an accent change, `PickAccentFromScreen`, `AccentPicked`, `CopyAiPrompt`, `ClipboardWritten`, `PageShown(Design)`,
`DesignsLoaded` and `DesignsLoadFailed` act the same in every state and leave it: they save and mark, start the picker, save the picked colour,
copy, show the message, ask for the list (S2 step 3), replace the list.

| State \ Event | `ImportDesign` | `FilePicked` | `ImportRead` | `ReplaceAnswered` | `DesignWritten` | `Ending` | `WorkerDied` naming the operation |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Idle | `PickDesignFile`; Picking (ignored when S8 step 1 says so) | dropped (late); Idle | dropped; Idle | dropped; Idle | dropped; Idle | nothing | nothing |
| Picking | ignored | path: `ReadDesignFile`, Reading; none: Idle | dropped | dropped | dropped | `Cancel`; gone | Idle, no message (as no path) |
| Reading | ignored | dropped | refused: message, Idle; good, id free: `WriteDesign`, Writing; id taken: `AskReplace`, Asking | dropped | dropped | `Cancel`; gone | "Holm couldn't read the file.", Idle |
| Asking | ignored | dropped | dropped | yes: `WriteDesign` with `replace`, Writing; no: Idle | dropped | gone (means no) | cannot happen (no operation is open) |
| Writing | ignored | dropped | dropped | dropped | ok: list, save `Design`, message, banner, Idle; `Exists`: `AskReplace`, Asking; other failure: message, Idle | a write under way finishes (`events-and-effects.md` F); `Design` may stay the old one | "Holm couldn't save the design.", Idle; not sent again |

Two operations are outside the table. A `WorkerDied` that names the `WriteClipboard` shows "The clipboard is busy; try
again.". `Disk::Load(Designs)` carries no number: on `WorkerBack(Disk)`, if the Design page was shown and no answer has
come, `Look` sends it again. A write cut off by a dead disk worker is whole or absent (`storage.md` S5); the next load of
the folder shows which. `StartSuccessor` is carried out by the program itself, so no worker can take it along.

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| S2 | `designs/` missing, a link, unreadable | the chosen own design shows as Classic, the page says it could not be loaded | `Design` text, all files | at the next start |
| S2 | one file broken, too big or a link | that design is not offered; all others are | every file, untouched | at the next start |
| S2 | `Design` names an unknown id | Classic, page message | `Design` text | at the next start |
| S3 | `AccentColor` unreadable | the design's own accent | the text in the file | at the next start |
| S6 | settings cannot be saved | `storage.md` S5 and S6 messages; tile stays marked | the old file | by `storage.md` |
| S2 | the folder cannot be listed (`LoadFailed`) | built-in tiles only; a chosen own design runs as Classic with the page message | all files | at the next start |
| S6 | the screen cannot be read for the picker | "Can't pick colors right now", as for any pick (`tools.md`) | the accent | when the user clicks again |
| S7 | the new process cannot be started | "Holm couldn't restart. Quit it and start it again."; Holm runs on | all files, the saved choice | when the user clicks again |
| S7 | the old process takes so long to end that the new one does not get the lock in 10 s | it acts as a second start (`first-start.md`) | all files | when the user starts Holm |
| S8 | read refused or JSON wrong | one line with the reason of `formats-neighbours.md` 4.4 | nothing written | when the user imports again |
| S8 | disk full, write refused, a link, or no write permit yet (quiet time, failed backup) | "Holm couldn't save the design." | the old file of that id, if any | when the user imports again |
| S8 | no file chooser on this system | no import button | nothing | not needed |
| S8 | clipboard busy | "The clipboard is busy; try again." | nothing | when the user clicks again |
| S8 | a worker dies while picking, reading or writing | as the column `WorkerDied` of the state table | the old files; a cut write is whole or absent | when the user imports again |
| S10 | a Dot Matrix text has a character without dots | the text in the normal font | nothing | not needed |
| S12 | a used code point is missing in the font | the test fails | nothing ships | after the font or the code is fixed |

No failure of this document has an error code: the codes of SET-023 (`storage.md` S10) are for transfers, streams and
calls. The texts above are all the user sees. Each failed read of `designs/`, import step (read, parse, write) and restart
writes `Log::Error` with area `design`, no code and a fixed cause (`load`, `import-read`, `import-parse`, `import-write`,
`restart`), never a file name, path or design name (`storage.md` S9).

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Built-in designs | 25, fixed order | DSN-001 |
| Design file | 65,536 bytes | DSN-007, `formats-neighbours.md` 4.4 |
| Files looked at / designs loaded | 128 / 64 | DSN-007 |
| Name / description | 40 / 80 units | DSN-007, `formats-neighbours.md` 4.5 |
| Fill colours | first 8 | DSN-007 |
| `edgeWidth`, `corners`, `coverShade` | 0–4, 0–30, 0.2–1.5 | DSN-007 |
| Import readability | ink alpha ≥ `CC`, panel ≥ `80` (glass `40`), fill ≥ `80`, ink:panel ≥ 2.5 | DSN-007 |
| Built-in readability | ink:panel ≥ 4.5, ink:first fill ≥ 3, ink:selected ≥ 3, ink:card ≥ 4.5, and the stricter lists of DSN-006 | DSN-006 |
| Text on accent | white if ≥ 3, else `0B0B0C` | DSN-006 |
| Wash fade | 700 ms in, 500 ms out | DSN-008 |
| Sky fade | 60 ms wait, 520 ms in, 160 ms out | DSN-024 |
| Window shadow margin | 16 px | DSN-005 |
| Restart lock | 50 × 200 ms | OVL-043 |
| Icons | 91 in the font, 86 in use | DSN-040 |

## Windows and Linux

- Everything is the same on both, drawn by Holm's own painter with the bundled fonts and icon font.
- Blur behind glass designs: on Windows where the system grants it; on Linux `SetBackdrop` does nothing. On Windows the
  Prism Glass window is cut to its round shape; on Linux it is not (DSN-005). Without blur the window is plainly see-through;
  the readability rule over white and black desktops (DSN-006) makes this safe.
- `designs/` and its files are private to the user (Linux 0700 and 0600), as `storage.md` lays down.
- Hidden: on a Linux without the file chooser portal (capability `FileChooser` `Missing`) the *Import a design…* button.
  Own designs already in `designs/` are still listed. Nothing else is hidden.

## Tests

| Acceptance line | Test | Real system |
| --- | --- | --- |
| DSN-001: each id runs with its values; no design gives Classic; `liquid` gives Prism Glass | unit test over the record table against the chapter tables; start with fixture settings | no |
| DSN-001: every feature the description names can be seen | picture comparison per design (`ci.md`) against the descriptions of S1 step 6 | both |
| DSN-002: Neon click saves, banner, notch stays Classic, after restart Neon; page re-opened marks Neon | core test with intents; restart end to end in CI | both, once |
| DSN-003: the three settings cases; `InstrumentLook` from the account changes nothing, also after a restart of a new computer | unit test of S2; core test: `New` start, permit opens, `Design` is `classic`, account brings `InstrumentLook`, next start runs Classic | no |
| DSN-004: `#FF9F0A`, `nonsense`, `ff9f0a`, `#12` | unit test of S3 and S6.4 | no |
| DSN-005: Brutalist hard shadow; Frosted readable over white and black | unit test of the frame values (7 px, no blur, corners 0); contrast test of S5 (composited over both) | by eye, both |
| DSN-006: text on accent; all ratios; Aero parts readable | contrast test over all 25 records, the pairs of S5 | no |
| DSN-007: every listed file case, 75 files give 64, a bad file hides none, replace asks | parser tests with the vectors of `formats-neighbours.md` 4; folder fixture | no |
| DSN-008: Instrument keeps its fill; shade 0.78 and 0.25; Neon slider accent from the start | unit test with MED-007's maths; view-model test | no |
| DSN-009: Blueprint words in capitals, no greeting; Matcha icons and greeting | view-model test; `design-blueprint.png`, `design-matcha.png` (`ci.md`) | no |
| DSN-010: Neon edge follows the outline while moving | outline test at sampled spring times (architecture 5.3 step 5) | no |
| DSN-011: Paper menu light; field border visible, orange when focused | unit test of the resolved menu, border and ring colours; a test that scans `holm-ui` sources for colour constructors with number arguments and hex colour constants | by eye |
| DSN-012 to DSN-015, DSN-038 | `design-<id>.png` against 2.10.1 references (`ci.md`; also shows the conic start of `aurora`); unit test of the Dot Matrix mapping with `09:41` and `Ü` | both, by eye |
| DSN-012 highlight and lens, DSN-013 closed notch (a still picture of the open notch shows none of them) | unit tests in `holm-ui`: highlight gradient for a pointer x, none after leaving; lens size and enlargement; hill and bubble opacity 0 at height 44 and 1 at 86 | by eye, both |
| DSN-024 | unit test of the kind table and `SkyStep` (22:00 clear, sunny day); view-model test with and without a `Player` view | by eye |
| DSN-002: banner cases of S6 step 6 (unknown saved id, dot equal to the own accent, import over the running design) | core test | no |
| DSN-024: Instrument shows the switch disabled with the reason | view-model test | no |
| DSN-040, SRV-022: every used code point is in the font | unit test of S12.1 | no |
| DSN-038: moon at clear night, snow icon at night; Cursor cube in a light and a dark design | unit test of the kind and outline table; picture test | no |
| S7, S8 and the state table: a dead worker, a second `RestartRequested` | core test with `WorkerDied` in each state and two requests | no |
| DSN-007: the AI prompt names every member of `formats-neighbours.md` 4.2 | unit test over the prompt text | no |
| OVL-043: language change and *Restart now* give one running instance in the new language; a failed start keeps Holm running | end to end in CI; core test with `SuccessorStarted` false | both |

## Not in this document

- Choice between two asked forms: the clipboard keeps `WriteClipboard` and `ClipboardWritten` (`tools.md`,
  `events-and-effects.md`, both platform documents), not a second `Clipboard::Put` path to the backend.
- Winter scenes and Verity (DSN-016 to DSN-023, DSN-025 to DSN-031): `winter-and-verity.md`.
- Widgets, focus, screen-reader names, fonts and the text catalogue (DSN-033 to DSN-037, DSN-039, DSN-041):
  `widgets-and-text.md`.
- Notch shape and motion: `overlay-window.md`, `motion.md`.
- Cover decoding, blur and the shade formula (MED-006, MED-007): `media.md`.
- Hearing the media state (`MediaState` of `media.md`): no step here needs it (S9, S11), so `Look` does not hear it (fewest
  parts).
- The file `designs/`, atomic write and private folders: `storage.md`; the bytes of a design file: `formats-neighbours.md`.
- Which settings travel with the account (`Design` and `AccentColor` do not, decision DSN-003 (a)): `account-sync.md`.
- Left open: the wording of the four corrected descriptions and of the replace question (*proposal*); changing design without
  restart (DSN-002 (a)) is later.
