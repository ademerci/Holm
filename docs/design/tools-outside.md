# Tools that reach outside

Draft for Phase 2 step 6 (one draft). Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md`,
`docs/open-decisions.md`, the chapter `docs/features/tools-b.md` and the contracts. Byte layouts are not repeated here:
Open-Meteo, Focumon, setup keys and Handy are in `formats-neighbours.md` (sections 3, 5, 6, 10), `totp.json` is in
`formats-files.md` section 8, connections in `dialler.md`, sealing in `crypto.md` D.5, files and temporary folders in
`storage.md`. Values marked *proposal* are guesses of this draft that the planner confirms.

**Conflicts for the planner**

1. Architecture 2.2 lists weather in `holm-tools` but none of the other tools of this document; `crates.md` names the
   modules `screenshots`, `authenticator`, `focumon`, `dictation` and `search` (*proposal*). The Focumon listener reads
   HTTP in `holm-net`, which has no edge to `holm-tools` (`crates.md`), so the checks of a status, of a shown name and of a
   picture address are in `holm-wire`. The authenticator parsers and the list model are in `holm-data` (`totp`), the code
   itself in `holm-crypto` (F19).
2. TLB-004 says the system position is "rounded to 0.1 degree". `formats-neighbours.md` 6.2 says 2.10.1 rounds half to
   even there. The two differ only for a position exactly on a half (47.25). This document follows the contract.
3. TLB-024 says "a switch turns it off". The chapter names no switch of its own; the only one is `Focumon`, which also
   hides the display (TLB-023). This draft uses `Focumon` for both. A separate switch for the listener alone would be a
   new member of `holm3.json` and an owner decision.
4. `dialler.md` (conflict 3 there) makes the Focumon picture host a *named* host, refused with `ProxyNoCheck` when a
   proxy is set. Then a user behind a proxy sees the first letter instead of the monster. TLB-025 does not allow for
   that; this draft accepts it (the first letter is the chapter's own fallback) and the planner confirms it.

Names chosen where neighbours' requests differed from this draft (behaviour unchanged, fewest parts): the 2FA offer is the
card kind `CopyOffer` (`CodeOffer` is `transfer.md`'s); *Send* uses `ShareFiles` (`transfer.md`) and *Shelf* uses
`ShelfAdd` (`tools.md`); after a copied key was added this document sends only `KeyTaken(seq)`, and `tools.md` C6
clears the clipboard.

## Purpose

These tools bring something into the notch from outside Holm: the weather for one place, a card for each new
screenshot with text recognition, a QR scan of the screen, "Listening" while the dictation app Handy records,
two-factor codes in a sealed store, the wipe of copied passwords, the Focumon focus timer and a web search field. The
user gets them without an account and without a server of Holm's own, and nothing outside can start a program, open a
link or store a code without the user's own action.

## Features

| ID | Explained in |
| --- | --- |
| TLB-001 | *Steps* W5 (shown text, icons, rain note), *Limits* |
| TLB-002 | *Steps* W6 |
| TLB-003 | *Steps* W2, state table *Place field* |
| TLB-004 | *Steps* W3 |
| TLB-005 | *Steps* W4, state table *Weather* |
| TLB-006 | *Steps* W7 |
| TLB-007 | *Steps* W6 |
| TLB-008 | *Steps* S1 to S4, state table *Screenshot card* |
| TLB-009 | *Steps* S5 |
| TLB-010 | *Steps* S6 |
| TLB-011 | *Steps* Q1 |
| TLB-012 | *Steps* Q2, Q3 |
| TLB-013 | *Steps* D1 |
| TLB-014 | *Steps* D2, D3 |
| TLB-015 | *Steps* D4 |
| TLB-016 | *Steps* A4 |
| TLB-017 | *Steps* A5 |
| TLB-018 | *Steps* A2 |
| TLB-019 | *Steps* A3 |
| TLB-020 | *Steps* A6 |
| TLB-021 | *Steps* A1, A7, state table *Code store* |
| TLB-022 | *Steps* P1 |
| TLB-023 | *Steps* F3, F4 |
| TLB-024 | *Steps* F1, F2 |
| TLB-025 | *Steps* F5 |
| TLB-026 | *Steps* F6 |
| TLB-027 | *Steps* E1 |
| TLB-028 | not built here (`README.md` section 3): it is part of OVL-010, built by `notch-cards.md` |
| TLB-029 | *Steps* S4 |
| OVL-049 | *Steps* E1 (the same feature as TLB-027) |
| SRV-017 | *Steps* F6 |
| SRV-018 | *Steps* F1, F2 |

## State

All of it lives in the core on the main thread, area `Outside`, except where a row names a worker.

| What | Type | On disk | Lost at the end |
| --- | --- | --- | --- |
| Switches `Weather`, `WeatherAutoLocation`, `Screenshots`, `ScreenshotText`, `Dictation`, `Totp`, `ClearPasswords`, `Focumon`, `WebSearch`, `SearchEngine`, `SkyColors` | settings snapshot | `settings.json` (`storage.md`) | no |
| Weather place: `WeatherPlace`, `WeatherLatitude`, `WeatherLongitude` | text or null, two floats or null | `settings.json`; never synced | no |
| Forecast | `Forecast { at: Mono, place_key, temp, code, is_day, rain: Option<RainNote> }`; `place_key` is the pair of saved latitude and longitude | none | yes |
| Weather phase | `WeatherPhase` (state table *Weather*) and the `OpId` of the request | none | yes |
| Position: asked this run, its state (*Position* table) and request | `bool`, `Position` with the `OpId` while *Asking* | none | yes |
| Place field | `PlaceField { text, suggestions (≤ 5, each with a `u32` id from a counter that never repeats), highlighted, op: Option<OpId>, take_first: bool }` | none | yes |
| Code changes waiting, scan | `VecDeque<Change>`; `Scan { state, OpId, window, picture handle, scale, title }`, whether the colour picker is open | none | yes |
| Screenshot watch | folder path and `named_only` (S1), waiting file, tries, card file, card file is saved (not a kept copy), card shown at, `OpId` of a running decode | none | yes |
| Kept clipboard snips | files in the private temporary folder `Screenshots` | `storage.md` S8 | no; deleted after 2 days |
| Text reading | `OpId` and result of the running reading | none | yes |
| Code store | `CodeStore { state: StoreState, entries: Vec<Entry>, kept_aside: Vec<FileName> }`; `StoreState` is *NotRead*, *Reading*, *Open*, *Writing*, *Busy*, *Unreadable* or *Locked* (A1); secrets sit in `holm-crypto`'s secret type | `totp.json`, sealed (`formats-files.md` 8) | no |
| Clipboard write under way | `Option<(OpId, CopyTarget)>`; the target is a code id (with where it was clicked: notch or page) or the screenshot text | none | yes |
| Holm window's display | `Option<ScreenId>` from `HubScreen`, and the notch's `ScreenId` from `NotchScreen` | none | yes |
| Last offered copy, offer card | the set of secrets of the copy (in memory only), card id, the clipboard sequence number and text; whether the Handy card shows | none | yes |
| Focumon status | `FocumonStatus { phase, down, anchor: i64, name: CleanText, picture: Option<Url>, arrived: Mono }`; `anchor` is in milliseconds on the scale of `Mono` and may lie before the start of the program (below 0) | none | yes |
| Focumon picture | decoded pixels, at most one | none | yes |
| Listener | port held or not | none (socket in the listener thread) | yes |
| Handy | path found, listening flag, `Answers.handy` (`Option<Yes: bool>`) | `Answers` in `holm3.json` (`storage.md`) | flag yes, answer no |
| Search field | text, up to 500 UTF-16 units | none; never logged | yes |

## Inputs and outputs

The area `Outside` of `events-and-effects.md`. Platform messages carry the names of `platform-windows.md` and
`tools.md`, the same on both systems; other names are this document's. Every answer to an operation carries its `OpId` first; `HandyFound`, `ListenerUp` and `ListenerBusy` are reports, not answers, and have none. No event of this area needs a `discard` effect (`events-and-effects.md` A): pixels are counted references, freed with their last holder (`view-models.md`), and a kept copy that arrives late goes with the sweep of S5. "Characters"
in this document are UTF-16 units, and a cut never splits a pair.

**Events in** (besides the `System` events `Started`, `Timer`, `Resumed`, `Ending`, `WorkerDied`):

| Event | From | Meaning |
| --- | --- | --- |
| `PlacesFound(OpId, Vec<Place>)` / `PlacesFailed(OpId, NetError)` | jobs (`formats-neighbours.md` 6.1) | answer of a place search |
| `ForecastDone(OpId, ForecastData)` / `ForecastFailed(OpId, NetError)` | jobs (6.2) | answer of a forecast |
| `PageShown(Page)`, `Closed(how)` | `notch-cards.md` facts | which page the open notch shows; the notch closed |
| `NotchScreen { id, .. }` / `HubScreen(ScreenId)` | `overlay-window.md` facts | the display of the notch; the display that holds the centre of the Holm window (Q2) |
| `SourceChanged(PickerOpen(bool))` | `tools.md` fact | the colour picker runs or ended (Q2) |
| `WorkerBack(worker)` | `System` | a worker was started again (*When something goes wrong*) |
| `PageShown(Totp)` / `PageLeft(Totp)` | `hub.md` facts | the Authenticator page shows or stops showing |
| `Capability(name, ..)` | platform backend (`System`) | the names used are `Location`, `TextRecognition`, `ScreenPicture`, `Dictation`, `FileChooser` |
| `Loaded(Settings)` | disk thread | only after `Started` carried a failure: a later read worked (*Settings that could not be read*) |
| `Loaded(Holm3)` / `LoadFailed(Holm3, reason)` | disk thread | `Answers.handy` is known, or cannot be read (D2) |
| `WindowCreated(OpId, ok)`, `KeyboardGone` | `OverlayWindow` | the scan window (Q2); `KeyboardGone` means another window took the keyboard |
| `FilePicked { op, path }` | UI (file dialog) | the import file, or no path |
| `PositionFound(OpId, f64, f64)` / `PositionFailed(OpId, Reason)` | platform `Location` | the coarse position; the backend gives up after 12 s |
| `ShotFolderChanged { path, named_only }` / `ShotFile(path)` | platform, topic `Screenshots` | the watched folder, or a PNG created or renamed in it |
| `ShotReady(OpId, PathBuf, thumbnail)` / `ShotUnreadable(OpId, retry: bool)` | jobs (`holm-media`) | the file is decoded; `retry` is true for an empty or locked file |
| `SnipDue(seq)` | `Tools` fact (check 5 of the clipboard order, `tools.md` C1), Windows | the 1.5 s snip wait ended |
| `ClipboardRead(OpId, content)` | platform `Clipboard` | the snip picture, or `Nothing`, or `Busy` |
| `SnipSaved(OpId, PathBuf, thumbnail)` / `SnipFailed(OpId)` | jobs | the kept copy is written |
| `ClipboardWritten(OpId, Ok(seq) or Busy)` | platform `Clipboard` | answer of a write |
| `TextRead(OpId, Vec<String>)` / `TextFailed(OpId, NoLanguage or NotInstalled or Unreadable)` | platform `Capture` | text recognition result |
| `ScreenGrabbed(OpId, Ok(picture, rect, scale, x11_only) or Err)` | platform `Capture` | one still picture of one display |
| `QrRead(OpId, Option<String>)` | jobs (`holm-media` QR) | the first code in the box, or none |
| `ImportRead(OpId, Result<Import, ImportError>)` | jobs | a chosen file, read and parsed; `ImportError` is *too large*, *not readable*, *encrypted* or *not recognised* |
| `Loaded(Codes)` / `LoadFailed(Codes, reason)` / `FileChanged(Codes)` / `SetAside(Codes, name)` / `Written(Codes)` / `SaveFailed(Codes, SaveError)` | disk thread (`storage.md`) | `totp.json` read or written, or found changed by someone else; both load answers name the set-aside copies that exist |
| `ClipboardText(ClipText { seq, text })` | `Tools` fact (`tools.md` C1) | the text of an ordinary copy that holds no Holm code; private, "not for the history" and Holm's own private copies never arrive |
| `ListenerUp` / `ListenerBusy` | listener thread | port taken by Holm, or by someone else |
| `FocumonStatus(Status)` | listener thread, after `formats-neighbours.md` 3.3 | a checked status (or *gone*) |
| `PictureFetched(OpId, bytes)`, `PictureDone(OpId, picture)` / `PictureFailed(OpId)` | network, jobs | the monster picture; `PictureFetched` ends the fetch, and `DecodePicture` gets a new `OpId` |
| `HandyListening(bool)`, `HandyFound(Option<PathBuf>)`, `HandyOverlayOff` | platform `Dictation` | Handy records; where Handy is; its bar is switched off |
| `AnimationsInForce(bool)` | `motion.md` fact (M8.4) | whether the Listening dot breathes (D1) |
| `Opened(OpId)` / `OpenFailed(OpId)` | platform `Shell` | a page or a file was opened |
| `SettingsChanged(names, origin: User or Synced)` | `hub.md`, `account-sync.md` fact | a switch changed here (also *Allow here*, HUB-016) or through the account |
| `CardShown`, `CardRefused`, `CardAnswered(kind, id, Button(n) or Picture)`, `CardTimedOut`, `CardDismissed` | `notch-cards.md` | what became of this document's cards |
| `NotchCanShow(bool)`, `ShareView(bool)` / `Busy(bool)`, `PhoneLink(Option)` / `UpdateInstalling(bool)` | `notch-cards.md` / `transfer.md` / `update.md` | whether a card or offer may come (S3, A3, D2) |

`NetFailed` in this document means one of `PlacesFailed`, `ForecastFailed` or `PictureFailed`: the area's own failure answer
to `Net(Get)`; its `NetError` carries the `DialError` of `dialler.md` or the HTTP failure.

**Effects out:** `Net(Get { op, service, url })` through the dialler; `Platform`: `Want(Screenshots or Dictation, bool)`,
`AskPosition(OpId)`, `ReadText(OpId, file)`, `GrabScreen(OpId, screen id)`, `HideHub(bool)`, `Open(OpId, target)` (files
and pages), `Job(FindHandy)`, `StartHandy(path)`, `MoveHandyBar` (Windows), `ReadClipboard(OpId, Picture)`,
`WriteClipboard(OpId, content, Private or None)`;
`Create(OpId, WindowId::Scan, Picker)`, `Place`, `SetHitRect`, `Show`, `TakeKeyboard`, `Destroy` (the scan window,
`overlay-window.md`); `PickCodeFile(OpId)` to `Ui`; `Job(DecodePng(OpId, path))`, `Job(SaveSnip(OpId, picture, file name))`, `Job(DeleteOldSnips(shelf paths))`,
`Job(ReadQr(OpId, picture, box))`, `Job(ReadImport(OpId, path))`, `Job(DecodePicture(OpId, bytes))`; `Disk::Load(Codes)`,
`Disk::Save(Codes, list, now)`, `Disk::Save(Holm3, ..)` (only `Answers.handy`); `Session(Listen)` / `Session(StopListening)`, `Cancel(OpId)`, `Log`. A setting this area changes (`WeatherPlace`, `WeatherLatitude`,
`WeatherLongitude`, `WeatherAutoLocation`, `SearchEngine`) goes through the one settings function of `architecture.md`
4.5 with origin *user*, which saves it and raises `SettingsChanged`.

**Facts out:**

| Fact | To |
| --- | --- |
| `Card(Request { kind: Screenshot, CopyOffer or Dictation, .. })`, `CardDone(kind, id)`; `Popout(Request { kind: ToolLine or Status, .. })`; `CloseNotch { stay_closed }` (true for web search, false for the Focumon chip) | `notch-cards.md` |
| `SourceChanged(dictation)`, `SourceChanged(focumon_live)` (true only during focus or break), `SourceChanged(choosing_place)` (true while the place field is open) | `notch-cards.md` |
| `WeatherNow(Option<(code, is_day)>)`, at each change | `look.md` (sky colours) |
| `ShareFiles(paths)` / `ShelfAdd(paths)` | `transfer.md` (D.8) / `tools.md` (I1) |
| `HideHub(bool)`, `WindowShowing(WindowId, Rect)` (the scan window) | `hub.md`, `overlay-window.md` |
| `OpenNotch`; `OpenWindow(Hub(Totp, none))` | `notch-cards.md`; `hub.md` |
| `KeyTaken(seq)` | `tools.md` (C6): the history entry of that `seq` is removed and the clipboard cleared if it still holds it |
| `Counted("screenshots", 1)`, `NeedsClick(Dictation, bool)` | `hub.md` |
| `WeatherCondition(Option<kind>)`, sent on change | `winter-and-verity.md` (W6): the kind (of the eight of W6) of the weather shown; none while unknown or `Weather` is off |
| `MicIsHandy(bool)` | `notifications.md` (NTF-015) |

Every `Card` of this document has `waits: false` and `running: false` unless a step says otherwise, so `notch-cards.md`
alone runs its time (again from the start while the pointer rests on it).

**Intents:** `WeatherClicked`, `PlaceTyped(text)`, `PlaceMove(up or down)`, `PlaceHover(id)` (the pointer is on a suggestion), `PlaceChosen(id)`, `PlaceEnter`,
`PlaceEscape`, `UseApproximateLocation`, `ScanQr { title }`,
`ScanBox(rect in picture pixels)`, `ScanCancel`, `CodeCopy(id)`, `CodeDeleteConfirmed(id)`,
`AddTyped { title, text }`, `ImportClicked`, `OpenCodesPage`, `FocumonChip`, `Search(text)`, `EngineChosen(name)`. Card buttons and
clicks arrive through `notch-cards.md`. Button ids: screenshot card 0 *Send*, 1 *Shelf*, 2 *Copy text*; `CopyOffer` 0
*Add*, 1 *Not now*; `Dictation` card 0 *Get Handy*, 1 *Not now*, 2 *OK* (D4); 0 is the main button. A suggestion id that is no longer in the list is dropped (`view-models.md` C).

**View updates** (shapes: `view-models.md`): weather { shown text, icon, degrees, tooltip, menu: weather on, place label or none, position running, position offered }; place field { open, text, `text_rev`,
hint, suggestions with their ids, highlighted }; codes { `taken: u32`, warning, rows of id, title, account, code, next, seconds, red, copied; page
message and its colour, scan button on, import button shown }; scan { window, picture handle, scale, hint, reading }; "Listening" (shown); Focumon { letter or picture, name, phase, down, clock, orange, chip } (the UI words the tooltip from name, phase and direction); search field
{ `taken: u32`, chosen engine, hint line }. Cards and lines go as facts, not as views. The UI holds the typed text of the codes page and
the search field (`view-models.md` D2.4) and empties it when `taken` rises; a refusal or error leaves it. The
place field is filled from `text` when `text_rev` changes, and the area raises that number only when it changes the text
itself (opened, emptied, cut at 80). The codes `taken` rises on every green success of A2 on the page, not only for a
typed entry: TLB-018 and 2.10.1 empty both fields on any success.

## Steps

### Settings that could not be read

While `settings.json` is not read (`Started` carried a failure and no `Loaded(Settings)` has come, `storage.md` SET-002), the
switches and the place are unknown. `Weather`, `WeatherAutoLocation`, `Screenshots`, `Dictation`, `Focumon` and the offer of A3 count as off: no watch, request, position, listener, Handy search or sweep, and nothing of
this area in the closed notch. What only acts on the user's own click works at its default: the 2FA tool and page (the store is
loaded at `PageShown`), the QR scan and web search (Google). Nothing of this area is saved to `settings.json`. On
`Loaded(Settings)`, do what `Started` does; `Loaded(Holm3)`, if it came already, then counts for D2 and D3.

### Weather

**W1. Which text shows.** Shown only with `Weather` on. A forecast is *fresh* if it is for the present place and under
3 hours old. With a fresh forecast the closed idle notch shows icon and degrees instead of the clock; otherwise the
clock, and the open notch shows one text. With no saved place, by the position state (*Position* table): *Not asked* → "+ Weather"; *Asking* → "Finding approximate location…"; *Failed* → "Choose weather city". With a saved place, by the forecast: request running → "Loading weather…"; last request failed → "Weather unavailable · will retry".

**W2. The place field (TLB-003).** `WeatherClicked` (the weather, "+ Weather" or the menu) sends
`OpenNotch` and opens the field (the player returns afterwards). On each
`PlaceTyped`: trim to the first 80 characters; with 2 or more characters arm `Outside(Suggest)` 250 ms ahead (re-armed
by every key); with fewer, disarm it, cancel a running search and clear the suggestions. When it fires: `Cancel` a running search, send one GET with count 5 (`formats-neighbours.md` 6.1),
store the `OpId`, hint "Looking for X…". The old suggestions stay until new ones arrive. `PlaceEnter` takes the
highlighted suggestion (each new list highlights its first); without suggestions and with text it cancels a running
search, sets `take_first` and searches with count 1, even for one character, and the place found is chosen at once,
without a second Enter (nothing found: the W2 hint). The next key clears `take_first`. With an empty field Enter does
nothing. Up and Down wrap; `PlaceHover` moves the highlight, so Enter takes what the pointer highlights. Enter without suggestions also disarms `Outside(Suggest)`, so a pause that was still running cannot cancel its search. An answer is taken only if its `OpId` is the stored one
and the field is still open (`events-and-effects.md` A.1 drops all others). Choosing saves `WeatherPlace` (the label),
`WeatherLatitude`, `WeatherLongitude` at once, cancels a running forecast and starts W4 at once. `PlaceEscape` and
`Closed(how)` (every close of the notch, OVL-050) cancel the search, close the field and save nothing. `PageShown` of a tool page and
`Weather` going off do the same.

**W3. Approximate position (TLB-004).** At `Started`, and when `WeatherAutoLocation` or `Weather` goes on, if both are on,
no place is saved and no position was asked in this run: send `AskPosition`. Switching either of the two on forgets that
a position was asked. No second `AskPosition` is sent while one runs. The request needs no `UserAct` (TLB-004; ACC-012 asks it after a sync too). It is sent also where `Location` is `Missing` or not yet reported; the backend then answers `PositionFailed`. Switching `Weather` or `WeatherAutoLocation` off, or opening the place field, cancels it and
drops its answer.
`PositionFound` with the stored `OpId` counts only if the numbers are finite with
|lat| ≤ 90 and |lon| ≤ 180; then both are saved with the fixed label `Approximate location`, and W4 starts. The backend has already rounded them to 1 decimal, half to even (conflict 2, `platform-windows.md` rule 21, `platform-linux.md` *Location*); the exact position never reaches the core.
Failure, time-out or impossible numbers: *position failed*; the next start asks again; off and on asks again.
`UseApproximateLocation` (TLB-006) switches `WeatherAutoLocation` on and asks even if a place is saved, but replaces the
saved place only when a position is found.

**W4. Forecast (TLB-005).** A request is one GET of `formats-neighbours.md` 6.2 with the stored coordinates (at most 4
decimals in the address) and nothing else about the user. It is started by: `Started` with a place; a new place; `Weather`
switched on (here or by sync) unless a forecast under 30 minutes old for this place is in memory; `Resumed` with a forecast in memory 30
minutes old or more, or with none; `Outside(WeatherTick)` every 30 min after the last success; `Outside(WeatherRetry)`
5 min after a failure. Switched on with such a forecast in memory, no request is sent, and the tick and the stale timer
are armed for 30 min and 3 h after that forecast's success. Only one request runs; a new place cancels the running one and starts at once. With `Weather` off or no place no request is sent and `WeatherTick` and `WeatherRetry` are disarmed. `WeatherStale` is never disarmed while a forecast is in memory, also with `Weather` off: it fires 3 hours after the success that brought that forecast and drops it, so no forecast can show longer. An answer without `current` (`formats-neighbours.md` 6.2) brings no forecast: with a forecast for the present place
in memory it counts as a success for the tick, and the stale timer stays; with none it counts as a failure.

**W5. What a forecast shows (TLB-001).** From the answer, at its arrival: degrees rounded half away from zero, never
`-0`; summary word and icon by the code tables of TLB-001 (unknown code: cloudy; missing day mark: day); city = label up
to its first comma; the rain note by `formats-neighbours.md` 6.2 (slots from 0.1 mm overlapping the next 60 minutes; sum;
minutes to the first; millimetres with a decimal point, as the contract writes them): "Rain now · X mm in the next hour" when the minutes are 0, else "Rain in N min · X mm". The note
is fixed until the next forecast and goes through the text catalogue, so it is translated. If rain is due the closed
notch uses the rain icon; the open notch and the player keep the icon of the weather now.

**W6. Icons and the small weather (TLB-002, TLB-007).** Eight line icons in a 16×16 box, stroke 1.3, round ends, round joins, no fill, one colour from the design (quiet text colour closed, main text colour open), sun or moon by `is_day` for clear and partly cloudy; the shapes are in the table below. Sizes 12, 16, 24 as TLB-001 and TLB-007. Beside the player: shown with media, `MediaControls` on and the field
closed; the tooltip from the catalogue (summary, full label, rain note, "Click to change location"); a click opens W2.

| Kind | Shape (path data in the 16×16 box) |
| --- | --- |
| *cloud* (used below) | `M4.5,12.5 H11.8 A2.7,2.7 0 0 0 12,7.1 A4,4 0 0 0 4.6,7.8 A2.35,2.35 0 0 0 4.5,12.5 Z`; "*cloud* (s, dx, dy)" is this path scaled by s about (8, 8) and then moved by (dx, dy), the stroke staying 1.3 |
| *sun* (centre, r, a, b) | a circle of radius r, and 8 rays every 45° from distance a to distance b, the first to the right |
| clear, day | *sun* ((8, 8), 3, 5, 6.6) |
| clear, night | `M10,2.6 A5.6,5.6 0 1 0 13.4,11.2 A4.6,4.6 0 0 1 10,2.6 Z` |
| partly cloudy | *sun* ((5.6, 5.4), 2, 3.4, 4.5), at night `M5.6,1.8 A3.6,3.6 0 1 0 8.6,6.6 A2.8,2.8 0 0 1 5.6,1.8 Z`; then *cloud* (0.85, 1.6, 1.8) |
| cloudy | *cloud* (1, 0, 0) |
| fog | `M2.5,5.5 H13.5 M4,8.5 H12 M2.5,11.5 H13.5` |
| drizzle | *cloud* (1, 0, -2.2); `M6,12.2 L5.5,13.6 M10,12.2 L9.5,13.6` |
| rain | *cloud* (1, 0, -2.2); `M5,12 L4,14.6 M8,12 L7,14.6 M11,12 L10,14.6` |
| snow | *cloud* (1, 0, -2.2); circles of radius 0.55 at (5, 13), (8, 14.4), (11, 13) |
| thunder | *cloud* (1, 0, -2.2); `M8.6,11 L7,13.2 H9 L7.6,15.4` |

**W7. Menu and settings (TLB-006).** Right-click › Customize › Weather and Holm window › Weather as TLB-006. The texts
about what is sent say that rounded coordinates go with every forecast request (*Limits*, *New texts*; the "once" texts
of 2.10.1 are not used). While `Location` is `Missing` the menu entry for the position is hidden on both systems; the row in the Holm window is hidden on
Windows and always shown on Linux, also without GeoClue (TLB-004, `hub.md` S5.7).

### Screenshots

**S1. Which folder.** With `Screenshots` on, `Want(Screenshots, true)`; switched off, `Want(Screenshots, false)`, the
waiting file is forgotten, its timer disarmed, a running decode or copy cancelled and the card ended with `CardDone`. The
backend finds the folder and reports it with `ShotFolderChanged`, also when it appears later. Windows: the system's
Screenshots known folder. Linux: `Screenshots` in the pictures folder, `named_only` false; while that is missing, the
pictures folder itself with `named_only` true, and the backend changes over as soon as `Screenshots` appears. With
`named_only` a file counts only if its name starts with a prefix a screenshot tool writes (`Screenshot`,
`Bildschirmfoto`, `Spectacle_`, compared without regard to letter case, *proposal*: the list is settled by a test on the four tools of TLB-011). Both backends watch a folder that appears later.

**S2. A file arrives.** `ShotFile` counts for a `.png` (any case) created or renamed into the folder itself, whose name does
not start with `.`. A new file replaces the waiting one and its count of tries and cancels a running decode. Arm `Outside(ShotQuiet)` 400 ms after the
last change; when it fires, `DecodePng`. `ShotUnreadable` with `retry` arms it again; the job sets `retry` for a file that is empty, locked, or starts as a PNG and ends before its image data is complete (still being written; no backend reports writes). after 10 tries in
all the file is dropped. Without `retry` it is dropped at once; a file over the limits of Q1
(bytes, side, pixels) counts as that. The thumbnail is at most 80 pixels high, its proportions kept.

**S3. Showing the card.** A *picture* arrives as `ShotReady` (saved file) or `SnipSaved` (kept copy). If a screenshot card
was shown less than 4 s before it arrives, no second card comes: a saved file becomes the card's file, so the buttons of a card that
still shows use it (if the card is gone, nothing happens); a kept copy changes nothing. Otherwise the card is asked for
only if `NotchCanShow` is true (no card shows, the notch is not hidden), no share view shows, `Busy` is false (the Beam
slot is free), no update installs and the phone view is off; else the picture is dropped for good. The card: picture 54×36, filled and cropped (not squeezed), corners 6, tooltip "Open", "Screenshot", "Saved in <folder>" (the folder's name), buttons Send, Shelf, and Copy
text where the capability for reading text is there and `ScreenshotText` is on; `auto_hide` 6 s. The icon is the picture itself. On `CardShown`:
`Counted("screenshots", 1)` for `shots-25`, and the 4 s start. `CardRefused` forgets the picture.

**S4. The card's life (TLB-008, TLB-029).** Picture click: `Open` of the card's file, the card goes ("Can't open the
screenshot" on `OpenFailed`, a line with symbol U+E783). *Send*: the card goes, `ShareFiles(paths)` with the card's file (BEA-003: the share view, then a
click on a chip). *Shelf*: the card goes, `ShelfAdd(paths)` (TLA-028). A click on an empty spot: the card goes, nothing is
opened, no file is touched. `CardTimedOut`, `CardDismissed` and a newer card forget the picture and cancel a running
text reading.

**S5. Snips only on the clipboard (TLB-009, Windows).** On `SnipDue`, unless `Screenshots` is off, a saved file is waiting
or a card was shown less than 4 s ago: `ReadClipboard(Picture)`. The backend tries a busy clipboard 3 times, 30 ms apart (TLB-009). `Nothing` or `Busy` ends it. A picture goes to
`SaveSnip`, which writes a new file `Screenshot <yyyy-MM-dd HHmmss>-<random>.png` (local time; `random` is 8
lower-case hex digits from the call's `Seed`) in the private temporary folder `Screenshots` (`storage.md` S8); `SnipSaved` is a picture of S3 with the line "Copied – a copy is kept for two days". A
saved file of the same snip that comes within 4 s of the card becomes the card's file (S3); one that came first stops
the copy. `DeleteOldSnips` runs at `Started` and then every 24 h (`Outside(SnipSweep)`): it deletes kept copies whose
last write is more than 2 days old and that are not on the shelf (`Shelf` of the settings snapshot), never following a
link. While `settings.json` failed to load, no sweep runs.

**S6. Copy text (TLB-010).** *Copy text* leaves the card up: the same card is sent again with the button "Reading…", off (`off: true`, a member of `CardButton`; the button also `stays`), and `running: true`; `ReadText` of the card's file. The result: lines trimmed, empty lines dropped; none → "No text
found"; else `WriteClipboard` (kept as the write under way) and, on `Ok`, "Text copied · N lines" ("1 line" for one), button "Copied" and off. Every result text of this step replaces the card's second line; the title stays "Screenshot".
`Busy` → "Clipboard busy, try again". `TextFailed` gives exactly one of: `NoLanguage` (Windows) → "Windows can't read
text: add a language with OCR"; `NotInstalled` (Linux: `tesseract` was there at start and is gone now) → "Install
tesseract to read text from pictures"; `Unreadable` (every other failure, time-out or too large a picture) → "Couldn't
read the text". After any result but success the button reads "Copy text" again. With the result the card is
`running: false` with `auto_hide` 4 s. A newer file under S3 does not stop the reading. The text is never logged.

### QR scan

**Q1. One still picture (TLB-011).** `GrabScreen` is sent only by Q2 and by the colour picker (TLA-023). The backend's
order, time limits and cropping are `platform-linux.md`'s (LNX-027); this document needs only: a picture of exactly that
display, or `Err`. Pictures over 32 MiB, 16384 pixels a side or 64 million pixels are `Err`.

**Q2. The scan (TLB-012).** `ScanQr` (only in *Idle* and while the colour picker is not open; `PickerOpen(true)` during a scan ends it; the button is off until the end): `HideHub(true)`, arm
`Outside(ScanDelay)` 250 ms (as `tools.md` F1), then `GrabScreen` of the Holm window's display (`open-decisions.md` TLB-012): the id of
the last `HubScreen`, read at `ScanQr`; if none has come, the notch's display. On `ScreenGrabbed(Ok)` the scan window is made as the colour picker's window is
(`tools.md` F3): `Create` with kind `Picker`, then `Place`, `SetHitRect`, `Show` with `WindowShowing`, `TakeKeyboard`.
The UI draws it from the view `scan`: the picture over the whole display, a crosshair pointer, black at 53 % (`#88000000`) over
everything outside the dragged box (over all of it while nothing is dragged), the box with a 2 px accent border and corners 4, and
28 from the top, centred, the hint in a pill (fill `#E6101014`, 1 px border `#44FFFFFF`, corners 18, padding 16 by 8, white 13
medium): "Drag a box around the QR code ·
Esc or right-click cancels"; with `x11_only` the hint gets the sentence of LNX-027 (*New texts*). A failed `Create` ends
as a failed grab. `ScanCancel` (Escape, right-click), `KeyboardGone` (another window in front) or `WindowLost` of the scan window ends without a message.
A box with either side under 12 window units (12 × scale pixels) is ignored. A box: hint "Reading the QR code…", `ReadQr` on that
part (`holm-media`; rotated and light-on-dark codes); from now on only Escape cancels, and `KeyboardGone` is ignored.
**Every end of a scan** (cancel, result, failure) cancels its running operation, sends `Destroy` if a window was asked
for, and `HideHub(false)`, so the Holm window is back. The picture is dropped then and never written.

