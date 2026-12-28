# Motion: springs, view changes, when drawing stops

Conflicts for the planner:

1. **"Never touched the switch" has no place on disk.** OVL-019 says Holm starts as if `Animations` were off when the system asks
   for reduced motion, "until the user chooses otherwise". `settings.json` always holds `Animations` (old Holm writes every
   member), so its presence says nothing, and the member list of `holm3.json` in `storage.md` S8 is complete and has no such
   member. This draft needs one more member there: `MotionChosen` (bool, default false), set to true the first time the user
   changes `Animations` in any way. Until the planner adds it to `storage.md`, the rule of step M8 cannot be built.
2. **Frame period.** Old Holm drew one animation frame per refresh of the screen. `events-and-effects.md` rule C.10 needs a fixed
   `Every(period)`. This draft takes the refresh interval of the notch's screen as the backend reports it, and 16 ms if it reports
   none (*proposal*). A 120 Hz screen then gets 8 ms frames while something moves; whether that fits the budget of architecture 3.5
   is for `prototype.md` to measure.
3. **Jelly in the hub window.** HUB-012 and DSN-032 give the hub's wobble only as limits (9 degrees, 15 % squash, never cut off).
   The motion that fills these limits is not described in any chapter. This draft drives it with the same spring table as the
   notch (step M7) and leaves the kick sizes as *proposal*; the owner sees the result in the prototype.

## Purpose

The notch changes its shape by springs, so it opens, closes and grows with the soft overshoot users know from 2.10.1, and a change
in the middle of a motion never jumps. Views fade and pop in with fixed timings, rows unfold, and the user can turn the motion down,
off, or into the hidden jelly wobble. When nothing moves, nothing is drawn and no frame timer exists, so the resting notch costs
no processor time.

## Features

| ID | Where explained |
| --- | --- |
| OVL-002 | the shape outline: *Steps*, M1 |
| OVL-017 | the six springs, their table, rest and step time: *Steps*, M2 to M4 |
| OVL-018 | view transitions, row unfolding, timed curves: *Steps*, M5 and M6 |
| OVL-019 | `Animations`, `Bounce`, `BounceLevel`, reduced motion: *Steps*, M8 |
| OVL-020 | jelly in the notch: *Steps*, M7 |
| OVL-021 | the pulse on a repeated peek or volume change: *Steps*, M4 step 5 |
| OVL-030 | no frames at rest, the continuous animations: *Steps*, M9 |
| DSN-032 | jelly as a design switch, its values: *Steps*, M7 |
| HUB-012 | the hidden switch and the hub's wobble: *Steps*, M7 |

## State

All state lives in the core, area `Overlay`, in the part `Motion`. Nothing here is written to disk except the three settings it
reads, which `storage.md` owns.

| What | Type | Owner | On disk | At the end |
| --- | --- | --- | --- | --- |
| Six springs: width, height, radius, ear, scale, lean | `Spring { value, velocity, target, response, damping, rest: bool }` each | `Motion` | no | lost |
| Rest tolerances per spring | fixed table (*Limits*) | `Motion` | no | constant |
| Running timed changes ("tweens") | map `(ViewId, Property)` → `Tween { from, to, start: Mono, delay_ms, ms, curve }` | `Motion` | no | lost |
| Motion settings in force | `MotionSettings { animations, bounce, level, jelly }` | `Motion`, copied from settings | `Animations`, `Bounce`, `BounceLevel`, `Jelly` in `settings.json` | kept by `storage.md` |
| Reduced-motion wish of the system | bool | `Motion`, from the platform | no | read again at start |
| `MotionChosen` | bool | `Motion` | `holm3.json` (conflict 1) | kept |
| Frame entry | the scheduler entry `Overlay(Frame)`, present or absent | scheduler | no | lost |
| Last frame time | `Mono` | `Motion` | no | lost |
| Continuous animations running | set of `Equalizer`, `AiRing`, `DictationDot`, `Verity`, `Winter` | `Motion` | no | lost |
| Jelly word progress (hub) | 0..5 letters typed | UI page state (architecture 5.1) | no | lost when the hub closes |
| Jelly row shown (hub) | bool | UI page state | no | lost when the hub closes |

