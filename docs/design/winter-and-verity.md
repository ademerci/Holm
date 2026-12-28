# Winter and Verity

Conflicts for the planner:

1. **Page text in December.** HUB-014 describes the Winter page subtitle "Choose winter effects for any design." and says it
   does not mention December; DSN-025 (status `keep, fix`) and `open-decisions.md` (DSN-025, answer (a)) say the page says
   that the effects show in December. This document follows DSN-025: the subtitle stays, and one extra line under it reads
   "Winter effects show in December." (*proposal* for the exact words; the chapter gives none). HUB-014's text is the old
   behaviour and is to be corrected in the chapter.
2. **Random numbers.** Verity's rests, blinks, yawns and hops and the start places of the snow are random in 2.10.1.
   `crates.md` names no crate for random numbers that are not secret. This document uses one small non-cryptographic
   generator inside `holm-core` (64-bit SplitMix, a few lines), seeded once per run from the start time, and seeded
   with a fixed number in tests. It is never used for keys, codes or anything secret (those come from `crypto.md`). If the
   planner prefers a crate, it goes into `crates.md`.
3. **The open notch refresh.** OVL-030 lists Verity as a continuous animation and the open notch refresh as every 500 ms.
   DSN-025 checks the date "twice a second while the notch is open". This document reuses the open notch refresh of
   `notch-cards.md` for that check and arms no timer of its own for it.
4. **Snow start places.** DSN-026 says the start places and speeds of the flakes are not fixed by the chapter and need a
   reference picture. This document fixes the rule (step W6) so that two developers build the same thing; the picture test
   of `ci.md` compares against 2.10.1 with a tolerance, not pixel for pixel.

## Purpose

Verity is a small yellow ball with a face who lives in the notch when the user lets her in; she has moods, moves around
free space, can be petted, thrown and fed, and reacts to messages, loud volume and achievements. In December, Holm
decorates the notch and the Holm window with snow, lights, a village, hats and other winter touches, each with its own
switch. Both are pure decoration: they must cost nothing while they are not seen, and they must never cover or block a
control.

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
| Last meal | `VerityFedAt: Option<Wall>` | `Verity` | `settings.json`, not synced | kept |
| Achievement `verity` | unlocked or not | `hub` (achievements) | `achievements.json` | kept |
| Winter bits | `WinterFeatures: u32`, default 65519 | `storage` | `settings.json`, not synced | kept |
| Logo hat | `WinterSidebarHat: bool`, default true | `storage` | `settings.json`, not synced | kept |
| Sleigh day | `WinterSleighSeen: Option<Date>` | `Winter` | `settings.json`, not synced | kept |
| Verity's body | `Body { x, y, vx, vy, angle, phase: Phase }` (S1) | `Verity` | no | lost |
| Verity's mood | `Mood` (S2), worked out, never stored | `Verity` | no | lost |
| Cue | `Option<(Cue, until: Mono)>`: Surprised, Cheer, Yawn | `Verity` | no | lost |
| Last pet | `Option<Mono>` and its `Wall` time | `Verity` | no | lost |
| Next blink, next yawn, next rest end | `Mono` times | `Verity` | no | lost |
| Cookie | `Option<Cookie { x, y, phase }>`, at most one | `Verity` | no | lost |
| Paw prints | up to 6 `(x, born: Mono)` | `Verity` | no | lost |
| Snowball | `Option<(start: Mono, from, to)>` | `Verity` | no | lost |
| Last volume seen | `Option<u8>` (muted counts as 0), none after the start | `Verity` | no | lost |
| Winter day | `WinterDay` (S3), worked out from the local date | `Winter` | no | lost |
| Flakes | up to 44 `Flake { x0, y0, size, speed, sway, crystal }` per surface | `Winter` | no | lost; made again when shown |
| Sleigh run | `Option<start: Mono>` | `Winter` | no | lost |
| Random generator | SplitMix 64 bits (conflict 2) | `Decor` | no | lost |

The member `Verity` of old settings files is an unknown member and is never read (DSN-016, `storage.md` S3 step 7).

