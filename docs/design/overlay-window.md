# Overlay window

Binding sources: `docs/architecture.md` chapters 3, 5, 6 and 9, `docs/design/events-and-effects.md`, `docs/design/crates.md`,
`docs/design/storage.md`, `docs/design/formats-files.md`, and the chapters `overlay.md`, `platform-windows.md`,
`platform-linux.md`, `calls.md` and `settings.md`. A value marked *proposal* is a guess that the prototype or the planner must
confirm.

**Conflicts for the planner**

1. **Window size at rest.** OVL-001 says the window is not resized on every frame and not shrunk at the end of a move, and the
   self-test (OVL-046) checks it. Architecture 5.7 says that on Windows the window takes the size of each picture, because the
   presenter sets place, size and picture in one call. This document follows the chapter (rule: the chapter wins until the
   planner settles it): the *window box* stays as OVL-001 says; only the *pixel buffer* shrinks at rest, and the presenter sends
   a picture of the whole box whose pixels outside the shape are fully see-through. If the prototype shows that this costs
   measurable memory or time on Windows, the planner changes either OVL-001 or 5.7. The saving of 5.7 is also only partly
   reached on Windows: the presenter needs a bitmap as large as the box beside the UI's smaller buffer (step 3). On X11, 5.7
   says the window keeps its fixed size; here its box changes at the start of a move (never per settled frame).
2. **Click-through rim on Windows.** Architecture 5.4 measured that fully see-through pixels let clicks through by themselves,
   "so the region is not needed there". OVL-003 and WIN-004 want a rim around the notch that also takes clicks. With per-pixel
   hit testing alone that rim would let clicks through: a visible difference. This document sets the window region on both
   systems and paints the hit rectangle with alpha 1 of 255 where the picture is otherwise empty (*proposal*, meant to be
   invisible). The prototype checks both on a light design; if alpha 1 shows, the planner decides and `open-decisions.md` gets
   an entry.
3. **Text when the shortcut is taken at start (OVL-038).** The owner chose "tell", but the chapter gives texts only with
   `HideNotch` on (OVL-040, 8 s) and after choosing a new shortcut (OVL-039, 6 s). For the visible notch at start this document
   uses the OVL-039 pair "{0} is taken by another app" / "The shortcut stays {0}" for 6 s, once per run. Showing it in this case
   is new and needs an entry in `docs/open-decisions.md`.
4. **Two displays with the same name (OVL-005).** To keep them apart across a restart, choosing a display whose name is not
   unique stores its `X,Y` instead of the name (Steps 1.1). A 2.10.1 started afterwards on the same folder finds no display for
   that value and uses the primary once. No data is lost. Planner: accept, or store the name and keep the tick apart only for
   the running session.
5. **Input hook thread.** The click watch on Windows needs a low-level mouse hook (OVL-016 fix: a very short click closes too)
   and the drag needs Escape alone (OVL-006 fix). Architecture 3.2 names a thread for the keyboard hook only. This document runs
   both hooks on that thread, renamed *input hook thread*, alive while any hook is wanted. On Linux the Escape grab is a second
   `Keyboard` operation. `platform-windows.md` (B.3) and
   `platform-linux.md` (K.3) name both.
6. **Capture protection has no owner feature here.** README section 3 gives this document "capture protection", but CAL-004
   belongs to `streams-and-calls` and WIN-028 to `platform-windows`. This document lays down only the window side: which
   windows, when exclusion is switched on and off, and the black rectangles handed to the stream when it fails.
7. **Meaning of the stored position.** OVL-004 says the fraction places the notch between the leftmost and rightmost possible
   position. It does not say how the fraction is spread between the two. The one rule is part 1 steps 5 and 6, as in 2.10.1:
   the fraction is the place of the box's centre across the whole display, clamped so that the box stays on it. So the
   chapter's sentence holds, every stored and synced value keeps its place, and there is no visible difference. A spread
   that runs linearly from the leftmost to the rightmost position is not built.
8. **A tool button takes the keyboard (OVL-001, OVL-033).** OVL-001 says that a click on the notch outside a text field leaves
   the focus with the other program. A click on the button of a tool page that has a field of its own (calculator, notes) takes
   the keyboard, as in 2.10.1. This document counts that click as the start of using the field; every other click sends no
   `TakeKeyboard`. The acceptance line of OVL-001 needs to name this case.

## Purpose

The notch lives in one transparent window that hangs from the top edge of one display, never takes the focus by itself and lets
clicks beside the notch reach the program below. This document says how that window is made, where it sits, how pixels reach it,
when it takes the mouse and the keyboard, how the global shortcut and a click elsewhere reach it, and how Holm's windows stay out
of a screen share. For the user it means a notch that looks and behaves as in 2.10.1 on both systems, on any display and
scaling, and survives unplugged displays, sleep, a restarted desktop shell and a taken shortcut without a restart.

## Features

| ID | Explained in |
| --- | --- |
| OVL-001 Overlay window | *Steps* 2, 3, 4, 6; window state table |
| OVL-003 Click-through outside the notch | part 1 step 7; *Steps* 3 |
| OVL-004 Placement and DPI | part 1 steps 2 to 6; *Steps* 4 |
| OVL-005 Choosing the display | part 1 steps 1 and 8; *Steps* 4, 5 |
| OVL-006 Dragging along the top edge | *Steps* 7; drag state table |
| OVL-016 Click-away | *Steps* 9; click watch state table |
| OVL-033 Keyboard in the overlay | *Steps* 8; keyboard state table |
| OVL-038 Global shortcut | part 3; *Steps* 10; shortcut state table |
| OVL-039 Changing the shortcut | part 3; *Steps* 11; shortcut state table |
| OVL-045 Software rendering | not built as a switch: README section 3 lists it under "only if a measurement of the new program shows a need" (rule R9). The processor painter of architecture 5.4 is the only path and `HOLM_GPU` is read by nothing. The equal look of text and icons on both systems belongs to `widgets-and-text.md`; this document only presents finished pixels: both presenters show the buffer's pixels unchanged, without resampling or colour conversion |

### The four parts

| Part | Crate | What it is | Features |
| --- | --- | --- | --- |
| 1. `Placement` | `holm-view` | pure function: screens, settings and shape in; window box, notch position, scale and hit rectangle out | OVL-003, OVL-004, OVL-005, OVL-006 (the arithmetic) |
| 2. `Shell` | `holm-core`, area `Overlay` | the state of this document: window life, frame box, drag, keyboard, click watch, shortcut, capture | OVL-001, OVL-006, OVL-016, OVL-033, OVL-038 |
| 3. `HotKeyCombo` | `holm-view` | pure reader and writer of the shortcut text, and the recorder rule of the dialog, both kept in `holm-view`; the type `HotKeyCombo { ctrl, alt, shift, win, key }` is in `holm-base`, so that effects and backends can use it | OVL-038, OVL-039 |
| 4. `OverlayWindow` | `holm-platform`, implemented in both backends | one handle per Holm window: create, show, hide, place, present pixels, hit area, take and give back the keyboard, raise, capture exclusion | OVL-001, OVL-003, OVL-033; window side of CAL-004 |

The screens list, the front window, the shortcut, the click watch and the Escape grab come from the traits `Screens` and
`Keyboard` (architecture 6.1). No other part is needed.

## State

All of `Shell` lives in the core on the main thread (architecture 3.3). The pixel buffer belongs to `holm-ui`, the window
handles to the program `holm`. Nothing is written to disk except `Monitor`, `NotchPosition` and `HotKeyCombo`, through
`storage.md`.

| What | Type | Owner | On disk | At the end of the program |
| --- | --- | --- | --- | --- |
| Settings read here | `Monitor: Option<String>`, `NotchPosition: Option<f64>`, `Draggable`, `HotKey`, `HotKeyCombo`, `HideNotch`, `Jelly`, `CollapsedScale`, `ExpandedScale`, `ExpandedWidth` | core (settings) | `settings.json`, as `formats-files.md` says | kept |
| Screens | `Vec<Screen { id, name: Option<String>, x, y, width, height (device px), work: Rect, scaling: f64, refresh_mhz: Option<u32>, primary: bool }>` | `Shell`, from `Screens` | no | lost |
| Chosen screen | index into the screens, made by part 1; `ScreenId` is a text the backend gives (Windows: the device name of the monitor; Linux: the RandR monitor name), the same for a connected monitor in every list, so an id kept by a menu or a tool stays valid across `ScreensChanged` | `Shell` | no (only `Monitor`) | lost |
| Development offset | `top_offset: i32`, device px, from `HOLM_DEV_TOP` (0 in a release build); the program gives it to the core when it makes it | `Shell` | no | lost |
| Last placement | the screen's data and the results of part 1 for the shape or shapes of the frame box, without any growth | `Shell` | no | lost |
| Window life | `WindowLife` (S1); while creating also `created_ok: bool` and `retry_used: bool`; `ever_created: bool`; `recreated_at: Option<Instant>` (the last `PresentFailed` recreation); `window_no: u32` (successful creations of the notch); `faded: bool` (the last fade sent was to 0) | `Shell` | no | window destroyed |
| Frame box | `FrameBox` (S2) and the notch centre `cx` on the desktop, in device px | `Shell` | no | lost |
| Hit rectangle | last sent, device px relative to the box; none before the first and after a refusal | `Shell` | no | lost |
| Shape | the shape at rest and, during a move, the old and new shape, from the facts of `motion.md` | `Shell` | no | lost |
| Facts kept | menu open, share running, `refused_this_share: bool`, last notch visibility (starts as `Shown`), capabilities `Raise` and `CaptureExclusion` (absent until reported), the last `covers_notch`, `swallow_click: bool` (step 7; it is also the drag mark of `motion.md`) | `Shell` | no | lost |
| Drag | `Drag` (S3) | `Shell` | no | lost; a running drag is not saved |
| Keyboard | `KeyboardHold` (S4) | `Shell` | no | given back |
| Click watch | `ClickWatch` (S5) | `Shell`; the backend owns hook or listener | no | removed |
| Shortcut | `Shortcut` (S6) plus `told_taken: bool` (6 s text shown), `told_hidden: bool` (8 s text shown) and `dialog: Option<OpId>` (the `Create` of the shortcut dialog, while it exists or is being made) | `Shell` | only `HotKeyCombo` | released by the system with the process |
| Capture | `Capture` per window (S7) | `Shell` | no | lost |
| Window bounds | `Map<WindowId, Rect>` from `WindowShowing` and `WindowBounds` (all windows but the notch); the `ScreenId` last sent as `HubScreen` | `Shell` | no | lost |
| Window handles | one `OverlayWindow` per `WindowId` (`Notch`, `Hub`, `Badge`, `ShortcutDialog`, `Picker`, `Scan`, `Menu(depth)`, `Panel`, `Tooltip`, and windows of other documents) | program `holm`, main thread | no | dropped |
| Pixel buffer of the notch | owned by `holm-ui` | `holm-ui` | no | dropped; size rule in *Limits* |

