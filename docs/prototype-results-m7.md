# Prototype results: M7, giving memory back

Job M7 of `docs/design/prototype.md` (part C), line *Giving memory back* (UPD-015, WIN-008, LNX-006).
Run 52977347823 on `feature/rust-proto-m7`, commit f934247, vello build, CI runners (Windows: `windows-latest`;
Linux: `ubuntu-latest` under Xvfb).

## What runs

`shell --piece m7` (remedy off) and `shell --piece m7-giveback` (remedy on), piece `M7` in
`prototype/crates/pieces/src/lib.rs`. The program reads its own working set (Windows, `K32GetProcessMemoryInfo`)
or resident memory (Linux, `VmRSS` of `/proc/self/status`):

1. at rest 25 s after start;
2. the notch opens and closes with the springs (piece P2, 120 frames, then 10 s at rest);
3. the GIF window opens and closes (piece P6), then the window with the 200 bubbles (piece P7);
4. readings when the windows closed, 10 s and 60 s later.

The remedy is one call: `SetProcessWorkingSetSize(GetCurrentProcess(), -1, -1)` on Windows, `malloc_trim(0)` on
Linux, made 6 s after start, after the notch came to rest (P2 ends 10 s after rest, so it is 10 s, not 6 s) and
5 s after the windows closed.

## Numbers (MiB)

| | Windows off | Windows on | Linux off | Linux on |
| --- | --- | --- | --- | --- |
| at rest (25 s) | 9.67 | 0.39 | 10.21 | 10.85 |
| when the windows closed | 79.52 | 72.20 | 44.32 | 44.64 |
| 10 s after closing | 76.75 | 0.45 | 44.32 | 41.61 |
| 60 s after closing | 76.72 | 2.24 | 44.32 | 41.61 |

## Word

| | judged on (larger of rest and 60 s, without it) | limit | word |
| --- | --- | --- | --- |
| Windows | 76.72 MiB working set | 43 MiB | **needed**: over without it, 2.24 MiB with it (under also with it, so no word to the owner) |
| Linux | 44.32 MiB resident | 75 MiB | **open**: under without it; core and chat are missing. `malloc_trim` gives back only about 3 MiB: most of the resident memory is mapped program, libraries and fonts, not free heap |

## Still open

- The growth of M3 and M4 (the second half of the Windows judgement) is not added: M3 and M4 have no run in this
  sequence yet.
- GIF and bubbles open one after the other in two windows (P6, then P7), not together in one window.
- One run per mode; no repeat.
