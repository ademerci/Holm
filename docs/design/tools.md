# Tools

One draft, Phase 2 step 6. Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md`, the chapter
`docs/features/tools-a.md` (TLA) and HUB-023 in `docs/features/hub.md`. It leans on `events-and-effects.md` (message types,
scheduler, operations), `storage.md` (saving, `holm3.json`, the dangerous-file check S11, error codes S10), `formats-files.md`
(members of `settings.json`) and `overlay-window.md` (keyboard, windows). It repeats none of them.

**Conflicts for the planner**

1. **Timer and the clock.** TLA-005 says the time left is worked out "from the moment the timer ends", so sleep never slows
   it. TLA-004 keeps a running timer over a restart in `holm3.json` as `EndsAt`, a wall time (`storage.md`, table of
   `holm3.json`). Between two starts only the wall clock exists, so a clock change while Holm is off moves the end. While Holm
   runs, this draft counts with `Mono`, which counts sleep on both systems (`events-and-effects.md`, *State*), so a clock
   change while Holm runs does not move it. Planner: confirm, or count in wall time throughout.
2. **Where the clipboard order lives.** Architecture 2.4 puts "the order of clipboard checks" in `holm-core`
   (the core's area `Tools`), and the chapter's cross-area table lists checks of four areas. This document owns checks 1, 2 and 6
   (password, history, wipe) and writes the whole order down once, in *Steps* C1. `transfer.md`, `friends.md` and
   `tools-outside.md` own what checks 3, 4 and 5 do, including the read of the snip picture.
3. **Messages the neighbours do not name yet.** The names in *Inputs and outputs* are what this document builds on. Where a
   neighbour has another name or no message (`PageShown`, `NotchScreen`, `ShelfAdd`, `ClipboardCleared`, the window kind
   `Picker`), the neighbour takes these.
4. **New texts.** Some states the chapter asks for have no wording there. This draft sets the English texts (*Limits*, table
   *New texts*); the owner confirms them.

## Purpose

The tools are the small local helpers of the open notch: a note, reminders, one timer, a clock, a calculator, the clipboard
history with the password wipe, the colour picker and the shelf, with two "today" cards on home. The user gets them without
any network, without anything leaving the computer, and with the same look, texts and operation as 2.10.1. A reminder,
a running timer and a copy are kept until the user is done with them.

## Features

| Feature | Explained in |
| --- | --- |
| TLA-001 Tool bar and tool pages | Steps A1 |
| TLA-002 Keyboard focus only while typing | Steps A2 (rules in `overlay-window.md` step 8) |
| TLA-003 Notes | Steps A3 |
| TLA-004 Start a timer | Steps B1, timer state table |
| TLA-005 Running timer display | Steps B2 |
| TLA-006 Pause, more time, stop | Steps B3, timer state table |
| TLA-007 Timer done | Steps B4 |
| TLA-008 Timer as friend activity | Steps B5 |
| TLA-009 Small clocks | Steps D1 |
| TLA-010 Large clock | Steps D2 |
| TLA-011 Large clock look | Steps D3 |
| TLA-012 Music bar in the large clock | Steps D4 |
| TLA-013 Calculator, typed | Steps E1 |
| TLA-014 Calculator keypad | Steps E2 |
| TLA-015 Scientific keys | Steps E3 |
| TLA-016 Clipboard history: recording | Steps C2 |
| TLA-017 Private clipboard content is never read | Steps C1, rule "marks" |
| TLA-018 Copied passwords are wiped after 30 s | Steps C3, wipe state table |
| TLA-019 Clipboard page | Steps C4 |
| TLA-020 Clipboard history lifetime | Steps C5 |
| TLA-021 Colour picker: start and result | Steps F1, F4 |
| TLA-022 Colour picker: overlay | Steps F3 |
| TLA-023 Screen capture for the picker | Steps F2 |
| TLA-024 Reminder entry in plain words | Steps G1 |
| TLA-025 Reminder list | Steps G2 |
| TLA-026 Reminder rings | Steps G3, reminder state table |
| TLA-027 Idle notch status | Steps H1 |
| TLA-028 Put files on the shelf | Steps I1 |
| TLA-029 Shelf row | Steps I2 |
| TLA-030 Open a shelf item | Steps I3 |
| TLA-031 Drag off the shelf | Steps I4 |
| TLA-032 Today cards | Steps H2 |
| TLA-033 Alarm sound | Steps B4, G3 (sound files in the platform documents) |
| TLA-034 A reminder for today shows just the time | **not built**: decided by the planner (README section 3); the wording stays "today at 14:30" of TLA-025 |
| TLA-035 Copied 2FA codes in the clipboard history | Steps C6 (decision with TLB-017) |
| HUB-023 Color picker page | Steps F4 |

## State

All state below lives in the core, area `Tools`, on the main thread, except the picker's pointer (F3). The rules (parsers,
formatters, the keypad machine) are pure functions in `holm-tools`, one module per tool (`calculator`, `notes`, `reminders`,
`timers`, `clipboard`, `picker`, `shelf`, `clock`); a module uses no other tool (architecture 2.4). `holm-tools` may not use `holm-view` (`crates.md` E1), so it returns values (a
`When`, a length in minutes, a date) and the core builds the texts with the catalogue and the day and month names of `holm-view`.

| What | Type | On disk | Lost at the end |
| --- | --- | --- | --- |
| Tool switches: `Notes`, `Reminders`, `Calculator`, `ColorPicker`, `ClipboardHistory`, `ClearPasswords`, `CalculatorKeypad`, `CalculatorScientific` | settings | `settings.json`, synced (ACC-012) | no |
| Clock look: `ClockShowSeconds`, `ClockShowDate`, `ClockShowMedia`, `ClockStyle`, `ClockColor` | settings | `settings.json`, synced | no |
| Page the open notch shows | copy of the last `PageShown`; `notch-cards.md` owns the page, the pin and customising | no | yes |
| Text read and not yet checked | `Option<(seq, text, check 3 done)>`: dropped after its last check and by a newer change | no | yes |
| Open clipboard operations | map `OpId` → `Formats(seq, Password or Read)`, `Read(seq)`, `Paste(field)`, `CopyAgain(entry id)`, `Put`, `Sum`, `Colour`, `Clear` | no | yes |
| Open path operations | map `OpId` → `Start`, `Add`, `Drag`, `Recheck` (after a refused drag), `Facts(path)` (I3) or `Open(path)` (also *Show in folder*) | no | yes |
| Last removal in the reminder list | `Option<Mono>` | no | yes |
| Note text | `String`, at most 4000 UTF-16 code units: the field's text; the core's copy of the settings holds the saved one | `NoteText` in `settings.json`, never synced | no |
| Note dirty flag and last saved text | `bool`, `String` | no | yes |
| Timer | `TimerState` (timer state table) | `Timer` in `holm3.json` | no (TLA-004 default: it survives) |
| Stored timer settled | `bool`: a `Loaded(Holm3)` was acted on, or the user started a timer before that (B1) | no | yes |
| Reminders | list of `Reminder { id: [u8;16], text, due: Wall }` sorted by `due`, then `id`. No second copy: the area reads and changes `ReminderList` in the core's copy of the settings | `ReminderList` in `settings.json` (item layout in `formats-files.md`), never synced | no |
| Reminders that rang in this run and are not answered | set of ids | no | yes: they ring again at the next start (TLA-026) |
| Cards asked for | map card id (`u64`, a counter) → timer done, reminder id or failed wipe. The queue of waiting cards is `notch-cards.md`'s (its step 4.7) | no | yes; reminders are safe on disk, the timer done card is not repeated |
| Calculator text and keypad machine | `String`, `Keypad` | no | yes; kept while the notch is closed |
| Clipboard history | at most 20 `ClipEntry { id, seq, time: Mono, content: text or picture (file name, width, height, digest, thumbnail with its longest side 72 px) }`, newest first; `time` is when the entry last reached the top; each entry also keeps the earlier numbers it was listed under (at most 4, for C6) | picture files only, in the private temp folder of `storage.md` (SET-020) | yes; the folder is emptied at start and end |
| Clipboard notice | last `seq` and its `Mono` time; `own: Option<seq>` of the last history entry Holm put back; open reads by `OpId` | no | yes |
| Password wipe | `Wipe` (wipe state table); `wipe_failed: bool` | no | yes; a wait at the end wipes first (C3) |
| Last picked colour and whether it was copied | `Option<(Rgb, bool)>` | no | yes (TLA-021) |
| Picker | `Picker` (picker state table) with its purpose (`Colour` or `Accent`, F5), `from_hub` (set by `PickStart`), the notch's `ScreenId`, the picture handle, the window id `WindowId::Picker` | no | yes |
| Shelf | list of paths, oldest first, at most 30; like the reminders, only in the core's copy of the settings | `Shelf` in `settings.json`, never synced | no |
| Shelf folders | set of shelf paths: each result of a `PathExists` updates its own path only (`Present` as a folder adds it, `Present` as a file or `Missing` removes it, `Unreachable` leaves it) | no | yes |
| Settings not read | `bool`: `Started` carried a failure and no `Loaded(Settings)` came yet | no | yes |
| Shelf drag | `None`, `Checking(op, paths)`, `Dragging(paths)` or `Rechecking(op)` (shelf drag state table) | no | yes |
| Reminder field text | `String` | no | yes |

Counters for achievements (`notes`, `timers`, `reminders`, `colors`) are not kept here: the tools send the fact
`Counted(name, n)` to the area `Hub`, which owns HUB-024.

## Inputs and outputs

Types are those of `events-and-effects.md`. The platform names are the ones `platform-windows.md` and `platform-linux.md`
use.

**Events and facts in**

| Message | From | Meaning |
| --- | --- | --- |
| `System::Started` | program | load note, reminders and shelf from the settings it carries (or note that they could not be read, A4); set the clipboard watch (C1); `CheckPaths` for the shelf; ring overdue reminders |
| `Loaded(Holm3, value)`, `Loaded(Settings, value)` | disk (`storage.md` S3) | the timer (B1); settings read late or read again (A4) |
| `WorkerDied { ops }` | program | the named operations failed (*When something goes wrong*). `WorkerBack` needs nothing from this document but the saves of `events-and-effects.md` part E: a restarted backend watches the clipboard again by itself |
| `Capability(Clipboard, ..)` | platform backend | whether copies can be noticed (C2) |
| `System::Resumed`, `System::ClockChanged` | backend | re-check reminders and the timer; the clock minute is armed again |
| `System::Ending` | program | save the note, wipe a waiting password, write the timer, empty the picture folder |
| `Timer(Tools(k))` | scheduler | keys in *Limits* |
| Fact `SettingsChanged(names, origin)` | `hub.md` (also after a sync) and whoever changes a setting | switches, clock look |
| Fact `SourceChanged(PlayerShown(bool))` | `media.md` | a player shows or goes: the today cards are hidden while it shows |
| `WindowLost(WindowId::Picker)` | platform `OverlayWindow` | the picker window was destroyed from outside |
| `ClipboardChanged { seq, owner }` | platform `Clipboard` | the clipboard changed; `seq` grows with each change; `owner` is the program name on Windows, empty elsewhere |
| `ClipboardFormats(OpId, Ok(names, can_include) or Unreadable)` | platform `Clipboard` | names of the formats and the raw bytes of `CanIncludeInClipboardHistory` |
| `ClipboardRead(OpId, Text(String) or Picture(handle, w, h) or Nothing or Busy)` | platform `Clipboard` | content of ordinary data |
| `ClipboardWritten(OpId, Ok(seq) or Busy)` | platform `Clipboard` | answer to a write |
| `ClipboardCleared(OpId, Cleared or Moved or Busy)` | platform `Clipboard` | answer to a clear |
| `ScreenGrabbed(OpId, Ok(picture, rect, scale, x11_only) or Err)` | platform `Capture` | one still picture of one display; `x11_only` is the Linux fallback that can miss Wayland windows |
| `WindowCreated(OpId, WindowId, Ok or Err)`, `KeyboardGone` | platform `OverlayWindow` | the picker window |
| `PictureSaved(OpId, Ok(file, thumbnail, digest) or Err)` | job | PNG written; `digest` is SHA-256 over the decoded pixels |
| `DropDone { taken, accepted }` | platform `DragDrop` | a drag out ended. `DragEntered`, `DropOffered`, `DragOver` and `DragLeft` go to `transfer.md`, which owns the drop view |
| `PathExists(OpId, list of (path, Present { folder } or Missing or Unreachable))`, in the order asked | platform `Shell` or `Drives` | answer to `CheckPaths`; `Unreachable` means the path's drive or share is not there or does not answer (also when the system says so at once, as for a removed USB drive); `Missing` only if the drive or share is there and the file is not. The platform documents own the error codes |
| `FileFacts(OpId, list of Option<{ head, link, folder }>)` | job | answer to `ReadFileFacts` (I3); `head` is the first 256 bytes, absent if they could not be read |
| `Opened(OpId)`, `OpenFailed(OpId)` | platform `Shell` | answer to `Open` and `ShowInFolder` |
| Fact `ShelfAdd(paths)` | `transfer.md` (a drop on *Shelf* or its chip), `tools-outside.md` (screenshot card) | put these on the shelf (I1) |
| Fact `KeyTaken(seq)` | `tools-outside.md` | the setup key that came with clipboard change `seq` was added (C6) |
| Fact `PickAccent` | `look.md` | pick a colour for the accent (F5) |
| Facts `PageShown(Page)`, `Closed(how)`, `StartPicker` | `notch-cards.md` | which page shows (sent on every change); the notch closed; *Color* was clicked |
| Facts `CardShown(kind, id, sound)`, `CardAnswered(kind, id, Button(n))`, `CardTimedOut(kind, id)`, `CardDismissed(kind, id)`, `CardRefused(kind, id, why: Refusal)` | `notch-cards.md` | what happened to a tool card |
| Facts `SourceChanged(Typing(false))`, `NotchScreen(ScreenId)` | `overlay-window.md` | typing ended; the display the notch is on, at start and on each change |
| Intents `Tools::NoteEdited(text)`, `TimerStart(min)`, `TimerPause`, `TimerResume`, `TimerAdd(min)`, `TimerStop`, `ClockCustomize(change)`, `CalcText(text)`, `CalcCopy`, `KeypadKey(key)`, `ClipCopyAgain(id)`, `ClipRemove(id)`, `ClipClear`, `ClipBeam(id)`, `PickStart` (hub page), `PickDone(rgb)`, `PickCancel`, `ReminderText(text)`, `ReminderAdd`, `ReminderRemove(id)`, `ShelfOpen(path)`, `ShelfDragStart(One(path) or All)`, `ShelfDragEnd`, `ShelfClear`, `Clipboard::Put(text)`, `Clipboard::PasteInto(field: FieldId)` (text fields, C7) | UI | what the user did. Tool buttons, the large clock and the pin are intents of `notch-cards.md` |

**Effects and facts out**

| Message | Target | Meaning |
| --- | --- | --- |
| `Save(Settings)`, `Save(Holm3)` | `Disk` | through `storage.md` S4, S5; `NoteText` is due at once, since its wait is A3's |
| `Disk::EmptyTemp(Clipboard)` | `Disk` | delete the files in the private temp folder of the clipboard pictures (C5) |
| `ReadClipboardFormats(OpId)`, `ReadClipboard(OpId, TextOrPicture, Picture or PasteText)` | `Platform` | look at names first, then read. The backend adds no delay and judges no mark, except that a read answers `Nothing` if the content then on the clipboard carries a mark of C1 that the system has (the platform documents name them: on Linux only the KDE hint). `PasteText` (C7) reads text whatever its marks. `Picture` is the snip read of `tools-outside.md` S5; the mark rule holds for it too |
| `WriteClipboard(OpId, Text(String) or PictureFile(path), Private or None)` | `Platform` | own copies; an unreadable picture file answers `Busy` |
| `ClearClipboard(OpId, if_seq)` | `Platform` | clear only if the sequence is still `if_seq`; the backend tries 3 times, 30 ms apart, and stops when the number moved |
| `WatchClipboard(bool)` | `Platform` | the topic of `WantedEvents` (architecture 6.1) |
| `GrabScreen(OpId, ScreenId)` | `Capture` | TLA-023 |
| `Create(OpId, WindowId, Picker)`, `Place`, `SetHitRect`, `Show`, `TakeKeyboard`, `Destroy` | `Platform` | the picker window (F3), as `overlay-window.md` defines these effects |
| `Job::SavePicture(OpId, handle)`, `Job::DeleteFiles(list)`, `Job::DropPicture(handle)` | `Job` | clipboard pictures in the private temp folder (C2); `DropPicture` releases decoded pixels that nothing will use |
| `Play(Alarm)` | `Sound` | TLA-033; built by `media.md` N1 |
| `ReadFileFacts(OpId, paths)`, `Open(OpId, path)`, `ShowInFolder(OpId, path)`, `CheckPaths(OpId, paths)`, `StartDrag(paths)` | `Platform` | shelf; `platform-windows.md` and `platform-linux.md` own the calls |
| Facts `Card(Request { kind: TimerDone, Reminder or WipeFailed, id, look, buttons, auto_hide, waits: false, running: false, line })` (`WipeFailed`: `waits: true`), `CardDone(kind, id)` | core | to `notch-cards.md` |
| Facts `Popout(Request { kind: ToolLine, look, length })`, `CloseNotch { stay_closed: false }` | core | a line in the notch; something was opened from it |
| Facts `SourceChanged(Timer(Option<{ paused, remaining }>))`, `SourceChanged(PickerOpen(bool))` | core | what `notch-cards.md` ranks and blocks on |
| Fact `WindowShowing(WindowId, Rect)` | core | to `overlay-window.md`, in the batch of the picker's `Show` |
| Fact `HideHub(bool)` | core | to `hub.md`, which owns its window |
| Facts `ClipboardCopy(seq, text)`, `ClipboardCode(text)`, `ClipboardText(ClipText { seq, text })`, `SnipDue(seq)` | core | checks 3, 4 and 5 of C1: `friends.md`, `transfer.md`, `tools-outside.md` |
| Fact `BeamEntry(text)` | core | to `transfer.md`: the text of the history entry whose Beam button was pressed (C4) |
| Fact `AccentPicked(colour)` | core | to `look.md` (F5) |
| `Pasted { field: FieldId, text }` | UI | the answer to `PasteInto` (C7) |
| Fact `SettingsChanged([name], User)`, after `Setting::Set` | core | a setting changed here (D3) |
| Facts `Counted(name, n)`, `TimerActivity(Option<ends: Mono>)` | core | to `Hub`, `Friends` (FRD-014) |

**View.** The area sends `ToolsView`, and `OverlayPickerView` while the picker window exists (rules of `view-models.md`; texts are finished). The views of the note, the
calculator sum and the reminder field carry `text_rev`, raised only when the area changes the text itself
(`view-models.md` D2). `ViewUpdate::Tools(ToolsUpdate)`: `ToolsUpdate` is
`Views { tools: Option<ToolsView>, picker: Option<OverlayPickerView> }` or `Pasted(Pasted)`; a `Pasted` is appended without
dirty mark or comparison (`view-models.md`, *One-shot values*). The UI puts it together with the
views of `Overlay` (card, page, sections) and of `Media` and `Outside`.

| Part | Content |
| --- | --- |
| `page` | only for the page that shows: `Note { text, unavailable }`; `Reminders { field, live line, rows { id, text, when }, unavailable }`; `Calculator { typed: field, result; or keypad: shown, lit, AC or C; in both: hint, scientific: bool }`; `Clipboard { rows { id, text or thumbnail, label, age }, beam: bool, empty text, hint: "Copied – paste it with Ctrl+V" or "Clipboard busy, try again", note: capability or failed wipe }`. Reminder rows, the today cards and the idle item are built again on every `ClockMinute` and change, so "in N min" moves; clipboard ages are not. The messages of a click on a page are these `hint` lines: a pop-out is not shown while the notch is open |
| `timer` | `Option<{ time, length or "Paused", paused }>`: row, menu title, closed view |
| `idle` | `Option<Bell(time) or Shelf(count)>` (H1) |
| `today` | `reminder: Option<(title, line)>`, `note: Option<(title, line)>`; absent if the switch is off. `notch-cards.md` hides the section while a player shows, as told by `SourceChanged(PlayerShown(bool))` of `media.md` |
| `shelf` | `Option<{ title, chips { path, name, tooltip, folder }, more }>` |
| `clock` | `{ time, date, short date }`; with the large clock: `{ time (`HH:mm:ss` while seconds are on), date, style, colour, show_seconds, show_date, show_media }` |
| `color_page` | last colour and whether it was copied, or the failure text of a pick begun on the page (F4) |

`OverlayPickerView` for the picker is `{ picture, window id, notice }`.

Card text and buttons travel in the `look` of `Card`, not in this view. The colour `sky` is resolved by the UI from the cover
accent of the media view and the sky colour of the weather view.

## Steps

### A. Tool bar, keyboard, note

**A1. Tool bar (TLA-001).** `notch-cards.md` step 11 holds the order, which buttons show, the page, the second click back to
home, the forced bar, the return to home when a button disappears or the notch closes, and what *Chats*, *Settings* and
*Color* do. This document adds only the pages' content and one rule for `hub.md`'s Start page: showing a switched-off tool
there sets its switch on for Notes, Reminders, Calculator and Color; for Clipboard it only shows the hint to enable recording
under *Calls and privacy*. A `false` from an old file or a sync is respected. A hidden tool keeps working.

**A2. Keyboard (TLA-002).** Opening Notes, Reminders or the typed calculator by a click sends
`Notch::FieldFocused { by_user: false }`; typing or clicking the field sends `by_user: true`. The keypad has no field.
`overlay-window.md` step 8 decides holding, giving back and Escape, also where Windows keeps the notch in front until a click elsewhere.

**A3. Note (TLA-003).**
1. `NoteEdited(text)`: cut to 4000 UTF-16 code units at the last whole character (extended grapheme cluster,
   `unicode-segmentation`). Mark dirty, arm `Tools(NoteSave)` 800 ms from now (re-armed by every edit).
2. On `Tools(NoteSave)`: if the text differs from the last saved text, `Setting::Set(NoteText, text)` (`hub.md` S5.5: it writes the
   core's one copy of the settings and saves the whole part, due at once). `ReminderList` and `Shelf` are changed the same way;
   `Save(Settings)` in this document means this.
3. On `SourceChanged(Typing(false))`, `Closed(how)`, a `PageShown` that leaves the note, and `Ending`: disarm and do step 2
   at once.
4. Each save of a text that is not blank sends `Counted("notes", 1)`. `hub.md` keeps this counter at 1 ("the first note that
   is not empty, once").
5. The note never enters a log, a sync or a message. Placeholder and field size (96 to 170 px, then scrolling) are the
   chapter's.

**A4. Settings that could not be read (`storage.md` SET-002).** Until `Loaded(Settings)` comes, note, reminders and shelf are
unknown, not empty: their pages are `unavailable` (the field takes no input, no list and no empty text), `idle`, `today` and
`shelf` are absent, intents and facts that would change them are dropped, nothing of the three is saved, and nothing of
`holm3.json` is acted on (a `Loaded(Holm3)` is held back). The user reads the message of `storage.md`. The switches, whose
saved values are unknown, count like this (*proposal*): `ClearPasswords` on, so a copied password is still wiped;
`ClipboardHistory`, `AirDrop`, `Screenshots` and `Totp` off for the clipboard order, so nothing is read, kept or offered; the
tool switches and the clock look at their defaults. On `Loaded(Settings)`, do what `Started` does with note, reminders and
shelf, and work out the watch again (C1).

**Read again.** A later `Loaded(Settings)` in the same run (`storage.md` S3 step 14) has already merged the file with what
was not yet written, in the core's copy of the settings. The area then: takes `NoteText` from that copy and raises
`text_rev`, unless the note is dirty (the typed text stays and is saved as usual); drops rung ids whose reminder is gone and
sends `CardDone` for their cards; arms the reminder keys again and checks (G3); sends `CheckPaths` for the shelf (`Start`);
builds the views; works out the watch again (C1). Reminders and shelf need no reload, since the area has no copy of its own.
A later `Loaded(Holm3)` changes nothing here: the timer in memory wins (B1).

### B. Timer

**B1. Start (TLA-004).** `TimerStart(min)` is accepted only for 1, 5, 10, 15, 25, 30, 45 or 60 and only in `None`. It sets
`Running { length, ends: now.mono + length }`, writes `Timer` to `holm3.json` with `EndsAt = now.wall + length`, `Rest = null`,
and arms `Tools(TimerEnd)` at `ends` with tolerance 0. A length of zero or less never enters. `TimerStart` is also accepted
while the settings are unread or `holm3.json` is not loaded yet; the write waits as `storage.md` says, and the stored timer
is then not taken over.

**At start of Holm,** on the first `Loaded(Holm3)` of the run, once the settings are read (a `Loaded(Holm3)` that came earlier
is held until then), and only if no timer was started meanwhile. A stored `Timer` with `Length` of 0, or with neither `EndsAt` nor
`Rest`, is dropped. A stored `Rest` (it wins if both are there) gives `Paused` with `min(Rest, Length)`, at least 1 ms.
Else `rest = min(EndsAt − now.wall, Length)`, so a clock set back never makes the timer longer than it was: `rest > 0` gives
`Running`, else it goes off at once (B4). A `Timer` dropped because an old Holm wrote last
(`storage.md`, `holm3.json`) is gone, as in 2.10.1.

**B2. Display (TLA-005).** Time left = `max(0, ends − now.mono)`, shown `m:ss` below one hour, `h:mm:ss` from one hour on,
seconds rounded up (0:00 only at the very end). On `System::ClockChanged` while `Running`, save `EndsAt = now.wall + (ends − now.mono)` again. While running, arm `Tools(TimerSecond)` 15 ms after the next change of the
shown second; nothing is armed while paused. Length in words, rounded to whole minutes: "1 minute", "N minutes", "1 hour",
"N hours", "H h M min". Closed notch: view 170 × 30, timer icon #FF9F0A (candle in December, DSN-029); while music plays the
time replaces the equalizer. Open notch: activity row with time left, the length or "Paused", pause and stop; a paused time
at 50 % opacity. Rank among views: `notch-cards.md` (OVL-007).

While `Running` or `Paused`, and on each change of the shown second, send `SourceChanged(Timer(Some(..)))`; in `None`,
`Timer(None)`.

**B3. Pause, more time, stop (TLA-006).** Pause: `Paused { rest = ends − now.mono, length }`, disarm, save `Rest`. Resume:
`Running { ends = now.mono + rest }`, save `EndsAt`. A second pause or resume does nothing. `+N`: length += N; running:
`ends += N`; paused: `rest += N`; in `None` (the timer ended or was stopped after the menu was built): a new timer of N
counting from now, saved and armed as in B1. Stop:
`None`, disarm, save `Timer = null`. The right-click menu reads "Timer · m:ss" with Pause or Resume, "+1 minute",
"+5 minutes" and Stop while a timer exists; its content is built before it shows (OVL-037).

**B4. Done (TLA-007, TLA-033).** On `Tools(TimerEnd)`, or at start, or after `Resumed` with `ends <= now.mono`:
1. State `None`, save `Timer = null`, send `Play(Alarm)` once, `Counted("timers", 1)`.
2. Send `Card(Request)` of kind `TimerDone` (icon U+E916 with `icon_colour: Orange`, #FF9F0A): "Timer done", "<length> is up" when the length text starts with "1 ", else
   "<length> are up", buttons "+5 min" (id 0) and "OK" (id 1), `auto_hide` 30 s, `line` = peek "Timer done · <length>" for 8 s.
3. `notch-cards.md` does the rest: the wait behind a fullscreen app or a hidden notch, the busy slot (the line, and the card
   waits only if even the line cannot show), the restart of the 30 s under the pointer, the click elsewhere, closing the open
   notch. Quiet hours and mute do not stop it.
4. "+5 min" starts a 5-minute timer if the state is `None`; if the user has started another meanwhile it does nothing. "OK",
   time-out and dismissal change nothing.

**B5. Activity (TLA-008).** On each change of the timer state or of its end, send the fact `TimerActivity(Some(ends))` while
`Running`, else `TimerActivity(None)`. `friends.md` decides rank and wording ("On a timer", "4:59 left") and works out the time
left from `ends` when it sends.

**Timer state table**

| State \ Event | `TimerStart` | `TimerPause` | `TimerResume` | `TimerAdd(n)` | `TimerStop` | `TimerEnd` / end passed | `Ending` | First `Loaded(Holm3)` (B1) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `None` | Running, save | nothing | nothing | Running with n, save (B3) | nothing | cannot happen | nothing | the stored timer, unless one was started meanwhile |
| `Running` | ignored (menu shows controls) | Paused, save | nothing | ends += n, length += n, save | None, save | B4, None | `EndsAt` already saved | dropped |
| `Paused` | ignored | nothing | Running, save | rest += n, length += n, save | None, save | cannot happen (disarmed) | `Rest` already saved | dropped |

### C. Clipboard

**C1. One notice, one order (TLA-017; conflict 2).** Holm watches the clipboard while any of `ClipboardHistory`,
`ClearPasswords`, `Beam`, `Screenshots`, `Totp` is on: `WatchClipboard(true)` when the first goes on, `false` when the last
goes off, at once, never twice (TLA-016, TLA-020). This is worked out at `Started` and on each `SettingsChanged`. `Beam` is the
member `AirDrop`; the other four have the names written here.

| After the change | Check | Runs if | Owner |
| --- | --- | --- | --- |
| at once | Snip: start the 1500 ms wait if a snipping tool owns the clipboard (Windows) | `Screenshots` | this document, step 2 |
| 120 ms after the last change | 1. Password | `ClearPasswords` | C3 |
| 120 ms after the first change | 2. History | `ClipboardHistory` | C2 |
| 150 ms after the first change | 3. Holm codes: invite, then long friend code, then Beam code | `Beam` | `friends.md`, `transfer.md` |
| 180 ms after the first change | 4. 2FA key | `Totp` | `tools-outside.md` (TLB-019) |
| 1500 ms | 5. Snip picture | the snip wait runs | `tools-outside.md` |
| 30 s | 6. Wipe | check 1 started it | C3 |

1. **The notice.** `ClipboardChanged { seq, owner }`: remember `seq` and the time. With `ClearPasswords` on, arm
   `Tools(ClipPassword)` 120 ms from now, re-armed by every change. With `ClipboardHistory`, `Beam` or `Totp` on, arm
   `Tools(ClipRead)` 120 ms from now only if it is not armed: changes within it merge into one (TLA-016). In the same way, only
   if not armed, arm `Tools(ClipCode)` 150 ms (with `Beam` on) and `Tools(ClipKey)` 180 ms (with `Totp` on).
2. **Snip (TLB-009).** If `owner` is `SnippingTool`, `ScreenClippingHost` or `ScreenSketch` and `Screenshots` is on, arm
   `Tools(Snip)` 1500 ms, restarted by a further snip. When it fires: send the fact
   `SnipDue(seq)`; `tools-outside.md` S5 reads and keeps the picture. Starting the wait looks at no mark; the read at its end
   answers `Nothing` for marked content, like every backend read. The file it keeps is not a history entry; check 2 records
   the copy like any other.
3. **Marks.** `Tools(ClipPassword)` and `Tools(ClipRead)` each send `ReadClipboardFormats` for the current `seq`. The names
   are compared exactly, letter case included: **Private** if `ExcludeClipboardContentFromMonitorProcessing` or
   `x-kde-passwordManagerHint` is present (the KDE hint counts by being there); else **Skip** if `Clipboard Viewer Ignore` is
   present, or `CanIncludeInClipboardHistory` is present and its first 4 bytes, little-endian, are 0, or it is shorter than 4
   bytes or unreadable (any other value is ordinary); else **Ordinary**. Private wins. The function that classes format names (Private, Skip, Ordinary) is a
   pure function in `holm-base`; `transfer.md` P.5 uses it too. An answer for a `seq` that is no longer
   the last is dropped: the newer change has its own timer.
   `Unreadable` is treated like that: nothing is read, and a waiting wipe stays (it clears only its own `seq`).
4. **Read.** Only for Ordinary, and only after `ClipRead`: `ReadClipboard(TextOrPicture)` once. An answer for a `seq` that is no
   longer the last is dropped. `Busy` and `Nothing` end the check for this change; nothing is tried again.
5. **Codes and keys, one offer.** A read text is held until its checks ran. Check 3 runs when it is there and
   `Tools(ClipCode)` has fired, check 4 when check 3 is over (if `Beam` is on) and `Tools(ClipKey)` has fired. A newer change
   drops the text. With `Beam` on the area `Tools` searches it with three pure functions of `holm-wire`, in this order:
   invite code (`formats-identity.md` 7.1, the rule for a copied text, so only with `HOLM`), long friend code (6.3; either
   one gives the fact `ClipboardCopy`), Beam code (`formats-channel.md` 4.3, fact `ClipboardCode`). A text over 10,000
   UTF-16 code units holds no code, and check 4 still runs. The first kind found ends the search, even if `friends.md` or
   `transfer.md` then offers nothing. Only if none is found, or `Beam` is off, and `Totp` is on: `ClipboardText`. So one copy gives at most one offer and Holm codes win. The owner of each fact drops its offer while a
   card shows, Holm is busy or the notch is hidden.
6. A log line holds only the kind of an error, never content.

**C2. Recording (TLA-016).** For an Ordinary read with `ClipboardHistory` on:
0. A read that answers a picture that is not recorded (history off, too large, a late answer) sends `DropPicture`. The area's
   `discard` (`events-and-effects.md` A.4) gives `DropPicture` for a late `ClipboardRead(Picture)` or `ScreenGrabbed` ok, and
   `DeleteFiles` for a late `PictureSaved` ok.
1. Text wins over a picture; files are not recorded. Blank text, text over 200 000 UTF-16 code units and pictures over
   40 000 000 pixels are left out.
2. If `seq` equals `own` (C4), record nothing. `own` is never cleared by a later notice: the numbers only grow for the whole run, also when the platform
   backend was restarted after `WorkerDied` (the platform documents keep the count), so a lost
   notice cannot swallow a real copy. Holm's other copies (calculator, colour code) are recorded like any copy.
3. Same text (character by character) moves to the top and takes the new `seq` and `time`. Else insert at the top; above 20 the oldest goes and its file is
   deleted.
4. A picture goes to `SavePicture` (the job writes a new file `<12 hex>.png` in the purpose `Clipboard` of `formats-files.md`
   10.4, makes the thumbnail, in the same type as that of `ShotReady` in `tools-outside.md`, and releases the pixels) and enters
   the list when `PictureSaved` arrives, at the place its `seq` gives, with its
   thumbnail. An entry with the same width, height and `digest` is replaced by the newer one, so two quick copies of one
   picture are listed once. If the history was switched off or cleared meanwhile, the file is deleted.
5. If the backend reports the capability `Clipboard` as `Missing`, the page says that copies cannot be noticed.

**C3. Password wipe (TLA-018).** The line is a `ToolLine` with icon U+E77F. Check 1: Private starts or restarts the wait: `Tools(Wipe)` at 30 s after that change, and
remember its `seq`. Any other content, Skip included, cancels a waiting wipe. When it fires: `ClearClipboard(if_seq = seq)`;
the backend does the 3 tries. `Cleared` shows the line "Password cleared from the clipboard". `Busy` sets `wipe_failed`
and asks for a card of kind `WipeFailed` (icon U+E783, the failure text of *Limits*, button "OK", `waits` true, no `line`), since
a line would be lost while the notch is open, hidden or behind a fullscreen app, and the history page may be off. The page
shows the text too. The next `ClipboardChanged` and switching `ClearPasswords` off end both (`CardDone`). `Moved` says nothing. Switching
`ClearPasswords` off cancels. On `Ending` with a waiting wipe, send `ClearClipboard` and wait for no answer: the program
carries out all platform effects before `Exit`. Holm never reads the password. A quit within the 120 ms before check 1 has
its answer knows of no password and leaves it on the clipboard.

**Wipe state table**

| State \ Event | Private (check 1) | Skip or Ordinary (check 1) | `Tools(Wipe)` | `Cleared` | `Moved` | `Busy` | Switch off | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Idle` | Waiting(seq) | nothing | cannot happen | dropped | dropped | dropped | nothing | nothing |
| `Waiting(seq)` | Waiting(new seq) | Idle | Clearing(seq) | cannot happen | cannot happen | cannot happen | Idle | send clear |
| `Clearing(seq)` | Waiting(new seq), old answer dropped | nothing: the answer decides | cannot happen | Idle, "Password cleared from the clipboard" | Idle | Idle, failure card | Idle, answer dropped | nothing: already sent |


