# Baseline: what the old Holm costs

State: **measured** for release 2.10.1 on GitHub's runners, three runs per system on
2026-12-22. The limits at the end are a proposal; they become binding with the owner's yes at
STOP 1 and are checked again after the UI prototype (Phase 4), because the toolkit decides most
of them.

## Method

Workflow *Baseline* (`.github/workflows/baseline.yml`) downloads the release files of `v2.10.1`
and runs `tools/measure.py` on `windows-latest` (Windows Server 2025, 4 processors) and
`ubuntu-latest` (kernel 7.0, 4 processors, under Xvfb at 1920x1080, no compositor, no graphics
card). The same script will measure every Rust build, so old and new are compared by one method
on the same kind of machine.

- **File size:** the program file itself (`Holm.exe`, `Holm`).
- **Start time:** from creating the process until its first visible window exists; one start that
  is not counted, then 10 starts, the median. The window is looked for every 10 ms on Windows and
  about every 20 ms on Linux (`window_poll_ms` in the result), so smaller differences mean nothing.
- **Idle:** one start, 25 s of waiting, then memory and threads are read once and processor time
  (user and kernel, all threads) is summed over 60 s. The clocks tick in steps of 10 ms (Linux)
  and about 16 ms (Windows), so readings below about 100 ms a minute are only "a few ticks".
- **Network:** the names of Holm's relay, of ntfy.sh and of the transit relay point to 127.0.0.1
  on the runner. The measured app never reaches a live service.
- **Data:** released 2.10.1 ignores `HOLM_DATA` (dev and bench builds only), so the runner's own
  fresh user profile is the data folder. Three settings are written before the first start:
  `{"AccountOffered": true, "WinterFeatures": 0, "WinterSidebarHat": false}`; everything else is
  at its default. Why: see *A fresh profile is not idle*.

Not covered by this method: a real desktop with a graphics card and a compositor, music playing,
friends, notifications, an open notch, long run times (memory growth over hours), battery use.
The numbers compare builds on the same runner; they say little about one particular laptop.

## Idle: notch closed, no window, no seasonal effects

Run 51082908574, attempts 1 to 3. The Linux screenshot of each run shows the closed notch with
the clock and nothing else.

| Measure | Windows (3 runs) | Linux (3 runs) |
| --- | --- | --- |
| Program file | 177.0 MiB | 117.8 MiB |
| Download (`.zip` / `.tar.gz`) | 69.2 MiB | 50.2 MiB |
| Start time, median of 10 | 0.94 / 1.01 / 0.90 s | 1.23 / 1.01 / 1.07 s |
| Working set / RSS | 42.7 / 46.6 / 43.1 MiB | 147.8 / 149.2 / 149.0 MiB |
| Memory of this process alone (USS) | 34.8 / 38.2 / 34.9 MiB | 118.0 / 118.7 / 118.7 MiB |
| Private bytes | 38.5 / 38.5 / 38.4 MiB | not read |
| Peak working set | 122.6 / 122.6 / 122.7 MiB | not read |
| Threads | 26 | 18 |
| Idle processor time | 31 / 31 / 78 ms a minute | 40 / 40 / 40 ms a minute |

What the numbers say:

- Old Holm is already frugal when idle: two to five clock ticks of processor time a minute. The
  rewrite cannot be measurably better here with this method; the limit is "not worse".
- On Windows the working set is small because old Holm gives its memory back to the system after
  the start; the peak (123 MiB) is what it needs while starting. Both numbers count.
- On Linux nothing is given back: 148 MiB stay resident.
- The start time differs by up to 0.2 s between runs on the same runner image. One run is not
  enough to compare two builds; use the median of three runs.

## A fresh profile is not idle

Runs 51081185530 (Linux only; Windows failed to unpack) and 51082110113, without the three
settings. Four seconds after the first start Holm opens its window on the *Profile* page with
the sign-in offer (ACC-002), and in December snow falls in that window (DSN-025 and following).
The two Linux screenshots show the window with flakes in different places.

| Measure | Windows | Linux |
| --- | --- | --- |
| Start time, median of 10 | 0.69 s | 1.00 / 1.02 s |
| Working set / RSS | 149.3 MiB | 165.4 / 165.6 MiB |
| Memory of this process alone (USS) | 113.9 MiB | 135.3 / 135.8 MiB |
| Private bytes | 57.4 MiB | not read |
| Processor time | 11.3 s a minute | 28.3 / 29.2 s a minute |

Nearly all of the processor time is on one thread (Linux: the main thread, 28.6 of 29.2 s). So an
animation that runs without end in an open window costs old Holm a fifth to a half of one
processor core. This state is a second measuring point for the rewrite (window open, snow
falling), and it is where the rewrite can be visibly better.

The start time in these runs was lower than in the idle runs (Windows 0.69 s against 0.90 to
1.01 s). Whether reading a settings file costs that much or the runners differed is not known;
it needs runs of both states on the same runner.

## For comparison only: the WPF app of 2026-11-02

Workflow *Footprint* of the old repo, run 41426752341 (commit `e10498e`, project `WinNotch`,
exe 82.5 MiB), `windows-latest`, average of 3 rounds: private 147.8 MiB, working set 21.3 MiB,
peak 256.3 MiB, idle processor time 56 ms a minute, 19 threads. A different app and a different
script; not a baseline.

Known from the old repo's notes (`AGENTS.md` §3, not measured again): the old app draws with Skia
on the processor because its GPU path held about 290 MB more private memory when idle. The
runners have no graphics card, so all numbers here are for drawing on the processor.

## Limits (proposal)

"Measurably smaller and faster" as numbers, measured by *Baseline* on the same runners, median
of three runs, in the idle state above unless said otherwise. A build that misses a limit does
not pass CI once the limit is binding.

| Measure | Old, Windows | Limit, Windows | Old, Linux | Limit, Linux |
| --- | --- | --- | --- | --- |
| Program file | 177.0 MiB | 40 MiB | 117.8 MiB | 40 MiB |
| Download | 69.2 MiB | 20 MiB | 50.2 MiB | 20 MiB |
| Start time | 0.94 s | 0.45 s | 1.07 s | 0.50 s |
| Private bytes | 38.5 MiB | 35 MiB | not read | n/a |
| Working set / RSS | 43.1 MiB | 43 MiB | 149.0 MiB | 75 MiB |
| Peak working set | 122.6 MiB | 80 MiB | not read | n/a |
| Idle processor time | 31 ms a minute | 80 ms a minute | 40 ms a minute | 80 ms a minute |

- Size and start time: a quarter and a half of the old values. These are the certain gains of a
  native program without a bundled runtime.
- Idle processor time: old Holm is at the floor of what this method can see; the limit is the
  highest old reading, so "not worse", not "better".
- **Memory on Windows is the hard one.** Old Holm ends at 38.5 MiB private after giving memory
  back. A Rust program with a UI toolkit, a text engine, fonts and a picture decoder is not
  certain to stay below that; the UI prototype of Phase 4 measures it for each candidate toolkit,
  and a toolkit that cannot pass is out. If none passes, that is reported to the owner instead of
  raising the limit silently.
- Linux memory: half of the old value.
- No limit yet for an open window with a running animation (old: 11.3 and 29.2 s a minute,
  see above): that state came from a fresh profile in December and cannot be produced again
  after 1 January without setting the clock. It gets a limit of a quarter of the old value once
  the script can start both apps with the window open and a fixed date.
- Limits for states not measured yet (music playing, notch open, a chat with pictures and GIFs,
  a running stream) are set when the script can produce these states for both apps.
