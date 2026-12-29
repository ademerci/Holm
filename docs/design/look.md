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
| Loaded own designs | `Vec<Design>`, at most 64, in file-name order | `Look` area | `designs/<id>.json`, text as the user gave it (`formats-neighbours.md` 4) | the list yes, the files no |
| Saved choice | `Design` text, `AccentColor` text | settings (`storage.md`) | `settings.json` | no |
| Running look | `Running { design: Design, accent: Argb, load_failed: bool }` | `Look` area, fixed at start | no | yes |
| Sky picture state | `Sky { kind, stars, opacity }` | `Look` area | no | yes |
| Wash state | current and fading cover picture, shade | `Media` area makes it (MED-006, MED-007); `Look` only reads the design factor | no | yes |
| Import in progress | state of the table below: `Option<OpId>`, the read text, the parsed design | `Look` area | no | yes |
| Replaced the running design in this run | `bool`, for the banner (S6.5) | `Look` area | no | yes |

The types of this document live in `holm-view` (`view::design`), the rules of the `Look` area in `holm-core`. A `Design` holds: id, name, description, layout (`Classic` or `Instrument`), fill colours (1 to 8) with stops and kind
(`Solid`, `Vertical`, `Diagonal`, `Conic`), edge colour and width, glow, ink, accent, on-accent, toggle, the ten window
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
| `Copied { op, result: Result<u64, Busy> }` | `Platform` | answer to `Clipboard::Put`: the AI prompt is on the clipboard, or the clipboard was busy |

`ReadFail` is `Link`, `Missing`, `TooBig` or `Io(text)`, the cases of `formats-neighbours.md` 4.4 step 1.

The texts of `designs/` come as pairs (file name, decoded text) in the order and within the limits of
`formats-neighbours.md` 4.4 ("Loading the folder"): in `Started` (S2 step 3) or as the answer to `Disk::Load(Designs)`
(`storage.md`). The one parser of design texts is a pure function in `holm-view`; the disk thread hands over text and does
not parse, because the checks need the built-in designs.

Facts heard: `Started` (`System`), designs loaded (`Data`), the media state (`Media`: song, cover present, playing), the
weather (`Outside`: `WeatherNow(Option<(code, is_day)>)`, `None` with weather off or no forecast), `RestartRequested`
(`Hub`, S7), the clock minute (`System` timer), `AccentPicked(Argb)` (`Tools`), and the answer to the replace
question (`Hub`). Facts raised: `PickAccent` (to `Tools`), `AskReplace { name }` (to `Hub`), settings changed (to `Data`,
which saves by `storage.md` S4).

Intents (`Event::Ui(Intent::Look(..))`): `DesignPageShown`, `ChooseDesign(id)`, `ChooseAccent(AccentChoice)` where
`AccentChoice` is `Own`, `Dot(n)` or `Hex(String)`, `PickAccentFromScreen`, `ImportDesign`, `CopyAiPrompt`,
`PointerOnRim(Option<x>)` (Prism Glass highlight). *Restart now* is not a `Look` intent (S7).

Effects:

| Effect | Target | Meaning |
| --- | --- | --- |
| `Disk::Load(Designs)` | `Disk` | list and read `designs/` (`storage.md`) |
| `PickDesignFile(OpId)` | `Ui` | open the system file picker for one `*.json` |
| `ReadDesignFile(OpId, PathBuf)` | `Disk` | read one picked file |
| `WriteDesign(OpId, file name, text, replace: bool)` | `Disk` | atomic write into `designs/` by `storage.md` S5; with `replace` false an existing file answers `Exists`; without the write permit it answers `NoPermit` at once |
| `Clipboard::Put(OpId, text)` | `Platform` | the AI prompt |
| `RequestEnd(EndReason::Restart)` | `Program` | on `RestartRequested` (S7) |

View updates:

- `LookView { design: Design, accent: Argb, colours: every derived colour of S1 and S4 resolved, backdrop: Blur, Acrylic or None, window_corners: Option<radius>, wash: bool }`, read by every painter.
- `DesignPageView { tiles: list of { id, name, description, the tile design }, marked: Option<id>, accent_text: String, dot: Option<n>, restart_due: bool, load_failed: bool, message: Option<Text> }`.
- `SkyView { kind: Option<{ left, right, stars }> }`; `None` means no sky.

## Steps

**S1. The design record.**
1. The 25 built-in designs are constants in `holm-view`, written from the tables of DSN-001 in that order. The id is the
   key; Prism Glass is `liquid`, Frutiger Aero is `aero`, Festive is `festive` (DSN-001 edge cases).
2. Gradient stops are even, except `aero` and `liquid` (DSN-001, under the fill table). The conic fill is centred and
   started as DSN-001 says.
3. A colour that is `None` is derived on request, by the rule under the window-colour table of DSN-001 (card = ink with
   alpha `14`, and so on; toggle = accent; window edge = edge colour if any, else ink `2E`). A design is dark when its ink
   has a relative luminance over 0.5. The edge width of a design that states none is 1.5 (also of an own design that sets
   `edge` on a base without one); it is drawn only where there is an edge colour. "The opaque panel" is the panel colour
   with alpha `FF`.
4. In the notch, secondary text is ink `A6` and faint text ink `66` in every design; only `liquid` uses its own dim and
   faint colours there too (DSN-001 edge cases).
5. Text on the accent is white if white reaches a contrast of 3 against it, else `0B0B0C`. Text on badges and initials is
   black or white, whichever contrasts more (DSN-006). Both are always computed; the column "On accent" of the table only
   checks the computation.
6. Four built-in descriptions promise things that are not drawn and are replaced (decision DSN-001 (a); wording
   *proposal*): `retro98` "Plain grey, navy accent and square corners"; `material` "Soft pastel surfaces and very round
   corners"; `mica` "Tinted like Windows 11, with small corners"; `dotmatrix` "Black and white, dot letters and a red
   accent". All other descriptions are those of DSN-001.

**S2. Which design runs** (at `Started`, before the first picture).
1. Read `Design` and `AccentColor` from the settings already loaded by `storage.md`.
2. If `Design` is empty: `InstrumentLook` true gives `instrument`, false gives `classic` (DSN-003). A value of
   `InstrumentLook` that arrives later through the account never changes the running look or the saved `Design`.
3. If the saved id starts with `custom-` (that exact case), the disk thread reads `designs/` right after `settings.json`
   and before the program sends `Started`, which carries the texts. So the first picture already has the own design; Holm
   never draws Classic first and then switches. The core parses each text by `formats-neighbours.md` 4.2 to 4.5, keeps at
   most 64 good designs, and of two with the same id keeps the first. Otherwise the folder is read when the Design page is
   first shown in a run (`DesignPageShown`: `Disk::Load(Designs)`); until the answer the page shows the built-in tiles.
4. The running design is the first, among built-in then loaded designs, whose id equals `Design` without regard to
   letter case. None found, or the chosen file broken, too big or missing: Classic runs, `Design` keeps its text, and
   `load_failed` is set so that the Design page says "The chosen design could not be loaded."
5. An own design based on an artwork id takes the base's colours, corners and font but no artwork; its fill stops are
   spread evenly; one based on `liquid` gets the ordinary glass window (DSN-007 edge cases).
6. The accent is applied by S3. The result is frozen as `Running` for the run.

