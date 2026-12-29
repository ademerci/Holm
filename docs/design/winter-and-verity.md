# Winter and Verity

Conflicts for the planner:

1. **Random numbers.** Verity's rests, blinks, yawns and hops and the start places of the snow are random. One small
   non-cryptographic generator in a private file of `look` (`crates.md`) makes them: 64-bit SplitMix, seeded once per run
   from the first 8 bytes, little-endian, of the `Seed` of `Started` (`events-and-effects.md`), so tests fix it. A number
   in 0..1 is the top 53 bits of a draw times 2^-53, and a range a..b is a + that x (b - a). The order of draws is not
   part of this design; the accepted pictures of the self-test follow the code. It is never used for keys, codes or
   anything secret (those come from `crypto.md`).
2. **The date check.** DSN-025 says the date is checked every minute, and twice a second while the notch is open. The
   refresh timer of the open notch is heard only by `notch-cards.md`. This document arms one timer for the next instant at
   which something changes (W1) and works the day out again on `Resumed` and `ClockChanged`. What the user sees is the same.

## Purpose

Verity is a small yellow ball with a face who lives in the notch when the user lets her in; she has moods, moves around
free space, can be petted, thrown and fed, and reacts to messages, loud volume and achievements. In December, Holm
decorates the notch and the Holm window with snow, lights, a village, hats and other winter touches, each with its own
switch. Both are pure decoration: they must cost nothing while they are not seen. Winter drawings never take a click.
Verity resting on her floor covers no control; while she is lifted, hops back or walks to a cookie, her own box lies over
a control for that moment and takes its clicks (as 2.10.1).

## Features

| ID | Explained in |
| --- | --- |
| DSN-016 | *State* (switches, `VerityFedAt`), steps V1 and V2 |
| DSN-017 | step V3 (mood rule) |
| DSN-018 | step V4 (face) |
| DSN-019 | step V5 (closed notch) |
| DSN-020 | step V6 (roaming the open notch) |
| DSN-021 | steps V7 to V9 (pet, throw, feed) |
| DSN-022 | step V10 (reactions) |
| DSN-023 | step G1 (greeting over the clock) |
| DSN-025 | steps W1 to W3 (when winter runs, the switch bits) |
| DSN-026 | step W6 (snow, snow edge, lights) |
| DSN-027 | step W7 (village, countdown) |
| DSN-028 | step W8 (sparkle, sleigh) |
| DSN-029 | step W9 (music colours, frost, ribbon, candle) |
| DSN-030 | step W10 (hats) |
| DSN-031 | step W11 (paw prints, snowball) |
| HUB-014 | step W4 (the Winter page) |

All numbers, colours and outlines of the drawings are in *Drawing measures* of `docs/features/designs.md`; this
document does not repeat them and names the paragraph each step draws from.

## State

Everything lives in `holm-core`, area `Look`, in one value `Decor` with two parts, `Verity` and `Winter`.

| What | Type | Owner | On disk | At the end of the program |
| --- | --- | --- | --- | --- |
| Verity switch | `ShowVerity: bool`, default false | `storage` (settings) | `settings.json`, synced | kept |
| Verity in the closed notch | `VerityInClosedNotch: bool`, default false | `storage` | `settings.json`, synced | kept |
| Last meal | `VerityFedAt: Option<Wall>` (local time through the zone of `events-and-effects.md`; disk form: `storage.md`) | `Verity` | `settings.json`, not synced | kept |
| Achievement `verity` | unlocked or not | `hub` (achievements) | `achievements.json` | kept |
| Winter bits | `WinterFeatures: i32` (a set of bits, signed as in `formats-files.md`), default 65519 | `storage` | `settings.json`, not synced | kept |
| Logo hat | `WinterSidebarHat: bool`, default true | `storage` | `settings.json`, not synced | kept |
| Sleigh day | `WinterSleighSeen: Option<Date>` | `Winter` | `settings.json`, not synced | kept |
| Verity's body | `Body { x, lift, vx, vy, angle, squash, facing, phase: Phase, landed: Ms /* since the last landing, 1 s at the start */, clock: Ms /* sum of all ticks, for breathing and the dancing beat */ }` (S1); `x` is her middle from the left of the floor, `lift` her height above it, up positive | `Verity` | no | lost; kept while she is not seen |
| Floor | `Option<Floor { width, controls: Vec<(left, right)> }>`, last reported by the UI (V6) | `Verity` | no | lost |
| Pointer | last place over the open notch, last drag sample and speed, press point | `Verity` | no | lost |
| Verity's mood | `Mood` (S2), worked out, never stored | `Verity` | no | lost |
| Cue | `Option<(Cue, until: Mono)>`: Surprised, Cheer, Yawn; a new one replaces the old | `Verity` | no | lost |
| Hearts, last pet | `Option<until: Mono>`, and the pet's `Wall` time | `Verity` | no | lost |
| Next blink, yawn, closed hop | `Option<Mono>` each, none while the condition does not hold (V11) | `Verity` | no | lost |
| Running closed hop | `Option<start: Mono>`; it never touches the body | `Verity` | no | lost |
| Print mark | `Option<x>` (W11) | `Verity` | no | lost |
| Cookie | `Option<Cookie { x, height, speed }>`, at most one; kept until eaten | `Verity` | no | lost |
| Paw prints | up to 6 `(x, y, born: Mono)` | `Verity` | no | lost |
| Snowball | `Option<(start: Mono, from, direction)>` | `Verity` | no | lost |
| Last volume seen | `Option<u8>` (muted counts as 0), none after the start | `Verity` | no | lost |
| Facts of other areas | last value of each fact of *Inputs*. Before the first: no music, weather unknown, Animations on, notch `Elsewhere`, Holm window closed | `Decor` | no | lost |
| Winter day | `WinterDay` (S3), worked out from the local date | `Winter` | no | lost |
| Flakes | 44 `Flake { x, y, speed, phase, size }` for the notch and 44 for the Holm window, made once per run; `seen: Ms` per surface | `Winter` | no | lost |
| Sparkle, sleigh | `Option<start: Mono>` each; the sparkle's picture time is taken from the local clock (W8) | `Winter` | no | lost |
| Random generator | SplitMix 64 bits (conflict 1) | `Decor` | no | lost |

