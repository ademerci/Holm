# Tools that reach outside

Draft for Phase 2 step 6 (one draft). Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md`,
`docs/open-decisions.md`, the chapter `docs/features/tools-b.md` and the contracts. Byte layouts are not repeated here:
Open-Meteo, Focumon, setup keys and Handy are in `formats-neighbours.md` (sections 3, 5, 6, 10), `totp.json` is in
`formats-files.md` section 8, connections in `dialler.md`, sealing in `crypto.md` D.5, files and temporary folders in
`storage.md`. Values marked *proposal* are guesses of this draft that the planner confirms.

**Conflicts for the planner**

1. `crates.md` lists the tool modules of `holm-tools` (calculator, notes, reminders, timers, clipboard, weather, lyrics,
   messengers, downloads, ai_usage, achievements). The rules of this document need five more: `screenshots`,
   `authenticator`, `focumon`, `dictation`, `search` (*proposal*). Architecture 2.2 lists weather there but none of the
   others. The listener thread for Focumon (architecture 3) and the parser of its requests are not placed in any crate
   either; this draft puts the HTTP head and body reader in `holm-net` (it is "a small HTTP/1.1 server with fixed paths",
   architecture 10) and the status rules in `holm-tools::focumon`.
2. TLB-004 says the system position is "rounded to 0.1 degree". `formats-neighbours.md` 6.2 says 2.10.1 rounds half to
   even there. The two differ only for a position exactly on a half (47.25). This draft follows the contract (half to
   even), because the stored value must equal what 2.10.1 stores; nobody can see the difference.
3. TLB-024 says "a switch turns it off". The chapter names no switch of its own; the only one is `Focumon`, which also
   hides the display (TLB-023). This draft uses `Focumon` for both. A separate switch for the listener alone would be a
   new member of `holm3.json` and an owner decision.
4. `dialler.md` (conflict 4 there) makes the Focumon picture host a *named* host, refused with `ProxyNoCheck` when a
   proxy is set. Then a user behind a proxy sees the first letter instead of the monster. TLB-025 does not allow for
   that; this draft accepts it (the first letter is the chapter's own fallback) and the planner confirms it.
5. TLB-017 (decided (a)) asks that a setup key added through the offer leaves Holm's clipboard history. The history is
   owned by `tools.md` (TLA-035). This document sends the fact `Outside::KeyTaken`; `tools.md` must hear it.
6. TLB-012 freezes the display of the Holm window. That is the planner's default in the chapter, marked as a proposal
   there, and it is a visible difference from 2.10.1 without its own line in `docs/open-decisions.md`.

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
| TLB-028 | *Steps* E2 |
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
| Forecast | `Forecast { at: Mono, place_key, temp, code, is_day, rain: Option<RainNote> }` | none | yes |
| Weather phase | `WeatherPhase` (state table *Weather*) and the `OpId` of the request | none | yes |
| Last failure time, position asked this run | `Option<Mono>`, `bool` | none | yes |
| Place field | `PlaceField { text, suggestions (≤ 5), highlighted, op: Option<OpId>, typed_at }` | none | yes |
| Screenshot watch | folder path, rule of the folder (S1), waiting file, card file, card shown at | none | yes |
| Kept clipboard snips | files in the private temporary folder `Screenshots` | `storage.md` S8 | no; deleted after 2 days |
| Text reading | `OpId` and result of the running reading | none | yes |
| Code store | `CodeStore { state: StoreState, entries: Vec<Entry>, kept_aside: Option<FileName> }`; secrets sit in `holm-crypto`'s secret type | `totp.json`, sealed (`formats-files.md` 8) | no |
| Last offered key, offer card | normalised key text (in memory only), card id | none | yes |
| Password wipe | due time, clipboard sequence number at the copy | none | yes |
| Focumon status | `FocumonStatus { phase, down, anchor: Mono, name: CleanText, picture: Option<Url>, arrived: Mono }` | none | yes |
| Focumon picture | decoded pixels, at most one | none | yes |
| Listener | port held or not | none (socket in the listener thread) | yes |
| Handy | path found, listening flag, `Answers.handy` | `Answers` in `holm3.json` (`storage.md`) | flag yes, answer no |
| Search field | text, up to 500 characters | none; never logged | yes |

## Inputs and outputs

The area `Outside` of `events-and-effects.md`. Names are this document's; types follow that document's rules: every
answer carries its `OpId` first, outside data arrives already parsed.

**Events in** (besides the `System` events `Started`, `Timer`, `Resumed`, `Ending`):

| Event | From | Meaning |
| --- | --- | --- |
| `PlacesFound(OpId, Vec<Place>)` / `PlacesFailed(OpId, NetError)` | jobs (`formats-neighbours.md` 6.1) | answer of a place search |
| `ForecastDone(OpId, ForecastData)` / `ForecastFailed(OpId, NetError)` | jobs (6.2) | answer of a forecast |
| `PositionFound(OpId, f64, f64)` / `PositionFailed(OpId, Reason)` | platform `Location` | the coarse position |
| `ShotFolderChanged(PathBuf)` / `ShotFile(PathBuf)` | platform file watch | the folder appeared or a PNG was created or renamed |
| `ShotReady(OpId, PathBuf, Pixels)` / `ShotUnreadable(OpId)` | jobs (`holm-media` PNG) | the file is quiet and decoded |
| `ClipboardSnip(OpId, PathBuf)` | `Tools` fact, Windows only | a snipping tool picture was kept as PNG |
| `TextRead(OpId, Vec<String>)` / `TextFailed(OpId, TextError)` | platform `Capture` | text recognition result |
| `ScreenPicture(OpId, Pixels)` / `ScreenFailed(OpId)` | platform `Capture` | one still picture of one display |
| `QrRead(OpId, Option<String>)` | jobs (`holm-media` QR) | the first code in the box, or none |
| `StoreOpened(OpId, StoreRead)` / `StoreSaved(OpId)` / `StoreFailed(OpId, StoreError)` | disk worker | `totp.json` read or written |
| `ClipboardText(ClipText)` | `Tools` fact (clipboard order of `tools-a.md`) | copied text with its marks, after the earlier checks |
| `PrivateCopy(seq)` / `OtherCopy(seq)` | `Tools` fact | a password copy, or any other copy |
| `FocumonStatus(Status)` | listener thread, after `formats-neighbours.md` 3.3 | a checked status (or *gone*) |
| `ListenerUp` / `ListenerBusy` | listener thread | port taken by Holm, or by someone else |
| `PictureDone(OpId, Pixels)` / `PictureFailed(OpId)` | jobs | the monster picture |
| `HandyListening(bool)` | platform (`formats-neighbours.md` 10.1; Linux: microphone streams of `handy`) | Handy started or stopped recording |
| `HandyFound(Option<PathBuf>)`, `HandyOverlayOff` | jobs (10.2, 10.1) | where Handy is; its bar is switched off |
| `Opened(OpId)` / `OpenFailed(OpId)` | platform `Shell` | a page or a file was opened |
| `SettingChanged(name, origin: Local or Sync)` | `Data` fact | a switch changed here or through the account |

**Effects out:** `Net(Get { service, url })` through the dialler; `Platform(AskPosition)`, `Platform(WatchFolder(path))`,
`Platform(ReadText(path))`, `Platform(CapturePicture(display))`, `Platform(OpenUrl(url))`, `Platform(OpenFile(path))`,
`Platform(StartHandy(path))`, `Platform(MoveHandyBar)`, `Platform(ClipboardPut { text, private: bool })`,
`Platform(ClipboardClear(seq))`, `Job(DecodePng(path))`, `Job(ReadQr(pixels, box))`, `Job(FindHandy)`,
`Disk(ReadStore)`, `Disk(WriteStore(sealed bytes))`, `Disk(SetAside(name))`, `Disk(DeleteOldSnips)`,
`Session(Listen)` / `Session(StopListening)`, `Cancel(OpId)`, `Log`. Facts to other areas: `Overlay::ShowCard`,
`Overlay::ShowLine`, `Overlay::CloseNotch`, `Tools::KeyTaken` (conflict 5), `Hub::StoreChanged`,
`Hub::Trophy("shots-25")` (achievements are `hub.md`'s), `Notify::MicIsHandy(bool)` (NTF-015).

**Intents:** `WeatherClicked`, `PlaceTyped(text)`, `PlaceMove(up or down)`, `PlaceChosen(index)`, `PlaceEnter`,
`PlaceEscape`, `UseApproximateLocation`, `ShotPictureClicked`, `ShotSend`, `ShotShelf`, `ShotCopyText`, `ShotEmptyClicked`,
`ShotPointerIn(bool)`, `ScanQr`, `ScanBox(rect)`, `ScanCancel`, `CodeCopy(id)`, `CodeDelete(id)`, `CodeDeleteConfirmed(id)`,
`AddTyped { title, text }`, `ImportFile(path)`, `OfferAdd`, `OfferNotNow`, `FocumonChip`, `GetHandy`, `HandyNotNow`,
`Search(text)`, `EngineChosen(name)`.

**View updates:** the weather view (closed, open, beside the player), the place field, the screenshot card, the 2FA tool
and the Authenticator page, the "Listening" view, the Focumon chip and clock, the search field.

## Steps

### Weather

**W1. Which text shows.** Shown only with `Weather` on. A forecast is *fresh* if it is for the present place and under
3 hours old. With a fresh forecast the closed idle notch shows icon and degrees instead of the clock; otherwise the
clock, and the open notch shows the first that holds: no place and no position asked → "+ Weather"; position asked
→ "Finding approximate location…"; position failed → "Choose weather city"; request running → "Loading weather…";
last request failed → "Weather unavailable · will retry".

**W2. The place field (TLB-003).** `WeatherClicked` opens it (the player returns afterwards). On each
`PlaceTyped`: trim to the first 80 characters; with 2 or more characters arm `Outside(Suggest)` 250 ms ahead (re-armed
by every key). When it fires: `Cancel` a running search, send one GET with count 5 (`formats-neighbours.md` 6.1),
store the `OpId`, hint "Looking for X…". The old suggestions stay until new ones arrive. `PlaceEnter` takes the
highlighted suggestion (the first by default); without suggestions and with text it searches with count 1, even for one
character; with an empty field it does nothing. Up and Down wrap. An answer is taken only if its `OpId` is the stored one
and the field is still open (`events-and-effects.md` A.1 drops all others). Choosing saves `WeatherPlace` (the label),
`WeatherLatitude`, `WeatherLongitude` at once, cancels a running forecast and starts W4 at once. `PlaceEscape` and every
close of the notch (OVL-050) cancel the search and save nothing.

**W3. Approximate position (TLB-004).** At `Started`, and when `WeatherAutoLocation` or `Weather` goes on, if both are on,
no place is saved and no position was asked in this run: send `AskPosition` (12 s, `Timer` `Outside(PositionWait)`).
`PositionFound` counts only if the place field was not opened meanwhile and the numbers are finite with
|lat| ≤ 90 and |lon| ≤ 180; then both are rounded to 1 decimal (conflict 2), saved with the fixed label
`Approximate location`, and W4 starts. The exact numbers are dropped in the same call; they are never logged or sent.
Failure or time-out: phase *no position*; the next start asks again; off and on asks again.
`UseApproximateLocation` (TLB-006) switches `WeatherAutoLocation` on and asks even if a place is saved, but replaces the
saved place only when a position is found.

**W4. Forecast (TLB-005).** A request is one GET of `formats-neighbours.md` 6.2 with the stored coordinates (at most 4
decimals in the address) and nothing else about the user. It is started by: `Started` with a place; a new place; `Weather`
switched on (here or by sync) unless a forecast under 30 minutes old for this place is in memory; `Resumed` when the last
success is 30 minutes old or more; `Outside(WeatherTick)` every 30 min after the last success; `Outside(WeatherRetry)`
5 min after a failure. Only one request runs; a new place cancels the running one and starts at once. With `Weather` off
or no place no request is sent and both timers are disarmed. `Outside(WeatherStale)` fires 3 hours after the last success
and drops the forecast.

**W5. What a forecast shows (TLB-001).** From the answer, at its arrival: degrees rounded half away from zero, never
`-0`; summary word and icon by the code tables of TLB-001 (unknown code: cloudy; missing day mark: day); city = label up
to its first comma; the rain note by `formats-neighbours.md` 6.2 (slots from 0.1 mm overlapping the next 60 minutes; sum;
minutes to the first): "Rain now · X mm in the next hour" when the minutes are 0, else "Rain in N min · X mm". The note
is fixed until the next forecast and goes through the text catalogue, so it is translated. If rain is due the closed
notch uses the rain icon; the open notch and the player keep the icon of the weather now.

**W6. Icons and the small weather (TLB-002, TLB-007).** Eight line icons in a 16×16 box, stroke 1.3, round ends, one
colour from the design (quiet text colour closed, main text colour open), sun or moon by `is_day` for clear and partly
cloudy. Sizes 12, 16, 24 as TLB-001 and TLB-007. Beside the player: shown with media, `MediaControls` on and the field
closed; the tooltip from the catalogue (summary, full label, rain note, "Click to change location"); a click opens W2.

**W7. Menu and settings (TLB-006).** Right-click › Customize › Weather and Holm window › Weather as TLB-006. The texts
about what is sent say that rounded coordinates go with every forecast request (new catalogue texts; the "once" texts of
2.10.1 are not used). Entries for the position are hidden where `Location` is `Missing`, except the Linux switch, which
shows even without GeoClue (TLB-004).

### Screenshots

**S1. Which folder.** Windows: the system's Screenshots known folder. Linux: `Screenshots` in the pictures folder; if it
does not exist, the pictures folder itself with the *named only* rule: a file counts only if its name starts with a
prefix a screenshot tool writes (`Screenshot`, `Screenshot_`, `Screenshot from`, `Bildschirmfoto`, `Spectacle_`,
*proposal*: the list is settled by a test on the four tools of TLB-011). With `Screenshots` on the backend watches that
folder; if it does not exist it watches the parent and reports `ShotFolderChanged` once it appears, and then watches it.

**S2. A file arrives.** `ShotFile` counts for a `.png` (any case) created or renamed into the folder itself, whose name does
not start with `.`. A new file replaces the waiting one. Arm `Outside(ShotQuiet)` 400 ms after the last change; when it
fires, `DecodePng`. An empty or locked file is tried again after another 400 ms, up to 10 times; then dropped.

**S3. Showing the card.** On `ShotReady`: if a card for a screenshot showed less than 4 s ago, the new file only replaces
the card's file. Otherwise the card shows only if no other card or share view shows, Holm is not busy, no update installs,
the phone view is off and the notch is not hidden; else it is dropped for good. The card: picture 54×36, corners 6,
"Screenshot", "Saved in <folder>", buttons Send (BEA-003), Shelf, and Copy text where `Capture` text is `Available` and
`ScreenshotText` is on. It counts once for `shots-25`. `ShotUnreadable`: no card.

**S4. The card's life (TLB-008, TLB-029).** `Outside(ShotCard)` 6 s; `ShotPointerIn(true)` disarms it, `false` arms it
again for 6 s. Picture click: `OpenFile`, card closes ("Can't open the screenshot" on `OpenFailed`). Shelf: hands the file
to the shelf (TLA-028), card closes. `ShotEmptyClicked`: card closes, nothing is opened, no file is touched.

**S5. Snips only on the clipboard (TLB-009, Windows).** `Tools` keeps the PNG (its order table) and sends
`ClipboardSnip` 1.5 s after the copy; the card of S3 shows with "Copied – a copy is kept for two days". If a saved file of
the same snip arrives within the 4 s of S3, the card's file becomes the saved one. `DeleteOldSnips` runs at `Started` and
then every 24 h (`Outside(SnipSweep)`): it deletes kept copies older than 2 days that are not on the shelf, never following
a link (`storage.md` S8).

**S6. Copy text (TLB-010).** `ShotCopyText`: button "Reading…", the card stays; `ReadText(path)`. The result: lines
trimmed, empty lines dropped; none → "No text found"; else `ClipboardPut` and "Text copied · N lines" ("1 line" for one),
button "Copied" and off. Clipboard busy after 3 tries → "Clipboard busy, try again". `TextFailed` gives exactly one of:
`NoLanguage` (Windows) → "Windows can't read text: add a language with OCR"; `NotInstalled` (Linux, only when `tesseract`
was not found at start) → "Install tesseract to read text from pictures"; every other failure, time-out or too large a
picture → "Couldn't read the text". After a result the card goes 4 s later. The text is never logged.

### QR scan

**Q1. One still picture (TLB-011).** `CapturePicture(display)` is sent only by Q2 and by the colour picker (TLA-023). The
backend's order, time limits, cropping and the notice for an incomplete X11 picture are `platform-linux.md`'s (LNX-027);
this document needs only: a picture of exactly that display, or `ScreenFailed`. Pictures over 32 MiB, 16384 pixels a side
or 64 million pixels are `ScreenFailed`.

**Q2. The scan (TLB-012).** `ScanQr` (button off until the end): the Holm window steps aside, `CapturePicture` of the
display the Holm window is on (conflict 6). The picture is shown dimmed, full screen, with the hint "Drag a box around the
QR code · Esc or right-click cancels". `ScanCancel` (Escape, right-click, another window in front) ends without a message.
A box under 12 units a side is ignored. A box: hint "Reading the QR code…", `ReadQr` on that part (`holm-media`; rotated
and light-on-dark codes); from now on only Escape cancels. The picture is dropped when the scan ends and never written.

**Q3. What the code says.** `QrRead(None)` → "No QR code found in the selected area."; `ScreenFailed` → "Couldn't read the
screen right now."; a text → A2 with origin *scan*. The text is untrusted: it is never opened, requested, started, shown
or logged. Anything A2 refuses → "Couldn't recognize a TOTP secret, otpauth:// link, or backup export.". Then the Holm
window comes back.

### Authenticator

**A1. Opening the store (TLB-021).** At `Started` with `Totp` on, `ReadStore`. `StoreRead` is one of: *open* with entries
(invalid entries are kept in the list, marked hidden, `formats-files.md` 8); *missing* (empty, open); *busy* (locked or
not readable for a moment: retry by `Outside(StoreRetry)` every 5 s, *proposal*, changes refused meanwhile);
*unreadable* (prefix, Base64, seal with purpose `Holm TotpStore v1` or JSON fails; also another user's seal or plain
text). Sealing and its failures are `crypto.md` D.5.

**A2. Adding (TLB-018).** The order for a typed text or a file is `formats-neighbours.md` 5.7; a file over 4,000,000 bytes
→ "That file is too large to be an authenticator backup.", an encrypted Aegis or 2FAS file or a ZIP → a message asking
for an unencrypted export (catalogue text), a split Google export → its part "N of M" in the message. Each entry is
checked by 5.3 and 5.4. A typed title replaces the name only for a single typed or scanned entry. An entry whose secret is
already stored is not added; for *typed* only, the stored entry takes the new title and account and the message says it
was renamed. Entries are added until 500; the rest are counted. Nothing changes unless the store is *open*. One change is
one `WriteStore` of the whole list (sealed in `holm-crypto`, written in one step, 0600 on Linux, never through a link);
the lists are refreshed only on `StoreSaved`. Messages as TLB-018: green on success (both fields emptied), red on error
(fields kept), with "and K could not be added" when not all fitted.

**A3. Offer for a copied key (TLB-019).** On `ClipboardText`, with `Totp` on: skipped if marked private or not for the
history, if it is Holm's own code copy, over 8192 characters, or not a key by `formats-neighbours.md` 5.8; skipped if every
key in it is stored or it equals the last offered key; skipped if Holm is busy, a card shows or the notch is hidden. Else
the card of TLB-019 for 18 s. `OfferAdd` → A2 with origin *offer*, then a line ("Added X", "Added N codes", or the reason,
including how many did not fit). After a saved add, `Platform(ClipboardClear(seq))` if the clipboard still holds that
copy, and `Tools::KeyTaken` (TLB-017). `OfferNotNow` and the time-out remember the key as last offered. The text is never
logged.

**A4. The 2FA tool (TLB-016).** Tiles sorted by title, two to a row. Codes by `crypto.md` F19 (RFC 6238); the clock is
`now.wall`. While the tool or the page shows, `Outside(CodeSecond)` arms at the next whole second, tolerance 0; it is
disarmed otherwise. Seconds left = period − (unix seconds mod period); "next" is the code of the next period. From 5 s
left code and seconds are red. Formatting: 6 digits "123 456", 8 "1234 5678", 7 without gap. A click computes the code
at that moment and copies it (A5); "Copied" 1.4 s, or "Clipboard busy, try again". Empty store → "No authenticator codes
yet." with the row to the page; *unreadable* or *kept aside* → the TLB-021 warning instead.

**A5. A copied code (TLB-017).** `ClipboardPut { private: true }`: the backend adds the system's private marks
(`Clipboard` trait), so the history of `tools.md` and others that respect them skip it, and the wipe of P1 runs for it.

**A6. The page (TLB-020).** Heading "Your codes", note "Encrypted on this computer", one card per visible entry with the
sizes of TLB-020. `CodeDelete` asks first; `CodeDeleteConfirmed` writes the list without that entry; on `StoreFailed` the
entry stays and "Couldn't save the code securely." shows. No export, no edit, no own order.

**A7. Unreadable store (TLB-021).** Before the first change after *unreadable*: `SetAside` to `totp.json.unreadable`, or,
if taken, the first free `totp.json.unreadable.N` (N = 1, 2, …), copying the original bytes and checking them before the
original is replaced; if the copy fails the change is refused. The page says "couldn't be unlocked" while the file is in
place and "kept aside" with the file name once moved; the note shows at every start while such a file exists. Without a
seal (`Secrets` `Missing` and no `secret.key`, or a `secret.key` that exists but cannot be read) every change is refused
with "Couldn't save the code securely."; `secret.key` is then never replaced (`crypto.md` D).

**P1. Password wipe (TLB-022).** The feature is TLA-018 in `tools.md`, which owns the steps. This document only adds that
the copy of A5 is wiped the same way after 30 s.

### Focumon

**F1. The listener (SRV-018, TLB-024).** With `Focumon` on, `Session(Listen)`: the listener thread binds TCP
`127.0.0.1:47631` only. `ListenerBusy` → Focumon stays off silently until the next start or until `Focumon` goes off and
on (also by sync). With `Focumon` off, `Session(StopListening)`: nothing listens.

**F2. A request.** The listener thread runs `formats-neighbours.md` 3.3 exactly, in that order, with its limits (8 KiB head,
4096 body, 8 connections, 5 s), and writes the reply bytes of 3.4. Only a status that passed reaches the core as
`FocumonStatus`. Nothing of the request is logged; the sender gets an empty body.

**F3. The display (TLB-023).** A status sets phase, direction, anchor, the name cleaned and cut to 40 (3.5) and the picture
address (F5); *gone* clears it. The clock = anchor − now (down) or now − anchor (up), never below 0: "24:13" or "1:02:03",
orange in a break; idle shows the chip without a clock. `Outside(FocumonSecond)` arms at the next change of the shown
second, tolerance 0, only while a status with a clock shows. `Outside(FocumonStale)` fires 150 s after the last status and
clears it. Place among the views: OVL-007.

**F4. The chip.** `FocumonChip` closes the notch and opens `https://focumon.com/app` in the browser ("Can't open Focumon"
on `OpenFailed`). Tooltip from the catalogue as TLB-023.