**S3. Accent** (DSN-004). `AccentColor` empty or unreadable: the design's own accent and toggle. Otherwise it is read by
the colour rule of `formats-neighbours.md` 4.3, made opaque, replaces the accent, and the toggle becomes that accent (so
Classic's green switches take it). In wash designs the equaliser and seek bar keep the cover's colour (S9).

**S4. Surfaces that follow the design.**
1. *Layout* (DSN-009): every part in the table of DSN-009 takes the classic or instrument column. Layout and corners are
   independent. Capitals apply to page titles and tool-row words only.
2. *Holm window* (DSN-005): corners are the design's; rows and buttons use the smaller of the classic size and that size
   times corners / 14. Border as wide as the design's edge, else 1 px. Shadow: soft (4 px down, blur 28, half black)
   inside a 16 px margin, or hard (7 px right and down, no blur) when the design has a hard shadow colour. Dialogs use the
   opaque panel mixed 8 % toward the ink. Maximised: no margin, no round corners.
3. *Glass* designs: no shadow margin, see-through window, blurred desktop where the system allows (*Windows and Linux*),
   square corners; Prism Glass instead has corners 36, no border and the floating sidebar of DSN-005. The notch is never
   blurred. `hub.md` creates the window from `LookView`: it sends `SetBackdrop` with `Blur` for `liquid`, `Acrylic` for
   every other glass design and `None` for the rest, and `SetCorners` with 36 only for `liquid` (`platform-windows.md`).
4. *Parts that follow the design* (DSN-011, decision (a)): menus, tooltips, text-field borders in the notch, their focus
   ring, the missing-cover tile and the empty part of the usage ring take the colours of *Drawing measures* DSN-011.
5. *Fixed colours*: the colours that do not follow the design are exactly the list of DSN-011 (status green, red and
   gold; usage ring colours; battery; brand marks; update badge blue; timer and microphone orange; call and device green
   and red; the large clock's four). No painter holds a colour literal. Every colour that a chapter fixes (these, the
   artwork, sky, winter, shadows, the Classic menu `F7202022`, the clock colours) is a named constant in one colour module
   of `holm-view`, and a test fails on a colour literal in `holm-ui`.

**S5. Readability** (DSN-006). The contrast is the WCAG ratio, computed as in `formats-neighbours.md` 4.4 step 8. The rules
for built-in designs are checked by a test over all 25 records, never at run time. For a see-through colour (Frosted
Glass, DSN-005; `liquid`, DSN-006) the test first lays it over black and over white and requires the ratio on both.
Imported designs pass only the checks of S8 step 4.

Parts keep their text readable by taking it from the pair the test covers: check boxes of the start page, account details
and chat shortcuts write in ink on the card or panel; text in initials and unread badges follows S1 step 5. In `aero`
these surfaces are opaque.

**S6. Design page** (DSN-002, DSN-004). Order: banner; built-in tiles then own tiles; accent; own designs with *Import a
design…*, *Copy AI prompt* and the message line.
1. A tile is 132×84 in the design's colours and artwork, as *Drawing measures* DSN-002 says; pointing shows the description;
   the screen-reader name is the design name. Names are English in every language; descriptions are translated.
2. The marked tile is always the saved `Design` (compared without letter case), also after the page was left. A tile's
   accent bar and artwork use the tile design's own colours; only the 2.5 px border of the marked tile uses the running
   accent.
3. `ChooseDesign` from the left button only: set `Design`, mark the tile, raise settings changed.
4. Accent: button "The design's own" saves an empty text; a dot saves its colour; the hex field applies on Enter or when
   it loses focus, adds a missing `#`, takes exactly six hex digits, saves them in capitals; an empty field saves empty;
   anything else brings the old text back. The chosen dot has a 2 px ring in ink; dots are 28 px, 10 px apart; their names
   are translated and given to screen readers.
5. "Pick from screen" raises `PickAccent`. `Tools` captures the screen and opens the picker of TLA-022, but the Holm window
   stays where it is, there is no 250 ms wait, nothing goes on the clipboard, no card shows and nothing is counted. A pick
   comes back as `AccentPicked` and is saved as `#RRGGBB`; cancel changes nothing; a screen that cannot be read shows
   "Can't pick colors right now". A second click while the picker is open does nothing.
6. The banner "Restart Holm to apply your changes." with **Restart now** shows while the saved `Design` or `AccentColor`
   differs from the running one, or after an import replaced the running design in this run. It is computed from those
   values, so it is still there after leaving the page and coming back (DSN-002); choosing the running design and accent
   again hides it. The language banner is `hub.md`'s (HUB-019).

**S7. Restart** (OVL-043, decision: keep the banner). There is one restart path for design, accent and language. **Restart
now** sends the intent `Hub::Restart` (`view-models.md`); with unapplied drafts the question of HUB-006 comes first and
*Keep editing* stops it (HUB-019). `Hub` then raises `RestartRequested`, on which `Look` asks with
`RequestEnd(EndReason::Restart)`. The program ends as in
`first-start.md` P3: pending saves are written first, then the new process is started with `--restart` just before the old
one exits. The new process waits for the lock (50 tries, 200 ms apart; after 10 s it acts as a normal second start) and
reads design, accent and language once. If the new process cannot be
started, Holm stays running and shows "Holm couldn't restart. Quit it and start it again." (*proposal*).

**S8. Import** (DSN-007).
1. `ImportDesign`: ignored while an import runs; else `PickDesignFile`. No path: nothing.
2. `ReadDesignFile`: the disk worker refuses a link, a missing file or a file over 65,536 bytes before reading
   (`formats-neighbours.md` 4.4 step 1).
3. Parse by `formats-neighbours.md` 4.4 steps 3 to 8, in that order; the first failure gives one line with its reason
   (translated, decision R7) and nothing is written. A decoded text of more than 65,536 bytes as UTF-8 is refused as too
   big. The readability checks are exactly those of step 8 (decision: as before, not stricter).
4. Id: by `formats-neighbours.md` 4.5. The target file is that of the first loaded design with this id, else `<id>.json`,
   so that no older file of the same id hides the new one. If a loaded design has the id, raise `AskReplace { name }`; else
   `WriteDesign` with `replace` false, and if that answers `Exists`, raise `AskReplace`.
5. The question is a card of the Holm window in its queue (HUB-007): "Replace the design “{name}”?" with *Replace* and
   *Cancel* (*proposal*). Esc, *Cancel*, or closing Holm mean no: nothing changes. *Replace* sends `WriteDesign` with
   `replace` true.
6. `WriteDesign` writes the decoded text, UTF-8 without byte order mark. On success the design takes its place in the
   loaded list (file-name order, replacing the entry of that id) and gets a tile, `Design` = id is saved, and the page shows
   "“{name}” is imported and chosen." with the banner. As in 2.10.1, an import is taken although 64 designs are loaded.
7. `CopyAiPrompt`: `Clipboard::Put` with the prompt below; `Copied` with `Ok` shows "Copied. Paste it into your AI and describe
   the look you want.", with `Busy` "The clipboard is busy; try again."
8. There is no button to remove a design (decision: none for now).

The prompt is English in every language. `{ids}` is the 25 built-in ids in order, joined by ", ". The text ends after
"The design I want:" and a line break.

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
blurred cover and its black layer come from `Media` (MED-006, MED-007); `Look` multiplies the layer's opacity by the
design's factor (1, `album` 0.55, own designs `coverShade`). Fade in 700 ms (sine, slowing down), out 500 ms (linear); with
animations off at once. Layer order: fill, grids and surface details, cover, edge and rim. Equaliser, seek bar and lit
shuffle or repeat take the cover colour in wash designs, the accent in others; in December, with `MediaColors` on, `Media`
mixes ice into that colour in all designs (MED-007). The volume slider in the open notch is ink
in wash designs and accent in all others from the first frame (decision (a)). The closed volume pop-out is the seek-bar
colour while music plays, else ink.

**S10. Edge, glow and artwork.**
1. Edge (DSN-010): drawn along the notch outline, inside the shape, over fill and cover, recomputed from the same outline
   as the shape in every frame. With glow, an inward blur of 10 in the edge colour.
2. Artwork is chosen by the `artwork` tag, never by the name. Each is drawn from *Drawing measures*: Prism Glass rim,
   highlight under the pointer and lens knobs (DSN-012, with S10 step 5); Aero sky, hills and bubbles, with hills and bubbles at opacity
   (height − 44) / 42 clamped to 0..1 in the notch (DSN-013); Dot Matrix letters and grid (DSN-014); Blueprint grid, Margin
   Notes lines, Command Deck cursor that does not blink, nothing on surfaces under 20×12 px (DSN-015).
3. Dot Matrix text: every character mapped first (small letters to capitals, long dashes to `-`, special spaces to space);
   if one has no dots, the whole text is drawn in the normal font (decision (a)). Digits are equally wide.
4. The Prism highlight is the only artwork that needs input: `PointerOnRim` moves it; leaving clears it. It costs a
   redraw only while the pointer moves over the notch.
5. Prism Glass, what the measures leave out. On the notch outline, with d the rim depth: shade 2d wide, then the inner lip
   with the same colour stops as the shade, 1.3d wide, then the fringe 0.75d wide, then the reflection 1.6 px. The highlight
   is a 2.5 px line along the outline painted with a gradient transparent, white, transparent that runs from
   (c − 0.18, 0.38) to (c + 0.18, 0.62) in parts of the notch's box, c the pointer's x in those parts. The tool tray is a
   pill with corners 17 around the tool row, centred, with 2 px at each side of the row, filled with the floating surface
   gradient of DSN-012 (own colour = card) and the static rim of DSN-012; it is hidden with the row.

**S11. Sky** (DSN-024). Only in wash designs, with `SkyColors` on, in the open notch with no song (a paused song counts;
with *Media controls* off it shows anyway). The kind is the first match of the DSN-024 table; code and day or night come from
`WeatherNow`, else 7:00 to 18:59 is day; only "cloudy" counts as cloudy. Fade in 520 ms after 60 ms, out 160 ms; with
animations off at once. The picture is still: after the fade no redraw. In designs without wash (`LookView.wash` false) the
switch on the Weather page is shown disabled with the reason "Sky colours need a design with cover colours."

**S12. Icons and drawn symbols.**
1. Icon font (DSN-040, SRV-022): `HolmIcons.ttf` and `HolmIcons-LICENSE.txt` are taken byte for byte from the released
   2.10.1 (tag `v2.10.1`) and shipped with the program. Code points come from the DSN-040 table. Every code point the
   program uses is a value of one `Icon` enum in `holm-view`, and a unit test fails if the font has no glyph for one of
   them. The five symbols marked "no" are not in the enum; the font file is not cut.
2. Weather, media and the update badge are drawn from the outlines of *Drawing measures* DSN-038, in ink (dim beside the
   idle clock). Clear and partly cloudy take the day or the night outline by the weather's day flag; every other kind has
   one outline for both.
3. AI marks (AI-016), all on a 24×24 grid, in ink, so readable in light and dark designs:
   - Claude: 13 round-capped strokes of width 2.35 from the centre (12, 12), each from radius 1.2 to radius r at angle a
     (degrees clockwise from twelve o'clock), as (a, r): (−4, 10.6), (27, 8.4), (52, 10.2), (83, 9.0), (113, 10.8),
     (141, 8.2), (168, 10.4), (197, 9.4), (226, 10.9), (254, 8.0), (284, 10.1), (313, 8.8), (338, 9.7).
   - Codex: the filled "openai" icon of Simple Icons.
   - Antigravity: the filled one-colour mark of Lobe Icons.
   - Cursor: a plain cube, not the brand's logo. Stroke 1.9, round joins and caps:
     `M12,2.5 L20.5,7.25 L20.5,16.75 L12,21.5 L3.5,16.75 L3.5,7.25 Z M3.5,7.25 L12,12 L20.5,7.25 M12,12 L12,21.5`; top face
     filled: `M12,2.5 L20.5,7.25 L12,12 L3.5,7.25 Z`.
   - Pi: the letter "π" semibold. An unknown tool: "AI" at 0.7 of the size.
4. Pictures on a white tile (corners 28 %, picture 76 %): `chatgpt.png`, `claude.png`, `copilot.png`, `gemini.png`,
   `github-copilot.png` of the released 2.10.1 with their `LICENSE.txt`, taken byte for byte.
5. Messenger marks (NTF-003): a white mark on a tile in the brand colour, corners 28 %; the mark is scaled to fit a box of
   66 % of the tile (Discord 76 % wide, 58 % high). Outlines are those of Simple Icons release 11.15.0 (CC0).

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
`ChooseDesign`, an accent change, `PickAccentFromScreen`, `AccentPicked`, `CopyAiPrompt`, `Copied`, `DesignPageShown`
and designs loaded act the same in every state and leave it: they save and mark, start the picker, save the picked colour,
copy, show the message, load the list once, replace the list.

| State \ Event | `ImportDesign` | `FilePicked` | `ImportRead` | Answer to `AskReplace` | `DesignWritten` | `Ending` |
| --- | --- | --- | --- | --- | --- | --- |
| Idle | `PickDesignFile`; Picking | dropped (late); Idle | dropped; Idle | dropped; Idle | dropped; Idle | nothing |
| Picking | ignored | path: `ReadDesignFile`, Reading; none: Idle | dropped | dropped | dropped | `Cancel`; gone |
| Reading | ignored | dropped | refused: message, Idle; good, id free: `WriteDesign`, Writing; id taken: `AskReplace`, Asking | dropped | dropped | `Cancel`; gone |
| Asking | ignored | dropped | dropped | yes: `WriteDesign` with `replace`, Writing; no: Idle | dropped | gone (means no) |
| Writing | ignored | dropped | dropped | dropped | ok: list, save `Design`, message, banner, Idle; `Exists`: `AskReplace`, Asking; other failure: message, Idle | a write under way finishes (`events-and-effects.md` F); `Design` may stay the old one |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| S2 | `designs/` missing, a link, unreadable | the chosen own design shows as Classic, the page says it could not be loaded | `Design` text, all files | at the next start |
| S2 | one file broken, too big or a link | that design is not offered; all others are | every file, untouched | at the next start |
| S2 | `Design` names an unknown id | Classic, page message | `Design` text | at the next start |
| S3 | `AccentColor` unreadable | the design's own accent | the text in the file | at the next start |
| S6 | settings cannot be saved | `storage.md` S5 and S6 messages; tile stays marked | the old file | by `storage.md` |
| S2 | the folder cannot be listed (`LoadFailed`) | built-in tiles only; a chosen own design runs as Classic with the page message | all files | at the next start |
| S6 | the screen cannot be read for the picker | "Can't pick colors right now" | the accent | when the user clicks again |
| S7 | the new process cannot be started, or `first-start.md` forces the end | nothing runs, or as P3 step 4 | all files | when the user starts Holm |
| S7 | the new process does not get the lock in 10 s | it acts as a second start (`first-start.md`) | all files | when the user starts Holm |
| S8 | read refused or JSON wrong | one line with the reason of `formats-neighbours.md` 4.4 | nothing written | when the user imports again |
| S8 | disk full, write refused, a link, or no write permit yet (quiet time, failed backup) | "Holm couldn't save the design.", with the error code of `storage.md` if there is one | the old file of that id, if any | when the user imports again |
| S8 | clipboard busy | "The clipboard is busy; try again." | nothing | when the user clicks again |
| S10 | a Dot Matrix text has a character without dots | the text in the normal font | nothing | not needed |
| S12 | a used code point is missing in the font | the test fails | nothing ships | after the font or the code is fixed |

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
- Blur behind glass designs: where the system grants it. On Windows the Prism Glass window is cut to its round shape; on
  Linux it is not, and which desktops grant blur is not known (DSN-005). Without blur the window is plainly see-through;
  the readability rule over white and black desktops (DSN-006) makes this safe.
- `designs/` and its files are private to the user (Linux 0700 and 0600), as `storage.md` lays down.
- Nothing is hidden on either system.

## Tests

| Acceptance line | Test | Real system |
| --- | --- | --- |
| DSN-001: each id runs with its values; no design gives Classic; `liquid` gives Prism Glass | unit test over the record table against the chapter tables; start with fixture settings | no |
| DSN-001: every feature the description names can be seen | picture comparison per design (`ci.md`) against the descriptions of S1 step 6 | both |
| DSN-002: Neon click saves, banner, notch stays Classic, after restart Neon; page re-opened marks Neon | core test with intents; restart end to end in CI | both, once |
| DSN-003: the three settings cases; `InstrumentLook` from the account changes nothing | unit test of S2; account fixture | no |
| DSN-004: `#FF9F0A`, `nonsense`, `ff9f0a`, `#12` | unit test of S3 and S6.4 | no |
| DSN-005: Brutalist hard shadow; Frosted readable over white and black | picture test; contrast test of S5 (composited over both) | no |
| DSN-006: text on accent; all ratios; Aero parts readable | contrast test over all 25 records | no |
| DSN-007: every listed file case, 75 files give 64, a bad file hides none, replace asks | parser tests with the vectors of `formats-neighbours.md` 4; folder fixture | no |
| DSN-008: Instrument keeps its fill; shade 0.78 and 0.25; Neon slider accent from the start | unit test with MED-007's maths; view-model test | no |
| DSN-009: Blueprint words in capitals, no greeting; Matcha icons and greeting | view-model and picture test | no |
| DSN-010: Neon edge follows the outline while moving | outline test at sampled spring times (architecture 5.3 step 5) | no |
| DSN-011: Paper menu light; field border visible, orange when focused | picture test; a test that no painter uses a colour literal outside the fixed list | no |
| DSN-012 to DSN-015, DSN-024, DSN-038 | picture comparison against 2.10.1 references; Dot Matrix `09:41` and `Ü`; sky at 22:00 clear | both |
| DSN-024: Instrument shows the switch disabled with the reason | view-model test | no |
| DSN-040, SRV-022: every used code point is in the font | unit test of S12.1 | no |
| DSN-038: moon at clear night, snow icon at night; Cursor cube in a light and a dark design | unit test of the kind and outline table; picture test | no |
| DSN-007: the AI prompt names every member of `formats-neighbours.md` 4.2 | unit test over the prompt text | no |
| OVL-043: language change and *Restart now* give one running instance in the new language | end to end in CI | both |

## Not in this document

- Choice between two asked forms: the clipboard answer is `Copied { op, result }` after `Clipboard::Put`, the one form of
  `events-and-effects.md` and `chat.md`, not a second pair of clipboard names.
- Winter scenes and Verity (DSN-016 to DSN-023, DSN-025 to DSN-031): `winter-and-verity.md`.
- Widgets, focus, screen-reader names, fonts and the text catalogue (DSN-033 to DSN-037, DSN-039, DSN-041):
  `widgets-and-text.md`.
- Notch shape and motion: `overlay-window.md`, `motion.md`.
- Cover decoding, blur and the shade formula (MED-006, MED-007): `media.md`.
- The file `designs/`, atomic write and private folders: `storage.md`; the bytes of a design file: `formats-neighbours.md`.
- Which settings travel with the account (`Design` and `AccentColor` do not, decision DSN-003 (a)): `account-sync.md`.
- Left open: the wording of the four corrected descriptions and of the replace question (*proposal*); changing design without
  restart (DSN-002 (a)) is later.
