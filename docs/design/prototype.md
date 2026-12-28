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
its crates never enter the edge table of `crates.md`. It keeps:

| What | Where | Lifetime |
| --- | --- | --- |
| The two painter modules (`paint_vello`, `paint_skia`) behind one trait `Painter` | `prototype/` | deleted with the losing row of `crates.md` |
| The shell: `winit` window, presenter per system, input region, text with `parley`, layout with `taffy`, `accesskit` | `prototype/` | the winning shell is the start of `holm-ui` and the backends' `OverlayWindow`; the rest is deleted |
| Test data: hand-written view models, one test GIF, 200 made-up chat bubbles, the frozen clock of architecture 5.3 | `prototype/fixtures/` | kept as fixtures of the self-test |
| Measurements | CI artifacts and one table per run in `docs/prototype-results.md` (new file, written by the job) | kept |

Nothing is written to a Holm data folder. The prototype starts with `HOLM_DATA` set to a fresh temporary folder and reads no real file.

## Inputs and outputs

The prototype has no core and no workers. It uses only the shapes the real program will use, so that what is measured is what is built:

- **In:** window and input events from `winit`, turned into `Event::Ui(Intent)` as `events-and-effects.md` says; `Timer(TimerKey)` from a
  small copy of the scheduler for animation frames and GIF frames; `Resumed` from the backend for the sleep check of job P1.
- **Out:** one `Ui` view update per batch; the presenter call "show these pixels, these areas changed" (architecture 5.2); the
  `OverlayWindow` calls of the platform trait (region, input shape, never activate, topmost, exclusion from capture).
- **No** `Disk`, `Net`, `Session` or `Sound` effect exists in the prototype. A build that contains a network crate fails the job.

## Steps

### A. The seven test pieces

Each candidate builds all seven on Windows and on Linux (architecture 5.5). Each piece has a pass line that a test or a measurement checks.

| No. | Piece | Pass line |
| --- | --- | --- |
| P1 | Closed notch over other windows, at the top of the primary screen, with shadow | stays above a normal window and a fullscreen window; no black or grey corner; after `Resumed` still above; closed-notch self-test picture within the comparison rule of architecture 5.3 |
| P2 | Opening and closing with the springs | spring positions at 0, 16, 33, ... ms equal the recorded values of `motion.md`; no frame later than 33 ms in 120 steps; drawing stops when the springs rest (0 frames in the next 10 s) |
| P3 | Click-through beside the notch | a real click 1 px outside the hit rectangle reaches the window below; a click on the rim reaches the notch; the alpha 1 rim of `overlay-window.md` invisible on a light design (picture compare against alpha 0) |
| P4 | A window with a text field: German with umlauts, Japanese through the system input method, Arabic text right to left | composed text shows at the cursor; candidate box at `ime_cursor_area`; selection and word movement work in all three; Narrator and Orca read the field's name and value |
| P5 | The emoji "family" (one joined sequence) and one flag | each drawn as one glyph with colour, from the system emoji font on both systems |
| P6 | One GIF | frames at their own times; no drawing while the window is hidden or covered; decoded frames dropped when it closes |
| P7 | A list of 200 chat bubbles that scrolls | scrolling by wheel and keyboard; only changed areas drawn; screen reader reaches each bubble |

Common to all pieces: the exclusion from screen capture is on (`WDA_EXCLUDEFROMCAPTURE` on Windows; on X11 our own work, as architecture
5.4 says) and is checked by taking a screen capture with the system's own tool.

### B. Order of work

1. **Library run** of `crypto.md` with `aws-lc-rs` on both systems (needs no window).
2. **M1, the floor:** an empty transparent `winit` window with our presenter, both systems. This answers the first question of
   architecture 5.4: does `winit` plus the presenter keep half see-through pixels, the input region and the capture exclusion on
   Windows 10, Windows 11, X11 and XWayland. If not, the backend creates the notch window itself (way out of risk 1) and M1 is repeated.