The state of a motion is one of two: **Resting** (all springs at rest, no tween, no continuous animation, no frame entry) or
**Moving** (at least one of them runs, and the frame entry exists).

## Inputs and outputs

Types are those of `events-and-effects.md`; the notch window's events are those of `overlay-window.md`.

**Events in**

| Event | From | What motion does |
| --- | --- | --- |
| `System(Started)` | program | read the motion settings and the reduced-motion wish (M8); springs jump to the first shape |
| `Timer(Overlay(Frame))` | scheduler | one frame step (M3) |
| `Timer(Overlay(Equalizer))`, `Timer(Overlay(AiRing))`, `Timer(Overlay(DictationDot))` | scheduler | one step of that continuous animation (M9) |
| `System(Resumed)` | platform | every spring jumps to its target, every tween to its end (M3 step 1) |
| shape target from `notch-cards.md` | core fact `ShapeTarget { w, h, radius, ear, scale, kind }` | retarget the springs (M4) |
| view change from `notch-cards.md` | core fact `ViewShown { view, open: bool, reversing: bool }`, `ViewHidden { view, open: bool }` | start tweens (M5) |
| rows to unfold | core fact `Unfold { rows: u8 }` | start row tweens (M6) |
| repeated peek or volume | core fact `Pulse(PulseKind)` | kick the springs (M4 step 5) |
| drag move with jelly | core fact `Lean { target_px }` from `overlay-window.md` part 2 step 7; also with 0 at the end of a drag (M7.3) | retarget the lean spring |
| click on an empty spot of the open notch | `notch-cards.md` passes it on as fact `EmptyClick` | jiggle with jelly (M7) |
| `Ui(Setting::Set("Animations" / "Bounce" / "BounceLevel" / "Jelly", value))` | hub or notch menu | M8 |
| `ReducedMotion(bool)` | `Screens` platform trait, at start and when the system setting changes | M8 |
| `ScreensChanged` with a new scaling or screen | `overlay-window.md` | springs jump to their targets without motion (`overlay-window.md` step 4) |

**Effects out**

| Effect | Meaning |
| --- | --- |
| scheduler `arm(Overlay(Frame), Due { at: now + period, tolerance: 0, repeat: Every(period) })` | a motion started (M3) |
| scheduler `disarm(Overlay(Frame))` | everything is at rest |
| `Platform(HighResTimer(true / false))` (Windows only) | raise the timer resolution while the frame entry exists, and give it back when it goes (OVL-017) |
| view update `NotchView` with `shape: Shape { w, h, radius, ear, scale, lean, squash }` and per view `opacity`, `scale`, `offset_y` | what `holm-ui` draws; `overlay-window.md` presents it |
| fact `ShapeMoving { from: Shape, to: Shape }` | given to `overlay-window.md` before the first frame of a move, for the frame box and hit area |
| fact `ShapeAtRest(Shape)` | given to `overlay-window.md` when the springs settle |

## Steps

### M1. The outline (OVL-002)

The outline is a pure function `outline(w, h, radius, ear) -> Path` in `holm-view`, in device-independent px, inside a box of
width 560:

1. Round `w` up so that `w * scaling` is an even number of device px.
2. `r = clamp(radius, 0, min(h, w / 2))`, `e = clamp(ear, 0, min(10, h - r))`, `L = (560 - w) / 2`, `R = L + w`.
3. Start `(L - e, 0)`, line to `(R + e, 0)`, counter-clockwise arc radius `e` to `(R, e)`, line to `(R, h - r)`, clockwise arc
   radius `r` to `(R - r, h)`, line to `(L + r, h)`, clockwise arc radius `r` to `(L, h - r)`, line to `(L, e)`,
   counter-clockwise arc radius `e` to `(L - e, 0)`.
4. The content is clipped to the rounded rectangle `(L, 0, w, h)` with radius `r`, not to the ears.
5. If `(w, h, r, e)` equals the last call, the last path is returned unchanged.

