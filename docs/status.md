# Status

Rebuild of Holm in Rust. Old Holm (read only): the main checkout `..\Holm` beside this folder,
working tree at version 2.9.2 (commit `859b8d8`); the released version is **2.10.1**
(`origin/main` = `575524c`, objects are in the local git database: read with
`MSYS_NO_PATHCONV=1 git show origin/main:<path>`, never check out). The rewrite targets 2.10.1;
the difference is analysed in `docs/analysis/delta-2.10.1.md`.

**Taking over Phase 2? Start with `ONBOARDING.md` in the main folder of this branch.**

A new session: read this file and `git log` first, then go on with *Next step*. Do not repeat what is
marked done.

## Where the work lives (owner's decision of 2026-12-22)

Not a separate GitHub repo. The rewrite is a **branch of the Holm repo**:
`feature/rust-rewrite`, with its own root commit (no C# in its tree, so goldfish and code
agents cannot see old code; reference data in CI checks out a pinned `main` commit instead).
The folder `Holm-Next` beside the main checkout is the working tree of that branch.

State of the move: done 2026-12-22. `Holm-Next` is a linked worktree of the Holm repo on
`feature/rust-rewrite` (`git -C ../Holm worktree list`); commits made here land on the branch.
The former stand-alone `.git` is kept as `..\Holm-Next.git-backup-2026-12-22` (same commits up to
`aaba4b1`; the owner may delete it). Never switch, check out or stash in `C:\...\Holm` itself: it
stays on `main`. Other worktrees of the owner exist (`Holm-wt/*`, Antigravity): leave them.

**`docs/analysis/` is private and never pushed** (owner's decision, 2026-12-22: push the branch
cleaned, without the analysis files). It is the planner's raw material; what a builder needs from it
is in the feature chapters. The folder is listed in `.gitignore`; on the planner's machine it is a
second working tree on the local branch `private/rust-rewrite-analysis` (`git -C docs/analysis log`),
commit its changes there. Read `docs/analysis/PRIVATE-STATUS.md` there first: it has the notes that
do not belong in a public file. All branches `private/*` have `pushRemote = DO-NOT-PUSH`, and a
pre-push hook refuses them: never push them, never merge them into this branch. During goldfish
rounds the folder must not be readable (`git worktree remove docs/analysis`, add it again after).

## Phases

| Phase | State |
| --- | --- |
| 1 Understand (`docs/features.md`, `docs/open-decisions.md`) | **done** (2026-12-24) |
| 2 Design (`docs/architecture.md`, `docs/design/*.md`) | **in progress**; `docs/architecture.md` is written, not yet read by a goldfish; `docs/design/README.md` has the rules, the list of 41 documents and the owner of every feature; 41 of 41 written (steps 1 to 6 done 2026-12-28: `formats-basics`, the ten contracts checked by a second reader against 2.10.1, `events-and-effects`, `crates`, `storage`, `dialler`, the six risky documents each merged from three independent drafts, and one draft each of the other 20) |
| 3 Goldfish test | open |
| STOP 1 (owner's yes) | open |
| 4 Risk and foundation | open |
| 5 Work packages (`docs/waves.md`) | open |
| STOP 2 | open |

## Next step: Phase 2

On 2026-12-27 the owner handed Phase 2 to a colleague; `ONBOARDING.md` says how it is done without the private notes.
The work happens on `docs/rust-phase-2`, with pull requests into this branch.

Done: all six steps of `ONBOARDING.md` section 5 (41 of 41 documents). Next: Phase 3, the goldfish test, then STOP 1.

Prepared on 2026-12-24, so that a new session can start at once:

- `docs/design/README.md`: 11 format contracts, 30 design documents, writing rules, order, when one is finished.
  `python tools/check_design.py` checks owners, headings, coverage and forbidden words.
- `docs/analysis/PHASE2-FORMATS.md` (private): where the material of each contract is, how sure it is, what was
  measured with .NET 10, what is open and what must not become public.
- `docs/analysis/PHASE2-BRIEFS.md` (private): steps, ready briefs for every kind of agent, costs, how three
  drafts are merged, checklist before the first agent.
- `python docs/analysis/pack.py <document>.md` (private) prints everything the writer of one design document has to
  read. All 30 packages were built; no reference in them is unresolved.
- `docs/analysis/PHASE2-TIMERS.md` (private): the timers, waits and events of 2.10.1, each with its feature.
- The chapters follow the decisions of `docs/open-decisions.md` in their own text, not only in the table. What is
  decided against is under *Not carried over*.
- `docs/architecture.md` 7.1 has the complete list of what the new app remembers in its own file `holm3.json`; 4.4 says
  how a start notices that an old Holm has written last.

Tried on the owner's computer, so the design may rely on it (programs and results: `docs/analysis/probes/`, private;
only test data, no Holm code):