**F5. The picture (TLB-025).** Only an address passing `formats-neighbours.md` 3.6 is fetched (8 s, 512 KiB, no redirect,
at most 1024 px, through the dialler as a *named* host); one request per new address. Until it arrives, and after a
failure, the first letter of the name shows. Pixels are drawn with nearest-neighbour scaling.

**F6. The extension (SRV-017, TLB-026).** Nothing to build: the extension 1.0.13 stays as it is and new Holm must accept
everything it sends (`formats-neighbours.md` 3.2). The clock reading is open point 7 there.

### Dictation

**D1. Listening (TLB-013).** With `Dictation` on, `HandyListening(true)` shows the "Listening" view (violet dot `#9B8CFF`,
8 wide, breathing 0.55 s each way between full and 35 % unless `Animations` is off; microphone; "Listening" 13 semibold
`#C9C1FF`; notch 190×32), and `Notify::MicIsHandy(true)` so NTF-015 does not announce it. On Windows, each time Handy's
bar is visible on a screen, `MoveHandyBar` (to −32000, −32000, size, order and focus unchanged).

**D2. Finding and starting (TLB-014).** At `Started` and when `Dictation` is switched on here: `FindHandy`
(`formats-neighbours.md` 10.2; never the Downloads folder). Found and not running: `StartHandy` (10.3: the path found again
right before the start, `--start-hidden`, no shell). Missing: the card of TLB-014 for 15 s (not while busy). Windows: if
Handy's settings say the bar is off, the line "Turn Handy's overlay on" / "Handy › Settings" for 5 s.

