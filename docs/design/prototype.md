# Prototype

Binding sources: `docs/architecture.md` sections 3.5, 5.3 to 5.7, 10 and 11, `docs/baseline.md`, `docs/open-decisions.md` (R9, OVL-045,
UPD-015, UPD-016, UPD-036, UPD-041, WIN-007, WIN-008, WIN-054, LNX-006), and the design documents `crates.md`, `events-and-effects.md`,
`overlay-window.md` and `crypto.md`, which hand questions to this document. A value marked *proposal* is a guess of this draft that the
planner must confirm.

**Conflicts for the planner**

1. **When the prototype runs.** `baseline.md` and `status.md` call it the UI prototype of Phase 4, after STOP 1. `architecture.md` 12
   (risk 1) speaks of the "first prototype week", and `crypto.md` makes the `aws-lc-rs` run "the first job of the prototype". This draft
   follows `baseline.md`: nothing here is built before the owner's yes at STOP 1. The library run of `crypto.md` and the floor measurement
   (job M1) need no painter and are the first two jobs after STOP 1.
2. **Window size on Windows.** `overlay-window.md` conflict 1 keeps the window box fixed (OVL-001) while architecture 5.7 lets the window take
   the size of each picture. This document does not settle it; job P1 measures both ways so the planner can.
3. **Alpha 1 for the click rim.** `overlay-window.md` conflict 2 paints the hit rectangle with alpha 1 of 255. Job P3 checks whether that
   shows; a visible result goes to the planner and `open-decisions.md`, not into this document.

## Purpose

Before 14,000 lines of UI are written, the prototype proves that a transparent, click-through notch drawn on the processor works on both
systems and fits the memory limits. It builds the same seven test pieces with two painters on one shell of our own and measures them with
the method of `baseline.md`. The user gets a new Holm that looks like 2.10.1 and costs less, chosen by measurement and not by taste.

## Features

This document owns no feature. It decides, by measurement, the open rows that other documents name:

- the painter row of `crates.md` (`vello_cpu` with `tiny-skia` as path fallback, or `skia-safe`): section *Steps*, part D;
- UPD-016 (no switch for the graphics card; the drawing technique is chosen here, owned by `update.md`): part D;
- OVL-045, UPD-015, UPD-041, WIN-007, WIN-008, WIN-054, LNX-006 ("only if a measurement shows a need", rule R9): part C, job M7. Their
  owners keep them; this document only delivers the number.

## State

The prototype is a throwaway program in its own folder `prototype/` of the repository, outside the workspace of the real crates, so that
its crates never enter the edge table of `crates.md`. None of the real crates exists yet: the shapes it needs are copied by hand from
the design documents. It keeps:

| What | Where | Lifetime |
| --- | --- | --- |
| The two painter modules (`paint_vello`, `paint_skia`) behind one trait `Painter`, one build each (cargo features `paint-vello`, `paint-skia`). The trait holds only what the pieces draw: fill a path, gradient, shadow, glyphs, picture, clip | `prototype/` | deleted with the losing row of `crates.md` |
| The shell: `winit` window, presenter per system, input region, text with `parley`, layout with `taffy`, `accesskit` | `prototype/` | the winning shell is the start of `holm-ui` and the backends' `OverlayWindow`; the rest is deleted |
| Test data: hand-written view models, one test GIF (320 x 240, 30 frames of 100 ms), 200 made-up chat bubbles (1 to 300 characters, among them German, Japanese, Arabic and emoji), the frozen clock of architecture 5.3, the spring table of P2 (all sizes *proposal*) | `prototype/fixtures/` | kept as fixtures of the self-test |
| Three small programs of their own: the library run (`crypto-check`), the backend probes of M3, the TLS probe of M4 | `prototype/` | deleted after the decision |
| Measurements and hand checks | CI artifacts; one table per run in `docs/prototype-results.md` (new file; the job uploads the table as an artifact, a person commits it) | kept |

Nothing is written to a Holm data folder. The prototype starts with `HOLM_DATA` set to a fresh temporary folder and reads no real file.

Every build that is measured is a release build with the static C runtime on Windows, full link-time optimisation, one code unit,
optimisation level 3, stripped, `panic = "unwind"` (architecture 9), and the built-in fonts of `widgets-and-text.md` inside the file
(*proposal*, the settings the real program is expected to ship with).

