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

### Part D: no decision yet

Step 1 (hard rules) passes for both on both systems. Steps 2 (M2) and 4 (M5) have no numbers for either
candidate, step 3 waits for the owner, step 5 waits for the screen reader nodes and the hand checks. Since no
step separates them, no painter is chosen and no `crates.md` row would go yet. When one is chosen, the rows of
the other painter go (skia chosen: `vello_cpu` and `tiny-skia`; vello chosen: `skia-safe`; crates.md lines 228-230).
