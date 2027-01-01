# Findings of package 3.2 (motion)

Built: `holm-view::motion` (`crates/holm-view/src/motion.rs`) for `motion.md` M1 to M9: the outline and its clip (M1), the
exact spring step, retarget and kick (M2), `Motion`, a pure engine for the frame entry, snaps, `ShapeMoving` and
`ShapeAtRest` (M3), the spring tables, kinds and pulses (M4), tweens and timed curves (M5), unfolding rows (M6), jiggle and
lean (M7.1 to M7.3), settings, `Bounce`, jelly and reduced motion with `MotionChosen` (M8), the AI ring arc and the
dictation dot (M9). `holm-ui::motion` (`crates/holm-ui/src/motion.rs`): the UI's own animations of M10 (pressed icon,
switch knob, minute roll, cover wash) and the Holm window wobble (M7.4). Tests: `holm-view/src/motion_tests.rs` (every
row of *Tests* that needs no real system, except the two HUB-012 rows named below) and the tests in `holm-ui/src/motion.rs`
(HUB-012 never cut off; instant with Animations off).

## Self-test pictures

Drawn headless with vello_cpu 0.5.0 from `outline` and `Motion::drawn`, at scaling 2 in a 560 x 220 box
(`findings-pkg-3-2/`): `idle.png` (150 x 30, radius 15, ears 10: 170 at the top), `o064.png` to `o384.png` (the opening
every 64 ms at 16 ms frames: width 300, 477, 545, 544, 528, 519, then `open-rest.png` exactly 520 x 190, the overshoot
of OVL-017), `lean-jelly.png` (jelly, lean 18 px held, height squashed to 27.6). The drawing tool was a scratch crate
outside the workspace (written before package 3.3 brought `vello_cpu` into `holm-ui`); a picture test belongs to
package 4.1 (see gap 4).

## Gaps for the planner

1. **The core part is not wired.** `motion.md` puts the state in the core, area `Overlay`, part `Motion`. This package
   owns `holm-ui` and `holm-view` only, so `Motion` is a pure engine in `holm-view`: every input of *Events in* is one
   method, every effect and fact of *Effects and facts out* is one `Out`. The area `Overlay` (package 3.5, which owns
   `holm-core` there) keeps one `Motion`, turns `Out` into scheduler entries (`Overlay(Frame)`, `Overlay(AiRing)`), facts,
   `Disk::Save(Holm3)` and `Log::Diag`, and calls `end_step` right after `Pick`. The `Fact` variants (`ShapeTarget`,
   `ShapeMoving`, `ShapeAtRest`, `Lean`, `NotchScreen`, `AnimationsInForce`, ...) do not exist yet.
2. **`NotchState`, `OpenPage`, `ViewFacts`.** `Motion` needs the shown state, the page and what main holds; these types are
   defined in `holm-view::motion` after `notch-cards.md` R1 to R14. `Pick` (also `holm-view`) should use the same enum.
3. **HUB-012 hidden switch (M7.5)** is the core area `Hub` (`hub.md`), not built here; its UI test of the General page
   waits for package 3.7.
4. **Drawing.** Keeping the content of a fading view per `State(s)`, the running part number `n` for rows, the shear of
   content, the fade of a hidden notch (`NotchView.fade`) and the toolkit frame callback are `holm-ui` drawing parts that
   need the widgets and the painter (packages 3.3 and 3.5). The functions they call are here.
5. **Frame period (conflict 1)** is still open; `Motion` uses the `NotchScreen` period, 16 ms if none.
6. **Doc questions.**
   - Which values `ShapeMoving.from` and `ShapeAtRest` carry: taken here as the spring values with the drawn limits of M3
     step 3, without the lean's height squash, lean 0.
   - A retarget that lands within the tolerances puts every spring at rest at once: no frame runs, so `ShapeAtRest`
     is sent in the same call after `ShapeMoving`.
   - Whether a tween started before a `Bounce` change keeps its old curve: kept (M8.3 "a running motion finishes with
     its old values"); new tweens use the new curves.
   - `Resumed` and the switch turning off also end running tweens; a `NotchScreen` jump keeps them (as the state table).