## Inputs and outputs

The prototype has no core and no workers. It uses only the shapes the real program will use, so that what is measured is what is built:

- **In:** window and input events from `winit`, turned into `Event::Ui(Intent)` as `events-and-effects.md` says; `Timer(TimerKey)` from a
  small copy of the scheduler for animation frames and GIF frames; `Resumed` from the backend for the sleep check of job P1.
- **Out:** one `Ui` view update per batch; the presenter call "show these pixels, these areas changed" (architecture 5.2); the
  `OverlayWindow` calls of the platform trait (region, input shape, never activate, topmost, exclusion from capture).
- **No** `Disk`, `Net`, `Session` or `Sound` effect exists in the prototype. A build that contains a network crate fails the job. The
  only exception is the TLS probe of M4, a program of its own that shares no build with the pieces and talks to 127.0.0.1 only.

## Steps

### A. The seven test pieces

Each candidate builds all seven on Windows and on Linux (architecture 5.5). Each piece has a pass line that a test or a measurement checks.

| No. | Piece | Pass line |
| --- | --- | --- |
| P1 | Closed notch over other windows, at the top of the primary screen, with shadow, design Classic | stays above a normal and a maximized window; no black or grey corner; after `Resumed` still above (CI sends the event itself, a hand check sleeps the computer); the process has no graphics device (no graphics library in the dependency scan); `closed.png`, posed as in OVL-046, within the comparison rule of architecture 5.3 against 2.10.1 and between the two systems |
| P2 | Opening and closing with the springs, between the closed shape (150 x 30, radius 15, ear 10) and an open one of 520 x 300, radius 32, ear 10, scale 1, filled with the design's background, the clock text and eight icons; the table values of `motion.md` M4 (Grow to open, Shrink to close), without softening or jelly (the open content is *proposal*) | width, height, radius, ear and scale at 0, 16, 33, ... ms equal the spring table within 0.001 (scale: 0.00001); between two presents never more than 33 ms in 120 steps (longest and median gap and drawing time are written down, also on a 120 Hz screen by hand, `motion.md` conflict 1); drawing stops when the springs rest (0 frames in the next 10 s) |
| P3 | Click-through beside the notch | a click 1 px outside the hit rectangle reaches a probe window below, which logs the button press; a click on the rim reaches the notch (clicks are injected: `SendInput` on Windows, XTEST on X11); Windows: on the light design Paper, over a white window, the alpha 1 rim of `overlay-window.md` differs by at most 1 of 255 from alpha 0 in a screen capture taken with exclusion off, and a person looking at the screen sees no rim |
| P4 | A window with a text field: German with umlauts, Japanese through the system input method, Arabic text right to left | composed text shows at the cursor; candidate box at `ime_cursor_area`; selection and word movement work in all three; Narrator and Orca read the field's name and value |
| P5 | The emoji "family" (one joined sequence) and one flag | each drawn as one glyph with colour, from the system emoji font on both systems (Windows has no flag glyphs in its font; there the two letter signs are the pass) |
| P6 | One GIF, in the window of P4 | frames at their own times (within 16 ms); no frames drawn while the window is hidden or minimized, or covered where `winit` reports it; decoded frames dropped when it closes |
| P7 | A list of the 200 bubbles that scrolls | wheel, Up, Down, Page Up, Page Down, Home and End scroll; only bubbles in view are laid out and drawn; one changed bubble redraws only its rectangle; screen reader reaches each bubble |

The **spring table** is made once from the equations of `motion.md` M2 by a short Python script, a second implementation, and committed
in `prototype/fixtures/`. Nothing is recorded from 2.10.1 for it (`ci.md`, *Steps* V).

**Reference pictures.** Only `closed.png` exists on both sides. It is made by running the released 2.10.1 with `HOLM_SELFTEST` in a
fresh runner profile with the settings of `ci.md` *Steps* V (table, last row); this step needs no recorder and is the first thing P1
needs. 2.10.1 has no picture of P5 or P7: their pictures are compared between Windows and Linux and between the two candidates, and the
owner looks at them once.