The ear target is 10 px, and 0 for the slim shape. The idle resting shape is `w` 150, `h` 30, radius 15, ear 10; sizes of all
other states belong to `notch-cards.md` (OVL-008).

### M2. One spring

A spring holds `value`, `velocity`, `target`, `response` (seconds) and `damping` (ratio). With `omega = 2 * pi / response`,
`y0 = value - target`, `v0 = velocity` and step `dt` in seconds, the step is exact:

| Damping `d` | `y(dt)` | `v(dt)` |
| --- | --- | --- |
| `d < 0.9999` | with `k = sqrt(1 - d^2)`, `wd = omega * k`, `c = (v0 + d * omega * y0) / wd`: `exp(-d*omega*dt) * (y0 cos(wd dt) + c sin(wd dt))` | `exp(-d*omega*dt) * ((c*wd - y0*d*omega) cos(wd dt) - (y0*wd + c*d*omega) sin(wd dt))` |
| `0.9999 <= d <= 1.0001` | with `c = v0 + omega * y0`: `exp(-omega*dt) * (y0 + c*dt)` | `exp(-omega*dt) * (c - omega * (y0 + c*dt))` |
| `d > 1.0001` | with `s = sqrt(d^2 - 1)`, `r1 = -omega (d - s)`, `r2 = -omega (d + s)`, `a = (v0 - r2 y0) / (r1 - r2)`, `b = y0 - a`: `a e^(r1 dt) + b e^(r2 dt)` | `a r1 e^(r1 dt) + b r2 e^(r2 dt)` |

After the step: if `|y| <= position tolerance` and `|v| <= speed tolerance` (*Limits*), the spring is at rest: `value = target`,
`velocity = 0`. Otherwise `value = target + y`, `velocity = v`. A step with `dt <= 0` or on a spring at rest changes nothing.

**Retarget** `(target, response, damping)`: `target` is set; `response = max(response, 0.05) * jelly_scale`; `damping =
clamp(soften(damping), min_damping, 1.5)`; value and velocity stay, so a reversal never jumps. If the spring is already within
both tolerances of the new target, it is put at rest on it at once.

**Kick** `(dv, response?, damping?)`: response and damping as for retarget when given; `velocity += dv`; the spring is no longer at
rest.

`soften`, `jelly_scale` and `min_damping` come from M8 and M7. Defaults of a new spring: response .36, damping .64.

### M3. Frames

1. **Start.** When any spring leaves rest, a tween starts or a continuous animation that draws every frame starts, and the frame
   entry is absent: send `ShapeMoving` (if the shape moves), arm `Overlay(Frame)` with the frame period (conflict 2), tolerance 0,
   remember `now` as the last frame time, and on Windows send `HighResTimer(true)`.
2. **Each `Timer(Overlay(Frame))`.** `dt = clamp(now - last, 1 ms, 50 ms)`; last = now. Step each spring not at rest by `dt`, in
   the order width, height, radius, ear, scale, lean. While moving, height is at least 12 px, or 1 px when the target is the slim
   shape. Step the tweens (M5). Make one `NotchView` update.
3. **Stop.** If after the step every spring is at rest, no tween runs and no per-frame animation runs: disarm `Overlay(Frame)`,
   send `HighResTimer(false)` on Windows, send `ShapeAtRest`. The view update of this step shows the exact targets.
4. **Same shape again.** A `ShapeTarget` equal to the current targets changes nothing and starts no frame.
5. **`Resumed` and `Animations` off.** Every spring is snapped (`value = target`, velocity 0, at rest), every tween set to its end
   value and removed, then step 3 runs at once.

### M4. Choosing the spring values (OVL-017, OVL-021)

On a `ShapeTarget`, before retargeting:

1. **Kind.** `kind` comes from `notch-cards.md`: `Normal`, `Hover` (growth while the pointer rests on the closed notch), `ToSlim`
   (into the slim bar), `OpenHeightOnly` (the open notch changes only its height).
2. **Grow or shrink** for `Normal`: grow when `new_w * new_h * new_scale^2 > cur_w * cur_h * cur_scale^2`, with `cur` the current
   values, else shrink.