**S1 `Phase` of Verity's body:** `Resting(until)`, `Hopping { from, to, start }`, `Somersault(start)`, `Bouncing` (music),
`Held { grab_offset, samples }`, `Flying`, `GoingToCookie`, `Eating(start)`, `Sleeping`.

**S2 `Mood`**, first that fits (DSN-017): `Happy` (2.5 s after a pet), `Dancing` (music plays), `Asleep` (23:00 to 6:59),
`Hungry` (8 h or more since `VerityFedAt`), `Awake`.

**S3 `WinterDay`:** `Off`, `December`, `NewYearMinute` (1 January 00:00:00 to 00:00:59 local time).

## Inputs and outputs

All types are those of `events-and-effects.md`; this document owns the `Look` enums together with `look.md`.

**Events in (all go through the fact queue):**

| Event | Sent by | Used in |
| --- | --- | --- |
| `System(Started)` | program | V1, W1 |
| `System(Timer(Look(VerityTick)))` | main loop | V3 to V11, while Verity is seen and moves |
| `System(Timer(Look(WinterDay)))` | main loop | W1, at the next local midnight |
| `System(Timer(Look(DecorFrame)))` | main loop | W6 to W11, while a moving decoration is seen |
| `System(Resumed)`, `System(ClockChanged)` | platform | V3, W1: mood and winter day are worked out again at once |
| `Ui(Look(VerityPointer { x, y, buttons }))` | input | V7, V8 |
| `Ui(Look(VerityMenu(FeedVerity or PetVerity)))` | menu | V7, V9 |
| `Ui(Hub(Apply))` with the Winter page or the General page changed | `hub` | V1, W3, W4 |
| facts from other areas: music plays or not (`Media`), new message shown (`Notify`), volume (`Media`), achievement unlocked (`Hub`), weather condition (`Outside`), notch shape and free stretches (`Overlay`), Holm window shown, minimised or closed (`Hub`), Animations (`Data`) | their owners | V3, V5, V6, V10, W6 |

The facts from other areas are read from the core state of their owners in the same batch; this document adds no message
for them. The free stretches of the tool row and the 44 px seat come from the layout of `notch-cards.md` as a list of
`Span { left, right, floor }` in notch px.

**Effects out:**