**D3. Switched on by sync.** `SettingChanged(Dictation, Sync)` starts no program and shows no card, now or after a restart,
until the user confirms on this computer; the confirmation is stored as `Answers.handy` (`storage.md`, ACC-025). The view of
D1 follows a Handy that already runs.

**D4. Getting Handy (TLB-015).** `GetHandy` opens `https://github.com/cjpais/Handy/releases/latest` with `OpenUrl` on both
systems; the card says "Handy's release page is open" / "Holm hooks in once it's installed". Holm downloads and starts
nothing. While `Dictation` is on, the backend keeps watching for Handy's window or microphone use, so the first recording
after an install shows without a restart. `OpenFailed` → the failure text of LNX-031. The download path of answer 21a is
not built (question 21 answered "page"); `formats-neighbours.md` 10.4 keeps its contract in case the owner brings it back.

### Search and browsers

**E1. Web search (TLB-027, OVL-049).** `Search(text)`: blank does nothing. Else the address is the engine's prefix plus the
text escaped by RFC 3986 (`formats-neighbours.md` 2.1): Google `https://www.google.com/search?q=`, DuckDuckGo
`https://duckduckgo.com/?q=`, Bing `https://www.bing.com/search?q=`, Ecosia `https://www.ecosia.org/search?q=`, Brave
`https://search.brave.com/search?q=`; an unknown `SearchEngine` is Google. No length limit on the address; the field takes
500 characters. `OpenUrl` with the default browser; on `Opened` the field empties and the notch closes; on `OpenFailed`
"No browser to open the results" shows and the text stays. Nothing is sent before Enter and the text is never kept or
logged. The tool is hidden on the Start page when `WebSearch` is off (OVL-034).

