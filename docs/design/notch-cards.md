# Notch cards

Binding sources: `docs/architecture.md` chapters 2.6, 3.5 and 4, `docs/design/events-and-effects.md`,
`docs/design/overlay-window.md`, `docs/open-decisions.md` (R1, R6) and the chapters `overlay.md` and `notifications.md`.
A value marked *proposal* is a guess that the prototype or the planner must confirm.

**Conflicts for the planner**

1. **How a pop-out request arrives.** Done: every area, `update.md` included, sends the fact `Popout(Request)` (section
   *Inputs and outputs*); this document answers with the fact `PopoutRefused(kind)` when it drops one.
2. **Size of the share view.** OVL-008 gives "400 x (content + 6)" and the fix "measure at the drawn width". The open-decisions
   answer is "yes" (R1). This document measures at 400 px. Nothing else changes.
3. **Shortcut taken at start without `HideNotch`.** `overlay-window.md` conflict 3 adds a 6 s peek there. This document only
   shows what it is given; the open-decisions entry belongs to that conflict.
4. **Fullscreen and a waiting timer card.** The NTF-028 table says a finished timer or reminder "sounds at once, the card waits
   until it can be seen". OVL-024 says a waiting card is never replaced. Both hold here: a held card is shown when the notch
   comes back, before anything newer of lower rank.

## Purpose

The closed notch shows exactly one thing at a time, chosen by one fixed ranking, at one size per state, and the open notch
shows its sections and tool pages in the user's order. This document decides which view wins, how pop-outs and cards share
their slots, when the notch opens and closes, what quiet hours, *Mute pop-outs* and a fullscreen app hold back, and that every
way of closing leaves the same clean state. For the user it means one predictable notch: nothing important is lost behind
another view, nothing pops out that the user silenced, and the notch always opens on home.

## Features

| ID | Where it is explained |
| --- | --- |
| OVL-007 Which view wins | *Steps* 1 (ranking R1 to R14) |
| OVL-008 Size of each state | *Steps* 2; *Limits* (size table) |
| OVL-009 Slim when idle | *Steps* 2.3 |
| OVL-010 Slim over maximized browsers | *Steps* 2.4 |
| OVL-011 Hidden for fullscreen apps | *Steps* 8; notch state table |
| OVL-012 Opening by hover | *Steps* 5.1; notch state table |
| OVL-013 Opening by click | *Steps* 5.2 |
| OVL-014 Closing when the pointer leaves | *Steps* 6.1 |
| OVL-015 Stays closed after opening a window from inside | *Steps* 7, closing way W8 |
| OVL-022 Peek | *Steps* 3.1 to 3.3 |
| OVL-023 Message pop-out | *Steps* 3.1 to 3.4 |
| OVL-024 Task card | *Steps* 4; card state table |
| OVL-025 Volume pop-out | *Steps* 3.5. The keys and `NotchOnlyPopups` belong to `media.md` (MED-015) |
| OVL-026 Share view | *Steps* 9.1 |
| OVL-027 Phone view | *Steps* 9.2 |
| OVL-028 Additions at the ends | *Steps* 2.5 |
| OVL-029 Privacy dots | *Steps* 2.6 |
| OVL-031 The open notch's sections | *Steps* 10 |
| OVL-032 Tool bar and tool pages | *Steps* 11 |
| OVL-035 Large clock and pinning | *Steps* 12 |
| OVL-036 Sizes | *Steps* 2.7 |
| OVL-037 Right-click menu | *Steps* 13 |
| OVL-040 Hide the notch | *Steps* 14; notch state table |
| OVL-050 One closing rule | *Steps* 7 |
| NTF-010 Mute pop-outs | *Steps* 15; silence table |
| NTF-011 Quiet hours and exceptions | *Steps* 15.2 to 15.4 |
| NTF-028 One rule for what silence stops | *Steps* 15; silence table |

### The three parts

| Part | Crate | What it is |
| --- | --- | --- |
| 1. `Pick` | `holm-view` | pure function: the active sources in, the winning state and its size out (*Steps* 1 and 2) |
| 2. `Cards` | `holm-core`, area `Overlay` | the state of this document: sources, the pop-out slot, the card slot, open and closed, the closing rule |
| 3. `Silence` | `holm-core`, one file | the silence table and the quiet-hours reader, one function `decide(kind, now, context) -> Verdict` (architecture 2.6: one file, one owner) |

## State

All of it lives in the core on the main thread and is lost at the end of the program, except the settings named below, which
`storage.md` writes.