The member `Verity` of old settings files is an unknown member and is never read (DSN-016, `storage.md` S3 step 7).

**S1 `Phase` of Verity's body:** `Resting { t, rest }`, `Hopping { from, to, t }`, `Somersault { t }` (this is the
"leap"), `Held`, `Flying`, `Eating { t }`. `t` is the time spent in the phase, added up by ticks (at most 0.1 s each), so
it stands still while no tick runs. At the start of a run she is `Resting` for 1 s, looks ahead and faces right. Dancing, sleeping and going to the cookie are not phases: they are what
`Resting` and `Hopping` do under the mood or with a cookie on the floor (V6).

**S2 `Mood`**, first that fits (DSN-017): `Happy` (2.5 s after a pet), `Dancing` (music plays), `Asleep` (23:00 to 6:59),
`Hungry` (8 h or more since `VerityFedAt`), `Awake`.

**S3 `WinterDay`:** `Off`, `December`, `NewYearMinute` (1 January 00:00:00 to 00:00:59 local time).

## Inputs and outputs

All types are those of `events-and-effects.md`; this document owns the `Look` enums together with `look.md`. No area reads
another area's state: what comes from elsewhere arrives as a fact. Settings are read from the core's loaded settings, and
a change arrives as `SettingsChanged`.

**Events and intents in**

| Message | Sent by | Used in |
| --- | --- | --- |
| `System(Started)` | program | V1, W1 |
| `System(Timer(Look(VerityTick)))` | main loop | V3 to V11 |
| `System(Timer(Look(DecorStep)))` | main loop | W1, W7, W8, G1: the next instant a still picture changes |
| `System(Timer(Look(DecorFrame)))` | main loop | W6 to W11, while a moving decoration is seen |
| `System(Resumed)`, `System(ClockChanged)` | platform | V3, W1: mood, winter day and timers are worked out again at once |
| `Ui(Look(Floor(Option<Floor>)))` | UI, after a layout pass whose result differs from the last one sent (it lays the floor out while `DecorView.verity_room`) | V6: width of Verity's row or seat and the left and right of each control in it (V2), in that row's layout px, before the notch's scales; none while no row or seat is laid out |
| `Ui(Look(VerityPointer(Moved(Option<(x, lift)>), Pressed(x, lift), Released, Lost)))` | input | V6 to V8. `x` from the floor's left and `lift` of the pointer above the floor line, up positive, in the same px as `Floor`. `Moved(Some)` for every movement over the open notch and, while the button pressed on her is down, anywhere; `Moved(None)` when the pointer leaves with no such button down. `Pressed` only for the left button on her box; the UI keeps that press to itself (no `Notch::Pressed`, no `Notch::Clicked`), so it neither drags the notch nor wobbles it. `Released` when that button comes up; `Lost` instead when the pointer capture ends without it |
| `Ui(Look(VerityMenu(FeedVerity or PetVerity)))` | menu on her box | V7, V9 |

**Facts in**

| Fact | Raised by | Used in |
| --- | --- | --- |
| `NotchSpot(Open, ClosedRoom or Elsewhere)` | `notch-cards.md` | V2, V5, W5, W8. `Open`: the open notch is on screen. `ClosedRoom`: the closed notch is on screen in a view with room for her (V5) |
| `MusicPlaying(bool)` | `media.md` (also with *Media controls* off) | V3 |
| `VolumeLevel { level, muted }` | `media.md` | V10 |
| `MessageHeard` | `notch-cards.md` | V10 |
| `AchievementUnlocked(id)` | `hub.md` | V10 |
| `WeatherCondition(Option<kind>)` | `tools-outside.md` | W6 |
| `HubWindow(state; minimized)` | `hub.md` | W5 |
| `AnimationsInForce(bool)` | `motion.md` | all steps that move |
| `SettingsChanged(names, origin)` | `hub.md`, `account-sync.md` | V1, W3 |
| `ProfileNameChanged` | `friends.md` | G1 |

**Effects and facts out**

| Message | Target | When |
| --- | --- | --- |
| `Setting::Set` of `VerityFedAt` or `WinterSleighSeen` (`storage.md` S3; it adds the `Disk::Save`, due 0) | core, then `Disk` | V1, V9, W8 |
| fact `Counted("verity", 1)` | `hub.md` | V1 |
| fact `WinterColours(bool)`: December and bit 12 | `media.md` | W9: once at start, then on each change |
| view update `Look(DecorView)` | `Ui` | every batch in which something drawn changed |

`DecorView` holds what the painter draws, and only from it the painter (`view-models.md`) draws. Lengths are in the
layout px of the floor or surface; light or dark colours are the painter's, from the design.

