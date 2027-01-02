# Findings of package 3.6 (winter scenes and Verity)

Builder, wave 3. Source: `docs/design/winter-and-verity.md`, `docs/features/designs.md` (DSN-016 to DSN-031,
*Drawing measures*) and `docs/features/hub.md` (HUB-014, table *Switches*). Painter: `vello_cpu` 0.5.0.

## Built, with the tests of the document

| Part | Module | Tests |
| --- | --- | --- |
| `Decor` state, SplitMix generator (conflict 1), switches and "arrives fed" (V1), settings read from `settings.json` with defaults | `holm-core::look::decor` | `dsn016_moves_in` (`{"Verity":true}` shows nothing, on/off/on saves `VerityFedAt` once, sync sends no `Counted`) |
| Mood rule S2, yawns (V3) | `decor::mood` | `dsn017_moods` (table of the acceptance line, 21:30 yawns, noon does not) |
| Face, blinks, cues, hearts, "z" (V4) | `Decor::view` | `dsn018_face` (asleep: shut and "z"; a blink is 140 ms with Animations off; `Elsewhere`: no `VerityTick`) |
| Closed notch hops and dance (V5) | `Decor::closed_motion` | `frames_at_rest` (`Once` while still, hops after 3 to 9 s) |
| Roaming: stretches, ranges, hops, somersault, bounce to music, breathing, gaze, upright (V6) | `Floor`, `Decor::tick` | `dsn020_keeps_to_her_stretch`, `dsn020_roams`, `dsn020_seat_and_shrink`, `dsn020_no_overlap` |
| Pet, drag, throw, flight, feed, cookie (V7 to V9) | `Decor::pointer_event`, `feed` | `dsn021_feed`, `dsn021_dropped_on_controls` (at most 6 px a frame), `dsn021_thrown`, `dsn021_hint` (hint in the five catalogues) |
| Reactions (V10) | `Decor::react` | `dsn022_reactions` (80 to 95 once, 95 to 100 nothing, muted is 0, message, achievement) |
| Timers `VerityTick`, `DecorStep`, `DecorFrame` (V11, W1, W12) | `Decor::arm` | `mood_by_timer` (asleep, Animations off: next tick at 7:00), `sleigh_sparkle_still`, `frames_at_rest` |
| Greeting and first name (G1) | `decor::first_name`, `greeting_key` | `dsn023_greeting` (two spaces, a tab, U+2019, a combining mark, 21 letters) |
| Winter day and bits (W1, W2) | `decor::winter_day`, `Decor::on` | `dsn025_when` (the dates, `{"WinterMode":1,"WinterFeatures":50}`, each switch off, value 16, reset) |
| Snow count, surfaces, flakes made once (W5, W6) | `Decor::scene` | `dsn026_snow` (19 cloudy, 11 rain, 44 unknown, snow off keeps edge and lights, Animations off equal, window closed stops) |
| Countdown (W7) | `Decor::view` | `dsn027_countdown` (23:59:12, rounded up, 00:00:10, 00:01:00, a `DecorStep` every second) |
| Sparkle and sleigh (W8) | `Decor::settle` | `dsn028_sleigh_and_sparkle`, `sleigh_sparkle_still` |
| Touches and `WinterColours` (W9) | `Decor::view` | `dsn029_touches` |
| Hats (W10) | `Decor::view` | `dsn030_hats` |
| Prints and snowball (W11) | `Decor::tick`, `pet` | `dsn031_snowball_and_prints` |
| Winter page rows (W4, HUB-014) | `holm-view::decor::WINTER_ROWS`, `winter_reset` | `hub014_page` (November shows nothing; 16 rows; bits of the rows are the default) |
| `DecorView`, winter colours as named constants | `holm-view::decor` | through the tests above; `no_colour_literal_in_holm_ui` stays green |
| Drawing: Verity (ball, shine, eyes, mouths, hearts, "z", squash, turn), cookie, prints, snowball, hat on Verity and logo, flakes and crystals, snow edge, lights (notch and window strands), village, sparkle, sleigh, candle, ribbon, frost | `holm-ui::decor` | `verity_pixels`, `selftest_pictures` |
| Snow cost: each frame redraws only the old and new box of each flake (W12, the box redraw that met the prototype's step 4 limit) | `holm-ui::decor::snow_damage`, `flakes(.., clip)` | `snow_redraws_boxes_only` (88 boxes, under 6 % of a 560×200 notch, each at most 12 px, a box drawn alone equals the full picture there, nothing on 36 px) |

Self-test pictures (vello_cpu, headless), written by `HOLM_UI_PICTURES=<dir> cargo test -p holm-ui decor`:

- `docs/shots/3-6/verity-faces.png`: open, gaze right, asleep with "z", pout, surprised, cheer with hearts, yawn,
  chewing with a cookie, hat, hat turned in a somersault, squashed, 16 px with hat (closed notch).
- `docs/shots/3-6/winter-notch.png`: dark open notch in December: flakes and crystals, edge, lights, sleigh, sparkle,
  village, prints, Verity with hat, snowball, candle, ribbon, frost line.
- `docs/shots/3-6/winter-window-light.png`: light design, the window's two short strands, village, logo hat.
- `docs/shots/3-6/winter-page.png`: the Winter page, one switch off (texts are stand-in bars, as in 3.3 and 3.4).

No picture is compared with 2.10.1: pictures with random places need the maintainer's eye (*Tests*), and the
document's drawings need reference pictures (`designs.md`).

## Gaps (not built; planner)

1. **Wiring.** As in 3.4, the facts and intents come as the area's own events (`look::Event::Decor(decor::In)`):
   `NotchSpot`, `MusicPlaying`, `VolumeLevel`, `MessageHeard`, `AchievementUnlocked`, `WeatherCondition`,
   `HubWindow`, `AnimationsInForce`, `SettingsChanged`, `ProfileNameChanged`, `Floor`, `VerityPointer`,
   `VerityMenu` do not exist as messages yet. `Counted` and `WinterColours` go out as `Effect::Raise`,
   `VerityFedAt` and `WinterSleighSeen` as `Effect::Save` (the `Disk::Save` is `storage.md`'s). `DecorView` is
   built by `Decor::view(now)`; the `ViewSlot` send and the painter's use in a window wait for `view-models.md`
   and the notch window.
2. **Local time.** `Started` carries no zone. `In::Started` and `In::Clock` carry the offset in minutes; the
   platform must send it with `ClockChanged` (the sky step of 3.4 has the same gap).
3. **Catalogue:** "Winter effects show in December." (W4, HUB-014) is in none of the five catalogue files. Not
   added here: a speaker's review is needed (`hub.md` owns the page).
4. **Texts drawn as bars.** Greeting, countdown and page texts are not drawn (no glyph drawing in `paint.rs`
   yet); the core gives them as catalogue keys (`Text`) and the tests check them.
5. **The Winter page itself** (draft, Apply, Reset, sidebar key) is `hub.md`'s (3.7). Built here: the rows, their
   bits and `winter_reset`.
6. **Measures the document leaves open**, read as follows (planner: confirm):
   - "looks ahead": gaze 0.
   - The `^ ^` eyes and closed eyes are drawn as quadratic curves through the named ends and middle.
   - The "z" is drawn as a three-stroke Z, 20 % of her size, line a sixth of that.
   - The reaction "leap" in the closed notch is one hop that restarts a running hop.
   - The sleigh's star has 2.5 px arms as a plus.
   - The ball's radial gradient: centre at 45 % / 40 % of her box, radius r (the "light from 40 % / 30 %" focus is
     not drawn separately: `vello_cpu`'s two-point radial was not tried).
   - Throw: the movement that first makes her held counts as a speed sample.
7. **Idle cost of snow over the open Holm window** needs a real system (measurement job of `ci.md`); only the box
   redraw is tested here.
8. **Picture test of the greeting colour (DSN-023 Paper)** needs text drawing (gap 4).

## Notes for the reviewer

- `look::Event` stays `Eq` with `decor::In` holding layout px: `impl Eq for In {}` (the UI sends finite numbers).
- Crate edges unchanged: `holm-core` already used `holm-data`, `holm-view`, `holm-tools`; `holm-ui` uses only
  `holm-view` and `holm-base`.
