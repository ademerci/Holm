# Look: designs, colours, contrast, artwork, cover colours and icons

Design document, one draft (Phase 2, step 6). Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md`
(chapters 2.6, 5.3, 7.1 and 13), `docs/open-decisions.md`, and the contracts `formats-neighbours.md` (section 4, imported
designs) and `formats-files.md` (the members `Design`, `AccentColor`, `SkyColors`, `InstrumentLook` and the folder
`designs/`). The numbers of every design, every colour and every outline are in `docs/features/designs.md` (tables of
DSN-001, DSN-009, *Drawing measures*); this document points to them and does not copy them.

**Conflicts for the planner**

1. **The `Look` area has no effects.** `events-and-effects.md` gives the area `Look` events, intents and view updates,
   but no effects. Importing a design needs a file picker, a file read, a file write and the clipboard (DSN-007), and
   "Restart now" needs the program to start a new process (OVL-043). This document gives `Look` four effects (section
   *Inputs and outputs*); the column "Effect" of `Look` in `events-and-effects.md` has to become "yes". The other way,
   routing them through `Hub` or `Data`, would split one feature across three areas.
2. **Who explains the restart banner.** `README.md` gives OVL-043 to this document; `first-start.md` (section *Not in
   this document*) sends the banner to `overlay-window.md` and `hub.md`. This document explains the banner and the
   trigger (S7); the lock wait stays in `first-start.md`. `first-start.md` needs one word changed.
3. **Menu colour in Classic.** *Drawing measures* (DSN-011) says menus use "the opaque panel colour, in Classic exactly
   `F7202022`". Classic's panel in the DSN-001 table is `FA1E1E20`, made opaque `FF1E1E20`; neither is `F7202022`. This
   document follows the sentence (Classic menus stay `F7202022`, all other designs the opaque panel), because
   "the chapter wins" and 2.10.1 looks that way. The planner fixes the wording in the chapter.
4. **Descriptions that promise more than is drawn** (DSN-001, decision (a)): the four corrected descriptions are new visible
   texts. No chapter gives the new words; they are needed in the text catalogue of `widgets-and-text.md` before building.
5. **Writing `Design` once at the first start** (DSN-003) is done by `first-start.md` (taking over old data); this document
   only gives the rule that turns `InstrumentLook` into an id.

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
| Running look | `Look { design: Design, accent: Argb, load_failed: bool }` | `Look` area, fixed at start | no | yes |
| Sky picture state | `Sky { kind, stars, opacity }` | `Look` area | no | yes |
| Wash state | current and fading cover picture, shade | `Media` area makes it (MED-006, MED-007); `Look` only reads the design factor | no | yes |
| Import in progress | `Option<OpId>` and the picked path | `Look` area | no | yes |

A `Design` holds: id, name, description, layout (`Classic` or `Instrument`), fill colours (1 to 8) with stops and kind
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
| `DesignsRead { op, files: Vec<(name, Result<String, ReadFail>)> }` | `Disk` worker | the texts of `designs/` at start, already limited by S2 |
| `FilePicked { op, path: Option<PathBuf> }` | `Ui` | the file picker closed |
| `ImportRead { op, text: Result<String, ReadFail> }` | `Disk` worker | the picked file, read by `formats-neighbours.md` 4.4 step 1 |
| `ImportWritten { op, result: Result<(), DiskFail> }` | `Disk` worker | the design file was written |
| `Copied { op, ok: bool }` | `Platform` | the AI prompt reached the clipboard, or the clipboard was busy |

The `Look` area also hears the facts `Started` (`System`), the media state (`Media`: song, cover present, playing), the
weather (`Outside`), and the clock minute (`System` timer), as `events-and-effects.md` part A hands facts to every area that
hears them.

Intents (`Event::Ui(Intent::Look(..))`): `ChooseDesign(id)`, `ChooseAccent(AccentChoice)` where `AccentChoice` is `Own`,
`Dot(n)`, `Hex(String)` or `Picked(Argb)`, `ImportDesign`, `ConfirmReplace(bool)`, `CopyAiPrompt`, `RestartNow`,
`PointerOnRim(Option<x>)` (Prism Glass highlight).

Effects (`Look` targets, see conflict 1):

| Effect | Target | Meaning |
| --- | --- | --- |
| `ReadDesigns(OpId)` | `Disk` | list and read `designs/` by S2 |
| `PickDesignFile(OpId)` | `Ui` | open the system file picker for one `*.json` |
| `ReadDesignFile(OpId, PathBuf)` | `Disk` | read one picked file |
| `WriteDesign(OpId, id, text)` | `Disk` | atomic write of `designs/<id>.json` by `storage.md` S5 |
| `CopyText(OpId, text)` | `Platform` | clipboard |
| `SaveSettings` | `Data` | the changed `Design` or `AccentColor`, by `storage.md` S4 |
| `Restart` | program | start Holm with `--restart`, then end this one (`events-and-effects.md` part F) |

View updates: `LookView` (the running design with all derived colours resolved, read by every painter), `DesignPageView`
(tiles, marked tile, banner, messages), `SkyView`.

## Steps

**S1. The design record.**
1. The 25 built-in designs are constants in `holm-view`, written from the tables of DSN-001 in that order. The id is the
   key; Prism Glass is `liquid`, Frutiger Aero is `aero`, Festive is `festive` (DSN-001 edge cases).
2. Gradient stops are even, except `aero` and `liquid` (DSN-001, under the fill table). The conic fill is centred and
   started as DSN-001 says.
3. A colour that is `None` is derived on request, by the rule under the window-colour table of DSN-001 (card = ink with
   alpha `14`, and so on; toggle = accent; window edge = edge colour if any, else ink `2E`). A design is dark when its ink
   has a relative luminance over 0.5.
4. In the notch, secondary text is ink `A6` and faint text ink `66` in every design; only `liquid` uses its own dim and
   faint colours there too (DSN-001 edge cases).
5. Text on the accent is white if white reaches a contrast of 3 against it, else `0B0B0C`. Text on badges and initials is
   black or white, whichever contrasts more (DSN-006).

**S2. Which design runs** (at `Started`, before the first picture).
1. Read `Design` and `AccentColor` from the settings already loaded by `storage.md`.
2. If `Design` is empty: `InstrumentLook` true gives `instrument`, false gives `classic` (DSN-003). A value of
   `InstrumentLook` that arrives later through the account never changes the running look or the saved `Design`.
3. If the id starts with `custom-`, send `ReadDesigns`. The disk worker skips the folder if it is a link, takes the
   `*.json` names in the order of `formats-neighbours.md` 4.4 ("Loading the folder"), looks at most at 128, skips links
   and files over 65,536 bytes, and returns the texts. Holm parses each by `formats-neighbours.md` 4.2 to 4.5, keeps at most
   64 good designs, and of two with the same id keeps the first. The Design page needs the same list, so the read is also
   made when the page opens for the first time in a run.
4. The running design is the first, among built-in then loaded designs, whose id equals `Design` without regard to
   letter case. None found, or the chosen file broken, too big or missing: Classic runs, `Design` keeps its text, and
   `load_failed` is set so that the Design page says "The chosen design could not be loaded." (text id in
   `widgets-and-text.md`).
5. An own design based on an artwork id takes the base's colours, corners and font but no artwork; its fill stops are
   spread evenly; one based on `liquid` gets the ordinary glass window (DSN-007 edge cases).
6. The accent is applied by S3. The result is frozen as `Look` for the run.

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
   blurred.
4. *Parts that follow the design* (DSN-011, decision (a)): menus, tooltips, text-field borders in the notch, their focus
   ring, the missing-cover tile and the empty part of the usage ring take the colours of *Drawing measures* DSN-011.
5. *Fixed colours*: exactly the list of DSN-011 (status green, red and gold; usage ring colours; battery; brand marks;
   update badge blue; timer and microphone orange; call and device green and red; the large clock's four). No other
   colour in a painter is a literal; a test reads the painters' colour table (S5).

**S5. Readability** (DSN-006). The contrast is the WCAG ratio, computed as in `formats-neighbours.md` 4.4 step 8. The rules
for built-in designs are checked by a test over all 25 records, never at run time. Imported designs pass only the checks
of S8 step 4.

**S6. Design page** (DSN-002, DSN-004). Order: banner; built-in tiles then own tiles; accent; own designs with *Import a
design…*, *Copy AI prompt* and the message line.
1. A tile is 132×84 in the design's colours and artwork, as *Drawing measures* DSN-002 says; pointing shows the description;
   the screen-reader name is the design name. Names are English in every language; descriptions are translated.
2. The marked tile is always the saved `Design` (compared without letter case), also after the page was left.
3. `ChooseDesign` from the left button only: save `Design` at once (`SaveSettings`), mark the tile.
4. Accent: button "The design's own" saves an empty text; a dot saves its colour; the hex field applies on Enter or when
   it loses focus, adds a missing `#`, takes exactly six hex digits, saves them in capitals; an empty field saves empty;
   anything else brings the old text back. "Pick from screen" uses TLA-021 and saves its colour. The chosen dot has a 2 px
   ring in ink; dots are 28 px, 10 px apart; their names are translated and given to screen readers.
