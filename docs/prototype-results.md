# Prototype results

First measured table of `docs/design/prototype.md`. Every number comes from the artifacts of CI run
[52570956618](https://github.com/ademerci/Holm/actions/runs/52570956618) (commit on `feature/rust-prototype`,
both jobs green), GitHub hosted runners (4 CPUs, Windows Server 2025 and Ubuntu, Xvfb). Hosted runners are
not user machines: read the numbers as a floor, not as a release figure. No decision (part D) is made here yet.

## M1, the floor (empty transparent window, `tools/measure.py`)

| | Windows | Linux |
| --- | --- | --- |
| file size MiB | 0.61 | 1.21 |
| start, median of 10 (s) | 0.018 | 0.028 |
| processes / threads | 1 / 7 | 1 / 1 |
| private MiB | 2.52 | not measured (USS 3.91) |
| working set / resident MiB | 13.29 (peak 15.16) | 6.43 |
| USS MiB | 2.14 | 3.91 |
| idle CPU ms per minute | 31.2 | 0.0 |

The Windows idle CPU was 0.0 in the run before (52568409705), so 31.2 is noise of one sample, to be repeated.
M1 checks passed on both: first picture presented, input region set, kinds reasserted after resume.

## M3, Windows backends one at a time (`probe-backends`, outbound blocked)

| probe | result | private MiB | working set MiB |
| --- | --- | --- | --- |
| empty | ok | 1.38 | 7.28 |
| media | ok | 2.17 | 14.68 |
| audio | 0x80070490 (no audio device on the runner) | 1.52 | 8.91 |
| network | ok | 2.04 | 11.62 |
| bluetooth | ok | 4.81 | 14.50 |
| devices | ok | 3.77 | 14.45 |
| notifications | 0x80070005 (access denied, unpackaged) | 1.88 | 10.91 |
| location | ok | 1.91 | 10.45 |
| roots | ok | 3.02 | 9.41 |
| sqlite | ok | 1.59 | 8.22 |
| camera-mic | 0x80070002 alone, ok in `all` | 1.40 | 7.32 |
| all in one process | as above | 7.05 | 26.31 |

Growth `empty` to `all`: 5.67 MiB private, over the 5 MiB limit of architecture 11.1 (recorded, not a gate).
Audio and notifications did not run for real on the runner; their cost is still open.

## M4, TLS with the platform certificate check (`probe-tls`, local wss on 127.0.0.1)

| | Windows | Linux |
| --- | --- | --- |
| private MiB before / connected | 0.83 / 4.05 | 0.20 / 0.79 |
| working set MiB before / connected | 4.75 / 12.07 | 2.97 / 5.79 |
| growth private / working set MiB | 3.23 / 7.32 | 0.59 / 2.82 |
| certificate check | passed (platform verifier) | passed (platform verifier) |

## P pictures with candidate 1 (vello_cpu 0.5.0, parley 0.14.0)

closed.png, closed-neon.png, p5.png and p7.png are drawn on both systems (artifact `paint-vello/`); text
boxes match within a few pixels between systems (p5: 165x79 Windows, 178x78 Linux). p7 lays out 15 of 200
bubbles. Not measured yet: M2, M5 and the timing of the pictures.

## Run 52587616435: both painters, pieces, M1 again, M6, M7

Artifacts of CI run [52587616435](https://github.com/ademerci/Holm/actions/runs/52587616435) (both jobs
green), same runners as above.

### The two painters side by side (P1 pictures, P5, P7)

| | vello_cpu 0.5.0 (candidate 1) | skia-safe 0.159.0 (candidate 2) |
| --- | --- | --- |
| build | in the normal build | Skia from source, raster only, no gl/vulkan/d3d; clean build 334 s Windows, 278 s Linux (LLVM 22 needed on Windows) |
| pictures drawn (closed, closed-neon, p5, p7) | both systems | both systems |
| p5 text box Windows / Linux | 165x79 / 178x78 | 165x79 / 178x78 |
| p7 bubbles laid out | 15 of 200 | 15 of 200 |
| painter lines (step 6, non-blank, non-comment, no tests) | 315 | 319 |

Picture comparison (step 3) needs the owner: `closed.png` against the 2.10.1 reference, `closed-neon.png`, P5 and P7.

### Pieces of candidate 1 (vello_cpu)