The exclusion from screen capture is on for every piece on Windows (`WDA_EXCLUDEFROMCAPTURE`; on a Windows that refuses it the result
is written down, as `overlay-window.md` step 12 expects). It is checked with a whole-screen capture by the system's own call (`BitBlt`):
the notch must be missing. X11 has no exclusion (`overlay-window.md`, `platform-linux.md`: windows are painted black by the real
program when a screen is shared), so there is nothing to check on Linux and no candidate fails for it.

**Hand checks.** A runner has no person, no sleep, no Japanese input, no screen reader and no desktop with a compositor. The hand checks
are: P1 after real sleep and on a real desktop, P1 and M1 on Windows 10, P3's rim, P4, P5 on the real desktop, the screen reader part of
P7, M3 with music, and the runs marked "by hand" in M2 to M7. The owner, or a tester the owner names, does them on his or her own
machines, with made-up content only. Each gives one line in `docs/prototype-results.md`: check, candidate, system and desktop, who,
date, passed or failed. A check without a line is not passed, and part D waits for it.

### B. Order of work

1. **Library run** of `crypto.md` with `aws-lc-rs` on both systems (needs no window).
2. **M1, the floor:** an empty transparent `winit` window with our presenter, both systems. This answers the first question of
   architecture 5.4: does `winit` plus the presenter keep half see-through pixels and the input region on Windows 10, Windows 11,
   X11 and XWayland, and the capture exclusion on Windows. If not, the backend creates the notch window itself (way out of risk 1) and M1 is repeated.
3. **M3 and M4** (all Windows backends one by one; TLS with the platform certificate check). Steps 2 and 3 need no painter; they tell
   whether 35 and 43 MiB are possible at all.
4. **P1 to P7 with candidate 1**, then **with candidate 2.** Candidate 2 needs Skia built from source with the static C runtime in CI
   (architecture 5.4); if within one week (*proposal*) of the first commit of `paint_skia` two clean CI runs of one commit do not both
   build it, candidate 2 is ruled out by its own rule.
5. **M2, M5, M6, M7** per candidate (part C).
6. **Decision** (part D), written into `docs/prototype-results.md`, then the losing rows of `crates.md` are deleted.

### C. The measuring plan

Sizes, memory, start time and processor time are taken by `tools/measure.py` with the method of `baseline.md` (same runners, 25 s rest,
60 s of processor time, start time as the median of 10 starts, the live service names pointed at 127.0.0.1); the whole script runs 3
times and the median counts, on `windows-latest` and `ubuntu-latest`. Extra steps needed by a job are added to that script, not to a
second one. P2's frame gaps follow the same rule: the longest gap of each of 3 runs, the median of those.

| Job | What | Compared with |
| --- | --- | --- |
| M1 | empty window and presenter: private memory, working set, first picture | architecture 11.2 step 1 (1.5 MiB private, 12.7 MiB working set without `winit`) |
| M2 | closed notch by each candidate: private memory, working set, peak working set, program size | private at most 20 MiB on Windows (part D); 11.1 rows "Painter and pixel buffers" and "Fonts", and the file budget |
| M3 | Windows only. One probe per backend that architecture 11.1 names (media sessions, Core Audio volume and meter, network, Bluetooth, devices, notifications, location, root certificates, SQLite) and one for the camera and microphone notices: it registers or reads once as the real backend would, then only pumps messages. Each started alone, then all in one process; on the runner idle, once by hand with music playing | 11.1 first row: 5 MiB for the process with all of them |
| M4 | the TLS probe: a connection to a local test server with the platform certificate check, memory before and after. The test root certificate is added to the trust store of the CI runner only, never to a person's computer | 11.1 row "TLS" (3 MiB) |
| M5 | snow: a window of 980 x 740 at scale 1 showing the still page of P7, with 44 flakes moving every 33 ms as `winter-and-verity.md` W6 and W12; once redrawing only the old and new boxes of the flakes, once everything; seconds of processor time a minute | the variant with flakes only, against 2.8 / 7.3 s (Windows / Linux); the old program used 11.3 / 29 s |
| M6 | wake-ups a minute at rest, counted by the app and from outside for 10 minutes, as `ci.md` *Steps* M | Linux 10, Windows 50 (`events-and-effects.md`) |
| M7 | the R9 questions below, on the winning candidate and, where the number depends on the painter, on both | below |

