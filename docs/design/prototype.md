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
- UPD-016 (no switch for the graphics card; the drawing technique is chosen here, owned by `ci.md`): part D;
- OVL-045, UPD-015, UPD-041, WIN-007, WIN-008, WIN-054, LNX-006 ("only if a measurement shows a need", rule R9): part C, job M7. Their
  owners keep them; this document only delivers the number.

## State

The prototype is a throwaway program in its own folder `prototype/` of the repository, outside the workspace of the real crates, so that
its crates never enter the edge table of `crates.md`. None of the real crates exists yet: the shapes it needs are copied by hand from
the design documents. It keeps:

| What | Where | Lifetime |
| --- | --- | --- |
| The two painter modules (`paint_vello`, `paint_skia`) behind one trait `Painter`, one build each (cargo features `paint-vello`, `paint-skia`). The trait holds only what the pieces draw: fill a path, stroke a path (the edge of `closed-neon.png`), gradient, shadow (also an inward glow, under a clip), glyphs, picture, clip | `prototype/` | deleted with the losing row of `crates.md` |
| The shell: `winit` window, presenter per system, input region, text with `parley`, layout with `taffy`, `accesskit` | `prototype/` | the winning shell is the start of `holm-ui` and the backends' `OverlayWindow`; the rest is deleted |
| Test data: hand-written view models, one test GIF (320 x 240, 30 frames of 100 ms), 200 made-up chat bubbles (1 to 300 characters, among them German, Japanese, Arabic and emoji), the frozen clock of architecture 5.3, the spring table of P2 (all sizes *proposal*) | `prototype/fixtures/` | kept as fixtures of the self-test |
| Small programs of their own: the library run (`crypto-check`), the backend probes of M3, the TLS probe of M4 and its server, the fullscreen probe of M7 | `prototype/` | deleted after the decision |
| Measurements and hand checks | CI artifacts; one table per run in `docs/prototype-results.md` (new file; the job uploads the table as an artifact, a person commits it) | kept |

The prototype has no code that opens a Holm data folder: it writes none and reads no real file, so it needs no `HOLM_DATA`.

Every build that is measured is a release build with the static C runtime on Windows, full link-time optimisation, one code unit,
optimisation level 3, stripped, `panic = "unwind"` (architecture 9), and the built-in fonts of `widgets-and-text.md` inside the file
(*proposal*, the settings the real program is expected to ship with).

One program per painter build holds all pieces; `--piece p1` to `p7` and `--pose closed|open` choose what it shows, and
`tools/measure.py` gets an option that passes such arguments through.
`--pictures <folder>` draws `closed.png`, `closed-neon.png`, `p5.png`, `p7.png` and `report.txt` into that folder and exits;
`--log <folder>` takes the piece logs (*Piece runs*, part A). Both options are *proposals*. `--resumed-after <seconds>` makes it send itself
`Resumed`, on which it sends the window kinds again (`ReassertKinds`, `overlay-window.md`); `--snow flakes|all` adds the flakes of job M5. With no core, a small handler in the prototype turns each intent into the next hand-written view model.

## Inputs and outputs

The prototype has no core and no workers. It uses only the shapes the real program will use, so that what is measured is what is built:

- **In:** window and input events from `winit`, turned into `Event::Ui(Intent)` as `events-and-effects.md` says; `Timer(TimerKey)` from a
  small copy of the scheduler for animation frames and GIF frames; `Resumed` from the backend for the sleep check of job P1.
- **Out:** one `Ui` view update per batch; the presenter call "show these pixels, these areas changed" (architecture 5.2); the
  `OverlayWindow` calls of the platform trait (region, input shape, never activate, topmost, exclusion from capture).
- **No** `Disk`, `Net`, `Session` or `Sound` effect exists in the prototype. A build that contains a network crate fails the job. The
  only exception is the TLS probe of M4 and its server, programs of their own that share no build with the pieces and use 127.0.0.1 only.

## Steps

### A. The seven test pieces

Each candidate builds all seven on Windows and on Linux (architecture 5.5). Each piece has a pass line that a test or a measurement checks.