The core never holds a window handle; it sends effects naming a `WindowId`, and the program maps the id to the handle.

**S1 `WindowLife`:** `Absent` (before `Started`, after `Exit`), `Creating`, `Shown`, `HiddenFullscreen` (a fullscreen app is in
front on its display, OVL-011), `HiddenByChoice` (`HideNotch` on and notch closed, OVL-040), `Recreating` (the window is being made
again), `Failed`. Which of the three shown or hidden states applies is decided by `notch-cards.md`, which sends the fact
`NotchVisibility(Shown, HiddenFullscreen or HiddenByChoice)` on every change; this document only carries it out. `Creating` and
`Recreating` keep the `OpId` of their `Create` and ignore an answer with any other.

**S2 `FrameBox`:** `Rest(box)`, the box of the current shape; `Moving(box)`, the union of the boxes of the shape at the start of
a move and of its target, made before the first frame. A frame that overshoots grows the box for that frame and it stays grown;
at rest the box is **not** shrunk (OVL-001). It is computed anew, and so may shrink, only at the next move, when a shape is set
without a move (animations off, a jump) or when placement changes.

**S3 `Drag`:** `Idle`; `Pressed { start_x, start_cx, stored }` (left press in the top 8 px with `Draggable` on);
`Dragging { start_x, start_cx, stored, last_x, fraction, last_cx, lean_sent }` (moved at least `4 * scaling` device px horizontally).
`start_x` is the desktop x of the press, `last_x` that of the last move, `stored` the value of `NotchPosition` before it (possibly null), `start_cx` the notch
centre `cx` at the press.

**S4 `KeyboardHold`:** `Free` (another program has the keyboard); `Offered { granted }` (a tool page focused its own field:
typed keys reach Holm, the notch is not held open); `Asked` (`TakeKeyboard` sent after a click or a typed key, answer not yet
back); `Held` (the user clicked the field or typed, and Holm has the keyboard). `Asked` and `Held` count as typing: the notch
stays open when the pointer leaves. `Offered` and `Asked` keep the `OpId` of their `TakeKeyboard`; an answer with another is ignored. The window that had the
keyboard before is remembered by the Linux backend, not by `Shell`.

**S5 `ClickWatch`:** `Off` (no hook, listener or timer); `Armed` (something closable is open). The backend reports only presses
that happen after it armed: a button already down at that moment is read once and not reported, so the press that opened the
notch cannot close it.

**S6 `Shortcut`:** `Off`; `Asking { op, combo, previous }` (`previous` is set only while a newly chosen combination is being tried);
`Registered(combo)`; `Taken(combo)`; `Recording { previous }` (the dialog "Keyboard shortcut" is open and nothing is
registered, so its keys reach the dialog). An answer whose `OpId` is not `op` is ignored.

**S7 `Capture`**, per Holm window: `Open`, `Asked(OpId)`, `Excluded`, `Refused`. A `CaptureResult` whose `OpId` is not the one
held, or for a window that is not `Asked`, is ignored.

## Inputs and outputs

All messages are in the area `Overlay` of `events-and-effects.md`; every event that answers an effect carries its `OpId` first.
Device px are integers, except `cx`, `notch_x` and `last_cx`, which are fractions (`f64`) and are not rounded; positions are in the coordinates of the whole desktop as the system reports them.

**Events in**

| Event | Sent by | Meaning |
| --- | --- | --- |
| `System(Started)`, `System(Resumed)`, `System(Ending)` | program | as in `events-and-effects.md` |
| `WindowCreated(OpId, WindowId, Ok or Err(reason))` | `OverlayWindow` | the window exists with its kinds, or why not |
| `WindowLost(WindowId)` | `OverlayWindow` | the system destroyed or unmapped the window from outside (desktop shell restart, window manager restart) |
| `WindowBounds(WindowId, Option<Rect>)` | `OverlayWindow` | where a Holm window other than the notch is on the desktop, at show and at every move or size change; `None` when hidden. `hub.md` hears it for `WindowId::Hub` too (the rectangle for showing the window again) |
| `ScreensChanged(Vec<Screen>)` | `Screens` | at the first `Want(Front, true)`, after any change of screens, their place or scaling, and after `Resumed` (the backend does this by itself). `work` is the screen without taskbar and panels in device px, the whole screen where the system reports none |
| `FrontWindow { fullscreen, covers_notch, program, maximized, on_notch_display }` | `Screens` | on each change of the front window and after `CheckFront`, only if a field changed |
| `WindowState(WindowId, { minimized, maximized })` | `OverlayWindow` | the user minimized, restored or maximized a window through the system. A close request of the system (Alt+F4, taskbar) reaches the UI, which treats it as the window's close button |
| `HitAreaSet(OpId, ok)` | `OverlayWindow` | region or input shape applied, or refused |
| `PresentFailed(WindowId)` | program | three presents of this window failed in a row (step 3); it answers no effect and carries no `OpId`. `Shell` handles it for every window: the notch by step 3, the shortcut dialog by step 11, any other window is only logged and keeps its last picture until its next view change |
| `PointerPressed { button, x, y, in_holm: bool }` | the click watch | a press; `in_holm` is true if the window under the pointer is one of Holm's |
| `KeyboardGranted(OpId, ok)`, `KeyboardGone` | `OverlayWindow` | the keyboard came, or another window took it |
| `EscapePressed` | `Keyboard` (grab during a drag) | Escape; during a drag `Shell` treats `Notch::Escape` the same way (it arrives only if the grab failed while a field has the keyboard: the drag is cancelled and `notch-cards.md` also closes the notch) |
| `Capability(name, ..)` | platform backend | `Raise` (only Windows reports it; never reported counts as `Missing`) and `CaptureExclusion` (only an explicit `Missing` counts as that, step 12) |
| `WindowShowing(WindowId, Rect)` | program, for the menu, panel and tooltip windows it makes | the window is about to be shown, at this place (step 12); the program carries out the resulting effects before that window's first picture |
| `HotKeyPressed` | `Keyboard` | the shortcut, once per press, never repeated while held |
| `HotKeyResult(OpId, Registered or Taken)` | `Keyboard` | answer to `RegisterHotKey` |
| `HotKeyLost` | `Keyboard` | a registered shortcut could not be kept, for example after a keyboard layout change; no `OpId` |
| `CaptureResult(OpId, WindowId, Excluded or Refused)` | `OverlayWindow` | answer to `ExcludeFromCapture` |
| Intents `Notch::Pressed { x, y, desktop_x }` (left button; `x`, `y` in the shape's own device-independent px from its top left, the pointer position divided by `fit_scale`), `Notch::Escape` (Escape typed in the notch's own text field; with `NOTCH_KEYBOARD` also Escape on any focused control while the notch holds the keyboard), `Notch::DragMoved { desktop_x }`, `Notch::Released { button_down: false }`, `Notch::PointerLost`, `Notch::FieldFocused { by_user }`, `Notch::Typed`, `Notch::FieldLeft`, `Notch::ChooseScreen(id)`, `Menu::Opened`, `Menu::Closed`, `Settings::ResetPosition`, `Shortcut::StartRecording`, `Shortcut::KeyRecorded { ctrl, alt, shift, win, key: Option<String> }`, `Shortcut::CancelRecording` | UI (the notch window's events come from the toolkit, `winit`, through the UI) | what the user did. A move without the left button held is sent as `Notch::PointerLost`. `desktop_x` is filled in by the program when it forwards the intent, from `OverlayWindow::pointer_x()` (the pointer's desktop x as the system reports it now, so a window that has moved meanwhile does not matter); if that gives nothing, the intent is dropped. `KeyRecorded` is sent for every key press while the dialog is open; `key` is the layout's key (A-Z, 0-9 without the number pad, F1-F12, Space) and `None` for a modifier or any other key; Escape is sent as `CancelRecording`. `Released` is sent before the `Notch::Clicked` of `notch-cards.md`. A left press on Verity's box is kept by the UI for Verity (`winter-and-verity.md`, *Inputs and outputs*): no `Notch::Pressed` and no `Notch::Clicked` is sent for it |
| Fact `HubWindow(Closed, Locked or Open; minimized)` | `hub.md` | step 11: `Closed` or `Locked` ends a recording |
| Fact `AnimationsInForce(bool)` | `motion.md` (M8.4) | the value of "animations on or off" wherever this document says it, not the stored setting |
| Fact `ShapeMoving { from, to }`, `ShapeAtRest(shape)` | `motion.md` | the shapes of a move, before its first frame; the shape once settled |
| `WorkerDied { worker, ops }`, `WorkerBack(worker)` | program | the backend thread that held the screen watch, shortcut, click watch or Escape grab ended; it was started again (step 10) |
| Fact `WindowShowing(WindowId, Rect)` | the area that owns a window other than the notch, in the batch that shows it | the window is about to be shown, at this place (step 12) |
| Facts `NotchVisibility(..)`, `ClosableOpen(bool)`, `Closed(how)` | `notch-cards.md` | S1; the click watch; end of typing |
| Fact `SettingsChanged(set)` | `storage.md`, account sync | any setting of the *State* table changed, here or by sync: run step 4; for `HotKey`, `HideNotch` or `HotKeyCombo` also step 10 |
| Facts `ShareStarted`, `ShareEnded` | `streams-and-calls.md` | step 12 |
| `Overlay(Frame)`, `Overlay(FrontWindow)`, `Overlay(CreateRetry)`, `Overlay(FadeOut)` | scheduler | see `motion.md`, steps 2 and 6 |

**Effects out** (target `Platform` unless said otherwise)