**C4. Page (TLA-019).** Rows: text preview of 90 UTF-16 code units (each run of white space, line breaks and control characters is
one space, trimmed, cut at a whole character, "…" without a space) or a thumbnail 28 px high, at most 64 px wide, with
"Picture · W × H"; age since `time`: "now", "N min", "N h", "N d", cut not rounded, fixed while the page is open. Click: `WriteClipboard` (text, or the entry's
picture file); on success set `own` and the entry's `seq` to the returned `seq`, set its `time`, move it to the top and set the page's `hint` to
"Copied – paste it with Ctrl+V"; a missing picture file or `Busy` sets it to "Clipboard busy, try again". The hint goes when the
page is left. Only plain text and pictures are written. With `Beam` on (`beam` in the view), each text row has a Beam button
(BEA-032): `ClipBeam(id)` sends the fact `BeamEntry(text)` to `transfer.md`; the clipboard is not touched. Remove deletes
the entry and its file; Clear empties the list and the files. Empty list: "Copy a text or a picture: the last 20 show up
here. Passwords marked by a
password manager are left out." The list is at most 236 px high.

**C5. Lifetime (TLA-020).** Texts only in memory. The picture folder is the private temp folder of `storage.md` (SET-020),
readable only by this user; links in it are skipped, never followed; `Disk::EmptyTemp(Clipboard)` empties it at `Started` and
at `Ending`, where it is carried out before `Exit` (`events-and-effects.md` F). Switching
`ClipboardHistory` off clears list and files at once and stops recording, not watching (C1). Clipboard content never enters
`settings.json`.