| No. | Piece | Pass line |
| --- | --- | --- |
| P1 | Closed notch over other windows, at the top of the primary screen, design Classic (it has no shadow or glow there) | stays above a normal and a maximized window; no black or grey corner; after `Resumed` still above (`--resumed-after`; on Windows CI first takes topmost away from the notch from outside (`SetWindowPos`, `HWND_NOTOPMOST`) and puts a probe window above it; after `Resumed` the notch is topmost again and no visible window of the probe is above it in the `GetWindow(GW_HWNDPREV)` walk; a hand check sleeps the computer, on Linux the only check of this line); the process has no graphics device (the program file imports none of `d3d9`, `d3d10*`, `d3d11`, `d3d12`, `dxgi`, `opengl32`, `vulkan-1` and needs none of `libGL`, `libEGL`, `libGLX`, `libvulkan`; the `cargo tree` row of *Tests*; the libraries loaded at run time are written down); `closed.png` (below) within the comparison rule of architecture 5.3 against 2.10.1 and between the two systems; `closed-neon.png` (edge and inward glow of blur 10, DSN-010) shows both; its differences between systems and candidates are written down without a limit and the owner accepts it once, as P5 and P7 |
| P2 | Opening and closing with the springs, between the closed shape (150 x 30, radius 15, ear 10) and an open one of 520 x 300, radius 32, ear 10, scale 1, filled with the design's background and the content of *Open shape of P2* below; the table values of `motion.md` M4 (Grow to open, Shrink to close), without softening or jelly | a fixed-step test of the spring function gives width, height, radius, ear and scale at 0, 16, 32, ... ms (k x 16) equal to the spring table within 0.001 (scale: 0.00001); in the running piece, driven by the frame entry of `motion.md` M3, opening and closing are repeated until 120 frames were presented, never more than 33 ms apart inside one move (the next move starts when all springs rest; that pause is not counted), on Windows with the timer resolution not raised, as designed (`platform-windows.md` C.25; if the line holds only with it raised, the piece passes and M7 says "needed") (longest and median gap and drawing time are written down; by hand also on a 120 Hz screen, with processor time, for `motion.md` conflict 1); drawing stops when the springs rest (0 frames in the next 10 s) |
| P3 | Click-through beside the notch | a click 1 px outside the hit rectangle reaches a probe window below, which logs the button press; a click on the rim reaches the notch (clicks are injected: `SendInput` on Windows, XTEST on X11); Windows: on the light design Paper, over a white window, the alpha 1 rim of `overlay-window.md` differs by at most 1 of 255 from alpha 0 in a screen capture taken with exclusion off (this catches a rim painted with more than alpha 1), and a person looking at the screen sees no rim |
| P4 | A window (980 x 740 at scale 1, Classic colours) with one text field named `Test`: German with umlauts, Japanese through the system input method, Arabic text right to left | composed text shows at the cursor; candidate box at `ime_cursor_area`; selection and word movement work in all three (word borders as `parley` gives them); Narrator and Orca read the field's name and value |
| P5 | The emoji "family" (one joined sequence) and one flag | each drawn as one glyph with colour, from the system emoji font on both systems (Windows has no flag glyphs in its font; there the two letter signs are the pass) |
| P6 | One GIF, in the window of P4 | frames at their own times (within 16 ms); no frames drawn while the window is hidden or minimized, or covered completely, where `winit` reports that (`winit` 0.30: X11, not Windows); decoded frames dropped when it closes |
| P7 | A list of the 200 bubbles that scrolls | wheel, Up, Down, Page Up, Page Down, Home and End scroll; only bubbles in view are laid out and drawn; a bubble whose text changes without changing its height redraws only its rectangle; all 200 are nodes of the screen reader tree, in view or not |

The **spring table** is made once from the equations of `motion.md` M2 by a short Python script, a second implementation, and committed
in `prototype/fixtures/`. Ear and scale do not move between the two shapes of P2, so the table holds a second, made-up run in
which all five move: width, height and radius as in P2, ear 10 to 6 and back, scale 0.7 to 1 and back, each with the Grow
values of `motion.md` M4 on the way there (to width 520, ear 6, scale 1) and the Shrink values on the way back (from the closed shape
with ear 10 and scale 0.7). Each run lasts until every spring is at rest by M2's tolerances. Nothing is recorded from 2.10.1 for it (`ci.md`, *Steps* V).

**Reference pictures.** Only `closed.png` exists on both sides. The job *reference data* makes it (`ci.md` *Steps* V: the
released 2.10.1 with `HOLM_SELFTEST`, no recorder needed), a person commits it under `reference/<System>/pictures/`, and
`prototype.yml` only reads that file; it is the first thing P1 needs. 2.10.1 has no picture of P5 or P7: the share of
differing pixels between Windows and Linux and between the two candidates is written down but has no limit (the emoji
fonts differ); they pass when the owner has looked at them once and accepted them.

