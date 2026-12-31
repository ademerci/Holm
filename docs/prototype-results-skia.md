# Prototype results: pieces with candidate 2 (skia-safe)

`docs/design/prototype.md` part B step 4 runs P1 to P7 with candidate 1, then with candidate 2. This file holds
the candidate 2 run beside candidate 1 from the same CI run,
[52970825071](https://github.com/ademerci/Holm/actions/runs/52970825071) (both jobs green; `windows-latest`
and `ubuntu-latest`, Linux under Xvfb without window manager). The step *Pieces P2 P3 P6 P7 (skia-safe)* in
`prototype.yml` runs `shell-skia`, built from source in the painter-skia step, through the same pieces code.

## Per piece and system

| piece | vello_cpu Windows | skia-safe Windows | vello_cpu Linux | skia-safe Linux |
| --- | --- | --- | --- | --- |
| P1 pictures (closed, closed-neon) | drawn; clock text box 438 17 61 26 | drawn; same box | drawn; same box | drawn; same box |
| P2 springs: frames, longest gap (limit 33 ms), median gap, drawing median, frames at rest | passed: 124, 16.7 ms, 16.2 ms, 0.65 ms, 0 | passed: 123, 16.8 ms, 16.1 ms, 0.80 ms, 0 | passed: 124, 16.2 ms, 16.1 ms, 0.79 ms, 0 | passed: 123, 16.3 ms, 16.1 ms, 0.78 ms, 0 |
| P3 click beside / on rim (shell line) | passed; rim 1 off white (limit 1) | passed; rim 1 off white | passed | passed |
| P4 text field, input methods | not built yet | not built yet | not built yet | not built yet |
| P5 picture (text box) | drawn, 165x79 | drawn, 165x79 | drawn, 178x78 | drawn, 178x78 |
| P6 GIF: frames, latest frame (limit 16 ms), hidden/minimized/covered, dropped | passed: 92, 2.4 ms, 0, 30 of 30 | passed: 92, 1.5 ms, 0, 30 of 30 | passed: 92, 0.2 ms, 0, 30 of 30 | passed: 92, 0.1 ms, 0, 30 of 30 |
| P7 scroll: laid out only in view, changed bubble redraws, screen reader nodes | passed: 11 to 15 of 200, 1 rectangle, 203 nodes | passed, same | passed, same | passed, same |

## Findings

- Every built piece passes with skia-safe on both systems, with the same layout numbers as vello_cpu (text
  boxes, bubbles laid out, scroll offsets, redrawn rectangle). The pieces do not separate the painters.
- P2: both stay on the 60 Hz frame (longest gap 16.3 to 16.8 ms). Drawing time per frame is under 1 ms for
  both; skia is 0.15 ms slower on Windows and equal on Linux.
- P6: skia's latest frame is a little earlier on Windows (1.5 against 2.4 ms); both far under 16 ms.
- P3 and P7's tree are shell code and come out equal, as expected.

## Still open

- P4 (input methods, Narrator, Orca) is not built for either painter, so it has no candidate 2 run.
- P5 on the real desktop, P1 window behaviour (sleep, corners, maximized), P6 minimized on Linux and P2 on a
  120 Hz screen are hand checks for both candidates.
- The picture comparison of P1, P5 and P7 against each other and 2.10.1 waits for the owner.
- One run only; P2's rule asks for the median of 3 runs for the gap numbers.