**Q3. What the code says.** `QrRead(None)` → "No QR code found in the selected area."; `ScreenGrabbed(Err)` → "Couldn't
read the screen right now."; a text → A2 with origin *scan* and the intent's title. The text is untrusted: it is never
opened, requested, started, shown or logged. Anything A2 refuses → "Couldn't recognize a TOTP secret, otpauth:// link,
or backup export.".

### Authenticator

**A1. Opening the store (TLB-021).** `Disk::Load(Codes)` while the store is *NotRead*: when `Totp` is on at `Started`,
when it goes on later (here or by sync), and at `PageShown(Totp)`. `Totp` off hides the tool and stops offers; the hub
page still works and the store that is open stays open. The disk thread opens the seal and parses (`formats-files.md` 8,
`storage.md`). `Loaded`: *Open* (invalid entries are kept, marked hidden; no file is *Open* and empty).
`LoadFailed`: `Busy` or `NoRights` → *Busy*, changes refused, `storage.md` S3 tries again by itself and the codes appear
with the next `Loaded`; `Damaged` or `TooLarge` (wrong prefix, Base64, seal or JSON; also another user's seal or plain
text) → *Unreadable*; `NoKey` or `Link` → *Locked*. A change while the store is not *Open*, *Writing* or *Unreadable* is
refused with "Couldn't save the code securely.". While the store is *NotRead*, *Reading* or *Busy*, tool and page show their heading only: no tiles, no "No authenticator codes yet." and no warning.

