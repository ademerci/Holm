# Overlay shell, motion, home layout, start page, hotkey, single instance (OVL)

Holm is a "notch" that hangs from the top edge of one display. Closed, it shows the most important thing going on: music, a call, a timer, unread messages, or the clock. Resting the mouse on it, clicking it or pressing a shortcut opens it into a panel with a tool bar, the player or clock, live rows, a shelf and a status line. This chapter covers the notch itself: its shape and motion, which view wins, how it opens and closes, where it sits, the layout of the open panel, the shortcut, starting only once, languages, the log and the visual self-test. What is inside a view belongs to other chapters; here it appears only as a state, a size, a priority and a duration. Units are device-independent pixels unless "device px" is said. "Inference" marks a conclusion from reading code that nobody has observed running.

Features: 54 (5 from the delta or the second pass). Owner decisions: 27.

## Features

### OVL-001 Overlay window
- **Behaviour:** One borderless, transparent, topmost window titled "Holm", not in the taskbar, not resizable, never activated by showing or clicking. The window stays larger than the notch; the notch is a clipped shape inside it, and the window is not resized on every animation frame. Room for both the old and the new shape is reserved before a move, and the window is not shrunk at the end of a move. There is no tray icon.
- **Edge cases:** Start-up work runs once, also if the window is hidden and shown again. If the motion overshoots past the reserved room, the window grows for that frame. The keyboard is taken only while a text field is used (OVL-033).
- **Platform:** both. Windows: tool window that never activates, topmost; raised again only if another app's visible window overlaps it. Linux: X11 or XWayland only, a dock window, above, on all workspaces, not in taskbar or pager; not raised again by Holm. Mechanics: WIN-002…013, LNX-003…010.
- **Acceptance:** Given another app has the focus, when Holm starts or the notch is clicked outside a text field, then that app keeps the focus. Given a normal window is raised over the notch (Windows), when at most 1.5 s pass, then the notch is on top again, unless its menu is open.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-001`; no old unit test

### OVL-002 The notch shape
- **Behaviour:** A flat top edge with concave "ears" that flare into the screen edge, straight sides, and rounded bottom corners. With `w` rounded up to an even number of device px, `r = clamp(radius, 0, min(h, w/2))`, `e = clamp(ear, 0, min(10, h - r))`, `L = (560 - w)/2`, `R = L + w`: start `(L-e, 0)`, line to `(R+e, 0)`, counter-clockwise arc radius `e` to `(R, e)`, line to `(R, h-r)`, clockwise arc radius `r` to `(R-r, h)`, line to `(L+r, h)`, clockwise arc radius `r` to `(L, h-r)`, line to `(L, e)`, counter-clockwise arc radius `e` to `(L-e, 0)`. Ears are 10 px, 0 in the slim shape.
- **Edge cases:** The content is clipped to its own rounded rectangle, not to the ears. The even-device-px rounding keeps the centred notch from jittering by half a pixel. An unchanged shape is not rebuilt.
- **Platform:** both, identical
- **Acceptance:** Given the idle notch at rest at scale 1, when it is drawn, then it is 150 px wide between its straight sides, 170 px at the very top, 30 px high, with 15 px bottom corners.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-002`

### OVL-003 Click-through outside the notch
- **Behaviour:** Only a rectangle around the notch takes the mouse; clicks elsewhere in the window reach what is below. Rectangle: width `(w + 20) * 1.12 * scale`, height `h * scale * 1.15 + 2`, centred, from the top edge, converted to device px with floor/ceil. While moving it covers both the old and the new shape; at rest it shrinks to the current one.
- **Edge cases:** The margin is larger than the drawn shape, so a thin transparent rim around the notch also takes clicks.
- **Platform:** both. On Windows the region also clips drawing, so a region that is too small cuts the picture; on X11 it only affects input.
- **Acceptance:** Given the closed idle notch at scale 1, when the user clicks 120 px left of its centre at the top of the screen, then the window below receives the click.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-003`

### OVL-004 Placement and DPI
- **Behaviour:** The notch sits at the very top of the chosen display's full area (not the work area), centred by default. A stored fraction 0..1 (`NotchPosition`, default null = 0.5) is the place of the notch's centre across the whole display width, clamped so that the window stays on the display. If the shape is wider than the display, its scale is reduced: `min(scale, max(1, available - 2) / shapeWidth)`. It fits itself again when displays or their scaling change.
- **Edge cases:** A fraction that is not a finite number counts as 0.5; one out of range is clamped. The window never leaves the display. The usable display width is `max(3, floor(width in device px / scaling))`.
- **Platform:** both
- **Acceptance:** Given a 400 px wide display, when the notch opens, then all of it is inside the display. Given `NotchPosition` is not a number, when Holm starts, then the notch is centred.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-004`; `NotchPlacementTests` (4)

### OVL-005 Choosing the display
- **Behaviour:** With two or more displays, the right-click menu lists them left to right: "Left/Right screen", "Left/Middle/Right screen", or "Screen n" from four up; the primary has " (main display)". Choosing one stores it in `Monitor` (default null = primary) and moves the notch at once. Two displays with the same name stay distinguishable, and only the chosen one is ticked.
- **Edge cases:** The stored value is the display name, or `X,Y` of its position if it has none; compared ignoring case. Old stored values stay readable. If the stored display is missing, the primary is used, then the first; the setting is kept, so the notch returns when the display does. How nameless displays behave when their arrangement changes is unknown (the value is then their position).
- **Platform:** both
- **Acceptance:** Given the notch is on display B, when B is unplugged, then the notch appears on the primary display; when B is plugged in again, then it returns to B. Given two displays of the same name, when the right one is chosen, then the notch moves there and only that entry is ticked.
- **Old behaviour:** Displays with the same name could not be told apart, and both appeared ticked (inference from the stored value).
- **Status:** keep, fix (displays with the same name)
- **Source:** `analysis/overlay.md OVL-005`

### OVL-006 Dragging along the top edge
- **Behaviour:** With `Draggable` on (default off), pressing the left button in the top 8 px of the notch and moving at least 4 px (times scaling) drags it sideways on its display. Released, the fraction is saved. Escape always cancels and puts it back. Settings has a reset that stores null.
- **Edge cases:** While held, opening, closing and hover growth are suspended. Losing the mouse, a missing button state or a fullscreen app ends the drag and saves. A press without movement still counts as a click. Starting a drag puts away a task card that shows no running work. The notch cannot be dragged while it is hidden for a fullscreen app. With Jelly the notch leans up to 18 px against the movement.
- **Platform:** both
- **Acceptance:** Given `Draggable` on, when the user drags the notch by its top edge to the right end and releases, then it stays there after a restart. Given a drag in progress, when Escape is pressed, then the old position is back and nothing is saved.
- **Old behaviour:** Escape may never have reached the notch during a drag, because the notch normally does not hold the keyboard (inference, never observed).
- **Status:** keep, fix (Escape must work during a drag)
- **Source:** `analysis/overlay.md OVL-006`

### OVL-007 Which view wins
- **Behaviour:** Exactly one state shows. The first match wins:
  1. Expanded: the notch is open.
  2. Share: files are dragged over it, or a send target is being picked.
  3. Task: a card with buttons or progress.
  4. Phone: the QR link for a phone is open.
  5. Volume: within 1.6 s of a volume change.
  6. Message or Peek: one shared slot; the newest replaces the other.
  7. Dictation: the dictation app is listening.
  8. Call: an app is in a call.
  9. Download: one is running, and either nothing plays or it started less than 4 s ago.
  10. Media: something is playing (not paused).
  11. Timer: a timer runs or is paused.
  12. Focumon: a focus or break session is live and fresh.
  13. Badge: unread messages with `ClosedNotchMessages` on (default true), or an available update.
  14. Idle.