The exclusion from screen capture (`WDA_EXCLUDEFROMCAPTURE`) is on for every piece on Windows, except while P1 (corners) and P3
(rim) take a capture that must see the notch. On a Windows that refuses the exclusion the result is written down, as
`overlay-window.md` step 12 expects. It is checked with a whole-screen capture by the system's own call (`BitBlt`):
the notch must be missing. X11 has no exclusion (`overlay-window.md`, `platform-linux.md`: windows are painted black by the real
program when a screen is shared), so there is nothing to check on Linux and no candidate fails for it.

**What the pieces show.** Test texts, window places and picture data not fixed here are chosen by the writer and committed
in `prototype/fixtures/`; both candidates use the same files. The built-in font files are committed once into
`assets/fonts/` with their licences, each taken from the source `widgets-and-text.md` part 5 names (Inter from the Inter
release 3.19, the others byte for byte from the tag `v2.10.1`), by whoever writes the prototype; no substitute font is used. On a Linux runner the job installs the colour emoji font
`fonts-noto-color-emoji`. The GIF is decoded with the `gif` crate at the version of `crates.md`.

- **Closed notch (`closed.png`).** The pose of `ci.md` *Steps* S: the shape of P2's closed state and in it only the clock
  text `09:41`: Inter SemiBold 11 px, the design's `dim` colour, left aligned 14 px inside the left straight side, centred
  in the height of 30. No weather, reminder, badge or dot. The picture has scale 2 and the size of `ci.md` S3 (1120 px wide,
  74 px high). `closed-neon.png` is the same pose and size in design Neon.
  Every picture is drawn by the painter into a buffer of its own, not captured from the window, so the window's box does
  not change its size.
- **Picture of P5 (`p5.png`).** 200 x 80 at scale 2, Classic background, the family and the flag at 32 px side by side in
  the middle (*proposal*). On screen P5 is shown in the window of P4.
- **Open shape of P2.** The clock text `09:41` in Inter Light 40 px, ink colour, top left at (22, 20) from the left straight
  side and the top edge; under it, from (22, 84), one row of eight icons of 14 px, each in a 32 x 32 cell with 2 px at each
  side. The icons are the first eight code points of the built-in icon font in ascending order. This picture is compared with
  nothing; it gives the frames something to draw (*proposal*).
- **List of P7.** In a window of its own, 980 x 740 at scale 1, the list fills the window. A bubble is a rounded rectangle
  (radius 14, padding 10 across and 6 down), at most 380 px wide, text Inter 13 px, 6 px between bubbles, left and right by
  turns. One wheel notch and Up or Down scroll 50 px (`widgets-and-text.md`), Page Up and Page Down the view height less
  50 px (*proposal*). `p7.png` is this list, not scrolled, at scale 2.
- **Comparison and report.** The program writes the lines `system`, `backend`, `scaling` and one `text:` line per text run
  into `report.txt` (`ci.md` S5). A small program in `prototype/` compares pictures by the rule and the text exception of
  `ci.md` *Steps* P3 and P5 (a pixel differs at 24 or more, conflict 2 of `ci.md`). The prototype writes no
  `state and shape` and no `box:` lines; the two checks of P3 on those lines belong to the real self-test and are not made.
- **Piece runs.** A run that checks a piece ends by itself, with exit code 0 if its pass line held and 1 if not, and writes
  one log (*proposal*). `p2.log`: per frame its time and drawing time. `p6.log`: the window shows the GIF for 3 s, is hidden
  for 5 s, shown, on Windows minimized for 5 s, on Linux covered for 5 s by a second window of the same program, shown, then
  closed; lines for each frame (index, time), each change of hidden, minimized or covered, and the number of decoded frames
  dropped at close. `p7.log`: bubbles laid out, and the rectangles redrawn after one bubble's text changed.

**The workflow** `.github/workflows/prototype.yml` runs by hand and on a push that changes `prototype/`. It builds (Linux inside the image of `ci.md` B2), runs the checks and the measurements and uploads pictures, logs and
tables. It is not one of the gates of `ci.md`: a number over a limit is recorded and does not turn the run red. A failed piece
check and a failing job of the last table of *When something goes wrong* do.