**A2. Adding (TLB-018).** A typed or scanned text is read as `formats-neighbours.md` 5.7 orders; a chosen file
(`ImportClicked` sends `PickCodeFile`, filter `*.json *.txt *.uri *.2fas`; `FilePicked` with a path starts `ReadImport`;
no path: nothing; the button is hidden while `FileChooser` is `Missing`) is read by `ReadImport` in the same order: a
file over 4,000,000 bytes → *too large*, not readable → "Couldn't read file: X" (the file's name), an encrypted Aegis or
2FAS file or a ZIP (`formats-neighbours.md` 5.6) → *encrypted*, whose message asks for an unencrypted export (TLB-018).
The text of a file is decoded as `formats-neighbours.md` section 2 says for authenticator files (byte order mark,
damaged bytes replaced). A Google export that is one part of several (5.5) says in its message which part it was. Each
entry is checked by 5.3 and 5.4. A title typed in the title field replaces the name only for a single typed or scanned entry. An entry
whose secret is already stored (hidden ones count) is not added. For *typed* only, the stored entry takes what the user gave:
a non-blank title field replaces its title, else the title written in a typed link does; an account written in a typed link
replaces its account. A derived title (`Authenticator` for a bare key) and a missing account change nothing, so a bare key
typed without a title leaves the stored entry as it is. Entries are added until the list holds 500, hidden ones counted
(`formats-files.md` 8); the rest are counted. One
change is one `Disk::Save` of the whole list (the disk thread seals it and writes it in one step, 0600 on Linux, never
through a link). A new id is the first 16 bytes of the `Seed` of the call that applies the change, the last 4 of them XORed with the
entry's position (0, 1, …; big-endian) among the entries this call adds, as 32 lower-case hex digits: no two are equal. While a save runs, further
changes wait in a queue, in order; each is applied to the list as it stands after the answer before it (after
`SaveFailed`: the old list), then saved. The lists are refreshed on `Written` and on `Loaded`. `SaveFailed(Changed)` is not a failure and shows nothing: another program wrote the file, the disk thread has read it again (`storage.md` S5; `FileChanged`, then `Loaded`), and the core applies the same change to that newest list and saves again. If that read failed instead (`LoadFailed`), this change and the waiting ones are refused and the store takes the state of A1; the list in memory is kept and still shown, and a later change in *Unreadable* saves
that list with the change, after the set-aside copy of A7, so no code is lost. Which message comes (TLB-018; green on success, so `taken` rises and both fields empty; red on error, fields kept):

| Case | Message |
| --- | --- |
| the input held one entry, and it was added | "Added X." (X is its title) |
| the input held several entries, at least one added | "Imported N authenticator codes." (N added, also 1) |
| one typed entry whose secret is stored and whose title or account differ | "Renamed X." (*New texts*) |
| nothing to add or change, all already stored | "All codes in that export are already in Holm." (green, nothing is saved) |
| some did not fit, at least one added | the success text with " and K could not be added" (*New texts*) |
| none fitted | "You can store up to 500 codes." |
| *Add* with an empty key field | "Enter a secret key or otpauth:// link." |
| no entry in the input | "Couldn't recognize a TOTP secret, otpauth:// link, or backup export." |
| *too large* | "That file is too large to be an authenticator backup." |
| *encrypted*, *not readable* | the texts above and *New texts* |
| save failed, other than `Changed` | "Couldn't save the code securely." |

A message of the page stays until the next one replaces it or the page is left (`PageLeft(Totp)`).

**A3. Offer for a copied key (TLB-019).** On `ClipboardText`, with `Totp` on and the store *Open*: skipped if over 8192
characters or not a key by `formats-neighbours.md` 5.8; skipped if every key in it is stored, or its set of secrets equals
that of the last offered copy; skipped if `Busy`, `NotchCanShow` is false or a scan runs. Else a `CopyOffer` card: icon symbol
U+E8D7, the texts and buttons of TLB-019 and `auto_hide` 18 s. The texts count the entries not yet stored: one → "Add X to
Authenticator?" (X its title) over "2FA key found on the clipboard"; several → "Import N 2FA codes?" over "Google Authenticator
export found on the clipboard". *Add* takes the entries as 5.8 read them (not read again by 5.7, so a bare key is stored as
`New 2FA Code`, not translated, also in the line "Added New 2FA Code") through the duplicate check, the limit and the save of A2 with origin *offer*, then sends a `ToolLine` with symbol
U+E8D7: one added → "Added X", more → "Added N codes", else the reason of TLB-019; lines carry no full stop. After `Written`, and only if every key of the copy is now stored: only the fact `KeyTaken(seq)` (a copy that did not fit completely stays, so the rest is not lost), `seq` from
`ClipboardText` (`tools.md` C6 removes the history entry and clears the clipboard, so a later copy is not touched,
TLB-017). *Not now*, `CardTimedOut` and `CardDismissed` remember the copy as last offered; `CardRefused` remembers nothing. The text
is never logged.