P1 additionally measures, on Windows, the window box fixed versus following the picture (conflict 2): private memory and time per
picture for the open and closed notch. The pieces themselves use the fixed box of `overlay-window.md`.

**M7: when a remedy is needed.** Each remedy is measured off and on. The result is a number and the word "needed" or "not needed".

| Remedy | Measured | Needed if (limits marked *proposal*) |
| --- | --- | --- |
| Giving memory back (UPD-015, WIN-008, LNX-006) | open the notch, open the window with GIF and bubbles, close it; read working set or resident memory 5 s and 60 s later, and at rest | without it: working set over 43 MiB (Windows) or resident over 75 MiB (Linux) (11.1), and with it below |
| Efficiency mode (UPD-041, WIN-054) | idle processor time of 60 s; P2's gaps; by hand, Task Manager shows the mode | idle processor time at least 20 % lower, beyond the spread of the 3 runs, and P2's 33 ms line still holds (*proposal*) |
| Precise clock during animation (WIN-007) | by hand on a 60 Hz screen: gaps between presents | without it any gap over 25 ms, so a skipped frame, and with it none (*proposal*) |
| High-resolution wait of `events-and-effects.md` | a 40 ms entry, 1,000 times | it must be within 2 ms on average |
| Three fullscreen signals together (architecture 3.5) | by hand, 60 minutes of normal use of Windows 11: the 1.5 s check, the front window event and `ABN_FULLSCREENAPP`; the log holds time, signal and yes or no, never a title or a program name (*proposal*) | the 1.5 s check goes only if the two events together miss no change; if not run, it stays |

### D. How the painter is chosen

The order of judgement is that of architecture 5.5 and is not changed here. Each step has a pass line:

| Step | Judged | A candidate passes when |
| --- | --- | --- |
| 1 | hard rules of the brief | one file, static C runtime, no graphics card, both systems, no own cryptography |
| 2 | private memory on Windows at rest | M2 at most 20 MiB: the early sign of risk 2, since the prototype lacks core, designs, chat and TLS (11.1) |
| 3 | picture comparison (architecture 5.3, with its text exception) | `closed.png` as in P1; P5 and P7 accepted by the owner |
| 4 | drawing time with snow | M5 with flakes only at most 2.8 s (Windows) and 7.3 s (Linux) a minute |
| 5 | screen reader | it reads the test window on both systems (P4, P7) |
| 6 | lines of code we must own | no pass line: the two numbers of Rust lines, without tests and fixtures, are written down |

A candidate that meets a "ruled out if" line of architecture 5.4 is out before step 2 (so candidate 1 is out above 11.3 s a minute with
snow, and merely fails step 4 between 2.8 and 11.3 s). The first step at which one candidate passes and the other fails decides. If none
of steps 1 to 5 separates them, the smaller program file wins (*proposal*; a smaller file also tends to mean fewer C parts). If both
fail step 2, the owner is told and the limit is not raised quietly.

### State table of one candidate

| State \ Event | build passes | build fails | piece passes | piece fails | measurement within limit | measurement over limit |
| --- | --- | --- | --- | --- | --- | --- |
| Building | Pieces | Out if the build rule of 5.4 is broken, else fix and stay | not possible | not possible | not possible | not possible |
| Pieces | stay | Building | stay; Measuring when P1 to P7 pass | stay and fix; Out if a "ruled out if" line is met | not possible | not possible |
| Measuring | stay | Building | stay | Pieces | stay; Judged after M7 | write the number and stay; Judged after M7; Out only by part D or a "ruled out if" line |
| Judged | stay | stay | stay | stay | stay | stay |
| Out | stay | stay | stay | stay | stay | stay |

"Not possible" means the event cannot occur in that state. The table is the planner's bookkeeping in `docs/prototype-results.md`, not
code. P4 and most of P6 and P7 are the shared shell: when they fail after two weeks, that is risk 3 (next section) and strikes neither
candidate.

## When something goes wrong