**C6. 2FA codes and setup keys (TLA-035, TLB-017; decided: keep out and wipe).** `tools-outside.md` copies a code with
`WriteClipboard(.., Private)`: C1 reads nothing, the history lists nothing, C3 wipes it after 30 s. After a setup key was
added it sends `KeyTaken(seq)`, the number that came with the text: remove the entry that has or had that `seq` (the same text
copied again, or put back from the page, has a new one) and send `ClearClipboard(if_seq = seq)` and, if the entry's `seq` is
newer, a second one with that. A clear only acts while the clipboard still has that number, so a later copy of something else
is not touched. The answers say nothing to the user; `tools-outside.md` sends no clear of its own.

**C7. Copy and paste of text fields.** `Clipboard::Put(text)` writes like any own copy: `WriteClipboard(Text, None)`.
`Clipboard::PasteInto(field)` sends `ReadClipboard(op, PasteText)`; on `ClipboardRead(op, Text(t))` the area sends
`Pasted { field, text: t }` to the UI. `field` is a `FieldId` (`view-models.md`, *Field ids*; taken from there rather than
a plain number in `holm-base`, so there is one definition), which the core only hands back. `Picture` (released with `DropPicture`), `Nothing` and `Busy` send nothing. A
`ClipboardWritten(Busy)` for a `Put` shows the `ToolLine` "Clipboard busy, try again". Text marked private is pasted too,
since the user asked for it; it is neither kept nor logged.