**A4. The 2FA tool (TLB-016).** Tiles sorted by title, two to a row: by the language's sorting rules without regard to letter case (the `icu_collator` crate), equal titles by id; the cards of A6 have the same order. Codes by `crypto.md` F19 (RFC 6238); the clock is
`now.wall`. While the tool or the page shows (between `PageShown(Tool(Totp))` and the next `PageShown` or `Closed`, or between
`PageShown(Totp)` and `PageLeft(Totp)`), `Outside(CodeSecond)` arms at the next whole second, tolerance 0; it is
disarmed otherwise. Seconds left = period − (unix seconds mod period); "next" is the code of the next period. From 5 s
left code and seconds are red. Formatting: 6 digits "123 456", 8 "1234 5678", 7 without gap. A click computes the code
at that moment and copies it (A5); the tile shows "Copied" or "Clipboard busy, try again" for 1.4 s (`Outside(Copied)`). Empty store → "No authenticator codes
yet." with the row to the page (the row and "+" send `OpenCodesPage`: `OpenWindow(Hub(Totp, none))` alone, because the hub
closes the notch on every opening, `hub.md` S2.1); *Unreadable*, *Locked* or a set-aside copy with no codes → the warning of A7 instead.

**A5. A copied code (TLB-017).** `WriteClipboard(.., Private)`: the backend adds the system's private marks, so the history
of `tools.md` and others that respect them skip it, and the wipe of P1 applies.