- **Edge cases:** While music plays, a running timer takes the equalizer's place inside Media; a Focumon chip and the message badges also sit inside Media. Paused music does not hold the Media state. `ClosedNotchMessages` off does not hide the update badge. A volume change while open shows inside the open notch only if the status line's slider is not visible.
- **Platform:** both. A capability the system lacks never raises its state.
- **Acceptance:** Given music plays and a timer runs, when nothing else happens, then the compact player shows the remaining time instead of the equalizer. Given a call is on, when music plays, then the call shows. Given a call is on, when a message arrives, then the message shows for 5 s and then the call returns.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-007`; no old unit test, worth adding

### OVL-008 Size of each state
- **Behaviour:** Width x height and corner radius, before the scale and the additions of OVL-028:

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

- **Edge cases:** Content heights are rounded up. Content is measured at the width it is drawn with. The open notch must be laid out before measuring, or a page that just changed returns its old height.
- **Platform:** both
- **Acceptance:** Given the classic layout and one unread message, when nothing else is going on, then the notch is 170 x 30. Given a share view whose targets wrap at 400 px, when it opens, then no target is cut off.
- **Old behaviour:** The share view was measured with 520 px available but drawn 400 wide; the visible effect is unknown.
- **Status:** keep, fix (measure the share view at its drawn width)
- **Source:** `analysis/overlay.md OVL-008`

### OVL-009 Slim when idle
- **Behaviour:** `MiniIdle` (default off) turns the idle notch into a 96 x 6 bar. It grows back for any other state and while the microphone or camera dot is due.
- **Edge cases:** AI rings and the Verity character are left out of the slim shape.
- **Platform:** both
- **Acceptance:** Given `MiniIdle` on and nothing going on, when an app starts using the microphone, then the notch grows to its normal size and shows the dot.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-009`

### OVL-010 Slim over maximized browsers
- **Behaviour:** `HideOverBrowsers` (default off): while a maximized browser is the front window on the notch's display, Idle, Badge, Media, Timer and Focumon all become the slim bar, so browser tabs can be clicked. Calls, dictation, downloads, pop-outs and the open notch keep their size, and so does everything while a sensor dot shows.
- **Edge cases:** Browsers are recognised by the whole program name, in any case: chrome, msedge, firefox, brave, opera, opera_gx, vivaldi, librewolf, waterfox, floorp, zen, thorium, chromium, arc, iexplore. "chromedriver" is not a browser. Some systems report a longer program name; these count as the browser they stand for: "Google Chrome", "google-chrome", "chromium-browse", "firefox-bin", "Microsoft Edge", "microsoft-edge", "Brave Browser", "brave-browser", "Opera", "Vivaldi", "Arc", "Zen Browser", "Safari". Window titles are not looked at.
- **Platform:** both. Linux: "maximized" is the window state or covering at least 98 % x 85 % of the display; program names are cut at 15 characters by the system.
- **Acceptance:** Given the setting on and music playing, when a browser is maximized on that display, then the notch is the 96 x 6 bar; when another app comes to the front, then the player is back.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-010`, P2C-019, P2X (list of names); `BrowsersTests` (3)

### OVL-011 Hidden for fullscreen apps
- **Behaviour:** When a fullscreen app is in front on the notch's display, the notch closes without animation and is hidden; it comes back when that ends, also when the user switches away from the fullscreen app. It then shows its closed form, never a page that was open before. No setting. Checked every 1.5 s and at once on a change of the front window where the system reports it.
- **Edge cases:** Entering fullscreen ends a position drag and clears an active peek. A task card is not cleared and shows again afterwards. A notch hidden by choice stays hidden after fullscreen. The same check marks messages of the app in front as read (NTF-005).
- **Platform:** both. Windows: the system's own fullscreen/presentation state plus a window that covers the display and is not the desktop shell; reported at once. Linux: the window's fullscreen state or a window covering the display; in 2.10.1 only every 1.5 s, reacting at once is decided with LNX-007. Under Wayland, native fullscreen windows are not seen (inference, LNX-007).
- **Acceptance:** Given a fullscreen video on display A and the notch on display A, then the notch is not visible; given the notch is on display B, then it stays visible. Given the calculator is open, when a fullscreen app comes and goes and the notch is opened again, then home shows.
- **Old behaviour:** The open tool and the large clock with its pin were left behind and showed again on the next opening.
- **Status:** keep, fix (closing rule, OVL-050)
- **Source:** `analysis/overlay.md OVL-011`

### OVL-012 Opening by hover
- **Behaviour:** The pointer entering the notch makes it grow slightly (+8 wide, +2 high, +1 radius, x1.03) and opens it 140 ms later if the pointer is still over it.
- **Edge cases:** No opening while a task card, the share view, the phone view or the colour picker shows, during a position drag, or with the notch hidden by choice. Under a task card, share view, phone view or picker there is no hover growth either. If the pointer leaves before the 140 ms are over, the notch shrinks back. If the pointer was over an AI ring, the notch opens on the AI page.
- **Platform:** both
- **Acceptance:** Given the closed notch, when the pointer crosses it in under 140 ms, then it does not open. Given a task card is showing, when the pointer rests on it, then the notch stays a card.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-012`

### OVL-013 Opening by click
- **Behaviour:** A left click on the closed notch opens it at once.
- **Edge cases:** Not on a task card, share view, phone view or during colour picking. A click also lifts the "stay closed" rule of OVL-015.
- **Platform:** both
- **Acceptance:** Given the closed notch, when it is clicked, then it opens without the 140 ms delay.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-013`

### OVL-014 Closing when the pointer leaves
- **Behaviour:** 300 ms after the pointer leaves, the open notch closes (OVL-050) and next time opens on home.
- **Edge cases:** It waits and retries every 300 ms while a menu is open, while the user has typed into or clicked a field (OVL-033), or while the volume or mixer slider is dragged. A pinned large clock never closes this way. For 250 ms after a row was removed from the list under the pointer, a false "pointer left" is ignored. A notch hidden by choice and opened by shortcut does not close by leaving.
- **Platform:** both
- **Acceptance:** Given the open notch with the calculator open, when the pointer leaves for 300 ms, then it closes; when it is opened again, then home shows. Given the volume slider is being dragged outside the notch, then the notch stays open until release.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-014`

### OVL-015 Stays closed after opening a window from inside
- **Behaviour:** When Chats, Settings or a web search opens another window from the notch, the notch closes and does not reopen under the resting pointer until it moved more than 3 px or clicked.
- **Edge cases:** Other clicks that close the notch (AI app, Focumon, a message, a shelf item, an update) do not set this rule. Needed because X11 reports a new pointer-enter when the focus changes or the shrinking edge passes the pointer.
- **Platform:** both; the false enter is an X11 effect
- **Acceptance:** Given the pointer rests on the Chats button, when it is clicked, then the notch closes and stays closed while the pointer does not move.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-015`

### OVL-016 Click-away
- **Behaviour:** A click outside Holm closes the open notch, a peek or message, the volume view, and a task card whose auto-hide is running. Cards that wait for a decision stay. A click in any window of Holm (settings, chats, stream, picker) is not a click outside, and turning the wheel is not a click.
- **Edge cases:** Nothing happens while a Holm menu is open or when the pointer is over the notch. A pinned large clock stays. Clicks are watched only while something closable is open.
- **Platform:** both. Windows: button presses reported by a mouse hook; checked every 35 ms only if the hook cannot be installed. Linux: button presses reported by X11.
- **Acceptance:** Given the open notch, when the user clicks the desktop, then it closes. Given an incoming file card waiting for Accept, when the user clicks elsewhere, then the card stays. Given the open notch on Linux, when the wheel is turned over another window, then it stays open.
- **Old behaviour:** On Linux a wheel turn, and a click in a stream or picker window, closed the notch. On Windows clicks shorter than 35 ms could be missed.
- **Status:** keep, fix (Linux wheel and Holm's other windows; very short clicks on Windows)
- **Source:** `analysis/overlay.md OVL-016`; mechanics LNX-010, WIN chapter

### OVL-017 Spring motion of the shape
- **Behaviour:** Six springs move width, height, bottom radius, ear, scale and drag lean. Each is an exact damped oscillator given as (response in seconds / damping ratio), with `omega = 2*pi/response`; a new target keeps the current value and speed. Defaults are .36 / .64; response is at least .05, damping at most 1.5. "Grow" is chosen when the new area times scale squared exceeds the current one.

| Property | Grow | Shrink | To slim |
| --- | --- | --- | --- |
| width | .34 / .63 | .30 / .73 | .30 / .78 |
| height | .38 / .60 | .33 / .75 | .27 / 1.0 |
| radius | .36 / .64 | .30 / .75 | .30 / 1.0 |
| ear | .34 / .68 | .28 / .85 | .28 / 1.0 |
| scale | .36 / .63 | .30 / .74 | .30 / .82 |

  "To slim" applies when the notch shrinks into the slim bar. Hover growth: width .28/.62, height .30/.62, radius .28/.65, scale .28/.62. An open notch that only changes its height uses damping 1.0 (no overshoot). Drag lean: .18/.65.
- **Edge cases:** Step time is clamped to 1..50 ms, so a stall does not make it jump. At rest means within tolerance of value and speed: width and height .25 / 3.0, radius .15 / 2.0, ear .1 / 1.5, scale .0008 / .015, lean .08 / .5. Reporting the same shape again does not restart the motion. Height while moving is at least 12 px, 1 px in the slim shape.
- **Platform:** both. A finer system timer on Windows is not built unless a measurement shows a need (WIN-007, rule R9).
- **Acceptance:** Given the closed notch, when it opens, then its width first exceeds the target and settles on it exactly. Given it is opening, when it is closed half way, then the motion reverses without a jump.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-017` (`AGENTS.md` says five springs, the code has six)