**What CI checks on Linux** (Xvfb, no window manager, no compositor): the P2 numbers and gaps, the P3 click, the capture-free
pictures, P6 (hidden and covered: without a window manager a window cannot be minimized) and P7. The corners, maximized window and
staying above of P1, P5 on the desktop and P6 minimized are hand checks there. On Windows CI checks P6 hidden and minimized,
and for P1 opens a normal and a maximized test window, walks the window order and reads the corners from a screen capture with
exclusion off.

**No live names.** The piece and measuring steps run with the network cut as `ci.md` N2 says and with the hosts entries of
`docs/baseline.md`. Before the first program start the job resolves every name of those entries and fails if one gives an
address other than 127.0.0.1.

**Hand checks.** A runner has no person, no sleep, no Japanese input, no screen reader and no desktop with a compositor. The owner,
or a tester the owner names, does them on his or her own machines, with made-up content only. Each gives one line in
`docs/prototype-results.md`: check, candidate, system and desktop, who, date, passed or failed. These lines are required; a missing
one is not passed, and part D waits for it:

| Check | Systems and desktops | Candidates |
| --- | --- | --- |
| M1 (see-through, click beside it, exclusion) and P1 with real sleep, corners, maximized window | Windows 10, Windows 11, GNOME X11, GNOME Wayland (XWayland), KDE X11, KDE Wayland (XWayland) | both (M1: none) |
| P3 click; on Windows the rim | the same six | candidate 1 (shell code) |
| P4 input methods; screen reader on P4 and P7 | Windows 11, one GNOME session, one KDE session | candidate 1 (shell code); candidate 2 once on Windows 11 |
| P5 on the real desktop; on Linux also P6 minimized | the same three | both |
| P2 gaps on a 120 Hz screen; precise clock of M7 on a 60 Hz screen | Windows 11 (120 Hz: also one Linux session) | both |
| M3 with music; three fullscreen signals of M7 | Windows 11 | none |
| Skia program starts | a Windows 10 without build tools | candidate 2 |

### B. Order of work

1. **Library run** of `crypto.md` with `aws-lc-rs` on both systems (needs no window). It runs the *computed* vectors; those marked
   *missing* there are listed as not run.
2. **M1, the floor:** an empty transparent `winit` window with our presenter, both systems. This answers the first question of
   architecture 5.4: does `winit` plus the presenter keep half see-through pixels and the input region on Windows 10, Windows 11,
   X11 and XWayland, and the capture exclusion on Windows. M1 has its own probes for this (a click beside a drawn square, a capture
   with exclusion off and on). If not, the backend creates the notch window itself (way out of risk 1) and M1 is repeated.
3. **M3 and M4** (all Windows backends one by one; TLS with the platform certificate check). Steps 2 and 3 need no painter; they tell
   whether 35 and 43 MiB are possible at all.
4. **P1 to P7 with candidate 1**, then **with candidate 2.** Candidate 2 needs Skia built from source with the static C runtime in CI
   (architecture 5.4); if within one week (*proposal*) of the first commit of `paint_skia` there are not two CI runs of one commit,
   both with empty caches, that build it on both systems, candidate 2 is ruled out by its own rule. The CI import check of
   architecture 10.2 (only system libraries) and one hand start (table above) show that it starts on a clean Windows.
5. **M2, M5, M6, M7** for every candidate that reaches Measuring (part C).
6. **Decision** (part D), written into `docs/prototype-results.md`, then the losing rows of `crates.md` are deleted.

### C. The measuring plan

Sizes, memory, start time and processor time are taken by `tools/measure.py` as `ci.md` *Steps* M points 2 and 3 say (the method
of `baseline.md` extended: 10 starts, 3 idle runs, each read after 25 s and followed by a 4-minute window, medians, live service
names pointed at 127.0.0.1), but with one program, no old one alternating and none of the limits of point 4, on `windows-latest`
and `ubuntu-latest`. Private memory is *private bytes* on Windows, as in `baseline.md`; on Linux resident memory is RSS. Extra
steps needed by a job are added to that script, not to a second one. Hand runs never use the script; the program or probe logs its own numbers. P2's frame gaps: the longest gap of each
of 3 runs, the median of those.