**E2. Known browsers (TLB-028).** One constant list for OVL-010: the names of TLB-028, compared whole and without regard to
letter case after the Linux names are mapped (`google-chrome` → `chrome`, `chromium-browse` → `chromium`, `firefox-bin` →
`firefox`, plus `safari`). `overlay-window.md` uses it.

### State tables

**Weather** (with `Weather` on and a place; with `Weather` off every event leaves *Off* except switching on)

| State \ Event | Place chosen | `WeatherTick` / `WeatherRetry` | `ForecastDone` | `ForecastFailed` | `Resumed` | `WeatherStale` | `Weather` off |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Idle, no forecast | Loading | Loading | dropped (no `OpId`) | dropped | Loading | nothing | Off |
| Loading | cancel, Loading (new place) | nothing (one at a time) | Fresh; tick in 30 min | Failed; retry in 5 min | nothing | forecast dropped, stays Loading | cancel, Off |
| Fresh | Loading | Loading | dropped | dropped | Loading if ≥ 30 min | Idle, no forecast | Off |
| Failed | Loading | Loading | dropped | dropped | Loading | Failed without forecast | Off |
| Off | saved only | not armed | dropped | dropped | nothing | nothing | stays Off |

**Place field**

| State \ Event | Key | `Suggest` fires | `PlacesFound` | `PlacesFailed` | Enter | Escape or close |
| --- | --- | --- | --- | --- | --- | --- |
| Closed | not possible | disarmed | dropped | dropped | not possible | nothing |
| Typing | re-arm 250 ms (≥ 2 chars) | Searching | dropped | dropped | take highlighted, or Searching (count 1) | Closed, nothing saved |
| Searching | re-arm; stays Searching | cancel old, search again | Typing with suggestions | Typing, "Can't reach the weather service – try again" | take highlighted if any | cancel, Closed |