### D. Clocks

**D1. Small clocks (TLA-009).** `Tools(ClockMinute)` is armed at the next whole wall minute + 50 ms, tolerance 0, and again
after `Resumed` and `ClockChanged`. On home the new time rolls in when the minute turns, if `Animations` is on and the open
notch is not changing shape: the UI moves it up by 9 px in 420 ms (curve Bouncy) and fades it from 0.2 to 1 in 260 ms
(linear). A click on a today card sends `Notch::ToolButton` (`notch-cards.md`). Time `HH:mm`, 24 hours, separator always `:`. Date patterns by language: German and Swiss
German `dddd, d. MMMM`; Spanish `dddd, d 'de' MMMM`; Italian and French `dddd d MMMM`; others `dddd, MMMM d`. Short date
beside the player: `ddd, d. MMM`; `ddd, d MMM`; `ddd d MMM`; `ddd, MMM d`. Names in Holm's language (`widgets-and-text.md`).

**D2. Large clock (TLA-010).** `notch-cards.md` step 12 opens it, goes back, pins it and customises it (tooltips "Large
clock", "Back to notch", "Pin clock open", "Unpin clock"). While `PageShown(BigClock)` holds and seconds are on,
`Tools(ClockSecond)` is armed for each next whole second. Only the left button sends `Notch::ClockClicked`; a right click on
the clock opens the menu and nothing else.

**D3. Look (TLA-011).** The panel sends `ClockCustomize(change)`, `change` being `ShowSeconds(bool)`, `ShowDate(bool)`,
`ShowMedia(bool)`, `NextStyle` or `Colour(name)`. Each sets its member with `Setting::Set` (saved at once, and stamped for sync
by its `KeptChanged`) and raises `SettingsChanged([name], User)`. `ClockStyle` read ignoring case:
`light`, `bold`, `mono`, else light; the button cycles light → bold → mono → light. `ClockColor` read ignoring case and
outer blanks: `white` (design ink), `sky` (cover accent, else sky colour, else ink; dot #5E9EFF), `amber` #FF9F0A, `cyan`
#64D2FF, `green` #30D158, `rose` #FF375F; unknown is white. `SettingsChanged` updates an open clock and its buttons at once.

**D4. Music bar (TLA-012).** Shown when `ClockShowMedia` and `MediaControls` are on. Its content and buttons are those of
MED-012; `media.md` owns them. No player: "Not playing" / "No active media", buttons disabled.

### E. Calculator

**E1. Typed (TLA-013).** `CalcText(text)` evaluates on every change with the three steps of TLA-013 (cleaning, the grammar
table, the percent rule, display as below). The evaluator is a pure function
`calc(text) -> Option<f64>` with no other effect; typed text is never run as code. Refusals: those listed in the chapter,
with a field text over 300 UTF-16 code units, counted as typed, refused before step 1, and a factorial over 170, negative or not whole refused before
counting. Display: "= <value>", "…" when there is no result, nothing for an empty field. `CalcCopy` (Enter or a click on the
result) with no result does nothing; else it writes the value without "= " and sets the page's `hint` to "<value> copied", or "Clipboard busy, try again". The next
edit puts the usual hint back.
**Shown value.** A magnitude below 1e-12 is `0` (never `-0`). Else round to 12 significant digits, half to even on the exact
binary value, and take the decimal exponent `X` of the rounded number. With `-5 < X < 12`: plain digits, `.` as separator, no
trailing zeros. Otherwise the digits without trailing zeros, `E`, the sign and at least two exponent digits (`1E+12`,
`1E-05`, `1.23456789012E+14`). The reference vectors of `ci.md` (job *reference data*, row `tools.md` TLA-013) test this
rule around both switch points; where they differ, the vectors win and this text is corrected.

**E2. Keypad (TLA-014).** A pure state machine `Keypad { shown: f64, typed: Option<String>, counts: bool, waiting: Vec<Token>,
last: Option<(Op, f64)>, error: bool, lit: Option<Op> }` with `Token = Value(f64) | Op(Op) | Open` and `Op = Add, Sub, Mul,
Div, Pow`. The struct has a second flag, `joins_bracket`. `counts` is the flag of TLA-014 (an operator joins the sum, or only
replaces the one before). `joins_bracket` says whether `(` after the shown number means `× (` (E3); the two differ on a
fresh 0 and after `=`. One transition per key, exactly the table of TLA-014. The sum keeps
exact `f64` values, never the shown digits. Ranks: `xʸ` above `×` `÷` above `+` `−`, and `xʸ` groups from the right, as `^` does. "Error" shows as soon as any value the keypad works out is not finite (a division by zero, an overflow, a function of
E3). It empties the waiting sum, the last step, the typed number and the lit key. It accepts only a digit, `.` or C; a digit
or `.` starts a new number, and C shows 0.
The shown number uses the typographic minus; a copy uses `-`. A click on the number sends `CalcCopy`, which writes it to the
clipboard.

**E3. Scientific keys (TLA-015).** Typed sum: the UI inserts the key's text, as listed in TLA-015, at the caret and sends
`CalcText`; `KeypadKey` is for the keypad only. Keypad: a function
applies to the shown number and its result counts; π and e replace the shown number; `(` after a typed number, or after any
number inside a running sum, means `× (`. A fresh 0 or the result of `=` before `(` does not count, nor does, at the very start
of a sum, π, e or the result of a function or of `%`. `)` closes and shows the bracket's value (after an operator the shown
number stands in), nothing without an open bracket. "Error" shows when a function's result is not a finite number (`1/x` of
0, `ln` or `log` of a number not above 0, `√` of a negative number) or `n!` gets a negative, not whole or above 170.
Radians.