3. **Table** (response s / damping):

   | Spring | Grow | Shrink | To slim | Hover |
   | --- | --- | --- | --- | --- |
   | width | .34 / .63 | .30 / .73 | .30 / .78 | .28 / .62 |
   | height | .38 / .60 | .33 / .75 | .27 / 1.0 | .30 / .62 |
   | radius | .36 / .64 | .30 / .75 | .30 / 1.0 | .28 / .65 |
   | ear | .34 / .68 | .28 / .85 | .28 / 1.0 | .36 / .64 |
   | scale | .36 / .63 | .30 / .74 | .30 / .82 | .28 / .62 |
   | lean | .18 / .65 | .18 / .65 | .18 / .65 | .18 / .65 |

   The ear under Hover uses the default .36 / .64, as OVL-017 names no hover value for it. `OpenHeightOnly` uses the Grow or
   Shrink row with the damping of height replaced by 1.0.
4. Retarget each spring with its row (M2). Then M3 step 1.
5. **Pulse** (OVL-021). On `Pulse(Peek)`: kick width by 28, height by 16, scale by .08; on `Pulse(Volume)`: 16, 10, .04 (px/s and
   scale per second). Kicks use width .30/.58, height .32/.58, scale .30/.58. No pulse with `Animations` off. `notch-cards.md`
   sends `Pulse` instead of a new view pop and restarts the 3 s of the peek.

### M5. View transitions (OVL-018)

A tween changes one property of one view from `from` to `to` in `ms` after `delay_ms`, by a curve. Rules:

1. A new tween on the same `(view, property)` replaces the old one; its `from` is the value the old one reached, so reversing never
   jumps.
2. A tween with `delay_ms = 0` sets `from` at once. During the delay the value stays at `from`.
3. Each frame: `t = min(1, (now - start - delay) / ms)`; before the delay nothing changes; at `t = 1` the value is `to` and the
   tween is removed.

Timings, in ms (closed view / open view):

| Change | Property | From → to | Length | Delay | Curve |
| --- | --- | --- | --- | --- | --- |
| Show | opacity | current → 1 | 180 / 220 | 95 / 35; 0 when reversing | quadratic ease-out `1 - (1-t)^2` |
| Show | scale | .84 / .91 → 1 | 420 / 480 | 95 / 0; 0 when reversing | Bouncy |
| Hide | opacity | current → 0 | 100 / 110 | 0 | quadratic ease-in `t^2` |
| Hide | scale | current → .9 / .95 | 150 / 190 | 0 | quadratic ease-in |
| Tool page switch, home ↔ large clock | opacity | .15 → 1 | 180 | 0 | quadratic ease-out |
| Tool page switch, home ↔ large clock | offset | 12 → 0 px | 340 | 0 | Bouncy |
| Player ↔ clock in the open notch | opacity | cross-fade | 220 | 0 | quadratic ease-out |
| Player ↔ clock in the open notch | offset | 10 → 0 px | 360 | 0 | Bouncy |
| Pressed icon | scale | .90 → 1 | 280 | 0 | Snappy |

The open view scales from its top centre, all other views from their middle. A hidden view takes no room (its layout size is 0 when
its opacity reaches 0). For a peek replacing the clock, show waits 95 ms while hide takes 100 ms from full opacity, so both are
never fully opaque together.

**Timed curves.** A curve is a unit-time spring from 0 to 1 with damping `d`: Bouncy `d = .64`, Snappy `.58`, Smooth `1`. `d` is
first softened (M8), then clamped to .3 .. 1; with jelly every `d < 1` becomes .25. `omega = 9.23` for `d >= 1`, else
`ln(1000 / sqrt(1 - d^2)) / d`. Value at `t` (0 at `t <= 0`, 1 at `t >= 1`): for `d >= 1`, `1 - exp(-omega t) (1 + omega t)`;
else with `wd = omega sqrt(1 - d^2)`, `1 - exp(-d omega t) (cos(wd t) + d omega / wd sin(wd t))`. Curves are made again when a
motion setting changes.

### M6. Unfolding rows (OVL-018)

