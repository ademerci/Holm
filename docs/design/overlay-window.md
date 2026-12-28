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
   measurable memory or time on Windows, the planner changes either OVL-001 or 5.7.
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
   `Keyboard` operation. `platform-windows.md` and `platform-linux.md` must name both; neither chapter does yet.
6. **Capture protection has no owner feature here.** README section 3 gives this document "capture protection", but CAL-004
   belongs to `streams-and-calls` and WIN-028 to `platform-windows`. This document lays down only the window side: which
   windows, when exclusion is switched on and off, and the black rectangles handed to the stream when it fails.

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
| OVL-045 Software rendering | not built as a switch: README section 3 lists it under "only if a measurement of the new program shows a need" (rule R9). The processor painter of architecture 5.4 is the only path and `HOLM_GPU` is read by nothing. The equal look of text and icons on both systems belongs to `widgets-and-text.md`; this document only presents finished pixels |

### The four parts

| Part | Crate | What it is | Features |
| --- | --- | --- | --- |
| 1. `Placement` | `holm-view` | pure function: screens, settings and shape in; window box, notch position, scale and hit rectangle out | OVL-003, OVL-004, OVL-005, OVL-006 (the arithmetic) |
| 2. `Shell` | `holm-core`, area `Overlay` | the state of this document: window life, frame box, drag, keyboard, click watch, shortcut, capture | OVL-001, OVL-006, OVL-016, OVL-033, OVL-038 |
| 3. `HotKeyCombo` | `holm-view` | pure reader and writer of the shortcut text, and the recorder rule of the dialog | OVL-038, OVL-039 |
| 4. `OverlayWindow` | `holm-platform`, implemented in both backends | one handle per Holm window: create, show, hide, place, present pixels, hit area, take and give back the keyboard, raise, capture exclusion | OVL-001, OVL-003, OVL-033; window side of CAL-004 |

The screens list, the front window, the shortcut, the click watch and the Escape grab come from the traits `Screens` and
`Keyboard` (architecture 6.1). No other part is needed.

## State

All of `Shell` lives in the core on the main thread (architecture 3.3). The pixel buffer belongs to `holm-ui`, the window
handles to the program `holm`. Nothing is written to disk except `Monitor`, `NotchPosition` and `HotKeyCombo`, through
`storage.md`.

| What | Type | Owner | On disk | At the end of the program |
| --- | --- | --- | --- | --- |
| Settings read here | `Monitor: Option<String>`, `NotchPosition: Option<f64>`, `Draggable`, `HotKey`, `HotKeyCombo`, `HideNotch`, `CollapsedScale`, `ExpandedScale`, `ExpandedWidth` | core (settings) | `settings.json`, as `formats-files.md` says | kept |
| Screens | `Vec<Screen { id, name: Option<String>, x, y, width, height (device px), scaling: f64, primary: bool }>` | `Shell`, from `Screens` | no | lost |
| Chosen screen | index into the screens, made by part 1 | `Shell` | no (only `Monitor`) | lost |
| Window life | `WindowLife` (S1) | `Shell` | no | window destroyed |
| Frame box | `FrameBox` (S2) in device px | `Shell` | no | lost |
| Hit rectangle | last sent and last confirmed, device px relative to the box | `Shell` | no | lost |
| Drag | `Drag` (S3) | `Shell` | no | lost; a running drag is not saved |
| Keyboard | `KeyboardHold` (S4) | `Shell` | no | given back |
| Click watch | `ClickWatch` (S5) | `Shell`; the backend owns hook or listener | no | removed |
| Shortcut | `Shortcut` (S6) plus `told_taken: bool` | `Shell` | only `HotKeyCombo` | released by the system with the process |
| Capture | `Capture` per window (S7) | `Shell` | no | lost |
| Window handles | one `OverlayWindow` per `WindowId` (`Notch`, `Hub`, `Badge`, and windows of other documents) | program `holm`, main thread | no | dropped |
| Pixel buffer of the notch | owned by `holm-ui` | `holm-ui` | no | dropped; size rule in *Limits* |

The core never holds a window handle; it sends effects naming a `WindowId`, and the program maps the id to the handle.

**S1 `WindowLife`:** `Absent` (before `Started`, after `Exit`), `Creating`, `Shown`, `HiddenFullscreen` (a fullscreen app is in
front on its display, OVL-011), `HiddenByChoice` (`HideNotch` on and notch closed, OVL-040), `Recreating` (the system destroyed
the window from outside), `Failed`.

**S2 `FrameBox`:** `Rest(box)`, the box of the current shape; `Moving(box)`, the union of the boxes of the shape at the start of
a move and of its target, made before the first frame. A frame that overshoots grows the box for that frame and it stays grown;
at rest the box is **not** shrunk (OVL-001). It shrinks only as part of the union at the next move, or when placement changes.