**A6. The page (TLB-020).** From the top: the warning of A7 if due; a card (padding 14, corners 12) with the heading "Add
authenticator code" (14 semibold), the line "Snip any QR code on your screen (including Google Authenticator export QR codes),
paste a secret key or otpauth:// link, or import a backup file." (12, dim), the buttons "Scan QR on screen" (main) and "Import
file (Google Auth / Aegis / 2FAS)", then one row, gaps 8: the title field (180 wide, hint "Title (e.g. GitHub, Google)"), the key
field (the rest of the width, hint "Secret key, otpauth:// link, or Google Authenticator export") and the button "Add" (Enter in the
key field does the same); under it the page message (12, green or red, wraps). The file dialog is titled "Import authenticator
backup (JSON or otpauth:// text)", with the filters "Authenticator exports" (the patterns of A2) and all files. Then the heading "Your codes", note "Encrypted on this computer", one card per visible entry: left the
title (14 semibold) and, only if there is one, the account (11.5) below it, both cut with "…"; then "Next 123 456" (10.5)
above the current code (20 bold, fixed-width digits), the seconds ("12s"), Copy, Delete. Red as A4. Messages "Copied code
for X.", "Removed X.". *Delete* asks first (*New texts*); the question is the UI's own and sends nothing until confirmed; `CodeDeleteConfirmed` saves the list without that entry; on
`SaveFailed` the entry stays and "Couldn't save the code securely." shows. No export, no edit, no own order. The list
follows changes made elsewhere while the page is open.

**A7. Unreadable store (TLB-021).** Nothing moves by itself. The first change in *Unreadable* is an ordinary `Disk::Save`:
the disk thread first copies the original bytes to `totp.json.unreadable`, or, if that is taken, to the name of `storage.md` S6 rule 5, checks
them, and only then writes; it answers `SetAside(name)` and `Written`. If the copy fails it answers `SaveFailed` and the
file is unchanged. While the file in place cannot be opened (*Unreadable* or *Locked*), page and tool say "Your authenticator codes couldn't be unlocked." (`storage.md` S6). While a copy exists, they say "Previously saved authenticator codes couldn't be unlocked on this computer. They were kept aside so nothing is lost." followed by the newest copy's file name in brackets (the latest time in the name, then the highest number; the
undated `totp.json.unreadable` counts as oldest); if both apply, both lines show. The second shows above the list also when the store is *Open* again, at every start while such a copy exists (the load answer names it). A save that fails is not
tried again and not remembered: the old list stays. A fresh Linux computer has no `secret.key` and no sealed value: the
first save creates the key (`crypto.md` D). A missing key with sealed data, or a refused key file, is *Locked*; the key is
never replaced.

**P1. Password wipe (TLB-022).** The feature is TLA-018 in `tools.md`, which owns the steps (C3, C6). The copy of A5 is a
private copy like any other: with `ClearPasswords` on it is wiped after 30 s; with it off it stays.

### Focumon

**F1. The listener (SRV-018, TLB-024).** With `Focumon` on, `Session(Listen)` (sent again on `WorkerBack` of the listener thread): the listener thread binds TCP
`127.0.0.1:47631` only. `ListenerBusy` → Focumon stays off silently until the next start or until `Focumon` goes off and
on (also by sync). With `Focumon` off, `Session(StopListening)`: nothing listens, and the status, the picture, both timers and
`focumon_live` are cleared at once.

**F2. A request.** The listener thread runs `formats-neighbours.md` 3.3 exactly, in that order, with its limits (8 KiB head,
4096 body, 8 connections, 5 s), and writes the reply bytes of 3.4. Only a status that passed reaches the core as
`FocumonStatus`. Nothing of the request is logged; the sender gets an empty body.