| Job | What | Compared with |
| --- | --- | --- |
| M1 | empty window and presenter: private memory, working set, first picture; see-through, input region, capture exclusion (part B) | architecture 11.2 step 1 (1.5 MiB private, 12.7 MiB working set without `winit`) |
| M2 | closed notch by each candidate (`--piece p1 --pose closed`): private memory, working set, peak working set, program size | private at most 20 MiB on Windows (part D); M2 minus M1 against the sum of the 11.1 rows "Painter and pixel buffers" and "Fonts" (7 MiB, one number cannot be split); program size written down, without a pass line, beside the 11.1 program-file rows "painter and text" and "fonts and icons" |
| M3 | Windows only. One probe for each of the nine backends that architecture 11.1 names (media sessions, Core Audio volume and meter, network, Bluetooth, devices, notifications, location, root certificates, SQLite) and a tenth for the camera and microphone notices: it registers or reads once as the real backend would, then only pumps messages. No probe logs a value it read (name, title, place). The notification probe registers the listener and reads no notification; the SQLite probe opens a made-up database it writes into its own temporary folder, never one of the system or of Holm. An eleventh, empty probe does nothing but pump messages. Each is started alone, then all in one process, and read after 25 s like an idle run; on the runner idle, once by hand with music playing | 11.1 first row: 5 MiB for the process with all of them |
| M4 | the TLS probe: one WebSocket over TLS (`rustls` with `rustls-platform-verifier`, `tungstenite`, versions and features of `crates.md`) to a local test server, a second small program in `prototype/`; the connection stays open. Memory is read 25 s after start, before connecting, and 25 s after. The job makes the test root and server certificate anew each run and adds the root to the trust store of the CI runner only, never to a person's computer | 11.1 row "TLS" (3 MiB) |
| M5 | snow: the window of P7, standing still, with 44 flakes moving every 33 ms as `winter-and-verity.md` W6 and W12; once redrawing only the old and new boxes of the flakes (`--snow flakes`), once everything (`--snow all`); processor time of the whole process in the 60 s after 25 s, as `baseline.md` measured the old program, median of 3 runs, given in seconds a minute | the variant with flakes only, against the snow layer's share of 11.1, 60 % of 2.8 / 7.3 s, that is 1.7 / 4.4 s (Windows / Linux); the old program used 11.3 / 29 s for everything |
| M6 | wake-ups a minute at rest, counted by the app and from outside (as `ci.md` M3) in one 10-minute window (`events-and-effects.md` *Tests*); on Windows the closed notch arms the 1.5 s front-window and raise check of `overlay-window.md` | Linux 10, Windows 50 (`events-and-effects.md`) |
| M7 | the R9 questions below, on every candidate in Measuring | below |

P1 additionally measures, on Windows, the window box fixed versus following the picture (conflict 2): private memory and time per
picture for the open and closed notch. The pieces themselves use the fixed box of `overlay-window.md`.

**The floor** of risk 2 is M1, plus on Windows the growth from M3's empty process to all backends in one, plus the growth
across M4's connection (private memory and working set, each added). It is over the limit above 20 MiB private or 43 MiB working
set. The working set counts as over only if it is still above 43 MiB after memory was given back (risk 2): the job reads it,
empties it with `SetProcessWorkingSetSize(-1, -1)`, reads it again and writes both down; over 43 MiB before and not after makes giving
back "needed" in M7 and does not stop the work. On Linux M1 plus M4 is written down against 75 MiB.

**OVL-045 and UPD-016** need no variant: no graphics card build is made. M2 and M5 on the processor are the result; a broken limit is
a new question for the owner (`ci.md` *Steps* M point 5).

**M7: when a remedy is needed.** Each remedy is measured off and on. The result is a number and a word: "needed", "not needed" or
"open" (measured again on the finished program).