5. The banner "Restart Holm to apply your changes." with **Restart now** shows while the saved design, the saved accent or
   the saved language differs from the running one; choosing the running design again shows none.

**S7. Restart** (OVL-043, decision: keep the banner). `RestartNow` sends `SaveSettings` if a save is pending, waits for its
answer, then sends `Restart`. The program starts Holm with `--restart` and ends by `events-and-effects.md` part F. The new
process waits for the lock as `first-start.md` says (50 tries, 200 ms apart; after 10 s it acts as a normal second start)
and reads design, accent and language once.

**S8. Import** (DSN-007).
1. `ImportDesign`: refused while an import runs; else `PickDesignFile`. No path: nothing.
2. `ReadDesignFile`: the disk worker refuses a link, a missing file or a file over 65,536 bytes before reading
   (`formats-neighbours.md` 4.4 step 1).
3. Parse by `formats-neighbours.md` 4.4 steps 2 to 8, in that order; the first failure gives one line with its reason
   (translated, decision R7) and nothing is written.
4. Readability checks are exactly those of 4.4 step 8 (decision: as before, not stricter).
5. Id: by `formats-neighbours.md` 4.5. If a loaded design has the same id, ask "Replace the design “{name}”?"; on no,
   nothing changes (decision: ask).
6. `WriteDesign` with the decoded text, UTF-8 without byte order mark, by `storage.md` S5. On success save `Design` = id,
   show "“{name}” is imported and chosen." and the banner.