`KeypadKey` is `Digit(0..9)`, `Dot`, `Op(Op)`, `Equals`, `Percent`, `Sign`, `Clear`, `Open`, `Close`, `Pi`, `E` or
`Func(Square, Cube, Reciprocal, Sqrt, Factorial, Sin, Cos, Tan, Ln, Log)`.

### F. Colour picker

**F1. Start (TLA-021).** In `Idle` only (a second start does nothing). From the notch: the fact `StartPicker`;
`notch-cards.md` has closed the notch. From the hub page: the intent `PickStart`; send `HideHub(true)` and
`CloseNotch { stay_closed: false }`, so an open or pinned notch is not in the picture. Then
`SourceChanged(PickerOpen(true))`, arm `Tools(PickDelay)` 250 ms, state `Waiting`. Every way back to `Idle` sends
`PickerOpen(false)` and, if `from_hub`, `HideHub(false)`, which brings the hub back in front (`hub.md` S6.9). The text "Can't pick colors right now" of a failed pick with
`from_hub` also stands on the colour page until the next pick, since the line is lost while the notch is open or hidden.

**F2. Capture (TLA-023).** On `PickDelay`: `GrabScreen(the notch's ScreenId)`, state `Capturing`. The backend returns one still
picture of that display in real pixels, cut from a whole-desktop picture when needed, and refuses rather than return the
wrong area. Linux limits for a picture delivered as a file (32 MiB, 16384 px a side, 64 Mi pixels) and the order and times of
helpers are `platform-linux.md`'s (LNX-027): `grim` 3 s, the portal up to 60 s (`open-decisions.md` LNX-027), `spectacle`
and `gnome-screenshot` 4 s each, then X11. The picture is never saved; a temporary file is deleted after reading. Error:
"Can't pick colors right now", state `Idle`.

**F3. Window (TLA-022).** On `ScreenGrabbed` ok: `Create(op, WindowId::Picker, Picker)`, state `Opening`. The kind `Picker` is a borderless
window above all others, not in the task bar, that may take the keyboard; its place and its hit area are the whole display
rectangle. On `WindowCreated` ok: `Place`, `SetHitRect`, `Show` with `WindowShowing`, `TakeKeyboard`, state `Picking`. The
answer to `TakeKeyboard` is not waited for: if the system refuses, a left click still picks and a right click cancels, and
the keys work once a click has given the window the keyboard. A failure to make the window is the error of F2. The UI owns everything while it shows, with pure functions in `holm-view`: the picture lies
exactly over the display at its scale, the pointer is a crosshair, the position starts at the centre, the magnifier shows
11 × 11 pixels at 10 times with the middle framed, a swatch and the hex code.
The box, in UI units: the 110 px picture with corner radius 10 and a 12 px white frame of 1.5 on the middle pixel; below it,
margin 8 above and 4 at the sides, a 14 px round swatch and the code (13, semibold, white); padding 8, corner radius 16,
background #F0101012. `w` and `h` are its measured size. Magnifier box of width `w` and height `h` at
pointer `(px, py)` on a display `[L, R) × [T, B)`: `x = px + 24`, and if `x + w > R` then `x = px − 24 − w`; the same for `y`
with `T`, `B`, `h`. Arrows move 1 pixel, with Shift 10, clamped to the picture; pixels outside show black. Left click or
Enter sends `PickDone(rgb)` of the middle pixel; Escape or right click sends `PickCancel`; `KeyboardGone` while `Picking`
cancels. With `x11_only` the window also shows the notice of *Limits*. Every end sends `Destroy` and releases the picture
(`DropPicture`).

**F4. Result (TLA-021, HUB-023).** A pick formats `#RRGGBB` in capital hex and sends `WriteClipboard`. On `Ok`: a `ToolLine`
of 4 s with `dot` set to that colour (a member of `PeekLook`, `notch-cards.md`), no icon, the code and "copied"; the hub page shows the 56 px swatch, the code and "Copied to the
clipboard". On `Busy`: the code with "(clipboard busy)" and no "copied", and the hub page says the same. In both cases
`Counted("colors", 1)` and the last colour is kept for this run. Cancel changes nothing. Before the first pick the page shows
"–", "The hex code goes on the clipboard." and the button "Pick a color", with "Pick a color from the screen (Esc cancels)"
below.

**F5. Pick for the accent (`look.md` S6.5).** The fact `PickAccent` in `Idle` starts F2 at once (`PickerOpen(true)`, no
`HideHub`, no 250 ms wait, the Holm window stays), state `Capturing` with the purpose `Accent`; else it does nothing. A pick
raises `AccentPicked(colour)` and goes to `Idle`: no clipboard write, no card, no counter, the last colour unchanged. Cancel
changes nothing; a failed capture shows F2's error text.

The "Can't pick colors right now" line has the icon U+E783.

**Picker state table** (`Cancel` is `PickCancel` or `KeyboardGone`; `WorkerDied` naming the operation counts as its error answer:
the error text in `Capturing` and `Opening`, the result "(clipboard busy)" in `Writing`. `WindowLost(Picker)` is an error in
`Opening`, a `Cancel` in `Picking` and nothing in every other state. A `NotchScreen` whose id, `rect` or `scaling` differs
from those at the `GrabScreen` counts as `Cancel` in `Capturing`, `Opening` and `Picking`: the picture no longer fits)

