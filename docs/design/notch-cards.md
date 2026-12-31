# Notch cards

Binding sources: `docs/architecture.md` chapters 2.6, 3.5 and 4, `docs/design/events-and-effects.md`,
`docs/design/overlay-window.md`, `docs/open-decisions.md` (R1, R6) and the chapters `overlay.md` and `notifications.md`.
A value marked *proposal* is a guess that the prototype or the planner must confirm.

**Conflicts for the planner**

1. **Message names.** The names in *Inputs and outputs* are the only ones between this document and the other areas. Where
   another document uses another name (`PopOut`, `ShowCard`, `ShowLine`, `CardWanted`, `CardClosed` and the like), it takes
   these.
2. **Size of the share view.** OVL-008 gives "400 x (content + 6)" and the fix "measure at the drawn width". The open-decisions
   answer is "yes" (R1). This document measures at 400 px. Nothing else changes.
3. **Shortcut taken at start without `HideNotch`.** `overlay-window.md` conflict 3 adds a 6 s peek there. This document only
   shows what it is given; the open-decisions entry belongs to that conflict.
4. **Waiting cards.** The NTF-028 table says a finished timer or reminder "sounds at once, the card waits until it can be
   seen". OVL-024 says a waiting card is never replaced. Both hold here: cards that must wait stand in one queue, in the order
   they arrived, without ranks (step 4.7).
5. **Own transfer on a hidden notch.** OVL-024 says no card shows over a fullscreen app or a notch hidden by choice; the
   silence table (R6) says `Show` for the user's own transfer. This document follows the table: the card takes the slot, is
   drawn on a notch hidden by choice and is drawn after fullscreen ends.
6. **Choices between other documents' wishes.** The opening of the notch is one fact, `NotchOpened` (`hub.md` writes
   `Opened`). `friends.md` asks for every friend card with the kind `FriendRequest`, so no further friend card kinds exist here.
7. **Shortcut and leaving.** OVL-038 says a notch opened by shortcut also closes when the pointer enters and leaves; OVL-014
   and OVL-040 say a notch hidden by choice does not close by leaving. This document follows both where they can hold: a
   visible notch closes by leaving, a notch hidden by choice does not.
8. **Choices made while joining other documents' wishes.** The player in main follows `player_shown` of `media.md` and replaces
   the earlier `media_known` (one field, not two). The Store question keeps one card kind, `StoreOffer`, for both texts of
   `first-start.md`, and its buttons answer with `StoreAnswer`. The call clock reuses `Overlay(Refresh)` (no new timer). The
   `ShapeTarget` flags `animate` and `hover` of `motion.md` replace a list of kinds.
9. **Verity beside a timer.** OVL-028 says 24 px more in Idle and Media; DSN-019 says she is not there while a timer shows,
   also not in Media. This document follows DSN-019 (step 2.5).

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
| 3. `Silence` | `holm-core`, one file | the silence table and the quiet-hours reader, one function `decide(kind, sender, now, context) -> Verdict` (architecture 2.6: one file, one owner) |

## State

All of it lives in the core on the main thread and is lost at the end of the program, except the settings named below, which
`storage.md` writes.

| What | Type | Owner | On disk | At the end |
| --- | --- | --- | --- | --- |
| Settings read here | `ClosedNotchMessages`, `MiniIdle`, `HideOverBrowsers`, `HideNotch`, `Privacy`, `AiUsage`, `AiRings`, `ShowVerity`, `VerityInClosedNotch`, `CollapsedScale`, `ExpandedScale`, `ExpandedWidth`, `HomeSections`, `HomeHidden`, `HomeSwapped`, `HomeTools`, `HomeHiddenTools`, `QuietHours`, `QuietFrom`, `QuietUntil`, `QuietVips`, `MutePopOuts`, `Notes`, `Reminders`, `Calculator`, `WebSearch`, `Totp`, `ClipboardHistory`, `AppVolume`, `ColorPicker`, `AirDrop`, `BeamText`, `Bounce`, `BounceLevel` | core (settings) | `settings.json`, as `formats-files.md` says | kept |
| Sources | `Sources` (below) | `Cards` | no | lost |
| Pop-out slot | `Slot`: `Empty`, `Peek { look: PeekLook, until, of_card: bool }` (`of_card`: it is the `line` of a card, step 4.2), `Message { look: MessageLook, until, kind: PopoutKind }` (`kind` tells an ordinary message, `UpdateOffer` and `UpdateNote` apart); `number: u32`, raised by one each time a pop-out takes the slot | `Cards` | no | lost |
| Volume | `Option<Volume { level, muted, until }>` | `Cards` | no | lost |
| Card slot | `CardSlot` (card state table) | `Cards` | no | lost; a waiting decision is answered "no" by its own area at the end |
| Card queue | `waiting`: card requests and `Wait` pop-outs that could not show yet, oldest first; one per `(CardKind, id)` and one per `PopoutKind`, a newer one replaces the content in place (step 4.7) | `Cards` | no | lost; each owning area keeps what must survive |
| Notch | `NotchState` (notch state table) | `Cards` | no | lost |
| Open page | `Page`: `Home`, `Tool(ToolId)`, `BigClock { pinned, customising }` | `Cards` | no | lost; next start opens on `Home` |
| Stay closed | `Option<{ x, y }>`: the pointer position when a window was opened from the notch (OVL-015) | `Cards` | no | lost |
| Held back | the held achievements card (one that came while open; kept beside the queue, step 4.7), last privacy state shown | `Cards` | no | lost |
| Drag and leave marks | `ignore_leave_until: Mono`, `picking_after_dialog: bool` | `Cards` | no | lost |
| Pointer | `pointer_over: bool` (set by `PointerEntered`, cleared by `PointerLeft`), `pointer: Option<{ x, y }>` (last reported position, in desktop coordinates) | `Cards` | no | lost |
| Content heights | `measured: { share: Option<f32>, open: Option<f32> }`, the last `Notch::Measured` | `Cards` | no | lost |