7. `CopyAiPrompt`: `CopyText` with the English prompt; `Copied` true shows "Copied. Paste it into your AI and describe the
   look you want.", false "The clipboard is busy; try again." The prompt names every member of `formats-neighbours.md` 4.2,
   also `cardStrong`, `hover`, `selected`, `windowEdge`, `coverShade` and `#RGB`.
8. There is no button to remove a design (decision: none for now).

**S9. Cover wash** (DSN-008). Only designs with wash (`classic`, `festive`, `album`, own designs with `coverColors`). The
blurred cover and its black layer come from `Media` (MED-006, MED-007); `Look` multiplies the layer's opacity by the
design's factor (1, `album` 0.55, own designs `coverShade`). Fade in 700 ms (sine, slowing down), out 500 ms (linear); with
animations off at once. Layer order: fill, grids and surface details, cover, edge and rim. Equaliser, seek bar and lit
shuffle or repeat take the cover colour in wash designs, the accent in others. The volume slider in the open notch is ink
in wash designs and accent in all others from the first frame (decision (a)). The closed volume pop-out is the seek-bar
colour while music plays, else ink.

**S10. Edge, glow and artwork.**
1. Edge (DSN-010): drawn along the notch outline, inside the shape, over fill and cover, recomputed from the same outline
   as the shape in every frame. With glow, an inward blur of 10 in the edge colour.