| State \ Event | `PickStart` or `StartPicker` | `PickDelay` | `ScreenGrabbed` ok / err | `WindowCreated` ok / err | `PickDone` | Cancel | `ClipboardWritten` | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Idle` | Waiting (`PickAccent`: Capturing, F5) | cannot happen | dropped (late) | dropped (late) | dropped | nothing | nothing | nothing |
| `Waiting` | nothing | Capturing | cannot happen | cannot happen | cannot happen | Idle | cannot happen | Idle |
| `Capturing(op)` | nothing | cannot happen | Opening / Idle, error text | cannot happen | cannot happen | `Cancel(op)`, Idle | cannot happen | `Cancel(op)` |
| `Opening(op)` | nothing | cannot happen | cannot happen | Picking / Idle, error text | cannot happen | `Destroy`, Idle | cannot happen | `Destroy` |
| `Picking` | nothing | cannot happen | cannot happen | cannot happen | Writing, `Destroy`; `Accent`: `AccentPicked`, Idle, `Destroy` | Idle, `Destroy` | cannot happen | `Destroy` |
| `Writing(op)` | nothing | cannot happen | cannot happen | cannot happen | dropped | nothing | Idle, result of F4 | the write finishes |


### G. Reminders

**G1. Entry (TLA-024).** `ReminderText(text)` runs the pure parser `parse(text, now: Wall, zone) -> Parsed` on each change and
shows the live line; `ReminderAdd` adds on `Ok` and empties the field, else keeps the text and shows the reason. The parser
follows the grammar, the rule "which time counts", clock times, relative times, clock changes and text cleaning of TLA-024
exactly. Input over 200 UTF-16 code units is refused as `NoTime`. `Parsed` is one of `Empty`, `Ok { due, text }`, `NoTime`, `Passed`, `NoSuchTime` (hour, minute, am/pm, other script, a sum of
0), `TooFar` (over 7 days), `Skipped` (the clock change skips it). Live line: `Empty` "Type a time and what for – Enter to
add"; `Ok` "<text> · <when of G2> · Enter to add"; `NoTime` "Add a time: 20 min, 1 h, 14:30, 9 Uhr, tomorrow 8:15", and on
Enter "Couldn’t find a time – try “20 min laundry” or “14:30 dentist”"; the others the texts of *Limits*.

**Time zone.** `holm-tools` has no time-zone source. The core passes the parser and the formatters a function
`offset_at(Wall) -> minutes`, taken from the zone of `events-and-effects.md` (*State*). For a local time `L`, the candidates are
`L − offset_at(L − 1 day)` and `L − offset_at(L + 1 day)`; a candidate `t` is valid if `t + offset_at(t) = L`. None valid: the
change skips `L`. Two valid: the first one still ahead. Relative times add elapsed seconds to `now.wall`. Month and day
names come from Holm's language. The fallback text "Reminder" is translated. A new id is 16 bytes from `Seed`, written as 32
lower-case hex.

**G2. List (TLA-025).** Sorted by due time, then id. `holm-tools` returns the value
`When = InMinutes(n) | Today(h, m) | Tomorrow(h, m) | Weekday(day, h, m)`; the core writes the text. "When": below 60 min, "in N min" with N rounded up, at least 1; else
"today at HH:mm", "tomorrow at HH:mm", or short weekday "at HH:mm" (seven days ahead: today's weekday name); overdue: "today
at HH:mm" or, from an earlier day, the short weekday with the time. All six languages have these texts (*Limits*, *New texts*).
Two clicks on remove within 400 ms remove one, whichever rows they hit, since the list moves up under the pointer. No limit on the number; scrolls from 168 px. No editing.

**G3. Ringing (TLA-026, TLA-033).** Reminders are due when `due <= now.wall`.
1. While `Reminders` is on and the settings are read: arm `Tools(ReminderDue)` as a `Wall` entry at the earliest due time of a
   reminder not yet rung in this run, tolerance 0, and `Tools(ReminderCheck)` every 15 minutes while the list is not empty.
   Otherwise both keys are disarmed. `Started`, `Resumed`, `ClockChanged`, a change of
   the list and `SettingsChanged` of `Reminders` check at once.
2. With `Reminders` off nothing rings and reminders stay. Switching it off also sends `CardDone` for every reminder card and
   empties the set of rung ids, so that what is overdue rings when it goes on again.
3. A check collects every due reminder not rung in this run. If there is one: `Play(Alarm)` once,
   `Counted("reminders", n)`, mark them rung, and send one `Card(Request)` per reminder, earliest first. Nothing is deleted.
4. Card (kind `Reminder`, icon U+EA8F with `icon_colour: Orange`, #FF9F0A): the text, "Reminder · HH:mm" (the due time), "+10 min" (id 0) and "OK" (id 1); `auto_hide` 60 s; `line` = the text for 10 s.
   `notch-cards.md` queues it behind a busy slot or a hidden notch and restarts the 60 s under the pointer.
5. Answers: "OK" removes the reminder and saves; "+10 min" removes it and adds a new one with the same text due 10 minutes
   from now, saved in the same write. Remove in the list ends it too and sends `CardDone`.
6. `CardTimedOut` (also when another card took its place), `CardDismissed` or `CardRefused`: the reminder stays in the list as
   overdue; it does not sound again and its card does not come back in this run. A replaced timer card does not come back
   either. A card that waits behind a busy slot is not replaced: it has not shown yet.
7. Quiet hours and mute do not stop reminders. A crash between the sound and the answer loses nothing: the reminder is still
   in `ReminderList` and rings at the next start.

**Reminder state table** (one reminder)

| State \ Event | Check (due time, `Resumed`, `ClockChanged`) | `CardShown` | "OK" | "+10 min" | Card closed without answer | Remove | `Reminders` off | `Reminders` on | `Ending` | Start of Holm |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Waiting` | if due and `Reminders` on: sound, Queued; else nothing | cannot happen | cannot happen | cannot happen | cannot happen | gone, save | stays | Queued if due | stays on disk | Waiting, or Queued if due |
| `Queued` (rung, card asked for) | nothing | Showing | cannot happen | cannot happen | Overdue | gone, `CardDone`, save | Waiting, `CardDone` | nothing | stays on disk | cannot happen (memory only) |
| `Showing` | nothing | nothing | gone, save | gone and a new Waiting one, save | Overdue | gone, `CardDone`, save | Waiting, `CardDone` | nothing | stays on disk | cannot happen |
| `Overdue` (rung, unanswered) | nothing | cannot happen | cannot happen | cannot happen | cannot happen | gone, save | Waiting | cannot happen | stays on disk | Queued (rings again) |


### H. Idle status and today cards

**H1. Idle notch (TLA-027).** One item on the right, checked on `ClockMinute` and every change: a bell and `HH:mm` of the
next reminder (overdue included) if `Reminders` is on and it is due within 12 hours, exactly 12 included; else the shelf icon
and count if the shelf is not empty; else nothing.

**H2. Today cards (TLA-032).** Reminder card (shown if `Reminders` is on): the next reminder, overdue first, however far,
with its "when" of G2; else "No reminders" / "Add one: 20 min laundry". Note card (shown if `Notes` is on): non-blank lines,
trimmed; first line, then the second, or "<second> · +N more"; one line gives "Your note" below; none gives "Notes" / "Jot
something down". A click opens the tool. Hidden while a player is shown; one card alone takes the full width; neither hides
the row. Section order and sides: `hub.md` (Start page).

### I. Shelf

**I1. Put on (TLA-028).** `transfer.md` owns the drop view (BEA-002): its refusals (a transfer runs, hidden for fullscreen,
phone page, a drag off the shelf), "A text can't go on the shelf", "Drop it on “Shelf” to keep it here" with Beam off, and,
with `notch-cards.md`, the closing times. What reaches this document is `ShelfAdd(paths)`
(each is appended when its own `PathExists` arrives, so two adds land in the order of their answers):
1. Send `CheckPaths`. Blank and `Missing` paths are skipped; `Unreachable` ones are kept. Paths equal to one already there or
   earlier in the list (Windows: each character compared by its simple upper-case form, as an ordinal comparison that ignores case; Linux exactly;
   separators are not rewritten) are skipped.
2. Append the rest; above 30 the oldest leave. Save.
3. One `ToolLine` (icon U+E7B8): nothing added and at least one path missing or blank: the missing text of *Limits*; nothing added and all
   were already there: "Already on the shelf"; else "On the shelf" or "N items on the shelf", with " · the oldest left" when
   old items left. N counts the new paths that are on the shelf afterwards. The line's value is the total ("1 item", "N items").