| Tried | Result |
| --- | --- |
| Text rules (sorting, comparing, cutting, normal form) in .NET 10 and Rust | the same for all 57,267 texts |
| Number, date, JSON and key formats with .NET 10 on Windows and on Linux (WSL, without ICU) | the same, except the normal form of accented letters and what else needs ICU |
| Lock file between .NET and Rust | each refuses the other, on Windows and Linux |
| Windows' protection of secrets (DPAPI) between .NET and Rust | readable both ways; a wrong purpose or a changed bit is refused |
| Overlay window on Windows 11: transparent, not hit where it is see-through, left out of screenshots | works together, by the system's own answer, no real click sent; 0.2 to 2.1 ms per picture |
| Overlay window on X11 (XWayland in WSL): transparent, not hit outside an input shape | works by the X server's own answer, no real click sent; 0.1 to 0.7 ms per picture |
| Window events on Windows for staying on top | come from the system; not needed as long as the check every 1.5 s stays (next rows) |
| Bare Rust program on Windows 11 with a window and all system parts Holm uses | 3.1 MiB private without any feature in it (the whole old Holm at rest: 38.5), 20 to 25 MiB working set, first picture after 0.06 to 0.11 s |
| Folder event for new Windows notifications, 15 minutes | 28 changes, 21 events; every change had one between 1.0 s before and 1.8 s after it |
| Position event of the front window, 13 minutes | 24 times as often as the old check: not used |
| Windows' documented message for fullscreen programs, 23 minutes | missing for 1 of 12 changes: the old check every 1.5 s stays, so Windows has about 48 wake-ups a minute at rest (old: 76), not 8 |
| Source of the public transit relay, version 0.5.0 | read; 8.1 of the architecture follows it |

Not tried yet: real clicks through the overlay window; the fullscreen message together with the event for the front window;
building `aws-lc-rs`; `winit`; Windows 10; the overlay window on the usual Linux desktops (GNOME, KDE); accented letters on
Linux with ICU; which version the public transit relay runs; windows of programs started as administrator.
This computer has no C compiler and no Windows SDK. The whole program therefore builds only in GitHub Actions until
the owner decides otherwise; small probes with the GNU toolchain work here.

First step then: the planner writes `formats-basics.md` himself (everything in it is measured), then the plan in
`PHASE2-BRIEFS.md`. Phase 3 (goldfish) and STOP 1 follow.

## Phase 1: result

- **Catalogue:** 671 features in 19 chapters, each written from the analysis, independently reviewed
  and corrected, then made consistent across chapters. `python tools/check_features.py --index`:
  **HARD (0)**, SOFT (0).
- **Decision list:** `docs/open-decisions.md` is generated from one private source plus the decision
  tables of the chapters (442 rows), so it cannot differ from them. Change a row in the chapter or the
  text in `docs/analysis/decisions-source.md`, then run `python docs/analysis/make_decisions.py`; never
  edit the public file by hand. What the chapters left open was decided by the planner on 2026-12-24
  and is marked so; the owner can overturn any of it.
- **Leak check:** **passed** on 2026-12-24. A script compares every sentence of the private notes (619
  sentences of five or more words, markup and case ignored) with every file of the tree to be pushed
  (30 files): **0 found**, no exceptions listed. The script finds wording, not meaning: a statement said in
  other words is found only by reading, which a separate pass over all files did on 2026-12-22. No keys,
  tokens, e-mail addresses or user paths of the owner are in the tree.
- **Architecture:** `docs/architecture.md`; its chapter 13 has eight points decided by the planner,
  chapters 15 and 16 name the risks and what was not checked.

Baseline: **measured** (`docs/baseline.md`, workflow *Baseline*, three runs per system on
2026-12-22). Idle 2.10.1: Windows 177 MiB file, 0.94 s start, 38.5 MiB private (peak working set
123 MiB), 31 ms of processor time a minute; Linux 118 MiB file, 1.07 s start, 149 MiB RSS, 40 ms
a minute. A fresh profile is not idle: 4 s after the first start the Holm window opens with the
sign-in offer and, in December, falling snow (11 s and 29 s of processor time a minute), so the
workflow seeds three settings. The file ends with proposed limits; memory on Windows is the hard
one and is checked per toolkit in the Phase 4 prototype.

