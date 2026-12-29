# Motion: springs, view changes, when drawing stops

Conflicts for the planner:

1. **Frame period.** Old Holm drew one animation frame per refresh of the screen. `events-and-effects.md` rule C.10 needs a fixed
   `Every(period)`. This document takes one period per refresh of the notch's screen, and 16 ms if the rate is unknown
   (*proposal*). A 120 Hz screen then gets 8.3 ms frames while something moves; whether that fits the budget of architecture 3.5
   is for `prototype.md` to measure.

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

The springs, curves, tables and the outline are pure code in `holm-view`. The state that uses them lives in the core, area
`Overlay`, in the part `Motion`, because `overlay-window.md` needs the animated shape for the window box and the hit area.
Three small animations that depend only on what the pointer or the window does are run by the UI with the same `holm-view`
code (M10): the pressed icon, the switch knob and the wobble of the Holm window. Nothing here is written to disk except the
settings, which `storage.md` owns.

| What | Type | Owner | On disk | At the end |
| --- | --- | --- | --- | --- |
| Six springs: width, height, radius, ear, scale, lean | `Spring { value, velocity, target, response, damping, rest: bool }` each | `Motion` | no | lost |
| Rest tolerances per spring | fixed table (*Limits*) | `Motion` | no | constant |
| Running timed changes ("tweens") | map `(ViewId, Property)` → `Tween { from, to, start: Mono, delay_ms, ms, curve }` | `Motion` | no | lost |
| The last `NotchView` of `notch-cards.md` | copy of state, page, main content and slot | `Motion` | no | lost |
| Motion settings | `MotionSettings { animations, bounce, level, jelly }` | `Motion`, copied from settings | `Animations`, `Bounce`, `BounceLevel`, `Jelly` in `settings.json` | kept by `storage.md` |
| Reduced-motion wish of the system | bool, false until reported | `Motion`, from the platform | no | read again at start |
| `MotionChosen` | bool | `Motion` | `holm3.json` (`storage.md` S8) | kept |
| Frame period | duration | `Motion`, from `overlay-window.md` | no | lost |
| Frame entry | the scheduler entry `Overlay(Frame)`, present or absent | scheduler | no | lost |
| Last frame time | `Mono` | `Motion` | no | lost |
| AI ring angle and its entry `Overlay(AiRing)` | degrees; `AiWorking: bool` | `Motion` | no | lost |
| Jelly word typed so far and `JellyShown` | the last letters, at most 5; bool | core, area `Hub` (`hub.md`) | no | lost when the hub closes |

`ViewId` names what a tween moves:

| `ViewId` | What it is | Properties |
| --- | --- | --- |
| `State(s)` | the content of one notch state: each closed state of `notch-cards.md` (*Which view wins*), and `State(Open)` for the open notch | opacity, scale |
| `Page` | the page area of the open notch: home, a tool page or the large clock | opacity, offset y |
| `Main` | the player or the clock in the open notch | opacity, offset y |
| `Row(0)` .. `Row(6)` | the unfolding parts of the open notch (M6) | offset y |
| `Dot` | the violet dot of the "Listening" view | opacity |

The state of the motion is one of two: **Resting** (all springs at rest, no tween, no frame entry) or **Moving** (a spring or a
tween runs and the frame entry exists). The equalizer and the AI ring have their own scheduler entries and do not make the
motion Moving.

## Inputs and outputs

Types are those of `events-and-effects.md`; the notch window's events are those of `overlay-window.md`. `Motion` and
`notch-cards.md` are both in the area `Overlay`: after `notch-cards.md` has handled a message, `Motion` sees the same message and
the new `NotchView`, and reads the view changes from the difference to the last one. No separate "view shown" fact exists.

**Events in**