**I2. Row (TLA-029).** "Shelf · N items" ("1 item"), the 8 newest as chips, newest first, with icon (U+E8B7 for a folder, else U+E8A5, from `PathExists`) and name (trailing
separators removed, then the last part split at `\` and `/`; a drive shows as `D:\`), then "+N". The cross clears with the
tooltip "Clear the shelf (the files stay where they are)". Hidden while empty or a tool page is open. At start, `CheckPaths`
forgets `Missing` items and keeps `Unreachable` ones. Clipboard screenshots on the shelf are not deleted after two days
(`storage.md`, SET-020).


**I3. Open (TLA-030).** `ShelfOpen(path)`: send `CloseNotch`; the item stays. A network path (`\\` start) or one over 4096
characters is refused at once. Else send `ReadFileFacts` for it. A link is refused here, as the chapter's edge case says; the
*Show in folder* of S11 for links is for received files. On `FileFacts`: no entry or a link is refused; a folder gets
`Open`; a file that is dangerous by `storage.md` S11 (handed the name, `head` and link state) gets `ShowInFolder`, else `Open`.
For the shelf a file without an ending is dangerous, as for a received file (TLA-030). A refusal or `OpenFailed` is the
`ToolLine` "Can't open <name>" (icon U+E783).
Tooltip: the full path and the hint line of TLA-030, copied from the chapter.

**I4. Drag off (TLA-031).** A chip drags one item after 4 px of movement; the title drags all at once on press. The UI sends
`ShelfDragStart`; the core sends `CheckPaths` for those paths (`Checking`). On the answer, while still `Checking`: remove
`Missing` items, leave out `Unreachable` ones (they stay), and `StartDrag` the rest (`Dragging`). `ShelfDragEnd` (button
released) before the answer drops the drag. `DropDone { accepted: true }` removes exactly the dragged paths (equality as in
I1). `accepted: false` keeps them and sends `CheckPaths` again (`Rechecking`), which removes those now `Missing`. The notch
ignores its own drag (`transfer.md`).
**Escape** during the drag cancels it on both systems and the chip stays. The `DragDrop` backend does this itself (Windows:
the system's drag loop; Linux: it grabs Escape for the length of the drag, `platform-linux.md`) and answers
`DropDone { accepted: false }`. This area sends no `GrabEscape`.

**Shelf drag state table.** `ShelfClear` empties the list in every state; paths no longer on the shelf are left out of what
follows.

| State \ Event | `ShelfDragStart` | `PathExists` of this drag | `ShelfDragEnd` | `DropDone` | `WorkerDied` naming the check | `Ending` |
| --- | --- | --- | --- | --- | --- | --- |
| `None` | `CheckPaths`, Checking | dropped (late) | nothing | dropped | nothing | nothing |
| `Checking(op, paths)` | the new check replaces it | `StartDrag`, Dragging; nothing left: None | None | cannot happen | None | None |
| `Dragging(paths)` | dropped (the system holds the pointer) | cannot happen | nothing | accepted: remove, save, None; else `CheckPaths`, Rechecking | cannot happen | None |
| `Rechecking(op)` | `CheckPaths`, Checking | remove `Missing`, save, None | nothing | dropped | None | None |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| A3 | the disk write fails | `storage.md` message (SET-023 code `HM-F01`) | the note in memory | next save, `WorkerBack(Disk)` |
| A4 | `settings.json` could not be read at start | `storage.md` SET-002 text; note and reminder pages unavailable, no today cards, no shelf | the file as it is | `storage.md` |
| B1 | `holm3.json` missing or `Timer` of a wrong type | nothing; no timer | everything else | never |
| B4 | no alarm file | a simpler sound; with no sound at all, the card alone | the card | never |
| B4, G3 | notch hidden or another card waits | the line, or the card later | the card in `notch-cards.md`'s queue; the reminder on disk | when the notch shows |
| C1 | the system offers no clipboard watch | the clipboard page says copies cannot be noticed | nothing | when the capability changes |
| C1 | format names cannot be read | nothing; the copy counts as not readable and is left out | history as it was | next change |
| A4 | the settings are read again | nothing, or the merged values | what was typed and not yet written | - |
| C1, C4, E | a clipboard worker dies (`WorkerDied`) | a read or names: nothing; a write: "Clipboard busy, try again"; a clear of the wipe: the failure card of C3 | history as it was | next change, or by the user |
| C2 | the job that saves a picture dies | no entry appears | other entries | next copy |
| I1 | the job of `CheckPaths` dies | the paths are kept unchecked, as if `Unreachable` | the shelf | next start |
| I3 | the job of `ReadFileFacts`, `Open` or `ShowInFolder` dies | "Can't open" and the name | the item | by the user |
| C2 | the picture cannot be saved (disk full) | no entry appears | other entries | next copy |
| C1 | the read answers `Busy` or `Nothing` | nothing | history as it was | next change |
| C3 | clipboard busy three times | the failure card of C3, also on the clipboard page | nothing | never by itself |
| C4, E1, E2 | clipboard busy when writing | "Clipboard busy, try again" | the entry | by the user |
| F2 | screen not readable, wrong area, helper timeout | "Can't pick colors right now" | nothing | by the user |
| F3 | the picker window cannot be made | "Can't pick colors right now" | nothing | by the user |
| F4 | clipboard busy | code with "(clipboard busy)", hub page the same | the colour for this run | by the user |
| G1 | no time, passed, no such time, too far, skipped | the reason in the live line | the typed text | by the user |
| G3 | crash after the alarm, before the answer | the reminder rings at the next start | the reminder in `ReminderList` | next start |
| I1 | paths missing, duplicates, more than 30 | the true message of I1 step 3 | the shelf | by the user |
| I3 | the system cannot open or select the file | "Can't open" and the name; Linux opens the folder when it cannot select | the item | by the user |
| I4 | drag refused or cancelled | nothing | the items | by the user |

## Limits

| Limit | Value | Source |
| --- | --- | --- |
| Note | 4000 UTF-16 code units, cut at a whole character | TLA-003 |
| Note save delay | 800 ms after the last edit | TLA-003 |
| Timer lengths | 1, 5, 10, 15, 25, 30, 45, 60 min; +1, +5 min; done card "+5 min" | TLA-004, TLA-006, TLA-007 |
| Shown second redraw | 15 ms after the change | TLA-005 |
| Timer card / line | 30 s / 8 s | TLA-007 |
| Clock minute | 50 ms after the full minute | TLA-009 |
| Closing delay after unpinning | 300 ms | TLA-010 |
| Calculator input | 300 UTF-16 code units; 12 significant digits; factorial up to 170; 12 keypad digits | TLA-013, TLA-014 |
| Clipboard history | 20 entries; text 200 000 UTF-16 code units; picture 40 000 000 pixels; thumbnail 72 px, row 28 × 64 px; preview 90 characters; list 236 px | TLA-016, TLA-019, TLA-020 |
| Clipboard delays | read 120 ms; codes 150 ms; 2FA key 180 ms; snip 1500 ms | TLA-016, TLB-009, chapter table of checks |
| Password wipe | 30 s; 3 tries 30 ms apart | TLA-018 |
| Capture helpers (Wayland) | `grim` 3 s, portal 60 s, `spectacle` and `gnome-screenshot` 4 s | TLA-023, LNX-027 |
| Picker | 250 ms delay; 11 × 11 at 10 times; offset 24; arrows 1 and 10; code shown 4 s | TLA-021, TLA-022 |
| Reminder input | 200 UTF-16 code units; at most 7 days; "+10 min" | TLA-024, TLA-026 |
| Reminder card / line | 60 s / 10 s; check every 15 min; remove guard 400 ms; list scroll from 168 px | TLA-025, TLA-026 |
| Idle reminder | within 12 hours | TLA-027 |
| Shelf | 30 items; 8 chips; drag after 4 px; path 4096 characters | TLA-028 to TLA-031 |

**Scheduler keys** (`TimerKey::Tools`): `ClockMinute` (Wall, tolerance 0, always), `NoteSave` (once, 800 ms), `TimerEnd` and
`TimerSecond` (Mono, 0, only with a timer), `ClockSecond` (only with the large clock showing and seconds on),
`ClipPassword`, `ClipRead` (120 ms), `ClipCode` (150 ms), `ClipKey` (180 ms), `Snip` (1500 ms), `Wipe` (30 s), `PickDelay` (250 ms),
`ReminderDue` (Wall, 0), `ReminderCheck` (every 15 min, tolerance 5 s by rule C.9, only with reminders and `Reminders` on). At rest with no
timer and no reminder only `ClockMinute` exists: one wake-up a minute.

**New texts** (conflict 4; new entries of `assets/lang/`, `widgets-and-text.md`: texts 2.10.1 had in no translation file, and the
texts for new states. The translations are *proposals*, German is `de`, Swiss German `gsw`. All other texts of this document
are in those files already)

| Where | English | `de` | `fr` | `es` | `it` | `gsw` |
| --- | --- | --- | --- | --- | --- | --- |
| B3, timer menu and row | "Pause" | "Pause" | "Pause" | "Pausar" | "Pausa" | "Pause" |
| B3 | "Resume" | "Fortsetzen" | "Reprendre" | "Reanudar" | "Riprendi" | "Wiiterfahre" |
| B3 | "+1 minute" | "+1 Minute" | "+1 minute" | "+1 minuto" | "+1 minuto" | "+1 Minute" |
| B3 | "+5 minutes" | "+5 Minuten" | "+5 minutes" | "+5 minutos" | "+5 minuti" | "+5 Minute" |
| B4 | "+5 min" | "+5 Min." | "+5 min" | "+5 min" | "+5 min" | "+5 Min." |
| B4 | "{0} is up" | "{0} ist um" | "{0} : c’est terminé" | "{0}: se acabó el tiempo" | "{0}: tempo scaduto" | "{0} isch ume" |
| B4 | "{0} are up" | "{0} sind um" | "{0} : c’est terminé" | "{0}: se acabó el tiempo" | "{0}: tempo scaduto" | "{0} sind ume" |
| B4 | "Timer done · {0}" | "Timer abgelaufen · {0}" | "Minuteur terminé · {0}" | "Temporizador terminado · {0}" | "Timer terminato · {0}" | "Timer abgloffe · {0}" |
| B2 | "1 minute" | "1 Minute" | "1 minute" | "1 minuto" | "1 minuto" | "1 Minute" |
| B2 | "{0} minutes" | "{0} Minuten" | "{0} minutes" | "{0} minutos" | "{0} minuti" | "{0} Minute" |
| B2 | "{0} hours" | "{0} Stunden" | "{0} heures" | "{0} horas" | "{0} ore" | "{0} Stunde" |
| B2 | "{0} h {1} min" | "{0} Std. {1} Min." | "{0} h {1} min" | "{0} h {1} min" | "{0} h {1} min" | "{0} Std. {1} Min." |
| G1, field placeholder | "20 min laundry · 14:30 dentist · tomorrow 9:00 call" | "20 min Wäsche · 14:30 Zahnarzt · morgen 9:00 Anruf" | "20 min laundry · 14:30 dentist · tomorrow 9:00 call" | "20 min laundry · 14:30 dentist · tomorrow 9:00 call" | "20 min laundry · 14:30 dentist · tomorrow 9:00 call" | "20 min Wäsche · 14:30 Zahnarzt · morgen 9:00 Aalüüte" |
| G1, text of a reminder without one | "Reminder" | "Erinnerung" | "Rappel" | "Recordatorio" | "Promemoria" | "Erinnerig" |
| G3, card button | "+10 min" | "+10 Min." | "+10 min" | "+10 min" | "+10 min" | "+10 Min." |
| C4, copied | "Copied – paste it with Ctrl+V" | "Kopiert – mit Strg+V einfügen" | "Copié : collez avec Ctrl+V" | "Copiado: pégalo con Ctrl+V" | "Copiato: incolla con Ctrl+V" | "Kopiert – mit Ctrl+V iifüege" |
| C4, age | "now" | "jetzt" | "à l’instant" | "ahora" | "ora" | "jetzt" |
| C4, age | "{0} h" | "{0} Std." | "{0} h" | "{0} h" | "{0} h" | "{0} Std." |
| C4, age | "{0} d" | "{0} T." | "{0} j" | "{0} d" | "{0} g" | "{0} T." |
| F4 | "(clipboard busy)" | "(Zwischenablage belegt)" | "(presse-papiers occupé)" | "(portapapeles ocupado)" | "(appunti occupati)" | "(Zwüscheablag bsetzt)" |
| E1, hint | "+ − × ÷ ^ % ( ) · sqrt, sin, ln, pi" | the same | the same | the same | the same | the same |
| D3, colour dot | "Theme" | "Design" | "Thème" | "Tema" | "Tema" | "Design" |
| D3, colour dot | "Auto" | "Auto" | "Auto" | "Auto" | "Auto" | "Auto" |
| D3, colour dot | "Amber" | "Bernstein" | "Ambre" | "Ámbar" | "Ambra" | "Bernstei" |
| D3, colour dot | "Cyan" | "Cyan" | "Cyan" | "Cian" | "Ciano" | "Cyan" |
| D3, colour dot | "Green" | "Grün" | "Vert" | "Verde" | "Verde" | "Grüen" |
| D3, colour dot | "Rose" | "Rosa" | "Rose" | "Rosa" | "Rosa" | "Rosa" |
| I1, line value | "1 item" | "1 Element" | "1 élément" | "1 elemento" | "1 elemento" | "1 Element" |
| I3, chip tooltip | the hint line of TLA-030, word for word | "Zieh es an sein Ziel oder klick zum Öffnen" | "Faites-le glisser à destination ou cliquez pour l’ouvrir" | "Arrástralo a su destino o haz clic para abrirlo" | "Trascinalo dove serve o fai clic per aprirlo" | "Zieh’s ane, wo’s hi söll, oder klick zum Ufmache" |
| I3 | "Can't open {0}" | "{0} kann nicht geöffnet werden" | "Impossible d’ouvrir {0}" | "No se puede abrir {0}" | "Impossibile aprire {0}" | "Cha {0} nöd ufmache" |
| C3, three failures | "Couldn’t clear the password – it is still on the clipboard" | "Passwort nicht gelöscht – es ist noch in der Zwischenablage" | "Impossible d’effacer le mot de passe : il est encore dans le presse-papiers" | "No se pudo borrar la contraseña: sigue en el portapapeles" | "Impossibile cancellare la password: è ancora negli appunti" | "S Passwort laht sich nöd lösche – es isch no i de Zwüscheablag" |
| C2, no clipboard watch | "Copies can’t be noticed on this computer" | "Kopien können auf diesem Computer nicht erkannt werden" | "Les copies ne peuvent pas être détectées sur cet ordinateur" | "En este equipo no se pueden detectar las copias" | "Su questo computer non è possibile rilevare le copie" | "Kopie chönd uf däm Computer nöd erkannt werde" |
| C4, empty list (one text) | "Copy a text or a picture: the last 20 show up here. Passwords marked by a password manager are left out." | "Kopier einen Text oder ein Bild: Die letzten 20 erscheinen hier. Von einem Passwortmanager markierte Passwörter werden ausgelassen." | "Copiez un texte ou une image : les 20 derniers apparaissent ici. Les mots de passe marqués par un gestionnaire de mots de passe sont exclus." | "Copia un texto o una imagen: los últimos 20 aparecen aquí. Las contraseñas marcadas por un gestor de contraseñas se omiten." | "Copia un testo o un’immagine: gli ultimi 20 appaiono qui. Le password contrassegnate da un gestore di password sono escluse." | "Kopier Text oder es Bild. Da gsehsch die letschte 20. Passwörter, wo en Passwort-Manager markiert hät, sind nöd debii." |
| F3, `x11_only` (also TLB-011) | "Some windows may be missing from this picture. Install a screenshot portal, grim or Spectacle." | "In diesem Bild können Fenster fehlen. Installiere ein Screenshot-Portal, grim oder Spectacle." | "Des fenêtres peuvent manquer sur cette image. Installez un portail de capture d’écran, grim ou Spectacle." | "Puede que falten ventanas en esta imagen. Instala un portal de capturas, grim o Spectacle." | "In questa immagine potrebbero mancare finestre. Installa un portale per schermate, grim o Spectacle." | "Uf däm Bild chönd Fänschter fehle. Installier es Screenshot-Portal, grim oder Spectacle." |
| G1, `Passed` | "That time has already passed today" | "Diese Zeit ist heute schon vorbei" | "Cette heure est déjà passée aujourd’hui" | "Esa hora ya ha pasado hoy" | "Quell’ora di oggi è già passata" | "Die Ziit isch hüt scho verbii" |
| G1, `NoSuchTime` | "There’s no such time" | "Diese Uhrzeit gibt es nicht" | "Cette heure n’existe pas" | "Esa hora no existe" | "Quest’ora non esiste" | "Die Ziit git’s nöd" |
| G1, `TooFar` | "At most 7 days ahead" | "Höchstens 7 Tage im Voraus" | "7 jours à l’avance au maximum" | "Como máximo con 7 días de antelación" | "Al massimo con 7 giorni di anticipo" | "Höchstens 7 Täg im Voruus" |
| G1, `Skipped` | "The clock change skips that time" | "Diese Zeit fällt durch die Zeitumstellung aus" | "Le changement d’heure saute cette heure" | "El cambio de hora se salta esa hora" | "Il cambio dell’ora salta quell’orario" | "Die Ziit fallt wäg de Ziitumstellig uus" |
| I1, nothing added, missing or blank | "Nothing to put on the shelf – the files aren’t there" | "Nichts für die Ablage – die Dateien sind nicht da" | "Rien à mettre dans le Shelf : les fichiers sont introuvables" | "Nada para la Bandeja: los archivos no están" | "Niente da mettere nello Shelf: i file non ci sono" | "Nüt für d Ablag – d Dateie sind nöd da" |
| I1, old items left | " · the oldest left" | " · die ältesten entfernt" | " · les plus anciens retirés" | " · los más antiguos han salido" | " · i più vecchi rimossi" | " · di eltischte sind wäg" |
| G2, below 60 min | "in {0} min" | "in {0} min" | "dans {0} min" | "en {0} min" | "tra {0} min" | "i {0} min" |
| G2, today | "today at {0}" | "heute um {0}" | "aujourd’hui à {0}" | "hoy a las {0}" | "oggi alle {0}" | "hüt am {0}" |
| G2, tomorrow | "tomorrow at {0}" | "morgen um {0}" | "demain à {0}" | "mañana a las {0}" | "domani alle {0}" | "morn am {0}" |
| G2, later (weekday, time) | "{0} at {1}" | "{0} um {1}" | "{0} à {1}" | "{0} a las {1}" | "{0} alle {1}" | "{0} am {1}" |

## Windows and Linux

- Everything in sections A, B, D, E, G and H is the same pure code on both systems.
- Clipboard marks: Windows reads registered format names; Linux reads the target names of the X11 clipboard (on Wayland
  through XWayland). Holm's own `Private` copy carries `ExcludeClipboardContentFromMonitorProcessing` on Windows and
  `x-kde-passwordManagerHint` on Linux. Whether every copy between native Wayland apps and every password manager's mark
  reaches Holm needs a test (TLA-016, TLA-017).
- A missing clipboard watch on Linux (no X11 libraries) is `Missing` and shown on the page, never silent.
- Screen capture: Windows reads the display directly; Linux on X11 reads directly, on Wayland through helpers
  (`platform-linux.md`, LNX-027). The picker button always shows.
- Alarm sound (TLA-033): `media.md` N1 and the platform documents. On Linux without a sound theme Holm writes three beeps
  and plays them with `paplay`, `pw-play` or `aplay`.
- Snip pictures (TLB-009) exist only on Windows: Linux sends an empty `owner`.
- Shelf path equality: Windows ignores letter case, Linux does not. Linux file managers that cannot select a file get its
  folder. Wayland drops in and out need a test on GNOME and KDE.
- Keyboard give-back differs by system: `overlay-window.md` step 8.

## Tests

Core and `holm-tools` tests are event lists with a fake `Now`; no test sleeps.

| Test | Proves | Real system |
| --- | --- | --- |
| Settings read again with a dirty note, a removed reminder with a card, a second `Loaded(Holm3)` while a timer runs; `TimerStart` before the first `Loaded(Holm3)` | `storage.md` S3 step 14 | no |
| Picker: `NotchScreen` with another screen while picking cancels | TLA-022 | no |
| Tool bar: Notes twice, close and open, hidden bar, sync switches the calculator off (tests of `notch-cards.md` step 11) | TLA-001 lines | no |
| Keyboard: opened and left, one key typed, Escape | TLA-002 lines (with `overlay-window.md`) | both, for give-back |
| Settings not read: pages unavailable, nothing saved; then `Loaded(Settings)` | TLA-003, `storage.md` SET-002 | no |
| Overdue reminder with `Reminders` off: no reminder key is armed | TLA-026 | no |
| Note: 800 ms, close, 4050 letters, 3999 + emoji, sync excludes `NoteText` | TLA-003 lines | no |
| Timer table: 25 min start; 5 min at 3:30, 299.9 s, 300 s; restart after 2 min; end passed while off | TLA-004 lines | no |
| Display table of TLA-005, lengths in words, sleep past the end via `Resumed` | TLA-005 lines | no |
| Pause for hours, +5 after 2 min, +5 while paused | TLA-006 lines | no |
| Done: alarm once and one `Card` with `line`; with `notch-cards.md`: fullscreen then visible, transfer and open notch | TLA-007 lines | no |
| Activity running and paused | TLA-008 lines | no |
| Dates in English and German on 27 October 2026; system dot separator gives 14:30 | TLA-009 lines | no |
| Large clock pinned for a minute, unpinned outside; right click opens only the menu | TLA-010 lines | no |
| `BOLD`, `foo`, `sky` with cover; sync while open | TLA-011 lines | no |
| No player disables buttons; `MediaControls` off hides | TLA-012 lines | no |
| Every row of the TLA-013 tables, the refusals and the display values; Enter copies `57.5`; CI reference vectors for the exponent switch | TLA-013 lines | no; vectors in `ci.md` |
| Every row of the TLA-014 and TLA-015 tables; Error recovery; C and AC; lit operator; typed `3+` then √ | TLA-014, TLA-015 lines | no |
| 21 copies; "one", "two", "one"; large picture twice; missing capability text | TLA-016 lines | Linux without libraries |
| Marks: KDE hint, Viewer Ignore, `CanIncludeInClipboardHistory` 0, 1, short, missing; empty-page sentence | TLA-017 lines | both, one real copy each |
| Wipe after 30 s; other copy at 10 s; second password at 20 s; quit after 5 s; own clear notice before `Cleared`; `Moved` | TLA-018 lines | both, real clipboard |
| Copy again of the last of three; ages table; preview cases with limit 5 and 90; lost own-copy notice | TLA-019 lines | no |
| Restart empties list and folder; switch off; no content in `settings.json`; Beam on with the other four off | TLA-020 lines | no |
| `#0A84FF`, `#000000`, `#FFFFFF`; busy clipboard from the hub | TLA-021, HUB-023 lines | no |
| Magnifier positions on 1920 × 1080 and on (−2560, −200)–(0, 1240); Shift + left at the edge | TLA-022 lines | no |
| 150 % display shows no movement | TLA-022 line | both |
| Picker table: Escape in each state, window not made, lost keyboard | TLA-021, TLA-022 | no |
| Snip: two snips in 1 s give one `SnipDue` | TLB-009 | Windows |
| Wayland without helpers waits no longer than the times of F2; mixed scaling picks the notch's display | TLA-023 lines | Linux, Windows |
| Every row of the TLA-024 tables and refusals at 27 October 2026 13:05 UTC; Europe/Zurich clock changes; Enter on `laundry`; passed time reason | TLA-024 lines | no |
| Sort order; "when" table; four other languages | TLA-025 lines | no |
| Due an hour ago at start; three due while off; fullscreen; crash between alarm and answer; +10 min and OK | TLA-026 lines | no |
| Idle: 13 h and 3 items, 5 h, overdue, neither | TLA-027 lines | no |
| 30 + 2; duplicate; `a.txt` and `A.txt` on Linux; `C:\A.TXT` on Windows | TLA-028 lines | no (path rule per system) |
| 10 items show 8 and "+2"; deleted file at start; unplugged USB (answered at once and after a time-out); `Photos`, `D:\` | TLA-029 lines | USB case on both |
| `setup.exe` shows in folder; `report.pdf` opens | TLA-030 lines | both |
| Chip into a folder; Escape keeps the chip (both systems); unplugged item stays; `a.txt` leaves `A.txt` | TLA-031 lines | both for the drop |
| Note cards for four lines, a blank line, only blanks; no reminder; overdue first | TLA-032 lines | no |
| Linux without sound theme but with `aplay` plays three beeps (test of `media.md`) | TLA-033 line | Linux |
| "today at …" in list, live line and card | TLA-034 line (not built) | no |
| Holm's 2FA code pastes and is not listed | TLA-035 line | both |
| A text with an invite code and a 2FA link gives only the invite and is in the history; a marked password gives nothing and is wiped | cross-area line | no |
| At rest with no timer and no reminder: one wake-up a minute from this area | architecture 3.5 | measurement job of `ci.md` |

## Not in this document

- Card order, slots, closing rules and the line beside a busy card: `notch-cards.md` (OVL-007, OVL-022, OVL-024).
- Keyboard holding and giving back: `overlay-window.md` (OVL-033). Section and tool order on the Start page: `hub.md`.
- Checks 3, 4 and 5 of C1: `friends.md`, `transfer.md`, `tools-outside.md`. The authenticator: `tools-outside.md` (TLB-017).
- The music bar's controls: `media.md` (MED-012). Winter dress of timer and clock: `winter-and-verity.md`.
- Achievements and their counters: `hub.md` (HUB-024). Sending the timer as activity: `friends.md` (FRD-014).
- Saving, the private temp folder, `holm3.json`, the dangerous-file check and error codes: `storage.md`.
- Which settings are synced and take effect at once: `account-sync.md` (ACC-012).
- The drop view, its refusals and texts: `transfer.md`. The tool bar, pages, large clock and card queue: `notch-cards.md`.
- System calls for clipboard, capture, drag and drop, sound and opening files: `platform-windows.md`, `platform-linux.md`.
- Left open: conflicts 1 to 4 above; the reference vectors of the calculator display until `ci.md` has recorded them; the
  decision TLA-004 (timer survives, planner's default taken). TLA-034 is not built.