| Effect | Meaning |
| --- | --- |
| `Want(Front, true)` | at `Started`: turns on the screen list and the front-window watch; never turned off before the end. The click watch and the Escape grab have their own effects below and need no `Want` |
| `Create(OpId, WindowId, WindowKind)` | once per window, again only after a failed `Create`, `WindowLost` or `Destroy`. Carried out by the program, which creates the window with `winit`, drag and drop of `winit` off (architecture 5.4, 6.3; `platform-linux.md` W.1), and hands its raw window handle to the backend, which sets the kinds; it runs on the main thread and is always answered, so there is no timeout. `WindowKind` is one of the kinds in *Window kinds by name* below; every document that creates a window names its kind. Effects of the same batch that name the window act on it (the program creates it first, in list order); after a failed `Create` they do nothing. The program gives `WindowId::Hub` the title "Holm" and Holm's taskbar icon |
| `Activate(WindowId)` | to the front with focus, once, not topmost |
| `SetMinimized(WindowId, bool)`, `SetMaximized(WindowId, bool)`, `BeginDrag(WindowId, Move or edge)` | the Holm window's buttons, header and edges (`hub.md`) |
| `SetMinSize(WindowId, w, h)` | logical px; the Holm window (`hub.md` S2.2), carried out by the program through `winit` |
| `SetFullscreen(WindowId, bool)` | viewer and call windows (`streams-and-calls.md`) |
| `SetCorners(WindowId, radius)`, `SetBackdrop(WindowId, Acrylic or Blur or None)` | sent by `hub.md` (`look.md`); Windows carries them out, on Linux they do nothing |
| `CloseMenu` to target `Program` | a press outside an open notch menu or panel (step 9) |
| `NotchStartFailed { reason }` to target `Program` | the notch window could not be made at start (step 2) |
| `Destroy(WindowId)` | before a window is made again |
| `Show(WindowId)`, `Hide(WindowId)` | showing sets all window kinds again. For a notch window that has had no successful present, the backend keeps the `Show` and makes the window visible inside its first successful present |
| `ReassertKinds(WindowId)` | the kinds again without showing (after `Resumed`) |
| `Place(WindowId, Rect)` | window box on the desktop |
| `SetHitRect(OpId, WindowId, Rect)` | the only area that takes the mouse; never empty |
| `TakeKeyboard(OpId, WindowId)`, `GiveKeyboard(WindowId)` | typing in a text field |
| `Raise(WindowId)` | topmost again (only with capability `Raise`) |
| `CheckFront` | only with capability `Raise`: look at the front window and the covering windows now |
| `WatchClicks(bool)` | start or stop the click watch |
| `GrabEscape(bool)` | Escape alone, while a drag runs |
| `RegisterHotKey(OpId, HotKeyCombo)`, `UnregisterHotKey` | the global shortcut |
| `ExcludeFromCapture(OpId, WindowId, bool)` | capture exclusion on or off |
| `Setting::Set(name, value)` to target `Disk` | `NotchPosition`, `Monitor`, `HotKeyCombo`; each is followed by the fact `SettingsChanged([name], User)`, so the hub and step 4 see the new value |
| `Log::Error("overlay", none, cause)` to target `Log` | causes in *When something goes wrong*; at most once per cause and run |
| fact `Popout(Request)` | the shortcut peeks of steps 10 and 11, each a `Request` of `kind: Shortcut`; `notch-cards.md` applies its silence rules and queues those with `Wait` |
| fact `ShortcutTaken(bool)` | heard by `notch-cards.md` (OVL-040 fallback); sent before the peek |
| fact `NotchAnchor { cx, top, scaling }` | heard by `streams-and-calls.md`; after every placement run whose result changed, so at start and before first use. `cx` is the notch's centre and `top` its top edge in desktop device px, `scaling` that of its screen |
| fact `ScreenMenu(Vec<{ id: ScreenId, label, ticked }>)` | heard by `notch-cards.md` for the right-click menu |
| fact `NotchScreen { id: ScreenId, rect: Rect, work: Rect, scaling: f64, period: Option<Duration>, jump: bool }` | heard by `motion.md`, `streams-and-calls.md`, `tools.md`, `tools-outside.md` and `hub.md`; after every placement run whose result changed, so at start and before first use. `rect` is the chosen screen in desktop device px, `work` and `scaling` its work area and scaling; `period` is one refresh of it, none if unknown; `jump` is true if the chosen screen, its scaling or `A` changed (step 4). One fact serves all readers; each takes the fields it needs |
| fact `HubScreen(ScreenId)` | heard by `tools-outside.md` (the display a QR scan freezes): the screen that holds the centre of the Holm window's bounds (`WindowShowing`, `WindowBounds`), else the chosen screen; sent when the window is shown and when the result changes |
| fact `FrontWindow { fullscreen, program, on_notch_display }` | on every change, and the last value again on each `Overlay(FrontWindow)` tick (Windows) |
| facts `SourceChanged(DraggingPosition(bool))`, `SourceChanged(Typing(bool))`, `DragStarted`, `SwallowClick(bool)`, `Lean { target_px }` | step 7; `notch-cards.md` hears `SwallowClick`; `motion.md` hears `DragStarted` |
| fact `BlackRects(Vec<Rect>)` | heard by `streams-and-calls.md`: what to paint black in the shared picture (step 12) |
| view updates `NotchView.frame { box_w, box_h, notch_x, buffer: Rect, scaling, fit_scale, window: u32 }` (step 3; `window` is `window_no`, and the UI draws the whole buffer when it changes), `NotchView.fade { to, ms }`, `ShortcutDialogView { open, now_text, pressed_text, hint_shown }` | what the UI needs to size its buffer, fade the whole picture and draw the dialog |

`tools.md` also hears `SourceChanged(Typing(false))`, and `KeyboardGone` also goes to `tools.md` while its picker window shows, and to `tools-outside.md` while the scan window
(`WindowId::Scan`) shows.

**Window kinds by name** (`WindowKind`). `Activate`, `SetMinimized`, `SetMaximized`, `BeginDrag`, `WindowCreated`, `WindowLost`
and `WindowState` apply to every kind where the window can do it.

| Kind | Windows of it | What it is |
| --- | --- | --- |
| `Overlay` | the notch | stays above all, never takes the keyboard by itself (step 2) |
| `Badge` | the LIVE badge (`streams-and-calls.md`) | no system title bar, not on the taskbar, always on top, never takes the keyboard; each backend treats it like `Overlay` |
| `Normal` | the Holm window (`WindowId::Hub`), the shortcut dialog and other ordinary windows | an ordinary window |
| `Viewer` | stream viewers | no system title bar, resizable, at least 420 x 280 |
| `Call` | the call window | no system title bar, resizable, at least 480 x 360, not topmost |
| `Picker` | `WindowId::Picker` (owner `tools.md`); `WindowId::Scan` (owner `tools-outside.md`) | covers the whole display |
| `Menu`, `Tooltip` | `WindowId::Menu(depth)`, `WindowId::Panel` (kind `Menu`), `WindowId::Tooltip` | below |

Menu, panel and tooltip windows are made and destroyed by the program when `holm-ui` asks through the trait `Popups`
(`widgets-and-text.md`, *Menus*), not by a `Create` effect. They are borderless, above their owner and not on the taskbar; a
tooltip never takes input or the keyboard; a menu or panel of the notch never takes the keyboard. A menu or panel of an
ordinary window takes the keyboard (the first of a chain only, not a submenu); the program decides this from the owner.
Before showing such a window the program hands its raw handle to the backend, so that the backend reports `WindowBounds` and
can exclude it from capture, and takes it back before dropping the window. On Windows these are the calls of `Create`,
`attach(WindowId, WindowKind, handle)` (kind `Menu` or `Tooltip`, with the owner's handle) and `Destroy(WindowId)`. On Linux
they are `adopt_window(handle, WindowId, kind, owner)` and `forget_window(WindowId)`, and the notch's menus, panels and
tooltips are built override-redirect (`platform-linux.md` W.1). The program carries out
`CloseMenu` by calling `close_menus()` of `holm-ui`. `Badge` is a kind of its own, not `Overlay`, because its owner and the
Windows backend name it so; Linux gives both the same treatment.

**The presenter is not an effect.** The window handle of the notch keeps the last `Place` and hit rectangle and offers
`present(buffer, offset, changed rectangles)`, called by the program on the main thread with the pixels of `holm-ui`: `offset` is
the top left of `NotchView.frame.buffer` in the box, the buffer has that rectangle's size, and the changed rectangles are
relative to the buffer. It returns
at once `Done`, `NotYet` (X11: the window does not have the new size yet; the program presents the same buffer again at the
toolkit's resize event, and besides wakes its own loop 10 ms later and tries again, up to 50 times, so that the order
of the toolkit's event and the backend's own notice does not matter; the 50th counts as `Failed`, *proposal*) or `Failed`. The program counts `Failed` results in a row and sends `PresentFailed` at three; a `Done`
sets the count to zero. **Order:** the program carries out the window effects of a batch on the main thread, in list order,
before it hands that batch's view updates to the UI. So the area, the place and the capture exclusion are always in force when
the picture that needs them is drawn, and nothing waits. On Windows a `Place` that keeps the size moves the window at once; a
`Place` that changes the size takes effect in the next `present`, in the same system call as the picture.

## Steps

**Failure cases this design handles.** Each is handled in the step named; *When something goes wrong* lists what the user sees.

| No. | What can go wrong | Handled in |
| --- | --- | --- |
| F1 | The window cannot be made, or loses its kinds (taskbar entry, takes focus) | 2, 3, 6 |
| F2 | The system destroys the window from outside: desktop shell or window manager restart | 6 |
| F3 | No compositor on X11: see-through pixels show opaque | 2 |
| F4 | The hit area is refused, empty, or not yet applied while the shape grows | 3 |
| F5 | The hit area is in the wrong pixels after a scaling change | 3, 4 |
| F6 | A picture cannot be presented (out of memory, window gone) | 3 |
| F7 | The X server applies a size later than asked | 3 |
| F8 | The chosen display disappears, returns, changes scaling, or two have one name | part 1, 4 |
| F9 | A stored position or display value is not a number or unknown | part 1 |
| F10 | The display is narrower than the notch | part 1 |
| F11 | A drag is interrupted: pointer lost, fullscreen app, button state missing, Escape | 7 |
| F12 | Another topmost window covers the notch | 6 |
| F13 | The computer sleeps and wakes; displays change during sleep | 6 |
| F14 | A click elsewhere is missed, a click on Holm counts as elsewhere, or the wheel counts | 9 |
| F15 | The click watch keeps waking Holm after nothing is open | 9 |
| F16 | The keyboard is refused, taken without a user action, or not given back | 8 |
| F17 | The shortcut is taken, unreadable in the file, or lost while recording a new one | 10, 11 |
| F18 | The shortcut fires while it must not: fullscreen app, phone view, colour picker | 10 |
| F19 | Capture exclusion is refused or the system cannot exclude | 12 |
| F20 | Holm ends while holding the keyboard, a hook, a grab or a shortcut | 13 |

### Part 1: `Placement`

`place(screens: &[Screen], settings: &PlaceSettings, fraction: Option<f64>, top_offset: i32, shape: &Shape) ->
Option<Placement { screen: usize, window: Rect, cx, notch_x, scale, hit: Rect }>`, with `PlaceSettings { monitor,
collapsed_scale, expanded_scale, expanded_width }`; `None` only for an empty screen list. `NotchView.frame` is `None` until
the first placement, and the program presents nothing while it is `None`. All inputs are values; the function has no state. `Rect`, `Screen`, `ScreenId` and `WindowId` are types of `holm-base`, `Shape` is that of
`motion.md`. `fraction` is `NotchPosition`, but while a drag is `Dragging` the drag's `fraction`, in **every** run (a new card,
a song, a frame that grows the box, a screen change), so no run during a drag moves the notch back. All roundings to device px
not said otherwise are to the nearest, half to even. Steps in this order:

1. **Choose the screen.** The key of a screen is its name, or `X,Y` of its top left corner in device px if it has no name.
   Compare `Monitor` ignoring case: first with each screen's name, then with each screen's `X,Y`. No match, or `Monitor` null:
   the primary screen; no primary: the first. This step never changes the setting, so the notch returns when the display returns.
   Choosing a screen in the menu stores its name, or its `X,Y` if it has no name or its name is not unique (conflict 4).
2. **Usable width** `A = max(3, floor(width / scaling))`, in device-independent px.
3. **Fit the scale.** Scales from settings are first clamped to 0.7 to 1.5 (`storage.md`). For a shape of width `w` (from
   `motion.md`), `frame = w + 2 * (10 + |lean|)` and `scale = min(scale, max(1, A - 2) / frame)`, where `scale` is the scale of
   the shape being placed or drawn (the animated value). `Shell` puts the result into `NotchView.frame.fit_scale` for every
   frame; it is the whole scale, and the UI draws with it in place of `shape.scale`.
4. **Window box.** Width in device-independent px: the base width is `B = ceil(max(560, (ExpandedWidth + 20) * 1.12) *
   max(CollapsedScale, ExpandedScale))` and `W = min(A, max(B, ceil(frame * scale) + 2))`, both then times `scaling`, rounded.
   `Wb` is `min(A, B)` and `Wd` is `W`, in device px.
   Height: `ceil(max(h, 1) * scale * 1.15) + 2` device-independent px (so the hit rectangle of step 7 always fits), then times `scaling`, rounded (S2). The glow of a design
   (DSN-010) shines inward, so nothing is drawn outside the outline and no room is added for it.
5. **Place along the edge.** With `left = screen.x`, `right = screen.x + screen.width`, `Wd` the box width in device px and `f`
   the fraction (the `fraction` input if finite, clamped to 0..1, else 0.5): the notch centre on the desktop is
   `cx = clamp(left + (right - left) * f, left + Wb / 2, max(left + Wb / 2, right - Wb / 2))`. It depends on the base width only,
   so it does not move when the box grows. The box is `x = round(cx - Wd / 2)`, clamped to `[left, max(left, right - Wd)]`.
   `y = screen.y + top_offset`, the top of the full area, not the work area (`top_offset` is 0 in a release build). `notch_x = cx - x` is the notch's centre from the box's left
   edge; it is `Wd / 2` except near a screen edge. Outline, content, buffer and hit rectangle are centred on `notch_x`, never on
   the middle of the box.
6. **Fraction from a position** (for a drag): `f = clamp((cx - left) / max(1, right - left), 0, 1)`.
7. **Hit rectangle:** width `(w + 20) * 1.12 * scale`, height `h * scale * 1.15 + 2`, centred on `notch_x`, from the top edge;
   converted to device px with `floor` for the left and top edge and `ceil` for the right and bottom edge, then cut to the
   box (it can be wider than the box on a narrow display or for a wide card; the shape with its ears stays inside, only the
   rim is cut). `w + 20` covers both ears. While a move runs it is the union of the
   rectangles of the old and the new shape, both taken around the same `notch_x` of the box in force; at rest the current one.
8. **Screen menu labels** (OVL-005): two or more screens, ordered by `x`, then `y`: two give "Left screen", "Right screen";
   three give "Left screen", "Middle screen", "Right screen"; four and more give "Screen 1" … "Screen n". The primary adds
   " (main display)". Exactly the entry of the chosen screen is ticked, found by index, never by key. One screen: no entries.
   The list is fixed while the menu is open; a `ScreensChanged` during an open menu is applied to the menu after it closes.

### Part 2: `Shell`, steps in time

1. **Start.** On `System(Started)`: `Want(Front, true)`, `Create(Notch, Overlay)`. When `Capability(Raise, Available)` arrives, arm
   `Overlay(FrontWindow)` `Every(1.5 s)`, tolerance 0 (its firing does the check of step 6). Register the shortcut (step 10). When the window answered ok **and** a non-empty
   screen list is there, whichever comes last (until then the state stays `Creating` with `created_ok`): part 1, `Place`,
   `SetHitRect`, then `Show(Notch)` if the notch visibility is `Shown`, or `NotchView.fade { to: 0, ms: 0 }` and `faded` if it is
   `HiddenByChoice`; the first picture follows from the view. The notch window becomes visible with its first picture (effect `Show`), never as an empty window first (the start time of
   `ci.md` M runs to the first visible window). Start-up work runs once per run; a later hide and show repeats only the
   kinds, never the start-up work (OVL-001).
2. **Window kinds** (F1, F3). Every Holm window is created hidden and handed to `holm-ui` before it is first shown, so that the
   screen reader adapter can be attached (`widgets-and-text.md` 6.1). Title "Holm", borderless, transparent, not resizable, no taskbar, Alt+Tab or pager entry, no tray
   icon, never activated by being shown or clicked. Windows: tool window, no activate, topmost, layered. Linux: X11 or XWayland
   only, a 32-bit visual with alpha, type dock set before the first map, then `_ABOVE`, `_STICKY`, `_SKIP_TASKBAR`,
   `_SKIP_PAGER`; no strut. Every `Show` sets the kinds again (WIN-003, LNX-003), because systems drop them on hide. Linux without
   a compositor: the backend reports `Limited("no compositor")`; Holm runs and the area beside the notch is opaque. If
   `WindowCreated` fails, `Shell` arms `Overlay(CreateRetry)` `Once` 1 s (*proposal*) and tries once more; a second failure
   goes to `Failed`. If no `WindowCreated` of this run was ok yet, that is a start failure: send `NotchStartFailed`, and the
   program tells the user and ends Holm (`first-start.md` P1 step 8). Later in a
   run Holm keeps running without a notch and tries again at each `Resumed` and `ScreensChanged` (each time one attempt and, if
   it fails, the same one retry after 1 s). Other Holm windows (Holm
   window, badge, pickers, stream and call windows) use the same trait; their kind, place and hit area belong to the document
   that owns them. S1 to S3 are about the notch only; step 12 is about every Holm window.
3. **A move, pixels and the hit area** (F4 to F7). `motion.md` sends `ShapeMoving { from, to }` at the start of a move and at
   every change of target while it runs (`from` is then the shape as drawn now). On each, `Shell` runs part 1 for both shapes;
   S2 becomes `Moving(union)` of these boxes and, if a move already runs, of the box it has (`motion.md` needs the shape drawn now and the new target; the box it has stays in as well, because OVL-001 does not shrink it during a move). It sends `Place` only if the box
   changed (all boxes of one move share `cx`, so their union is the widest of them and `notch_x` follows from part 1 step 5), and
   `SetHitRect` with the union of the hit rectangles (again including the one in force during a running move). By
   the order rule above both are in force before the next frame is presented, so the area never lags behind a growing notch.
   On each `Timer(Overlay(Frame))` the area `Overlay` first lets `motion.md` step its springs, then, in the same `handle` call,
   `Shell` reads the drawn shape `Motion` made (overshoot, hover swell, pulse, jiggle), with `scale` and `frame` of step 3 of
   part 1. If `frame * scale` or `h * scale` device-independent px do not fit the box, the box width grows to the larger of its width now and `min(A, ceil(frame * scale) + 16)`, and its height to the larger of its height now and `ceil(h * scale * 1.15) + 2` (both device-independent px, times `scaling`), so the box never leaves the display; if a rectangle `frame * scale` wide and `h * scale`
   high around `notch_x` does not fit the hit rectangle, that becomes the union of both. A grown box gets its `x` and `notch_x`
   again from part 1 step 5 and is sent as `Place`, a grown rectangle as `SetHitRect`. Neither shrinks until the next move. On `ShapeAtRest` S2 becomes `Rest` (the box keeps its size) and
   `SetHitRect` sends the current rectangle. A **jump** (`ShapeAtRest` with a shape that is neither the `to` of the last
   `ShapeMoving` of a running move nor, with no move running, the last shape at rest; as with animations off or a jump during
   a move) instead runs part 1 for that shape, sets `Rest(its box)`, which may be smaller,
   and sends `Place` and `SetHitRect`.
   - **Buffer.** The rectangle of a shape is `frame * scale` by `h * scale` (times `scaling`), centred on `notch_x`, from the
     top edge; edges rounded outward and 1 device px added left, right and below. `NotchView.frame.buffer` is that rectangle of
     the current shape at rest. While any spring moves (a move, or a kick of pulse or jiggle, or the lean, which send no `ShapeMoving`) it is the union of
     those of the resting shape, of every frame drawn since the springs were last all at rest and, during a move, of `from`,
     `to` and the buffer before the move's latest `ShapeMoving`; a frame therefore never has a buffer smaller than what it
     draws. It shrinks to the resting one at `ShapeAtRest`, which `motion.md` also sends after a kick. Always cut to the box
     (architecture 5.7). `frame` holds `|lean|` (part 1 step 3), so a leaning frame is covered on both sides without a further
     widening. `Shell` computes it, the painter fills a
     buffer of that size. Only changed rectangles are drawn and sent. The picture sent covers the whole box; pixels
     outside the buffer are fully see-through (conflict 1). The Windows presenter keeps one bitmap of the size of the box,
     copies the changed rectangles into it, clears what lay in the last buffer and not in this one, and raises alpha 0 to 1 in
     that bitmap inside the last rectangle of `SetHitRect`, also outside the buffer (conflict 2);
     the UI knows nothing of this.
     **After a change of size or place.** When `box_w`, `box_h` or `buffer` differ from the frame before, the UI draws the
     whole buffer and passes all of it as the changed rectangle. A presenter also remembers the box size and buffer rectangle of
     its last `Done`; if either differs now (or it has no `Done` yet) it starts from a fully see-through picture or clears
     what lay in the last buffer and not in the new one, takes the whole new buffer whatever the changed list says, and sends
     both areas to the screen (on X11 the cleared areas too). Place, size and picture change in one call, so a frame never shows a new size with an old
     picture. On X11 the window has the box size and only the picture changes between two `Place`s.
   - On X11 a frame is drawn for the size the window really has; a frame for a size not yet applied is answered `NotYet` and
     presented again at the resize event (F7).
   - A failed present keeps the last picture on screen. The program wakes its own loop at once and presents the same buffer again, up to two more times, so three failures are reached also at rest. On `PresentFailed` (three in a row,
     *proposal*) `Shell` logs once and goes to `Recreating`: `Destroy`, then `Create`. A second `PresentFailed` within 60 s of
     that (*proposal*) goes to `Failed` instead, with `Destroy`.
   - An empty rectangle is never sent, and a rectangle equal to the last one sent is not sent again. If any `HitAreaSet` says no (several may be
     unanswered; which one does not matter), the system keeps the area it last accepted and "last sent" is forgotten, so the rectangle computed at the next change (the new
     one) is sent even if equal. Recreating the window forgets the last sent box and rectangle too.
   - No frame is drawn unless a spring moves, a visible animation runs or a view changed (architecture 3.5).