## Pushing

The owner allowed on 2026-12-24: only `feature/rust-rewrite`, as one cleaned root commit, by
force-push, after a passed leak check; no release, tag, prerelease or merge into `main`. The local
history before that commit is the local branch `private/rust-rewrite-work`; the history before the
analysis was split off is `private/rust-rewrite-full`.

On 2026-12-27 the owner had the branch pushed again, for the handover: one commit on top of `fa0ab75`, without force. The
single steps before it are the local branch `private/rust-rewrite-work-2`.

The planner's own session pushes only on the owner's word. Before every push it runs
`python docs/analysis/leak_check.py`, which must find 0, and reads the new lines once by meaning.

## Pacing by the usage limits (owner, 2026-12-24)

- 5-hour limit: the share used may be at most 10 points above the share of the window that has
  passed, and never above 80 %. Weekly limit: against the normal weekly window.
- Measure (`mcp__ccd_session_mgmt__get_usage`) before every agent start, after every finished step,
  and every 15 minutes while an agent runs. Estimate an agent's cost first (last ones: 5 to 8 points).
- Agents one at a time, never more than two. No agent for what a script or a search does.
- Above the line: start no agent, do small work in the planner's own context until below it.
- Saved by doing less at once, never by less care: no test is weakened or left out.

## Rules that hold for the whole project

- The old repo is read only. Never switch, check out or stash in `..\Holm`.
- Local builds and tests of this branch are allowed (see *Answers of the owner*); old Holm is built
  only in GitHub Actions.
- No test and no unfinished client may reach the live relay, not even once: use a relay on this
  computer or a fake on loopback.
- A build of this branch never runs on the owner's real Holm data: isolated data folder,
  and ask before stopping their running Holm.
- Subagents for analysis, code and review: fresh agents with model `opus`, never a fork; they build,
  commit and push nothing, and use their own subfolder of the scratchpad.
- Goldfish: a fresh Opus agent each time; may read only `docs/` of this repo without
  `docs/analysis/`, never the old code or the planner's reasoning.
- Never read the owner's real Holm data, keys or chats. Reference data is made from test data.
- Commit after every finished step, only files named one by one, and update this file.
- Docs are written in English (as in the old repo); the owner is addressed in German.

## Answers of the owner

Confirmed by the owner directly to the planner ("Ja, lokal bauen ist ok, und pushen auch, aber
bereinigt ohne die Analyse-Dateien"), plus what he said in a side chat (relayed, consistent):

- **Local builds and tests of this branch are allowed.** The old "Actions only" rule no longer
  holds for the rewrite. Still forbidden: running a build on the owner's real Holm data (use an
  isolated data folder), stopping his running Holm without asking, contacting the live relay.
- **Pushing is allowed, cleaned, without `docs/analysis`.** No release, no tag, nothing the updater
  offers to users until he releases it.
- No separate repo: the branch is merged into `main` at the end and released from there.
- **Design constraint:** rebuilt from scratch with a new architecture, but for the user nothing
  changes except that it is much better: the UI, the look and the feel stay as in old Holm.
  Consequence: every `keep, fix` and every proposal of a chapter author that changes what the user
  sees or how something is operated is an owner decision (`docs/open-decisions.md`), never a silent
  change; Phase 2 designs keep layouts, sizes, colours, texts and motion of 2.10.1 (the self-test
  pictures of old Holm are the reference).
- 2026-12-24: the planner decides what is open (keep look and behaviour of 2.10.1, endanger no data,
  least new code) and marks it, so that the owner can overturn it later. Nothing waits for an answer.

## Phase 1: area analyses

Brief for analysts: `docs/analysis/README.md`. One file per area in `docs/analysis/`.
State: open / running / done (file complete, summary received) / checked (evidence
spot-checked by the planner). The compatibility areas CRY, FRD, CHT, BEA, UPD, SET, SRV get more
than a spot-check: a fresh Opus verifier checks every statement of the contract sections against
the code and appends a `## Verification` section to the area file.