```rust
struct DecorView {
    verity_room: bool /* `ShowVerity`, floor or not: the UI lays out her row or seat and keeps the 44 px free (V2) */,
    verity: Option<VerityView>, cookie: Option<(f32 /*x*/, f32 /*height*/, f32 /*left, 1 to 0*/)>,
    prints: Vec<(f32 /*x*/, f32 /*y above floor*/, f32 /*age, 0 to 1*/)>, snowball: Option<(f32, f32)>,
    greeting: Option<Text>, countdown: Option<Text>, village: bool,
    notch: Option<SceneView>, window: Option<SceneView>,          // the two surfaces of W5
    sparkle: Option<Sparkle /* Still, or At(seconds since 00:00:00) */>,
    sleigh: Option<Sleigh /* Still, or At(progress 0 to 1) */>,
    logo_hat: bool, frost: bool, ribbon: bool, candle: bool,
}
struct VerityView {
    closed: bool, x: f32 /* not used when closed */, lift: f32, angle: f32 /* degrees */, squash: f32, gaze: f32 /* -1 to 1 */,
    eyes: Eyes /* Open, Shut, Round, Happy */, mouth: Mouth /* Smile, Pout, Oh, Yawn(open), Chew(c), OpenSmile */,
    zzz: bool, hearts: Option<f32 /*0 to 1 of 1.4 s*/>, hat: bool, hint: Text,
}
struct SceneView { flakes: Option<Flakes { all: [Flake; 44], n: u8, t: f32 }>, edge: bool, lights: bool }
```

The painter knows each surface's size, so it applies the formulas of W6 and the sleigh's x; the core needs no surface size.
`verity_room` is what breaks the circle of switch, row and floor: it comes first, the UI lays the row or seat out and sends
`Floor`, and only then is `verity` filled for the open notch.
`Still` is the picture with Animations off: stars with arms 3.1 px, the sleigh with its x at 72 % of the width and y = 2.

## Steps

### Verity

**V1. Switching on and off.** Verity is shown if `ShowVerity` is true; she is small in the closed notch only if
`VerityInClosedNotch` is also true (the second switch alone shows nothing). When the user switches `ShowVerity` on at this
computer (`SettingsChanged` with origin `User`): send `Counted("verity", 1)` (the hub caps it at 1, so it unlocks once),
and if `VerityFedAt` is none set it to now and save ("arrives fed"); a value is kept. A `ShowVerity` that arrives by sync,
or is already on at `Started`, shows her in the same batch and does neither: if she was never fed, `VerityFedAt` stays none
and she is not hungry until her first cookie (V3). Switching off removes her, the cookie, prints, print mark, snowball, cue,
hearts and `Happy`; only her `x` and facing are kept for this run. Her body becomes `Resting` (rest 1 s), on the floor,
upright, so switching on again starts no half-done hop or meal.

**V2. Where she is.** In one place at most. Open: `NotchSpot(Open)` and a `Floor` (30 px, V6). The UI lays her floor out
while `ShowVerity` is on. While the player shows, it is a seat 44 px wide, the last column of the player's head row (cover,
title and artist, seat), centred in its height. Else it is the whole tool row, on home (unless the Start page hides it) and
on every tool page; the texts beside the clock on that row (time and weather) then keep 44 px free to their left (8 px with her off). A view with
neither has no floor. The row or seat is at least 32 px high; her floor line is 2 px above its bottom. The controls of
`Floor` are every visible item of that row, texts such as the clock and weather included, not only buttons; the seat has
none. She is drawn over the row and may rise above it (lift, cookie) without reserving room; only her own box takes clicks: in the open notch a 30 by 30 square, centred on `x`, its bottom `lift` above the
floor line. The ball is drawn centred on the bottom of the box (82 % of it or all, V4); the box takes press, menu, hint and
hand cursor, and a hat that sticks out of it takes none. Closed: `NotchSpot(ClosedRoom)` and both switches (16 px, V5). Else nowhere. The first
time in a run that she gets a floor, her middle is put 30 px from its right end, then moved into the *range* (V6) of the
nearest free stretch. Later she is where she was: phase, cookie and motion stand still while she is not in the open notch and
go on when she is back. `Floor(None)` keeps the last floor: it is the "old floor" of the *State table* for the next one.

**V3. Mood.** Worked out by S2 at every `VerityTick`, on `Resumed`, `ClockChanged`, `MusicPlaying`, a pet and when she
becomes seen. A pet whose `Wall` time is later than now does not count. With `VerityFedAt` none she is not hungry. While
she is seen, from 21:00 to 22:59 and `Awake` or `Hungry`, a yawn cue starts 8 to 28 s after that first holds, then every
25 to 55 s.

**V4. Face.** *Drawing measures*, DSN-018, from mood, cue and gaze. Gaze moves the eyes by gaze x 10 % of r and the mouth
by 60 % of that. Eyes, first that fits: *Cheer* `^ ^`; closed (asleep, blinking or a yawn cue); *Surprised*
round; else open. The "z" stays under any cue. Mouth, first that fits: *Surprised* the "o", *Yawn* the yawn; chewing while
she eats (also under *Cheer*); the filled smile under *Cheer* (the smile's curve, closed by a straight
line from its end to its start, filled and stroked); the pout; else the smile. Plus: closed eyes (asleep, blinking or yawning) are
a curve from .09r left to .09r right of the eye centre, ends .04 r below it, middle .1 r below; `^ ^` eyes span .1r each
side, ends .06r below, middle .1r above; the pout is shown only when hungry with no cue; the smile of *Cheer* is filled;
chewing is an ellipse (.2 - .06c)r by (.03 + .1c)r with c = |sin(3 pi t)|; a yawn is an ellipse .17r wide and
r x (.06 + .22 sin(pi p)) high, p the part of the cue gone; the "z" stands .75r right of her middle, at the top of her
box. Heart i (0 to 2) of size s = 14 % of her size has progress k = 1.4 p - 0.2 i (p the part of the 1.4 s gone), shows
while 0 < k < 1 with opacity 1 - k, at (middle + (i - 1) x .75r, top of the ball + .2 ball - .45 k size); it is the outline
from (0, .9s) by cubics over (-1.1s, .2s), (-.5s, -.6s) to (0, 0), then over (.5s, -.6s), (1.1s, .2s) back to (0, .9s).
The cookie is a disc of radius 4.5 x left (at least .15 of it) resting on its bottom, with chips of radius .2 of that at
(-.4, -.3), (.35, -.1) and (-.05, .4) radii from the centre. Asleep: eyes closed and a "z". Blinks of 140 ms come every 2.5 to 6.5 s, the first after 1.5 to 4.5 s, only
while `Awake` or `Dancing`. Cues last 1.6 s; *Cheer* also starts the hearts (the hearts time of *State*, 1.4 s; she does not turn
`Happy`); a yawn cue is ignored while asleep or happy. Hearts
last 1.4 s. Hearts and "z" only at a size of 24 px or more. With that size, or with the hat, the ball fills 82 % of her
box, else all. All of this also happens with Animations off, except that no hearts are drawn (they only rise).