### OVL-018 View transitions
- **Behaviour:** The old view fades out while the new one pops in. Show: opacity 180 ms (open view 220), quadratic ease-out, after 95 ms (open 35; 0 when reversing); scale .84 to 1 (open .91) in 420 ms after the same 95 ms (open 480 ms, no delay) with the Bouncy curve. Hide: opacity 100 ms (open 110) and scale to .9 (open .95) in 150 ms (open 190), both quadratic ease-in. Reversing starts from the opacity and scale reached. The open view grows from its top centre, small ones from the middle. On opening, up to 8 rows unfold: each starts `min(8+5i, 34)` px higher, 480 ms Bouncy, delay `min(i,6)*14` ms; the parts of the bar, of a tool page and of the status line unfold in the same way. Switching a tool page: opacity .15 to 1 in 180 ms, slide 12 to 0 px in 340 ms (Bouncy); the change between home and the large clock looks the same. A pressed icon pulses .90 to 1 in 280 ms (Snappy). Curves: a unit-time damped spring from 0 to 1, Bouncy damping .64, Snappy .58, Smooth 1; `omega = 9.23` for damping 1, else `ln(1000 / sqrt(1 - d^2)) / d`, after the bounce scaling of OVL-019.
- **Edge cases:** A new transition on the same property replaces the old. Reopening in the middle of a motion starts each row from its own place; offsets never add up. If the open view had not yet faded out completely, the rows do not unfold again. Hidden views take no room. When the open notch changes between player and clock, the incoming one fades and slides in (220 ms, 10 px in 360 ms); the outgoing one is gone at once.
- **Platform:** both
- **Acceptance:** Given animations on, when a peek replaces the clock, then both are never fully opaque together. Given animations off, then the change is complete in one frame. Given the notch is opened, closed and opened within 300 ms, when it rests, then every row is at its normal place.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-018`, P2C-026

### OVL-019 Animations and bounce settings
- **Behaviour:** `Animations` (default true) off: shape, views, fades and equalizer change at once; GIFs, winter motion, the spinning AI ring, the breathing dictation dot and the fades of a hidden notch stop too. `Bounce` (default true) and `BounceLevel` (default 1; menu: Subtle .5, Normal 1, Lively 1.5) scale the overshoot: damping `d < 1` becomes `1 - (1-d) * bounce`, never below .25; curves are clamped to .3..1; bounce is limited to 0..1.5. `Bounce` off means no overshoot. If the system asks for reduced motion, Holm starts as if `Animations` were off, until the user chooses otherwise.
- **Edge cases:** Damping of 1 or more is never changed. The level menu is enabled only with `Bounce` on.
- **Platform:** both. The reduced-motion wish is read where the system offers one.
- **Acceptance:** Given `Bounce` off, when the notch opens, then width and height never exceed their targets. Given the system asks for reduced motion and the user never touched the switch, when the notch opens, then it changes in one frame.
- **Old behaviour:** The system's reduced-motion setting was not looked at anywhere.
- **Status:** decide (respect the system's reduced motion)
- **Source:** `analysis/overlay.md OVL-019`

### OVL-020 Jelly mode (hidden setting)
- **Behaviour:** `Jelly` (default false) makes every spring very soft (damping .15, response x1.6, curves .25). A click on an empty spot of the open notch makes it jiggle (kicks: width 500, height -300, scale .5), and dragging makes it lean and squash (lean up to 18 px, height up to 8 %). The switch appears after the word "jelly" is typed on the General page; while jelly is on it always shows (DSN-032).
- **Edge cases:** Overshoot is large: a move to 100 passes 150, and still comes to rest within 10 s.
- **Platform:** both
- **Acceptance:** Given Jelly on, when an empty spot of the open notch is clicked, then it wobbles and ends at the same size.
- **Status:** decide (with DSN-032: a hidden joke setting that causes several special cases in the motion)
- **Source:** `analysis/overlay.md OVL-020`; also DSN-032, HUB-012; `JellyTests`

### OVL-021 Pulse on repeat
- **Behaviour:** If a peek replaces a peek, or the volume changes again while it shows, the notch gives a small kick instead of a new pop: 28/16/.08 for peeks, 16/10/.04 for volume (width/height/scale speed). These kicks and the Jelly jiggle use response / damping .30/.58 for width, .32/.58 for height and .30/.58 for scale.
- **Edge cases:** Not with animations off.
- **Platform:** both
- **Acceptance:** Given a peek is showing, when another arrives, then the text changes, the notch pulses once and the 3 s start again.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-021`

### OVL-022 Peek (one-line pop-out)
- **Behaviour:** An icon, one line, and an optional value or battery on the right, for 3 s unless another length is given (4 to 8 s occur). Every area uses it for short notes.
- **Edge cases:** Dropped, not queued, while hidden for fullscreen, hidden by choice, or open. There is one slot: a newer peek or message replaces the older. The text may be 260 px wide alone, 170 px beside a value. Layout: 16 px margin at the sides, icon 16 px, 10 px gap, text and value 13 px semibold; a battery sits 8 px to the right of its value.
- **Platform:** both
- **Acceptance:** Given the notch is open, when a peek is raised, then nothing shows, also not after closing.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-022`

### OVL-023 Message pop-out
- **Behaviour:** Logo, title and text for 5 s; the same view announces an update for 8 s. It shares the slot of OVL-022. Layout: logo 28 px, margins 14 px left and 18 px right, title 13 px semibold, text 12 px dimmed.
- **Edge cases:** Same drop rules. The update notice also waits while the notch is hovered, busy, sharing, or shows a task or another peek, and is shown once per version.
- **Platform:** both
- **Acceptance:** Given the closed notch, when a message arrives, then it shows for 5 s and the Badge state follows (if nothing ranks higher).
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-023`