| piece | Windows | Linux |
| --- | --- | --- |
| P2 springs | passed: 125 frames, longest gap 16.8 ms (limit 33), 0 frames at rest | passed: 124 frames, longest gap 16.1 ms, 0 at rest |
| P3 click-through (shell line) | passed, rim in capture 1 off white (limit 1) | passed |
| P6 GIF | passed: 92 frames, latest 1.7 ms (limit 16), 0 while hidden/minimized, 30 of 30 dropped | passed: latest 0.1 ms, 0 while hidden/covered, 30 of 30 dropped |
| P7 scroll | passed: only bubbles in view laid out, one changed bubble redraws 1 rectangle | passed, same |

P7's screen reader nodes are not built yet (step 5 open). The P6 cover window had to be opaque on Linux:
the X server redirects ARGB windows, so a see-through cover never occludes.
The pieces were not run with candidate 2 yet.

### M1 again, M6, M7 (vello build, no `--piece`)

| | Windows | Linux |
| --- | --- | --- |
| file size MiB | 4.90 | 5.59 |
| private / USS MiB | 2.70 / 2.49 | USS 5.50 |
| working set / resident MiB (peak) | 13.79 (15.65) | 8.88 |
| idle CPU ms per minute, 3 runs | 0.0 / 0.0 / 0.0 (median 0.0) | 0.0 / 0.0 / 0.0 |
| M6 wake-ups per minute, 10 min | 3.0 (limit 50) | 0.0 (limit 10) |

The earlier 31.2 ms/min was one or two 15.6 ms ticks of Windows CPU accounting; three runs now give 0.0.
M6 is the bare shell: the closed notch's 1.5 s front-window check is not armed yet, so it is a floor.

| M7 remedy (Windows) | off | on | word |
| --- | --- | --- | --- |
| efficiency mode | idle 0.0 ms/min (3 runs) | 0.0 ms/min (3 runs) | not needed on the bare shell (no 20 % to win) |
| giving memory back | working set 13.68 MiB | 1.14 MiB after 10 s, 1.53 MiB after 60 s | open (under 43 MiB without it; core and chat missing) |

M2 and M5 were skipped with a warning: the shell has no `--piece p1` and no `--snow` yet.

### Part D (superseded below)

Step 1 (hard rules) passes for both on both systems. Steps 2 (M2) and 4 (M5) have no numbers for either
candidate, step 3 waits for the owner, step 5 waits for the screen reader nodes and the hand checks. Since no
step separates them, no painter is chosen and no `crates.md` row would go yet. When one is chosen, the rows of
the other painter go (skia chosen: `vello_cpu` and `tiny-skia`; vello chosen: `skia-safe`; crates.md lines 228-230).

## Run 52597089767: M2, M5 and step 5 for both painters