**V5. Closed notch.** `notch-cards.md` owns the view choice and adds her 24 px (16 for her, 8 for the gap; its step 2.5);
`ClosedRoom` is true exactly when it does. So she is not there in the slim bar, nor beside a timer (running or paused), a
call, the volume or a pop-out. Beside the time she is the last item on the right; beside music she stands left
of the badge and equaliser. She takes no clicks and has no gaze. The painter places her in the closed notch's row and ignores `x`; her hop has its own time (*State*) and
leaves the body alone. With Animations on: only while `Awake`, a hop (22 % of the
ball, 0.5 s) first after 3 to 9 s, then every 5 to 13 s; while `Dancing`, two hops a second, 8 % high, squashed up to 6 %
on the floor. A reaction (V10) adds one hop; during a running hop it starts that hop again, and while she dances the dance
goes on and no extra hop shows. With p from 0 to 1 over a hop, lift = 4p(1 - p) x height; squash .14(1 - p/.15)
while p < .15, .14(p - .85)/.15 while p > .85, else -.07. Dancing, with t the seconds since closed dancing began: lift = |sin(2 pi t)| x height, squash .06(1 - |sin(2 pi t)|).

**V6. Roaming the open notch.** The free stretches are the floor's width minus each control widened by 4 px on both sides,
without stretches under 30 px. If none is left, the whole width is one stretch. The *range* of a stretch is the stretch
less 15 px at each end. She is *inside* a stretch while her middle is in its range (0.5 px to spare), else *outside*. Her
stretch is the one whose range is nearest to her middle. The places she picks and rests at are in its range, and a hop back
goes to the nearest point of that range; on the way there (a hop back, a drag, a flight)
her middle is only kept 15 px inside the whole floor width. With Animations on, each
tick moves her by the time since the last one, at most 0.1 s:
1. `Resting`, mood `Dancing`, no cookie, inside her stretch: she bounces on the spot, 9 px high every 0.5 s (beat p =
   frac(`clock` / 0.5 s), *State*).
2. Else `Resting`: with a cookie on the floor, she eats if her middle is within 2 px of it, else hops to it. Outside her
   stretch she hops back into it. Else, when the rest is over and the mood is not `Asleep`, one of: a somersault (15 %);
   else, half the time with the pointer over the notch and its place (kept inside her stretch) 17 px or more away, a hop
   there; else a random place in her stretch 34 px or more away (8 tries; none found: rest again).
3. `Hopping`: 0.42 s, 13.5 px high. `from` is her `x` when this hop starts and `to` the final target; `x` = from + facing x
   min(34, |to - from|) x p, linear, kept 15 px inside the floor. At landing, if the target is not reached, the next hop
   follows at once, without a rest; asleep and inside her stretch she stops instead. Every time she becomes `Resting`, after
   whatever phase or by a move of the floor, a new rest of 1.2 to 4 s is drawn (only the start of a run and V1 use 1 s).
4. `Somersault`: 0.8 s on the spot, one turn toward the side she last went, 16 px high.

With p from 0 to 1 over a hop, somersault or bounce beat, lift = 4p(1 - p) x height; the somersault's angle is
360 p^2 (3 - 2p) degrees toward that side. Breathing is squash .025 sin(2 pi t / 2.6). Squash s draws the ball (1 + s)
wide and (1 - s) high with its bottom in place.

Her lift is never above 16 px. Angles are in degrees. Squash (above 0 flat, below 0 tall): breathing 2.5 % every 2.6 s while resting, asleep too;
crouch 16 % in the first 12 % of a hop, then -7 %; somersault 20 % in the first 10 %, then -8 %; dancing 14 % in the first
15 % of a beat, else -6 %; held -10 %; flying -6 %; floor bounce 20 %; chewing 5 % times |sin(6 pi t)|; after a landing
20 % fading over 0.16 s. The landing squash and breathing add up, only while resting; in every other phase, and while she
bounces to music, the value of that phase alone counts. A floor bounce sets 20 % for that one tick. A landing is the end of
a hop or somersault or reaching the floor in flight. Gaze (V4): in a hop toward its side; else, resting and not asleep, toward the pointer, clamp((pointer x - x) / 80, -1, 1);
else ahead. Each tick gaze += (target - gaze) x min(1, 10 dt). With Animations off the gaze does not change (as 2.10.1). A turned body loses angle x min(1, 12 dt), the short way,
and is upright below 0.5 degrees.

With Animations off she does not move by herself (the user can still drag her, V8); face, blinks and yawns change. Turning Animations off puts her at
once upright on the floor in the nearest stretch, `Resting`, unless she is held: then she stays held until release (V8). A
cookie, falling or lying, is eaten at once in every case (V9).

**V7. Pet.** A click on her (press and release with less than 4 px of movement in either direction): `Happy` for 2.5 s and,
only with Animations on, three hearts, a somersault from the floor (not while held, flying or eating; it replaces a hop or
a somersault at once, starting again from the floor) and the snowball of W11. The bracket limits only the somersault: while
flying or eating she still gets hearts and the snowball. *Pet Verity* in her menu does the same without the somersault. The pointer resting on her
shows the hint "Verity: click to pet her, drag to throw her, right-click to feed her", in the user's language, as any other
tooltip (`widgets-and-text.md`), with the hand cursor.