4. **Screens or settings change** (F5, F8). On `ScreensChanged` and `SettingsChanged` run part 1 again for the shape at rest, or during a move for `from` and `to`, and
   compare with the last placement (*State*), never with a box that a frame has grown. If the screen's data, scaling and
   results are the same, nothing is sent (a change of the work area alone sends only `NotchScreen`). Otherwise the frame box
   becomes that of this run (a grown box is dropped; the next frame grows it again if needed): `Place`, `SetHitRect` with the rectangle relative to the new box, and the
   view with the new scaling, which makes the new picture. If the chosen screen, its scaling or `A` changed, `NotchScreen` carries
   `jump` and the springs jump to their targets without motion (`motion.md`). An empty list keeps the last placement; before the first non-empty list
   nothing is placed. A move in progress keeps a union rectangle, the one of this run. A drag in `Pressed` or `Dragging` is rebased on a
   `ScreensChanged`: the fraction is kept, `start_cx` becomes the new `cx` and `start_x` becomes `last_x` (in `Pressed`,
   `start_x` stays).
5. **Choose a screen.** On `Notch::ChooseScreen(id)`: an id that is gone is ignored; otherwise store that screen's key by part 1 step 1 in `Monitor`, then step 4. The list of
   part 1 step 8 is sent as `ScreenMenu` when the screens or `Monitor` change, but not while a Holm menu is open.
6. **Staying on top and surviving the system** (F2, F12, F13).
   - With capability `Raise` (Windows): `Shell` keeps the last `covers_notch`. When a `FrontWindow` sets it, at `Menu::Closed`
     and at each `Overlay(FrontWindow)` while it is true: if no Holm menu is open and S1 is `Shown`, send `Raise(Notch)`.
     **Every** tick also sends `CheckFront`, covered or not, because a topmost window can open without a change of the front
     window; its answer sets or clears the value. The backend reports `covers_notch` true only if a visible, not cloaked window of another program above the notch overlaps
     the box, looking at no more than 1000 windows. Uncovered, nothing is sent. A restarted desktop shell sends the
     taskbar-created message; the Windows backend then sets the kinds of its shown windows again by itself, with no event to the core.
   - Linux (no capability `Raise`): Holm never raises; the window manager keeps a dock above.
   - `WindowLost`: go to `Recreating` and send `Destroy`, `Create`. When the answer is ok, send in this order `Place`,
     `SetHitRect`, `ExcludeFromCapture` if a share runs, and `Show` if the visibility is `Shown`, and a `NotchView` even if
     unchanged, for which the UI draws the whole buffer (the same after the first `Show`). A second `WindowLost` while creating does the same again. The shortcut and the click watch are not touched;
     they do not belong to the window.
   - `Resumed`: send `ReassertKinds` if S1 is `Shown` (a hidden window gets its kinds at the next `Show`); the backend sends the screen list by itself (step 4 follows).
   - Visibility: `HiddenFullscreen` disarms `Overlay(FadeOut)`, sends `Hide` at once and ends a drag. `HiddenByChoice` ends a
     drag too (step 7) and sets `faded`; from `Shown` it sends `NotchView.fade { to: 0, ms: 220 }` and arms
     `Overlay(FadeOut)` `Once` 220 ms, whose firing sends `Hide`; from `HiddenFullscreen` the window is hidden already and it
     sends only `fade { to: 0, ms: 0 }`. `Shown` disarms the timer, sends `Show` if the window was hidden, and, if `faded`
     (also after a fullscreen state in between), `fade { to: 1, ms: 160 }` and clears it. Both fades are cubic ease-out and at once
     with animations off (OVL-040).
7. **Drag** (OVL-006, F11; drag state table). Only with `Draggable` on, while S1 is `Shown` and no Holm menu is open. A
   `Notch::Pressed` with `0 <= y <= 8` enters `Pressed` and sends `SourceChanged(DraggingPosition(true))`: opening, closing and
   hover growth are suspended. A horizontal movement of at least `4 * scaling` device px from `start_x` enters `Dragging`, sends
   `DragStarted` (`notch-cards.md` puts away a task card that shows no running work) and `GrabEscape(true)`. The grab does not
   take the focus. `start_x` is the `desktop_x` of the press. Each move stores `last_x = desktop_x` and computes `cx = start_cx + (desktop_x - start_x)`, clamped as in part 1 step 5, its fraction (part 1 step 6), then runs part 1 with it, keeps the size of the box in force, takes `x` and `notch_x` from part 1 step 5 for that size and
   sends `Place`; the hit area follows by step 3. With `Jelly` on, animations on and `cx` changed, send `Lean` with
   `clamp((last_cx - cx) / scaling * 3, -18, 18)`; every end sends `Lean { 0 }` if one was sent. `Released`, `PointerLost` or a
   visibility of `HiddenFullscreen` or `HiddenByChoice` (2.10.1 loses the pointer when the window hides): save the fraction to `NotchPosition`. Escape: put back `stored`, send `Place` and save
   nothing. The notch closing does not end a drag. Every end of `Pressed` or `Dragging` sends `DraggingPosition(false)`, and of `Dragging` also `GrabEscape(false)`.
   Entering `Dragging` sets `swallow_click` and sends `SwallowClick(true)`; the next `Notch::Pressed`, wherever it is,
   clears it and sends `SwallowClick(false)`. While it is set, `notch-cards.md` and `motion.md` do nothing on a left
   `Notch::Clicked`, so the click that ends a drag is lost and no later one is, also when no click follows the drag. A press and
   release without the movement stays a click (`notch-cards.md`). *Settings > Reset* ends a drag without saving its fraction, stores
   null and runs step 4 at once.
8. **Keyboard** (OVL-033, F16; keyboard state table). The notch takes the keyboard only for a text field.
   `Notch::FieldFocused { by_user: false }` (a tool page focusing its own field) enters `Offered` and sends `TakeKeyboard`. Such
   a page is reached only by a click on its tool button (`notch-cards.md` step 11), so no origin is stored; if the system
   refuses, the field shows without a caret. `by_user: true` or the first `Notch::Typed` sends `TakeKeyboard` and enters `Asked`
   (from a granted `Offered` it goes straight to `Held`); `KeyboardGranted` ok gives `Held`. With `NOTCH_KEYBOARD`
   (`widgets-and-text.md` step 7.6) a `HotKeyPressed` that opens the notch does the same as a clicked field: `TakeKeyboard`,
   `Asked`. While the constant is `false` nothing changes. Typing ends on Escape (the notch
   closes, the text is kept and notes are saved at once), on `KeyboardGone` (the notch closes if the pointer is outside; nothing
   is given back), on `Notch::FieldLeft`, and whenever the notch closes. On every end except `KeyboardGone` send
   `GiveKeyboard(Notch)`. A drag does not end typing (as 2.10.1).
   Entering `Asked` or `Held` from another state sends `SourceChanged(Typing(true))`; leaving them sends `Typing(false)`.
   - Windows: the backend lifts no-activate, brings the window to the front, puts the style back. Windows allows this only
     right after a click on Holm; a refused request is the rule, not an error. `GiveKeyboard` only restores no-activate: as in
     2.10.1 the notch stays the front window until the user clicks elsewhere, and no former window is brought forward.
   - Linux: the backend remembers the focused window, asks with `_NET_ACTIVE_WINDOW` as source 2 (pager) and sets the focus.
     `GiveKeyboard` returns the keyboard to the remembered window only if the notch still has it.
9. **Click watch** (OVL-016, F14, F15). "Something closable is open" means the open notch, a peek or message, the volume view,
   a task card whose auto-hide runs, or the shown notch with `HideNotch` on; `notch-cards.md` owns that list and gives one
   boolean. When it turns true, `WatchClicks(true)` and `Armed`; when false, `WatchClicks(false)` and `Off`: no hook, listener or
   timer remains. The backend reports each left or right press as `PointerPressed` (also with swapped buttons), never the middle
   button or a wheel step, and sets `in_holm` for any Holm window (notch, menus, Holm window, stream and picker windows) by
   comparing the window under the pointer with Holm's own list. A pointer over the notch's hit rectangle is over a Holm window.
   If the position or the window below cannot be read, it reports nothing. The watch also runs while a notch menu or panel is open (`Menu::Opened` to `Menu::Closed`),
   also one opened from the closed notch: a menu counts as closable, because the notch never takes the focus and so no other