**S3 `Drag`:** `Idle`; `Pressed { at_x, start_fraction }` (left press in the top 8 px with `Draggable` on);
`Dragging { start_x, start_fraction, fraction }` (moved at least `4 * scaling` device px).

**S4 `KeyboardHold`:** `Free` (another program has the keyboard); `Offered` (a tool page focused its own field: typed keys reach
Holm, the notch is not held open); `Asked` (`TakeKeyboard` sent after a user action, answer not yet back); `Held { typed }` (the
user clicked the field or typed). `Offered`, `Asked` and `Held` keep, on Linux only, the id of the window that had the keyboard.

**S5 `ClickWatch`:** `Off` (no hook, listener or timer); `Armed { ignore_before: Instant }` (something closable is open; presses
older than the moment of arming are dropped, so the press that opened the notch does not close it).

**S6 `Shortcut`:** `Off`; `Asking(combo)`; `Registered(combo)`; `Taken(combo)`; `Recording { previous }` (the dialog "Keyboard
shortcut" is open and nothing is registered, so its keys reach the dialog).

**S7 `Capture`**, per Holm window: `Open`, `Asked`, `Excluded`, `Refused`.

## Inputs and outputs

All messages are in the area `Overlay` of `events-and-effects.md`; every event that answers an effect carries its `OpId` first.
Device px are integers; positions are in the coordinates of the whole desktop as the system reports them.

**Events in**

| Event | Sent by | Meaning |
| --- | --- | --- |
| `System(Started)`, `System(Resumed)`, `System(Ending)` | program | as in `events-and-effects.md` |
| `WindowCreated(OpId, WindowId, Ok or Err(reason))` | `OverlayWindow` | the window exists with its kinds, or why not |
| `WindowLost(WindowId)` | `OverlayWindow` | the system destroyed or unmapped the window from outside (desktop shell restart, window manager restart) |
| `ScreensChanged(Vec<Screen>)` | `Screens` | at start, after any change of screens, their place or scaling, and after `Resumed` |
| `FrontWindow { fullscreen: bool, covers_notch: bool }` | `Screens` | on each change of the front window; on Windows also on the timer `Overlay(FrontWindow)` |
| `HitAreaSet(OpId, ok)` | `OverlayWindow` | region or input shape applied, or refused |
| `Presented(OpId, ok)` | presenter | a picture reached the window, or failed |
| `PointerPressed { button, x, y, at, in_holm: bool }` | `OverlayWindow` (in the notch) or the click watch (elsewhere) | a press; `in_holm` is true for any Holm window |
| `PointerMoved { x }`, `PointerReleased`, `PointerLost` | `OverlayWindow` | only while a press in the notch holds the pointer |
| `KeyboardGranted(OpId, ok)`, `KeyboardGone` | `OverlayWindow` | the keyboard came, or another window took it |
| `EscapePressed` | `Keyboard` (grab during a drag) or the notch's own text field | Escape |
| `HotKeyPressed` | `Keyboard` | the shortcut, once per press, never repeated while held |
| `HotKeyResult(OpId, Registered or Taken)` | `Keyboard` | answer to `RegisterHotKey` |
| `CaptureResult(OpId, WindowId, Excluded or Refused)` | `OverlayWindow` | answer to `ExcludeFromCapture` |
| Intents `Notch::FieldFocused { by_user }`, `Notch::Typed`, `Notch::FieldLeft`, `Notch::ChooseScreen(index)`, `Settings::ResetPosition`, `Shortcut::StartRecording`, `Shortcut::KeyRecorded(keys)`, `Shortcut::CancelRecording` | UI | what the user did |
| `Overlay(Frame)`, `Overlay(FrontWindow)` | scheduler | see `motion.md` and *Limits* |

**Effects out** (target `Platform` unless said otherwise)

| Effect | Meaning |
| --- | --- |
| `Create(OpId, WindowId, WindowKind)` | once per window and run, again only after `WindowLost` |
| `Show(WindowId)`, `Hide(WindowId)` | showing sets all window kinds again |
| `ReassertKinds(WindowId)` | the kinds again without showing (after `Resumed`, after a desktop shell restart) |
| `Place(WindowId, Rect)` | window box on the desktop |
| `SetHitRect(OpId, WindowId, Rect)` | the only area that takes the mouse; never empty |
| `TakeKeyboard(OpId, WindowId)`, `GiveKeyboard(WindowId)` | typing in a text field |
| `Raise(WindowId)` | topmost again (Windows only) |
| `WatchClicks(bool)` | start or stop the click watch |
| `GrabEscape(bool)` | Escape alone, while a drag runs |
| `RegisterHotKey(OpId, HotKeyCombo)`, `UnregisterHotKey` | the global shortcut |
| `ExcludeFromCapture(OpId, WindowId, bool)` | capture exclusion on or off |
| `Setting::Set(name, value)` to target `Disk` | `NotchPosition`, `Monitor`, `HotKeyCombo` |
| `Log { code, number }` to target `Log` | codes and numbers only, at most once per run and kind |
| view updates `NotchView.peek`, `MenuView.screens`, `ShortcutDialogView` | texts the UI shows; `view-models.md` owns their shape |

The presenter is not an effect: `holm-ui` hands pixels and changed rectangles straight to the window handle on the main thread
(architecture 5.2). It answers with `Presented`.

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

`place(screens, settings, shape) -> Placement { screen, window: Rect, notch_x, scale, hit: Rect }`. All inputs are values; the
function has no state. Steps in this order:

1. **Choose the screen.** The key of a screen is its name, or `X,Y` of its top left corner in device px if it has no name.
   Compare `Monitor` ignoring case: first with each screen's name, then with each screen's `X,Y`. No match, or `Monitor` null:
   the primary screen; no primary: the first. This step never changes the setting, so the notch returns when the display returns.
   Choosing a screen in the menu stores its name, or its `X,Y` if it has no name or its name is not unique (conflict 4).
2. **Usable width** `A = max(3, floor(width / scaling))`, in device-independent px.
3. **Fit the scale.** Scales from settings are first clamped to 0.7 to 1.5 (`storage.md`). For a shape of width `w` and ear `e`
   (from `motion.md`), `frame = w + 2 * e` and `scale = min(scale, max(1, A - 2) / frame)`.
4. **Window box.** Width in device-independent px: `W = min(A, max(ceil(max(560, (ExpandedWidth + 20) * 1.12) *
   max(CollapsedScale, ExpandedScale)), ceil(frame * scale) + 2))`, then times `scaling`, rounded to the nearest whole device px.
   Height: `ceil(max(h, 1) * scale) + 2`, grown, never shrunk, while a move needs more (S2).
5. **Place along the edge.** With `left = screen.x`, `right = screen.x + screen.width`, `Wd` the box width in device px and `f`
   the fraction (`NotchPosition` if finite, clamped to 0..1, else 0.5): `x = round_half_even(left + (right - left) * f - Wd / 2)`,
   clamped to `[left, max(left, right - Wd)]`. `y = screen.y`, the top of the full area, not the work area. The notch is centred
   in the box.
6. **Fraction from a position** (for a drag): `f = clamp((x + Wd / 2 - left) / max(1, right - left), 0, 1)`.
7. **Hit rectangle:** width `(w + 20) * 1.12 * scale`, height `h * scale * 1.15 + 2`, centred in the box, from its top edge;
   converted to device px with `floor` for the left and top edge and `ceil` for the right and bottom edge. `w + 20` covers both
   ears. While a move runs it is the union of the rectangles of the old and the new shape; at rest the current one.
8. **Screen menu labels** (OVL-005): two or more screens, ordered by `x`, then `y`: two give "Left screen", "Right screen";
   three give "Left screen", "Middle screen", "Right screen"; four and more give "Screen 1" … "Screen n". The primary adds
   " (main display)". Exactly the entry of the chosen screen is ticked, found by index, never by key. One screen: no entries.
   The list is fixed while the menu is open; a `ScreensChanged` during an open menu is applied to the menu after it closes.

### Part 2: `Shell`, steps in time

1. **Start.** On `System(Started)`, in this order: `Create(Notch, Overlay)`; on `WindowCreated` ok, part 1 with the screens,
   `Place`, `SetHitRect`, the first picture; `Show(Notch)` unless `HideNotch` is on or a fullscreen app is in front
   (`notch-cards.md`); register the shortcut (step 10). Start-up work runs once per run; a later hide and show repeats only the
   kinds, never the start-up work (OVL-001).
2. **Window kinds** (F1, F3). Title "Holm", borderless, transparent, not resizable, no taskbar, Alt+Tab or pager entry, no tray
   icon, never activated by being shown or clicked. Windows: tool window, no activate, topmost, layered. Linux: X11 or XWayland
   only, a 32-bit visual with alpha, type dock set before the first map, then `_ABOVE`, `_STICKY`, `_SKIP_TASKBAR`,
   `_SKIP_PAGER`; no strut. Every `Show` sets the kinds again (WIN-003, LNX-003), because systems drop them on hide. Linux without
   a compositor: the backend reports `Limited("no compositor")`; Holm runs and the area beside the notch is opaque. If
   `WindowCreated` fails, `Shell` tries once more after 1 s (*proposal*); a second failure goes to `Failed`.
3. **A move, pixels and the hit area** (F4 to F7). When `motion.md` starts a move it gives the old and the new shape. `Shell`
   runs part 1 for both, S2 becomes `Moving(union)`, sends `Place` only if the box changed and `SetHitRect` with the union of the
   two hit rectangles. The first frame of the move is presented after `HitAreaSet` came back, or after 50 ms (*proposal*),
   whichever is first, so the area never lags behind a growing notch. On each `Overlay(Frame)`: if the frame's shape does not fit
   the box or the hit rectangle (overshoot), both grow for that frame with 16 px of extra width and are not shrunk until the next
   move. At rest S2 becomes `Rest` (the box keeps its size) and `SetHitRect` sends the current rectangle.
   - The painter fills a buffer the size of the larger of the two shapes of a running move plus the shadow, and shrinks it to the
     current shape at rest (architecture 5.7). Only changed rectangles are drawn and sent. The picture sent covers the whole box;
     pixels outside the buffer are fully see-through (conflict 1). On Windows place, size and picture change in one call, so a
     frame never shows a new size with an old picture; the picture also carries alpha 1 inside the hit rectangle (conflict 2). On
     X11 the window keeps its box size and only the picture changes.
   - On X11 a frame is drawn for the size the window really has, read from the last configure notice; a frame drawn for a size
     not yet applied is dropped and drawn again after the notice (F7).
   - A failed `Presented` keeps the last picture on screen; the next frame is tried normally. After 3 failures in a row
     (*proposal*) `Shell` logs once and goes to `Recreating` (step 6).
   - An empty rectangle is never sent, and a rectangle equal to the last one sent is not sent again. If `HitAreaSet` says no, the
     last confirmed one stays and is sent again at the next change.
   - No frame is drawn unless a spring moves, a visible animation runs or a view changed (architecture 3.5).
4. **Screens change** (F5, F8). On `ScreensChanged` run part 1 again; if screen, place and scaling are as before, nothing is
   sent. Otherwise, in this order: `SetHitRect` with the union of old and new place, `Place`, the new picture at the new scaling,
   then `SetHitRect` with the new rectangle. If the chosen screen or its scaling changed, the springs jump to their targets
   without motion (*proposal*: a move across displays is not described). An empty list keeps the last placement. A move in
   progress keeps its union rectangle.
5. **Choose a screen.** On `Notch::ChooseScreen(index)`: store the key by part 1 step 1 in `Monitor`, then step 4.
6. **Staying on top and surviving the system** (F2, F12, F13).
   - Windows: on `FrontWindow { covers_notch: true }`, if no Holm menu is open and the notch is not hidden, send `Raise(Notch)`.
     The backend reports `covers_notch` true only if a visible, not cloaked window of another program above the notch overlaps
     the box, looking at no more than 1000 windows. Uncovered, nothing is sent. A restarted desktop shell sends the
     taskbar-created message, which the backend turns into `ReassertKinds`.
   - Linux: Holm never raises; the window manager keeps a dock above.
   - `WindowLost`: go to `Recreating`, send `Create`, and when it is back set, in this order, the kinds, the hit area, the picture
     and the capture exclusion if a share runs. The shortcut and the click watch are not touched; they do not belong to the window.
   - `Resumed`: ask `Screens` for the list (step 4 follows) and send `ReassertKinds`.
7. **Drag** (OVL-006, F11; drag state table). Only with `Draggable` on and never while the notch is hidden for a fullscreen app.
   A press with the left button in the top 8 px of the notch enters `Pressed`. Movement of at least `4 * scaling` device px enters
   `Dragging`: opening, closing and hover growth are suspended (`notch-cards.md`, `motion.md`), a task card that shows no running
   work is put away, and `GrabEscape(true)` is sent. The grab does not take the focus. Each move computes
   `x = clamp(start_box_x + delta, left, max(left, right - Wd))` and its fraction (part 1 step 6) and sends `Place`; the hit area
   follows by step 3. With Jelly the notch leans `clamp((last_x - x) / scaling * 3, -18, 18)` px (`motion.md` draws it).
   Release, `PointerLost`, a missing button state or a fullscreen app: save the fraction to `NotchPosition`. Escape: put back
   the start fraction and save nothing. Every end sends `GrabEscape(false)`. A press and release without the movement is a click
   (`notch-cards.md`). *Settings > Reset* stores null and runs step 4 at once.
8. **Keyboard** (OVL-033, F16; keyboard state table). The notch takes the keyboard only for a text field.
   `Notch::FieldFocused { by_user: false }` (a tool page focusing its own field) gives `Offered` only when the page was opened
   by a click on Holm, and sends `TakeKeyboard`; otherwise the field shows without a caret. `by_user: true` or the first
   `Notch::Typed` sends `TakeKeyboard` and enters `Asked`; `KeyboardGranted` ok gives `Held`. While `Held { typed: true }` the
   notch stays open when the pointer leaves. Typing ends on Escape (the notch closes, the text is kept and notes are saved at
   once), on `KeyboardGone` (the notch closes if the pointer is outside; nothing is given back), on `Notch::FieldLeft`, and
   whenever the notch closes. On every end except `KeyboardGone` send `GiveKeyboard(Notch)`.
   - Windows: the backend lifts no-activate, brings the window to the front, puts the style back. Windows allows this only
     right after a click on Holm; a refused request is the rule, not an error. `GiveKeyboard` only restores no-activate.
   - Linux: the backend remembers the focused window, asks with `_NET_ACTIVE_WINDOW` as source 2 (pager) and sets the focus.
     `GiveKeyboard` returns the keyboard to the remembered window only if the notch still has it.
9. **Click watch** (OVL-016, F14, F15). "Something closable is open" means the open notch, a peek or message, the volume view,
   a task card whose auto-hide runs, or the shown notch with `HideNotch` on; `notch-cards.md` owns that list and gives one
   boolean. When it turns true, `WatchClicks(true)` and `Armed`; when false, `WatchClicks(false)` and `Off`: no hook, listener or
   timer remains. The backend reports each left or right press as an event (also with swapped buttons), never the middle button
   or a wheel step, and drops presses on any Holm window (notch, menus, Holm window, stream and picker windows) by comparing the
   window under the pointer with Holm's own list. If the position or the window below cannot be read, it reports nothing. On
   `PointerPressed` from the watch, in this order: drop it if older than `ignore_before`; ignore it if `in_holm`, if a Holm menu
   is open, or if the pointer is over the notch; otherwise tell `notch-cards.md` "click outside", which decides what closes (a
   card waiting for a decision and a pinned large clock stay).
10. **Shortcut** (OVL-038, F17, F18; shortcut state table). It is wanted if `HotKey` is on or `HideNotch` is on. At start and
    when this changes, send `RegisterHotKey` or `UnregisterHotKey`. Answer `Taken`: Holm runs on; the first time in this run the
    user is told: with `HideNotch` on, the 8 s peek of OVL-040 and the notch stays visible (`notch-cards.md`); otherwise the 6 s
    peek of conflict 3. On `HotKeyPressed`: nothing while a fullscreen app, the phone view or the colour picker shows; otherwise
    toggle the notch (`notch-cards.md` owns what opens and how it stays).
11. **Change the shortcut** (OVL-039). `StartRecording`: `UnregisterHotKey` first, state `Recording`, the dialog shows its texts
    and "Now: {0}". Each `KeyRecorded(keys)` runs part 3: refused gives the red hint "Add Ctrl, Alt or Win (or use an F-key)" and
    the dialog waits; the same combination ends recording and registers it again with no change; a new one sends
    `RegisterHotKey(new)`. `Registered`: store `HotKeyCombo` in its written form, close the dialog, peek "Shortcut: {0}" /
    "Opens and closes the notch from anywhere" for 4 s unless the notch is hidden by choice. `Taken`: register the old one again,
    keep the setting, peek "{0} is taken by another app" / "The shortcut stays {0}" for 6 s. Escape or `CancelRecording`:
    register the old one again if wanted. If the old one also comes back `Taken` (another program took it while the dialog was
    open), the state is `Taken` and step 10 applies; the stored text is unchanged.
12. **Capture** (window side of CAL-004 and WIN-028, F19). `streams-and-calls.md` decides when a share starts and ends. At
    start `Shell` sends `ExcludeFromCapture(id, true)` for the notch, the sharing badge and the Holm window, and for each such
    window shown while the share runs, before its first picture. All `Excluded`: nothing more. Any `Refused`, a Windows older than
    10 version 2004, or Linux (no exclusion; nothing is asked): every one of these windows is painted black in every frame, and
    `Shell` hands the stream one rectangle per window: its bounds, and for the notch the box of the visible shape plus a rim of
    8 device-independent px. A window shown again or recreated during a share asks again. At the end of the share:
    `ExcludeFromCapture(id, false)` for all, every window `Open`. Whether all other Holm windows are left out too is decided with
    CAL-004.
13. **End** (F20). On `Ending`: `UnregisterHotKey`, `WatchClicks(false)`, `GrabEscape(false)` if a drag runs (the drag is not
    saved), `GiveKeyboard` if held, then the program destroys the windows. A crash frees hot keys, hooks, grabs and windows with
    the process.

### Part 3: `HotKeyCombo`

Reading stored text: split at `+`, trim, ignore case and order. Aliases: `control` = Ctrl; `super`, `meta`, `cmd` = Win. Keys:
A-Z, 0-9, F1-F12, Space. Exactly one key. At least one of Ctrl, Alt, Win, except for an F key; Shift alone is not enough.
Anything else (`H`, `Shift+H`, `Ctrl+Escape`, `Ctrl+F13`, `Ctrl+Alt`) reads as Ctrl+H and the stored text is not rewritten
(`storage.md`, values made safe on use). Written form: Ctrl, Alt, Shift, Win in this order, then the key, joined with `+`. The
recorder applies the same rule to the pressed keys.

### Window state table

Events: St = `Started`, Ok / Fail = `WindowCreated`, Sc = `ScreensChanged`, Lo = `WindowLost`, Re = `Resumed`, Fs+ / Fs- =
fullscreen app comes / goes, Hb = `HideNotch` on and notch closed, Op = notch opened while hidden by choice (shortcut), En =
`Ending`.

| State | St | Ok | Fail | Sc | Lo | Re | Fs+ | Fs- | Hb | Op | En |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Absent` | `Create`; `Creating` | ignored | ignored | stored | ignored | ignored | remembered | remembered | remembered | ignored | nothing |
| `Creating` | ignored | place, hit area, picture; `Shown` or the remembered hidden state | first: retry in 1 s; second: `Failed` | stored, used when created | ignored | ignored | remembered | remembered | remembered | ignored | `Absent` |
| `Shown` | ignored | ignored | ignored | step 4 | `Recreating` | list asked, kinds again | `Hide`; a drag ends and saves; `HiddenFullscreen` | nothing | `Hide` after the fade of OVL-040; `HiddenByChoice` | stays | step 13; `Absent` |
| `HiddenFullscreen` | ignored | ignored | ignored | step 4, shown at show | `Recreating` | list asked | stays | `Show`; `Shown`, or `HiddenByChoice` if `HideNotch` | stays; `HiddenByChoice` once fullscreen goes | ignored (OVL-038) | step 13; `Absent` |
| `HiddenByChoice` | ignored | ignored | ignored | step 4, shown at show | `Recreating` | list asked | `HiddenFullscreen` | stays | stays | `Show` with the fade of OVL-040; `Shown` | step 13; `Absent` |
| `Recreating` | ignored | as `Creating`, then capture again if a share runs | as `Creating` | stored | ignored | stored | remembered | remembered | remembered | remembered | `Absent` |
| `Failed` | ignored | ignored | ignored | ignored | ignored | ignored | ignored | ignored | ignored | ignored | `Absent` |

### Drag state table

Events: P = left press in the top 8 px (`Draggable` on), M = move of `4 * scaling` px or more, m = smaller move, R = release,
E = Escape, L = pointer lost or button state missing, F = fullscreen app, X = notch closes, S = screens change, Z = reset.

| State | P | M | m | R | E | L | F | X | S | Z |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Idle` | `Pressed` | nothing | nothing | nothing | to the keyboard table | nothing | nothing | nothing | re-place | `NotchPosition` null; step 4 |
| `Pressed` | stays | `Dragging`; card put away; `GrabEscape(true)` | stays | click; `Idle` | `Idle`, nothing saved | `Idle` | `Idle` | `Idle` | re-place; stays | ignored |
| `Dragging` | stays | move | move | save; `GrabEscape(false)`; `Idle` | start fraction back; `GrabEscape(false)`; `Idle` | save; `GrabEscape(false)`; `Idle` | save; `GrabEscape(false)`; `Idle` | not possible: closing is suspended | re-place with the current fraction; stays | ignored |

### Keyboard state table

| State | Page focuses its field | Field clicked or typed | `KeyboardGranted` ok | `KeyboardGranted` no | Pointer leaves | Escape | `KeyboardGone` | Notch closes | Drag starts |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Free` | after a click on Holm: `TakeKeyboard`; `Offered`; else field without caret | `TakeKeyboard`; `Asked` | ignored | ignored | nothing | closes the notch if open | nothing | nothing | nothing (the grab is separate) |
| `Offered` | stays | `Asked` (already taken: `Held`) | stays | `Free`; one `Log` line | notch closes by OVL-014 | closes; `GiveKeyboard`; `Free` | `Free`; close if pointer gone | `GiveKeyboard`; `Free` | `GiveKeyboard`; `Free` |
| `Asked` | stays | stays | `Held { typed }` | `Free`; field without caret; one `Log` line | as `Held` once granted, else notch closes | closes; `GiveKeyboard`; `Free` | `Free` | `GiveKeyboard`; `Free` | `GiveKeyboard`; `Free` |
| `Held` | stays | `typed = true` | ignored | ignored | `typed`: notch stays open; else notch closes | closes, text kept, notes saved; `GiveKeyboard`; `Free` | `Free`; close if pointer gone | ends typing, notes saved; `GiveKeyboard`; `Free` | `GiveKeyboard`; `Free` (*proposal*) |

### Click watch state table

| State | Closable opens | Last closable goes | Press elsewhere | Press on Holm, menu open or over the notch | `Ending` |
| --- | --- | --- | --- | --- | --- |
| `Off` | `WatchClicks(true)`; `Armed { ignore_before: now }` | nothing | not reported | not reported | nothing |
| `Armed` | stays | `WatchClicks(false)`; `Off` | older than `ignore_before`: dropped; else "click outside" to `notch-cards.md` | ignored | `WatchClicks(false)`; `Off` |

### Shortcut state table

"Wanted" is `HotKey` on or `HideNotch` on.

| State | Wanted turns on | Wanted turns off | `Registered` | `Taken` | `HotKeyPressed` | `StartRecording` | `KeyRecorded` valid | `KeyRecorded` refused | `CancelRecording` or Escape |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Off` | `RegisterHotKey`; `Asking` | nothing | ignored | ignored | ignored | `Recording { previous: none }` | ignored | ignored | ignored |
| `Asking` | nothing | `UnregisterHotKey`; `Off` | `Registered` | `Taken`; tell once (step 10) | ignored | `UnregisterHotKey`; `Recording` | ignored | ignored | ignored |
| `Registered` | nothing | `UnregisterHotKey`; `Off` | ignored | ignored | toggle (step 10) | `UnregisterHotKey`; `Recording` | ignored | ignored | ignored |
| `Taken` | `RegisterHotKey` again; `Asking` | `Off` | `Registered` | stays; not told again | ignored | `Recording` | ignored | ignored | ignored |
| `Recording` | stays | stays; on leaving `Off` | ignored | ignored | ignored (keys go to the dialog) | stays | same as previous: register it; new: `RegisterHotKey(new)`; `Asking`, with the peeks of step 11 | red hint; stays | register previous if wanted; `Asking` or `Off` |

### Capture state table (per window)

| State | Share starts or window shown during a share | `Excluded` | `Refused` | Share ends |
| --- | --- | --- | --- | --- |
| `Open` | Linux: `Refused` without asking; else `ExcludeFromCapture(true)`; `Asked` | ignored | ignored | nothing |
| `Asked` | stays | `Excluded` | `Refused`; all windows black (step 12) | `ExcludeFromCapture(false)`; `Open` |
| `Excluded` | ask again; `Asked` | stays | `Refused`; all black | `ExcludeFromCapture(false)`; `Open` |
| `Refused` | stays | ignored | stays | `Open` (Windows: `ExcludeFromCapture(false)`) |

## When something goes wrong

No step here shows an error code: none of these failures lose data, and the codes of SET-023 belong to transfers, streams and
calls. Each failure writes one `Log` line with its `ErrorCode` and a number, at most once per run and kind (*proposal*). A failed
backend call never ends the app (architecture 9.4); a panic in a backend worker is caught at its edge and reported as
`WorkerDied` (`events-and-effects.md`).

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| 2 | The window cannot be made (no X server, no `libX11`) | after the retry, the start failure message of `first-start.md` (OVL-041: never silence); `error.log` code `OverlayCreate` | settings untouched | at the next start |
| 2 | No compositor on X11 | opaque area around the notch, as in 2.10.1 | everything | never; capability `Limited` |
| 2, 6 | A window manager drops the kinds | the notch may sink below others on Linux | — | at the next show or `Resumed` |
| 3 | Hit area refused | the last area stays; a click beside a grown notch may pass for one move | last confirmed area | at the next change |
| 3 | No Shape extension on X11 | the whole box takes the mouse | — | never; capability `Limited` |
| 3 | Present fails | the last picture stays | the shape state | next frame; after 3 in a row the window is made again |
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
| 10 | Shortcut taken | one peek per run (step 10) | `HotKeyCombo` unchanged | at the next start or setting change |
| 10 | Linux: one lock state refused | all four grabs are released, then `Taken` | Holm runs on | as above |
| 11 | New shortcut taken | 6 s peek; old one active | old text | when the user chooses again |
| 12 | Exclusion refused | the shared picture shows black areas | the share runs | at the next show of that window or the next share |
| 13 | Ending takes longer than 10 s | nothing; the process is ended (OVL-052) | files | never |

## Limits

| What | Value | Source |
| --- | --- | --- |
| Base box width | 560 device-independent px | OVL-002 |
| Ear | 10 px, 0 in the slim shape | OVL-002 |
| Hit rectangle | `(w + 20) * 1.12 * scale` by `h * scale * 1.15 + 2`, floor and ceil | OVL-003, WIN-004, LNX-004 |
| Alpha inside the hit rectangle | 1 of 255 (Windows) | conflict 2, *proposal* |
| Wait for the hit area before a move | 50 ms | *proposal* |
| Usable display width | `max(3, floor(width / scaling))` | OVL-004 |
| Scale fit margin | 2 px | OVL-004 |
| Settings scales | 0.7 to 1.5 | `storage.md` |
| Overshoot reserve | 16 px extra width when the box grows | *proposal*, kept from 2.10.1 |
| Drag grip, threshold | top 8 px; 4 px times scaling | OVL-006 |
| Jelly lean | at most 18 px, 3 times the movement | OVL-006 |
| Raise check (Windows) | every 1.5 s, tolerance 0.15 s, plus each front-window event; at most 1000 windows | OVL-001, WIN-005, `events-and-effects.md` |
| Click watch | one event per press; poll fallback 35 ms only while armed and the hook failed (Windows) | OVL-016, WIN-012 |
| Window creation retry | once, after 1 s | *proposal* |
| Present failures before recreating | 3 in a row | *proposal* |
| Shortcut peeks | 4 s success, 6 s taken, 8 s taken while hidden | OVL-039, OVL-040 |
| Linux grabs per shortcut | 4 (Caps Lock and Num Lock states) | LNX-008 |
| Black rim around the notch | 8 device-independent px | CAL-004, WIN-028 |
| Notch buffer | the larger of the two shapes of a running move plus shadow; shrunk at rest | architecture 5.7 |
| Wake-ups at rest from this document | Linux none; Windows only the 1.5 s check that `notch-cards.md` already counts | architecture 3.5 |
| Screens | no limit of our own; menu labels change form at 4 | OVL-005 |

## Windows and Linux

| Topic | Windows | Linux (X11, XWayland) |
| --- | --- | --- |
| Window | layered tool window, no activate, topmost; kinds again after each show | 32-bit visual, dock type, `_ABOVE`, `_STICKY`, `_SKIP_TASKBAR`, `_SKIP_PAGER` again after each show |
| Presenter | one call sets place, size and picture with alpha | shared-memory picture into the fixed-size window; drawn for the size of the last configure notice |
| Hit area | window region plus alpha 1 inside it (conflict 2) | input shape; required, because a 32-bit window is hit everywhere |
| Staying on top | raise only when covered | the window manager; no raise |
| Desktop restart | taskbar-created message gives `ReassertKinds` | window manager restart gives `WindowLost` or kinds again at the next show |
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
| OVL-003 area before the move | core: no frame presented before `HitAreaSet` or 50 ms; refused area keeps the last one | no |
| OVL-004 400 px display | `Placement` with width 400: box and shape inside the display | no |
| OVL-004 `NotchPosition` NaN, -1, 2 | `Placement`: centre, 0, 1 | no |
| OVL-005 unplug and replug | core: `ScreensChanged` without B places on the primary, with B again on B; `Monitor` never written | no |
| OVL-005 same names | `Placement` and menu: the chosen one is ticked alone; `X,Y` stored and found after restart | no |
| OVL-006 drag survives restart | core: drag to the right end, release, `Setting::Set(NotchPosition, 1.0)`; restart places at the right end | no |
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
| OVL-038 blocked while picking colour, fullscreen, phone view | core | no |
| OVL-039 `"shift+control+k"` | `HotKeyCombo` reads `Ctrl+Shift+K`; unreadable texts give `Ctrl+H` | no |
| OVL-039 only K | recorder refuses, state stays `Recording`, hint shown | no |
| Window lost | core: `WindowLost` gives `Create`, then kinds and hit area before the first picture | core; a desktop shell restart by hand on Windows |
| Capture black areas | core: a `Refused` gives all windows black with the 8 px rim; real: viewer never sees an open chat | Windows for exclusion |
| Linux without compositor | Holm starts, `Limited` reported | Xvfb without compositor in CI |
| No timers at rest | scheduler count with the notch closed: Linux none, Windows only `FrontWindow` | no |
| Every cell of the five state tables | one core test per cell, generated from the table | no |

## Not in this document

- Shape, springs, frame timing and Jelly: `motion.md`. Which view shows, what closes, fullscreen hiding (OVL-011), the hidden
  notch (OVL-040) and the front window check: `notch-cards.md`. The pixels themselves: `holm-ui` through `widgets-and-text.md`
  and `look.md`.
- System calls in detail: `platform-windows.md` (WIN-002 to WIN-013, WIN-028), `platform-linux.md` (LNX-003 to LNX-010).
  Settings storage and value repair: `storage.md`.
- One running Holm, the start failure text and waking the running copy (OVL-041, OVL-042): `first-start.md`. The shortcut
  dialog's place in the Holm window (HUB-013): `hub.md`. Screen sharing and painting black: `streams-and-calls.md`.
- `HOLM_DEV_TOP` (development builds only, moves the box down) belongs to `storage.md` with the other environment values.
- Why this merge: three drafts were compared. The structure of the "fewest parts" draft is the base (four parts, one pure
  placement function). From the "failure cases" draft come the list F1 to F20, the window recreation after `WindowLost`, the
  wait for the hit area before a move, the X11 configure rule, alpha 1 for the rim, the 35 ms poll fallback, the time stamp
  that keeps the opening press from closing, and the ending step. From the "data and states" draft come the window life with
  its two hidden states, the frame box that is not shrunk at rest, the keyboard state `Offered`, and the capture state per
  window. Disagreements were settled by the chapters: the box is not shrunk because OVL-001 and OVL-046 say so (conflict 1);
  Escape during a drag is a grab of Escape alone, not taking the keyboard, because OVL-001 forbids taking it outside a text
  field; capture failure paints all windows black with an 8 px rim because WIN-028 and CAL-004 say so; same-named displays
  store `X,Y` because OVL-005 asks them to stay apart and the stored form stays one 2.10.1 can read (conflict 4); the taken
  shortcut at start uses an existing text, not a new one (conflict 3).
- Left open: conflicts 1 to 6; the Wayland shortcut portal (LNX-008, decided elsewhere); the numbers marked *proposal*;
  whether alpha 1 is invisible on every design (prototype); OVL-045 waits for the measurement of the new program; a move
  between displays (step 4 jumps).