**F3. The display (TLB-023).** A status sets phase, direction, anchor, the name cleaned and cut to 40 (3.5) and the picture address (F5); *gone* clears it. `focumon_live` is true during focus and break; the chip shows for every status. The clock = anchor − now (down) or now − anchor (up), never below 0, in whole seconds rounded down: "24:13" or "1:02:03",
orange in a break; idle shows the chip without a clock. `Outside(FocumonSecond)` arms at the next change of the shown
second, tolerance 0, only while a status with a clock shows. `Outside(FocumonStale)` fires 150 s after the last status and
clears it. Place among the views: OVL-007.

Look (that of 2.10.1). Each form is the picture (or the first letter) and the clock; with no clock only the picture. The picture
box has the cover placeholder fill; the letter is semibold in the dim text colour, in capitals, shown only until the picture is
there. The clock is the display font, semibold, in the text colour, in a break `#FF9F0A`. The candle is `winter-and-verity.md`'s.

| Where | Picture box, corners, letter size | Clock size | Placement |
| --- | --- | --- | --- |
| Closed notch, 190 × 30 | 20, 6, 11 | 13 | padding 10 left, 14 right; picture at the left edge, clock at the right edge |
| Beside music (the Media view) | 18, 5, 10 | 13 | only while music plays and no timer shows: takes the equalizer's place, gap 6, 2 free on the right |
| Chip in the open notch's top row | 22, 7, 11 | 12 | a button 30 high, left of the sleep timer button; content padding 5 left, 10 right, gap 7, 2 free on the right |

**F4. The chip.** `FocumonChip` sends `CloseNotch { stay_closed: false }` and opens `https://focumon.com/app` in the browser ("Can't open Focumon"
on `OpenFailed`, a line with symbol U+E7FC). Tooltip from the catalogue as TLB-023.

**F5. The picture (TLB-025).** Only an address passing `formats-neighbours.md` 3.6 is fetched (8 s, 512 KiB, no redirect,
at most 1024 px, through the dialler as a *named* host); one request per new address, and a new address cancels the running one. The bytes go to `DecodePicture`:
PNG, GIF or WebP by their first bytes, of an animated file the first picture only. Until it arrives, and after a failure,
the first letter of the name shows. Pixels are drawn with nearest-neighbour scaling.

**F6. The extension (SRV-017, TLB-026).** Nothing to build: the extension 1.0.13 stays as it is and new Holm must accept
everything it sends (`formats-neighbours.md` 3.2). The clock reading is open point 7 there.

### Dictation