| What | Type | Owner | On disk | At the end |
| --- | --- | --- | --- | --- |
| Settings read here | `ClosedNotchMessages`, `MiniIdle`, `HideOverBrowsers`, `HideNotch`, `Privacy`, `AiUsage`, `AiRings`, `ShowVerity`, `VerityInClosedNotch`, `CollapsedScale`, `ExpandedScale`, `ExpandedWidth`, `HomeSections`, `HomeHidden`, `HomeSwapped`, `HomeTools`, `HomeHiddenTools`, `QuietHours`, `QuietFrom`, `QuietUntil`, `QuietVips`, `MutePopOuts` | core (settings) | `settings.json`, as `formats-files.md` says | kept |
| Sources | `Sources` (below) | `Cards` | no | lost |
| Pop-out slot | `Slot`: `Empty`, `Peek { text, value, icon, until }`, `Message { logo, title, text, until, update: bool }` | `Cards` | no | lost |
| Volume | `Option<Volume { level, muted, until }>` | `Cards` | no | lost |
| Card slot | `CardSlot` (card state table) | `Cards` | no | lost; a waiting decision is answered "no" by its own area at the end |
| Notch | `NotchState` (notch state table) | `Cards` | no | lost |
| Open page | `Page`: `Home`, `Tool(ToolId)`, `BigClock { pinned, customising }` | `Cards` | no | lost; next start opens on `Home` |
| Stay closed | `Option<{ x, y }>`: the pointer position when a window was opened from the notch (OVL-015) | `Cards` | no | lost |
| Held back | achievements held while open (`hub.md` gives them), last privacy state shown | `Cards` | no | lost |
| Already announced | sensor apps already announced (the update version announced in this run is owned by `update.md`, `popped`) | `Cards` | no | lost |

**`Sources`** is one struct of plain values that other areas set through facts: `sharing`, `phone_view`, `dictation`, `call`,
`download { started: Mono }`, `media_playing`, `timer { running_or_paused, remaining }`, `focumon_live`, `unread` (number and
logos), `update_available`, `mic_in_use`, `camera_in_use`, `ai_rings` (0, 1 or 2 present, in order), `fullscreen_here`,
`maximized_browser_here`, `menu_open`, `picker_open`, `dragging_position`, `slider_dragged`, `typing` (from
`overlay-window.md` S4 `Asked` or `Held`). `Pick` reads nothing else.

## Inputs and outputs

All messages are in the area `Overlay` of `events-and-effects.md`.

**Events and facts in**