### OVL-024 Task card
- **Behaviour:** Icon (or initials, picture, GIF), two lines, optional progress bar, up to two buttons and an optional third. It stays until answered or hidden, or hides itself after a time (default 5 s, values from 4 to 60 s; timer done 30 s, download finished 6 s, phone files 8 s). If the pointer is on the card when the time runs out, the whole time runs once more. A card closes the open notch by the common rule (OVL-050), also under the pointer, and replaces a peek, message or volume view. Layout: 12 px margins, a round 34 px icon with a 15 px symbol, title 13 px semibold, second line 12 px dimmed, progress bar 4 px below; buttons 6 px apart, from left to right: third, second, main. The finished timer: "Timer done", "{length} is up" or "are up", buttons "+5 min" and "OK".
- **Edge cases:** One card at a time. A card that waits for a decision or shows a running transfer is never silently replaced: a finished timer then shows as an 8 s peek. No card shows over a fullscreen app or a notch hidden by choice, except the user's own transfer; whether it waits, runs out unseen or is declined depends on its kind and stands in the table of the notifications chapter (NTF-028).
- **Platform:** both
- **Acceptance:** Given a card with a 5 s auto-hide, when the pointer is on it after 5 s, then it stays for another 5 s, and it goes at the first end of a period at which the pointer is elsewhere. Given a friend request card is waiting, when the timer ends, then the request is still there and the timer is announced.
- **Old behaviour:** A finished timer replaced any card except a running transfer, so a waiting friend request could vanish. The open tool and large clock were left behind when a card closed the notch.
- **Status:** keep, fix (waiting cards are not replaced; closing rule)
- **Source:** `analysis/overlay.md OVL-024`; `analysis/second-pass-coverage.md` (seam 3)

### OVL-025 Volume pop-out and "only Holm's pop-ups"
- **Behaviour:** A volume change shows icon (15 px), bar and "NN%" or "Muted" (12 px semibold) for 1.6 s, restarted by each change. `NotchOnlyPopups` (default false; "Replaces the system volume and media pop-ups.") makes Holm take the volume and media keys so the system's own overlay does not appear.
- **Edge cases:** Volume up/down unmutes first. In fullscreen the keys go to Windows as usual. Which keys Holm takes and when it gives them back is decided with MED-015. In the open notch the volume shows only if the status slider is not visible.
- **Platform:** pop-out both. `NotchOnlyPopups`: Windows, and since 2.10 Linux with X11. On Linux, in 2.10.1, keys the desktop already holds stay with the desktop, the volume still changes in fullscreen but without a pop-out, and media keys without a player do nothing.
- **Acceptance:** Given the closed notch, when the volume changes twice within a second, then the bar disappears 1.6 s after the second change.
- **Status:** decide (only the keys, with MED-015; the pop-out stays)
- **Source:** `analysis/overlay.md OVL-025` (its "Windows only" is outdated), DLT-007, DLT-008; details MED-013, MED-015

### OVL-026 Share view while dragging files
- **Behaviour:** Dragging files onto the notch closes the open notch and shows the drop targets. It ends on drop, 250 ms after the drag left, or after 3 s without a drag event. The same view is used for picking a target by click: it closes 900 ms after the pointer leaves (12 s if it was opened after a file dialog).
- **Edge cases:** Only drags that contain files. Refused while a transfer runs, while the phone view shows, or while dragging out of the shelf. The delay is needed because "left" is also reported between elements inside the notch.
- **Platform:** both
- **Acceptance:** Given a file is dragged over the notch, when it leaves without a drop, then the notch is back to its former state within about 0.5 s.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-026`

### OVL-027 Phone view
- **Behaviour:** The QR code for a phone holds the notch for as long as the link lives (10 min; 15 s after everything was delivered). The notch cannot be opened meanwhile, by mouse or shortcut.
- **Edge cases:** Only a task card or the share view covers it. With the notch hidden by choice, see OVL-050.
- **Platform:** both
- **Acceptance:** Given the QR code shows, when the shortcut is pressed, then the notch does not open.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-027`

### OVL-028 Additions at the ends of the closed notch
- **Behaviour:** AI usage rings: with `AiUsage` and `AiRings` (default true) on and data present, 48 px are added per ring in Idle, Media, Badge, Timer, Focumon, Call and Dictation. The first two of Claude, Codex, Cursor that are listed on the AI page get a ring, the first on the left, the second on the right; a single one is on the right. Hovering (140 ms) or left-clicking a ring opens the AI page, also if its button is hidden from the bar. Verity: with `ShowVerity` and `VerityInClosedNotch` on, 24 px more in Idle and Media, not while a timer shows (DSN-019).
- **Edge cases:** Neither in the slim shape. Cursor counts only once it has a percentage; Claude and Codex also without one (shown as "–"). With Claude and Codex both present, Cursor never has a ring; Copilot never has one. One ring makes the content off-centre in the wider notch. Rings are also hidden in fullscreen. A right click on a ring opens the menu (AI-012).
- **Platform:** both
- **Acceptance:** Given data for Claude and Codex and nothing going on, then the idle notch is 246 px wide. Given data for Codex and Cursor, then Codex is left and Cursor right.
- **Old behaviour:** Any mouse button on a ring opened the AI page, a right click too.
- **Status:** keep, fix (only the left button; decided at AI-012)
- **Source:** `analysis/overlay.md OVL-028` (2.9.2: only Claude and Codex), DLT-005; details AI-011, AI-012

### OVL-029 Privacy dots
- **Behaviour:** With `Privacy` on (default true, "Microphone and camera dot"), an orange dot `#FF9F0A` (microphone) and a green dot `#30D158` (camera), 7 px, sit in their own column at the right of the closed content, 12 px from the edge; in the Badge state they are the last item of the badge, right of the logos, 8 px apart from them and 10 px from the edge. Both together stand side by side, orange first, 4 px apart. A newly started app is announced once with a 3 s peek "{app} is using the {camera or microphone}", the camera first; an app that was already recording when Holm started is not.
- **Edge cases:** Hidden while the notch is open (a row tells it there). The microphone of a call or of dictation is not announced a second time.
- **Platform:** both
- **Acceptance:** Given music plays, when an app opens the camera, then the green dot shows beside the player.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-029`, P2C-024; details NTF-014

### OVL-030 No work while nothing moves
- **Behaviour:** Frames are drawn only while something moves; at rest none are requested. Continuous animations exist only for: the equalizer (every 40 ms; only in Media, no timer showing, shape at rest), the AI ring (one turn in 1.4 s while a session is working), the dictation dot (550 ms per half while listening) and Verity. All stop with animations off, and the ring also in the slim shape and in fullscreen. The open notch refreshes every 500 ms only while open; the idle clock once a minute; timer, call and countdown texts when the shown second changes; a live Focumon session when its shown second changes (at most once a second, TLB-023).
- **Edge cases:** What else runs at rest is in `architecture.md` 3.5. Whether Holm hands memory back at rest is UPD-015.
- **Platform:** both
- **Acceptance:** Given the idle notch untouched for 10 s with no AI session working, then no animation frames are requested. Given music pauses, then the equalizer stops. Given an AI session ends, then its ring stops turning and frames stop.
- **Old behaviour:** By calculation from the code (not measured) the idle app woke about 74 times a minute on Windows, 104 on Linux; the check of the front window every 1.5 s was 40 of them. On Windows it stays (WIN-011), on Linux an event replaces it (LNX-007). 6 s after start, closing, music stopping or an update check, unused memory was returned to the system, but not while the notch or the Holm window was open.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-030` (corrected: the equalizer is not the only continuous animation), P2T-004, `analysis/second-pass-tests.md` (section 6)