| Prefix | Area | File | State |
| --- | --- | --- | --- |
| OVL | Overlay shell, motion, home layout, start page, hotkey, single instance | `overlay.md` | checked (3 of 3 samples match the code) |
| DSN | Designs, look, custom controls, Verity, Winter | `designs.md` | checked (3 of 3 samples match the code) |
| MED | Media, audio, mixer, lyrics, Bluetooth devices, sleep timer | `media.md` | checked (3 of 3 samples match the code) |
| NTF | Notifications, badges, downloads, privacy and status indicators, network page | `notifications.md` | checked (3 of 3 samples match the code) |
| TLA | Tools A: timer, clock, calculator, clipboard, colour, reminders, shelf, notepad, today | `tools-a.md` | checked (4 of 4 samples match the code) |
| TLB | Tools B: weather, screenshots, QR snip, dictation, TOTP, Focumon, search | `tools-b.md` | checked (TOTP store and Linux seal layout match the code line by line; 2 further samples match) |
| AI | AI usage (Claude, Codex, Antigravity …) | `ai-usage.md` | checked (4 of 4 samples match the code) |
| SET | Settings, persistence, on-disk formats, guards, error codes | `settings.md` | verified (all 129 AppSettings properties and 6 nested types confirmed; 12 corrections, 14 additions; headline (a) re-checked by the planner; see its Verification section) |
| HUB | Hub window, settings pages, achievements, activity | `hub.md` | checked (3 of 3 samples match the code) |
| CRY | Crypto, identity, invites, share codes, PeerGuard | `crypto.md` | verified twice (2nd pass, code to document: 116 unchanged, 22 corrected, 13 added; 54 reference vectors listed; Linux PKCS#8 output still unknown) |
| FRD | Friends service, presence, own devices, waves | `friends.md` | verified (135 statements: 130 confirmed, 5 corrected, 35 rows added; 10 feature blocks not re-checked; see its Verification section) |
| CHT | Chat, group chat, reactions, GIFs, send later | `chat.md` | verified (96 contract statements: 79 confirmed, 17 corrected, 16 added; some large files read only in part; see its Verification section) |
| BEA | Beam: file transfer, nearby, relay link, phone share, beam text | `beam.md` | verified twice (2nd pass, code to document: 136 statements, 118 confirmed, 2 corrected, 16 completed, 14 added; 8 of 9 paths implementable without guessing, own-device path depends on live relay behaviour) |
| CAL | Screen stream, video call, calls | `calls.md` | verified (2026-12-24: stream and call protocol read completely in the code, no difference; its test vectors are computed, not from old Holm) |
| ACC | Account, sync, vault, Firebase | `account.md` | verified (2026-12-24: all account code read completely, no difference; the comparison by JSON text is confirmed and matters for `account.json`) |
| UPD | Updates, release and CI workflows, autostart, footprint settings | `updates.md` | verified (75 contract statements: 64 confirmed, 11 corrected, 16 added; see its Verification section) |
| WIN | Platform interfaces and Windows backend | `platform-windows.md` | checked (4 of 4 samples match the code) |
| LNX | Platform interfaces and Linux backend | `platform-linux.md` | checked (3 of 3 samples match the code) |
| SRV | Relay server, Focumon extension, Firebase rules, website | `servers.md` | verified (88 contract statements: 63 confirmed, 7 corrected, 18 completed, 18 added; see its Verification section) |
| DLT | Delta 2.9.2 → 2.10.1 (Cursor/Copilot usage, Linux gaps) | `delta-2.10.1.md` | checked (3 of 3 samples match origin/main) |

Second pass (independent search for forgotten features), five fresh Opus agents, each from
another entry point, each writes `docs/analysis/second-pass-<name>.md` (new blocks get IDs `P2x-nnn`):

| Entry point | File | State |
| --- | --- | --- |
| Changelog and release notes | `second-pass-changelog.md` | done: 360 live entries, 329 covered, 29 partly, 2 missing; 28 blocks P2C-001..028; 7 behaviours lost in the WPF to Avalonia move; 17 contradictions |
| UI texts, gestures, keys | `second-pass-strings.md` | done: 434 groups, 386 covered, 28 partly, 2 missing; 19 blocks P2S-001..019 |
| Settings, env vars, timers, enums | `second-pass-settings.md` | done: 253 lines, 246 covered, 6 partly, 1 missing; 4 blocks P2T-001..004; idle-activity table for the CPU budget |
| Old test suite | `second-pass-tests.md` | done: 693 test methods (count matches the repo: 666 in 2.9.2 plus 2.10.1 files); 636 rules covered, 53 partly, 1 missing, 3 contradictions; 298 methods port as pure logic |
| File coverage and cross-area seams | `second-pass-coverage.md` | done: no C# source unread; 10 blocks P2F-001..010; 7 undescribed cross-area seams; some relay tests and website files not read |
