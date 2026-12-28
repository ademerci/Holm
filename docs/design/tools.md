# Tools

One draft, Phase 2 step 6. Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md`, the chapter
`docs/features/tools-a.md` (TLA) and HUB-023 in `docs/features/hub.md`. It leans on `events-and-effects.md` (message types,
scheduler, operations), `storage.md` (saving, `holm3.json`, the dangerous-file check S11, error codes S10), `formats-files.md`
(members of `settings.json`) and `overlay-window.md` (keyboard, windows). It repeats none of them.

**Conflicts for the planner**

1. **Timer and the clock.** TLA-005 says the time left is worked out "from the moment the timer ends", so sleep never slows
   it. TLA-004 keeps a running timer over a restart in `holm3.json` as `EndsAt`, a wall time (`storage.md`, table of
   `holm3.json`). Between two starts only the wall clock exists, so a clock change while Holm is off moves the end. While Holm
   runs, this draft counts with the monotonic clock (`Mono`, rule C.8 of `events-and-effects.md` makes sleep count), so a
   clock change while Holm runs does not move it. Planner: confirm, or count in wall time throughout.
2. **Where the clipboard order lives.** Architecture 2.4 puts "the order of clipboard checks" in `holm-core`
   (`core::clipboard`), and the chapter's cross-area table lists checks of four areas. This document owns checks 1, 2 and 6
   (password, history, wipe) and writes the whole order down once, in *Steps* C1, because no other document owns the table.
   `transfer.md`, `friends.md` and `tools-outside.md` own what checks 3, 4 and 5 do. If the planner wants the table in another
   document, C1 moves as a whole.
3. **Grapheme or code point.** TLA-003 and TLA-019 forbid "split characters such as an emoji". An emoji can be several code
   points (a family, a flag). This draft cuts at the last boundary of a user-perceived character (extended grapheme cluster),
   which needs a segmentation crate in `holm-tools`; `crates.md` lists none yet. The cheaper reading, cutting only between
   whole code points, passes every acceptance line of the chapter but can still split a family emoji.
4. **Cards.** Timer done and reminder cards are cards in the sense of OVL-022 and OVL-024. `notch-cards.md` is not written.
   This document states what the tools ask for (a card that waits while the notch is hidden, a line of 8 s or 10 s when the
   card cannot show) and assumes `notch-cards.md` gives the answer events named in *Inputs and outputs*.
5. **Platform events not named yet.** The clipboard, screen capture and sound events and effects below are proposals of this
   document. `platform-windows.md` and `platform-linux.md` must use these names or the planner renames them here.

## Purpose

The tools are the small local helpers of the open notch: a note, reminders, one timer, a clock, a calculator, the clipboard
history with the password wipe, the colour picker and the shelf, with two "today" cards on home. The user gets them without
any network, without anything leaving the computer, and with the same look, texts and operation as 2.10.1. Where 2.10.1 lost
a reminder, a timer or a copy, the new Holm keeps it.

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

All state below lives in the core, area `Tools`, on the main thread. The rules (parsers, formatters, the keypad machine) are
pure functions in `holm-tools`, one module per tool; a module uses no other tool (architecture 2.4).

| What | Type | On disk | Lost at the end |
| --- | --- | --- | --- |
| Tool switches and tool order: `Notes`, `Reminders`, `Calculator`, `ColorPicker`, `ClipboardHistory`, `ClearPasswords`, `CalculatorKeypad`, `CalculatorScientific`, `HomeTools`, `HomeHiddenTools` | settings | `settings.json`, synced (ACC-012) | no |
| Clock look: `ClockShowSeconds`, `ClockShowDate`, `ClockShowMedia`, `ClockStyle`, `ClockColor` | settings | `settings.json`, synced | no |
| Open page: `Home` or one tool name | `ToolPage` | no | yes; closing the notch resets to `Home` |
| Note text | `String`, at most 4000 UTF-16 code units | `NoteText` in `settings.json`, never synced | no |
| Note dirty flag and last saved text | `bool`, `String` | no | yes |
| Timer | `TimerState` (timer state table) | `Timer` in `holm3.json` | no (TLA-004 default: it survives) |
| Reminders | list of `Reminder { id: [u8;16], text, due: Wall }` sorted by `due`, then `id` | `ReminderList` in `settings.json` (item layout in `formats-files.md`), never synced | no |
| Reminders that rang in this run and are not answered | set of ids | no | yes: they ring again at the next start (TLA-026) |
| Waiting reminder and timer cards | queue of `ToolCard` | no | yes; reminders are safe on disk, the timer done card is not repeated |
| Large clock: open, pinned, customizing | three `bool` | no | yes; the pin ends with the view |
| Calculator text and keypad machine | `String`, `Keypad` | no | yes |
| Clipboard history | at most 20 `ClipEntry` (text, or picture file name, size and 72 px thumbnail), newest first | picture files only, in the private temp folder of `storage.md` (SET-020) | yes; the folder is emptied at start and end |
| Last seen clipboard sequence, own-copy marker, pending read | numbers | no | yes |
| Password wipe | `Wipe` (wipe state table) | no | yes; a wait at the end wipes first (C3) |
| Last picked colour and whether it was copied | `Option<(Rgb, bool)>` | no | yes (TLA-021) |
| Picker | `Picker` (picker state table) | no | yes |
| Shelf | list of paths, oldest first, at most 30 | `Shelf` in `settings.json`, never synced | no |
| Reminder field text | `String` | no | yes |

Counters for achievements (`notes`, `timers`, `reminders`, `colors`) are not kept here: the tools send the fact
`Counted(name, n)` to the area `Hub`, which owns HUB-024.

## Inputs and outputs

Types are those of `events-and-effects.md`. Names marked (P) are proposals for the platform documents (conflict 5).

**Events in**

| Event | From | Meaning |
| --- | --- | --- |
| `System::Started` | program | load note, reminders, shelf from settings and the timer from `holm3.json`; ring overdue reminders |
| `System::Resumed`, `System::ClockChanged` | backend | re-check reminders and the timer; the clock minute is armed again |
| `System::Ending` | program | save the note, wipe a waiting password, write the timer, empty the picture folder |
| `Timer(Tools(k))` | scheduler | keys in *Limits* |
| `Data::SettingsChanged(set)` | `storage.md` / account sync | switches, clock look, `Reminders` changed (TLA-001 page closes, TLA-011 large clock follows, ACC-012 checks due reminders) |
| `Platform::ClipboardChanged { seq }` (P) | `Clipboard` | the clipboard changed; `seq` grows with each change |
| `Platform::ClipboardFormats(OpId, Vec<FormatName>, can_include: Option<[u8]>)` (P) | `Clipboard` | names of the formats and the raw value of `CanIncludeInClipboardHistory` |
| `Platform::ClipboardRead(OpId, Text(String) or Picture(handle, w, h) or Nothing or Busy)` (P) | `Clipboard` | content of ordinary data |
| `Platform::ClipboardWritten(OpId, Ok(seq) or Busy)` (P) | `Clipboard` | answer to a write or a clear |
| `Platform::ScreenGrabbed(OpId, Ok(handle, Rect, scale) or Err(reason))` (P) | `Capture` | one still picture of one display |
| `Job::PictureSaved(OpId, Ok(file) or Err)` | job | PNG written, thumbnail made |
| `Platform::DropOffered { paths, from_holm }`, `Platform::DropDone { taken: Vec<path>, accepted: bool }` | `DragDrop` | files dropped on the notch; a drag out ended |
| `Platform::PathExists(OpId, Vec<(path, Present or Missing or Unreachable)>)` (P) | `Drives` | which paths exist; `Unreachable` means its drive or share is not connected |
| `Overlay::CardShown(card)`, `Overlay::CardClosed(card, Answered(a) or TimedOut or ClickedAway or Replaced)`, `Overlay::NotchVisible(bool)` | `notch-cards.md` (conflict 4) | what happened to a tool card |
| Intents `Tools::Open(tool)`, `Tools::NoteEdited(text)`, `Tools::TimerStart(min)`, `Tools::TimerPause`, `Tools::TimerResume`, `Tools::TimerAdd(min)`, `Tools::TimerStop`, `Tools::CardAnswer(card, answer)`, `Tools::ClockOpen`, `Tools::ClockBack`, `Tools::ClockPin(bool)`, `Tools::ClockCustomize(change)`, `Tools::CalcText(text)`, `Tools::CalcCopy`, `Tools::KeypadKey(key)`, `Tools::ClipCopyAgain(i)`, `Tools::ClipRemove(i)`, `Tools::ClipClear`, `Tools::PickStart(from_hub)`, `Tools::PickMove(dx, dy)`, `Tools::PickAt(x, y)`, `Tools::PickDone`, `Tools::PickCancel`, `Tools::ReminderText(text)`, `Tools::ReminderAdd`, `Tools::ReminderRemove(id)`, `Tools::ShelfOpen(i)`, `Tools::ShelfDragOut(which)`, `Tools::ShelfClear` | UI | what the user did |

**Effects out**

| Effect | Target | Meaning |
| --- | --- | --- |
| `Save(Settings)`, `Save(Holm3)` | `Disk` | through `storage.md` S4, S5 |
| `Platform::ReadClipboardFormats(OpId)`, `Platform::ReadClipboard(OpId, TextOrPicture)` (P) | `Platform` | look at names first, then read |
| `Platform::WriteClipboard(OpId, content, marks: Private or None)` (P) | `Platform` | own copies; `Private` adds the marks of C1 |
| `Platform::ClearClipboard(OpId, if_seq)` (P) | `Platform` | clear only if the sequence is still `if_seq` |
| `Platform::WatchClipboard(bool)` | `Platform` | the topic of `WantedEvents` (architecture 6.1) |
| `Platform::GrabScreen(OpId, ScreenId)` (P) | `Platform` | TLA-023 |
| `Ui::OpenPicker(handle, Rect)`, `Ui::ClosePicker` | `Ui` | the picker window (a Holm window of `overlay-window.md`) |
| `Platform::HideHub(bool)` | `Platform` | HUB-023 |
| `Job::SavePicture(OpId, handle)`, `Job::DeleteFiles(list)` | `Job` | clipboard pictures in the private temp folder |
| `Sound::Alarm` | `Sound` | TLA-033 |
| `Platform::Open(path)`, `Platform::ShowInFolder(path)`, `Platform::CheckPaths(OpId, paths)` (P), `Platform::StartDrag(paths)` | `Platform` | shelf |
| `Overlay::ShowCard(ToolCard)`, `Overlay::ShowLine(text, secs)`, `Overlay::Toast(text)`, `Overlay::CloseNotch` | core | to `notch-cards.md` |
| Facts `Counted(name, n)`, `TimerActivity(Option<rest>)`, `ClipboardCopy(seq, text)` | core | to `Hub`, `Friends` (FRD-014), and checks 3 and 4 of C1 |

## Steps

### A. Tool bar, keyboard, note

**A1. Tool bar (TLA-001).**
1. The visible tools are `HomeTools` minus `HomeHiddenTools`, cleaned: unknown names dropped, missing ones inserted after their
   predecessor in the usual order `notes, reminders, calculator, search, chats, totp, clipboard, mixer, ai, color, beam,
   settings`. A tool shows if its switch is on and it is not hidden. Switches of other areas come from their documents.
2. `Tools::Open(t)`: if `t` is the open page, go `Home`. `chats` and `settings` close the notch and open the Holm window;
   `color` starts the picker (F1); any other tool opens its page in place of home; the battery and volume section stays.
3. A page open forces the bar visible even when its section is hidden.
4. On `SettingsChanged`: if the open tool's button is no longer visible, go `Home`, except the AI page while AI usage is on.
5. Closing the notch sets `Home`.
6. Showing a switched-off tool on the Start page sets its switch on for Notes, Reminders, Calculator and Color; for Clipboard
   it only shows the hint to enable recording under *Calls and privacy*. A `false` from an old file or a sync is respected.
   A hidden tool keeps working.
7. Layout: more than 9 buttons take the tighter margins; icons shrink when room is short; never under the small clock or the
   weather; no visible button hides the bar (layout numbers in `widgets-and-text.md`).

**A2. Keyboard (TLA-002).** Opening Notes, Reminders, Search or the typed calculator by a click sends
`Notch::FieldFocused { by_user: false }`; typing or clicking the field sends `by_user: true`. The keypad has no field.
`overlay-window.md` step 8 decides holding, giving back and Escape. When typing ends, the note is saved at once (A3 step 3).

**A3. Note (TLA-003).**
1. `NoteEdited(text)`: cut to 4000 UTF-16 code units at the last whole character (conflict 3). Mark dirty, arm
   `Tools(NoteSave)` 800 ms from now (re-armed by every edit).
2. On `Tools(NoteSave)`: if the text differs from the last saved text, set `NoteText` and send `Save(Settings)`.
3. On end of typing, on the notch closing and on `Ending`: disarm and do step 2 at once.
4. If the saved text is not blank and the `notes` counter is 0, send `Counted("notes", 1)`.
5. The note never enters a log, a sync or a message. Placeholder and field size (96 to 170 px, then scrolling) are the
   chapter's.

### B. Timer

**B1. Start (TLA-004).** `TimerStart(min)` is accepted only for 1, 5, 10, 15, 25, 30, 45 or 60 and only in `None`. It sets
`Running { length, ends: now.mono + length }`, writes `Timer` to `holm3.json` with `EndsAt = now.wall + length`, `Rest = null`,
and arms `Tools(TimerEnd)` at `ends` with tolerance 0. A length of zero or less never enters.

**At start of Holm:** a stored `Timer` with `EndsAt` gives `rest = EndsAt − now.wall`; `rest > 0` gives `Running`, else it
goes off at once (B4). A stored `Rest` gives `Paused` with that rest. A `Timer` dropped because an old Holm wrote last
(`storage.md`, `holm3.json`) is gone, as in 2.10.1.

**B2. Display (TLA-005).** Time left = `max(0, ends − now.mono)`, shown `m:ss` below one hour, `h:mm:ss` from one hour on,
seconds rounded up (0:00 only at the very end). While running, arm `Tools(TimerSecond)` 15 ms after the next change of the
shown second; nothing is armed while paused. Length in words, rounded to whole minutes: "1 minute", "N minutes", "1 hour",
"N hours", "H h M min". Closed notch: view 170 × 30, timer icon #FF9F0A (candle in December, DSN-029); while music plays the
time replaces the equalizer. Open notch: activity row with time left, the length or "Paused", pause and stop; a paused time
at 50 % opacity. Rank among views: `notch-cards.md` (OVL-007).

**B3. Pause, more time, stop (TLA-006).** Pause: `Paused { rest = ends − now.mono, length }`, disarm, save `Rest`. Resume:
`Running { ends = now.mono + rest }`, save `EndsAt`. A second pause or resume does nothing. `+N`: length += N; running:
`ends += N`; paused: `rest += N`; after the end (card showing, state `None`): a new timer of N counting from now. Stop:
`None`, disarm, save `Timer = null`. The right-click menu reads "Timer · m:ss" with Pause or Resume, "+1 minute",
"+5 minutes" and Stop while a timer exists; its content is built before it shows (OVL-037).

**B4. Done (TLA-007, TLA-033).** On `Tools(TimerEnd)`, or at start, or after `Resumed` with the end passed:
1. State `None`, save `Timer = null`, send `Sound::Alarm` once, `Counted("timers", 1)`.
2. Ask for the card "Timer done", "<length> is up" when the length text starts with "1 ", else "<length> are up", buttons
   "+5 min" (a new 5-minute timer) and "OK". Auto-hide 30 s, restarted in full while the mouse is on it; a click elsewhere
   closes it; the card closes the open notch.
3. If the notch is hidden, the card waits and its 30 s count from when it shows. If a transfer card or a card waiting for an
   answer shows, the line "Timer done · <length>" shows for 8 s; if even the line cannot show (notch hidden or open), the
   card waits in the queue instead. Quiet hours and mute do not stop it.

**B5. Activity (TLA-008).** While `Running`, send fact `TimerActivity(Some(rest))` on each change of the minute and of the
state; `Paused` and `None` send `TimerActivity(None)`. `friends.md` decides rank and wording ("On a timer", "4:59 left").

**Timer state table**

| State \ Event | `TimerStart` | `TimerPause` | `TimerResume` | `TimerAdd(n)` | `TimerStop` | `TimerEnd` / end passed | `Ending` | Start of Holm |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `None` | Running, save | nothing | nothing | after a done card: Running with n, save; else nothing | nothing | cannot happen | nothing | from `holm3.json` (B1) |
| `Running` | ignored (menu shows controls) | Paused, save | nothing | ends += n, length += n, save | None, save | B4, None | `EndsAt` already saved | cannot happen |
| `Paused` | ignored | nothing | Running, save | rest += n, length += n, save | None, save | cannot happen (disarmed) | `Rest` already saved | cannot happen |

### C. Clipboard

**C1. One notice, one order (TLA-017; conflict 2).** Holm watches the clipboard while any of `ClipboardHistory`,
`ClearPasswords`, `Beam`, `Screenshots`, `Totp` is on: `WatchClipboard(true)` when the first goes on, `false` when the last
goes off, at once, never twice (TLA-016, TLA-020). On `ClipboardChanged { seq }`:

| After | Check | Runs if | Owner |
| --- | --- | --- | --- |
| 0 | Snip wait of 1500 ms if a snipping tool owns the clipboard (Windows) | `Screenshots` | `tools-outside.md` (TLB-009) |
| 120 ms | 1. Password | `ClearPasswords` | this document, C3 |
| 120 ms | 2. History | `ClipboardHistory` | this document, C2 |
| 150 ms | 3. Holm codes: invite, then long friend code, then Beam code; the first kind found ends the search | `Beam` | `friends.md`, `transfer.md` |
| 180 ms | 4. 2FA key | `Totp` | `tools-outside.md` (TLB-019) |
| 1500 ms | 5. Snip picture | the snip wait runs | `tools-outside.md` |
| 30 s | 6. Wipe | check 1 started it | this document, C3 |

1. One key `Tools(ClipRead)` is armed at the first change only (120 ms from it); further changes within the 120 ms do not
   re-arm it, they merge into one (TLA-016).
2. When it fires, send `ReadClipboardFormats`. The marks, compared exactly, letter case included:
   **Private** if `ExcludeClipboardContentFromMonitorProcessing` or `x-kde-passwordManagerHint` is present (the KDE hint counts
   by being there); else **Skip** if `Clipboard Viewer Ignore` is present or `CanIncludeInClipboardHistory` is present and its
   first 4 bytes, little-endian, are 0, or it is shorter than 4 bytes or unreadable; else **Ordinary**. Private wins.
3. Check 1 runs on the marks. Checks 2 to 4 run only on Ordinary and read the content once with `ReadClipboard`; the text goes
   to checks 3 and 4 as fact `ClipboardCopy(seq, text)` with their own delays.
4. Checks 3 and 4 offer nothing while a card shows, Holm is busy or the notch is hidden; such an offer is dropped. One copy
   gives at most one offer; Holm codes win.
5. A log line holds only the kind of an error, never content.

**C2. Recording (TLA-016).** For Ordinary content with `ClipboardHistory` on:
1. Text wins over a picture; files are not recorded. Blank text, text over 200 000 UTF-16 code units and pictures over
   40 000 000 pixels are left out.
2. If the read sequence is the own-copy marker of C4, skip only the history for it; clear the marker at the next change
   whatever it is, so the next real copy is always recorded.
3. Same content (text equal character by character; picture equal in size and pixels) moves to the top. Else insert at the
   top; above 20 the oldest goes and its file is deleted.
4. A picture becomes an entry at once with its size; `SavePicture` writes the PNG and makes the 72 px thumbnail. The answer is
   matched by `OpId`; if the entry is gone or the history is off by then, the file is deleted. A second copy of the same
   picture while saving keeps the one entry and its pending thumbnail.
5. If the backend reports the capability `Clipboard` as `Missing`, the page says that copies cannot be noticed.

**C3. Password wipe (TLA-018).** Check 1: Private starts or restarts the wait: arm `Tools(Wipe)` 30 s ahead and remember
`seq`. Any other content, Skip included, cancels a waiting wipe. When it fires: send `ClearClipboard(if_seq = seq)`. On `Busy`
try again after 30 ms, at most 3 tries in all; stop at once if a newer `seq` arrived. Success shows "Password cleared from the
clipboard"; three failures tell the user the password is still there. Switching `ClearPasswords` off cancels. On `Ending`
with a waiting wipe, clear first (the end waits for the answer within the 10 s of OVL-052). Holm never reads the password.

**Wipe state table**

| State \ Event | Private copy | Other copy | `Tools(Wipe)` | `ClipboardWritten` ok | `Busy` | Switch off | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `Idle` | Waiting(seq) | nothing | cannot happen | nothing | nothing | nothing | nothing |
| `Waiting(seq)` | Waiting(new seq) | Idle | Clearing(seq, 1) | cannot happen | cannot happen | Idle | Clearing, then end |
| `Clearing(seq, n)` | Waiting(new seq) | Idle | cannot happen | Idle, "Password cleared from the clipboard" | n < 3: retry in 30 ms; else Idle and the failure text | Idle | wait for the answer |

**C4. Page (TLA-019).** Rows: text preview of 90 characters (each run of white space, line breaks and control characters is
one space, trimmed, cut at a whole character, "…" without a space) or a thumbnail 28 px high, at most 64 px wide, with
"Picture · W × H"; age "now", "N min", "N h", "N d", cut not rounded, fixed while the page is open. Click: `WriteClipboard`;
on success set the own-copy marker to the returned `seq`, move the entry to the top and say "Copied – paste it with Ctrl+V";
a missing picture file or `Busy` says "Clipboard busy, try again". Only plain text and pictures are written. Remove deletes
the entry and its file; Clear empties the list and the files. Empty list: "Copy a text or a picture: the last 20 show up
here." followed by the sentence that passwords marked by a password manager are left out. The list is at most 236 px high.

**C5. Lifetime (TLA-020).** Texts only in memory. The picture folder is the private temp folder of `storage.md` (SET-020),
readable only by this user; links in it are skipped, never followed; it is emptied at start and at `Ending`. Switching
`ClipboardHistory` off clears list and files at once and stops recording, not watching (C1). Clipboard content never enters
`settings.json`.

**C6. Holm's own 2FA codes (TLA-035).** When the authenticator (`tools-outside.md`) copies a code, it uses
`WriteClipboard(.., Private)`. So C1 reads nothing, the history lists nothing, and C3 wipes it after 30 s. Whether this is
built is decided with TLB-017; without that decision the code is written with `None`, as in 2.10.1.

### D. Clocks

**D1. Small clocks (TLA-009).** `Tools(ClockMinute)` is armed at the next whole wall minute + 50 ms, tolerance 0, and again
after `Resumed` and `ClockChanged`. Time `HH:mm`, 24 hours, separator always `:`. Date patterns by language: German and Swiss
German `dddd, d. MMMM`; Spanish `dddd, d 'de' MMMM`; Italian and French `dddd d MMMM`; others `dddd, MMMM d`. Short date
beside the player: `ddd, d. MMM`; `ddd, d MMM`; `ddd d MMM`; `ddd, MMM d`. Names in Holm's language (`widgets-and-text.md`).

**D2. Large clock (TLA-010).** Only the left button on a clock (also the small one, tooltip "Large clock") opens it; any
other button opens only the menu. A left click on the digits ("Back to notch") goes back, except while pinned or customizing.
The pin ("Pin clock open" / "Unpin clock") tells `notch-cards.md` to keep the notch open when the pointer leaves or a click
lands elsewhere; it is not saved and ends with the view. Unpinning with the pointer outside starts the 300 ms closing delay.
The shortcut closes a pinned clock. While open, `Tools(ClockSecond)` is armed each second if seconds are shown.

**D3. Look (TLA-011).** Each change in the customize panel sets its member and saves at once. `ClockStyle` read ignoring case:
`light`, `bold`, `mono`, else light; the button cycles light → bold → mono → light. `ClockColor` read ignoring case and
outer blanks: `white` (design ink), `sky` (cover accent, else sky colour, else ink; dot #5E9EFF), `amber` #FF9F0A, `cyan`
#64D2FF, `green` #30D158, `rose` #FF375F; unknown is white. `SettingsChanged` updates an open clock and its buttons at once.

**D4. Music bar (TLA-012).** Shown when `ClockShowMedia` and `MediaControls` are on. Its content and buttons are those of
MED-012; `media.md` owns them. No player: "Not playing" / "No active media", buttons disabled.

### E. Calculator

**E1. Typed (TLA-013).** `CalcText(text)` evaluates on every change with the three steps of TLA-013 (cleaning, the grammar
table, the percent rule, display with at most 12 significant digits). The evaluator is a pure function
`calc(text) -> Option<f64>` with no other effect; typed text is never run as code. Refusals: those listed in the chapter,
with the input over 300 characters refused before reading, and a factorial over 170, negative or not whole refused before
counting. Display: "= <value>", "…" when there is no result, nothing for an empty field. `CalcCopy` writes the value without
"= " and says "<value> copied", or "Clipboard busy, try again". The switch points between plain digits and exponent come
from the reference vectors of `ci.md`, not from this text.

**E2. Keypad (TLA-014).** A pure state machine `Keypad { shown: f64, typed: Option<String>, counts: bool, waiting: Vec<Token>,
last: Option<(Op, f64)>, error: bool, lit: Option<Op> }`, one transition per key, exactly the table of TLA-014. The sum keeps
exact `f64` values, never the shown digits. Ranks: `xʸ` above `×` `÷` above `+` `−`. "Error" accepts only a digit, `.` or C.
The shown number uses the typographic minus; a copy uses `-`. A click on the number writes it to the clipboard.

**E3. Scientific keys (TLA-015).** Typed sum: each key inserts its text at the caret as listed in TLA-015. Keypad: a function
applies to the shown number and its result counts; π and e replace the shown number; `(` after a counted number inside a
sum, or after a typed number, means `× (`; `)` closes and shows the bracket's value, nothing without an open bracket.
Radians.

### F. Colour picker

**F1. Start (TLA-021).** `PickStart(from_hub)` in `Idle` only (a second start does nothing): close the notch (or
`HideHub(true)` for HUB-023), arm `Tools(PickDelay)` 250 ms, state `Waiting`.

**F2. Capture (TLA-023).** On `PickDelay`: `GrabScreen(screen of the notch)`, state `Capturing`. The backend returns one still
picture of that display in real pixels, cut from a whole-desktop picture when needed, and refuses rather than return the
wrong area. Linux limits for a picture delivered as a file (32 MiB, 16384 px a side, 64 Mi pixels) and the order and times of
helpers are `platform-linux.md`'s (LNX-027). The picture is never saved; a temporary file is deleted after reading. Error:
"Can't pick colors right now", state `Idle`, hub shown again.

**F3. Overlay (TLA-022).** `OpenPicker(handle, display rect)`: the picture lies exactly over the display at its scale. Start
at the centre. Magnifier 11 × 11 pixels at 10 times, middle framed, swatch and hex. Magnifier box of width `w` and height `h`
at pointer `(px, py)` on a display `[L, R) × [T, B)`: `x = px + 24`, and if `x + w > R` then `x = px − 24 − w`; the same for
`y` with `T`, `B`, `h`. Arrows move 1 pixel, with Shift 10, clamped to the picture; pixels outside show black. Left click or
Enter picks; Escape, right click or losing the keyboard cancels.

**F4. Result (TLA-021, HUB-023).** A pick formats `#RRGGBB` in capital hex and sends `WriteClipboard`. On `Ok`: the notch shows
the code for 4 s with a dot of that colour and "copied"; the hub page shows the 56 px swatch, the code and "Copied to the
clipboard". On `Busy`: the code with "(clipboard busy)" and no "copied", and the hub page says the same. In both cases
`Counted("colors", 1)`, the last colour is kept for this run, the hub comes back. Cancel changes nothing and brings the hub
back. Before the first pick the page shows "–", "The hex code goes on the clipboard." and the button "Pick a color", with
"Pick a color from the screen (Esc cancels)" below.

**Picker state table**

| State \ Event | `PickStart` | `PickDelay` | `ScreenGrabbed` ok | `ScreenGrabbed` err | Pick | Cancel | `ClipboardWritten` | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Idle` | Waiting | cannot happen | dropped (late) | dropped | cannot happen | nothing | nothing | nothing |
| `Waiting` | nothing | Capturing | cannot happen | cannot happen | cannot happen | Idle, hub back | cannot happen | Idle |
| `Capturing(op)` | nothing | cannot happen | Picking | Idle, error text, hub back | cannot happen | `Cancel(op)`, Idle, hub back | cannot happen | `Cancel(op)` |
| `Picking` | nothing | cannot happen | cannot happen | cannot happen | Writing, `ClosePicker` | Idle, `ClosePicker`, hub back | cannot happen | `ClosePicker` |
| `Writing(op)` | nothing | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | Idle, result of F4 | the write finishes |

### G. Reminders

**G1. Entry (TLA-024).** `ReminderText(text)` runs the pure parser `parse(text, now: Wall, zone) -> Parsed` on each change and
shows the live line; `ReminderAdd` adds on `Ok` and empties the field, else keeps the text and shows the reason. The parser
follows the grammar, the rule "which time counts", clock times, relative times, clock changes and text cleaning of TLA-024
exactly. `Parsed` is one of `Empty`, `Ok { due, text }`, `NoTime`, `Passed`, `NoSuchTime` (hour, minute, am/pm, other
script), `TooFar` (over 7 days, or a sum of 0), `Skipped` (the clock change skips it). Each has its own text (TLA-024 fix);
`NoTime` on Enter shows "Couldn’t find a time – try “20 min laundry” or “14:30 dentist”". The time zone comes from
`Locale`; relative times add elapsed seconds to `now.wall`. The fallback text "Reminder" is translated. A new id is 16 bytes
from `Seed`, written as 32 lower-case hex.

**G2. List (TLA-025).** Sorted by due time, then id. "When": below 60 min, "in N min" with N rounded up, at least 1; else
"today at HH:mm", "tomorrow at HH:mm", or short weekday "at HH:mm" (seven days ahead: today's weekday name); overdue: "today
at HH:mm" or, from an earlier day, the short weekday with the time. All six languages have these texts. Two clicks on remove
within 400 ms remove one. No limit on the number; scrolls from 168 px. No editing.

**G3. Ringing (TLA-026, TLA-033).** Reminders are due when `due <= now.wall`.
1. Arm `Tools(ReminderDue)` as a `Wall` entry at the earliest due time of a reminder not yet rung in this run, tolerance 0,
   and `Tools(ReminderCheck)` every 15 minutes while the list is not empty. `Started`, `Resumed`, `ClockChanged`, a change of
   the list and `SettingsChanged` of `Reminders` check at once.
2. With `Reminders` off nothing rings; reminders stay. When it goes on, the check runs at once.
3. A check collects every due reminder not rung in this run. If there is one: `Sound::Alarm` once,
   `Counted("reminders", n)`, mark them rung, put one card per reminder in the queue, earliest first. Nothing is deleted.
4. Card: the text, "Reminder · HH:mm", "+10 min" and "OK"; auto-hide 60 s, restarted in full while the mouse is on it. The
   cards show one after the other.
5. Answers: "OK" removes the reminder and saves; "+10 min" removes it and adds a new one with the same text due 10 minutes
   from now, saved in the same write; remove in the list ends it too and drops its waiting card.
6. Closed without an answer (timed out, clicked away, replaced by another card): the reminder stays in the list as overdue;
   it does not sound again in this run.
7. Notch hidden: the sound plays at due time; the card waits until the notch is visible. A transfer, an update or a card
   waiting for an answer: the line with the text shows for 10 s and the card follows when the other card is gone.
8. Quiet hours and mute do not stop reminders. A crash between the sound and the answer loses nothing: the reminder is still
   in `ReminderList` and rings at the next start.

**Reminder state table** (one reminder)

| State \ Event | Due time passes / check | Card shown | OK | +10 min | Card closed without answer | Remove | `Reminders` off | Start of Holm |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Waiting` | `Reminders` on: sound, Queued; off: nothing | cannot happen | cannot happen | cannot happen | cannot happen | gone, save | stays | stays Waiting, or Queued if due |
| `Queued` (rung, card waits) | nothing | Showing | cannot happen | cannot happen | cannot happen | gone, card dropped, save | stays Queued | cannot happen (memory only) |
| `Showing` | nothing | nothing | gone, save | gone and a new Waiting one, save | Overdue | gone, card closed, save | stays Showing | cannot happen |
| `Overdue` (rung, unanswered) | nothing | cannot happen | cannot happen | cannot happen | cannot happen | gone, save | stays | Queued (rings again) |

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

**I1. Put on (TLA-028).** `DropOffered { paths, from_holm }` with the target "Shelf", the screenshot card's "Shelf" button, or
a click on the target after picking files:
1. Refused while a transfer runs, while the notch is hidden for a fullscreen app, while the phone page shows, and for drags
   from the shelf itself. Text, links and browser pictures: "A text can't go on the shelf".
2. Send `CheckPaths`; blank and `Missing` paths are skipped. Paths equal to one already there (Windows ignoring case, Linux
   exactly) are skipped.
3. Append the rest; above 30 the oldest leave. Save.
4. Message, in this order: nothing added because all were missing or blank says so; nothing added because all were already
   there says "Already on the shelf"; else "On the shelf" or "N items on the shelf", with a note when old items left; the
   right side shows the total ("1 item", "N items").
5. With Beam off the shelf is the only target; a drop beside it says "Drop it on “Shelf” to keep it here". The drop view
   closes 250 ms after the drag left, or 3 s without a sign of it (`Tools(DropGone)`).

**I2. Row (TLA-029).** "Shelf · N items" ("1 item"), the 8 newest as chips with icon and name (last part split at `\` and
`/`; a drive shows as `D:\`), then "+N". The cross clears with the tooltip "Clear the shelf (the files stay where they are)".
Hidden while empty or a tool page is open. At start, `CheckPaths` forgets `Missing` items and keeps `Unreachable` ones.
Clipboard screenshots on the shelf are not deleted after two days (`storage.md`, SET-020).

**I3. Open (TLA-030).** `ShelfOpen(i)`: refuse network paths (`\\` start), links and paths over 4096 characters with "Can't
open" and the name. A dangerous file by `storage.md` S11 gets `ShowInFolder`; else `Open`. The notch closes; the item stays.
Tooltip: the full path and the hint line of TLA-030, copied from the chapter.

**I4. Drag off (TLA-031).** A chip drags one item after 4 px of movement; the title drags all at once on press. Before the
drag, `CheckPaths` removes `Missing` items and leaves out `Unreachable` ones (they stay). `DropDone { accepted: true }` removes
exactly the dragged paths (equality as in I1); a cancelled drag keeps them, except paths that no longer exist afterwards. The
notch ignores its own drag.

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| A3 | the disk write fails | `storage.md` message (SET-023 code `HM-F01`) | the note in memory | next save, `WorkerBack(Disk)` |
| A3 | `settings.json` could not be read at start | `storage.md` SET-002 text; note, reminders and shelf are not shown as empty and nothing is saved | the file as it is | `storage.md` |
| B1 | `holm3.json` missing or `Timer` of a wrong type | nothing; no timer | everything else | never |
| B4 | no alarm file | a simpler sound; with no sound at all, the card alone | the card | never |
| B4, G3 | notch hidden or another card waits | the line, or the card later | the card in the queue; the reminder on disk | when the notch shows |
| C1 | the system offers no clipboard watch | the clipboard page says copies cannot be noticed | nothing | when the capability changes |
| C1 | format names cannot be read | nothing; the copy counts as not readable and is left out | history as it was | next change |
| C2 | the picture cannot be saved (disk full) | the entry without thumbnail is removed | other entries | next copy |
| C3 | clipboard busy three times | text that the password is still on the clipboard | nothing | never by itself |
| C4, E1, E2 | clipboard busy when writing | "Clipboard busy, try again" | the entry | by the user |
| F2 | screen not readable, wrong area, helper timeout | "Can't pick colors right now" | nothing | by the user |
| F4 | clipboard busy | code with "(clipboard busy)", hub page the same | the colour for this run | by the user |
| G1 | no time, passed, no such time, too far, skipped | the reason in the live line | the typed text | by the user |
| G3 | crash after the alarm, before the answer | the reminder rings at the next start | the reminder in `ReminderList` | next start |
| I1 | paths missing, duplicates, more than 30 | the true message of I1 step 4 | the shelf | by the user |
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
| Calculator input | 300 characters; 12 significant digits; factorial up to 170; 12 keypad digits | TLA-013, TLA-014 |
| Clipboard history | 20 entries; text 200 000 UTF-16 code units; picture 40 000 000 pixels; thumbnail 72 px, row 28 × 64 px; preview 90 characters; list 236 px | TLA-016, TLA-019, TLA-020 |
| Clipboard read delay | 120 ms; checks 3 and 4 at 150 and 180 ms | TLA-016, cross-area table |
| Password wipe | 30 s; 3 tries 30 ms apart | TLA-018 |
| Picker | 250 ms delay; 11 × 11 at 10 times; offset 24; arrows 1 and 10; code shown 4 s | TLA-021, TLA-022 |
| Reminder input | 200 characters; at most 7 days; "+10 min" | TLA-024, TLA-026 |
| Reminder card / line | 60 s / 10 s; check every 15 min; remove guard 400 ms; list scroll from 168 px | TLA-025, TLA-026 |
| Idle reminder | within 12 hours | TLA-027 |
| Shelf | 30 items; 8 chips; drag after 4 px; drop view 250 ms and 3 s; path 4096 characters | TLA-028 to TLA-031 |

**Scheduler keys** (`TimerKey::Tools`): `ClockMinute` (Wall, tolerance 0, always), `NoteSave` (once, 800 ms), `TimerEnd` and
`TimerSecond` (Mono, 0, only with a timer), `ClockSecond` (only with the large clock open and seconds on), `ClipRead`
(120 ms), `Wipe` (30 s, and 30 ms retries), `PickDelay` (250 ms), `ReminderDue` (Wall, 0), `ReminderCheck` (every 15 min,
tolerance 5 s by rule C.9, only with reminders), `CardHide` (30 s or 60 s), `DropGone`. At rest with no timer and no reminder
only `ClockMinute` exists: one wake-up a minute.

## Windows and Linux

- Everything in sections A, B, D, E, G and H is the same pure code on both systems.
- Clipboard marks: Windows reads registered format names; Linux reads the target names of the X11 clipboard (on Wayland
  through XWayland). Holm's own `Private` copy carries `ExcludeClipboardContentFromMonitorProcessing` on Windows and
  `x-kde-passwordManagerHint` on Linux. Whether every copy between native Wayland apps and every password manager's mark
  reaches Holm needs a test (TLA-016, TLA-017).
- A missing clipboard watch on Linux (no X11 libraries) is `Missing` and shown on the page, never silent.
- Screen capture: Windows reads the display directly; Linux on X11 reads directly, on Wayland through helpers
  (`platform-linux.md`, LNX-027). The picker button always shows.
- Alarm sound: Windows `%WINDIR%\Media\Alarm01.wav`, else the exclamation sound; Linux `alarm-clock-elapsed`, `complete`,
  `bell` (`.oga` in `/usr/share/sounds/freedesktop/stereo/`) through `paplay`, else `pw-play`, else three beeps of 880 Hz,
  0.12 s each, 0.10 s apart, also through `aplay` (TLA-033). The platform documents own the calls.
- Shelf path equality: Windows ignores letter case, Linux does not. Linux file managers that cannot select a file get its
  folder. Wayland drops in and out need a test on GNOME and KDE.
- Keyboard give-back differs by system: `overlay-window.md` step 8.

## Tests

Core and `holm-tools` tests are event lists with a fake `Now`; no test sleeps.

| Test | Proves | Real system |
| --- | --- | --- |
| Tool bar: Notes twice, close and open, hidden bar, sync switches the calculator off | TLA-001 lines | no |
| Keyboard: opened and left, one key typed, Escape | TLA-002 lines (with `overlay-window.md`) | both, for give-back |
| Note: 800 ms, close, 4050 letters, 3999 + emoji, sync excludes `NoteText` | TLA-003 lines | no |
| Timer table: 25 min start; 5 min at 3:30, 299.9 s, 300 s; restart after 2 min; end passed while off | TLA-004 lines | no |
| Display table of TLA-005, lengths in words, sleep past the end via `Resumed` | TLA-005 lines | no |
| Pause for hours, +5 after 2 min, +5 while paused | TLA-006 lines | no |
| Done: alarm once and card; fullscreen then visible; transfer and open notch keep a readable trace | TLA-007 lines | no |
| Activity running and paused | TLA-008 lines | no |
| Dates in English and German on 27 October 2026; system dot separator gives 14:30 | TLA-009 lines | no |
| Large clock pinned for a minute, unpinned outside; right click opens only the menu | TLA-010 lines | no |
| `BOLD`, `foo`, `sky` with cover; sync while open | TLA-011 lines | no |
| No player disables buttons; `MediaControls` off hides | TLA-012 lines | no |
| Every row of the TLA-013 tables, the refusals and the display values; Enter copies `57.5`; CI reference vectors for the exponent switch | TLA-013 lines | no; vectors in `ci.md` |
| Every row of the TLA-014 and TLA-015 tables; Error recovery; C and AC; lit operator; typed `3+` then √ | TLA-014, TLA-015 lines | no |
| 21 copies; "one", "two", "one"; large picture twice; missing capability text | TLA-016 lines | Linux without libraries |
| Marks: KDE hint, Viewer Ignore, `CanIncludeInClipboardHistory` 0, 1, short, missing; empty-page sentence | TLA-017 lines | both, one real copy each |
| Wipe after 30 s; other copy at 10 s; second password at 20 s; quit after 5 s | TLA-018 lines | both, real clipboard |
| Copy again of the last of three; ages table; preview cases with limit 5 and 90; lost own-copy notice | TLA-019 lines | no |
| Restart empties list and folder; switch off; no content in `settings.json`; Beam on with the other four off | TLA-020 lines | no |
| `#0A84FF`, `#000000`, `#FFFFFF`; busy clipboard from the hub | TLA-021, HUB-023 lines | no |
| Magnifier positions on 1920 × 1080 and on (−2560, −200)–(0, 1240); Shift + left at the edge | TLA-022 lines | no |
| 150 % display shows no movement | TLA-022 line | both |
| Wayland without helpers waits no longer than the listed times; mixed scaling picks the notch's display | TLA-023 lines | Linux, Windows |
| Every row of the TLA-024 tables and refusals at 27 October 2026 13:05 UTC; Europe/Zurich clock changes; Enter on `laundry`; passed time reason | TLA-024 lines | no |
| Sort order; "when" table; four other languages | TLA-025 lines | no |
| Due an hour ago at start; three due while off; fullscreen; crash between alarm and answer; +10 min and OK | TLA-026 lines | no |
| Idle: 13 h and 3 items, 5 h, overdue, neither | TLA-027 lines | no |
| 30 + 2; duplicate; `a.txt` and `A.txt` on Linux; `C:\A.TXT` on Windows | TLA-028 lines | no (path rule per system) |
| 10 items show 8 and "+2"; deleted file at start; unplugged USB; `Photos`, `D:\` | TLA-029 lines | USB case on both |
| `setup.exe` shows in folder; `report.pdf` opens | TLA-030 lines | both |
| Chip into a folder; Escape; unplugged item stays; `a.txt` leaves `A.txt` | TLA-031 lines | both for the drop |
| Note cards for four lines, a blank line, only blanks; no reminder; overdue first | TLA-032 lines | no |
| Linux without sound theme but with `aplay` plays three beeps | TLA-033 line | Linux |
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
- System calls for clipboard, capture, drag and drop, sound and opening files: `platform-windows.md`, `platform-linux.md`.
- Left open: conflicts 1 to 5 above; the exact switch points of the calculator display (reference vectors); the decisions
  TLA-004 (timer survives, planner's default taken) and TLA-035 (with TLB-017); TLA-034 is not built.