**Screenshot card**

| State \ Event | `ShotReady` | `ClipboardSnip` | 6 s over | Pointer in | Click picture / Shelf | Click empty | Another card wants to show |
| --- | --- | --- | --- | --- | --- | --- | --- |
| None | Shown (if S3 allows) | Shown (if S3 allows) | nothing | nothing | nothing | nothing | nothing |
| Shown, < 4 s | file replaced | file replaced | None | timer stops | open or shelf; None | None | owner is `notch-cards.md` |
| Shown, ≥ 4 s | stays; new file dropped | dropped | None | timer stops | open or shelf; None | None | as above |
| Reading text | file replaced if < 4 s | as left | stays until result + 4 s | timer stops | open or shelf; None | None | as above |

**Code store**

| State \ Event | `StoreOpened` | Change asked | `StoreSaved` | `StoreFailed` | `StoreRetry` |
| --- | --- | --- | --- | --- | --- |
| Reading | Open / Busy / Unreadable | refused, "Couldn't save the code securely." | not possible | Busy | not armed |
| Open | not possible | Writing | not possible | not possible | not armed |
| Writing | not possible | waits until the write ends | Open, lists refreshed | Open, old list, message | not armed |
| Busy | Open / Unreadable / Busy | refused | not possible | stays | read again |
| Unreadable | not possible | SetAside, then Writing; refused if SetAside fails | not possible | stays | not armed |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| W2 | no network, refused host, time-out 15 s, bad answer | "Can't reach the weather service – try again" (also for suggestions) | the place | on the next pause or Enter |
| W2 | nothing found | "No place called “X” – check the spelling or try a larger town nearby" | the place | when the user types |
| W3 | no service, refused, 12 s, impossible numbers | "Choose weather city" | a saved place stays | next start, or switch off and on |
| W4 | any `NetFailed`, over 512 KiB, redirect, unreadable answer | old forecast up to 3 h; then "Weather unavailable · will retry" and the clock | the place | 5 min later |
| S2 | file empty or locked 10 times; not a PNG | nothing | nothing | no |
| S4 | file cannot be opened | "Can't open the screenshot" | the file | on the next click |
| S5 | disk full while keeping a snip | no card | nothing | no |
| S6 | see S6 | one of the four texts | the clipboard as it was | on the next click |
| Q2 | no picture | "Couldn't read the screen right now." | store unchanged | on the next scan |
| A2 | sealing or writing fails | "Couldn't save the code securely." | the old file | on the user's next try |
| A1 | store unreadable | the TLB-021 warning, never "No authenticator codes yet." | the file, set aside before any change | never by itself |
| A1 | store busy | codes appear as soon as readable | the file untouched | every 5 s (*proposal*) |
| A4, A6 | clipboard busy | "Clipboard busy, try again" | nothing | on the next click |
| F1 | port taken | nothing | nothing | next start or switch off and on |
| F2 | bad request | nothing in the notch; the sender gets 400, 403, 405 or 413 | the shown status | on the next request |
| F5 | picture fails or is refused | the first letter | name and clock | for the next new address |
| D2 | Handy missing | the card of TLB-014 | the switch | next start, switch on |
| D2 | start fails | nothing (log line) | the switch | next start |
| D4, E1, F4 | no browser | "Handy's page" failure text of LNX-031, "No browser to open the results", "Can't open Focumon" | the search text | on the next click |
| any worker | `WorkerDied` | as the failure of that step | as that step | as that step |