| Remedy | Measured | Needed if (limits marked *proposal*) |
| --- | --- | --- |
| Giving memory back (UPD-015, WIN-008, LNX-006) | at rest (25 s after start), then: open the notch, open the window with GIF and bubbles, close both; read working set or resident memory 10 s and 60 s later. "With it": `SetProcessWorkingSetSize(-1, -1)` (Windows) or `malloc_trim(0)` (Linux) 6 s after start, 6 s after the notch came to rest and 5 s after the window closed (WIN-008, LNX-006) | judged on the larger of the reading at rest and the one after 60 s, plus on Windows the growth of M3 and M4: "needed" if without it over 43 MiB (Windows) or 75 MiB resident (Linux) (11.1); over also with it: the owner is told as well; else "open", never "not needed", since core and chat are missing |
| Efficiency mode (UPD-041, WIN-054): process power throttling of execution speed with idle priority class | idle processor time of the 3 idle runs of `ci.md` *Steps* M (4-minute window each), off and on; P2's gaps; by hand, Task Manager shows the mode | idle processor time at least 20 % lower, beyond the spread of the 3 runs, and P2's 33 ms line still holds (*proposal*) |
| Precise clock during animation (WIN-007) | P2 as designed (not raised) and once raised to 1 ms with `timeBeginPeriod` for the length of the motion (WIN-007); by hand on a 60 Hz screen: gaps between presents | "needed" if without raising a gap is over 25 ms (a skipped frame) and with it none; "not needed" if without raising none is; "open" if both have one (*proposal*) |
| Fine waits (`events-and-effects.md` rule C.11 and *Tests*) | Windows: a 40 ms entry, 1,000 times, not raised, and once more raised for comparison | not raised, it is late by more than 2 ms on average (*proposal*) |
| Three fullscreen signals together (architecture 3.5) | by hand, 60 minutes of normal use of Windows 11, with a fourth small probe program of its own (`fullscreen-probe`): the 1.5 s check, the front window event and `ABN_FULLSCREENAPP`; the log holds time, signal and yes or no, never a title or a program name (*proposal*) | only written down for the planner: whether the two events saw every change the check saw, so whether its fullscreen part could go. The 1.5 s tick itself stays whatever the result, because it also finds a window that covers the notch (WIN-005) |

### D. How the painter is chosen

The order of judgement is that of architecture 5.5 and is not changed here. Each step has a pass line:

| Step | Judged | A candidate passes when |
| --- | --- | --- |
| 1 | hard rules of the brief | one file, static C runtime, no graphics card, both systems, no own cryptography |
| 2 | private memory on Windows at rest | M2 (closed notch) at most 20 MiB: the early sign of risk 2, since the prototype lacks core, designs, chat and TLS (11.1) |
| 3 | picture comparison (architecture 5.3, with its text exception) | `closed.png` as in P1; `closed-neon.png`, P5 and P7 accepted by the owner |
| 4 | drawing time with snow | M5 with flakes only at most 1.7 s (Windows) and 4.4 s (Linux) a minute |
| 5 | screen reader | it reads the test window on both systems (P4, P7); it is shell code, so candidate 2 takes candidate 1's Linux lines and its own Windows 11 line |
| 6 | lines of code we must own | no pass line: the candidate with fewer wins. Counted: non-blank, non-comment Rust lines of its painter module and of code only it needs, without tests and fixtures |

A candidate that meets a "ruled out if" line of architecture 5.4 is out before step 2. For these lines "the limit" of private memory
is the 35 MiB of architecture 11.1 (20 MiB is only the pass line of step 2), and the snow line is the old figure of each system:
more than 11.3 s (Windows) or 29 s (Linux) a minute. The first step at which one candidate passes and the other fails decides. If
none of steps 1 to 5 separates them because both pass all, step 6 decides; if the counts are equal, the smaller program file wins
(*proposal*). If both fail step 2, the owner is told and the limit is not raised quietly; the later steps are still judged.
No painter is chosen, no row of `crates.md` is deleted and the numbers go to the planner and the owner when both are out, when both
fail the same step for painter reasons, or when the candidate ahead fails a later step. A failure of shell code (below) hits both
and is not counted in the choice.

`tiny-skia` is not built from the start: only if `vello_cpu` cannot draw a path of a piece, or marks the function it needs
experimental, is candidate 1 built with `tiny-skia` for its paths; it is then measured in that form and its code and size
count for candidate 1 (architecture 5.4).

**Painter lines and shell lines.** Painter lines are those of P1 (pictures, no graphics device), P2, P5, P6 and P7 (drawing and
scrolling). Shell lines are P1's window behaviour, P3, P4 and every screen reader line: both builds share that code. A failing shell
line is written down, goes to the planner as risk 1 or 3, and holds back neither Measuring nor the painter choice.

### State table of one candidate