### OVL-031 The open notch's sections
- **Behaviour:** Six sections from top to bottom, usual order: tools (button bar), main (player if media is known, else clock and weather), today (reminder and note cards), live (rows), shelf, status (batteries, volume). Rows inside live, in fixed order: quiet-hours note, "Clear all", messages, download, send-later, USB drives, call, privacy, timer. The user can reorder all six, hide tools, today and status, and mirror main, today and status.
- **Edge cases:** Today shows only with the clock, not with music. Empty sections take no room. The bar is shown while a tool is open even if hidden, so one can get back. Status stays while a tool is open. Gaps are 12 px, collapsed at the top and beside the bar or the status line.
- **Platform:** both
- **Acceptance:** Given the bar is hidden, when a tool is opened from a today card, then the bar appears until the tool is closed. Given music starts while open, then the today cards make way for the player.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-031`; `HomeLayoutTests` (14)

### OVL-032 Tool bar and tool pages
- **Behaviour:** Usual order: notes, reminders, calculator, search, chats, totp, clipboard, mixer, ai, color, beam, settings. Nine open a page in place of main, today, live and shelf; clicking the button again returns home. Chats and Settings close the notch and open the Holm window; Color starts the picker. A button shows if its feature is on, the system offers it, and it is not hidden; chats and settings have no feature switch.
- **Edge cases:** More than 9 visible buttons get tighter margins. With no visible button the bar disappears. If the open tool's button disappears, the page closes, except the AI page while `AiUsage` is on. The AI button depends on `AiUsage` and the start page only, not on whether usage data exists. Notes, reminders, calculator (field mode) and search take the keyboard at once.
- **Platform:** both
- **Acceptance:** Given the notes page is open, when its button is clicked, then home shows and the note is saved. Given `AiUsage` on and no usage data yet, then the AI button is there.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-032` (its "AI button only once usage exists" does not match the 2.10.1 code; `features/ai-usage.md` found the same); details TLA-001

### OVL-033 Keyboard in the overlay
- **Behaviour:** The notch takes the keyboard only for a text field. A tool page that focuses its field by itself does not hold the notch open; once the user clicks the field or types, the notch stays open although the pointer leaves. Escape closes the notch. When the user switches to another window, the keyboard is given back and the notch closes if the pointer is gone.
- **Edge cases:** Closing always ends typing and saves notes (otherwise 800 ms after the last key).
- **Platform:** both. Linux gives the keyboard back to the former window only if the notch still has it.
- **Acceptance:** Given text is being typed in the notes, when the pointer leaves, then the notch stays open; when Escape is pressed, then it closes and the text is kept. Given the notes page was only opened, when the pointer leaves, then the notch closes.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-033` (its "only clicking a field does not hold" is wrong), TLA-002

### OVL-034 Start page editor
- **Behaviour:** A settings page (key `start`) with a 236 px preview (09:41, 18 degrees, 85 %; without music). Sections can be dragged (from 4 px), moved with arrows, hidden (eye) and mirrored; tool chips can be dragged or moved and shown or hidden. Every change is saved and applied at once. Pointing at a section's row frames that section in the preview in the accent colour until the pointer leaves. In the list, hidden sections are dimmed (45 %) and marked " (hidden)"; the preview leaves them out. Hidden or switched-off chips are at 40 %, a row being dragged at 70 %; tool chips say " (hidden)" or " (switched off)" in their tooltip. "Reset to default" returns to the usual layout and is enabled only if it differs. Texts: "Sections, top to bottom", "Drag or use arrows to reorder. The eye hides a section; the double arrow swaps sides.", "Tool bar, left to right", "Preview", "Preview without music. Empty sections stay hidden.", "Show {0} in tool bar"; the sections are called "Tool bar", "Player and clock", "Reminder and note", "Activity", "Shelf", "Battery and volume". Below are switches for media controls, Focumon, AI usage, calculator keypad and scientific calculator.
- **Edge cases:** Only tools, today and status can be hidden; only main, today and status can be mirrored. Showing a tool whose feature is off also switches the feature on, except clipboard history and AI usage, which show a hint instead: "Enable clipboard recording in Settings › Calls and privacy to use this tool.", "Turn on AI usage below to use this tool." Unknown names in the settings are dropped (also the old "phone"), duplicates ignored, missing ones inserted after their usual predecessor, so new tools appear for existing users. The usual order is stored as empty lists. Each change starts from the freshly read layout, so a sync in between is not overwritten.
- **Platform:** both
- **Acceptance:** Given `HomeTools` = `["settings","phone"]`, when Holm starts, then "phone" is ignored and all other tools are present. Given the usual layout, then all five lists are saved empty. Given the pointer rests on the shelf row, then the shelf is framed in the preview.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-034`, P2S-017, P2F-007, P2X (which sections can be mirrored); `HomeLayoutTests` (14)

### OVL-035 Large clock and pinning
- **Behaviour:** Clicking the clock in the open notch fills the notch with a large clock. A pin keeps the notch open when the pointer leaves or the user clicks elsewhere. Clicking the digits returns, unless pinned or being customised.
- **Edge cases:** The pin is not stored; it ends with the view. The shortcut closes a pinned clock. Unpinning with the pointer outside closes after 300 ms.
- **Platform:** both
- **Acceptance:** Given a pinned clock, when the user clicks in another app, then the notch stays open; when the shortcut is pressed, then it closes.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-035`; look of the clock TLA-010

### OVL-036 Sizes
- **Behaviour:** Separate scales for the closed and the open notch: Small .85, Normal 1, Large 1.15, Extra large 1.3. The expanded size applies only to the open notch; pop-outs, cards, share and phone views use the collapsed size. Open width: "Compact (460 px)", "Normal (520 px)" (default), "Wide (620 px)", "Extra wide (720 px)", "Ultra wide (820 px)". In the right-click menu under Customize; a change shows at once, without motion.
- **Edge cases:** Scales are clamped to .7..1.5, the width to 420..820; a non-finite or non-positive width counts as 520. An old single `Scale` value is used for both if the new ones are missing.
- **Platform:** both
- **Acceptance:** Given a settings file with only `"Scale": 1.15`, when Holm starts, then closed and open notch are both at 1.15. Given expanded size 1.3 and collapsed size 1, when a card shows, then it is at size 1.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-036`, P2C-020 (its "animated" holds between closed and open, not for a change in the menu); `SettingsTests` (sizes)

### OVL-037 Right-click menu
- **Behaviour:** In this order, `|` being a dividing line: "Timer" (1, 5, 10, 15, 25, 30, 45, 60 min; while one runs "Timer · {time left}" with "Pause" or "Resume", "+1 minute", "+5 minutes", "Stop"), Sleep, "Beam text", "Receive with copied code", "Receive from phone…" | "Mute pop-outs" (a check box), "Friends and chat…", "Wi-Fi and speed test…", "Settings…", "Customize" ("Start page…" | Messages, Quiet hours, Weather, AI button, Collapsed size, Expanded size, Expanded width, Bounce) | displays (OVL-005) | "Quit". The menu is complete when it appears and does not change size afterwards.
- **Edge cases:** The notch keeps its state while a menu is open and is not raised over it; when the menu closes and the pointer is gone, it closes after 300 ms, unless the user is typing. Receive entries are disabled with `Beam` off.
- **Platform:** both
- **Acceptance:** Given the open notch with its menu open, when the pointer moves into the menu, then the notch stays open. Given two displays, when the menu opens, then both are listed from the first moment.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-037`, P2C-016

### OVL-038 Global shortcut
- **Behaviour:** `HotKey` (default true) with `HotKeyCombo` (default `Ctrl+H`) opens and closes the notch from anywhere. Opened this way it stays until the shortcut is pressed again, the pointer enters and leaves, or a click elsewhere (a notch hidden by choice does not close by leaving, OVL-014, OVL-040). If another program owns the shortcut, Holm tells the user once and names the combination.
- **Edge cases:** Active also when `HotKey` is off but `HideNotch` is on. The default takes Ctrl+H (browser history, replace dialogs) from every other program. Nothing opens while a fullscreen app, the phone view or the colour picker shows. It opens over a task card; the card returns on closing. It also opens over the share view. Holding the keys does not repeat.
- **Platform:** both. Linux: works through X11; on Wayland only while an X11 window has the keyboard (LNX-008). One refused key on Linux affects only that shortcut, Holm keeps running.
- **Acceptance:** Given the closed notch, when Ctrl+H is pressed in another app, then the notch opens; pressed again, then it closes. Given another program owns the combination, when Holm starts, then the user sees that the shortcut is not available.
- **Old behaviour:** A conflict was written only to the diagnostic log, unless the notch was hidden by choice. The shortcut also opened the notch during colour picking.
- **Status:** keep, fix (tell the user about a conflict; no opening during colour picking)
- **Source:** `analysis/overlay.md OVL-038`, DLT-009

### OVL-039 Changing the shortcut
- **Behaviour:** Settings > General > Change opens a small dialog "Keyboard shortcut" that records the next combination: "Press the new shortcut", "It opens and closes the notch from anywhere. Ctrl, Alt or Win with a letter, a digit, F1–F12 or Space. Esc cancels.", "Now: {0}". Allowed keys: A-Z, 0-9, F1-F12, Space; at least one of Ctrl, Alt, Win is needed, except for F keys. Success shows "Shortcut: {0}" / "Opens and closes the notch from anywhere" as a 4 s peek, but not while the notch is hidden by choice.
- **Edge cases:** The current shortcut is off while recording. Escape cancels; the same combination again changes nothing. A refused one shows "Add Ctrl, Alt or Win (or use an F-key)" in red and the dialog waits on. If the new one is taken, the old one stays and a 6 s peek says "{0} is taken by another app" / "The shortcut stays {0}". Stored text is read in any order and case, with control, super, meta and cmd as aliases; unreadable text (`H`, `Shift+H`, `Ctrl+Escape`, `Ctrl+F13`, `Ctrl+Alt`) counts as Ctrl+H. Written form: Ctrl, Alt, Shift, Win, then the key.
- **Platform:** both
- **Acceptance:** Given `HotKeyCombo` = `"shift+control+k"`, then the shortcut is `Ctrl+Shift+K`. Given only the letter K is pressed in the dialog, then the dialog stays open and shows that hint.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-039`; same dialog as HUB-013; `HotKeyComboTests` (4)