way tells a menu of a press elsewhere. "Nothing happens" of OVL-016 is about the notch: the press closes the menu only. Tooltip windows send `WindowShowing` like menus and never take input. `Shell` ignores
   the press if `in_holm`; with a menu open it sends `CloseMenu` and nothing else (`widgets-and-text.md`, *Menus*); otherwise it tells `notch-cards.md` "click outside", which decides what closes (a card waiting for a decision
   and a pinned large clock stay).
10. **Shortcut** (OVL-038, F17, F18; shortcut state table). It is wanted if `HotKey` is on or `HideNotch` is on. At start and when this changes, send `RegisterHotKey` or `UnregisterHotKey`. A change of `HotKey` or `HideNotch` that leaves it
    wanted while the state is `Taken` sends `RegisterHotKey` again. Answer `Taken` with no `previous` set, or `HotKeyLost`: Holm runs on; send `ShortcutTaken(true)` (every time) and the peek: with `HideNotch` on the 8 s peek of OVL-040 (the notch then stays
    visible, `notch-cards.md`), otherwise the 6 s peek of conflict 3, each of the two texts at most once per run. The 8 s
    pair is "{0} is taken by another app" / "The notch stays visible · choose another shortcut in Settings"; the 6 s pair is in
    step 11. A `Taken` for a newly chosen combination (`previous` set) is handled by step 11 alone: the old one is registered
    again and no `ShortcutTaken` is sent for the failed one. The peek of
    step 11 for a new combination does not count. Each `Request` has a `PeekLook` with an empty `icon` (no glyph is drawn),
    no `battery`, `text` the first line and `value` the second line of the pairs quoted in this document; `length` is the
    seconds named. A successful registration sends
    `ShortcutTaken(false)`. `HotKeyPressed` is handed to `notch-cards.md`, which toggles the notch and refuses to open while a
    fullscreen app, the phone view or the colour picker shows. A `HotKeyCombo` changed by sync or elsewhere, different from
    the one in the state, is registered anew (table). After a `WorkerDied` for `Keyboard` or `SystemEvents`, on the following `WorkerBack` of that worker, send again all that may have been on that thread (which
    thread holds what differs by system; a request that is already in force changes nothing): `Want(Front, true)`, the shortcut (state `Asking`) if `Registered` or `Asking`,
    `WatchClicks(true)` if `Armed`, `GrabEscape(true)` if `Dragging`.