**D1. Listening (TLB-013).** `Want(Dictation, on)` follows the switch, at `Started` and at every change. With `Dictation`
on, `HandyListening(true)` sends `SourceChanged(dictation)` true, `false` sends it false. `MicIsHandy` is the switch
`Dictation` itself, sent at `Started` and at every change, so NTF-015 never announces Handy while it is on, however
early or late Handy reports. The view: violet dot `#9B8CFF`, 8 wide, breathing 0.55 s each way between full and 35 % unless
`AnimationsInForce` is false; microphone; "Listening" 13 semibold `#C9C1FF`; notch 190×32. On Windows each `HandyListening(true)`
(sent whenever Handy's bar is visible) is answered with `MoveHandyBar` (`platform-windows.md`). Switching `Dictation` off
while listening takes the view down at once; with the switch off the event is ignored.

**D2. Finding and starting (TLB-014).** At `Loaded(Holm3)` (the first moment `Answers` is known; `Started` alone does
nothing) with `Dictation` on and no `Answers.handy` of *no*, and on `SettingsChanged(Dictation, User)` to on:
`FindHandy` (`formats-neighbours.md` 10.2; never the Downloads folder). With `LoadFailed(Holm3)` nothing is started or
offered at start. `HandyFound` is acted on only if `Dictation` is still on and no sync stored *no* meanwhile. Found:
`StartHandy(path)` (10.3: only if not running, the path found again right before, `--start-hidden`, no shell). It needs a
`UserAct`. The one of the click is gone when `HandyFound` arrives (it is never stored), so the core always makes it from
this computer's stored consent, the `Dictation` switch with `Answers.handy` not *no* (`view-models.md` intent rule 4): at
start, and after a click here, which stores *yes* before `FindHandy` (D3). A sync stores *no* first, so it never starts
anything. Missing, and `Busy` false and `NotchCanShow` true: the `Dictation` card of TLB-014 for
15 s (icon symbol U+E720, the two texts of TLB-014) with *Get Handy* and *Not now*; `CardRefused`, `CardTimedOut`, `CardDismissed` and *Not now* store nothing. *Get Handy* is a button that `stays`. The
capability `Dictation` `Missing("not installed")` does not hide the switch. Windows: `HandyOverlayOff` gives the line
"Turn Handy's overlay on" (the peek's text) with "Handy › Settings" (its value) for 5 s, a `Popout` of kind `Status`
with symbol U+E720, icon and value in the ink colour. No card or line of this document plays a sound.

**D3. Switched on by sync.** `SettingsChanged(Dictation, Synced)` to on without `Answers.handy` *yes*: store *no*, send
`NeedsClick(Dictation, true)`, start no program and show no card, now or after a restart. At `Loaded(Holm3)` with `Dictation` on and the answer *no*,
send `NeedsClick(Dictation, true)` again, so *Allow here* is offered after a restart too. If a sync switches it on while
the answer is *yes*, nothing is found or started until the next start, which does D2. A click here (*Allow here*, or
switching it on) is `SettingsChanged(Dictation, User)`: store *yes* (`Disk::Save(Holm3)`, not synced), `NeedsClick` false, D2.
An install with `Dictation` on and no answer, such as after the upgrade, starts Handy as 2.10.1 did. D1 follows a Handy
that already runs.

**D4. Getting Handy (TLB-015).** *Get Handy* leaves the card up and sends `Open` with
`https://github.com/cjpais/Handy/releases/latest` on both systems; on `Opened`, if the card still shows, it says "Handy's release page is open" / "Holm hooks in once it's installed" with the button *OK* for 5 s; after it has gone no new card is made. Holm downloads and starts nothing. While `Dictation` is on the backend keeps
watching for Handy's window or microphone use, so the first recording after an install shows without a restart.
`OpenFailed` → the same card, if it still shows, says "Can't open Handy's release page" (*New texts*; LNX-031 gives no wording). The download path of answer 21a is not built (question 21 answered "page");
TLB-015 keeps the installer's checks in case the owner brings it back.

### Search and browsers

**E1. Web search (TLB-027, OVL-049).** `Search(text)`: the text is trimmed; blank does nothing. Else the address is the engine's prefix plus the
text escaped by RFC 3986 (`formats-neighbours.md` 2.1): Google `https://www.google.com/search?q=`, DuckDuckGo
`https://duckduckgo.com/?q=`, Bing `https://www.bing.com/search?q=`, Ecosia `https://www.ecosia.org/search?q=`, Brave
`https://search.brave.com/search?q=`; an unknown `SearchEngine` is Google. No length limit on the address; the core takes
at most 500 characters of the text, so the address stays under the 8192 that opening allows on both systems (`storage.md` S11, TLB-027; this is the limit that holds, not the shorter one of LNX-031). `Open` with the default
browser; on `Opened` `taken` rises (the UI empties the field) and `CloseNotch { stay_closed: true }` is sent; on `OpenFailed`
"No browser to open the results" shows and the text stays. Nothing is sent before Enter and the text is never kept or
logged. The tool is hidden on the Start page when `WebSearch` is off (OVL-034).

The tool shows the title "Search", the field (hint "Search the web"), one pill each for Google, DuckDuckGo, Bing, Ecosia and Brave
(the chosen one in the accent; a press sends `EngineChosen`, which saves `SearchEngine`), and the hint line "Enter opens <engine> in
your browser". After `OpenFailed` that line reads "No browser to open the results" until the page is shown again or an engine is
chosen. The field has no limit of its own (`view-models.md`, text is raw): at `Search` the core takes the first 500 characters.

### State tables

**Weather** (a place is saved)

| State \ Event | Place chosen | `WeatherTick` / `WeatherRetry` | `ForecastDone` | `ForecastFailed` | `Resumed` | `WeatherStale` | `Weather` on | `Weather` off |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Idle, no forecast | Loading | Loading | dropped (no `OpId`) | dropped | Loading | nothing | stays | Off |
| Loading | cancel, Loading (new place) | nothing (one at a time) | Fresh; tick in 30 min | Failed; retry in 5 min | nothing | forecast dropped, stays Loading | stays | cancel, Off |
| Fresh | Loading | Loading | dropped | dropped | Loading if ≥ 30 min, else stays | Idle, no forecast | stays | Off |
| Failed | Loading | Loading | dropped | dropped | Loading | Failed without forecast | stays | Off |
| Off | saved only | not armed | dropped | dropped | nothing | forecast dropped | forecast under 30 min: Fresh, timers armed; else Loading (an older forecast keeps its stale timer) | stays |

With no place saved every row behaves as *Idle* or *Off* and sends nothing.

**Place field**

| State \ Event | Key | `Suggest` fires | `PlacesFound` | `PlacesFailed` | Enter | Escape or close |
| --- | --- | --- | --- | --- | --- | --- |
| Closed | not possible | disarmed | dropped | dropped | not possible | nothing |
| Typing | re-arm 250 ms (≥ 2 characters); else disarm and clear | Searching | dropped | dropped | take highlighted; no suggestions and text: Searching (count 1); empty: nothing | Closed, nothing saved |
| Searching | ≥ 2: re-arm; else cancel, Typing | cancel old, search again | Typing with suggestions; after Enter: chosen, Closed | Typing, "Can't reach the weather service – try again" | take highlighted; no suggestions and text: cancel, search with count 1; empty: nothing | cancel, Closed |

**Position** (beside the weather state)

| State \ Event | ask (W3, `UseApproximateLocation`) | `PositionFound` | `PositionFailed` | place chosen or field opened | `Weather` or `WeatherAutoLocation` off |
| --- | --- | --- | --- | --- | --- |
| Not asked | Asking | dropped | dropped | stays | stays |
| Asking | stays | valid: saved, Not asked, W4; else Failed | Failed | cancel, Not asked | cancel, Not asked |
| Failed | Asking | dropped | dropped | Not asked | Not asked |

**Scan**

| State \ Event | `ScanQr` | `ScanDelay` | `ScreenGrabbed` ok / err | `WindowCreated` ok / err | `ScanBox` | `QrRead` | `ScanCancel` | `KeyboardGone` | `WindowLost` | `Ending` | `PickerOpen(true)` | `WorkerDied` (of its step) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Idle | Waiting | dropped | dropped | dropped | dropped | dropped | nothing | nothing | nothing | nothing | noted | nothing |
| Waiting | ignored | Grabbing | dropped | dropped | dropped | dropped | end | nothing | nothing | Idle | end | nothing |
| Grabbing | ignored | dropped | Opening / message, end | dropped | dropped | dropped | end | nothing | nothing | cancel, Idle | end | message of a failed grab, end |
| Opening | ignored | dropped | dropped | Selecting / message, end | dropped | dropped | end | nothing | end | Idle | end | failed `Create`: message, end |
| Selecting | ignored | dropped | dropped | dropped | Reading (small box: stays) | dropped | end | end | end | Idle | end | nothing |
| Reading | ignored | dropped | dropped | dropped | dropped | Q3, end | end (Escape only) | nothing | end | cancel, Idle | end | "No QR code found in the selected area.", end |

"end" is the *every end* of Q2 and goes to *Idle*.

**Dictation** (with the switch off every event but the switch going on is ignored)

| State \ Event | switch on by user / by sync without *yes* / by sync with *yes* | `Loaded(Holm3)` | `HandyFound` some / none | `HandyListening(true)` / `(false)` | switch off |
| --- | --- | --- | --- | --- | --- |
| Off | On, D2 / Unconfirmed, D3 / On, nothing searched | by the switch and answer: stays Off, Unconfirmed, or On with D2 | dropped | ignored | stays |
| Unconfirmed (on, answer *no*) | On, D2 / stays / not possible | stays, `NeedsClick` | dropped | view up / down | Off |
| On | stays, D2 / stays / stays | D2 | start / card | view up / down | view down, Off |

**Focumon**

| State \ Event | status | *gone* | `FocumonStale` | `PictureDone` / `PictureFailed` | `Focumon` off |
| --- | --- | --- | --- | --- | --- |
| Nothing shown | Shown | nothing | dropped | dropped | stays |
| Shown | replaced, stale timer anew | Nothing shown | Nothing shown | picture / letter | cancel, Nothing shown |

With `Focumon` off a status is dropped.

**Screenshot card**

| State \ Event | Picture (S3) | `CardShown` | `CardTimedOut`, `CardDismissed`, replaced | *Send*, *Shelf*, picture, empty spot | *Copy text* | `TextRead`, `TextFailed` | `Screenshots` off |
| --- | --- | --- | --- | --- | --- | --- | --- |
| None | Asked, if S3 allows | dropped | nothing | nothing | nothing | dropped | None |
| Asked | saved file replaces the card's file | Shown, 4 s start | None | not possible | not possible | dropped | `CardDone`, None |
| Shown | within 4 s as S3; later: dropped | not possible | None | S4, None | Reading | dropped | `CardDone`, None |
| Reading | as Shown | not possible | cancel, None | S4, cancel, None | button off | Shown, result, 4 s | cancel, `CardDone`, None |

`CardRefused` in *Asked* gives *None*.

**Code store**

| State \ Event | `Loaded` | `LoadFailed` | Change asked | `Written` | `SaveFailed` |
| --- | --- | --- | --- | --- | --- |
| NotRead | not possible | not possible | refused | not possible | not possible |
| Reading | Open | Busy, Unreadable or Locked (A1) | refused | not possible | not possible |
| Open | Open (read again) | stays | Writing | not possible | not possible |
| Writing | list replaced (the re-read after `FileChanged`) | remembered for the `SaveFailed` that follows | waits until the write ends | Open, lists refreshed | `Changed`: apply again, stays Writing (A2); else state before the write, old list, message |
| Busy | Open | Busy, Unreadable or Locked | refused | not possible | not possible |
| Unreadable | Open | stays | Writing (A7) | not possible | not possible |
| Locked | Open | stays | refused | not possible | not possible |

*NotRead* becomes *Reading* with `Disk::Load`.

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| W2 | no network, refused host, time-out 15 s, bad answer | "Can't reach the weather service – try again" (also for suggestions) | the place | on the next pause or Enter |
| W2 | nothing found | "No place called “X” – check the spelling or try a larger town nearby" | the place | when the user types |
| W3 | no service, refused, 12 s, impossible numbers | "Choose weather city" if no place | a saved place stays | next start, or switch off and on |
| W4 | any `NetFailed`, over 512 KiB, redirect, unreadable answer | old forecast up to 3 h; then "Weather unavailable · will retry" and the clock | the place | 5 min later |
| S2 | file empty or locked 10 times; not a PNG | nothing | nothing | no |
| S4 | file cannot be opened | "Can't open the screenshot" | the file | on the next click |
| S5 | disk full while keeping a snip, clipboard busy | no card | nothing | no |
| S6 | see S6 | the text of S6 | the clipboard as it was | on the next click |
| Q2 | no picture | "Couldn't read the screen right now." | store unchanged | on the next scan |
| A2 | sealing or writing fails | "Couldn't save the code securely." | the old file | on the user's next try |
| A1 | store unreadable | the TLB-021 warning, never "No authenticator codes yet." | the file, set aside before any change | never by itself |
| A1 | store busy | the heading only; codes appear as soon as readable | the file untouched | by `storage.md` S3 |
| A4, A6 | clipboard busy | "Clipboard busy, try again" | nothing | on the next click |
| F1 | port taken | nothing | nothing | next start or switch off and on |
| F2 | bad request | nothing in the notch; the sender gets 400, 403, 405 or 413 | the shown status | on the next request |
| F5 | picture fails or is refused | the first letter | name and clock | for the next new address |
| D2 | Handy missing | the card of TLB-014 | the switch | next start, switch on |
| D2 | start fails or `FindHandy` dies | nothing (log line) | the switch | next start |
| D4, E1, F4 | no browser | "Can't open Handy's release page", "No browser to open the results", "Can't open Focumon" | the search text | on the next click |
| any worker | `WorkerDied` | as the failure of that step: `ReadImport` "Couldn't read file: X"; `GrabScreen` "Couldn't read the screen right now."; `ReadQr` "No QR code found in the selected area."; `TextRead` "Couldn't read the text"; `DecodePng`, `SaveSnip`, `DecodePicture`, `FindHandy` nothing new (as `ShotUnreadable` without retry, `SnipFailed`, `PictureFailed`, a log line) | as that step | as that step; on `WorkerBack`, `Want(Screenshots, ..)`, `Want(Dictation, ..)` and `Session(Listen)` are sent again where the switch is on |

No text shown here carries an `HM-` error code of `storage.md` S10. Every failure writes one `Log::Error(Outside, code,
cause)`: the code is none, except `HM-S01` for `ScreenGrabbed(Err)`; the cause is one of `outside.weather`,
`outside.position`, `outside.shot`, `outside.snip`, `outside.text`, `outside.open`, `outside.grab`, `outside.codes`,
`outside.listen`, `outside.picture`, `outside.handy`. Never a place, a text, a key or a request.

## Limits

| What | Value | Set by |
| --- | --- | --- |
| Forecast refresh, retry, oldest shown | 30 min, 5 min, 3 h | TLB-005 |
| Forecast and search time-out, answer size | 15 s, 512 KiB | TLB-003, TLB-005, `formats-neighbours.md` 2.1 |
| Suggestion pause, count, field length | 250 ms, 5 (Enter 1), 80 UTF-16 units | TLB-003 |
| Position wait, rounding, Windows age | 12 s, 0.1°, 24 h | TLB-004 |
| Address decimals | 4 for a city, 1 for a position | TLB-005 |
| Rain slot threshold, window | 0.1 mm, 60 min, six 15-minute slots | TLB-001 |
| Screenshot quiet time, tries, card, merge window | 400 ms, 10, 6 s, 4 s | TLB-008 |
| Snip wait, keep time, sweep | 1.5 s, 2 days, 24 h | TLB-009 |
| Text card after result; Linux `tesseract` time, picture | 4 s; 15 s, 32 MiB | TLB-010 |
| Screen picture | 32 MiB, 16384 px a side, 64 million px | TLB-011 |
| QR box | at least 12 units a side | TLB-012 |
| Codes | 500 entries, title 80, account 120, key 8 to 256, digits 6 to 8, period 5 to 300 s | TLB-021 |
| Import file, bare key | 4,000,000 bytes; 16 to 128 Base32 characters | TLB-018 |
| Offer | 18 s; 8192 characters; bare key ≤ 96 with 16 to 64 Base32 | TLB-019 |
| Copied code shown, red from, wipe | 1.4 s, 5 s left, 30 s | TLB-016, TLB-017 |
| Focumon head, body, connections, time | 8 KiB, 4096 bytes, 8, 5 s | TLB-024 |
| Focumon stale, name, seconds | 150 s, 40 characters, 0 to 86400 | TLB-023 |
| Monster picture | 8 s, 512 KiB, 1024 px, address ≤ 300 characters | TLB-025 |
| Handy card, overlay line | 15 s, 5 s | TLB-014 |
| Search field, address | 500 UTF-16 units, 8192 characters (*proposal*) | TLB-027 |
| Wake-ups | a timer is armed only while its work is wanted: forecast tick, retry, stale; suggestion and screenshot pauses; scan delay; codes and Focumon at most one a second while shown; the snip sweep once every 24 h | architecture 3.5, TLB-023 |

**New texts** (*proposal*, all in the text catalogue; no 2.10.1 wording exists):

| Where | Text |
| --- | --- |
| Delete question (A6) | "Delete the code for X? Without its setup key you may lose access to that service." with *Delete* and *Keep* |
| Renamed a stored entry (A2) | "Renamed X." |
| Handy page not opened (D4) | "Can't open Handy's release page" |
| Not all fitted (A2) | the success text without its full stop, then " and K could not be added." (before the Google part sentence); a line of A3 ends without the last full stop |
| Encrypted export (A2) | "That backup is encrypted. Export it again without a password." |
| Split Google export (A2) | the usual message, then " That was part N of M of the export." |
| Weather, what is sent (W7) | "Your city's or rounded position's coordinates go to Open-Meteo with every forecast request." |
| Incomplete picture (Q2) | "Some windows may be missing from this picture. Install a screenshot portal, grim or Spectacle." |

## Windows and Linux

| Part | Windows | Linux | Hidden where |
| --- | --- | --- | --- |
| Position | system coarse position, without the location permission | GeoClue2, city accuracy, request ended afterwards | position entries where `Location` is `Missing`, except the Linux switch (TLB-004) |
| Screenshot folder | the system's Screenshots folder | `Screenshots` in pictures, else pictures with the *named only* rule | nothing |
| Clipboard snips | yes | no: Linux does not say which program filled the clipboard | the snip path on Linux |
| Text recognition | the system's recognition in the user's languages | `tesseract`, found at start in system folders, no language option (LNX-028) | Copy text where `Capture` text is `Missing` |
| Screen picture | direct | `platform-linux.md` (LNX-027) | nothing; failure says so |
| Handy listening | Handy's bar window, moved off screen | Handy's microphone streams; the bar stays | the bar move on Linux |
| Handy place | uninstall entry, `%LOCALAPPDATA%\Handy` | `HOLM_HANDY_PATH`, `PATH`, AppImages | nothing |
| Code seal | the system's user protection | AES-256-GCM with `secret.key`, file 0600 | nothing |
| Private clipboard mark | the system's history and cloud exclusion formats | `x-kde-passwordManagerHint` | nothing |
| Search, Focumon, weather | the same | the same | nothing |

## Tests

| Test | Proves | Needs a real system |
| --- | --- | --- |
| Weather unit tests with a scripted clock and canned answers (vectors WE1 to WE7) | TLB-001 all four lines; TLB-005 one request per 30 min, 5 min retry, nothing after 3 h, new place without waiting, no request with `Weather` off, coordinates not the name | no |
| Sync event `SettingsChanged(Weather, Synced)` | TLB-005 two computers | no |
| Icon render test against reference pictures, light and dark design | TLB-002 | no |
| Place field table, every cell | TLB-003 all three lines | no |
| Position: 47.37689, 8.54169 → 47.4, 8.5 in settings and in the address; saved city → no `AskPosition`; `Missing` → "Choose weather city" | TLB-004 | Linux without GeoClue once |
| Menu: untick → clock, no request; texts searched for "once"; failed position keeps Bern | TLB-006 | no |
| Player tooltip in German | TLB-007 | no |
| Folder watch: PNG, JPG, second PNG at 2 s then *Send*, folder created later (also from the pictures fallback), `holiday.png` in pictures | TLB-008 | both, CI with a temporary folder |
| Snip with a fake clipboard event; sweep with a scripted clock | TLB-009 | Windows for the clipboard source |
| Text: two lines; `Missing`; `tesseract` failing; command line without `-l` | TLB-010 | both, CI with `tesseract` installed |
| Crop of a 200×100 two-display picture; all ways failing → message | TLB-011 | Linux under Wayland for the order |
| QR: `otpauth://totp/` added, Escape (Holm window back), `https://example.com` / `hotp` / words refused and no `Net` or `Open` effect; second display frozen | TLB-012 | two displays once |
| `totp.json` changed by another program while a change is saved: both changes are in the file, no message | TLB-021 | no |
| A PNG written in two halves 600 ms apart shows one card; Focumon count-up of 3600 s arriving 1 s after program start | TLB-008, TLB-023 | no |
| Listening view, bar moved off all displays | TLB-013 | Windows with Handy |
| Find and start: installed not running, AppImage in Downloads ignored, sync starts nothing until *Allow here*, upgrade with the switch on starts | TLB-014 | both |
| Get Handy: one `Open`, no `Net`, no start; Handy installed later shows without restart | TLB-015 | both |
| RFC 6238 vectors (SHA1, SHA256, SHA512), red at 5 s, second 59, empty and unreadable store | TLB-016 | no |
| Private copy not in history, cleared after 30 s; added setup key gone from history and clipboard | TLB-017 | both, for the marks |
| Vectors of `formats-neighbours.md` 5.9; 4,000,001 bytes; 499 + 3; 2FAS types; same title kept | TLB-018 | no |
| Offer: grouped key in both cases; GUID, sentence, `password2345abcdefg`; 499 + 3; Not now | TLB-019 | no |
| Delete asked, declined, write fails; card without account; red at 5 s; unreadable | TLB-020 | no |
| `totp.json` written by 2.9.2 and 2.10.1 (recorded in CI) opens with equal codes; and back; two unreadable files kept; locked then released; other user and plain text; mode 0600; seal failure; no plain text in the file | TLB-021 | both, CI reference data |
| Wipe after 30 s, cancel by another copy, wipe on quit | TLB-022 | both |
| Focumon clock 2:00 → 3:00 in a minute; gone and 151 s; one wake-up a second | TLB-023 | no |
| Focumon listener with recorded extension requests and every refusal of `formats-neighbours.md` 3.7; another computer gets no connection; port taken; off → port closed | TLB-024, SRV-018 | both, local sockets only |
| Picture addresses refused without any `Net` effect | TLB-025 | no |
| Unchanged extension 1.0.13 in a test browser against a local copy of the page | TLB-026, SRV-017 | both, manual (never the live site) |
| Search addresses for every engine; `a b&c`; 500 Japanese characters; no browser | TLB-027, OVL-049 | Linux without `xdg-open` once |
| Empty-space click closes, no `OpenFile` | TLB-029 | no |
| Two entries imported in one change have different ids; `settings.json` failed at start: nothing watched, asked or listening, then `Loaded(Settings)` starts them; `StartHandy` after a later `HandyFound`, by click and at start; a bare key typed without a title leaves the stored entry | TLB-014, TLB-018 | no |
| Scan, Position, Dictation and Focumon tables, every cell; Handy not started before `Loaded(Holm3)` | TLB-004, TLB-012, TLB-014, TLB-023 | no |

No test contacts Open-Meteo, focumon.com or GitHub; all answers come from canned files or a local test server.

## Not in this document

- Byte layouts of every neighbour: `formats-neighbours.md`. `totp.json`: `formats-files.md` 8. TOTP and sealing:
  `crypto.md`. Connections, proxies, certificates: `dialler.md`.
- The list of known browsers and its matching (TLB-028): part of OVL-010, `notch-cards.md`, which also tests it.
  OVL-049 is built once, as TLB-027 (E1).
- The clipboard order, the history, the wipe and the shelf: `tools.md` (TLA-017, TLA-018, TLA-028, TLA-029, TLA-035).
- Which view wins in the closed notch (OVL-007), the slim bar over browsers (OVL-010), card rules (`notch-cards.md`),
  closing (OVL-050), sky colours and snow from the weather (DSN-024, DSN-026): their owners.
- Screen capture order and when a picture is incomplete on Linux (LNX-027), the tesseract language (LNX-028), the Handy window class on
  Windows (WIN-041): `platform-linux.md`, `platform-windows.md`.
- Left open: an export of the codes (TLB-020 (b), not in the first version); the extension's clock reading and its
  publication (TLB-026); the download of Handy's installer (answer 21a, not built); a separate switch for the Focumon
  listener (conflict 3).