3. **M3 and M4** (all Windows backends one by one; TLS with the platform certificate check). Steps 2 and 3 need no painter; they tell
   whether 35 and 43 MiB are possible at all.
4. **P1 to P7 with candidate 1**, then **with candidate 2.** Candidate 2 needs Skia built from source with the static C runtime in CI
   (architecture 5.4); if that build cannot be made reproducible within one week (*proposal*), candidate 2 is ruled out by its own rule.
5. **M2, M5, M6, M7** per candidate (part C).
6. **Decision** (part D), written into `docs/prototype-results.md`, then the losing rows of `crates.md` are deleted.

### C. The measuring plan

Every number is taken by `tools/measure.py` with the method of `baseline.md` (same runners, start time, 25 s rest, 60 s of processor time,
the live service names pointed at 127.0.0.1), median of 3 runs, on `windows-latest` and `ubuntu-latest`. Extra steps needed by a job are
added to that script, not to a second one.

| Job | What | Compared with |
| --- | --- | --- |
| M1 | empty window and presenter: private memory, working set, first picture | architecture 11.2 step 1 (1.5 MiB private, 12.7 MiB working set without `winit`) |
| M2 | closed notch by each candidate: private memory, peak working set, program size | 11.1 rows "Painter and pixel buffers" and "Fonts", and the file budget |
| M3 | each Windows backend started alone, with music playing for the media and sound parts | 11.1 first row (5 MiB) |
| M4 | TLS connection to a local test server with the platform certificate check: memory before and after | 11.1 row "TLS" (3 MiB) |
| M5 | snow over the open window, flakes only and full redraw, seconds a minute | the old 11.3 / 29 s, limit 2.8 / 7.3 s |
| M6 | wake-ups a minute at rest, counted by the app and from outside for 10 minutes | Linux 10, Windows 50 (`events-and-effects.md`) |
| M7 | R9 questions: with and without giving memory back at rest (UPD-015, WIN-008, LNX-006), efficiency mode (UPD-041, WIN-054), the precise clock during animation (WIN-007), the high-resolution wait of `events-and-effects.md` (a 40 ms entry within 2 ms on average), and the three fullscreen signals counted together (architecture 3.5) | the limits of 11.1; P2's 33 ms frame line |

P1 additionally measures, on Windows, the window box fixed versus following the picture (conflict 2): private memory and time per
picture for the open and closed notch.

### D. How the painter is chosen

The order of judgement is that of architecture 5.5 and is not changed here:

1. hard rules of the brief (one file, static C runtime, no graphics card, both systems, no own cryptography);
2. private memory on Windows at rest;
3. picture comparison (architecture 5.3);
4. drawing time with snow (M5);
5. the screen reader reads the test window (P4, P7);
6. lines of code we must own.

A candidate that fails a rule of its own "ruled out if" line in architecture 5.4 is out before step 2. The first step at which one candidate
passes and the other fails decides. If both pass every step, the smaller program file wins (*proposal*: fewer C parts in the build). If
both fail step 2, the owner is told and the limit is not raised quietly.

### State table of one candidate

| State \ Event | build passes | build fails | piece passes | piece fails | measurement within limit | measurement over limit |
| --- | --- | --- | --- | --- | --- | --- |
| Building | Pieces | Out if the build rule of 5.4 is broken, else fix and stay | not possible | not possible | not possible | not possible |
| Pieces | stay | Building | stay; Measuring after P7 | stay, fix; Out after two weeks for P4 (risk 3) or if a "ruled out if" line is met | not possible | not possible |
| Measuring | stay | Building | stay | Pieces | stay; Judged after M7 | stay, write the number; Out only by part D |
| Judged | stay | stay | stay | stay | stay | stay |
| Out | stay | stay | stay | stay | stay | stay |

"Not possible" means the event cannot occur in that state; the job runner refuses it and logs it.

## When something goes wrong