11. **Change the shortcut** (OVL-039). `StartRecording`: `UnregisterHotKey` first, state `Recording`, the dialog shows its texts
    and "Now: {0}". The dialog is a window of its own (`WindowId::ShortcutDialog`, kind `Normal`, 380 by 220 logical px, times the `scaling` of the screen that holds the hub's centre, centred on the hub's
    `WindowBounds`, or on the notch screen's work area if the hub has none; the height is a *proposal*): on `StartRecording` `Create`; on ok `Place`, `Show` with `WindowShowing` in the same
    batch, `Activate`; `Destroy` when recording ends. If it ends before the answer to `Create`, `Destroy` is sent at once (effects
    run in order, so the window exists by then) and the late answer is ignored by its `OpId`. The dialog's texts are "Press the
    new shortcut" and "It opens and closes the notch from anywhere. Ctrl, Alt or Win with a letter, a digit, F1–F12 or Space.
    Esc cancels.". A failed `Create`, a `WindowLost` or a `PresentFailed` of it acts as
    `CancelRecording` and is logged. When it opens, `pressed_text` is the current
    shortcut (shown large). `HubWindow(Closed or Locked)` acts as `CancelRecording`. Each `KeyRecorded` writes the pressed modifiers and key into `pressed_text` (only modifiers, or a key that is not allowed: the
    modifiers followed by "…", no hint, as 2.10.1). With a key it runs part 3: refused gives the red hint "Add Ctrl, Alt or Win (or use an F-key)" and
    the dialog waits. An accepted one closes the dialog at once, as in 2.10.1. The same combination: register it again if wanted, else
    stay `Off`; no peek. A new one while wanted: `RegisterHotKey(new)`, state `Asking { new, previous }`. On `Registered`: store
    `HotKeyCombo` in its written form and peek "Shortcut: {0}" / "Opens and closes the notch from anywhere" for 4 s unless the
    notch is hidden by choice. On `Taken`: `RegisterHotKey(previous)`, state `Asking { previous, none }`, keep the setting, peek
    "{0} is taken by another app" / "The shortcut stays {0}" for 6 s. A new one while not wanted: store it, the 4 s peek, state
    `Off` (it is neither tried nor active). Escape or `CancelRecording`: close the dialog and register the old one again if
    wanted. If the old one also comes back `Taken` (another program took it while the dialog was open), the state is `Taken` and
    step 10 applies; the stored text is unchanged.
12. **Capture** (window side of CAL-004 and WIN-028, F19). "Black" below means black in the shared picture, never on the
    screen. On `ShareStarted`, `Shell` sends `ExcludeFromCapture(id, true)` for every Holm window that exists (CAL-004), and for
    each window shown later during the share: the notch before its `Show`, the others on `WindowShowing`, which comes in the
    same batch as their `Show`, so window effects and black rectangles are in force before they have a picture. If capability `CaptureExclusion` was reported `Missing` (Linux) nothing is asked and every window counts as `Refused`. In
    every other case (`Available`, `Limited` or not reported yet, as on Windows before its test at the first share)
    `ExcludeFromCapture` is sent and `CaptureResult` decides; a backend that cannot exclude answers `Refused`. While a window is `Asked` or `Refused`, its rectangle is in `BlackRects`; after any `Refused` (`refused_this_share`) every Holm window's rectangle is, until `ShareEnded`. A hidden window has no
    rectangle (the notch keeps its own until the `Hide` after a fade). A rectangle is the
    window's bounds, and for the notch `NotchView.frame.buffer` (step 3) in desktop coordinates plus a rim of 8
    device-independent px, so it covers ears, lean and the whole of a running move. `BlackRects` is sent
    with every `ShareStarted`, also when empty, in the same batch, so before the first picture, and again whenever a rectangle
    changes, at most 100 ms after a Holm window moves or changes size (HUB-009). For `WindowId::Hub` during a share, `ExcludeFromCapture` is sent and the rectangle of its `Place` is in `BlackRects` before
    its first picture. A window shown
    again or recreated during a share asks again with a new `OpId`, also while the old question is unanswered. At `ShareEnded`: `ExcludeFromCapture(id, false)` for all, every window
    `Open`, `BlackRects` empty.
13. **End** (F20). On `Ending`: `UnregisterHotKey`, `WatchClicks(false)`, `GrabEscape(false)` if a drag runs (the drag is not
    saved), `GiveKeyboard` unless the keyboard state is `Free`, disarm the timers of this document, then the program destroys the windows. A crash frees hot
    keys, hooks, grabs and windows with the process.

### Part 3: `HotKeyCombo`

Reading stored text: split at `+`, trim, ignore case and order. Aliases: `control` = Ctrl; `super`, `meta`, `cmd` = Win. Keys:
A-Z, 0-9, F1-F12, Space. Empty parts are skipped, a repeated modifier counts once, and of several other words the last one is
the key (as 2.10.1 reads them). At least one of Ctrl, Alt, Win, except for an F key; Shift alone is not enough.
Anything else (`H`, `Shift+H`, `Ctrl+Escape`, `Ctrl+F13`, `Ctrl+Alt`) reads as Ctrl+H and the stored text is not rewritten
(`storage.md`, values made safe on use). Written form: Ctrl, Alt, Shift, Win in this order, then the key, joined with `+`. The
recorder applies the same rule to the pressed keys.

### Window state table

Events: St = `Started`, Ok / Fail = `WindowCreated`, Sc = `ScreensChanged` or `SettingsChanged`, Lo = `WindowLost` or
`PresentFailed`, Re = `Resumed`, V+ / Vf / Vh = visibility `Shown` / `HiddenFullscreen` / `HiddenByChoice`, T = `CreateRetry`,
En = `Ending`. "Kept" means the value is remembered and used when the window is there.

| State | St | Ok | Fail | T | Sc | Lo | Re | V+ | Vf | Vh | En |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Absent` | `Create`; `Creating` | ignored | ignored | ignored | kept | ignored | ignored | kept | kept | kept | nothing |
| `Creating` | ignored | `created_ok`; with a screen list step 1, then `Shown` or the kept hidden state | first: arm retry; second: `Failed` | `Create` | kept | `Destroy`, `Create`; stays | ignored | kept | kept | kept | `Absent` |
| `Shown` | ignored | ignored | ignored | ignored | step 4 | `Destroy`, `Create`; `Recreating` | kinds again | nothing | `Hide`; a drag ends and saves; `HiddenFullscreen` | fade out, then `Hide`; `HiddenByChoice` | step 13; `Absent` |
| `HiddenFullscreen` | ignored | ignored | ignored | ignored | step 4, shown at show | `Destroy`, `Create`; `Recreating` | nothing | `Show`, fade in if `faded`; `Shown` | stays | fade to 0 at once, `faded`; `HiddenByChoice` | step 13; `Absent` |
| `HiddenByChoice` | ignored | ignored | ignored | ignored | step 4, shown at show | `Destroy`, `Create`; `Recreating` | nothing | disarm `FadeOut`; `Show` if hidden; fade in; `Shown` | disarm `FadeOut`; `Hide`; `HiddenFullscreen` | stays | step 13; `Absent` |
| `Recreating` | ignored | step 6 order; `Shown` or the kept hidden state | as `Creating` | `Create` | kept | `Destroy`, `Create`; stays | ignored | kept | kept | kept | `Absent` |
| `Failed` | ignored | ignored | ignored | ignored | screens: `Create`; `Recreating`. Settings: kept | ignored | `Create`; `Recreating` | kept | kept | kept | `Absent` |

In `Creating` and `Recreating` a screen list that arrives after `created_ok` does what the `Ok` cell says. In `Recreating` one
retry follows a first failure, as in `Creating`. A second `PresentFailed` within 60 s (step 3) gives
`Destroy`; `Failed`.

### Drag state table

Events: P = `Notch::Pressed` with y at most 8 (`Draggable` on), M = `DragMoved` by `4 * scaling` px or more, m = smaller move,
R = `Released`, E = Escape, L = `PointerLost`, F = visibility `HiddenFullscreen` or `HiddenByChoice`, X = notch closes, S = screens change,
Z = reset, En = `Ending`.

| State | P | M | m | R | E | L | F | X | S | Z | En |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Idle` | `Pressed` | nothing | nothing | nothing | to the keyboard table | nothing | nothing | nothing | re-place | `NotchPosition` null; step 4 | nothing |
| `Pressed` | stays | `Dragging`; `DragStarted`; `GrabEscape(true)` | stays | `Idle` (a click) | `Idle`, nothing saved | `Idle`, nothing saved | `Idle` | `Idle` | rebase (step 4); stays | null; step 4; `Idle` | nothing saved; `Idle` |
| `Dragging` | stays | move | move | save; `Idle` | `stored` back; `Idle` | save; `Idle` | save; `Idle` | stays (the drag goes on; with `HideNotch` on, F follows) | re-place with the current fraction, rebase (step 4); stays | null; step 4; `Idle` | `GrabEscape(false)`; nothing saved; `Idle` |

### Keyboard state table

| State | Page focuses its field | Field clicked or typed | `KeyboardGranted` ok | `KeyboardGranted` no | Pointer leaves | Escape | `KeyboardGone` | `Notch::FieldLeft` | Notch closes | Drag starts | `HotKeyPressed` that opens the notch | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Free` | `TakeKeyboard`; `Offered` | `TakeKeyboard`; `Asked` | ignored | ignored | nothing | closes the notch if open | nothing | nothing | nothing | nothing | with `NOTCH_KEYBOARD`: `TakeKeyboard`; `Asked`; else nothing | nothing |
| `Offered` | stays | granted: `Held`; else `TakeKeyboard` again (new `OpId`); `Asked` | granted = true | `Free`; field without caret; log `overlay.keyboard` | notch closes by OVL-014 | closes; `GiveKeyboard`; `Free` | `Free`; close if pointer gone | `GiveKeyboard`; `Free` | `GiveKeyboard`; `Free` | stays | nothing (the notch is open, so the press closes it) | `GiveKeyboard`; `Free` |
| `Asked` | stays | stays | `Held` | `Free`; field without caret; log `overlay.keyboard`; close if pointer gone | stays (counts as typing) | closes; `GiveKeyboard`; `Free` | `Free`; close if pointer gone | `GiveKeyboard`; `Free` | `GiveKeyboard`; `Free` | stays | nothing (the notch is open, so the press closes it) | `GiveKeyboard`; `Free` |
| `Held` | stays | stays | ignored | ignored | notch stays open | closes, text kept, notes saved; `GiveKeyboard`; `Free` | `Free`; close if pointer gone | `GiveKeyboard`; `Free` | ends typing, notes saved; `GiveKeyboard`; `Free` | stays | nothing (the notch is open, so the press closes it) | `GiveKeyboard`; `Free` |

### Click watch state table

| State | Closable or notch menu opens | Last of them goes | Press with `in_holm` false | Other press | `Ending` |
| --- | --- | --- | --- | --- | --- |
| `Off` | `WatchClicks(true)`; `Armed` | nothing | ignored | ignored | nothing |
| `Armed` | stays | `WatchClicks(false)`; `Off` | menu open: `CloseMenu`; else "click outside" to `notch-cards.md` | ignored | `WatchClicks(false)`; `Off` |

### Shortcut state table

"Wanted" is `HotKey` on or `HideNotch` on.

| State | Wanted turns on | Wanted turns off | `Registered` | `Taken` or `HotKeyLost` | `HotKeyPressed` | `StartRecording` | `KeyRecorded` valid | `KeyRecorded` refused | `CancelRecording` or Escape | Stored combination differs | `HotKey` or `HideNotch` changes, still wanted | `WorkerBack` | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Off` | `RegisterHotKey`; `Asking` | nothing | ignored | ignored | ignored | `Recording { previous: stored }` | ignored | ignored | ignored | nothing | nothing | nothing | nothing |
| `Asking` | nothing | `UnregisterHotKey`; if `previous` set, store the new one (no peek); `Off` | `Registered`; if `previous` set, store and 4 s peek | `previous` set: register it, 6 s peek; else `Taken`, step 10 | ignored | `UnregisterHotKey`; `Recording` | ignored | ignored | ignored | `UnregisterHotKey`; `RegisterHotKey(new)`; `Asking`, `previous` unset | nothing | `RegisterHotKey` again (new `OpId`); stays, `previous` kept | `UnregisterHotKey`; `Off` |
| `Registered` | nothing | `UnregisterHotKey`; `Off` | ignored | `HotKeyLost`: `Taken`, step 10 | hand to `notch-cards.md` | `UnregisterHotKey`; `Recording` | ignored | ignored | ignored | as in `Asking` | nothing | `RegisterHotKey`; `Asking` | `UnregisterHotKey`; `Off` |
| `Taken` | `RegisterHotKey` again; `Asking` | `Off` | ignored | stays; no new peek | ignored | `Recording` | ignored | ignored | ignored | as in `Asking` | `RegisterHotKey`; `Asking` | nothing | `Off` |
| `Recording` | stays | stays; on leaving `Off` | ignored | ignored | ignored (keys go to the dialog) | stays | step 11 | red hint; stays | register previous if wanted: `Asking`; else `Off` | `previous` = the new one | stays | nothing | `Off` |

`WorkerDied` changes no state in these six tables; the work is sent again at `WorkerBack`. A `StartRecording` while `Asking` with `previous` set keeps that `previous` as the old combination.

### Capture state table (per window)

| State | Share starts or window shown during a share | `Excluded` | `Refused` | Share ends | `Ending` |
| --- | --- | --- | --- | --- | --- |
| `Open` | `CaptureExclusion` `Missing`: `Refused` without asking; else `ExcludeFromCapture(true)`, black; `Asked` | ignored | ignored | nothing | nothing (the windows are destroyed) |
| `Asked` | ask again (new `OpId`); black stays; `Asked` | `Excluded`; black ends unless `refused_this_share` | `Refused`; all windows black | `ExcludeFromCapture(false)`; `Open` | nothing (the windows are destroyed) |
| `Excluded` | ask again, black; `Asked` | stays | `Refused`; all black | `ExcludeFromCapture(false)`; `Open` | nothing (the windows are destroyed) |
| `Refused` | unless `Missing`: ask again; `Asked` (all stay black); else stays | ignored | stays | `Open`; unless `Missing`, `ExcludeFromCapture(false)` | nothing (the windows are destroyed) |

## When something goes wrong

No step here shows the user an error code of SET-023: none of these failures lose data, and those codes belong to transfers,
streams and calls. The code that `first-start.md` P1 step 8 writes for a notch window that cannot be made is the log cause
`overlay.window`. A logged failure writes `Log::Error("overlay", none, cause)`, at most once per cause and run (*proposal*): `overlay.window`
(not created), `overlay.present` (failed three times), `overlay.hit-area`, `overlay.keyboard`, `overlay.capture` (exclusion
refused), `overlay.dialog` (shortcut dialog). A click hook or a shortcut the system refuses for another reason than "taken"
is logged by the backend (`platform-windows.md`), which alone knows of it. A failed
backend call never ends the app (architecture 9.4); a panic in a backend worker is caught at its edge and reported as
`WorkerDied` (`events-and-effects.md`).

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| 2 | The window cannot be made (a missing X server is caught earlier, `platform-linux.md` S.1) | at start, after the retry, a start failure message of `first-start.md` and Holm ends (OVL-041: never silence); later in a run no notch | settings untouched | at the next start, `Resumed` or screen change |
| 2 | No compositor on X11 | opaque area around the notch, as in 2.10.1 | everything | never; capability `Limited` |
| 2, 6 | A window manager drops the kinds | the notch may sink below others on Linux | — | at the next show or `Resumed` |
| 3 | Hit area refused | the last area stays; a click beside a grown notch may pass for one move | last confirmed area | at the next change |
| 3 | No Shape extension on X11 | the whole box takes the mouse | — | never; capability `Limited` |
| 3 | Present fails | the last picture stays | the shape state | at once, twice; after 3 in a row the window is made again; again within 60 s: no notch until `Resumed` or a screen change |
| 3 | X server applies a size late | nothing; the frame waits for the notice | the frame | at the configure notice |
| 4 | The screen list is empty | the notch stays where it was | last placement | at the next `ScreensChanged` |
| 4 | Chosen display missing | the notch on the primary, then the first | `Monitor` unchanged | it returns with the display |
| part 1 | Bad stored value | centred notch, primary display | the file unchanged | never |
| 6 | Window destroyed from outside | the notch vanishes for the time of one new window | all core state | at once |
| 6 | Covered by another topmost window | the notch is back within 1.5 s | everything | every check |
| 7 | Drag interrupted | the notch stays where it is and the place is saved | the new fraction | — |
| 7 | Escape grab refused | Escape does not cancel; release still saves | fraction | at the next drag |
| 7 | The save fails | nothing visible; `storage.md` handles it | the fraction in memory | by `storage.md` |
| 8 | Keyboard refused (Windows outside a click) | no caret; typing goes to the other app | field text | at the next click |
| 9 | Windows: hook cannot be installed | very short clicks may be missed; the backend polls the button state every 35 ms instead and reports `Limited` | everything | at the next `WatchClicks(true)` |
| 9 | Linux without XInput 2 | the notch closes only when the pointer leaves | everything | never; capability `Limited` |
| 9 | Pointer position unreadable | nothing closes | — | next press |
| 10 | Shortcut taken, or lost after a layout change | one peek per text and run (step 10) | `HotKeyCombo` unchanged | at the next start, or a change of `HotKey`, `HideNotch` or `HotKeyCombo` |
| 10 | Linux: one lock state refused | all four grabs are released, then `Taken` | Holm runs on | as above |
| 11 | New shortcut taken | 6 s peek; old one active | old text | when the user chooses again |
| 12 | Exclusion refused or not yet answered | the shared picture shows black areas | the share runs | at the next show of that window or the next share |
| 13 | Ending takes longer than 10 s | nothing; the process is ended (OVL-052) | files | never |

## Limits

| What | Value | Source |
| --- | --- | --- |
| Base box width | 560 device-independent px | OVL-002 |
| Ear | 10 px, 0 in the slim shape | OVL-002 |
| Hit rectangle | `(w + 20) * 1.12 * scale` by `h * scale * 1.15 + 2`, floor and ceil | OVL-003, WIN-004, LNX-004 |
| Alpha inside the hit rectangle | 1 of 255 (Windows) | conflict 2, *proposal* |
| Usable display width | `max(3, floor(width / scaling))` | OVL-004 |
| Scale fit margin | 2 px | OVL-004 |
| Settings scales | 0.7 to 1.5 | `storage.md` |
| Overshoot reserve | 16 device-independent px extra width when the box grows | as 2.10.1 |
| Fade of the hidden notch | in 160 ms, out 220 ms | OVL-040 |
| Drag grip, threshold | top 8 px; 4 px times scaling | OVL-006 |
| Jelly lean | at most 18 px, 3 times the movement | OVL-006 |
| Raise check (Windows) | every 1.5 s, tolerance 0 so that the 1.5 s of OVL-001 holds, plus each front-window event; at most 1000 windows | OVL-001, WIN-005 |
| Click watch | one event per press; poll fallback 35 ms only while armed and the hook failed (Windows) | OVL-016, WIN-012 |
| Window creation retry | once, after 1 s | *proposal* |
| Present failures before recreating | 3 in a row; a second time within 60 s ends in `Failed` | *proposal* |
| Shortcut peeks | 4 s success, 6 s taken, 8 s taken while hidden | OVL-039, OVL-040 |
| Linux grabs per shortcut | 4 (Caps Lock and Num Lock states) | LNX-008 |
| Black rim around the notch | 8 device-independent px | CAL-004, WIN-028 |
| Notch buffer | rectangle of the shapes of a running move (step 3); shrunk at rest | architecture 5.7 |
| Shortcut dialog | 380 by 220 | HUB-013; height *proposal* |
| Wake-ups at rest from this document | Linux none; Windows only the 1.5 s check that `notch-cards.md` already counts | architecture 3.5 |
| Screens | no limit of our own; menu labels change form at 4 | OVL-005 |

## Windows and Linux

| Topic | Windows | Linux (X11, XWayland) |
| --- | --- | --- |
| Window | layered tool window, no activate, topmost; kinds again after each show | 32-bit visual, dock type, `_ABOVE`, `_STICKY`, `_SKIP_TASKBAR`, `_SKIP_PAGER` again after each show |
| Presenter | one call sets place, size and picture with alpha | shared-memory picture into the fixed-size window; drawn for the size of the last configure notice |
| Hit area | window region plus alpha 1 inside it (conflict 2) | input shape; required, because a 32-bit window is hit everywhere |
| Staying on top | raise only when covered | the window manager; no raise |
| Desktop restart | on the taskbar-created message the backend sets the kinds again by itself | window manager restart gives `WindowLost` or kinds again at the next show |
| Keyboard | lift no-activate after a click only | `_NET_ACTIVE_WINDOW` source 2; give back only if still held |
| Click watch | low-level mouse hook on the input hook thread while armed; 35 ms poll if the hook fails | XInput 2 raw presses on the root window while armed; buttons 4 to 7 left out |
| Escape during a drag | the input hook thread swallows Escape alone while `GrabEscape` is on | grab of Escape on the root window while `GrabEscape` is on |
| Shortcut | registered hot key | four grabs on the root window; after a layout change the key is grabbed at its new place (*proposal* of LNX-008); under Wayland only while an X11 window has the keyboard |
| Capture | exclusion per window from Windows 10 version 2004; else black | no exclusion; always black |
| Front window | event plus 1.5 s check | property events, no timer |

Nothing of this document is hidden on either system. Without XInput 2 the click watch and without the Shape extension the
click-through fall back as said (both `Limited`). Under Wayland the overlay runs through XWayland; whether each compositor honours
the dock type and the input shape is not tested.

## Tests

| Acceptance | Test | Needs a real system |
| --- | --- | --- |
| OVL-001 focus kept | `ScriptedPlatform`: start and a click outside a field send no `TakeKeyboard`; real test: another window keeps the focus | Windows and Xvfb |
| OVL-001 raised within 1.5 s | core: `FrontWindow { covers_notch: true }` gives `Raise`, not with a menu open; real test with a topmost window; never raised when uncovered for 10 min | Windows |
| OVL-001 window not shrunk at the end of a move | unit on S2; self-test check (OVL-046) | no |
| OVL-001 start-up work once | core: hide and show send only kinds, no second `RegisterHotKey` | no |
| OVL-003 click 120 px left goes through | `Placement`: the point is outside `hit` for scale 1, 1.5, 2; real test asks the system which window is at that point (architecture 5.4) | both |
| OVL-003 area before the move | program with the scripted platform: `SetHitRect` is carried out before the first present of the move; core: a refused area keeps the last one | no |
| OVL-004 400 px display | `Placement` with width 400: box and shape inside the display | no |
| OVL-004 `NotchPosition` NaN, -1, 2 | `Placement`: centre, 0, 1 | no |
| OVL-005 unplug and replug | core: `ScreensChanged` without B places on the primary, with B again on B; `Monitor` never written | no |
| OVL-005 same names | `Placement` and menu: the chosen one is ticked alone; `X,Y` stored and found after restart | no |
| OVL-006 drag survives restart | core: drag to the right end, release, `Setting::Set(NotchPosition, 1 - Wb / (2 * screen width))`; restart places the box at the right end | no |
| OVL-006 Escape puts back | core: drag then `EscapePressed`: start place, no `Setting::Set`; real test that the grab delivers Escape | both for the grab |
| OVL-006 3 px move | core: a click, nothing saved | no |
| OVL-016 desktop click closes | core with the watch event | no |
| OVL-016 waiting card stays | core; checks the event reaches `notch-cards.md` | no |
| OVL-016 wheel, middle button, Holm window | backend parse test on recorded XInput 2 bytes; core filter | no |
| OVL-016 short click | a press under 35 ms closes | Windows |
| OVL-016 watch off | `WatchClicks(false)` as soon as nothing closable is open | no |
| OVL-033 typing holds, Escape closes and keeps | core over the keyboard table, with `tools.md` saving notes | no |
| OVL-033 opened page does not hold | core: no `by_user`, pointer leaves, notch closes | no |
| OVL-038 Ctrl+H toggles | core with `HotKeyPressed`; real registration in another app | both for the key |
| OVL-038 taken is told | core: `Taken` gives one peek per run | no |
| OVL-038 blocked while picking colour, fullscreen, phone view; opens over a task card | core, with `notch-cards.md` | no |
| OVL-039 `"shift+control+k"` | `HotKeyCombo` reads `Ctrl+Shift+K`; unreadable texts give `Ctrl+H` | no |
| OVL-039 only K | recorder refuses, state stays `Recording`, hint shown | no |
| Window lost or presents fail | core: `WindowLost` and `PresentFailed` give `Destroy`, `Create`, then place, hit area, exclusion and `Show` in that order | core; a desktop shell restart by hand on Windows |
| New shortcut taken | core: `Taken` with `previous` registers the old one and peeks; `HotKeyLost` tells once | no |
| Capture black areas | core: a `Refused` gives all windows black with the 8 px rim; real: viewer never sees an open chat | Windows for exclusion |
| Linux without compositor | Holm starts, `Limited` reported | Xvfb without compositor in CI |
| No timers at rest | scheduler count with the notch closed: Linux none, Windows only `FrontWindow` | no |
| Notch still at a screen edge | `Placement` at `NotchPosition` 1 with a shape wider than the base box: `x + notch_x` equals the `cx` of the narrow shape | no |
| Drag against a redraw | core: a move and then a frame that grows the box, both while `Dragging`, keep the drag's `cx` | no |
| Fade after fullscreen | core: `HiddenByChoice`, `HiddenFullscreen`, `Shown` sends `fade { to: 1 }` | no |
| Buffer covers kicks | core: a pulse and a jiggle frame fit inside `buffer`; after `ShapeAtRest` it is the resting one | no |
| Recreated window is redrawn | core: after `WindowCreated` following `WindowLost`, `frame.window` has risen | no |
| Capture on Windows before the test | core: no capability reported, `ShareStarted` sends `ExcludeFromCapture` | no |
| Grown box stays on the display | core: an overshoot on a 400 px display keeps the box inside | no |
| Picture after a box or buffer change | both presenters: grow the box, move and shrink the buffer with an empty changed list; the pixels equal the new buffer and are see-through elsewhere | both |
| A drag swallows only its own click | core: drag ended by `PointerLost`, then press and click: the click acts | no |
| Every cell of the six state tables | one core test per cell, generated from the table | no |

## Not in this document

- Shape, springs, frame timing and Jelly: `motion.md`. Which view shows, what closes, fullscreen hiding (OVL-011), the hidden
  notch (OVL-040) and the front window check: `notch-cards.md`. The pixels themselves: `holm-ui` through `widgets-and-text.md`
  and `look.md`.
- System calls in detail: `platform-windows.md` (WIN-002 to WIN-013, WIN-028), `platform-linux.md` (LNX-003 to LNX-010).
  Settings storage and value repair: `storage.md`.
- One running Holm, the start failure text and waking the running copy (OVL-041, OVL-042): `first-start.md`. The shortcut
  dialog's place in the Holm window (HUB-013): `hub.md`. Screen sharing and painting black: `streams-and-calls.md`.
- Reading `HOLM_DEV_TOP` (development builds only, device px as OVL-053) belongs to `storage.md` with the other environment
  values; this document only takes it as `top_offset`.
- Why this merge: three drafts were compared. The structure of the "fewest parts" draft is the base (four parts, one pure
  placement function). From the "failure cases" draft come the list F1 to F20, the window recreation after `WindowLost`, the
  wait for the hit area before a move, the X11 configure rule, alpha 1 for the rim, the 35 ms poll fallback, the rule
  that keeps the opening press from closing (both buttons read when arming), and the ending step. From the "data and states" draft come the window life with
  its two hidden states, the frame box that is not shrunk at rest, the keyboard state `Offered`, and the capture state per
  window. Disagreements were settled by the chapters: the box is not shrunk because OVL-001 and OVL-046 say so (conflict 1);
  Escape during a drag is a grab of Escape alone, not taking the keyboard, because OVL-001 forbids taking it outside a text
  field; capture failure paints all windows black with an 8 px rim because WIN-028 and CAL-004 say so; same-named displays
  store `X,Y` because OVL-005 asks them to stay apart and the stored form stays one 2.10.1 can read (conflict 4); the taken
  shortcut at start uses an existing text, not a new one (conflict 3).
- Left open: conflicts 1 to 7; the Wayland shortcut portal (LNX-008, decided elsewhere); the numbers marked *proposal*;
  whether alpha 1 is invisible on every design (prototype); OVL-045 waits for the measurement of the new program; a move
  between displays (step 4 jumps).