### OVL-040 Hide the notch
- **Behaviour:** `HideNotch` (default false) removes the notch from the screen; only the shortcut shows it. It fades in over 160 ms while opening, and fades out over 220 ms (cubic ease-out) while closing. The mouse neither opens nor closes it by hovering; a click elsewhere, the shortcut, or Escape in one of its text fields closes it. With animations off it appears and goes at once. If the shortcut cannot be registered, the notch stays visible, an 8 s peek says "{0} is taken by another app" / "The notch stays visible · choose another shortcut in Settings", and it behaves like a normal visible notch, hover included.
- **Edge cases:** All peeks, messages and volume pop-outs are dropped while hidden. Idle task cards are cleared on the way in and out, but not a running transfer or a stream offer. After every way of closing the notch is hidden again (OVL-050).
- **Platform:** both
- **Acceptance:** Given `HideNotch` on, when the shortcut is pressed twice, then the notch appears open and is then gone. Given `HideNotch` on and the shortcut taken by another program, when Holm starts, then the notch is visible with an explanation and opens by hover.
- **Old behaviour:** In the fallback, hover did not open it and leaving did not close it. After the colour picker or a card it stayed visible until the shortcut was used twice (inference).
- **Status:** keep, fix (fallback behaves normally; always hidden again)
- **Source:** `analysis/overlay.md OVL-040`

### OVL-041 Only one Holm at a time
- **Behaviour:** Holm holds `holm-app.lock` in its data folder open without sharing. A second start that finds it held wakes the first one and exits. Any other problem with the file or folder (disk full, folder cannot be created) is not mistaken for a running Holm: Holm says what is wrong, and starts if it can.
- **Edge cases:** The lock ends with the process, also after a crash; the file itself stays. Without rights to the file, Holm starts anyway. Different data folders mean different instances. On a fresh Linux account the missing `~/.config` is created; the data folder is never a relative path. A version up to 1.12 that already runs is detected; the new Holm says so and ends (SET-007).
- **Platform:** both. On Unix the folder is 0700 and the file 0600.
- **Acceptance:** Given Holm runs, when it is started again, then no second notch appears. Given Holm was killed, when it is started, then it starts normally. Given the disk is full and no Holm runs, when it is started, then the user gets a message or a notch, not silence.
- **Old behaviour:** Every other read/write error on the lock file counted as "already running", and Holm quit without a word.
- **Status:** keep, fix (no silent exit)
- **Source:** `analysis/overlay.md OVL-041`, DLT-011; also SET-007

### OVL-042 A second start opens Settings
- **Behaviour:** The running Holm, when woken, opens its settings window on the first group. This is also the way in when the notch is hidden. If waking fails, or the Store version is the one running, the second start says that Holm is already running.
- **Edge cases:** The signal carries no data, so no file or command can be passed on.
- **Platform:** both; the Store check is Windows only and covers the same user session. A connection on Linux is the signal (500 ms limit).
- **Acceptance:** Given Holm runs with the notch hidden, when Holm is started from the menu, then the settings window opens. Given the Store version runs, when the portable one is started, then the user is told so.
- **Old behaviour:** Waking could fail silently, and with the Store version running the portable one exited without waking it or saying anything.
- **Status:** keep, fix (no silent exit)
- **Source:** `analysis/overlay.md OVL-042`; `InstanceWakeTests` (2)

### OVL-043 Restart to apply
- **Behaviour:** Design, accent and language are read once at start. Changing them shows a "Restart now" banner; it starts Holm with `--restart` and closes the old one. The new process waits for the lock, up to 50 tries of 200 ms.
- **Edge cases:** After 10 s without the lock it behaves like a normal second start.
- **Platform:** both
- **Acceptance:** Given the language was changed, when "Restart now" is clicked, then Holm comes back in the new language with one instance running.
- **Status:** `decide` (kept as in 2.10.1, with DSN-002)
- **Source:** `analysis/overlay.md OVL-043`

### OVL-044 Languages
- **Behaviour:** `Language` (default `"system"`): system, en, de, es, it, fr, gsw (Swiss German). "system" takes the two-letter system language; an unknown one falls back to English. Every visible text is translated in all five catalogues; a missing entry shows English, never an empty text.
- **Edge cases:** Names of days and months and the order of a date follow Holm's language, not the system's region; the clock always has 24 hours (TLA-009). Percentages in the notch do not change with the region.
- **Platform:** both
- **Acceptance:** Given the system language is Portuguese, when Holm starts for the first time, then it is English. Given German, when the start page, the timer menu and the display list are opened, then no English text is left.
- **Old behaviour:** The catalogues hold 1163 entries each with identical keys, but some texts had no entry (mostly friend verification) and many were never looked up: "Activity", "Hide", " (hidden)", " (switched off)", " (main display)", "Left/Middle/Right", timer menu entries, size names, "camera"/"microphone", titles built by joining strings. The full list is in `analysis/second-pass-strings.md`, section Languages.
- **Status:** keep, fix (translate every visible text)
- **Source:** `analysis/overlay.md OVL-044`, DLT-012; also SET-027, HUB-019