**V8. Drag and throw.** 4 px or more in either direction with the button down makes her `Held`: `x` follows the pointer's
`x`, kept 15 px inside the floor's width, and `lift` is the pointer's lift - 12.3 px (.41 of her size: her bottom is that far
under the pointer), kept 0 to 16 px. Her drag speed starts at 0 and is measured on the pointer, not on her clamped place.
The first sample is the press; every later movement, once she is held, becomes the new sample, and one that comes more than
5 ms after the sample before it sets the speed to half the old speed plus half of distance over time. A movement 5 ms or
less after the stored sample moves her but does not replace the sample, so two movements in one batch (one `now`) lose no
distance. On `Released` it is used,
limited to 900 px/s sideways and 600 up or down; if the last movement (stored as a sample or not) is more than 80 ms old, or on `Lost`, it is 0
(dropped). `Flying`: gravity 900 px/s², middle kept 15 px inside the whole floor width (not the stretch), side bounce 0.6,
bounce off the 16 px top 0.3. On reaching the floor: falling faster than 150 px/s she bounces with 0.45 of that speed and
keeps 70 % of the sideways speed; else she stops at once, `Resting` if inside a stretch, else hopping (V6 step 3) to the
nearest one. Each tick, in this order: x += vx dt, lift += vy dt, vy -= 900 dt, angle += (vx dt / 15) x 180 / pi (she rolls), then walls,
top and floor. She comes upright afterwards (V6). With
Animations off there is no flight: on release she is put at once on the floor in the nearest stretch.

**V9. Feed.** Right-click on her (not while held) opens a menu with *Feed Verity* and *Pet Verity*; the notch stays open while it shows
(`Menu::Opened` of `notch-cards.md`; the program sends `WindowShowing` for the menu, `overlay-window.md`). *Feed Verity*, with no cookie out: a 9 px cookie starts 46 px above the floor, 20 to
50 px beside her toward the middle of the floor, then kept in the range of her stretch (V6), so that she can always reach
it (on the seat this can be next to nothing).
It falls with speed += 540 dt, height -= speed x dt (about 0.4 s). If a new `Floor` leaves the cookie outside the
range of every stretch, it moves to the nearest point of the range of her stretch. Once it lies and she is `Resting`, V6 step 2 applies; this comes before dancing and
sleep. `Eating` lasts 1.6 s; the part left is `left` = 1 - t / 1.6, drawn as at least .15 (V4), so it stops shrinking at
1.36 s. Then: cookie gone, `VerityFedAt` = now, saved, cue *Cheer*. With
Animations off she eats at once: save and cheer in the same batch. A second *Feed* while a cookie is out does nothing. Picked up while eating, she leaves
the cookie lying where it was, whole again, and the 1.6 s start anew.

**V10. Reactions.** While `ShowVerity` is on, each of these sets its cue in the same batch, seen or not: a cue ends after
1.6 s by time and arms nothing while she is unseen, so the order of facts in a batch does not matter.
- `MessageHeard` (a messenger's new message that quiet hours and *Mute pop-outs* do not silence, whether or not a pop-out
  can show): cue *Surprised*.
- `VolumeLevel` at 90 % or more while the last one seen was below 90 %: cue *Surprised*. Muted counts as 0. The first one
  after the start only sets the last one seen. The last one seen is kept up to date also while she is not seen.
- `AchievementUnlocked`, her own too (also with achievement pop-ups off): cue *Cheer*.
With Animations on she also leaps if she is in a place when the fact arrives: in the open notch the somersault of V7, in
the closed notch one hop.

**V11. Timers.** One key, `VerityTick`, tolerance 0. `Every(33 ms)` while Animations are on and she is in the open notch
(asleep too: she breathes), or in the closed notch while dancing, hopping or showing hearts or a cue. Otherwise, while she
is seen, `Once` at the earliest of: next blink, the end of a running blink, next yawn or closed hop, end of a cue, the hearts or `Happy`, and the next mood
change by the clock (7:00, 21:00, 23:00, `VerityFedAt` + 8 h). Disarmed while she is not seen. A `Once` entry is a `Mono`
time: a clock time is turned into one with the `now` of the arming, and V3 arms anew on `ClockChanged`.

The next blink, yawn and closed hop are drawn (V3 to V5: first delay) when their condition starts to hold, being seen
included, and dropped when it stops holding. Nothing fires later for time that passed unseen.

### Greeting

**G1. Greeting over the clock.** In the classic layout the open clock has a greeting above it: "Good morning" from 5:00,
"Good afternoon" from 12:00, "Good evening" from 18:00, "Hello, night owl" from 23:00 to 4:59, in the user's language. From
5:00 to 22:59 it adds ", " and the first name: the first word of the profile name if it is 1 to 20 characters, each a
letter of any alphabet, `-` or `'`; else no name. Exactly: white space is cut from both ends of the name, words are
separated by the space U+0020 only, a letter is one code point of Unicode category L in the range up to U+FFFF (so a
combining mark, a letter beyond that range and the typographic apostrophe U+2019 give no name), and 20 counts code points. No profile name gives no name; the computer's user name is never used.
12 px semibold; colour: the left sky colour of `look.md` (DSN-024) mixed 55 % toward white, or ink `A6` when there is no
sky. "No sky" means `SkyColors` off or a design without one; a song hiding the sky keeps the sky's colour. It stands in the
home clock block only: the large clock has none, and neither has the player's small clock (`media.md` P1). `DecorView`
holds the text; the painter draws it only there. The greeting, the countdown and "Happy New Year!" are catalogue texts in the user's language. It is worked
out on `NotchSpot(Open)`, `ProfileNameChanged`, `ClockChanged`, `Resumed` and `DecorStep`.

### Winter