Artifacts of CI run [52597089767](https://github.com/ademerci/Holm/actions/runs/52597089767) (both jobs
green; the Windows job ran twice, the first attempt lost Skia's source download to an HTTP 500). New in the
shell: `--piece p1 --pose closed|open` (the notch drawn once in the fixed 560 x 310 box, then at rest),
`--snow flakes|all` on P7 (44 flakes of `winter-and-verity.md` W6 every 33 ms, crystals drawn as dots), both
painters through the same pieces code, and the accesskit tree of the P7 window. p7.png: the right-to-left
bubble now stays inside its box, aligned right, in both painters (parley aligned it to the wrap width).

### M2, closed notch at rest (`--piece p1 --pose closed`)

| | vello_cpu Windows | skia-safe Windows | vello_cpu Linux | skia-safe Linux |
| --- | --- | --- | --- | --- |
| program file MiB | 5.19 | 6.58 | 8.07 | 8.88 |
| private MiB (step 2 limit 20) | 4.14 | 4.77 | – | – |
| working set / resident MiB (peak) | 17.00 (20.37) | 19.16 (22.53) | 13.10 | 18.19 |
| USS MiB | – | – | 9.70 | 12.37 |
| M2 minus M1 private (11.1: 7 MiB for painter, buffers and fonts) | 1.35 | 1.98 | – | – |
| idle CPU ms per minute | 0.0 | 0.0 | 0.0 | 0.0 |

### M5, snow on the standing P7 window, processor seconds a minute (median of 3)

| | vello_cpu Windows | skia-safe Windows | vello_cpu Linux | skia-safe Linux |
| --- | --- | --- | --- | --- |
| flakes only (step 4 limit 1.7 Windows, 4.4 Linux) | 10.19 | 7.43 | 8.14 | 6.56 |
| everything | 10.27 | 6.58 | 8.47 | 6.14 |
| "ruled out if" line (old program, 11.3 / 29) | under | under | under | under |
| private MiB while snowing | 14.11 | 15.61 | – | – |

Flakes only costs as much as everything: each frame still ends in the painter's whole-frame `finish` and
the presenter's whole-buffer present (`shortcut:` in `P7::snow_frame`), so the boxes save only drawing. A
damaged-rectangle present and a partial `finish` are the first thing to try before M5 is read as final.

### Step 5, screen reader tree (P7 window: field `Test` and all 200 bubbles)

| | vello_cpu | skia-safe |
| --- | --- | --- |
| Windows, UI Automation (CI) | passed: 1 edit `Test` with its value, 1 list, 200 list items | passed, same |
| Linux, AT-SPI on its own a11y bus under Xvfb (CI) | passed: entry, list, 200 list items | passed, same |

The CI checks read the tree only; the hand checks (Narrator, Orca reading P4 and P7) are still required by
the hand-check table. P4's field stands in the P7 window until P4 is built (`shortcut:` in `a11y_tree`).

### Part D: no painter chosen

| Step | vello_cpu | skia-safe |
| --- | --- | --- |
| 1 hard rules | passed | passed |
| 2 M2 private at most 20 MiB | passed (4.14) | passed (4.77) |
| 3 pictures | accepted by the owner as equal (both draw the same pictures) | the same |
| 4 M5 flakes only | failed (10.19 / 8.14) | failed (7.43 / 6.56) |
| 5 screen reader | passed in CI (hand checks open) | passed in CI (hand checks open) |
| 6 owned lines (painter module, no tests) | 319 | 323 |

No step separates them: both fail step 4, for painter reasons (drawing time), and neither meets the "ruled
out if" snow line. By part D, no painter is chosen, no `crates.md` row is deleted, and the numbers go to the
planner and the owner. Skia draws the snow 27 % (Windows) and 19 % (Linux) faster but is still over the line;
vello has the smaller program and memory. If the owner sets step 4 aside, or both pass it after the
damaged-rectangle work, steps 1 to 5 do not separate them and step 6 chooses vello_cpu (319 against 323
lines); then the `skia-safe` row of `crates.md` goes (lines 228-230; `vello_cpu` and `tiny-skia` stay).

## Run 52970390316: M5 with damaged rectangles

Artifacts of CI run [52970390316](https://github.com/ademerci/Holm/actions/runs/52970390316) (both jobs
green, P1 compare passed). With `--snow flakes` each frame now draws only each flake's old and new box
(together in one small frame, apart when the flake wrapped or the frame was late) and presents only those:
Windows with one `UpdateLayeredWindowIndirect` whose `prcDirty` is their bounding box, from a DIB section kept
between presents; Linux with one `PutImage` per box. Glyphs outside a box are skipped. `--snow all` is unchanged.
An earlier try with 32 px squares (run 52764496876) gave Windows 1.83 (vello) and 1.73 (skia), still over the line.

### M5, snow on the standing P7 window, processor seconds a minute (median of 3)

| | vello_cpu Windows | skia-safe Windows | vello_cpu Linux | skia-safe Linux |
| --- | --- | --- | --- | --- |
| flakes only (step 4 limit 1.7 Windows, 4.4 Linux) | 1.20 | 1.39 | 0.70 | 0.70 |
| everything | 7.47 | 4.76 | 5.20 | 2.91 |
| private MiB while snowing (flakes only) | 13.34 | 15.61 | – | – |

On the development machine (Windows, vello_cpu) flakes only went from 26.0 to 2.75 s a minute with the same tool.

### Part D: vello_cpu chosen

| Step | vello_cpu | skia-safe |
| --- | --- | --- |
| 1 hard rules | passed | passed |
| 2 M2 private at most 20 MiB | passed (4.14) | passed (4.77) |
| 3 pictures | accepted by the owner as equal | the same |
| 4 M5 flakes only | passed (1.20 / 0.70) | passed (1.39 / 0.70) |
| 5 screen reader | passed in CI (hand checks open) | passed in CI (hand checks open) |
| 6 owned lines (painter module, no tests) | 319 | 323 |

Steps 1 to 5 do not separate them (both pass all), so step 6 decides: vello_cpu, 319 lines against 323. The
`crates.md` row that would go is `skia-safe` (line 230); `vello_cpu` and `tiny-skia` stay. The row is not deleted
here. Still open: the Narrator and Orca hand checks of step 5.