**`Sources`** is one struct of plain values that other areas set through facts: `sharing` (step 9), `phone_view`, `dictation`, `call`,
`download { started: Mono }`, `media_playing`, `player_shown`, `timer: Option<{ paused, remaining }>` (as `tools.md` sends it), `focumon_live`, `choosing_place`, `unread` (number and
logos), `update_available`, `mic_in_use`, `camera_in_use`, `ai_rings` (the `RingView` list of `ai-usage.md`; 0, 1 or 2 present, in order), `fullscreen_here`,
`maximized_browser_here`, `menu_open`, `picker_open`, `dragging_position`, `slider_dragged`, `typing` (fact
`SourceChanged(Typing(bool))` of `overlay-window.md`). Besides `Sources`, the slot, the volume view, the card slot and the notch state,
`call` is `Option<{ logo, title, started, muted }>`, set by `SourceChanged(Call(..))` of `streams-and-calls.md`. `NotchView` carries it (logo, title,
time since `started`, muted). While `call` is set and the notch is on screen (`NotchVisibility(Shown)`), open or closed,
`Overlay(Refresh)` stays armed (step 10.6) and the shown time is redrawn when its second changes. The call row's *Mute* / *Unmute* button sends the `Calls` intent `AppCallMute(bool)`. `Pick` takes one plain struct, `PickInput`, declared in `holm-view` with no settings or core types: the notch state, what
the pop-out slot holds (peek, card's line or message), whether the card slot shows a card and whether it has a third
button, whether the volume view is live, the values of `Sources` it ranks or sizes by, send-target picking, the switches and
sizes it needs as plain `bool` and `f32`, the layout (from the fact `RunningLook`, `look.md`), the measured content
heights, whether hover growth applies, and the time. The core fills it; `Pick` reads nothing else.
`timer` and `picker_open` come from `tools.md`; the unread source also carries the senders of unread messages, newest first.
`SourceChanged(AiRings(Vec<RingView>))` sets `ai_rings` and `NotchView.rings`. The closed-notch status item (TLA-027) and the
today cards are in `ToolsView`.

### Types other areas fill or read

| Type | Members |
| --- | --- |
| `PeekLook` | `icon: Option<symbol>`, `icon_colour: LookColour`, `dot: Option<Rgb>` (a filled circle of this colour in the place of the icon; only the colour picker's line, TLA-021, sets it), `text`, `value: Option<String>`, `value_colour: LookColour`, `battery: Option<{ percent, charging }>` (the battery symbol: green with a bolt if `charging`, else red at 20 % or less, else ink). Peeks of other areas use `Ink` unless they say otherwise, and `charging` false |
| `MessageLook` | `logo` (`Mark(MessengerKey)`, `Picture(decoded pixels)` or `ChatSign`: U+E8BD on `#5B5FC7`, or `Update`: the blue round download icon of the update offer, `update.md` B.1), `title`, `text` |
| `CardLook` | `icon` (symbol, initials, picture or GIF), `icon_colour: LookColour` (the circle behind a symbol or initials; `Accent` unless the asker says otherwise), `title`, `line`, `progress: Option<percent>`, `picture_clickable: bool`, `picture_tip: Option<text>` (tooltip of a clickable picture; the screenshot card sends "Open", TLB-008) |
| `CardButton` | `id: u8` (the asker chooses it), `text`, `stays: bool`, `off: bool` (drawn greyed; a press does nothing). A request has `buttons: Vec<CardButton>` of 0 to 3, in the order main, second, third (drawn right to left). `Button(n)` carries the `id` of the pressed button |
| `SectionId` | `Tools`, `Main`, `Today`, `Live`, `Shelf`, `Status` |
| `ToolId` | `Notes`, `Reminders`, `Calculator`, `Search`, `Chats`, `Totp`, `Clipboard`, `Mixer`, `Ai`, `Color`, `Beam`, `Settings` |
| `ClickTarget` | `Ring` (an AI ring) or `Control` (anything else that took the click) |
| `Refusal` | `Busy` (the card slot is taken and this kind does not wait, or an update offer is held back by step 3.4), `Silenced(Verdict)` (the silence table, or the notch is hidden or open; it carries the verdict `decide` gave, which can then be `Show`); the third value of `CardRefused` and the second of `PopoutRefused` |

`LookColour` is `Ink`, `Dim`, `Accent` (the design's accent), `Orange` `#FF9F0A`, `Green` `#30D158`, `Red` `#FF453A` or `Rgb(Rgb)` (a colour the asker
owns: an achievement's, HUB-025, or a person's circle); declared in `holm-view`. Settled between shared asks: one type for both looks; `Rgb` is
there because 2.10.1 draws achievements and people in their own colours; a card's default is the accent, as 2.10.1's sharing cards.

`NotchState`, `Page`, `PopoutKind`, `CardKind` and the `...Look`, `CardButton`, `SectionId` and `ToolId` types are declared in
`holm-view` (`MessengerKey` in `MessageLook` comes from `holm-base`, the one crate both `holm-view` and `holm-tools` may use); the
request types of `Popout` and `Card`, `Sender`, `Refusal` and `Verdict` are in the shared folder `common` of `holm-core`
(`crates.md`, areas), since many areas use them.

`NotchView` fields of this document: `state`, `size`; `slot: Option<Peek(PeekLook) or Message { look: MessageLook, kind: PopoutKind }>` with `number: u32` (`motion.md` M4.5 reads it for
the pulse; it rises also when the content is the same); `call`;
`card: Option<{ kind, id, look: CardLook, buttons }>`; `page`;
`quiet_note: Option<Muted or Until { time, vips: bool }>` (step 15.6); `sections: Vec<{ id: SectionId, mirrored: bool }>` (shown ones, in
order); `tools: Vec<{ id: ToolId, lit: bool }>` (shown ones, in order); `dots: { microphone: bool, camera: bool }`; `rings`;
`volume_inline: Option<{ level, muted }>` (step 3.5); `menu: MenuView` (step 13).

`MenuView` is `{ timer: Option<{ paused: bool }>, sleep: the payload of `SleepMenu`, beam: bool (`AirDrop`), beam_text: bool,
mute_pop_outs: bool, messages: Option<the payload of `MessagesMenu`>, quiet: { on: bool, from: text, until: text,
vips: list of text (`QuietVips`), recent: list of text (15.4) }, collapsed_scale: f32, expanded_scale: f32,
expanded_width: f32, bounce: bool, bounce_level, screens: list of { id, name, ticked: bool } }`. The weather and *AI button*
entries are built from the weather view (`tools-outside.md`) and `AiButtonView` (`ai-usage.md`).

## Inputs and outputs

All messages are in the area `Overlay` of `events-and-effects.md`.

**Events and facts in**

| Message | Sent by | Meaning |
| --- | --- | --- |
| `System(Started)`, `System(Ending)`, `System(Resumed)` | program | step 16 |
| `SettingsChanged(set)` | `storage.md`, account sync | step 16 |
| `FrontWindow { fullscreen, covers_notch, program, maximized, on_notch_display }` | `Screens` | front-window state; `fullscreen` already means on the notch's display; `maximized_browser_here` is `maximized` and `on_notch_display` and `program` in the list of OVL-010, derived in the core; `platform-windows.md` and `platform-linux.md` own how each is found |
| Facts `ShortcutTaken(bool)` (rule 14.4), `ScreenMenu(entries)` (step 13; each entry has the screen's id), `DragStarted`, `SourceChanged(DraggingPosition(bool))`, `SwallowClick(bool)` | `overlay-window.md` | shortcut state, the screens of the right-click menu, a position drag; on `DragStarted` a task card whose `running` is false is put away, also one that waits (step 6.2). While `SwallowClick(true)` is the last value heard, a left-button `Notch::Clicked` does nothing here (it is the release that ends a drag); `false` arrives at the next press |
| "click outside" | `overlay-window.md` step 9 | that step handles `PointerPressed` in this same area: it drops a press on a Holm window, and with a menu open only closes the menu. Every other press calls step 6.2; no message passes |
| `HotKeyPressed`, intent `Notch::Escape` (Escape typed in the notch's own text field; with `NOTCH_KEYBOARD` also Escape on any focused control while the notch holds the keyboard), `KeyboardGone` | `overlay-window.md` | as there. `EscapePressed` comes only from the grab during a position drag and is handled there alone |
| Intents `Notch::PointerEntered { on_ring: bool }`, `Notch::PointerLeft`, `Notch::PointerMoved { x, y }` (desktop coordinates in device-independent px, so that a window that moves or resizes under a resting pointer changes nothing; also sent with `PointerEntered`), `Notch::Clicked { button, target: Option<ClickTarget> }` (`target` is none when no control took the click; the UI also sends `Clicked` with no target for a click on an empty spot of the open notch, which `motion.md` reads itself, and of the screenshot card, step 4.5), `Notch::RowRemovedUnderPointer`, `Notch::CardButton(id)`, `Notch::Measured { share: Option<f32>, open: Option<f32> }` (the content height after each layout of the share view or the open notch, when it changed), `Notch::CardPicture`, `Notch::ToolButton(ToolId)`, `Notch::ClockClicked`, `Notch::PinClicked`, `Notch::CustomizeClicked`, `Menu::Opened`, `Menu::Closed`, `Menu::ToggleMute`, `Menu::Open(PageKey)`, `Menu::Quit` | UI | what the user did |
| Facts `ShareDrag(Over { from_shelf } or Left or Dropped)`, `TargetPicking(Option<{ after_dialog: bool }>)` | `transfer.md` | a drag with files over the notch, sent for files only; target picking by click began or ended. The files themselves stay with `transfer.md` |
| Fact `Popout(Request { kind: PopoutKind, look: PeekLook or MessageLook, length: Option<Ms>, sender: Option<Sender> })` | any area | asks for a peek or message. `Sender { app: Option<MessengerKey>, title }` is set for `Message` and `OtherApp` and is what the exceptions of 15.3 read |
| Fact `Card(Request { kind: CardKind, id: u64, look, buttons, auto_hide: Option<Ms>, waits: bool, running: bool, line: Option<(PeekLook, Ms)> })`, `CardDone(kind, id)` | any area | asks for, updates or ends a task card. The area picks `id`; `line` is the peek shown instead while the slot is busy (step 4.2). `FirstStart` carries the `first.*` messages that `first-start.md` shows in a Holm that runs: one card per cause, `waits` true, `running` false, button *Close* (id 0), which sends `CardDone`; `StoreOffer` is the Store question of `first-start.md`, a card with `waits` true, `running` false, no `auto_hide`, no `line` and two buttons (`first.store-offer`: *Use it* and *Start new*; `first.store-both`: *Use the Store data* and *Keep this data*); a button sends `StoreAnswer(bool)`, closing it answers nothing. `SaveFailed` is used for every data message of `storage.md` S6 (failed load or save): `waits` true, `running` false, buttons as `storage.md` S6 rule 4 plus *Close*. `AiConsent` (`ai-usage.md`) has the buttons *Allow* (id 0, main) and *Not now* (id 1), `auto_hide` 15 s, `waits` and `running` false. `friends.md` uses `FriendRequest` for all its cards. `stays` is set on screenshot *Copy text* and Handy *Get Handy*. A look may hold one clickable picture (chat, screenshot) |
| Fact `CloseNotch { stay_closed: bool }` | `tools.md`, `tools-outside.md`, `hub.md`, `update.md` (a click on the update row), `ai-usage.md` (the AI button), `notifications.md` (a message row, a drive row), `media.md` (a click that opens the player, `stay_closed: false`) | closes the notch: something was opened from it (W8) |
| Fact `SleepMenu(Option<{ left: Option<minutes>, chosen, moon }>)` | `media.md`, at `Started` and on each change | the Sleep timer entry of the menu (step 13) |
| Fact `MessagesMenu { shown, muted: Vec<MessengerKey>, hint: Option<{ text, clickable }> }` | `notifications.md` | the Messages submenu (step 13) |
| Fact `OpenNotch` | any area, from a click or a menu entry | opens the closed notch on home, as a click does (step 5.2), with the refusals of step 5 except "a menu is open" (the menu that sends it may still be open); nothing while it is open |
| Fact `RunningLook { wash, accent, dark, instrument, .. }` | `look.md`, once at start | `Pick` reads `instrument` (the layout) |
| Fact `AnimationsInForce(bool)` | `motion.md` | hover growth (step 2.8) |
| Fact `VolumeChanged { level, muted }` | `media.md` | sent only when its step V2 wants the volume view: not for Holm's own slider, not for a change of output |
| Facts `SourceChanged(..)` | the areas behind each source | one variant per field of `Sources`; `Timer` and `FocumonLive` are heard by `media.md` too (equalizer, MED-008). `choosing_place` (`tools-outside.md`): while true, main of the open notch is the weather place field |
| Fact `PhoneLink(Option<Expiry>)` | `transfer.md` | phone view |
| Fact `Busy(bool)` | `transfer.md` | the Beam slot is taken |
| Fact `CallsBusy(bool)` | `streams-and-calls.md` | an invitation or a call waits for its answer |
| `Timer(Overlay(Hover))`, `Timer(Overlay(Leave))`, `Timer(Overlay(Slot))`, `Timer(Overlay(Volume))`, `Timer(Overlay(Card))`, `Timer(Overlay(Download))`, `Timer(Overlay(ShareEnd))`, `Timer(Overlay(Refresh))` | scheduler | see *Steps* |

**Effects and facts out**

| Message | Meaning |
| --- | --- |
| view update `NotchView` | the fields listed under *Types*; the whole type is listed in `view-models.md`, View updates |
| fact `ShapeTarget { w, h, radius, ear, scale, animate: bool, hover: bool }` (`motion.md` calls `radius` and `ear` `r` and `ears`) | heard by `motion.md`, which moves the springs (step 2.10) |
| fact `NotchCanShow(bool)`, `TaskCardBusy(bool)` | heard by `transfer.md`, `chat.md`, `friends.md`; `NotchCanShow` also by `tools-outside.md`, `TaskCardBusy` also by `update.md`. `NotchCanShow` is false while hidden for fullscreen, while `HideNotch` is in force (step 14.4, also with the notch opened by shortcut), or while a card slot is taken; `TaskCardBusy` is true while a card slot is taken |
| facts `NotchReady`, `NotchOpened`, `AiPageShown(bool)` | heard by `hub.md` (`NotchReady` once, after the first shape at start; `NotchOpened` on each opening), `notifications.md` and `media.md` (`NotchOpened`) and `ai-usage.md` (the open notch began or stopped showing `Tool(Ai)`, however it got there) |
| fact `PageShown(Page)` | heard by `tools.md`, `media.md`, `tools-outside.md`; sent on every change of the page the open notch shows (`Home` when it closes) |
| fact `ShareView(bool)` | heard by `update.md` and `tools-outside.md`; true while `sharing` or send-target picking (rank R2), sent at each change |
| fact `NotchSpot(Open, ClosedRoom or Elsewhere)` | heard by `winter-and-verity.md`; sent on every change. `Open`: the open notch is on screen. `ClosedRoom`: the closed notch is on screen and step 2.5 adds Verity's 24 px. Else `Elsewhere` |
| fact `MessageHeard` | heard by `winter-and-verity.md`; sent for a `Popout` of kind `Message` whose quiet-hours and *Mute pop-outs* columns both say `Show` (the fullscreen column is not asked), also when step 3.2 then drops it; not for `OtherApp` |
| facts `PopoutShown(kind, sound: bool)`, `PopoutRefused(kind, why: Refusal)` | heard by the area that asked; `sound` is false for `ShowNoSound` |
| facts `CardShown(kind, id, sound: bool)`, `CardRefused(kind, id, why: Refusal)`, `CardAnswered(kind, id, Button(n) or Picture, UserAct)` (the `UserAct` of the click that pressed it), `CardTimedOut(kind, id)`, `CardDismissed(kind, id)` | heard by the area that asked (`TimerDone`, `Reminder` and `WipeFailed`: `tools.md`, which needs nothing from the answers to `WipeFailed`). `CardShown` is sent when the card is first drawn; `CardDismissed` when a click outside, a drag of the notch or hiding the notch put it away unanswered. A queued card gets none of these until it shows or ends |
| fact `CardVisible(kind, id, bool)` | heard by `transfer.md`; sent for a `PhoneQuestion` card, after it was asked for, on every change between drawn and not drawn: true when drawn (first time, back from the queue, back after fullscreen), false when another card takes the slot, when it goes back to the queue, or in state Hd (`transfer.md` H.8 counts the 60 s of BEA-021 with it) |
| fact `StoreAnswer(bool)` | heard by `Data` (`first-start.md`); sent instead of `CardAnswered` when a button of a `StoreOffer` card is pressed; `true` takes the Store data. Closing the card sends nothing |
| fact `Closed(how)` | heard by `tools.md` (save notes), `hub.md` (show held achievements), `overlay-window.md` (give the keyboard back, hide when hidden by choice), `media.md`, `tools-outside.md` |
| fact `ClosableOpen(bool)` | heard by `overlay-window.md` step 9 (click watch) |
| fact `NotchVisibility(Shown, HiddenFullscreen or HiddenByChoice)` | heard by `overlay-window.md`, which shows, hides and fades the window, and by `ai-usage.md` and `media.md`; sent once at `System(Started)` (`HiddenByChoice` with `HideNotch` on) and on every change between these three (the open notch reached from hidden-by-choice is `Shown`; `HiddenByChoice` is sent when it has closed and nothing needs the notch on screen) |
| fact `ClosedMediaShown(bool)` | heard by `media.md`; true while `Pick` gives Media, not turned into the slim bar, and the notch is on screen; sent on every change |
| fact `ShareViewEnded` | heard by `transfer.md`; sent when `Overlay(ShareEnd)` fires or a card closes the share view (step 9.3) |
| fact `OpenWindow(Hub(page, Option<ChatTarget>))`, `StartPicker` | heard by `hub.md` and `tools.md`; the target is the friend or group a *Reply* opens |
| `Setting::Set(MutePopOuts, bool)` to target `Disk` | the menu switch |
| fact `SettingsChanged(name, User)` | after each `Setting::Set` of the menu (step 13) |
| `RequestEnd(EndReason)` for *Quit* | the menu entry (`events-and-effects.md`) |
| `Sound(..)` | never from here; each area plays its own sound on `CardShown` or `PopoutShown` (*Steps* 15.5) |

## Steps

### 1. Which view wins (OVL-007)

`Pick` goes down this list and takes the first match:

| Rank | State | Matches when |
| --- | --- | --- |
| R1 | Expanded | `notch` is `Open` |
| R2 | Share | `sharing` or send-target picking |
| R3 | Peek (a card's line), else Task | the pop-out slot holds a peek with `of_card`: Peek; else the card slot shows a card: Task |
| R4 | Phone | `phone_view` |
| R5 | Volume | `volume` is set and its `until` is in the future |
| R6 | Message or Peek | the slot is not `Empty` |
| R7 | Dictation | `dictation` |
| R8 | Call | `call` |
| R9 | Download | `download` and (not `media_playing` or `now - started < 4 s`) |
| R10 | Media | `media_playing` (paused does not count) |
| R11 | Timer | `timer` is set |
| R12 | Focumon | `focumon_live` |
| R13 | Badge | (`unread > 0` and `ClosedNotchMessages`) or `update_available` |
| R14 | Idle | always |

1. A capability the system lacks never sets its source, so it never raises its state.
2. Inside Media: a running timer takes the equalizer's place; the Focumon chip and the message badges sit inside it too.
3. `ClosedNotchMessages` off removes the unread part of R13, never the update part.
4. When the `download` source is set, arm `Overlay(Download)` `Once` at `started + 4 s`; it only makes `Pick` run again.
5. `Pick` runs once after each message or timer, when it and every fact it raised have been handled, if any input changed. If state and size are the same as before, no
   `ShapeTarget` is sent and only changed view parts are redrawn.

### 2. Size of each state (OVL-008, OVL-009, OVL-010, OVL-028, OVL-029, OVL-036)

1. The base size comes from the size table in *Limits*.
2. Heights marked "content" are measured at the width the view is drawn with (Share at 400 px, Expanded at the chosen width),
   after layout of the current page, and rounded up. The UI reports them with `Notch::Measured`; until the new one arrives the
   last one is used (200 before the first).
3. **Slim idle.** With `MiniIdle` on, Idle is 96 x 6, no ears, radius 3. Any other state, and a due microphone or camera dot
   (`Privacy` on and `mic_in_use` or `camera_in_use`), gives the normal size back.
4. **Slim over browsers.** With `HideOverBrowsers` on and `maximized_browser_here`, the states Idle, Badge, Media, Timer and
   Focumon become the slim bar. Calls, dictation, downloads, pop-outs, cards, share, phone, the open notch, and every state
   while a sensor dot is due keep their size. The list of browser program names is the one in OVL-010; `platform-*.md` own
   reading the name; the list and the matching are in the core.
5. **Additions.** With `AiUsage` and `AiRings` on and ring data present, add 48 px per ring in Idle, Media, Badge, Timer,
   Focumon, Call and Dictation. Ring order: the first two present of Claude, Codex, Cursor; first left, second right; a single
   one right. Cursor is present only with a percentage; Claude and Codex also without one. With `ShowVerity` and
   `VerityInClosedNotch` on, add 24 px in Idle, and in Media while `timer` is not set (`winter-and-verity.md` V5; conflict 9). Badge logos (Media width) count only while `ClosedNotchMessages` is on; the Badge width does not grow with them. Neither addition in the slim bar, and rings not while hidden for
   fullscreen. `ai-usage.md` owns the ring data, `winter-and-verity.md` Verity.
6. **Privacy dots.** With `Privacy` on: orange `#FF9F0A` for the microphone and green `#30D158` for the camera, 7 px, in their
   own column at the right of the closed content, 12 px from the edge; both together side by side, orange first, 4 px apart.
   In Badge they are the last item of the badge, 8 px right of the logos and 10 px from the edge. Every closed state draws them, pop-outs, cards, share and phone views included; never the open notch.
   The dots never change the width or height of a state; their column lies inside it.
   The line that announces a newly started app is a peek of `notifications.md` (its step P2), not of this document.
7. **Scale.** Expanded uses `ExpandedScale` and `ExpandedWidth`; every other state, cards, share and phone views included, uses
   `CollapsedScale`. Clamping and the fallback from the old single
   `Scale` value belong to `storage.md`; this document uses the values it gets.
8. **Hover growth.** While the pointer is over a closed notch that may open (5.1) and `AnimationsInForce` is true, add +8 width, +2 height, +1 radius and
   multiply the scale by 1.03. The slim bar grows by the same amounts and keeps its slim form.
9. **Idle clock.** The closed idle view shows the time `HH:mm` in Inter SemiBold 11 px, colour `dim`, left aligned 14 px inside
   the left straight side of the 150 px shape and centred in its height of 30. What replaces it (weather, Focumon chip) is in
   `tools-outside.md`.
10. **Shape target.** Sent when the five values change. `animate` is false for W11, W12, a change of `CollapsedScale`, `ExpandedScale` or `ExpandedWidth`
   (from the menu, the Holm window or sync) and the first target after start, true for all others. `hover` is true if the only change is the hover growth coming or going.
   `motion.md` M4 derives the kind of movement from these.
11. **Order at the right end** of the closed notch, from the edge inwards: the privacy dots (2.6), the right ring, then the
   view's own content, whose right end holds, from left to right, the idle status item (bell or shelf, `tools.md` H1), the VPN
   lock (`notifications.md`) and Verity. The status item and the lock change no width or height. The lock is there while
   `NotifyView.vpn` is present: 10 px, U+E72E, `Dim`, 8 px left margin (TLA-027). The privacy dot column stays to its right; the slim
   bar draws no lock.

### 3. The pop-out slot and the volume view (OVL-022, OVL-023, OVL-025)

1. A `Popout` request first goes through `Silence` (step 15). `Wait` (only `Shortcut`) puts it in the card queue (step 4.7).
   Any verdict other than `Show`, `ShowNoSound` and `Wait` ends here with `PopoutRefused(kind, Silenced(verdict))`.
2. It is then dropped, not queued, if the notch is hidden for fullscreen, hidden by choice, or `Open`, also where the silence
   table says `Show` (`TransferLine`; that `Show` matters only for the card). The area gets `PopoutRefused(kind, Silenced(verdict))`.
3. Otherwise it replaces whatever is in the slot. A peek lasts its `length` or 3 s, a message 5 s, the update message 8 s.
   The area gets `PopoutShown`, also while a card shows: the
   peek or message is then not drawn (rank R3) and is seen only if the card goes before `until` (as 2.10.1). The slot's `number` rises by one. `Overlay(Slot)` is armed `Once` at `until` with tolerance 0. When it fires, the slot becomes `Empty`.
4. There are two `PopoutKind`s for updates. **Update offer:** the update message also waits while the notch is hovered, while
   a card or any peek or message shows, while sharing, or while `Busy(true)`; it is refused then with `PopoutRefused(UpdateOffer, Busy)`, and `update.md` asks again after its
   next check that offers a release. Quiet hours and *Mute pop-outs* do not stop it. `update.md` counts "once per version and
   run". **Update note:** an update refusal or failure is a message of 8 s with the text `update.md` gives. It shows the download
   symbol (U+E896) and that text as its only line, no second line (as 2.10.1). It follows steps 2
   and 3 only (dropped while hidden for fullscreen, hidden by choice or `Open`); hover, a card, sharing, quiet hours and *Mute
   pop-outs* do not stop it. The view keeps which kind the message is. Every left click on the closed notch, also on
   a message, opens it (step 5.2, as 2.10.1). On an *update offer* the UI sends `Ui(Update(UpdateClicked))` first and then
   `Notch::Clicked` with no target; on an *update note* or another message it sends only `Notch::Clicked`.
5. **Volume.** `VolumeChanged` sets `volume.until = now + 1.6 s` and re-arms `Overlay(Volume)`; when it fires, `volume` is cleared. Dropped while hidden for
   fullscreen or by choice (the notch opened by shortcut is not hidden: state XO counts as `Open`). While `Open`, the volume
   shows inside the open notch (`volume_inline`) only if the status row is not on screen: the large clock shows, or `HomeHidden`
   holds status and no tool page is open (step 10.5). `volume` keeps its `until` there, so the bar shows after closing if time
   is left. `VolumeChanged` is sent only when a pop-out is due (outside change or a key Holm handles); a further one while the
   view shows pulses it.
6. Layouts, texts and pixel sizes of peek, message and volume are those of OVL-022, OVL-023 and OVL-025; `widgets-and-text.md`
   draws them. `PopoutKind::Status` is every peek about the state of the computer or of Holm that no other silence row names
   (music paused for a call, battery, Bluetooth); `ToolLine` is every answer to the user's own action ("Can't open ...", "Copied").

### 4. The card slot (OVL-024; card state table)

A **queue kind** is one whose row in the table of 4.2 says queued: `TimerDone`, `Reminder`, `FriendRequest`, `PhoneQuestion`,
`DiskWarning`, `SaveFailed`, `WipeFailed`, `FirstStart`, `StoreOffer`, `AiConsent`.

1. A `Card` request with the `(kind, id)` of the card in the slot or of a queued one replaces its content in place: no other
   card is told anything, no sound, the open notch is not closed, and the auto-hide starts again from the new request (in state Hu it runs on from now, without a new `CardShown`; in state Hd
   it stays stopped and runs its new full length when the card is drawn again). A Hu card updated to waiting or running goes to Hd. Any other
   request goes through `Silence`: `Show` and `ShowNoSound` continue; `Wait` queues it (4.7); `RunOutUnseen` continues with the
   card not drawn: its auto-hide runs (state Hu; a return in time shows the rest); a waiting or running card has none and is in
   state Hd. A card keeps the verdict of its request, sound flag included: a queued one is not judged again when it shows. `Decline`, `DropCounted` and
   `DropUncounted` answer `CardRefused(kind, id, Silenced(verdict))` (the area then declines on its side, as BEA-011 and CAL-002 say).
2. One card at a time. The new card replaces the current one (which gets `CardTimedOut`) unless the current one waits for a
   decision (`waits`) or shows running work (`running`), or both are queue kinds. A card with an auto-hide (a friend request or
   reminder card too) is not "waiting": a card of another kind replaces it with `CardTimedOut`, and what it asked stays on its
   page as after a time-out. Otherwise the slot is busy, and the new one gets the row of its kind.
   Its `line`, if any, goes into the pop-out slot as a peek with `of_card` and is drawn over the card for its length (rank R3); the card stays
   in its slot and its auto-hide keeps running. The line needs no verdict of its own (the card's was `Show` or `ShowNoSound`), is
   dropped by 3.2 and raises no `PopoutShown` or `PopoutRefused`.
   Exceptions:
   - A `Call`, `StreamOffer` or `CallWait` request always takes the slot: a replaced card that is of a queue kind, waits or
     runs goes back to the head of the queue (a waiting `FriendRequest` too, CAL-014), any other replaced card gets
     `CardTimedOut`. These three are refused only by a silence verdict, so `CallWait` never reaches the table below.
   - A `Usb` or `DownloadDone` card never replaces a card of another kind or another id, and none shows over the share view:
     the slot counts as busy (NTF-013, NTF-020).
   - A `Message` card (chat) is refused with `CardRefused` while the notch is `Open`, hidden or behind a fullscreen app, while
     the share or phone view shows, or while a card of another kind shows; it never closes the open notch (CHT-027). A newer
     `Message` card replaces the one shown.
   - A new `Achievement` card replaces the held or showing achievements card; it gets no `CardRefused` and the old one no
     `CardTimedOut`. One that comes while the notch is `Open` is held until it closes (step 7, point 3).

   | New kind | Peek `line` | Then |
   | --- | --- | --- |
   | `TimerDone` | "Timer done · {length}", 8 s | ends with `CardRefused` if the line shows; queued if it could not |
   | `Reminder` | the reminder text, 10 s | queued |
   | `FriendRequest` | "{name} wants to be your friend", 4 s | queued |
   | `Achievement` | heading and first title, 5 s | ends with `CardTimedOut` (`hub.md` forgets the unlocks; the page has them) |
   | `DownloadDone` | "Downloaded {name}", 3 s | `CardRefused` |
   | `Usb` | its `line`, if it has one (eject result) | `CardRefused` |
   | `PhoneQuestion`, `DiskWarning`, `SaveFailed`, `WipeFailed`, `FirstStart`, `StoreOffer`, `AiConsent` | none | queued |
   | every other kind | none | `CardRefused` |

   `CardRefused` in this table carries `Busy`. A queued request is told nothing until it shows or ends.

3. A card that takes the slot and may be drawn (step 4.8) replaces the pop-out slot (`Empty`) and the volume view, and closes the
   open notch by the closing rule (step 7, way W10), also under the pointer and also when the share view keeps it from being
   drawn (9.3). It sends `CardShown` when it is first drawn. A shortcut may open the notch over a card; the card's auto-hide keeps
   running underneath.
4. Auto-hide: none while `waits` or `running`. Otherwise `auto_hide` or 5 s, a value outside 4 to 60 s is brought to the nearer
   end, and `Overlay(Card)` is armed `Once`. When it fires and the pointer is on the card (`pointer_over` while
   the card is what is drawn; a pointer on the open notch over it does not count), it is armed again for the whole
   length; otherwise the card goes with `CardTimedOut`.
5. A button gives `CardAnswered(kind, id, Button(id of the button))` (a `StoreOffer` button gives `StoreAnswer` instead and
   empties the slot the same way), a click on the picture of a chat or screenshot card `Picture`; both
   empty the slot, but a button marked `stays` leaves the card in it, and its auto-hide keeps its old end. A left
   `Notch::Clicked` with no target while a screenshot card is drawn (a click on an empty spot of it) empties
   the slot and sends `CardDismissed` (TLB-029).
   `CardDone(kind, id)` from the area empties it, or takes the request out of the queue.
6. While the slot is taken, `NotchCanShow(false)` and `TaskCardBusy(true)`.
7. **Queue.** `waiting` is first in, first out, without ranks. It is drained at the end of a turn only (the root of `holm-core` calls this area once after the message and every
   fact it raised, the same call that runs `Pick`, step 1.5; so a `CardDone` followed by a new request of the same area hands the slot to that request): if the card slot
   and the pop-out slot are empty, the share view does not show and the notch is closed and not behind a fullscreen app, the
   held achievements card, else the oldest entry, is taken out and shown. On a hidden-by-choice notch only the oldest entry
   whose verdict by the silence table is `Show` now is taken (so a transfer card that another card pushed back comes back);
   the others stay. a `Wait` pop-out takes the pop-out slot of step 3, so the next entry
   waits until that slot is empty. Entries leave only so, or by `CardDone`.
8. **Drawn or not.** A card in the slot may be drawn unless a fullscreen app is in front (state Hd or Hu), or its verdict was
   `RunOutUnseen` and `HideNotch` is in force. The share view and the open notch only cover it (ranks R1, R2).

### 5. Opening (OVL-012, OVL-013)

Hover and click opening is refused while a card, the share view, the phone view or the colour picker shows, during a position
drag, while a menu is open, while hidden for fullscreen, and (for hover) while hidden by choice or while the stay-closed point is set. The shortcut
opens over a task card and over the share view (OVL-038); it is refused only while a fullscreen app is in front, the phone view
or the colour picker shows, or during a position drag.

Every way of opening disarms `Overlay(Hover)`; so does `Menu::Opened`. Opening empties neither the pop-out slot nor the volume
view: they are not drawn while open and show again after closing if their time is not over (as 2.10.1).

1. **Hover.** `PointerEntered` grows the notch (2.8) and arms `Overlay(Hover)` `Once` 140 ms, tolerance 0. `PointerLeft`
   before it fires disarms it and shrinks back. When it fires with the pointer still over the notch: open. If the pointer
   entered over a ring (`on_ring`, as sent at entry; moving onto a ring later does not count), the page is `Tool(Ai)`, also if its button is hidden.
2. **Click.** A left click on the closed notch opens at once, disarms `Overlay(Hover)` and clears the stay-closed point. A left
   click on a ring (`target` is `Ring`) opens `Tool(Ai)`; any other left click, also on a peek or message, opens home. A right click on a ring or anywhere opens the menu (step 13).
3. **Shortcut.** `HotKeyPressed` while closed opens; while open closes (W3). This document applies the filter of the
   opening rule above.
4. Opening sets `notch = Open`, sends `ShapeTarget`, `ClosableOpen(true)`, arms `Overlay(Refresh)` `Every(500 ms)` if it is not armed (step 10.6), and, when
   hidden by choice, `overlay-window.md` shows the window with its fade (OVL-040).

### 6. Closing triggers (OVL-014, OVL-016)

1. **Pointer leaves.** `PointerLeft` arms `Overlay(Leave)` `Once` 300 ms. `PointerEntered` disarms it. When it fires it is armed
   again for 300 ms while a menu is open, while `typing`, or while a slider is dragged; otherwise it closes (W1). `Notch::RowRemovedUnderPointer` sets `ignore_leave_until = now + 250 ms`. Never for a
   pinned large clock, and never for a notch hidden by choice opened by the shortcut. A `PointerLeft` before
   `ignore_leave_until` is ignored.
2. **Click outside.** From `overlay-window.md`: closes the open notch (W2), empties the slot, the volume view, and a card whose
   auto-hide runs, also on a notch hidden by choice. A card that waits or shows running work stays; a pinned large clock stays.
   `DragStarted` is stronger: it puts away every card that does not show running work, also one that waits. A card put away
   either way gets `CardDismissed`.
3. **Escape and keyboard gone.** `Notch::Escape` closes (W4). `KeyboardGone` closes (W5) if the pointer is outside.
4. `ClosableOpen(bool)` is true exactly while one of these shows: the open notch, a peek or message, the volume view, a card whose
   auto-hide runs, or the notch shown while hidden by choice.

### 7. The closing rule (OVL-050, OVL-015)

Every way of closing runs `close(how)`. The ways: W1 pointer leave, W2 click outside, W3 shortcut, W4 Escape, W5 keyboard
gone, W6 share view, W7 target picking, W8 opening a window or app from the notch, W9 phone view, W10 a new card, W11 colour
picker, W12 fullscreen app.

1. Fact `Closed(how)`: `tools.md` ends typing and saves notes at once; `overlay-window.md` gives the keyboard back (a position
   drag goes on; it ends by its own table).
2. Page becomes `Home`: tool reset, large clock, pin and customising ended.
3. A held achievements card is judged again (15.1) with `fullscreen` taken as false, since it came while the notch could show
   it. Not `Show`: `CardRefused(Achievement, id, Silenced(verdict))`. Else it stays held and 4.7 takes it before the queue, so
   after a new card that caused the close, or after fullscreen.
4. Privacy dots are recomputed from the sources.
5. `notch = Closed` (`HiddenByChoice` with `HideNotch` in force, `HiddenFullscreen` for W12); disarm `Overlay(Leave)`, `Overlay(Hover)`, and `Overlay(Refresh)` unless a call keeps it (step 10.6); `ClosableOpen` recomputed.
6. `ShapeTarget` as 2.10.
7. Only for W8 with `stay_closed: true` (`CloseNotch`, `Menu::Open`, or the Chats and Settings buttons, step 11.3) and only if
   `pointer_over`: store the last pointer position as the stay-closed point. This point of the rule also runs for a `CloseNotch`
   that finds the notch already closed; the rest of `close` does not run then. It is cleared by a `PointerMoved` more than 3 px away from it or by any click on the notch.
   Each sender chooses the flag: every opening of the Holm window (`hub.md` S2.1) and web search send `true`. A W8 with
   `false` sets no point.
8. With `HideNotch` in force (step 14.4): if nothing that needs the notch on screen shows (card, phone view, share view), `overlay-window.md`
   hides it with its fade; otherwise it hides when the last of these ends.
9. No memory is returned on closing (UPD-015 is not built); this step only sends `Closed`.

### 8. Fullscreen (OVL-011)

1. `FrontWindow { fullscreen: true }` for the notch's display: `close(W12)` if open, empty the slot and the volume view, set `notch = HiddenFullscreen`, `NotchCanShow(false)` (`overlay-window.md` ends a position
   drag by itself on the visibility change). A card already showing stays in its slot
   but is not drawn (state Hd); its auto-hide is stopped and starts again with its whole length when shown. A card that arrives
   during fullscreen with verdict `Show` also goes to Hd. The queue stays.
2. `fullscreen: false` (also after switching away): `notch = Closed` (or `HiddenByChoice` with `HideNotch` in force, step 14.4), shown in its closed
   form, page `Home`. The card in the slot shows first, if it may be drawn (4.8), then the queue (4.7).
3. On Windows the check runs on every front-window change and on `Overlay(FrontWindow)` every 1.5 s, tolerance 0
   (`overlay-window.md` alone arms it and handles its firing); on Linux
   only on the backend's event (LNX-007). The same event serves step 2.4 and NTF-005 (`notifications.md`).

### 9. Share view and phone view (OVL-026, OVL-027)

1. **Share.** `ShareDrag(Over)` closes the open notch (W6), sets `sharing` and arms `Overlay(ShareEnd)` `Once` 3 s, again on
   each further `Over`; it is ignored while the Beam slot is taken (`Busy`) or `CallsBusy` is true, the phone view shows, or `from_shelf` is true.
   `Left` arms it at 250 ms. `Dropped` ends `sharing` and picking at once, disarms the timer and sends no
   `ShareViewEnded` (`transfer.md` got the drop itself). `Left` and `Dropped` do nothing while neither `sharing` nor picking is
   set, so they arm nothing after an ignored `Over`. When it fires, both `sharing` and picking end and `ShareViewEnded` is sent (the
   `TargetPicking(None)` that may follow changes nothing). A shortcut that opens the notch over the view leaves these timers
   running; the notch stays open when the view ends.
   **Picking by click** (`TargetPicking(Some)`, W7) uses the same view. `Notch::PointerLeft` arms `Overlay(ShareEnd)` at
   900 ms, or 12 s if `after_dialog`; `PointerEntered` disarms it, and after that a leave arms 900 ms. If the pointer is not on
   the notch when picking begins, it is armed at once with 900 ms or 12 s. These two lengths are owned here. `TargetPicking(None)` ends the view.
2. **Phone.** `PhoneLink(Some(expiry))` closes the open notch (W9) and sets `phone_view` until `PhoneLink(None)`. The lengths
   (10 min, 15 s after delivery) belong to `transfer.md`. While `phone_view` is set, also under a card, nothing opens the notch. Only a card or the share
   view of picking by click covers it (a drag is refused, 9.1). With `HideNotch` on, the notch stays visible while it shows and hides by 7.8 after.
3. **A card and these views.** A card of kind `FileOffer`, `PhoneQuestion`, `StreamOffer` or `Call` that takes the slot ends
   `sharing` and picking and sends `ShareViewEnded`. Any other card takes the slot behind the share view (R2 above R3), in state S,
   W or R: its auto-hide runs, and it is drawn, with `CardShown`, when the view ends; if it times out before that, the area
   gets `CardTimedOut` and no `CardShown`. A card covers the phone view (R3 above R4). The colour
   picker is a window of its own and changes nothing for cards.

### 10. The open notch's sections (OVL-031)

1. Six sections, default order top to bottom: tools, main, today, live, shelf, status. `HomeSections` gives the order,
   `HomeHidden` hides tools, today or status, `HomeSwapped` mirrors main, today or status. `storage.md` repairs unknown or
   missing names.
2. Main is the weather place field while `choosing_place`, else the player if `player_shown`, else clock and weather. Today
   shows only with the clock.
3. Rows inside live, fixed order: quiet-hours note, "Clear all", messages, download, send-later, USB drives, call, privacy,
   timer. Each area gives its rows; this document only orders them.
4. `NotchView.sections` lists the sections that are switched on; the UI, which has the rows of each area, gives one with nothing
   to draw no room. Gaps 12 px, collapsed at the top and next to the bar or the status line.
5. While a tool is open the bar shows even if hidden, and status stays.
6. `Overlay(Refresh)` every 500 ms, tolerance 0, rebuilds the live texts and the call time. It is armed exactly while the notch
   is `Open`, or `call` is set and the notch is on screen, and disarmed when neither holds.

### 11. Tool bar and tool pages (OVL-032)

1. Default order: notes, reminders, calculator, search, chats, totp, clipboard, mixer, ai, color, beam, settings. `HomeTools`
   orders, `HomeHiddenTools` hides.
2. A button shows if its switch is on, the system offers it (capability), and it is not in `HomeHiddenTools`. The AI tool button
   (`ai`) depends on `AiUsage` and the start page only; the AI button beside the volume is independent of `AiUsage`
   (`ai-usage.md` step 17). A missing clipboard watch hides nothing (the page says so).

   | Buttons | Switch | Capability (`platform-windows.md`, `platform-linux.md`) |
   | --- | --- | --- |
   | notes, reminders, calculator | `Notes`, `Reminders`, `Calculator` | – |
   | search, totp, clipboard | `WebSearch`, `Totp`, `ClipboardHistory` | – |
   | mixer | `AppVolume` | volume per app |
   | ai | `AiUsage` | – |
   | color | `ColorPicker` | picking a colour from the screen |
   | beam | `AirDrop` | – |
   | chats, settings | none | – |
3. Nine buttons open a page in place of main, today, live and shelf (the content of the `beam` page is `transfer.md` D.9); a second click returns `Home` and sends only `PageShown(Home)`,
   no `Closed` (`tools.md` saves when the page leaves the note). Chats and Settings run `close(W8)` with `stay_closed: true` and `OpenWindow(Hub(..))`. Color runs `close(W11)` and
   `StartPicker`. A click on a today card (TLA-032) sends `Notch::ToolButton(Reminders)` or
   `(Notes)` and opens that page; on it, a click on an open page does not return home.
4. More than 9 visible buttons: tighter margins (`widgets-and-text.md`). No visible button: no bar.
5. If the open tool's button disappears, the page returns `Home`, except `Tool(Ai)` while `AiUsage` is on.
6. Notes, reminders, calculator (field mode) and search focus their field at once (`overlay-window.md` S4 `Offered`).
7. With `ShowVerity` on, the texts of the tool row beside the clock (time and weather) keep 44 px free to their left (8 px otherwise), and the tool row is
   at least 32 px high; it is Verity's floor (`winter-and-verity.md` V2). The UI knows this from `DecorView.verity_room`
   (`winter-and-verity.md`, *Inputs and outputs*).

### 12. Large clock and pin (OVL-035)

1. `ClockClicked` on home sets `BigClock { pinned: false }`. A click on the digits returns `Home` unless pinned or customising.
   `CustomizeClicked` starts customising, and a second one ends it. The digits and
   `ClockClicked` both arrive as `Notch::ClockClicked`.
2. `PinClicked` toggles the pin. Pinned: no close by W1 or W2; the shortcut (W3) closes. Unpinning with the pointer outside arms
   `Overlay(Leave)`.
3. The pin is never stored; every `close` ends it.

### 13. Right-click menu (OVL-037)

1. The entries and their order are those of OVL-037, built complete before the menu is shown; the display list comes from
   `overlay-window.md`. What an entry sends:

   | Entry | Sends |
   | --- | --- |
   | *Timer* lengths, *Pause*, *Resume*, *+1 minute*, *+5 minutes*, *Stop* | `Tools::TimerStart(min)`, `TimerPause`, `TimerResume`, `TimerAdd(min)`, `TimerStop` |
   | *Sleep timer* | step 13.4 |
   | *Beam text* › *Beam copied text…* (off with `AirDrop` off; `BeamText` off does not disable it, BEA-017) | `BeamText(clipboard)` of `transfer.md` |
   | *Beam text* › *Beamed text goes to the clipboard* (check) | `Setting::Set(BeamText, bool)` |
   | *Receive with copied code*, *Receive from phone…* | `ReceiveWithCode`, `ReceiveFromPhone` of `transfer.md` |
   | *Mute pop-outs* (check) | `Menu::ToggleMute` |
   | *Friends and chat…*, *Wi-Fi and speed test…*, *Settings…*, *Customize* › *Start page…* | `Menu::Open(PageKey)` (chat, network, the first settings group, start page of `hub.md`): runs `close(W8)` with `stay_closed: true` if open (step 7, point 7), then `OpenWindow(Hub(page, none))` |
   | *Customize* › *Messages* (`features/notifications.md` NTF-008) | from `MessagesMenu`: "Show messages" (checked = `shown`), a check box per messenger (checked = not in `muted`; disabled while `shown` is false) and, if `hint` is set, its line (a click only if `clickable`). The entries send the `Notify` intents `ToggleMessages`, `ToggleMuted(key)`, `OpenAccessSettings` |
   | *Customize* › *Quiet hours* (NTF-011), *Weather* (TLB-005) | `Setting::Set` of the member named there. *Place: X…* / *Choose the place…* sends `Outside::WeatherClicked`, *Use approximate location* sends `Outside::UseApproximateLocation`; labels and greying come from the weather view's `menu` (`tools-outside.md`) |
   | *Customize* › *AI button* | step 13.5 |
   | *Customize* › *Collapsed size*, *Expanded size*, *Expanded width* (OVL-036), *Bounce* (OVL-019: Subtle, Normal, Lively; off with `Bounce` off) | `Setting::Set` of `CollapsedScale`, `ExpandedScale`, `ExpandedWidth`, `BounceLevel` |
   | a display | `Notch::ChooseScreen(id)` of `overlay-window.md` |
   | *Quit* | `Menu::Quit`: effect `RequestEnd` |

   After a `Setting::Set` from this menu this area raises `SettingsChanged(name, User)` itself.

2. `Menu::Opened` sets `menu_open` and disarms `Overlay(Hover)`; the notch keeps its state and `overlay-window.md` does not raise it. `Menu::Closed` with the
   pointer outside arms `Overlay(Leave)` unless typing.
3. Receive entries and *Beam text* are disabled with `Beam` (`AirDrop`) off. "Mute pop-outs" is a check box bound to
   `MutePopOuts` (step 15); the settings page binds the same setting, so a change in either shows in both at once.
4. The Sleep timer entry is built from the fact `SleepMenu` of `media.md` (none: no entry; `left`, the minutes left, where 0 reads "< 1 min"; `chosen`, the ticked length; `moon`, the
   switch); its entries send the `Media` intents `SleepPicked` and `MoonSwitch`.
5. *Customize* › *AI button*: the five services, `AiButtonView.last_program` if present, "Choose app…", "Off"; each sends
   `Ai::Intent::Choose`. The AI button itself is drawn from `AiButtonView` and sends `Ai::Intent::AiButton` (closes the notch).
6. A right click on Verity opens her menu (*Feed Verity*, *Pet Verity*; `winter-and-verity.md` V9), not the notch menu;
   `Menu::Opened` and `Menu::Closed` apply to it.

### 14. Hidden by choice (OVL-040)

1. With `HideNotch` in force (point 4), the closed notch is `HiddenByChoice`: not on screen, no hover. Only the shortcut opens it; it fades in
   over 160 ms and out over 220 ms (cubic ease-out), at once with animations off (`motion.md`).
2. Opened this way it does not close by leaving; a click outside, the shortcut or Escape closes it, and 7.8 hides it again.
3. While hidden: peeks, messages and volume are dropped. Switching the setting `HideNotch` on or off dismisses a card that has an
   auto-hide, running or stopped (`CardDismissed`); a waiting or running one (transfer, stream offer) stays. A change of
   `ShortcutTaken` dismisses nothing. A card request gets its verdict of the silence table, also while the shortcut has the
   notch open: only a `Show` card is drawn, `Wait` cards queue until `HideNotch` is off or the shortcut is taken. A drawn card, the phone view
   or the share view makes the notch visible (`NotchVisibility(Shown)`, the fade of 14.1); when the last of them ends it is
   `HiddenByChoice` again.
4. If the shortcut is `Taken` (`overlay-window.md` step 10), the notch behaves as with `HideNotch` off, hover included, until the
   next start or a successful new shortcut. *`HideNotch` in force* means: the setting is on and the shortcut is not `Taken`.
   Everywhere in this document that moves the notch to or from hidden-by-choice means this.

### 15. Silence (NTF-010, NTF-011, NTF-028)

1. `Silence::decide(kind, sender, now, context)` gives one `Verdict` per request: `Show`, `ShowNoSound`, `DropCounted`,
   `DropUncounted`, `Wait`, `Decline`, `RunOutUnseen`. `context` is `{ quiet settings, muted, fullscreen, hidden_by_choice }`;
   `fullscreen` is `fullscreen_here`, `hidden_by_choice` is `HideNotch` in force (14.4), also while the shortcut has the notch open.
   `kind` is a `PopoutKind` or a `CardKind`; each variant stands in exactly one row of the silence table, and a variant without
   a row does not compile (the table is an exhaustive `match`). The columns are read in the order fullscreen or hidden, *Mute
   pop-outs*, quiet hours, each only if its condition holds; the first answer that is not `Show` wins, else `Show`.
2. **Quiet now.** `QuietHours` on and both `QuietFrom` and `QuietUntil` read as `h:mm` or `hh:mm` with blanks allowed (hours 0 to
   23, minutes exactly two digits, 00 to 59). Quiet when `from <= t < until`, or across midnight `t >= from or t < until`; equal times are never quiet.
   An unreadable time means never quiet. The computer's local time counts.
3. **Exceptions.** Entries `app:<key>` match the messenger key exactly in any case. Entries `who:<name>` match the name as whole
   words anywhere in the title (the character before and after, if any, is neither a letter nor a digit of any script), in any
   case and alphabet (both sides in Unicode lower case), as literal text. Empty names and other prefixes match nothing.
4. **Recent people** for the menu: up to 8 senders of messages unread now, newest first, each once ignoring case with the newest
   spelling, plus everyone chosen before (the `who:` entries of `QuietVips`).
5. Sounds follow the verdict: an area plays its sound on `CardShown` or `PopoutShown` with `sound: true`. Timer and reminder
   sounds play at once, whatever the verdict. Exception: for `FileOffer` and for a receive by code, `transfer.md` plays the chime
   when the question replaces the Connecting card in place (BEA-022), if that card's `CardShown` said `sound: true`.
6. Open-notch notes (`NotchView.quiet_note`): "Pop-outs muted · right-click to switch back on" when muted (and only that); else, only while quiet now,
   "Quiet until {0}" (the stored end time) or "Quiet until {0} · VIPs still pop out" with exceptions.

**Silence table** (as 2.10.1, decided in R6; *Wait* means held until it can be seen)

| Kind | Variants (P `PopoutKind`, C `CardKind`) | Quiet hours | Mute pop-outs | Fullscreen or hidden by choice |
| --- | --- | --- | --- | --- |
| Messenger message | P `Message` | `DropCounted`, except chosen apps and people: `Show` | `DropCounted` | `DropCounted` |
| Other app's notification | P `OtherApp` | `DropUncounted`, except chosen people: `Show` | `DropUncounted` | `DropUncounted` |
| Friends' chat | P `ChatLine`, `ChatReaction`, `ChatReacted`, `ChatAdded`; C `Message` | `Show` | `Show` | `DropCounted` |
| Friend request or event | P `FriendLine`; C `FriendRequest` | `Show` | `Show` | `DropCounted`; a request stays on its page |
| File offer (`FileOffer`) | C `FileOffer` | `Show` with chime | `Show` with chime | `Decline` |
| Phone question (`PhoneQuestion`) | C `PhoneQuestion` | `Show` with chime | `Show` with chime | `Wait` |
| Own transfer: progress, code, result (`Transfer`) | P `TransferLine`; C `Transfer` | `Show` | `Show` | `Show` |
| Stream invitation | C `StreamOffer` | `Show` | `Show` | `Decline` |
| Call from a friend | C `Call` | `ShowNoSound` | `Show` | `Decline` ("no answer") |
| Own stream invitation or call, waiting (`CallWait`; also the Wayland warning) | C `CallWait` | `Show` | `Show` | `Show` |
| Timer done, reminder | C `TimerDone`, `Reminder` | `Show` | `Show` | sound at once, card `Wait` |
| Disk warning, a failed save or wipe | C `DiskWarning` (`notifications.md` S6), `SaveFailed` (`storage.md` S6), `WipeFailed` (`tools.md` C3) | `Show` | `Show` | `Wait` |
| Download finished, USB drive in or out | P `UsbLine`, `DownloadLine`; C `DownloadDone`, `Usb` | `Show` | `Show` | `RunOutUnseen` |
| Volume, offers for something copied (`CodeOffer`), "Call ended", sleep timer | P `CallEnded`, `SleepTimer`; C `CodeOffer`, `CopyOffer`, `CallInfo` (call and stream notes) | `Show` | `Show` | `DropUncounted` |
| Update offer | P `UpdateOffer` | `Show` | `Show` | `DropUncounted`; `update.md` asks again, the badge counts |
| Update note | P `UpdateNote` | `Show` | `Show` | `DropUncounted` |
| Shortcut taken or changed (`overlay-window.md` steps 10, 11) | P `Shortcut` | `Show` | `Show` | `Wait` |
| Start messages (`FirstStart`), Store offer (`StoreOffer`) | C `FirstStart`, `StoreOffer` | `Show` | `Show` | `Wait` |
| AI consent | C `AiConsent` | `Show` | `Show` | `Wait` |
| Waves, achievements, screenshots, microphone and camera, Caps Lock, internet, VPN, battery, Bluetooth, dictation | P `Wave`, `Achievement`, `Status`, `ToolLine` (answers to the user's own action); C `Achievement`, `Screenshot`, `Dictation` | `Show` | `Show` | `DropUncounted` |

`DropCounted` keeps the count and rows; silence never deletes information (NTF-028).

### 16. Program and settings events

1. `System(Started)`: everything empty, `notch` is `Closed` (`HiddenByChoice` with `HideNotch` on; a `ShortcutTaken(true)` then moves it); send `NotchVisibility`, run
   `Pick`, send the first `ShapeTarget`, then `NotchReady`.
2. `System(Ending)`: run `close` if open (notes are saved through `Closed`); nothing else is kept or sent.
3. `System(Resumed)`: due timers fire through the scheduler; recompute `Pick`.
4. `SettingsChanged` (from any source): read the settings again and recompute. A change of `HideNotch` moves the state as under
   the notch state table; `Privacy`, `MiniIdle`, sizes and the start page need only the recompute. A capability that appears or
   goes is a new source value or a tool button that comes or goes.

### Notch state table

States: C `Closed`, H `Hovering` (hover timer armed), O `Open`, L `OpenLeaving` (leave timer armed), F `HiddenFullscreen`,
X `HiddenByChoice`, XO `Open` reached from X.

| State \ Event | Pointer enters | Pointer leaves | Hover timer | Leave timer | Left click on notch | Shortcut | Click outside | Fullscreen on | Fullscreen off | New card shows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| C | H if opening allowed, else stays | stays | – (not armed) | – | O | O | stays; slot, volume and a card with running auto-hide cleared | F | stays | stays C, card shows |
| H | stays | C, shrinks | O if pointer over, else C | – | O | O | C | F | stays | C, card shows |
| O | stays | L | – | – | page action | `close(W3)` → C | `close(W2)` unless pinned | `close(W12)` → F | stays | `close(W10)` → C |
| L | O | stays | – | re-armed if menu, typing, slider; pinned: O; else `close(W1)` → C | O | `close(W3)` → C | `close(W2)` unless pinned | `close(W12)` → F | stays | `close(W10)` → C |
| F | ignored | ignored | – | – | ignored | ignored | ignored | stays | C (X with `HideNotch`) | by its verdict (15.1), drawn on return |
| X | ignored (Taken shortcut: as C) | ignored | – | – | – | XO | volume, a card with running auto-hide cleared | F | stays | X; only a `Show` card, on screen |
| XO | stays | stays (no leave close) | – | – | page action | `close(W3)` → X | `close(W2)` → X unless pinned | `close(W12)` → F | stays | `Show` card only: `close(W10)` → X |

Other events, in every state where the notch is on screen: `ShareDrag(Over)`, `PhoneLink(Some)` and the colour picker run
`close` (W6, W9, W11) from O, L and XO and leave C and H closed. `Notch::Escape` runs `close(W4)` and `KeyboardGone`
with the pointer outside `close(W5)` from O, L and XO. `HideNotch` in this table means in force (14.4). Coming into force (the setting switched on with the shortcut not
`Taken`, or `ShortcutTaken(false)` with the setting on) turns C and H into X and O and L into XO (leave timer disarmed). Going
out of force (the setting switched off, or `ShortcutTaken(true)`) turns X into C and XO into O; O then closes by leaving again
from the next `PointerLeft`. F ignores all of
these but keeps the facts.

### Card state table

States: E empty, S showing with auto-hide, W waiting for a decision, R showing running work, Hd in the slot but not drawn with
its auto-hide stopped, Hu not drawn with its auto-hide running (`RunOutUnseen`). "New card" means another `(kind, id)`; the same
one updates the card in place (4.1). Queued requests are not in these states. A line over the card (4.2) does not change them.

| State \ Event | New card | Auto-hide fires | Pointer on card at fire | Button | `CardDone` | Click outside | `DragStarted` | Fullscreen on | Fullscreen off | `HideNotch` toggled |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| E | S, W, R, Hd or Hu by its request and verdict (4.1) | – | – | – | ignored | nothing | nothing | stays | stays | stays |
| S | replaced (`CardTimedOut`), or 4.2 for two queue kinds | E, `CardTimedOut` | re-armed full length | E, `CardAnswered` | E | E, `CardDismissed` | E, `CardDismissed` | Hd, timer stopped | – | E, `CardDismissed` |
| W | 4.2 | – | – | E, `CardAnswered` | E | stays | E, `CardDismissed` | Hd | – | stays |
| R | 4.2 | – | – | E, `CardAnswered` | E | stays | stays | Hd | – | stays |
| Hd | 4.2 | – | – | – | E | stays | stays | stays | back to S, W or R (stays Hd if 4.8 forbids); S starts its full time | with an auto-hide: E, `CardDismissed`; else stays |
| Hu | 4.2 | E, `CardTimedOut` | – | – | E | stays | stays | stays | S with the time left (stays Hu while `HideNotch` is in force) | E, `CardDismissed` |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| 1, 2 | A source is never cleared by its area (a dead worker) | its state stays until the area's `WorkerDied` handling clears it | all other sources | by the area's document |
| 2.2 | Content height not ready when measured | one frame at the old height, then the right one | – | at the next layout |
| 3 | A pop-out arrives while it cannot show | nothing; the area gets `PopoutRefused` | counts by the silence table | update pop-out after the next check; others never |
| 4 | A card arrives while the slot is busy | the peek of its kind, or nothing | the current card; the queue | by 4.7 for queued kinds; others never |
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

The ear is 10 px in every state except the slim bar, where it is 0.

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
| Open and call refresh | 500 ms | OVL-030 |
| Front window check (Windows) | 1.5 s, tolerance 0 | OVL-011, WIN-011 |
| Ring width, Verity width | 48 px per ring, 24 px | OVL-028 |
| Scales and width | choices .85, 1, 1.15, 1.3 and 460 to 820, default 520; clamped to .7..1.5 and 420..820 (`storage.md`) | OVL-036 |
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
| OVL-010 browser maximized → slim; another app → player | core with `FrontWindow { maximized, program, on_notch_display }`, also on another display; name list test in the core |
| OVL-011 hidden on display A only; home after fullscreen | core: open calculator, fullscreen on/off, open → `Home` |
| OVL-012 crossing under 140 ms; card blocks hover | core: enter, leave at 100 ms, no open; card state |
| OVL-013 click opens without delay | core |
| OVL-014 calculator closes after 300 ms then home; slider holds | core |
| OVL-015 stays closed after Chats | core: W8, `PointerEntered` without movement → stays C |
| OVL-022 peek while open dropped, also after closing | core |
| OVL-023 message 5 s then Badge | core |
| OVL-024 pointer on card re-arms; waiting request survives timer done | card table test over every cell |
| OVL-025 two changes, bar gone 1.6 s after the second | core |
| OVL-026 drag leaves, back within 0.5 s | core: `ShareDrag(Left)`, `Timer(ShareEnd)` at 250 ms |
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
| OVL-015 the Holm window opened by a button | core: `close(W8)`, then `CloseNotch { stay_closed: true }` on the closed notch keeps the point |
| OVL-024, OVL-040 cards that come back | core: a transfer question pushed back by `CallWait` returns on a hidden notch; a `RunOutUnseen` card stays unseen after fullscreen with `HideNotch`; `StoreOffer` never times out |
| OVL-046 weather location while playing | core: track playing, `choosing_place` true → main is the place field; false → the player again |
| OVL-046 volume with the status line hidden | core: `Open`, status row not on screen, `VolumeChanged` → `volume_inline` set |
| OVL-050 held achievements | core: held while open, fullscreen closes, the card shows when fullscreen ends |
| OVL-036 old file with only `Scale` | `storage.md` S3 step 7 gives both scales its value; tested there |
| NTF-010 VIP muted, count rises; USB card shows; menu and page agree | `Silence` table test; view test |
| 4.1, 4.2, 4.7 lines and drain | core: a timer line shows over a waiting card and the card returns; `CardDone` plus a new request in one turn gives the new one the slot |
| 4.1, 4.2, 4.7 | core: update in place keeps the card; each row of the queue table; queued cards show oldest first |
| NTF-011 Lena/Helena; 22:00 silent, 07:00 shows; "late" ignored; old file defaults | `Silence` unit tests; an old file without the members reads as quiet hours off, 22:00, 07:00, no exceptions (`storage.md`) |
| NTF-028 every kind in every column | exhaustive table test: every `PopoutKind` and `CardKind` x the 8 combinations of the three conditions gives the verdict of 15.1 |
| Fullscreen detection, maximized browser | real system on both, in `platform-*.md` |

## Not in this document

- Window, hit area, click watch, keyboard, shortcut registration and dragging: `overlay-window.md`. Springs, fades, the
  equalizer and when frames stop: `motion.md`. Pixels, fonts, focus order and screen reader names: `widgets-and-text.md`.
- What each card and row says: the owning area (`media.md`, `notifications.md`, `tools.md`, `transfer.md`, `chat.md`,
  `friends.md`, `streams-and-calls.md`, `update.md`, `ai-usage.md`). The start page editor (OVL-034): `hub.md`.
- Which keys Holm takes for `NotchOnlyPopups`: `media.md` (MED-015).
- Left open: conflicts 2 to 5; the silence table follows R6 option a, and only its rows change if the owner picks another option.