| Message | Sent by | Meaning |
| --- | --- | --- |
| `System(Started)`, `System(Ending)`, `System(Resumed)` | program | as in `events-and-effects.md` |
| `FrontWindow { fullscreen, covers_notch, program, maximized }` | `Screens` | fullscreen and front-window state on the notch's display; `maximized_browser_here` is derived in the core from `program` and `maximized`; `platform-windows.md` and `platform-linux.md` own how each is found |
| Facts `ShortcutTaken(bool)` (rule 14.4), `ScreenMenu(entries)` (step 13), `DragStarted`, `SourceChanged(DraggingPosition(bool))` | `overlay-window.md` | shortcut state, the screens of the right-click menu, a position drag; on `DragStarted` a task card whose `running` is false is put away |
| `PointerPressed { button, in_holm, .. }` "click outside" | `overlay-window.md` step 9 | a press outside every Holm window; `overlay-window.md` passes on no other press |
| `HotKeyPressed`, `EscapePressed`, `KeyboardGone` | `overlay-window.md` | as there |
| Intents `Notch::PointerEntered { on_ring: Option<Ring> }`, `Notch::PointerLeft`, `Notch::PointerMoved { x, y }`, `Notch::Clicked { button, target }`, `Notch::CardButton(n)`, `Notch::ToolButton(ToolId)`, `Notch::ClockClicked`, `Notch::PinClicked`, `Menu::Opened`, `Menu::Closed`, `Menu::ToggleMute`, `Notch::DragEnter { files: bool }`, `Notch::DragOver`, `Notch::DragLeave`, `Notch::Drop` | UI | what the user did |
| Fact `Popout(Request { kind: PopoutKind, look: PeekLook or MessageLook, length: Option<Ms> })` | any area | asks for a peek or message |
| Fact `Card(Request { kind: CardKind, look, buttons, auto_hide: Option<Ms>, waits: bool, running: bool })`, `CardDone(kind)` | any area | asks for, or ends, a task card. Card kinds of `transfer.md`: `FileOffer`, `Transfer` (progress, code and result cards of the user's own action), `CodeOffer`, `PhoneQuestion`. Of `first-start.md`: `FirstStart(cause)`, one card per cause for each `first.*` message of a running Holm, and `StoreOffer` with the buttons *Use it* and *Start new*; closing it answers nothing |
| Fact `VolumeChanged { level, muted }` | `media.md` | the volume changed |
| Facts `SourceChanged(..)` | the areas behind each source | one variant per field of `Sources` |
| Fact `PhoneLink(Option<Expiry>)`, `TargetPicking(bool)` | `transfer.md` | phone view and send-target picking |
| Fact `Busy(bool)` | `transfer.md` | the Beam slot is taken |
| `Timer(Overlay(Hover))`, `Timer(Overlay(Leave))`, `Timer(Overlay(Slot))`, `Timer(Overlay(Volume))`, `Timer(Overlay(Card))`, `Timer(Overlay(ShareEnd))`, `Timer(Overlay(Refresh))`, `Timer(Overlay(FrontWindow))` | scheduler | see *Steps* |

**Effects and facts out**

| Message | Meaning |
| --- | --- |
| view update `NotchView { state, size, slot, card, page, sections, tools, dots, rings }` | what the UI draws; `view-models.md` owns its shape |
| fact `ShapeTarget { w, h, r, ears, scale, animate: bool }` | heard by `motion.md`, which moves the springs; `animate: false` jumps |
| fact `NotchCanShow(bool)` | heard by `transfer.md`, `streams-and-calls.md`, `chat.md`, `friends.md`: false while hidden for fullscreen, hidden by choice, or a card slot is taken |
| fact `PopoutRefused(kind)`, `CardRefused(kind)`, `CardAnswered(kind, button)`, `CardTimedOut(kind)` | heard by the area that asked |
| fact `Closed(how)` | heard by `tools.md` (save notes), `hub.md` (show held achievements), `overlay-window.md` (give the keyboard back, hide when hidden by choice) |
| fact `ClosableOpen(bool)` | heard by `overlay-window.md` step 9 (click watch) |
| fact `NotchVisibility(Shown, HiddenFullscreen or HiddenByChoice)` | heard by `overlay-window.md`, which shows, hides and fades the window; sent on every change between these three (the open notch reached from hidden-by-choice is `Shown`; `HiddenByChoice` is sent when it has closed and nothing needs the notch on screen) |
| fact `ShareEnded` | heard by `transfer.md`; sent when `Overlay(ShareEnd)` fires or a card closes the share view |
| fact `OpenWindow(Hub(page))`, `StartPicker` | heard by `hub.md` and `tools.md` |
| `Setting::Set(MutePopOuts, bool)` to target `Disk` | the menu switch |
| `Sound(..)` | never from here; each area plays its own sound by the verdict it got (*Steps* 15.5) |

## Steps

### 1. Which view wins (OVL-007)

`Pick(sources, slot, volume, card, notch)` goes down this list and takes the first match:

| Rank | State | Matches when |
| --- | --- | --- |
| R1 | Expanded | `notch` is `Open` |
| R2 | Share | `sharing` or send-target picking |
| R3 | Task | the card slot shows a card |
| R4 | Phone | `phone_view` |
| R5 | Volume | `volume` is set and its `until` is in the future |
| R6 | Message or Peek | the slot is not `Empty` |
| R7 | Dictation | `dictation` |
| R8 | Call | `call` |
| R9 | Download | `download` and (not `media_playing` or `now - started < 4 s`) |
| R10 | Media | `media_playing` (paused does not count) |
| R11 | Timer | `timer.running_or_paused` |
| R12 | Focumon | `focumon_live` |
| R13 | Badge | (`unread > 0` and `ClosedNotchMessages`) or `update_available` |
| R14 | Idle | always |

1. A capability the system lacks never sets its source, so it never raises its state.
2. Inside Media: a running timer takes the equalizer's place; the Focumon chip and the message badges sit inside it too.
3. `ClosedNotchMessages` off removes the unread part of R13, never the update part.
4. `Pick` runs after every message that changes any input, and only then. If state and size are the same as before, no
   `ShapeTarget` is sent and only changed view parts are redrawn.

### 2. Size of each state (OVL-008, OVL-009, OVL-010, OVL-028, OVL-029, OVL-036)

1. The base size comes from the size table in *Limits*.
2. Heights marked "content" are measured at the width the view is drawn with (Share at 400 px, Expanded at the chosen width),
   after layout of the current page, and rounded up.
3. **Slim idle.** With `MiniIdle` on, Idle is 96 x 6, no ears, radius 3. Any other state, and a due microphone or camera dot,
   gives the normal size back.
4. **Slim over browsers.** With `HideOverBrowsers` on and `maximized_browser_here`, the states Idle, Badge, Media, Timer and
   Focumon become the slim bar. Calls, dictation, downloads, pop-outs, cards, share, phone, the open notch, and every state
   while a sensor dot is due keep their size. The list of browser program names is the one in OVL-010; `platform-*.md` own
   reading the name.
5. **Additions.** With `AiUsage` and `AiRings` on and ring data present, add 48 px per ring in Idle, Media, Badge, Timer,
   Focumon, Call and Dictation. Ring order: the first two present of Claude, Codex, Cursor; first left, second right; a single
   one right. Cursor is present only with a percentage; Claude and Codex also without one. With `ShowVerity` and
   `VerityInClosedNotch` on, add 24 px in Idle and Media. Neither addition in the slim bar, and rings not while hidden for
   fullscreen. `ai-usage.md` owns the ring data, `winter-and-verity.md` Verity.
6. **Privacy dots.** With `Privacy` on: orange `#FF9F0A` for the microphone and green `#30D158` for the camera, 7 px, in their
   own column at the right of the closed content, 12 px from the edge; both together side by side, orange first, 4 px apart.
   In Badge they are the last item of the badge, 8 px right of the logos and 10 px from the edge. Never in the open notch.
   A newly started app is announced once by a 3 s peek "{app} is using the {camera or microphone}", camera first; an app
   recording before Holm started is not announced, nor the microphone of a call or of dictation. `notifications.md`
   (NTF-014) owns which app is named.
7. **Scale.** Expanded uses `ExpandedScale` and `ExpandedWidth`; every other state, cards, share and phone views included, uses
   `CollapsedScale`. A change in the menu sends `ShapeTarget { animate: false }`. Clamping and the fallback from the old single
   `Scale` value belong to `storage.md`; this document uses the values it gets.
8. **Hover growth.** While the pointer is over a closed notch that may open (5.1), add +8 width, +2 height, +1 radius and
   multiply the scale by 1.03.

### 3. The pop-out slot and the volume view (OVL-022, OVL-023, OVL-025)

1. A `Popout` request first goes through `Silence` (step 15). A verdict other than `Show` ends here, with
   `PopoutRefused(kind)`.
2. It is then dropped, not queued, if the notch is hidden for fullscreen, hidden by choice, or `Open`. The area gets
   `PopoutRefused(kind)`.
3. Otherwise it replaces whatever is in the slot. A peek lasts its `length` or 3 s, a message 5 s, the update message 8 s.
   `Overlay(Slot)` is armed `Once` at `until` with tolerance 0. When it fires, the slot becomes `Empty`.
4. There are two `PopoutKind`s for updates. **Update offer:** the update message also waits while the notch is hovered, while
   a card or another peek shows, or while sharing; it is refused then with `PopoutRefused`, and `update.md` asks again after its
   next check that offers a release. Quiet hours and *Mute pop-outs* do not stop it. `update.md` counts "once per version and
   run". **Update note:** an update refusal or failure is a message of 8 s with the text `update.md` gives. It follows steps 2
   and 3 only (dropped while hidden for fullscreen, hidden by choice or `Open`); hover, a card, sharing, quiet hours and *Mute
   pop-outs* do not stop it.
5. **Volume.** `VolumeChanged` sets `volume.until = now + 1.6 s` and re-arms `Overlay(Volume)`. Dropped while hidden for
   fullscreen or by choice. While `Open`, the volume shows inside the open notch only if the status line's slider is not
   visible.
6. Layouts, texts and pixel sizes of peek, message and volume are those of OVL-022, OVL-023 and OVL-025; `widgets-and-text.md`
   draws them.

### 4. The card slot (OVL-024; card state table)

1. A `Card` request goes through `Silence`. `Show` continues; `Wait` keeps it as `Held`; `Drop` and `Decline` answer
   `CardRefused(kind)` (the area then declines on its side, as BEA-011 and CAL-002 say).
2. One card at a time. A new card replaces the current one only if the current one neither waits for a decision nor shows
   running work. Otherwise the new one becomes its fallback: a finished timer turns into an 8 s peek (OVL-024); every other
   kind gets `CardRefused`. Replaced cards get `CardTimedOut`.
3. A card that shows replaces the slot (`Empty`) and the volume view, and closes the open notch by the closing rule (step 7,
   way W10), also under the pointer.
4. Auto-hide: `auto_hide` or 5 s, between 4 and 60 s. `Overlay(Card)` is armed `Once`. When it fires and the pointer is on the
   card, it is armed again for the whole length; otherwise the card goes with `CardTimedOut`.
5. A button gives `CardAnswered(kind, n)` and empties the slot. `CardDone(kind)` from the area empties it too.
6. While the slot is taken, `NotchCanShow(false)`.

### 5. Opening (OVL-012, OVL-013)

Hover and click opening is refused while a card, the share view, the phone view or the colour picker shows, during a position
drag, while hidden for fullscreen, and (for hover) while hidden by choice or while the stay-closed point is set. The shortcut
opens over a task card and over the share view (OVL-038); it is refused only while a fullscreen app is in front, the phone view
or the colour picker shows, or during a position drag.

1. **Hover.** `PointerEntered` grows the notch (2.8) and arms `Overlay(Hover)` `Once` 140 ms, tolerance 0. `PointerLeft`
   before it fires disarms it and shrinks back. When it fires with the pointer still over the notch: open. If the pointer
   entered over a ring (`on_ring`), the page is `Tool(Ai)`, also if its button is hidden.
2. **Click.** A left click on the closed notch opens at once, disarms `Overlay(Hover)` and clears the stay-closed point. A left
   click on a ring opens `Tool(Ai)`. A right click on a ring or anywhere opens the menu (step 13).
3. **Shortcut.** `HotKeyPressed` while closed opens; while open closes (W3). This document applies the filter of the
   opening rule above.
4. Opening sets `notch = Open`, sends `ShapeTarget`, `ClosableOpen(true)`, arms `Overlay(Refresh)` `Every(500 ms)`, and, when
   hidden by choice, `overlay-window.md` shows the window with its fade (OVL-040).

### 6. Closing triggers (OVL-014, OVL-016)

1. **Pointer leaves.** `PointerLeft` arms `Overlay(Leave)` `Once` 300 ms. `PointerEntered` disarms it. When it fires it is armed
   again for 300 ms while a menu is open, while `typing`, or while a slider is dragged; otherwise it closes (W1). Never for a
   pinned large clock, and never for a notch hidden by choice opened by the shortcut. A `PointerLeft` within 250 ms after a row
   under the pointer was removed is ignored.
2. **Click outside.** From `overlay-window.md`: closes the open notch (W2), empties the slot, the volume view, and a card whose
   auto-hide runs. A card that waits stays; a pinned large clock stays.
3. **Escape and keyboard gone.** `EscapePressed` in a field closes (W4). `KeyboardGone` closes (W5) if the pointer is outside.
4. `ClosableOpen(bool)` is true exactly while one of these shows: the open notch, a peek or message, the volume view, a card whose
   auto-hide runs, or the notch shown while hidden by choice.

### 7. The closing rule (OVL-050, OVL-015)

Every way of closing runs `close(how)`. The ways: W1 pointer leave, W2 click outside, W3 shortcut, W4 Escape, W5 keyboard
gone, W6 share view, W7 target picking, W8 opening a window or app from the notch, W9 phone view, W10 a new card, W11 colour
picker, W12 fullscreen app.

1. Fact `Closed(how)`: `tools.md` ends typing and saves notes at once; `overlay-window.md` gives the keyboard back and ends a
   position choice.
2. Page becomes `Home`: tool reset, large clock, pin and customising ended.
3. Achievements held back while open are released (`hub.md` shows them).
4. Privacy dots are recomputed from the sources.
5. `notch = Closed`; disarm `Overlay(Refresh)`, `Overlay(Leave)`, `Overlay(Hover)`; `ClosableOpen` recomputed.
6. `ShapeTarget` with `animate: false` for W11 and W12, `true` for all others.
7. Only for W8 when the window is Chats, Settings or web search: store the pointer position as the stay-closed point. It is
   cleared by a `PointerMoved` more than 3 px away from it or by any click on the notch. Other W8 clicks (AI app, Focumon, a
   message, a shelf item, an update) do not set it.
8. With `HideNotch` on: if nothing that needs the notch on screen shows (card, phone view, share view), `overlay-window.md`
   hides it with its fade; otherwise it hides when the last of these ends.
9. The memory return 6 s later belongs to `motion.md` and architecture 3.5 (OVL-030); this step only sends `Closed`.

### 8. Fullscreen (OVL-011)

1. `FrontWindow { fullscreen: true }` for the notch's display: `close(W12)` if open, empty the slot and the volume view, ask
   `overlay-window.md` to end a position drag, set `notch = HiddenFullscreen`, `NotchCanShow(false)`. A card stays in its slot
   but is not shown; its auto-hide is stopped and starts again with its whole length when shown. Held cards stay held.
2. `fullscreen: false` (also after switching away): `notch = Closed` (or `HiddenByChoice` with `HideNotch`), shown in its closed
   form, page `Home`. A held card shows first (conflict 4).
3. On Windows the check runs on every front-window change and on `Overlay(FrontWindow)` every 1.5 s, tolerance 0.15 s; on Linux
   only on the backend's event (LNX-007). The same event serves step 2.4 and NTF-005 (`notifications.md`).

### 9. Share view and phone view (OVL-026, OVL-027)

1. **Share.** `DragEnter { files: true }` closes the open notch (W6) and sets `sharing`, unless the Beam slot is taken (`Busy`), the
   phone view shows, or the drag comes from the shelf. `DragOver` re-arms `Overlay(ShareEnd)` `Once` 3 s. `DragLeave` arms it at
   250 ms. `Drop` ends at once and hands the files to `transfer.md`. When it fires, `sharing` ends and `ShareEnded` is sent. Target picking by click
   (`TargetPicking(true)`, W7) uses the same view and ends 900 ms after the pointer leaves, 12 s if opened after a file dialog;
   these two lengths are owned here.
2. **Phone.** `PhoneLink(Some(expiry))` closes the open notch (W9) and sets `phone_view` until `PhoneLink(None)`. The lengths
   (10 min, 15 s after delivery) belong to `transfer.md`. While it shows, nothing opens the notch. Only a card or the share
   view covers it. With `HideNotch` on, the notch stays visible while it shows and hides by 7.8 after.

### 10. The open notch's sections (OVL-031)

1. Six sections, default order top to bottom: tools, main, today, live, shelf, status. `HomeSections` gives the order,
   `HomeHidden` hides tools, today or status, `HomeSwapped` mirrors main, today or status. `storage.md` repairs unknown or
   missing names.
2. Main is the player if media is known, else clock and weather. Today shows only with the clock.
3. Rows inside live, fixed order: quiet-hours note, "Clear all", messages, download, send-later, USB drives, call, privacy,
   timer. Each area gives its rows; this document only orders them.
4. Empty sections take no room. Gaps 12 px, collapsed at the top and next to the bar or the status line.
5. While a tool is open the bar shows even if hidden, and status stays.
6. `Overlay(Refresh)` every 500 ms while open, tolerance 0, rebuilds the live texts; disarmed on close.

### 11. Tool bar and tool pages (OVL-032)

1. Default order: notes, reminders, calculator, search, chats, totp, clipboard, mixer, ai, color, beam, settings. `HomeTools`
   orders, `HomeHiddenTools` hides.
2. A button shows if its feature is on, the system offers it (capability), and it is not hidden. Chats and settings have no
   feature switch. The AI button depends on `AiUsage` and the start page only.
3. Nine buttons open a page in place of main, today, live and shelf; a second click returns `Home` and sends `Closed`-like
   saving through `tools.md`. Chats and Settings run `close(W8)` and `OpenWindow(Hub(..))`. Color runs `close(W11)` and
   `StartPicker`.
4. More than 9 visible buttons: tighter margins (`widgets-and-text.md`). No visible button: no bar.
5. If the open tool's button disappears, the page returns `Home`, except `Tool(Ai)` while `AiUsage` is on.
6. Notes, reminders, calculator (field mode) and search focus their field at once (`overlay-window.md` S4 `Offered`).

### 12. Large clock and pin (OVL-035)

1. `ClockClicked` on home sets `BigClock { pinned: false }`. A click on the digits returns `Home` unless pinned or customising.
2. `PinClicked` toggles the pin. Pinned: no close by W1 or W2; the shortcut (W3) closes. Unpinning with the pointer outside arms
   `Overlay(Leave)`.
3. The pin is never stored; every `close` ends it.

### 13. Right-click menu (OVL-037)

1. The entries and their order are those of OVL-037, built complete before the menu is shown; the display list comes from
   `overlay-window.md`.
2. `Menu::Opened` sets `menu_open`; the notch keeps its state and `overlay-window.md` does not raise it. `Menu::Closed` with the
   pointer outside arms `Overlay(Leave)` unless typing.
3. Receive entries are disabled with `Beam` off. "Mute pop-outs" is a check box bound to `MutePopOuts` (step 15).

### 14. Hidden by choice (OVL-040)

1. With `HideNotch` on, the closed notch is `HiddenByChoice`: not on screen, no hover. Only the shortcut opens it; it fades in
   over 160 ms and out over 220 ms (cubic ease-out), at once with animations off (`motion.md`).
2. Opened this way it does not close by leaving; a click outside, the shortcut or Escape closes it, and 7.8 hides it again.
3. While hidden: peeks, messages and volume are dropped; idle cards are cleared on the way in and out, not a running transfer or
   a stream offer.
4. If the shortcut is `Taken` (`overlay-window.md` step 10), the notch behaves as with `HideNotch` off, hover included, until the
   next start or a successful new shortcut.

### 15. Silence (NTF-010, NTF-011, NTF-028)

1. `Silence::decide(kind, now, context)` gives one `Verdict` per pop-out kind: `Show`, `ShowNoSound`, `DropCounted`,
   `DropUncounted`, `Wait`, `Decline`, `RunOutUnseen`. Every `PopoutKind` and `CardKind` has exactly one row in the silence
   table; a kind without a row does not compile (the table is an exhaustive `match`). The order of checks: fullscreen or hidden
   first, then *Mute pop-outs*, then quiet hours.
2. **Quiet now.** `QuietHours` on and both `QuietFrom` and `QuietUntil` read as `h:mm` or `hh:mm` with blanks allowed (hours 0 to
   23, minutes 0 to 59). Quiet when `from <= t < until`, or across midnight `t >= from or t < until`; equal times are never quiet.
   An unreadable time means never quiet. The computer's local time counts.
3. **Exceptions.** Entries `app:<key>` match the messenger key exactly in any case. Entries `who:<name>` match the name as whole
   words anywhere in the title, in any case and alphabet, as literal text. Empty names and other prefixes match nothing.
4. **Recent people** for the menu: up to 8 senders of messages unread now, newest first, each once ignoring case with the newest
   spelling, plus everyone chosen before.
5. Sounds follow the verdict: an area plays its sound only for `Show` (and the file offer chime and timer sounds as their rows say).
6. Open-notch notes: "Pop-outs muted · right-click to switch back on" when muted (and only that); else "Quiet until {0}" or
   "Quiet until {0} · VIPs still pop out" with exceptions.

**Silence table** (as 2.10.1, decided in R6; *Wait* means held until it can be seen)

| Kind | Quiet hours | Mute pop-outs | Fullscreen or hidden by choice |
| --- | --- | --- | --- |
| Messenger message | `DropCounted`, except chosen apps and people: `Show` | `DropCounted` | `DropCounted` |
| Other app's notification | `DropUncounted`, except chosen people: `Show` | `DropUncounted` | `DropUncounted` |
| Friends' chat | `Show` | `Show` | `DropCounted` |
| Friend request or event | `Show` | `Show` | `DropCounted`; a request stays on its page |
| File offer (`FileOffer`) | `Show` with chime | `Show` with chime | `Decline` |
| Phone question (`PhoneQuestion`) | `Show` with chime | `Show` with chime | `Wait` |
| Own transfer: progress, code, result (`Transfer`) | `Show` | `Show` | `Show` |
| Stream invitation | `Show` | `Show` | `Decline` |
| Call from a friend | `ShowNoSound` | `Show` | `Decline` ("no answer") |
| Timer done, reminder | `Show` | `Show` | sound at once, card `Wait` |
| Disk warning | `Show` | `Show` | `Wait` |
| Download finished, USB drive in or out | `Show` | `Show` | `RunOutUnseen` |
| Volume, offers for something copied (`CodeOffer`), "Call ended", sleep timer | `Show` | `Show` | `DropUncounted` |
| Update offer | `Show` | `Show` | `DropUncounted`; `update.md` asks again, the badge counts |
| Update note | `Show` | `Show` | `DropUncounted` |
| Shortcut taken or changed (`overlay-window.md` steps 10, 11) | `Show` | `Show` | `Wait` |
| Start messages (`FirstStart`), Store offer (`StoreOffer`) | `Show` | `Show` | `Wait` |
| Waves, achievements, screenshots, microphone and camera, Caps Lock, internet, VPN, battery, Bluetooth, dictation | `Show` | `Show` | `DropUncounted` |

`DropCounted` keeps the count and rows; silence never deletes information (NTF-028).

### Notch state table

States: C `Closed`, H `Hovering` (hover timer armed), O `Open`, L `OpenLeaving` (leave timer armed), F `HiddenFullscreen`,
X `HiddenByChoice`, XO `Open` reached from X.

| State \ Event | Pointer enters | Pointer leaves | Hover timer | Leave timer | Left click on notch | Shortcut | Click outside | Fullscreen on | Fullscreen off | New card shows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| C | H if opening allowed, else stays | stays | – (not armed) | – | O | O | stays; slot and volume cleared | F | stays | stays C, card shows |
| H | stays | C, shrinks | O if pointer over, else C | – | O | O | C | F | stays | C, card shows |
| O | stays | L | – | – | page action | `close(W3)` → C | `close(W2)` unless pinned | `close(W12)` → F | stays | `close(W10)` → C |
| L | O | stays | – | re-armed if menu, typing, slider; pinned: O; else `close(W1)` → C | O | `close(W3)` → C | `close(W2)` unless pinned | `close(W12)` → F | stays | `close(W10)` → C |
| F | ignored | ignored | – | – | ignored | ignored | ignored | stays | C (X with `HideNotch`) | held, shows on return |
| X | ignored (Taken shortcut: as C) | ignored | – | – | – | XO | ignored | F | stays | X, card on screen |
| XO | stays | stays (no leave close) | – | – | page action | `close(W3)` → X | `close(W2)` → X | `close(W12)` → F | stays | `close(W10)` → X, card on screen |

### Card state table

States: E empty, S showing with auto-hide, W waiting for a decision, R showing running work, Hd held (not visible).

| State \ Event | New card | Auto-hide fires | Pointer on card at fire | Button | `CardDone` | Click outside | Fullscreen on | Fullscreen off | `HideNotch` toggled |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| E | S, W or R by its request | – | – | – | ignored | nothing | stays | stays | stays |
| S | replaced (`CardTimedOut`) | E, `CardTimedOut` | re-armed full length | E, `CardAnswered` | E | E | Hd, timer stopped | – | E (idle card cleared) |
| W | new one gets its fallback (4.2) | – | – | E, `CardAnswered` | E | stays | Hd | – | stays |
| R | new one gets its fallback | – | – | E, `CardAnswered` | E | stays | Hd | – | stays |
| Hd | fallback, or kept behind by rank | – | – | – | E | stays | stays | back to S, W or R; S starts its full time | stays |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| 1, 2 | A source is never cleared by its area (a dead worker) | its state stays; `WorkerDied` handling in the area clears it | all other sources | by the area's document |
| 2.2 | Content height not ready when measured | one frame at the old height, then the right one | – | at the next layout |
| 3 | A pop-out arrives while it cannot show | nothing; the area gets `PopoutRefused` | counts by the silence table | update pop-out after the next check; others never |
| 4 | A card arrives while one waits | the fallback peek, or nothing | the waiting card | never; the area keeps its own list (friend requests stay on their page) |
| 4.4 | The card's area never answers | the card goes at auto-hide; a waiting card stays until answered | – | – |
| 6.1 | A false pointer-leave after a row vanished | nothing (250 ms ignore) | open state | – |
| 7 | Saving notes fails | `storage.md` shows its card | the text in memory | by `storage.md` |
| 8 | Fullscreen is not reported (Wayland native windows, LNX-007) | the notch stays visible over that app | – | at the next event |
| 15.2 | `QuietFrom` or `QuietUntil` unreadable | pop-outs show as without quiet hours | the stored text unchanged | – |

No step writes to `error.log`; the counts of refused pop-outs are not logged (architecture 9.3 keeps names out).

## Limits

**Size table** (OVL-008; w x h, radius; before scale and additions)

| State | w x h | r |
| --- | --- | --- |
| Idle | 150 x 30 | 15 |
| Idle, slim | 96 x 6 (no ears) | 3 |
| Badge | 170 x 30 (classic), 110 x 30 (instrument) | 15 |
| Timer | 170 x 30 | 15 |
| Focumon | 190 x 30 | 15 |
| Media | 220 + 21 for each badge logo above two, x 32 | 16 |
| Call, Dictation | 190 x 32 | 16 |
| Download | 330 x 34 | 17 |
| Volume | 250 x 34 | 17 |
| Peek | 320 x 38 | 19 |
| Message | 350 x 54 | 24 |
| Task | 420 x 60; 490 x 60 with a third button | 26 |
| Phone | 420 x 160 | 28 |
| Share | 400 x (content + 6) | 28 |
| Expanded | chosen width (default 520) x (content + 18) | 32 |

| Limit | Value | Source |
| --- | --- | --- |
| Hover delay | 140 ms | OVL-012 |
| Leave delay and retry | 300 ms | OVL-014 |
| Ignore after row removal | 250 ms | OVL-014 |
| Stay-closed movement | 3 px | OVL-015 |
| Peek, message, update | 3 s (4 to 8 s given), 5 s, 8 s | OVL-022, OVL-023 |
| Volume | 1.6 s after the last change | OVL-025 |
| Card auto-hide | default 5 s, 4 to 60 s; timer done 30 s, download 6 s, phone files 8 s | OVL-024 |
| Download over media | 4 s | OVL-007 |
| Share end | 250 ms after leave, 3 s without drag event; picking 900 ms, 12 s after a file dialog | OVL-026 |
| Open refresh | 500 ms | OVL-030 |
| Front window check (Windows) | 1.5 s, tolerance 0.15 s | OVL-011, WIN-011 |
| Ring width, Verity width | 48 px per ring, 24 px | OVL-028 |
| Scales and width | .85, 1, 1.15, 1.3; width 460 to 820, default 520 | OVL-036 |
| Recent people in the quiet menu | 8 | NTF-011 |
| Wake-ups at rest from this document | none besides the 1.5 s check on Windows | architecture 3.5 |

## Windows and Linux

- The ranking, sizes, slots, closing rule and silence are the same on both; all of it is in the core.
- Fullscreen: Windows reports at once and every 1.5 s; Linux reports on the backend's event (LNX-007). Under Wayland native
  fullscreen windows are not seen; the notch then stays visible.
- Maximized browser: Linux counts a window covering at least 98 % x 85 % of the display; program names are cut at 15
  characters by the system (`platform-linux.md`).
- The false pointer-enter after opening a window is an X11 effect; the stay-closed rule runs on both.
- A capability that is missing (dictation, sensor dots, browser detection) never sets its source; its button or row is hidden.

## Tests

All core tests are event lists with a fake `Now` (architecture 10.1). None needs a real system unless said.

| Acceptance | Test |
| --- | --- |
| OVL-007 timer inside media; call over music; message 5 s then call | `Pick` table test over all 14 ranks; core: call, message, `Timer(Slot)` at 5 s, call again |
| OVL-008 170 x 30 with one unread; share targets not cut at 400 px | `Pick` size; layout measure at 400 px |
| OVL-009 microphone ends slim bar | core: `MiniIdle`, `mic_in_use` → 150 x 30 with dot |
| OVL-010 browser maximized → slim; another app → player | core with `FrontWindow { maximized_browser }`; name list test in `platform-*.md` |
| OVL-011 hidden on display A only; home after fullscreen | core: open calculator, fullscreen on/off, open → `Home` |
| OVL-012 crossing under 140 ms; card blocks hover | core: enter, leave at 100 ms, no open; card state |
| OVL-013 click opens without delay | core |
| OVL-014 calculator closes after 300 ms then home; slider holds | core |
| OVL-015 stays closed after Chats | core: W8, `PointerEntered` without movement → stays C |
| OVL-022 peek while open dropped, also after closing | core |
| OVL-023 message 5 s then Badge | core |
| OVL-024 pointer on card re-arms; waiting request survives timer done | card table test over every cell |
| OVL-025 two changes, bar gone 1.6 s after the second | core |
| OVL-026 drag leaves, back within 0.5 s | core: `DragLeave`, `Timer(ShareEnd)` at 250 ms |
| OVL-027 shortcut does nothing with QR | core with `overlay-window.md` filter |
| OVL-028 246 px with two rings; Codex left, Cursor right | `Pick` size |
| OVL-029 green dot beside the player | `Pick` view |
| OVL-031 bar shows while tool open; player replaces today | core and layout |
| OVL-032 second click home and saved; AI button without data | core with `tools.md` save fact |
| OVL-035 pinned stays on click outside, shortcut closes | core |
| OVL-036 card at collapsed scale | `Pick` scale |
| OVL-037 menu holds open notch; both displays listed at once | core; menu build test |
| OVL-040 shortcut twice; taken shortcut → visible with hover | core |
| OVL-050 pinned clock then card then open → home; picker with `HideNotch` → hidden | core over all 12 ways: after each, page `Home`, `Closed` sent, held achievements released |
| NTF-010 VIP muted, count rises; USB card shows; menu and page agree | `Silence` table test; view test |
| NTF-011 Lena/Helena; 22:00 silent, 07:00 shows; "late" ignored; old file defaults | `Silence` unit tests; defaults in `storage.md` |
| NTF-028 every kind in every column | exhaustive table test: every `PopoutKind` and `CardKind` x 3 conditions gives the row's verdict |
| Fullscreen detection, maximized browser | real system on both, in `platform-*.md` |

## Not in this document

- Window, hit area, click watch, keyboard, shortcut registration and dragging: `overlay-window.md`. Springs, fades, the
  equalizer and when frames stop: `motion.md`. Pixels, fonts, focus order and screen reader names: `widgets-and-text.md`.
- What each card and row says: the owning area (`media.md`, `notifications.md`, `tools.md`, `transfer.md`, `chat.md`,
  `friends.md`, `streams-and-calls.md`, `update.md`, `ai-usage.md`). The start page editor (OVL-034): `hub.md`.
- Which keys Holm takes for `NotchOnlyPopups`: `media.md` (MED-015).
- Left open: conflicts 1 to 4; the silence table follows R6 option a, and only its rows change if the owner picks another option.