2. Artwork is chosen by the `artwork` tag, never by the name. Each is drawn from *Drawing measures*: Prism Glass rim,
   highlight under the pointer and lens knobs (DSN-012); Aero sky, hills and bubbles, with hills and bubbles at opacity
   (height − 44) / 42 clamped to 0..1 in the notch (DSN-013); Dot Matrix letters and grid (DSN-014); Blueprint grid, Margin
   Notes lines, Command Deck cursor that does not blink, nothing on surfaces under 20×12 px (DSN-015).
3. Dot Matrix text: every character mapped first (small letters to capitals, long dashes to `-`, special spaces to space);
   if one has no dots, the whole text is drawn in the normal font (decision (a)). Digits are equally wide.
4. The Prism highlight is the only artwork that needs input: `PointerOnRim` moves it; leaving clears it. It costs a
   redraw only while the pointer moves over the notch.

**S11. Sky** (DSN-024). Only in wash designs, with `SkyColors` on, in the open notch with no song (a paused song counts;
with *Media controls* off it shows anyway). The kind is the first match of the DSN-024 table; day and night come from the
weather, else 7:00 to 18:59 is day; only "cloudy" counts as cloudy. Fade in 520 ms after 60 ms, out 160 ms; with
animations off at once. The picture is still: after the fade no redraw. In designs without wash the switch is shown
disabled with the reason "Sky colours need a design with cover colours." (text id in `widgets-and-text.md`).

**S12. Icons and drawn symbols.**
1. Icon font (DSN-040, SRV-022): the file "Holm Icons" is taken over unchanged and shipped with the program; its licence
   file goes with it. Code points come from the DSN-040 table. A build step lists every code point the program uses and
   fails if the font has no glyph for one. The five symbols marked "no" are not used; the font file is not cut.
2. Drawn symbols (DSN-038): weather, media and the update badge from the outlines of *Drawing measures* DSN-038, in ink
   (dim beside the idle clock). AI and messenger marks are shipped as pictures from Simple Icons and Lobe Icons with
   their licence files; an unknown AI tool shows "AI", a messenger without a mark its own icon, else a chat or mail symbol.

State table of the Design page (the only part with states; the running look has one state for the whole run):