### OVL-045 Software rendering
- **Behaviour:** Drawn on the CPU by default; `HOLM_GPU=1` is not built unless a measurement shows a need (R9). Text is greyscale-antialiased, unhinted, in Inter; icons come from the bundled icon font, so both systems look alike.
- **Edge cases:** none found
- **Platform:** both
- **Acceptance:** Given `HOLM_GPU` unset, when Holm idles, then the graphics card is not used. Given the same view on both systems, then text and icons look alike.
- **Status:** unnecessary? (the switch and the CPU default rest on the old toolkit's memory use: about 340 MB idle with the GPU, 51 MB without; the new renderer must be measured anew. The equal look of text and icons stays.)
- **Source:** `analysis/overlay.md OVL-045`; also UPD-016

### OVL-046 Visual self-test
- **Behaviour:** `HOLM_SELFTEST=<folder>` (any build) starts Holm with read-only settings, waits 2.5 s, poses closed and open notch, takes pictures at scale 2 on a transparent ground, runs checks, writes `report.txt` and exits 0 or 1. Pictures are frozen at 09:41, 16 November 2026, volume 50 %.
  - Files: `closed.png`, `notification-badges.png`, `ai-launcher-icons.png`, `verity.png`, `verity-moves.png`, `open.png`, `verity-open.png`, `verity-open-music.png`, `ai-usage.png` (with a Cursor section), `ai-usage-antigravity.png`, `ai-usage-scrolled.png`, `beam.png`, `search.png`, `calculator.png`, `calculator-scientific.png`, `calculator-keypad.png`, `calculator-keypad-scientific.png`, `snow.png`, `winter-verity-compact.png`, `winter-clock.png`, `winter-settings.png`, `account.png`, `report.txt`; `hub.png` only with `HOLM_SELFTEST_HUB=<page>`.
  - `HOLM_SELFTEST_WINTER_ONLY=1` makes only the winter pictures and exits 0.
  - Checks on the notch: the closed notch does not lay out the open view; media buttons aligned within .1 px; phone buttons fit; colour picker button clickable; weather location while playing; volume feedback with the status line hidden; a wide frame during motion is not cut; the window does not resize or move at the end of a move; content steady within .01 px while opening; fits a 400 px display; the reminder list scrolls.
  - Checks on content: Verity never overlaps other content after 3 s in a 20 s simulation; the winter decorations and their page switches; after a restart notifications of yesterday count but do not pop out, read ones stay read, a reused number pops out again, and the saved marks contain no sender or text.
  - Report: system, backend, scaling, animation frames, volume, meter, battery, media, state and shape, window, corners.
- **Edge cases:** Fullscreen watch and "Hide the notch" are off in the self-test. In winter-only mode the other files are missing. What the pictures may show: OVL-054.
- **Platform:** both
- **Acceptance:** Given a clean machine, when run with `HOLM_SELFTEST=out`, then `out/closed.png`, `out/open.png` and `out/report.txt` exist and the exit code is 0; given any check fails, then it is 1 and the check is named.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-046`, P2F-006, `analysis/delta-2.10.1.md` (Cursor section in `ai-usage.png`)

### OVL-047 Comparing the pictures of both systems
- **Behaviour:** The automatic checks run the self-test on Linux (virtual display 1920x1080x24) and Windows, then compare only `closed.png` and `open.png`. A pixel differs if a channel is off by 24 or more; more than 1 % such pixels, another size or a missing file fails. Differences are saved as pictures, amplified 4 times.
- **Edge cases:** Folders must be called `selftest-<System>`.
- **Platform:** CI
- **Acceptance:** Given both folders with the same pictures, then the comparison exits 0; given one with another size, then 1.
- **Status:** keep
- **Source:** `analysis/overlay.md OVL-047`

### OVL-048 Diagnostic log
- **Behaviour:** `--diag` or a file `diag.on` in the data folder makes Holm write `diag.log` there: state changes, shortcut conflicts, errors. `error.log` is always written. The logs hold app names, counts, states and error types, never message text, names of friends or devices, file names or tokens, and both have a size limit.
- **Edge cases:** Off by default. Files are private to the user; a link in their place is refused. A failed write is ignored.
- **Platform:** both; 0600 on Unix
- **Acceptance:** Given `diag.on` exists, when the notch opens, then a line is added to `diag.log`. Given files are sent to a friend with the log on, then neither the friend's name nor a file name is in it. Given Holm runs for months, then neither file grows past its limit.
- **Old behaviour:** Neither file was ever trimmed; names of friends and devices (also drop targets) and complete error messages were written.
- **Status:** keep, fix (size limit, no names)
- **Source:** `analysis/overlay.md OVL-048`, P2C-017; also SET-022

### OVL-049 Web search from the notch
- **Behaviour:** A tool page with one field (max 500 characters). Enter opens the engine's address plus the escaped text in the browser, clears the field and closes the notch. `WebSearch` default true, `SearchEngine` default `google`; also duckduckgo, bing, ecosia, brave; unknown means google.
- **Edge cases:** Empty text does nothing. Without a browser an error text shows.
- **Platform:** both
- **Acceptance:** Given engine `bing`, when "a b" is entered, then `https://www.bing.com/search?q=a%20b` opens and the notch closes.
- **Status:** unnecessary? (as a separate entry: TLB-027 describes the same feature and is the authority; the feature itself stays)
- **Source:** `analysis/overlay.md OVL-049`; TLB-027; `WebSearchTests` (3)

### OVL-050 One closing rule
- **Behaviour:** Every way of closing the open notch has the same result: typing ends and notes are saved; choosing a place is ended; the large clock, its pin and its customising end; the open tool is reset, so the notch next opens on home; achievements held back meanwhile are shown; the privacy dots are up to date; unused memory is returned 6 s later (OVL-030); and a notch hidden by choice goes out of sight again as soon as nothing that needs it shows. This holds for: pointer leave, click-away, shortcut, Escape, losing the keyboard, share view, target picking, phone view, opening any window or app from the notch, a new task card, the colour picker, and a fullscreen app.
- **Edge cases:** Ways of closing differ only in two points: no animation for a fullscreen app and the colour picker, and staying closed under a resting pointer after opening a window (OVL-015). With the notch hidden by choice, pressing the shortcut while the phone view holds the notch must not leave it on screen afterwards.
- **Platform:** both
- **Acceptance:** Given a pinned large clock, when a card appears and is answered and the notch is opened again, then home shows and nothing is pinned. Given `HideNotch` on and the notch opened by shortcut, when a colour is picked, then the notch is gone afterwards.
- **Old behaviour:** A new card, a fullscreen app and the colour picker only marked the notch as closed. Left behind: the open tool (not after the colour picker), the large clock with its pin, a hidden notch still on screen, held-back achievements, no memory return. Typed text was saved in all cases.
- **Status:** keep, fix (three ways of closing left state behind)
- **Source:** new; from `analysis/overlay.md OVL-011, OVL-014, OVL-024, OVL-040`, checked in the 2.10.1 code

### OVL-051 Keyboard and screen-reader access to notch controls
- **Behaviour:** Every icon-only control in the notch has a name a screen reader can read, in the chosen language: the tool buttons, sleep, shuffle, previous, play or pause, next, repeat, clear notifications, timer pause and stop, clear shelf, clear clipboard list, Bluetooth, output, mute, AI button, "Remove reminder: …". Previous, play and next also have tooltips. Extension beyond the old app: opened by shortcut, the notch can be operated with Tab, Enter and Space, with a visible focus frame.
- **Edge cases:** Keyboard operation must not take the keyboard from other apps when the notch is opened with the mouse (OVL-001).
- **Platform:** both
- **Acceptance:** Given a screen reader is on, when the pointer rests on the notes button, then its name is read. Given the notch was opened by shortcut, when Tab and Enter are pressed, then the first tool opens (after the first version, R7).
- **Old behaviour:** Versions up to 1.12.11 had names for 21 icon-only notch buttons. In 2.10.1 only the AI rings have a name, and no notch button can be reached by keyboard.
- **Status:** restore? (names were lost in the move to the new toolkit; keyboard operation never existed in the notch)
- **Source:** P2C-006, P2S-012; also DSN-033, DSN-034, HUB-005, AI-021

### OVL-052 Quit and forced exit after 10 s
- **Behaviour:** Quit in the right-click menu ends Holm. If something keeps the process alive, it is ended after 10 s and `error.log` gets one line saying so. The same holds for a restart and an update.
- **Edge cases:** A second start right after quitting must not find the lock still held for longer than that. The update helper waits up to 90 s for the old process.
- **Platform:** both
- **Acceptance:** Given a background task that never ends, when Quit is chosen, then no Holm process is left at the latest 10 s after Quit (and not before 6 s after the start, UPD-027) and `error.log` names the forced end.
- **Old behaviour:** Present up to 1.12.11, missing since: a hanging part leaves an invisible Holm that blocks the next start.
- **Status:** restore? (lost in the move to the new toolkit)
- **Source:** P2C-002; also WIN-049

### OVL-053 Developer variables
- **Behaviour:** In development builds only, `HOLM_DEV_TOP=<device px>` puts the notch lower (whole number, may be negative; anything else is ignored) and `HOLM_DATA=<folder>` uses another data folder, so a second Holm can run beside the real one.
- **Edge cases:** Released builds ignore both. Variables of other areas: `HOLM_DEV_LAN` (BEA-020), `HOLM_DEV_WEATHER` (TLB-005), `HOLM_DEV_STREAM` and `HOLM_DEV_CALL` (CAL-028).
- **Platform:** both
- **Acceptance:** Given a released build with `HOLM_DATA` set, when it starts, then it uses the normal data folder. Given a development build with it set, then the user's own Holm keeps running beside it.
- **Status:** unnecessary? (no user sees it; needed only for development)
- **Source:** P2T-003, `analysis/second-pass-settings.md` E-018; data folder SET-001

### OVL-054 Self-test pictures show nothing private
- **Behaviour:** Before the first picture the self-test replaces everything personal with sample content or nothing: messages, notes, reminders, clipboard list, send-later list, shelf, weather place, paired devices, friends, playing media. It neither reads nor changes the user's data.
- **Edge cases:** Applies to `report.txt` as well.
- **Platform:** both
- **Acceptance:** Given unread messages and notes on the computer, when the self-test runs, then no picture or report shows a real sender, text, place or title.
- **Old behaviour:** Promised in 1.5.5 and 1.12.6. In 2.10.1 only saving, the account, AI usage, lyrics and the fullscreen watch are switched off; real settings and playing media are read. Whether a real message can get into a picture was not observed.
- **Status:** restore? (lost in the move to the new toolkit)
- **Source:** P2C-012

## Cross-area behaviour

- Clicking the cover or title opens the player: MED (P2C-001).
- A second click on the Bluetooth or output button closes its menu: MED-017, MED-018 (P2C-005).
- Opening the notch never waits for the device lists: MED-017, MED-019, WIN-022 (P2C-015).
- A click on an empty spot of the screenshot card: TLB-008 (P2C-004).
- The check of the front window also marks that app's messages as read: NTF-005.
- A notch hidden by choice or for fullscreen, or busy with a card, declines files, streams and calls: BEA-011, CAL-002, CAL-014.
- A card still waiting for an answer from the other side ("Asking…") counts as busy, so incoming files and calls are declined: BEA, CAL (coverage seam 1).
- A friend request that arrives during another card is not brought up afterwards: FRD (P2F-002).
- The clipboard's first-run card blocks later clipboard cards: TLA, TLB (coverage seam 4).
- Quiet hours, mute and fullscreen follow one rule for all pop-outs: NTF-028 (table there).
- Which tools get a ring, its look and its turning arc: AI-011; hovering or clicking a ring opens the AI page, a right click the menu: AI-012; the page: AI-013; ring names for screen readers: AI-021.
- The AI tool button follows `AiUsage` and the start page only: AI-001, TLA-001. The separate AI button that opens an AI app: AI-015, AI-020.
- Volume pop-out and media keys: MED-013, MED-015.
- Sensor announcements and the place of the message count: NTF-014, NTF-003 (P2C-025).
- Tool pages and typing: TLA-001, TLA-002; large clock look: TLA-010; web search: TLB-027.
- Shortcut dialog, start-page switches, Holm window: HUB-013, HUB-018, HUB-005.
- Send targets in the share view: BEA-002.
- `HotKey` is synced between computers, `HotKeyCombo` and `HideNotch` are not, so turning the shortcut off on one computer turns it off on all: ACC, SET.
- A changed setting takes effect at once, also when it comes from another device: SET, ACC (P2T-001).
- Window, hit area, shortcut and fullscreen mechanics per system: WIN-002…013, LNX-003…010.

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| OVL-005 | Should two identical monitors be told apart in the display list? | yes / leave | Yes, old choice stays valid |
| OVL-006 | Should Escape reliably cancel moving the notch? | yes / leave | Yes |
| OVL-008 | Should the drop-target view get exactly the height it needs? | yes / leave | Yes |
| OVL-011 | After a fullscreen app, should the notch open on its start page instead of the page left open? | start page / last page | Start page |
| OVL-011 | On Linux, react to a fullscreen app at once instead of every 1.5 s? Decided with LNX-007. | see LNX-007 | as there |
| OVL-016 | On Linux, should scrolling, or clicking in another Holm window, leave the notch open? | leave open / close as today | Leave open |
| OVL-016 | On Windows, should a very short click elsewhere (under 35 ms) also close the notch? | yes / leave | Yes |
| OVL-019 | If the computer is set to "reduce motion", should Holm start without animations? | respect it / ignore as today | Respect it; the switch in Holm still wins |
| OVL-020 | Keep the hidden "Jelly" joke mode? Decided with DSN-032. | see DSN-032 | as there |
| OVL-024 | May a finished timer push away a card that still waits for your answer? | never / as today | Never; the timer shows as a short note |
| OVL-025 | Which volume and media keys Holm takes, and when it gives them back: decided with MED-015. | see MED-015 | as there |
| OVL-028 | Should a right click on a usage ring open the menu instead of the AI page? (same question as AI-012) | menu / AI page as today | Menu |
| OVL-038 | Should Holm say so when another program owns its shortcut? And should the default stay Ctrl+H, which browsers use for the history? | tell or stay silent; Ctrl+H or another default | Tell; keep Ctrl+H |
| OVL-038 | Should the shortcut do nothing while you are picking a colour from the screen? | nothing / open the notch as today | Nothing |
| OVL-040 | If the notch is hidden but the shortcut does not work, should the visible notch react to the mouse as usual? | yes / click only, as today | Yes |
| OVL-041 | If Holm cannot start because of a disk or folder problem, should it say so? | message / silent as today | Message |
| OVL-042 | If Holm (or the Store version) is already running and cannot be woken, should the second start say so? | message / silent as today | Message |
| OVL-043 | Should design and language change at once, without "Restart now"? | at once / keep the banner | Decided by the planner: Keep the banner, as in 2.10.1 (same decision as DSN-002) |
| OVL-044 | Should the texts that are still English be translated in all five languages? | all / leave | All |
| OVL-045 | Keep drawing without the graphics card, with a hidden switch for it? | keep / decide by measuring | Measure the new app, take the lighter way, drop the switch |
| OVL-048 | Should the log files have a size limit and contain no names of friends, devices or files? | yes / leave | Yes |
| OVL-049 | Web search is described twice. Keep only the entry in the tools chapter? | one entry / both | One entry (TLB-027); the feature stays |
| OVL-050 | Should the notch always close completely, whatever closed it? | yes / leave | Yes |
| OVL-051 | Should notch buttons have names for screen readers again, and also work by keyboard? | names only / names and keyboard / neither | Names in the first version, keyboard after it |
| OVL-052 | Should Holm end itself by force if it still runs 10 s after quitting? | restore / leave out | Restore |
| OVL-053 | Keep the developers' switches for a second test copy? | keep in development builds / drop | Keep in development builds only |
| OVL-054 | Should the automatic test pictures be free of your real messages and notes? | restore / leave | Restore |

## Not carried over

- Several click areas for one notch: the overlay only ever used one, since the AI bubble beside the notch is gone (AI-014).
- The AI usage circle beside the notch: replaced by the rings (OVL-028).
- The toolkit's inspector window in development builds: belongs to the old toolkit.
- An unused display-listing helper and an efficiency mode that was never switched on (WIN-049): dead code.
- Catalogue entries no text uses: list in `analysis/second-pass-strings.md`; some are looked up indirectly, check before dropping.
- The build variant for benchmarks: no such build is made.
- Taking over from the predecessor "WinNotch": see SET-006.
- Tray icon, mouse-wheel and middle-click actions on the notch: never existed, nothing to carry over.