| Event | From | What motion does |
| --- | --- | --- |
| `System(Started)` | program | read the motion settings and `MotionChosen` (M8) |
| `Timer(Overlay(Frame))` | scheduler | one frame step (M3) |
| `Timer(Overlay(AiRing))` | scheduler | one step of the ring arc (M9) |
| `System(Resumed)` | platform | every spring jumps to its target, every tween to its end (M3 step 5) |
| fact `ShapeTarget { w, h, radius, ear, scale, kind: Normal, Hover, ToSlim, OpenHeightOnly or Jump }` | `notch-cards.md` | retarget or snap the springs (M4) |
| a new `NotchView` | `notch-cards.md` | start tweens (M5, M6), pulse (M4 step 5) |
| fact `NotchScreen { period: Option<duration>, jump: bool }` | `overlay-window.md`, after a placement run | keep the period (16 ms if none); with `jump` every spring jumps to its target |
| fact `Lean { target_px }` | `overlay-window.md` part 2 step 7; also with 0 at the end of a drag | retarget the lean spring (M7.3) |
| `Notch::Clicked { button: left, target: none }` while the notch is open | UI: a click on the open notch that no control took | jiggle with jelly (M7.2) |
| fact `NotchVisibility(..)` | `notch-cards.md` | starts and stops the ring arc and the dot (M9) |
| fact `AiWorking(bool)` | `ai-usage.md` | arms and disarms `Overlay(AiRing)`, the ring arc (M9) |
| `SettingsChanged(set)` | `storage.md`, account sync: every change, whoever made it; `Jelly`, a draft row of the hub, arrives this way after *Apply* | M8 |
| `Hub::Apply` or `Setting::Set` that holds `Animations` | hub or notch menu | `MotionChosen` becomes true (M8.4) |
| `ReducedMotion(bool)` | `Screens` platform trait, at the first want and when the system setting changes | M8.4 |

**Effects and facts out**

| Effect | Meaning |
| --- | --- |
| scheduler `arm(Overlay(Frame), Due { at: now + period, tolerance: 0, repeat: Every(period) })` | a motion started (M3) |
| scheduler `disarm(Overlay(Frame))` | everything is at rest |
| view update `NotchView` with `shape: Shape { w, h, radius, ear, scale, lean }` (the drawn values of this moment), `views: Vec<{ view: ViewId, opacity, scale, offset_y }>` for each view not at rest at 1, 1, 0, `ring_turn` (degrees) and `feel` | what `holm-ui` draws; `overlay-window.md` presents it |
| fact `ShapeMoving { from: Shape, to: Shape }` | to `overlay-window.md` (frame box and hit area) and `media.md`; sent **every time** the shape targets change, also during a move, with `from` = the shape drawn now |
| fact `ShapeAtRest(Shape)` | to the same, when the springs settle |
| fact `AnimationsInForce(bool)` | to every area, at `Started` and on each change: the value of M8.4. Where another document says "with Animations off", it means this value |
| `feel: Feel { animations, bounce, jelly }` in `NotchView` and `HubView` | the values in force, for the animations of the UI (M10) |
| `Log::Diag("overlay", "motion-bad-value", spring number)` | at most once per run |

The high-resolution wait of Windows is not an effect of this document: the scheduler asks for it by itself while an entry like
the frame entry exists (`events-and-effects.md` rule C.11).

## Steps

### M1. The outline (OVL-002)

The outline is a pure function `outline(w, h, radius, ear, box_w, scaling) -> Path` in `holm-view`, in device-independent px of
the unscaled notch. `scaling` is the screen's scaling and `box_w` the window box of `overlay-window.md` in the same px:
`NotchView.frame.box_w / (scaling * fit_scale)`, at least 560.

1. Round `w` up so that `w * scaling` is an even number of device px.
2. `r = clamp(radius, 0, min(h, w / 2))`, `e = clamp(ear, 0, min(10, h - r))`, `L = (box_w - w) / 2`, `R = L + w`.
3. Start `(L - e, 0)`, line to `(R + e, 0)`, counter-clockwise arc radius `e` to `(R, e)`, line to `(R, h - r)`, clockwise arc
   radius `r` to `(R - r, h)`, line to `(L + r, h)`, clockwise arc radius `r` to `(L, h - r)`, line to `(L, e)`,
   counter-clockwise arc radius `e` to `(L - e, 0)`.
