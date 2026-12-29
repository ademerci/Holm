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
bubbles. Not measured yet: M2, M5, M6, M7 and the timing of the pictures.