On `Unfold { rows }`, only if the open view had faded out completely before (its opacity was 0): row `i` (0 = top, at most 8 rows)
gets an offset tween: it starts `min(8 + 5i, 34)` px higher and moves to 0 in 480 ms, Bouncy,
delay `min(i, 6) * 14` ms. The parts of the tool bar, of a tool page and of the status line unfold the same way, each part counted
as a row. Reopening in the middle of a motion starts each row from where it is now (rule M5.1); offsets are replaced, never added.

### M7. Jelly (OVL-020, DSN-032, HUB-012)

`Jelly` (default false) is a hidden switch. With it on:

1. `jelly_scale = 1.6` for every spring response; `soften(d) = .15` for `d < 1`; `min_damping = .15`; timed curves with `d < 1`
   use .25. Damping 1 or more stays as it is, so closing onto the edge stays calm. Jelly overrides `Bounce` and `BounceLevel`.
2. **Jiggle.** On `EmptyClick` while the notch is open and the pointer is on it: kick width by 500, height by -300, scale by .5,
   with the kick values of M4 step 5. The targets do not change, so the notch ends at the same size.
3. **Lean.** During a drag `overlay-window.md` sends `Lean { target_px }` with `target_px` already clamped to -18 .. 18; the lean
   spring moves to it, and to 0 at the end of the drag. The drawn shape is shifted by `lean` px at its bottom edge and keeps its top
   edge, and its height is squashed by `squash = min(.08, |lean| / 18 * .08)` of `h`.
4. **The hub** (HUB-012). With jelly on, the Holm window wobbles on a click, a page change, *Apply* and while it is dragged: two
   springs, tilt (degrees, limited to -9 .. 9) and squash (fraction, limited to 0 .. .15), with the jelly values of step 1 and the
   default response .36. Kicks: click and *Apply* squash +.6/s, page change tilt +40 °/s, drag tilt from the horizontal speed in
   px/s divided by 40 (*proposal*, conflict 3). The hub reserves the room of the largest tilt and squash around its content, so the
   wobble never cuts it off. No wobble while the hub asks a question.
5. **The hidden switch.** On the General page, outside a text field, the letters `j`, `e`, `l`, `l`, `y` typed in this order show the
   row "shi lwk jelly" with the help "Adds a jelly wobble.". A letter with Ctrl, Alt or Win, any other key, a page change, a
   question and losing the focus set the progress to 0. While `Jelly` is on, the row always shows; while it is off, each newly
   opened hub hides it. The setting is not synced (it stays on this computer).
6. Nothing wobbles with `Animations` off.

### M8. Motion settings (OVL-019)

1. **`Animations`** (default true). Off: every spring and tween snaps (M3 step 5) whenever it would start, view changes complete in
   one frame, no pulse, no jiggle, and no continuous animation runs (M9). GIFs, winter motion, the fades of a hidden notch and
   Verity stop in their own documents, which read the same value.
   The fades of a hidden notch are not tweens of this document: `overlay-window.md` sends `NotchView.fade { to, ms }`, which the
   UI draws as the opacity of the whole picture with cubic ease-out; with `Animations` off it is at once.
2. **`Bounce`** (default true) and **`BounceLevel`** (default 1; menu Subtle .5, Normal 1, Lively 1.5; clamped to 0 .. 1.5).
   `bounce = Bounce ? BounceLevel : 0`. `soften(d) = d` for `d >= 1`, else `max(.25, 1 - (1 - d) * bounce)`; `min_damping = .25`.
   So `Bounce` off gives damping 1: no overshoot. The level menu is enabled only while `Bounce` is on.
3. A changed setting applies to the next retarget and makes the timed curves again; a running motion finishes with its old values.
4. **Reduced motion.** At `Started`, and on every `ReducedMotion(bool)`: if the system wish is true and `MotionChosen` is false, the
   motion runs as if `Animations` were off. The stored `Animations` value is not changed. When the user changes `Animations`,
   `MotionChosen` becomes true and from then on the stored value alone counts (conflict 1).

### M9. When drawing stops (OVL-030)