4. The content is clipped to the rectangle `(L, 0, w, h)` with its two bottom corners rounded by `r`, not to the ears.
5. The caller keeps the last path and makes a new one only when an input changed.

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
clamp(soften(damping), min_damping, 1.5)`, with `soften`, `jelly_scale` and `min_damping` from M8 and M7; value and velocity stay, so a reversal never jumps. If the spring is already within
both tolerances of the new target, it is put at rest on it at once.

**Kick** `(dv, response?, damping?)`: response and damping as for retarget when given; `velocity += dv`; the spring is no longer at
rest.

Defaults of a new spring: response .36, damping .64.

### M3. Frames

1. **Start.** When a spring leaves rest or a tween starts and the frame entry is absent: arm `Overlay(Frame)` with the frame
   period (conflict 1), tolerance 0, and remember `now` as the last frame time. `ShapeMoving { from, to }` is sent not only when
   the entry is created but at every `ShapeTarget` that changes the shape targets while it exists; `from` is then the shape as
   drawn now.
2. **Each `Timer(Overlay(Frame))`.** `dt = clamp(now - last, 1 ms, 50 ms)`; last = now. Step each spring not at rest by `dt`, in
   the order width, height, radius, ear, scale, lean. Step the tweens (M5). Make one `NotchView` update.
3. **Drawn values.** The limits apply to what is drawn, never to the spring's own value: width at least 1, scale at least 0.1,
   radius and ear at least 0, height at least 12 px, or 1 px when the height target is below 12 (the slim shape).
4. **Stop.** If after the step every spring is at rest and no tween runs: disarm `Overlay(Frame)` and send `ShapeAtRest`. The view
   update of this step shows the exact targets.
5. **Snap** (`Resumed`, `jump`, kind `Jump`, Animations off). The springs concerned are set to `value = target`, velocity 0,
   at rest; on `Resumed` and Animations off also every tween is set to its end value and removed, and a `Dot` to 1. A jump sends
   no `ShapeMoving`. If the shape changed, also when no frame entry existed, send `ShapeAtRest(to)` once, with one view update,
   so that the window box and hit area follow without a frame. If nothing moves any more, disarm the frame entry.

### M4. Choosing the spring values (OVL-017, OVL-021)

On a `ShapeTarget`:

1. **Skip or snap.** If the kind is `Hover` (the only change is the hover growth of `notch-cards.md` coming or going) and Animations
   are off, ignore the message: there is no hover growth then. If the five values equal the current targets, nothing happens. If
   it is the first one after `Started`, or its kind is `Jump`, or Animations are off: set the targets and snap (M3 step 5), the
   lean spring to 0.
2. **Kind**, carried by the message. Apart from `Jump` it is the first that applies: `Hover` for the hover growth; `ToSlim` if `ears` is 0 (the slim bar); `OpenHeightOnly` if the notch was
   open and stays open with the same `w`, `r` and `scale`; else `Normal`.
3. **Grow or shrink** (for `Normal` and `OpenHeightOnly`): grow when `w * h * scale^2` of the new target exceeds
   `width.value * height.value * scale.value^2` of the springs now, else shrink.
4. **Table** (response s / damping):

   | Spring | Grow | Shrink | To slim | Hover |
   | --- | --- | --- | --- | --- |
   | width | .34 / .63 | .30 / .73 | .30 / .78 | .28 / .62 |
   | height | .38 / .60 | .33 / .75 | .27 / 1.0 | .30 / .62 |
   | radius | .36 / .64 | .30 / .75 | .30 / 1.0 | .28 / .65 |
   | ear | .34 / .68 | .28 / .85 | .28 / 1.0 | not changed |
   | scale | .36 / .63 | .30 / .74 | .30 / .82 | .28 / .62 |

   The Hover column serves both ways, growing and going back. `OpenHeightOnly` uses the Grow or Shrink column with the damping
   of height replaced by 1.0. The shape target never touches the lean spring, whose values are always .18 / .65 (M7.3).
   Retarget each spring with its row (M2), send `ShapeMoving`, then M3 step 1.
5. **Pulse** (OVL-021), only with Animations on and the notch not open. A peek pulses when a new pop-out takes the slot while the
   shown state already was the peek: kick width by 28, height by 16, scale by .08. A volume change pulses when `VolumeChanged`
   arrives while the shown state already was the volume view: 16, 10, .04 (px/s and scale per second). Kicks use width .30/.58,
   height .32/.58, scale .30/.58. The state does not change, so no view pops again; the new 3 s of the peek are `notch-cards.md`'s.

### M5. View transitions (OVL-018)

A tween changes one property of one view from `from` to `to` in `ms` after `delay_ms`, by a curve. Rules:

1. A new tween on the same `(view, property)` replaces the old one; its `from` is the value the old one reached, so reversing never
   jumps.
2. A tween with `delay_ms = 0` sets `from` at once. During the delay the value stays at `from`.
3. Each frame: `t = min(1, (now - start - delay) / ms)`; before the delay nothing changes; at `t = 1` the value is `to` and the
   tween is removed.

What starts them, read from the difference between the last and the new `NotchView`:

- The shown state changed: **Hide** on `State(old)`, **Show** on `State(new)`. A show is *reversing* when the opacity of
  `State(new)` is above 0 at that moment.
- The state stays open and the page changed (home, a tool page, the large clock, between any two): **page switch** on `Page`.
- The state stays open on home and the main content changed between player and clock: **cross-fade** on `Main`.

Timings, in ms (closed view / open view):

| Change | Property | From → to | Length | Delay | Curve |
| --- | --- | --- | --- | --- | --- |
| Show | opacity | current → 1 | 180 / 220 | 95 / 35; 0 when reversing | quadratic ease-out `1 - (1-t)^2` |
| Show | scale | .84 / .91 → 1; when reversing from the current value | 420 / 480 | 95 / 0; 0 when reversing | Bouncy |
| Hide | opacity | current → 0 | 100 / 110 | 0 | quadratic ease-in `t^2` |
| Hide | scale | current → .9 / .95 | 150 / 190 | 0 | quadratic ease-in |
| Page switch | opacity | .15 → 1 | 180 | 0 | quadratic ease-out |
| Page switch | offset y | 12 → 0 px | 340 | 0 | Bouncy |
| Player ↔ clock in the open notch | opacity | cross-fade | 220 | 0 | quadratic ease-out |
| Player ↔ clock in the open notch | offset y | 10 → 0 px | 360 | 0 | Bouncy |

The open view scales from its top centre, all other views from their middle. A hidden view takes no room (its layout size is 0 when
its opacity reaches 0); then its scale tween ends and its scale is 1. A hide of a view already at opacity 0 does nothing. For a
peek replacing the clock, show waits 95 ms while hide takes 100 ms from full opacity, so both are never fully opaque together.

**Timed curves.** A curve is a unit-time spring from 0 to 1 with damping `d`: Bouncy `d = .64`, Snappy `.58`, Smooth `1`. With
jelly on, a `d < 1` is replaced by .25; in every other case `d` is softened (M8) and then clamped to .3 .. 1. `omega = 9.23` for `d >= 1`, else
`ln(1000 / sqrt(1 - d^2)) / d`. Value at `t` (0 at `t <= 0`, 1 at `t >= 1`): for `d >= 1`, `1 - exp(-omega t) (1 + omega t)`;
else with `wd = omega sqrt(1 - d^2)`, `1 - exp(-d omega t) (cos(wd t) + d omega / wd sin(wd t))`. Curves are made again when a
motion setting changes.

### M6. Unfolding rows (OVL-018)

When the shown state becomes the open notch and `State(Open)` had opacity 0, each `Row(i)`, `i` = 0 .. 6, gets an offset tween: it
starts `min(8 + 5i, 34)` px higher and moves to 0 in 480 ms, Bouncy, delay `i * 14` ms. The UI counts the parts that show, from
top to bottom, with one running number `n`, and draws part `n` with the offset of `Row(min(n, 6))`:

- on home: the tool bar is one part; each row of the sections is a part (in the clock section each of its lines); each part of the
  status section is a part;
- on a tool page: the bar, the page, then the status parts;
- in the large clock: each of its lines.

Of the section rows and clock lines only the first eight move; the bar, a page and the status parts always move. Reopening in the
middle of a motion starts each row from where it is now (rule M5.1); offsets are replaced, never added.

### M7. Jelly (OVL-020, DSN-032, HUB-012)

`Jelly` (default false) is a hidden switch. With it on:

1. `jelly_scale = 1.6` for every spring response; `soften(d) = .15` for `d < 1`; `min_damping = .15`; timed curves with `d < 1`
   use .25. Damping 1 or more stays as it is, so closing onto the edge stays calm. Jelly overrides `Bounce` and `BounceLevel`.
2. **Jiggle.** On a left click on the open notch that no control took: kick width by 500, height by -300, scale by .5, with
   the kick values of M4 step 5. The targets do not change, so the notch ends at the same size.
3. **Lean.** During a drag `overlay-window.md` sends `Lean { target_px }` with `target_px` already clamped to -18 .. 18; the lean
   spring moves to it (.18 / .65), and to 0 at the end of the drag. Drawn: `limit = clamp((box_w - w) / 2 - 10, 0, 18)`,
   `lean = clamp(spring value, -limit, limit)`; the drawn height is `h * (1 - min(|spring value| / 225, .08))`, not below the
   least height of M3 step 3; outline and content together are sheared horizontally, top edge fixed, so that the bottom edge moves
   by `lean` px. The hit area is not sheared. Switching `Jelly` off puts the lean spring at 0.
4. **The Holm window** (HUB-012) wobbles. The UI runs this (M10) with two springs that rest at 0, *tilt* (response .34, damping
   .65) and *squash* (.29, .65), with the jelly values of step 1 (rest tolerances .01 / .05). Each push has a strength `(a, b)`:

   | Push | `a` (tilt) | `b` (squash) |
   | --- | --- | --- |
   | left button released anywhere in the window, at `x` of its width `W` | `clamp(x / W - .5, -.5, .5)` | 1 |
   | page change | 0 | .6 |
   | *Apply* | 0 | .8 |
   | the active window moved by `dx`, `dy` px since the last move report | `clamp(-dx / 8, -1, 1)` | `clamp((dy + abs(dx) / 4) / 10, -1, 1)` |

   A push sets the tilt velocity to `clamp(v + 25 a, -35, 35)` and the squash velocity to `clamp(v + 24 b, -34, 34)`; `(0, 0)`
   does nothing. Each frame draws, about the middle of the window: shear angle `9° * tanh(tilt)`; `q = .15 * tanh(squash)`;
   height scale `1 - max(0, q)`; width scale `(1 + min(0, q)) * W / (W + abs(tan(angle)) * H)`. The content shrinks by what the
   shear adds, so nothing is cut off and the window needs no extra room. While a question shows, or jelly or Animations are off,
   or the window closes (the window's state comes from fact `HubWindow`, `hub.md`), both springs snap to 0 and no push counts.
5. **The hidden switch.** The hub's core keeps the letters typed on the General page outside a text field, while no question or
   dialog shows. A letter `a` to `z` (Shift and capitals make no difference) is appended, the last five are kept, and when they
   read `jelly` the row "shi lwk jelly" with the help "Adds a jelly wobble." shows (`JellyShown`). A letter with Ctrl, Alt or
   Win, any other key, a page change, a question and losing the focus empty the letters. While `Jelly` is on, the row always
   shows; while it is off, each newly opened hub hides it. The setting is not synced (it stays on this computer).
6. Nothing wobbles with `Animations` off.

### M8. Motion settings (OVL-019)

1. **`Animations`** (default true). Off (the value in force, step 4): springs and tweens snap whenever they would start (M3
   step 5), view changes complete in one frame, no hover growth, no pulse, no jiggle, no wobble, and neither the ring arc nor the
   dot runs. GIFs, winter motion, Verity and the fades of a hidden notch stop in their own documents, which hear
   `AnimationsInForce`. The fades of a hidden notch are not tweens of this document: `overlay-window.md` sends
   `NotchView.fade { to, ms }`, which the UI draws as the opacity of the whole picture with cubic ease-out; with `Animations` off
   it is at once.
2. **`Bounce`** (default true) and **`BounceLevel`** (default 1; menu Subtle .5, Normal 1, Lively 1.5; clamped to 0 .. 1.5).
   `bounce = Bounce ? BounceLevel : 0`. `soften(d) = d` for `d >= 1`, else `max(.25, 1 - (1 - d) * bounce)`; `min_damping = .25`.
   So `Bounce` off gives damping 1: no overshoot. The level menu is enabled only while `Bounce` is on.
3. A changed `Bounce`, `BounceLevel` or `Jelly` applies to the next retarget and makes the timed curves again; a running motion
   finishes with its old values. A change that turns Animations off snaps everything at once (M3 step 5).
4. **Reduced motion.** The value in force is `Animations`, except while the system wishes reduced motion and `MotionChosen` is
   false: then it is off. The stored `Animations` is not changed, and the `Animations` switch in the hub and the notch menu shows
   the value in force, so one flip turns motion on. `MotionChosen` becomes true when the user of this computer changes the switch
   (*Apply* or the menu, also by *Reset to defaults* followed by *Apply*), and from then on the stored value alone counts. A value
   that arrives by account sync or was written by old Holm does not set it.

### M9. When drawing stops (OVL-030)

1. Frames exist only in state Moving (M3). At rest no `Overlay(Frame)` entry exists.
2. Continuous animations, only while their cause holds and `Animations` is in force:

   | Animation | Driven by | Runs while | Stops also |
   | --- | --- | --- | --- |
   | Equalizer | `media.md` (E1 to E3): `Media(Equalizer)` every 40 ms, its conditions | there | music pauses |
   | AI ring arc | `Overlay(AiRing)` every 33 ms (30 pictures a second); each step adds `360 * dt / 1.4 s` to `ring_turn`; redraws only its 20 x 20 px | `AiWorking`, the notch is closed and `Shown`, and `NotchView.rings` is not empty (so not slim, not with the rings off) | the session ends, fullscreen |
   | Dictation dot | a tween on `Dot` that runs on the frame entry: opacity 1 → .35 → 1, 550 ms each way, curve `(1 - cos(pi t)) / 2`, each end starting the next | the shown state is "Listening" and the notch is `Shown` | listening ends; the dot is then 1 |
   | Verity, winter | `winter-and-verity.md` | there | there |

3. Refreshes that are not animations and belong to other documents: the open notch every 500 ms while open, the idle clock once a
   minute, a timer, call or countdown text when its shown second changes, a live Focumon session every 500 ms.
4. Releasing unused memory at rest (UPD-015) is not built.

### M10. Animations the UI runs

These depend only on the UI's own state. They use the springs and curves of `holm-view`, `NotchView.feel` or `HubView.feel`,
`dt` clamped as in M3, and the toolkit's frame callback, which is asked for only while one of them runs.

- **Pressed icon** (OVL-018): previous, play and next (open notch and large clock) and the large clock's pin and customise
  buttons: scale .90 → 1 in 280 ms, Snappy, on the click. Nothing with `Animations` off.
- **Switch knob** (HUB-005): slides in 240 ms by back ease-out, `1 - p^3 + p sin(pi p)` with `p = 1 - t`. Bounce settings do not
  change it; at once with `Animations` off.
- **Wobble of the Holm window**: M7.4.
- **Cover wash** (MED-006; when it shows is `media.md` C3): opacity, a new wash over the old one in 700 ms, sine ease-out; to
  none in 500 ms, linear; at once with `Animations` off. It runs here, not as an M5 tween, because only the UI draws the wash
  and the core needs no new view for it.

**State table** of the motion as a whole (Resting R, Moving M):

| State \ Event | `ShapeTarget` changed | `ShapeTarget` same | view change | pulse / jiggle | `Timer(Frame)` | last thing settles in a frame | `Resumed` | Animations turned off | other setting changed | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| R | M4; arm frame; → M (snap: stays R, M3 step 5) | nothing; R | start tweens; → M (off: set ends, R) | kicks; → M (off: nothing) | cannot happen (no entry); if a late one comes, ignored | — | nothing; R | nothing; R | stored for next motion; R | nothing |
| M | retarget, keep speed, send `ShapeMoving`; M | nothing; M | replace tweens; M | add kicks; M | step (M3); M | disarm; → R | snap all; → R | snap all; → R | stored; running motion ends with old values; M | disarm; frames end with the program |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | When tried again |
| --- | --- | --- | --- | --- |
| M3 | the main thread is late (busy computer, sleep) | one larger step; `dt` is at most 50 ms, so no jump past the target that a normal motion would not make | all spring state | next frame |
| M3 | a frame is presented late or fails (`overlay-window.md` F6) | the last picture stays | motion goes on in time | next frame |
| M2 | a value becomes not a number or infinite (a broken setting reached a formula) | the notch snaps to its target | target | the setting is clamped by `storage.md`; the spring is snapped and `motion-bad-value` goes to `diag.log` once per run |
| M8 | the system offers no reduced-motion wish | nothing; `Animations` counts alone | | read again at next start |
| M3 | Windows refuses the finer timer resolution | frames may come up to about 15.6 ms late; motion still ends at its target | | with the next motion |
| M7 | jelly is on and the notch is clicked many times | the wobble grows by each kick and still comes to rest; kicks add speed, targets stay | | |

No error here loses data: motion holds no data that outlives the run.

## Limits

| What | Value | Source |
| --- | --- | --- |
| Box width of the outline | at least 560 px | OVL-002, `overlay-window.md` |
| Ear | 10 px, 0 slim | OVL-002 |
| Step time | 1 .. 50 ms | OVL-017 |
| Response | at least .05 s, times 1.6 with jelly | OVL-017, OVL-020 |
| Damping | .25 (jelly .15) .. 1.5 | OVL-017, OVL-019 |
| Timed curve damping | .3 .. 1 (jelly .25) | OVL-018, OVL-019 |
| Bounce level | 0 .. 1.5 | OVL-019 |
| Rest tolerance, position / speed | width and height .25 / 3.0; radius .15 / 2.0; ear .1 / 1.5; scale .0008 / .015; lean .08 / .5 | OVL-017 |
| Least height while moving | 12 px, 1 px slim | OVL-017 |
| Frame period | one refresh of the screen, 16 ms if unknown | conflict 1, *proposal* |
| Unfolded section rows | 8 | OVL-018 |
| Lean | -18 .. 18 px; squash at most 8 % | OVL-020 |
| Hub wobble | tilt 9°, squash 15 % | DSN-032 |
| Jelly rest | within 10 s of a move from 0 to 100 at .36 / .64 | OVL-020, DSN-032 |
| Equalizer, AI ring, dictation dot | 40 ms, 33 ms, 550 ms each way | OVL-030, architecture 3.5 |

## Windows and Linux

The springs, curves and tables are the same on both systems and live in `holm-view`, so both draw the same pictures.

- **Windows:** the plain wait can be up to about 15.6 ms late, so while the frame entry exists the scheduler raises the timer
  resolution (`events-and-effects.md` rule C.11). The reduced-motion wish is the system's "Animation effects" setting.
- **Linux:** `poll` in milliseconds is enough; no extra step. The reduced-motion wish is read from the desktop's settings portal
  where one is offered (`platform-linux.md`); where none is offered, `ReducedMotion` is never sent and the switch counts alone.
- The refresh rate of the notch's screen comes with the screen list on both; where a system gives none, 16 ms.

## Tests

| Acceptance line | Test | Needs a real system |
| --- | --- | --- |
| OVL-002: idle notch 150 wide, 170 at the top, 30 high, 15 px corners | unit test of `outline` against these numbers; picture comparison of `ci.md` | the picture only |
| OVL-017: opening overshoots the width and settles on it exactly | step a spring from closed to open sizes at 16 ms; assert max > target and final == target | no |
| OVL-017: closing half way reverses without a jump | retarget in the middle; assert value continuous and velocity unchanged at the switch | no |
| OVL-017: the spring step is exact | compare `step(a) ; step(b)` with `step(a + b)` for all three damping cases, within 1e-9 | no |
| OVL-018: peek and clock never both fully opaque | run the tweens of a peek replacing the clock in 1 ms steps; assert not both opacities 1 | no |
| OVL-018: animations off completes in one frame | assert a view change gives a final view update in the same call and no frame entry; a larger `ShapeTarget` gives `ShapeAtRest` and no `ShapeMoving` | no |
| OVL-018: open, close, open within 300 ms rests with every row in place | drive the events; at rest assert every row offset is 0 | no |
| OVL-019: `Bounce` off, width and height never exceed their targets | open with bounce 0; assert values <= target throughout | no |
| OVL-019: reduced motion and the switch never touched: changes in one frame | fake `ReducedMotion(true)`, `MotionChosen` false; assert snap; then `Hub::Apply` with `Animations` true; assert it moves | no; the platform report needs both systems |
| OVL-020, DSN-032: jelly passes 150 on a 0 → 100 move at .36 / .64 and rests within 10 s | spring test | no |
| OVL-020: jelly click wobbles and ends at the same size | click with no target on the open notch with jelly; assert motion, then final size == before | no |
| OVL-021: a second peek pulses once and restarts the 3 s | a second peek while one shows gives one kick and no new pop; the 3 s is `notch-cards.md`'s test | no |
| OVL-030: idle untouched 10 s with no AI session: no frames | after rest assert no `Overlay(Frame)` entry; count frames in the measurement job of `ci.md` | the count, yes |
| OVL-030: music pauses, equalizer stops; AI session ends, ring and frames stop | assert `Overlay(AiRing)` is disarmed on `AiWorking(false)`; the equalizer is `media.md`'s test | no |
| a second `ShapeTarget` during a move sends `ShapeMoving` again | core test | no |
| HUB-012: the wobbling window is never cut off | numbers test of M7.4: sheared and scaled width and height never exceed `W` and `H` | no |
| HUB-012: j-e-l-l-y shows the switch; Ctrl+J then e-l-l-y does not; with jelly on the switch shows on reopening | UI test of the General page | no |
| DSN-032: jelly 0 → 100 passes 150, rests in 10 s | same spring test as OVL-020 | no |

## Not in this document

- Which view shows, the sizes of each state (OVL-008), hover and open delays, the slim bar, the closing rule: `notch-cards.md`.
- The window box, hit area, presenter, drag itself and fullscreen hiding: `overlay-window.md`.
- The scheduler, its tolerances and the wake-up budget: `events-and-effects.md`.
- Verity, winter scenes and their frames: `winter-and-verity.md`. The equalizer's bars: `media.md`. The ring's content: `ai-usage.md`.
- The hub's pages and the General page layout: `hub.md`. Settings on disk and their clamps: `storage.md`.
- Separate `animate` and `hover` flags on `ShapeTarget`: the one `kind` of `notch-cards.md`, with `Jump`, says the same with
  fewer parts.
- Left open: the frame period on fast screens (conflict 1).