| Step | What can fail | What happens | Tried again |
| --- | --- | --- | --- |
| Library run | a vector differs, the 138-byte key is not read | `holm-crypto` takes the alternative of architecture 8.4 (`crypto.md`); the painter work is not blocked | with the alternative |
| M1 | black corners, clicks caught beside the notch, capture shows the notch | risk 1: backend creates the notch window itself | M1 again with the own window |
| M1, M3, M4 | floor already over 20 MiB private or 43 MiB working set | the owner is told before any painter work (risk 2) | after the owner's answer |
| Skia build | not reproducible, exe does not start on a clean Windows | candidate 2 is out (its own rule) | no |
| P4 | Japanese input or Narrator still failing after two weeks, or the test window over 3,000 lines | risk 3; Slint is looked at again for the Holm window alone (architecture 5.6) | by the planner's choice |
| Picture compare | text alone breaks 1 % | text areas by position, width and mean brightness; the owner sees both pictures once (architecture 5.3 point 6) | no |
| Any job | a network crate is linked, or a live service name is resolved outside 127.0.0.1 | the job fails | after the cause is removed |

The prototype has no user; its "user sees" is the CI log and `docs/prototype-results.md`.

## Limits

All limits are those of architecture 11.1 and `baseline.md`; none is set here. The prototype's own numbers:

| What | Value | Reason |
| --- | --- | --- |
| Runs per measurement | 3, median | `baseline.md` |
| Frame time in P2 | at most 33 ms | risk 9 |
| Test window size of code | 3,000 lines | risk 3 |
| Time box for P4 | two weeks | risk 3 |
| Time box for a reproducible Skia build | one week | *proposal* |
| Clean CI build | at most 20 minutes | risk 8 |
| Chat bubbles in P7 | 200 | architecture 5.5 |

## Windows and Linux

- Every piece and every job runs on both; a candidate that passes on one system only is out (AGENTS rule, architecture 10).
- Windows: presenter `UpdateLayeredWindow`; P1 and M1 also on Windows 10 (a local machine, since the runners have Windows Server 2025).
  Screen reader: Narrator.
- Linux: 32-bit window with input shape on X11 and XWayland; presenter with shared-memory images. P1 and M1 on at least GNOME and KDE in
  their X11 and Wayland sessions (*proposal*: the "usual desktops" of architecture 5.4). Screen reader: Orca. CI runs under Xvfb without a
  compositor, so P1, P3 and P5 need a real desktop in addition.
- Capture exclusion has no system call on X11; what the prototype achieves there is reported, not assumed.

## Tests

| Test | Proves | Real system |
| --- | --- | --- |
| Spring numbers of P2 against the recorded table | motion equal to `motion.md` | no |
| Self-test pictures of P1, P5, P7 against 2.10.1, both systems | look within architecture 5.3 | CI |
| Click probe of P3 with a real click | click-through and rim | yes, both |
| Capture probe | exclusion from screen capture | yes, both |
| Input method script of P4 with the system's Japanese input | composing, cursor area | yes, both |
| Screen reader reading P4 and P7 | names and values | yes, both |
| `tools/measure.py` jobs M1 to M7 | numbers for part D and for R9 | CI, plus a Windows 10 machine for M1 |
| Dependency scan of `prototype/` | no network crate, no crate forbidden by `crates.md` table F1 | no |

## Not in this document

- How the real window, presenter and input region work: `overlay-window.md`, `platform-windows.md`, `platform-linux.md`.
- Spring equations and drawing stop: `motion.md`. Widget set, focus and input methods in the real app: `widgets-and-text.md`.
- Which crate stays in the edge table: `crates.md`, after part D.
- The measurement job in CI after the prototype: `ci.md`.
- Left open: the time box for Skia and the tie rule (*proposal*); which Linux desktops count as "usual"; the decisions of conflicts 2 and 3,
  which wait for the numbers of P1 and P3.