| State \ Event | build passes | build fails | piece passes | piece fails | measurement within limit | measurement over limit |
| --- | --- | --- | --- | --- | --- | --- |
| Building | Pieces | Out if the build rule of 5.4 is broken, else fix and stay | not possible | not possible | not possible | not possible |
| Pieces | stay | Building | stay; Measuring when the painter lines of P1 to P7 pass | stay and fix; Out if a "ruled out if" line is met | not possible | not possible |
| Measuring | stay | Building | stay | Pieces | stay; Judged after M7 | write the number and stay; Judged after M7; Out only by part D or a "ruled out if" line |
| Judged | stay | stay | stay | stay | stay | stay |
| Out | stay | stay | stay | stay | stay | stay |

A candidate still in Pieces two weeks (*proposal*) after its first piece run is put before the planner, who sets it Out or
gives it more time; the answer is written in the results file.

"Not possible" means the event cannot occur in that state. The table is the planner's bookkeeping in `docs/prototype-results.md`, not
code. "Piece passes" and "piece fails" mean painter lines only; shell lines are in the same results file and move no candidate.

## When something goes wrong

| Step | What can fail | What happens | Tried again |
| --- | --- | --- | --- |
| Library run | `crypto-check`, written from the format documents with the computed vectors of `crypto.md` *Tests*: a vector differs, the 138-byte key is not read or written, a bad point is accepted | `holm-crypto` takes the alternative of architecture 8.4 (`crypto.md`); the painter work is not blocked | with the alternative |
| M1 | black corners, clicks caught beside the notch, on Windows a capture shows the notch | risk 1: backend creates the notch window itself | M1 again with the own window |
| M1, M3, M4 | the floor (part C) is over 20 MiB private, or 43 MiB working set also after giving back (risk 2) | the owner is told before any painter work (risk 2) | after the owner's answer |
| Skia build | not reproducible, exe does not start on a clean Windows | candidate 2 is out (its own rule) | no |
| P4 | Japanese input or Narrator still failing after two weeks, or the test window over 3,000 lines | risk 3; Slint is looked at again for the Holm window alone (architecture 5.6) | by the planner's choice |
| Picture compare | text alone breaks 1 % | text areas by position, width and mean brightness; the owner sees both pictures once (architecture 5.3 point 6) | no |
| Any job | a network crate is linked, or a live service name is resolved outside 127.0.0.1 | the job fails | after the cause is removed |

Nobody uses the prototype as a program; what is seen of it is the CI log and `docs/prototype-results.md`.

## Limits

All limits are those of architecture 11.1 and `baseline.md`; none is set here. The prototype's own numbers:

| What | Value | Reason |
| --- | --- | --- |
| Runs per measurement | 10 starts, 3 idle readings, one 10-minute window; P2 gaps: 3 runs | `ci.md` *Steps* M |
| Frame time in P2 | at most 33 ms | risk 9 |
| Code of the test window (shell, text, layout, screen reader and P4 `.rs` files, without presenters, tests and fixtures) | 3,000 lines | risk 3 |
| Time box for P4, from its first commit | two weeks | risk 3 |
| Time box for a reproducible Skia build | one week | *proposal* |
| Time in Pieces before the planner is asked | two weeks | *proposal* |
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
| Frame log of P6: gaps of its frames, none while hidden or minimized, a counter of decoded frames dropped at close | P6 | CI |
| Counters of P7: bubbles laid out, rectangles redrawn after one change | P7 | CI |
| `tools/measure.py` jobs M1 to M7 (workflow `prototype.yml`) | numbers for part D and for R9 | CI, plus the hand runs of parts A and C |
| `cargo tree` of the two painter builds only (`crypto-check` and the probes are programs of their own and left out) | none of `ureq`, `rustls`, `tungstenite`, `hyper`, `reqwest`, `native-tls`; none of `wgpu`, `ash`, `glow`, `glutin`, `vulkano`, `softbuffer`; no `windows` feature naming Direct3D or Dxgi; `skia-safe` without `gl`, `vulkan`, `d3d`; no crate of `crates.md` table F1 rows 2 to 6 | no |

## Not in this document

- How the real window, presenter and input region work: `overlay-window.md`, `platform-windows.md`, `platform-linux.md`.
- Spring equations and drawing stop: `motion.md`. Widget set, focus and input methods in the real app: `widgets-and-text.md`.
- Which crate stays in the edge table: `crates.md`, after part D.
- The measurement job in CI after the prototype: `ci.md`.
- Left open: the values marked *proposal*; who does the hand checks and on which machines (the owner); the decisions of conflicts 2 and 3,
  which wait for the numbers of P1 and P3.