1. Frames exist only in state Moving (M3). At rest no `Overlay(Frame)` entry exists.
2. Continuous animations, each with its own scheduler entry and its own small redraw, armed only while its cause holds and
   `Animations` is effectively on:

   | Animation | Entry | Period | Runs while | Stops also |
   | --- | --- | --- | --- | --- |
   | Equalizer | `Overlay(Equalizer)` | 40 ms | media view shows, music plays, no timer shows, shape at rest | music pauses |
   | AI ring arc | `Overlay(AiRing)` | 33 ms (30 pictures a second, one turn in 1.4 s), redraws only its 20 x 20 px | an AI session works | slim shape, fullscreen app |
   | Dictation dot | `Overlay(DictationDot)` | one step per 550 ms half | dictation listens | listening ends |
   | Verity, winter | owned by `winter-and-verity.md` | there | there | there |

3. Refreshes that are not animations and belong to other documents: the open notch every 500 ms while open, the idle clock once a
   minute, a timer, call or countdown text when its shown second changes, a live Focumon session every 500 ms.
4. Releasing unused memory at rest is UPD-015's and is not done here.

**State table** of the motion as a whole (Resting R, Moving M):

| State \ Event | `ShapeTarget` changed | `ShapeTarget` same | view change / `Unfold` | `Pulse` / `EmptyClick` (jelly) | `Timer(Frame)` | last thing settles in a frame | `Resumed` | `Animations` off | setting changed | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| R | M4; arm frame; → M (with `Animations` off: snap, stays R, one view update) | nothing; R | start tweens; → M (off: set ends, R) | kicks; → M (off: nothing) | cannot happen (no entry); if a late one comes, ignored | — | nothing; R | nothing; R | stored for next motion; R | nothing |
| M | retarget, keep speed; M | nothing; M | replace tweens; M | add kicks; M | step (M3); M | disarm; → R | snap all; → R | snap all; → R | stored; current motion ends with old values; M | disarm; frames end with the program |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | When tried again |
| --- | --- | --- | --- | --- |
| M3 | the main thread is late (busy computer, sleep) | one larger step; `dt` is at most 50 ms, so no jump past the target that a normal motion would not make | all spring state | next frame |
| M3 | a frame is presented late or fails (`overlay-window.md` F6) | the last picture stays | motion goes on in time | next frame |
| M2 | a value becomes not a number or infinite (a broken setting reached a formula) | the notch snaps to its target | target | the setting is clamped by `storage.md`; a spring with a non-finite value is snapped and code `MotionBadValue` is counted in `diag.log` once per run |
| M8 | the system offers no reduced-motion wish | nothing; `Animations` counts alone | | read again at next start |
| M3 | `HighResTimer(true)` is refused on Windows | frames may come up to about 15.6 ms late; motion still ends at its target | | next motion asks again |
| M7 | jelly is on and the notch is clicked many times | the wobble grows by each kick and still comes to rest; kicks add speed, targets stay | | |

No error here loses data: motion holds no data that outlives the run.

## Limits

| What | Value | Source |
| --- | --- | --- |
| Box width of the outline | 560 px | OVL-002 |
| Ear | 10 px, 0 slim | OVL-002 |
| Step time | 1 .. 50 ms | OVL-017 |
| Response | at least .05 s, times 1.6 with jelly | OVL-017, OVL-020 |
| Damping | .25 (jelly .15) .. 1.5 | OVL-017, OVL-019 |
| Timed curve damping | .3 .. 1 (jelly .25) | OVL-018, OVL-019 |
| Bounce level | 0 .. 1.5 | OVL-019 |
| Rest tolerance, position / speed | width and height .25 / 3.0; radius .15 / 2.0; ear .1 / 1.5; scale .0008 / .015; lean .08 / .5 | OVL-017 |
| Least height while moving | 12 px, 1 px slim | OVL-017 |
| Frame period | refresh interval of the screen, 16 ms if unknown | conflict 2, *proposal* |
| Unfolded rows | 8 | OVL-018 |
| Lean | -18 .. 18 px; squash at most 8 % | OVL-020 |
| Hub wobble | tilt 9°, squash 15 % | DSN-032 |
| Jelly rest | within 10 s of a move from 0 to 100 at .36 / .64 | OVL-020, DSN-032 |
| Equalizer, AI ring, dictation dot | 40 ms, 33 ms, 550 ms | OVL-030, architecture 3.5 |