| Step | What can fail | What happens | Tried again |
| --- | --- | --- | --- |
| Library run | `crypto-check`, written from the format documents with the computed vectors of `crypto.md` *Tests*: a vector differs, the 138-byte key is not read or written, a bad point is accepted | `holm-crypto` takes the alternative of architecture 8.4 (`crypto.md`); the painter work is not blocked | with the alternative |
| M1 | black corners, clicks caught beside the notch, on Windows a capture shows the notch | risk 1: backend creates the notch window itself | M1 again with the own window |
| M1, M3, M4 | floor already over 20 MiB private or 43 MiB working set (risk 2; a floor over it means M2 is over it too) | the owner is told before any painter work (risk 2) | after the owner's answer |
| Skia build | not reproducible, exe does not start on a clean Windows | candidate 2 is out (its own rule) | no |
| P4 | Japanese input or Narrator still failing after two weeks, or the test window over 3,000 lines | risk 3; Slint is looked at again for the Holm window alone (architecture 5.6) | by the planner's choice |
| Picture compare | text alone breaks 1 % | text areas by position, width and mean brightness; the owner sees both pictures once (architecture 5.3 point 6) | no |
| Any job | a network crate is linked, or a live service name is resolved outside 127.0.0.1 | the job fails | after the cause is removed |

Nobody uses the prototype as a program; what is seen of it is the CI log and `docs/prototype-results.md`.

## Limits

All limits are those of architecture 11.1 and `baseline.md`; none is set here. The prototype's own numbers:

| What | Value | Reason |
| --- | --- | --- |
| Runs per measurement | 3, median (start time: 10 starts in each) | `baseline.md` |
| Frame time in P2 | at most 33 ms | risk 9 |
| Code of the test window (its own `.rs` files, without tests and fixtures) | 3,000 lines | risk 3 |
| Time box for P4, from its first commit | two weeks | risk 3 |
| Time box for a reproducible Skia build | one week | *proposal* |
| Clean CI build | at most 20 minutes; longer is written down as the early sign of risk 8 and rules nothing out | risk 8 |
| Chat bubbles in P7 | 200 | architecture 5.5 |
| Private memory in M2 | 20 MiB | risk 2 |

## Windows and Linux

- Every piece and every job runs on both, except M3 (Windows backends), M4's trust store step (done the Linux way there), capture
  exclusion and the Windows remedies of M7. A candidate that passes on one system only is out (AGENTS rule, architecture 10).
- Windows: presenter `UpdateLayeredWindow`; P1 and M1 also on Windows 10 (a hand check, since the runners have Windows Server 2025).
  Screen reader: Narrator.
- Linux: 32-bit window with input shape on X11 and XWayland; presenter with shared-memory images. P1 and M1 on at least GNOME and KDE in
  their X11 and Wayland sessions (*proposal*: the "usual desktops" of architecture 5.4). Screen reader: Orca. CI runs under Xvfb without a
  compositor, so P1, P3 and P5 need a real desktop in addition.

## Tests

| Test | Proves | Real system |
| --- | --- | --- |
| Spring numbers of P2 against the spring table | motion equal to `motion.md` | no |
| `closed.png` against 2.10.1 and between systems | look within architecture 5.3 | CI |
| Pictures of P5 and P7, both systems and candidates | same content everywhere | CI, owner looks |
| Click probe of P3 with an injected click | click-through and rim | CI; by hand on real desktops |
| Capture probe | exclusion from screen capture | Windows |
| Input method check of P4 with the system's Japanese input | composing, cursor area | yes, both, by hand |
| Screen reader reading P4 and P7 | names and values | yes, both, by hand |
| `tools/measure.py` jobs M1 to M7 | numbers for part D and for R9 | CI, plus the hand runs of parts A and C |
| Dependency scan of `prototype/`, TLS probe left out | no network crate, no graphics library, no crate forbidden by `crates.md` table F1 | no |

## Not in this document

- How the real window, presenter and input region work: `overlay-window.md`, `platform-windows.md`, `platform-linux.md`.
- Spring equations and drawing stop: `motion.md`. Widget set, focus and input methods in the real app: `widgets-and-text.md`.
- Which crate stays in the edge table: `crates.md`, after part D.
- The measurement job in CI after the prototype: `ci.md`.
- Left open: the values marked *proposal*; who does the hand checks and on which machines (the owner); the decisions of conflicts 2 and 3,
  which wait for the numbers of P1 and P3.