| Effect | Target | When |
| --- | --- | --- |
| `Data(SaveSettings)` with `VerityFedAt` or `WinterSleighSeen` | `Disk` | V9, W8 (through `storage.md`'s one writer) |
| `Hub(Unlock("verity"))` | core, area `Hub` | V1 |
| view update `Look(DecorView)` | `Ui` | every batch in which something drawn changed |

`DecorView` holds what the painter draws: Verity's place, angle, squash, face, hat, hearts, "z", cookie, prints, snowball;
per surface the flakes' positions, snow edge, lights, village, countdown text, sparkle, sleigh, logo hat; and the winter
colour mix for media, frost, ribbon and candle. The painter (`view-models.md`) draws only from it.

## Steps

### Verity

**V1. Switching on and off.** On `Started` and on every Apply: Verity is shown if `ShowVerity` is true; she is small in the
closed notch only if `VerityInClosedNotch` is also true (the second switch alone shows nothing). The first Apply that turns
`ShowVerity` on sends `Unlock("verity")`; the hub's achievement list unlocks it once, so a second time does nothing. If
`VerityFedAt` is none at that moment, it is set to now and saved ("arrives fed"); if it has a value, it is kept.

**V2. Where she is.** She is on one surface at a time: the open notch (30 px, step V6), the closed notch (16 px, step V5),
or nowhere. Her body starts at the right end of her free stretch (*Drawing measures*, DSN-019/020) each time the notch opens.

**V3. Mood.** At every `VerityTick`, on `Resumed` and on `ClockChanged`, the mood is worked out by S2 from the local
time. A pet whose `Wall` time is later than now does not count. With `VerityFedAt` none she is not hungry. From 21:00 to
22:59, while the mood is `Awake` or `Hungry`, a yawn cue starts the first time 8 to 28 s after the evening began or after
she was shown, then every 25 to 55 s. With no tick running (she is not seen), the mood is worked out when she is next
shown, so it follows within a minute (the clock minute of `tools.md` also triggers it while she shows in the closed notch).

**V4. Face.** Drawn by *Drawing measures*, DSN-018, from mood, cue and gaze. Blinks of 140 ms come every 2.5 to 6.5 s, the
first after 1.5 to 4.5 s, only while `Awake` or `Dancing`. Cues last 1.6 s. Hearts and "z" only at a size of 24 px or
more. The gaze turns toward the pointer if it is over the notch, else toward the target of a hop, at most 10 % of her
radius, fully at 80 px distance. With a size of 24 px or more, or with the hat, the ball fills 82 % of her box, else all.

**V5. Closed notch.** Shown only if both switches are on, the closed notch shows the clock or music, and no timer, call,
volume, message or the slim shape is showing (the view choice of `notch-cards.md` asks this document for her width:
24 px, of which 16 for her and 8 for the gap). Beside the time she is the last item on the right; beside music she stands
left of the badge and equaliser. She takes no clicks. She hops (22 % of the ball, 0.5 s) first after 3 to 9 s, then every 5
to 13 s while awake; to music twice a second, 8 % high; asleep she does not hop. Between hops no frame is drawn: the next
hop is a `VerityTick` armed `Once` at its start time.

**V6. Roaming the open notch.** Her floor is the list of free stretches: the tool row minus 4 px around each control,
without gaps narrower than her; if there is no control, the whole row. While the player shows, her floor is only the 44 px
seat beside the title. The loop, at every `VerityTick`:
1. If the layout changed and she is outside every stretch, she is placed in the nearest one at once.
2. `Asleep`: she stays put (`Sleeping`). `Dancing`: `Bouncing`, 9 px every 0.5 s, on the spot.
3. Else `Resting` for 1.2 to 4 s, then one of: a somersault on the spot (15 %); a hop toward the pointer (half of the rest,
   only if the pointer is over the notch and at least 17 px away); a hop to a random spot of her stretch at least 34 px away.
   A hop lasts 0.42 s, covers at most 34 px, 13.5 px high; a stretch too short for a 34 px move leaves her where she is.
4. She never rises more than 16 px above her floor in the tool row.
With Animations off she sits still; only face, blinks and yawns change (V4).

**V7. Pet.** A click (press and release with less than 4 px of movement) on her, or *Pet Verity* in her menu: a leap (unless
she is held, flying or eating), three hearts for 1.4 s, `Happy` for 2.5 s, and in December the snowball of W11.

**V8. Drag and throw.** Moving 4 px or more with the button down makes her `Held`: she hangs from the pointer. On release,
her speed is that of the pointer over the last 80 ms, limited to 900 px/s sideways and 600 up or down; if the pointer rested
more than 80 ms before release, or the pointer was lost, the speed is 0 (dropped). `Flying`: gravity 900 px/s², bounce 0.6
at the sides, 0.3 at the top, 0.45 on the floor while faster than 150 px/s, keeping 70 % of her sideways speed at each floor
bounce; she rolls with her sideways speed and lands upright. If she lands outside a free stretch, she reaches the nearest one
with normal hops (at most 6 px per frame at 30 frames a second), even when asleep; she never jumps there in one frame.

**V9. Feed.** Right-click on her opens a menu with *Feed Verity* and *Pet Verity*; the notch stays open while it shows. *Feed
Verity*, if no cookie is out: a 9 px cookie falls from 46 px above to a spot 20 to 50 px beside her, toward the middle of
her floor. She hops to it (`GoingToCookie`; this comes before dancing and sleep), chews for 1.6 s (`Eating`, mouth 3 half
waves a second, cookie shrinks to 15 %), then a cheer cue. At the end of eating `VerityFedAt` is set to now and saved. With
Animations off she eats at once: the save and the cheer happen in the same batch. A second *Feed* while a cookie is out
does nothing.

**V10. Reactions.** In the same batch as the fact:
- A message that `notifications.md` shows as new, from a messenger, not silenced by quiet hours or *Mute pop-outs*: cue
  Surprised.
- Volume read now at 90 % or more while the last one seen was below 90 %: cue Surprised. Muted counts as 0. The first volume
  read after the start only sets the last one seen.
- An achievement unlocked (also with achievement pop-ups off): cue Cheer.
With Animations on she also hops (as V6 step 3, toward no target). Without her shown, nothing happens.

**V11. Ticks.** `VerityTick` is armed `Every(33 ms)` with tolerance 0 while she is in the open notch, Animations are on and
she is not `Sleeping` with no cue, heart or print fading; and `Once` at the next hop, blink, yawn or cue end otherwise. It is
disarmed when the notch closes (or the closed notch stops showing her), and when she is switched off.

### Greeting

**G1. Greeting over the clock.** In the classic layout the open clock has a greeting above it: "Good morning" from 5:00,
"Good afternoon" from 12:00, "Good evening" from 18:00, "Hello, night owl" from 23:00 to 4:59, in the user's language. From
5:00 to 22:59 it adds ", " and the first name: the first word of the profile name if it is 1 to 20 characters, each a
letter, `-` or `'`; else no name. No profile name gives no name; the computer's user name is never used. 12 px semibold;
colour: the left sky colour of `look.md` (DSN-024) mixed 55 % toward white, or ink `A6` when there is no sky. It changes at
the clock minute of `tools.md`; it needs no timer of its own.

### Winter

**W1. Winter day.** On `Started`, `Resumed`, `ClockChanged`, the `WinterDay` timer and the open notch refresh, the local date
gives `December` (1 to 31 December), `NewYearMinute` (1 January 00:00:00 to 00:00:59) or `Off`. The `WinterDay` timer is
armed `Once` at the next local midnight (`Wall`, tolerance 0); in December also at 1 January 00:01:00. Going from one value
to another updates `DecorView` in the same batch.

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
effects for any design.", then the line of conflict 1. It lists 16 switch rows in the order, texts and icons of `hub.md`'s
table *Switches* (Winter), all on by default. The page is shown all year. Its switches are a draft until *Apply*, and
*Reset to defaults* stages all 16 on (HUB-006, owned by `hub.md`).

**W5. Surfaces.** A surface is the open notch or the Holm window page area. A surface is seen if it is shown on screen: the
notch is open and not hidden behind a fullscreen app; the Holm window is open and not minimised. Snow, edge and lights draw
only on seen surfaces; nothing winter is drawn in the closed notch except the candle (W9) and Verity's hat (W10).

**W6. Snow, snow edge, lights (DSN-026).** Behind the controls, also over the cover. Number of flakes: with *Match local
weather* on, from the weather condition of `tools-outside.md`: snowing or unknown (also weather off) 44, cloudy or fog 19,
any other 11; with it off 44. When a surface becomes seen, its flakes are made with the random generator: x evenly across the
surface without 18 px at each side, y evenly across its height, size .7 to 1.85 px, speed 14 to 33 px/s, every sixth a
crystal (conflict 4). A flake that leaves the bottom starts again above the top at a new x. Positions are a function of time
since the surface was shown, so a frame that comes late does not change the path. Edge and lights by *Drawing measures*,
DSN-026; colours by light or dark design (*Winter colours*). With Animations off the flakes stand where they were made, and
no `DecorFrame` is armed.

**W7. Village and countdown (DSN-027).** Under the clock in this order: clock, date, countdown, village; also in the large
clock. The countdown on 31 December reads "New Year in HH:MM:SS", seconds rounded up, until local midnight; in `NewYearMinute`
"Happy New Year!". Digits are tabular, so they do not jitter. It changes when the shown second changes (OVL-030). When the
countdown or village appears or goes, the open notch takes its new size (`motion.md`).

**W8. Sparkle and sleigh (DSN-028).** Sparkle: eight twinkling stars at the sides of the open notch, from 00:00:00 to
00:00:09 on 1 January. Sleigh: when the notch opens on 24 December and `WinterSleighSeen` is not today, the run starts,
`WinterSleighSeen` is set to today and saved at once; it crosses the top in 6 s. Closing the notch ends it; it does not come
back that day. With Animations off the stars stand still, and the sleigh stands at 72 % of the width for its 6 s.

**W9. Touches (DSN-029).** *Winter music colors*: equaliser, seek bar, lit shuffle and repeat, and the lyrics card in wash
designs take 35 % cover colour and 65 % ice (plain ice without a cover); the exact mix is `media.md`'s (MED-007), this
document only says when it applies. *Frosted progress bar*: a frost line on the seek bar of the open player. *Beam transfer
ribbon*: the progress bar of a Beam transfer is drawn as the ribbon; any other bar stays in the accent colour. *Timer candle*:
the candle replaces the timer icon and stands beside a Focumon focus session (not a break).

**W10. Hats (DSN-030).** The logo hat on the 30 px logo of the Holm window's sidebar, and Verity's hat on her wherever she
shows, each by its own switch; it turns with her somersault.

**W11. Prints and snowball (DSN-031).** While she walks in the open notch with Animations on: a print every 8 px, at most 6,
each fading in 1.6 s. On a pet: one snowball up to 64 px or half the row toward the side with more room, in 0.75 s. Neither
while she is held, with Animations off, or after the notch closed.

**W12. Frames.** `DecorFrame` is armed `Every(33 ms)`, tolerance 0, while any of these is seen and moving: flakes, sparkle,
sleigh, fading prints, snowball. It is disarmed in the batch in which the last of them stops. Only the old and new boxes of
moving sprites are redrawn over a cached picture of the surface (architecture 5.4).

### State table

Verity (open notch), events against phases. "–" means the event is ignored in that phase and the phase stays.

| Phase \ Event | Tick | Pet | Drag 4 px | Release | Feed | Music starts | 23:00 | Layout change | Notch closes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Resting | at end: hop, somersault or stay | leap, Happy | Held | – | cookie, GoingToCookie | Bouncing | Sleeping | nearest stretch if outside | gone |
| Hopping | moves; at end Resting | Happy, no leap | Held | – | cookie, after landing GoingToCookie | after landing Bouncing | after landing Sleeping | at landing, nearest stretch | gone |
| Somersault | turns; at end Resting | Happy, no leap | Held | – | as Hopping | as Hopping | as Hopping | as Hopping | gone |
| Bouncing | bounces | leap, Happy | Held | – | cookie, GoingToCookie | – | stays Bouncing (music first) | nearest stretch if outside | gone |
| Sleeping | only face | leap, Happy | Held | – | cookie, GoingToCookie | Bouncing | – | nearest stretch if outside | gone |
| Held | follows pointer | – | – | Flying (or dropped) | menu does not open while held | – | – | – | dropped, gone |
| Flying | physics; on rest: Resting or hops to stretch | – | Held | – | cookie waits until she rests | – | – | floor moves under her | gone |
| GoingToCookie | hops toward it; on arrival Eating | Happy, no leap | Held, cookie stays | – | – | – | – | hops on from where she is | cookie and she gone |
| Eating | chews; at 1.6 s save, Cheer, Resting | Happy, no leap | – | – | – | – | – | – | eating ends, `VerityFedAt` saved |

Winter day against events:

| WinterDay \ Event | Midnight timer | `ClockChanged`, `Resumed` | Apply | 00:01:00 |
| --- | --- | --- | --- | --- |
| Off | December on 1 December, else Off | worked out again | switches stored, nothing shown | – |
| December | `NewYearMinute` on 1 January, else December | worked out again | shown effects follow at once | – |
| NewYearMinute | – | worked out again | countdown and sparkle follow at once | Off |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| V1 | the achievement list cannot be written | Verity shows; error code of `storage.md` in `error.log` | the unlock in memory | at the next save of `hub.md` |
| V9, W8 | saving `VerityFedAt` or `WinterSleighSeen` fails (full disk) | nothing; she is fed, the sleigh ran | value in memory, written with the next settings save | `storage.md`'s rule for failed writes |
| V8 | the pointer is lost while held | she drops from where she is | – | – |
| V6 | the layout has no free stretch and no row | she is not drawn in the open notch until a row exists | her body | at the next layout change |
| V3, W1 | the clock jumps (set back or forward, time zone) | mood and winter day follow within the same batch of `ClockChanged`; a future pet is ignored | – | – |
| W1 | sleep across midnight | the effects of the new day show on `Resumed` | – | – |
| W6 | weather unknown or off | 44 flakes | – | when the weather arrives |
| W12 | a frame comes late (busy main thread) | flakes are drawn where they belong at that time; no catch-up frames | – | next tick |
| any | a crash | nothing of Verity or winter is lost but her body, cues and flakes; `VerityFedAt` is that of the last save | disk values | at the next start |

No error is shown in the notch for this document; nothing here has an error text of its own.

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Verity open / closed | 30 px / 16 px, notch +24 px | DSN-019, DSN-020 |
| Distance to controls | 4 px | DSN-020 |
| Hop | 0.42 s, at most 34 px, rest 1.2 to 4 s, somersault 15 % | DSN-020 |
| Throw | 900 px/s sideways, 600 up or down, gravity 900 px/s², release rest 80 ms | DSN-021 |
| Mood times | Happy 2.5 s, Asleep 23:00 to 6:59, Hungry from 8 h, yawns 21:00 to 22:59 | DSN-017 |
| Cues | 1.6 s; blink 140 ms | DSN-018 |
| Cookie | one at a time, 9 px, 20 to 50 px away, eating 1.6 s | DSN-021 |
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
`ClockChanged` and the fullscreen state through `overlay-window.md` and the platform documents. Nothing is hidden on either
system.

## Tests

All core tests run with a fake clock, a fixed seed and a fixed layout, on both systems. Picture tests need the painter and
run in the self-test of `ci.md` (OVL-046) on both systems.

| Acceptance line | Test |
| --- | --- |
| DSN-016 `{"Verity":true}` shows nothing; achievement once | core: load fixture, no Verity in `DecorView`; switch on, off, on: one `Unlock` |
| DSN-017 moods at 23:30, 6:59, 7:00, noon fed 8 h ago, 21:30 | core: mood rule table test |
| DSN-018 asleep: eyes closed, "z", no blink; closed notch without her: no redraw | core: `DecorView` face fields; no `VerityTick` armed |
| DSN-019 24 px wider; not beside a timer | core: width asked by `notch-cards` |
| DSN-020 four lines (stretches, 2 min roam, seat, 20 s layout) | core: simulated ticks with fake clock |
| DSN-021 fed within 8 s; dropped on controls; thrown 900 px/s; hint text | core: simulation; hint text by `widgets-and-text.md` languages test |
| DSN-022 80 to 95 % once; muted pop-outs calm | core |
| DSN-023 greetings and names, Paper colour | core for text; picture test for colour |
| DSN-025 dates, `{"WinterMode":1,"WinterFeatures":50}`, each switch off | core with fake clock; fixture through `storage.md` |
| DSN-026 19 flakes cloudy; Animations off two equal pictures; window closed stops | core count; picture test; no `DecorFrame` armed |
| DSN-027 countdown texts at 23:59:12, 00:00:10, 00:01:00 | core |
| DSN-028 sleigh once; sparkle at 00:00:03 | core |
| DSN-029 ribbon in December, accent on 1 January; candle | core `DecorView` flags; picture test |
| DSN-030 hats independent | core |
| DSN-031 one snowball; none with Animations off | core |
| HUB-014 November nothing; one switch off; hub closed stops | core; picture test of the page in December |
| frames at rest | count of armed timers is zero with notch closed, Verity off or asleep, outside December |

The idle cost of snow over the open Holm window needs a real system and is measured in the measurement job of `ci.md`.

## Not in this document

- Drawing measures, colours and outlines: `docs/features/designs.md`, *Drawing measures*.
- Which view shows and the notch sizes: `notch-cards.md`; springs and size changes: `motion.md`.
- The sky (DSN-024) and design colours: `look.md`.
- The Holm window, draft and Apply, achievements list: `hub.md`, `view-models.md`.
- Reading and writing the settings members: `storage.md`; syncing `ShowVerity` and `VerityInClosedNotch`: `account-sync.md`.
- The weather condition: `tools-outside.md`; the music colour mix: `media.md`.
- Left open: the exact words of the December line (conflict 1) and the random generator (conflict 2), for the planner.