**W1. Winter day.** From the local date: `December` (1 to 31 December), `NewYearMinute` (1 January 00:00:00 to 00:00:59) or
`Off`. It is worked out, and `DecorStep` armed anew, on `Started`, `Resumed`, `ClockChanged`, `DecorStep`, `NotchSpot`,
`HubWindow` and `SettingsChanged`, so a countdown or greeting is current when it comes into sight. `DecorStep` is armed `Once` (`Wall`,
tolerance 0) at the earliest of: the next local midnight; 1 January 00:01:00; and, only while the thing is seen (for the
countdown and the greeting that means `NotchSpot(Open)`, whatever the notch shows in it), the next
second of the countdown, 00:00:10 on 1 January, the end of the sleigh, and the next greeting hour (G1). The end of the sleigh is 6 s after its `Mono` start; each arming turns what is left of
it into a `Wall` time with that `now`, so a changed clock does not move the end. A change updates
`DecorView` in the same batch.

**W2. Which effects are on.** An effect runs if the winter day allows it and its switch is on:

| Bit of `WinterFeatures` | Effect | Runs in |
| --- | --- | --- |
| 0 | Falling snow | December |
| 1 | Snow along the bottom | December |
| 2 | Match local weather | December |
| 3 | Warm string lights | December |
| 4 | unused, ignored when read, kept as read when written | never |
| 5 | Verity's Santa hat | December |
| 6 | Verity's paw prints | December |
| 7 | Verity's snowball | December |
| 8 | Winter village | December |
| 9 | New Year's countdown | December, `NewYearMinute` |
| 10 | Midnight sparkle | `NewYearMinute`, first 10 s |
| 11 | Christmas Eve sleigh | 24 December |
| 12 | Winter music colors | December |
| 13 | Frosted progress bar | December |
| 14 | Beam transfer ribbon | December |
| 15 | Timer candle | December |
| `WinterSidebarHat` | Santa hat on the logo | December |

Bits above 15 are ignored. Reading and writing `WinterFeatures` is `storage.md`'s; this table is the meaning of the bits
(`settings.md`, bit list).

**W3. A change.** An Apply on the Winter page changes the bits; the next `DecorView` already follows them, in the notch and
in the Holm window.

**W4. The Winter page (HUB-014).** It sits in the Holm window, sidebar key `winter`, title "Winter", subtitle "Choose winter
effects for any design.", under it the line "Winter effects show in December." (HUB-014). It lists 16 switch rows in the order, texts and icons of the table
*Switches* (Winter) in `docs/features/hub.md`, all on by default. The page is shown all year. Its switches are a draft until *Apply*, and
*Reset to defaults* stages all 16 on (HUB-006, owned by `hub.md`).

**W5. Surfaces.** Two: the open notch (seen while `NotchSpot(Open)`) and the Holm window's page area (seen while
`HubWindow(Open)` and not minimised; not while locked; a window merely covered by another counts as seen, since no fact
says so). The "behind a fullscreen app" of DSN-026 is the notch: it is hidden then, so `NotchSpot` is `Elsewhere`; the
Holm window behind another window, fullscreen or not, counts as seen. Snow, edge, lights, village, sparkle, sleigh, prints and snowball never draw in the
closed notch. The colours and touches of W9 and Verity's hat apply wherever their thing shows, closed notch included.

**W6. Snow, snow edge, lights (DSN-026).** Behind the controls, also over the cover. Number of flakes n: with *Match local
weather* on, by the eight kinds of `tools-outside.md` W6: snow or unknown (also weather off) 44, cloudy or fog 19, any other
(clear, partly cloudy, drizzle, rain, thunder) 11; with it off 44.
Each surface has 44 flakes, made once per run; flake i (0 to 43) has random `x` = (i + r)/44, `y` in 0..1, `speed` 14 to
33 px/s, `phase` 0 to 2 pi, `size` .7 to 1.85 px. Flakes 0 to n-1 are drawn. With t the time the surface has been seen with
Animations on, width w and height h:
- left = 18 + x · 44/n · (w - 36) + sin(phase + speed·t/28) · (3 + 3·size);
- top = frac(y + speed·t/(h + 8)) · (h + 8) - 4.

Every sixth flake (i = 0, 6, ...) is a crystal: three lines through its middle, each reaching 2.7 + .4 size px to both
sides, at the angles (phase + speed·t/28) / 2 + k x 60 degrees, k = 0, 1, 2. A surface of 36 px width or less shows
nothing. A change of n applies at once. Edge and lights by *Drawing measures*, DSN-026; colours by light or dark design
(*Winter colours*). A light strand of g gaps per loop runs from its start to its end in equal steps; bulb i (0 to all gaps)
hangs at y = 7 + 3 sin((i mod g) x pi / g), its radii 1.6 wide and 1.8 (i even) or 2.2 (i odd) high, and the cord is a
straight line from each point 2.5 px above a bulb to the next. With Animations off t does not advance.

**W7. Village and countdown (DSN-027).** Under the clock in this order: clock, date, countdown, village; also in the large
clock. Countdown and village belong to the home clock block and the large clock; with the player shown they are not drawn. The countdown shows on 31 December, "New Year in HH:MM:SS", seconds rounded up, and in `NewYearMinute`,
"Happy New Year!". Digits are tabular, so they do not jitter. When the countdown or village appears or goes, the open notch
takes its new size (`motion.md`).

**W8. Sparkle and sleigh (DSN-028).** Both only in the open notch. Sparkle: eight twinkling stars at its sides from
00:00:00 to 00:00:09 on 1 January. Sleigh: whenever the notch is open on 24 December, its effect is on and
`WinterSleighSeen` is not today (on opening, or when the day or the switch changes while open), the run starts and
`WinterSleighSeen` is set to today and saved at once. It crosses the top in 6 s. Closing the notch or switching it off ends
it, and so does the end of 24 December (a run started shortly before midnight is cut off); it does not come back that day. With Animations off the stars stand still and the sleigh stands at 72 % of the width for
its 6 s; `DecorStep` removes both.