No step here shows an `HM-` error code of `storage.md` S10 except Q2, whose `ScreenFailed` is logged as `HM-S01`; every
failure writes one `Log` line with a code and a number only, never a place, a text, a key or a request.

## Limits

| What | Value | Set by |
| --- | --- | --- |
| Forecast refresh, retry, oldest shown | 30 min, 5 min, 3 h | TLB-005 |
| Forecast and search time-out, answer size | 15 s, 512 KiB | TLB-003, TLB-005, `formats-neighbours.md` 2.1 |
| Suggestion pause, count, field length | 250 ms, 5 (Enter 1), 80 characters | TLB-003 |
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
| Search field | 500 characters | TLB-027 |
| Wake-ups | none while no forecast tick, card, scan, page or Focumon clock is due; at most one a second for codes and Focumon | architecture 3.5, TLB-023 |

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
| Sync event `SettingChanged(Weather, Sync)` | TLB-005 two computers | no |
| Icon render test against reference pictures, light and dark design | TLB-002 | no |
| Place field table, every cell | TLB-003 all three lines | no |
| Position: 47.37689, 8.54169 → 47.4, 8.5 in settings and in the address; saved city → no `AskPosition`; `Missing` → "Choose weather city" | TLB-004 | Linux without GeoClue once |
| Menu: untick → clock, no request; texts searched for "once"; failed position keeps Bern | TLB-006 | no |
| Player tooltip in German | TLB-007 | no |
| Folder watch: PNG, JPG, second PNG at 2 s, folder created later, `holiday.png` in pictures | TLB-008 | both, CI with a temporary folder |
| Snip with a fake clipboard event; sweep with a scripted clock | TLB-009 | Windows for the clipboard source |
| Text: two lines; `Missing`; `tesseract` failing; command line without `-l` | TLB-010 | both, CI with `tesseract` installed |
| Crop of a 200×100 two-display picture; all ways failing → message | TLB-011 | Linux under Wayland for the order |
| QR: `otpauth://totp/` added, Escape, `https://example.com` / `hotp` / words refused and no `Net` or `OpenUrl` effect; second display frozen | TLB-012 | two displays once |
| Listening view, bar moved off all displays | TLB-013 | Windows with Handy |
| Find and start: installed not running, AppImage in Downloads ignored, sync starts nothing | TLB-014 | both |
| Get Handy: one `OpenUrl`, no `Net`, no start; Handy installed later shows without restart | TLB-015 | both |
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
| Browser list: Vivaldi, editor, `chromedriver`, mapped Linux names | TLB-028 | no |
| Empty-space click closes, no `OpenFile` | TLB-029 | no |

No test contacts Open-Meteo, focumon.com or GitHub; all answers come from canned files or a local test server.

## Not in this document

- Byte layouts of every neighbour: `formats-neighbours.md`. `totp.json`: `formats-files.md` 8. TOTP and sealing:
  `crypto.md`. Connections, proxies, certificates: `dialler.md`.
- The clipboard order, the history, the wipe and the shelf: `tools.md` (TLA-017, TLA-018, TLA-028, TLA-029, TLA-035).
- Which view wins in the closed notch (OVL-007), the slim bar over browsers (OVL-010), card rules (`notch-cards.md`),
  closing (OVL-050), sky colours and snow from the weather (DSN-024, DSN-026): their owners.
- Screen capture order and the X11 notice on Linux (LNX-027), the tesseract language (LNX-028), the Handy window class on
  Windows (WIN-041): `platform-linux.md`, `platform-windows.md`.
- Left open: an export of the codes (TLB-020 (b), not in the first version); the extension's clock reading and its
  publication (TLB-026); the download of Handy's installer (answer 21a, not built); a separate switch for the Focumon
  listener (conflict 3).