## Windows and Linux

The springs, curves and tables are the same on both systems and live in `holm-view`, so both draw the same pictures.

- **Windows:** the plain wait can be up to about 15.6 ms late, so while the frame entry exists the backend uses a high-resolution
  wait (`HighResTimer`), and gives it back when the entry goes (OVL-017, `events-and-effects.md` *Windows and Linux*). The
  reduced-motion wish is the system's "Animation effects" setting, and a change of it is reported.
- **Linux:** `poll` in milliseconds is enough; no extra step. The reduced-motion wish is read from the desktop's setting portal
  where one is offered; where none is offered, `ReducedMotion` is never sent and the switch counts alone.
- The refresh interval of the notch's screen is reported by `Screens` on both; where a system gives none, 16 ms.

## Tests

| Acceptance line | Test | Needs a real system |
| --- | --- | --- |
| OVL-002: idle notch 150 wide, 170 at the top, 30 high, 15 px corners | unit test of `outline` against these numbers; picture comparison of `ci.md` | the picture only |
| OVL-017: opening overshoots the width and settles on it exactly | step a spring from closed to open sizes at 16 ms; assert max > target and final == target | no |
| OVL-017: closing half way reverses without a jump | retarget in the middle; assert value continuous and velocity unchanged at the switch | no |
| OVL-017: the spring step is exact | compare `step(a) ; step(b)` with `step(a + b)` for all three damping cases, within 1e-9 | no |
| OVL-018: peek and clock never both fully opaque | run the tweens of a peek replacing the clock in 1 ms steps; assert not both opacities 1 | no |
| OVL-018: animations off completes in one frame | assert a view change gives a final view update in the same call and no frame entry | no |
| OVL-018: open, close, open within 300 ms rests with every row in place | drive the events; at rest assert every row offset is 0 | no |
| OVL-019: `Bounce` off, width and height never exceed their targets | open with bounce 0; assert values <= target throughout | no |
| OVL-019: reduced motion and the switch never touched: changes in one frame | fake `ReducedMotion(true)`, `MotionChosen` false; assert snap | no; the platform report needs both systems |
| OVL-020, DSN-032: jelly passes 150 on a 0 → 100 move at .36 / .64 and rests within 10 s | spring test | no |
| OVL-020: jelly click wobbles and ends at the same size | `EmptyClick` with jelly; assert motion, then final size == before | no |
| OVL-021: a second peek pulses once and restarts the 3 s | `Pulse(Peek)` gives one kick and no new pop; the 3 s is `notch-cards.md`'s test | no |
| OVL-030: idle untouched 10 s with no AI session: no frames | after rest assert no `Overlay(Frame)` entry; count frames in the measurement job of `ci.md` | the count, yes |
| OVL-030: music pauses, equalizer stops; AI session ends, ring and frames stop | assert the entries are disarmed on these facts | no |
| HUB-012: j-e-l-l-y shows the switch; Ctrl+J then e-l-l-y does not; with jelly on the switch shows on reopening | UI test of the General page | no |
| DSN-032: jelly 0 → 100 passes 150, rests in 10 s | same spring test as OVL-020 | no |

## Not in this document

- Which view shows, the sizes of each state (OVL-008), hover and open delays, the slim bar, the closing rule: `notch-cards.md`.
- The window box, hit area, presenter, drag itself and fullscreen hiding: `overlay-window.md`.
- The scheduler, its tolerances and the wake-up budget: `events-and-effects.md`.
- Verity, winter scenes and their frames: `winter-and-verity.md`. The equalizer's bars: `media.md`. The ring's content: `ai-usage.md`.
- The hub's pages and the General page layout: `hub.md`. Settings on disk and their clamps: `storage.md`.
- Left open: the `MotionChosen` member (conflict 1), the frame period on fast screens (conflict 2), the hub wobble kicks (conflict 3).