| State \ Event | `ChooseDesign` / accent change | `ImportDesign` | `FilePicked` | `ImportRead` | `ConfirmReplace` | `ImportWritten` | `RestartNow` | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Idle | save, mark, banner by S6.5; Idle | `PickDesignFile`; Picking | dropped (late); Idle | dropped; Idle | dropped; Idle | dropped; Idle | S7; Restarting | nothing |
| Picking | save, mark; Picking | ignored; Picking | path: `ReadDesignFile`, Reading; none: Idle | dropped; Picking | dropped; Picking | dropped; Picking | S7; Restarting | `Cancel`; gone |
| Reading | save, mark; Reading | ignored; Reading | dropped; Reading | refused: message, Idle; good and id free: `WriteDesign`, Writing; id taken: question, Asking | dropped; Reading | dropped; Reading | S7 (the read is cancelled); Restarting | `Cancel`; gone |
| Asking | save, mark; Asking | ignored; Asking | dropped; Asking | dropped; Asking | yes: `WriteDesign`, Writing; no: Idle | dropped; Asking | S7; Restarting | nothing; gone |
| Writing | save, mark; Writing | ignored; Writing | dropped; Writing | dropped; Writing | dropped; Writing | ok: save `Design`, message, banner, Idle; failed: message, Idle | waits for `ImportWritten`, then S7 | disk write finishes (`events-and-effects.md` F) |
| Restarting | ignored | ignored | dropped | dropped | dropped | handled as in Writing, then `Restart` | ignored | program ends |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| S2 | `designs/` missing, a link, unreadable | the chosen own design shows as Classic, the page says it could not be loaded | `Design` text, all files | at the next start |
| S2 | one file broken, too big or a link | that design is not offered; all others are | every file, untouched | at the next start |
| S2 | `Design` names an unknown id | Classic, page message | `Design` text | at the next start |
| S3 | `AccentColor` unreadable | the design's own accent | the text in the file | at the next start |
| S6 | settings cannot be saved | `storage.md` S5 and S6 messages; tile stays marked | the old file | by `storage.md` |
| S7 | the new process does not get the lock in 10 s | it acts as a second start (`first-start.md`) | all files | when the user starts Holm |
| S8 | read refused or JSON wrong | one line with the reason of `formats-neighbours.md` 4.4 | nothing written | when the user imports again |
| S8 | disk full or write refused | "Holm couldn't save the design." with the `storage.md` code | the old file of that id, if any | when the user imports again |
| S8 | clipboard busy | "The clipboard is busy; try again." | nothing | when the user clicks again |
| S10 | a Dot Matrix text has a character without dots | the text in the normal font | nothing | not needed |
| S12 | a used code point is missing in the font | the build fails | nothing ships | after the font or the code is fixed |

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
| DSN-001: every feature the description names can be seen | picture comparison per design (`ci.md`), after the corrected descriptions | both |
| DSN-002: Neon click saves, banner, notch stays Classic, after restart Neon; page re-opened marks Neon | core test with intents; restart end to end in CI | both, once |
| DSN-003: the three settings cases; `InstrumentLook` from the account changes nothing | unit test of S2; account fixture | no |
| DSN-004: `#FF9F0A`, `nonsense`, `ff9f0a`, `#12` | unit test of S3 and S6.4 | no |
| DSN-005: Brutalist hard shadow; Frosted readable over white and black | picture test; contrast test | no |
| DSN-006: text on accent; all ratios; Aero parts readable | contrast test over all 25 records | no |
| DSN-007: every listed file case, 75 files give 64, a bad file hides none, replace asks | parser tests with the vectors of `formats-neighbours.md` 4; folder fixture | no |
| DSN-008: Instrument keeps its fill; shade 0.78 and 0.25; Neon slider accent from the start | unit test with MED-007's maths; view-model test | no |
| DSN-009: Blueprint words in capitals, no greeting; Matcha icons and greeting | view-model and picture test | no |
| DSN-010: Neon edge follows the outline while moving | outline test at sampled spring times (architecture 5.3 step 5) | no |
| DSN-011: Paper menu light; field border visible, orange when focused | picture test; a test that no painter uses a colour literal outside the fixed list | no |
| DSN-012 to DSN-015, DSN-024, DSN-038 | picture comparison against 2.10.1 references; Dot Matrix `09:41` and `Ü`; sky at 22:00 clear | both |
| DSN-024: Instrument shows the switch disabled with the reason | view-model test | no |
| DSN-040, SRV-022: every used code point is in the font | build step | no |
| OVL-043: language change and *Restart now* give one running instance in the new language | end to end in CI | both |

## Not in this document

- Winter scenes and Verity (DSN-016 to DSN-023, DSN-025 to DSN-031): `winter-and-verity.md`.
- Widgets, focus, screen-reader names, fonts and the text catalogue (DSN-033 to DSN-037, DSN-039, DSN-041):
  `widgets-and-text.md`.
- Notch shape and motion: `overlay-window.md`, `motion.md`.
- Cover decoding, blur and the shade formula (MED-006, MED-007): `media.md`.
- The file `designs/`, atomic write and private folders: `storage.md`; the bytes of a design file: `formats-neighbours.md`.
- Which settings travel with the account (`Design` and `AccentColor` do not, decision DSN-003 (a)): `account-sync.md`.
- Left open: the four corrected descriptions (conflict 4); changing design without restart (DSN-002 (a)) is later.