**W9. Touches (DSN-029).** *Winter music colors*: equaliser, seek bar, lit shuffle and repeat, and the lyrics card in wash
designs take 35 % cover colour and 65 % ice (plain ice without a cover); the mix and its drawing are `media.md`'s (C4), this
document only says when it applies, with the fact `WinterColours`. *Frosted progress bar*: a frost line on the seek bar of the open player. *Beam transfer
ribbon*: the progress bar of a Beam transfer is drawn as the ribbon; any other bar stays in the accent colour. *Timer candle*:
the candle replaces the timer icon and stands beside a Focumon focus session (not a break).

**W10. Hats (DSN-030).** The logo hat on the 30 px logo of the Holm window's sidebar, and Verity's hat on her wherever she
shows, each by its own switch; it turns with her somersault.

**W11. Prints and snowball (DSN-031).** In the open notch with Animations on. Prints: on ticks where she is on the floor
(lift under 1 px) and not held, the first such place becomes the mark; later, when her middle is 8 px or more from the mark,
a print is left at the mark and she becomes the new mark. A hop (34 px) so leaves one print, on landing; 8 px is the least
distance. At most 6, each fading in 1.6 s, 2 px above the floor line, 3 px higher when the
number of prints in the list is odd, counted after the oldest has gone to make room (so with a full list every new print is
raised). Snowball: on a pet while not held, from her middle toward
the side of the floor with more room, up to d = min(64 px, half the floor's width), in 0.75 s. With q from 0 to
1 over that time: x = her x at the pet +/- q d, height above the floor line = 16.5 + 17 sin(pi q) - 12 q (it starts 16.5 px
up whatever her lift). A print is a pad (ellipse, radii 1.6 and 1.2) at its place and three toes (radii .6 and .7) at x + 1.55 j,
y - 2.2 + .5 |j| from it (y down, j = -1, 0, 1), never turned; its opacity is .65 x (1 - age / 1.6). Prints, mark and snowball
are cleared when the notch closes, the floor goes or Animations go off; prints and mark also when bit 6 goes off, the
snowball when bit 7 does.

**W12. Frames.** `DecorFrame` is armed `Every(33 ms)`, tolerance 0, while Animations are on and any of these is seen: flakes,
sparkle, sleigh, fading prints, snowball. It is disarmed in the batch in which the last of them stops. Only the old and new
boxes of moving sprites are redrawn over a cached picture of the surface (architecture 5.4).

### State table

Verity in the open notch, events against phases. "stays": nothing changes in the phase. A cookie is independent of the
phase; Animations off eats it in every column.

| Event \ Phase | Resting | Hopping | Somersault | Held | Flying | Eating |
| --- | --- | --- | --- | --- | --- | --- |
| Tick | V6 steps 1, 2 | moves; at landing next hop or Resting | turns; then Resting | stays | physics; Resting or Hopping | at 1.6 s save, Cheer, Resting |
| Click on her | Somersault, Happy | Somersault, Happy | starts again, Happy | - (no click) | Happy, no somersault | Happy, no somersault |
| *Pet Verity* | Happy | Happy | Happy | menu does not open | Happy | Happy |
| Drag 4 px | Held | Held | Held | stays | Held | Held, cookie lies again |
| Released, pointer lost | stays | stays | stays | Flying | stays | stays |
| *Feed*, no cookie | cookie falls | cookie falls | cookie falls | menu does not open | cookie falls | ignored (cookie out) |
| Music starts or stops | bounce starts or stops | stays | stays | stays | stays | stays |
| Falls asleep, wakes | rest and pick stop or go on | stops at next landing inside | stays | stays | stays | stays |
| Reaction (V10) | Somersault | Somersault | starts again | face only | face only | face only |
| Floor changes and takes her place (*Hopping*: its target) out of every range | nearest stretch at once | nearest stretch, Resting | nearest stretch, Resting | stays, 15 px inside the new width | stays, new walls | nearest stretch, Resting, eating starts over |
| Animations off | on the floor in a stretch | same, Resting | same, Resting | stays; V8 on release | same, Resting | cookie eaten at once, Resting |
| Animations on | rests again | - | - | stays | - | - |
| Notch closes or floor gone | kept, still | kept, still | kept, still | dropped (speed 0), kept | kept, still | kept, still |
| Verity off | gone (V1) | gone | gone | gone | gone | gone, not fed |

The floor row applies only if the place (her middle; for a hop its target `to`) was inside a stretch of the old floor and
is outside every stretch of the new one. A place that was already outside, as on the way back after a throw or a drag, moves
nothing: V6 step 2 or the running hop brings her in.

Winter day against events:

| WinterDay \ Event | `DecorStep` | `ClockChanged`, `Resumed` | switch changed |
| --- | --- | --- | --- |
| Off | December on 1 December, else Off | worked out again | stored, nothing shown |
| December | `NewYearMinute` on 1 January, else December | worked out again | shown effects follow at once |
| NewYearMinute | at 00:00:10 the stars go (the bit stays enabled); at 00:01:00 Off | worked out again | countdown and sparkle follow at once |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| V1 | the achievement list cannot be written | Verity shows; `storage.md`'s rule for a failed save | the unlock in memory | `storage.md` |
| V9, W8 | saving `VerityFedAt` or `WinterSleighSeen` fails (full disk) | `storage.md`'s text "Holm couldn't save your changes. It keeps trying." with its reason, where and how `storage.md` shows it; she is fed, the sleigh ran | value in memory | `storage.md`'s rule for failed writes |
| V8 | the pointer is lost while held | she drops from where she is | – | – |
| V6 | no row or seat is laid out | she is not drawn in the open notch | her body | at the next `Floor` |
| V3, W1 | the clock jumps (set back or forward, time zone) | mood and winter day follow within the same batch of `ClockChanged`; a future pet is ignored | – | – |
| W1 | sleep across midnight | the effects of the new day show on `Resumed` | – | – |
| W6 | weather unknown or off | 44 flakes | – | when the weather arrives |
| W12 | a frame comes late (busy main thread) | flakes are drawn where they belong at that time; no catch-up frames | – | next tick |
| any | a crash | nothing of Verity or winter is lost but her body, cues and flakes; `VerityFedAt` is that of the last save | disk values | at the next start |

This document has no error text or code of its own and shows no error itself.

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Verity open / closed | 30 px / 16 px, notch +24 px | DSN-019, DSN-020 |
| Distance to controls | 4 px | DSN-020 |
| Hop | 0.42 s, at most 34 px, rest 1.2 to 4 s, somersault 15 % and 0.8 s | DSN-020 |
| Lift | at most 16 px, thrown too | DSN-020 |
| Throw | 900 px/s sideways, 600 up or down, gravity 900 px/s², release rest 80 ms | DSN-021 |
| Mood times | Happy 2.5 s, Asleep 23:00 to 6:59, Hungry from 8 h, yawns 21:00 to 22:59 | DSN-017 |
| Cues | 1.6 s; blink 140 ms | DSN-018 |
| Cookie | one at a time, 9 px, 20 to 50 px away, falls 46 px at 540 px/s², eating 1.6 s | DSN-021 |
| Paw prints | every 8 px, at most 6, 1.6 s | DSN-031 |
| Snowball | 64 px or half the row, 0.75 s | DSN-031 |
| Flakes | 44, 19 or 11 per surface | DSN-026 |
| Sparkle | first 10 s of 1 January | DSN-028 |
| Sleigh | 6 s, once a day | DSN-028 |
| Frame period of decoration | 33 ms | *proposal*; DSN-021's acceptance counts at 30 frames a second |
| Frames at rest | none when nothing moves or nothing is seen | OVL-030, architecture 3.5 |
| Winter switches | 16 | HUB-014 |

## Windows and Linux

Nothing differs. Everything here is core logic and drawing; the platform only supplies the pointer, the clock, `Resumed`,
`ClockChanged` through `overlay-window.md` and the platform documents. Nothing is hidden on either
system.

## Tests

All core tests run with a fake clock, a fixed `Seed` and fixed `Floor` intents, on both systems. Picture tests need the painter and
run in the self-test of `ci.md` (OVL-046) on both systems. Pictures with random places (Verity, snow) are not compared with
2.10.1 by `ci.md`'s picture test: the maintainer compares them by eye, and later runs compare them with the accepted pictures.

| Acceptance line | Test |
| --- | --- |
| DSN-016 `{"Verity":true}` shows nothing; achievement once | core: load fixture, no Verity and no `verity_room` in `DecorView`; switch on, off, on: `VerityFedAt` set once; with `hub`, one unlock; synced on: no `Counted` |
| DSN-017 moods at 23:30, 6:59, 7:00, noon fed 8 h ago, 21:30 | core: mood rule table test |
| DSN-018 asleep: eyes closed, "z", no blink; closed notch without her: no redraw | core: `DecorView` face fields; a blink ends after 140 ms with Animations off; `Elsewhere`: no `VerityTick` armed |
| DSN-019 24 px wider; not beside a timer | core of `notch-cards`: width and `NotchSpot` |
| DSN-020 four lines (stretches, 2 min roam, seat, 20 s layout) | core: simulated ticks with fake clock |
| DSN-021 fed within 8 s; dropped on controls; thrown 900 px/s; hint text | core: simulation (Animations on and off), hint text in `DecorView`; languages test of `widgets-and-text.md` |
| DSN-022 80 to 95 % once; muted pop-outs calm | core |
| DSN-023 greetings and names, Paper colour | core for text (name table: two spaces, a tab, U+2019, a combining mark, 21 letters); picture test for colour |
| DSN-025 dates, `{"WinterMode":1,"WinterFeatures":50}`, each switch off | core with fake clock; fixture through `storage.md` |
| DSN-026 19 flakes cloudy; Animations off two equal pictures; window closed stops | core count; picture test; no `DecorFrame` armed |
| DSN-027 countdown texts at 23:59:12, 00:00:10, 00:01:00 | core |
| DSN-028 sleigh once; sparkle at 00:00:03 | core |
| DSN-029 ribbon in December, accent on 1 January; candle | core `DecorView` flags, fact `WinterColours`; picture test |
| DSN-030 hats independent | core |
| DSN-031 one snowball; none with Animations off | core |
| HUB-014 November nothing; one switch off; hub closed stops | core; picture test of the page in December |
| reactions, mood by timer | core: each V10 fact; asleep with Animations off, the next `VerityTick` is at 7:00 |
| sleigh and sparkle end with Animations off | core: `DecorStep` due times |
| frames at rest | no `VerityTick` and no `DecorFrame` with the notch closed without her, or Verity off, outside December |

The idle cost of snow over the open Holm window needs a real system and is measured in the measurement job of `ci.md`.

## Not in this document

- Drawing measures, colours and outlines: `docs/features/designs.md`, *Drawing measures*.
- Which view shows and the notch sizes: `notch-cards.md`; springs and size changes: `motion.md`.
- The sky (DSN-024) and design colours: `look.md`.
- The Holm window, draft and Apply, achievements list: `hub.md`, `view-models.md`.
- Reading and writing the settings members: `storage.md`; syncing `ShowVerity` and `VerityInClosedNotch`: `account-sync.md`.
- The weather condition: `tools-outside.md`; the music colour mix: `media.md`.
- `WeatherNow` as the input of W6: `WeatherCondition` already carries the kind, so no second code table is needed here.
- Left open: the random generator (conflict 1), for the planner.
