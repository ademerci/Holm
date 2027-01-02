# Waves: the work packages of Phase 5 (draft)

Draft for STOP 2. It cuts the 41 design documents of `docs/design/` into work packages, puts them in
waves, and says what each needs before it starts, how big it is and which kind of agent does it. The
owner and the planner can move any line; nothing here changes a design document.

## What holds for every package

- **Windows and Linux.** A package is done only when it builds, passes its tests and runs on both
  systems in the *prototype* CI (later the CI of `ci.md`). A part one system cannot offer stays behind
  a capability flag of `holm-platform`; it never splits the build.
- **Source of truth.** The package's design documents and the format contracts they name. A builder
  reads `docs/` only, never old Holm's code. What new Holm must do is written there; a gap goes back
  to the planner as a finding, not into a guess.
- **No live services.** Tests use a relay on loopback or a fake, never the live relay, the account
  service, ntfy.sh or the GitHub release API. No real user data or keys; reference data is made from
  test data.
- **No own cryptography.** Only through `holm-crypto` with the library chosen in `crypto.md`.
- **Never weaken a check.** `tools/check_design.py`, `tools/check_features.py`, the edge table of
  `crates.md` (E1, O1, F1, D1, L1, M1) and every test stay as strict as they are.
- **Done means:** every feature the package owns (README section 3) has its test from the *Tests*
  section of its document, the crate edges pass, and a reviewer has read the change against the
  document.

## Agent types

| Type | Does | Never |
| --- | --- | --- |
| Builder | writes the code and tests of one package on its own branch | reads old code; touches another package's crate without a note in this file |
| Reviewer | a fresh agent: reads the change against the design document, runs the tests | writes the code it reviews |
| Goldfish | a fresh agent that only sees `docs/` and the built program: checks that the behaviour matches the document | sees the planner's reasoning or old code |
| Planner | orders the waves, answers findings, keeps this file and `docs/status.md` | builds packages |
| Owner | decides what `docs/open-decisions.md` and STOP 2 ask | — |

Sizes: **S** up to about 10 features or one small crate, **M** 10 to 30 features, **L** over 30
features or a whole platform backend. A package marked L may be split by the planner when it starts.

## The painter is not chosen

`docs/prototype-results.md` part D: no painter is chosen yet (both candidates fail step 4 on drawing
time, neither is ruled out). So every package marked **painter** below waits for that decision, or is
built against the `Painter` trait only and checked with both candidates until one row of `crates.md`
goes. Packages without the mark need no painter and can start right after STOP 2.

## Waves

### Wave 0: foundation (no painter)

| # | Package | Documents | Crates | Needs | Size | Agent | Painter |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0.1 | Workspace, edge check, CI skeleton for both systems | `crates.md`, `ci.md` (jobs part) | all empty crates, `tools/` | STOP 2 | M | Builder | no |
| 0.2 | Basic formats: base64 kinds, integers, times, JSON rules, text cleaning | `formats-basics.md` | `holm-base` | 0.1 | S | Builder | no |
| 0.3 | Messages, effects, scheduler | `events-and-effects.md` | `holm-base`, `holm-core` (scheduler) | 0.2 | M | Builder | no |
| 0.4 | Crypto with the vectors of `crypto.md` (*crypto-check* of the prototype is the start) | `crypto.md`, `formats-identity.md`, `formats-channel.md` (key parts) | `holm-crypto` | 0.2 | L | Builder + 2 Reviewers | no |
| 0.5 | Storage: files, atomic write, sealing per system, logs, error codes | `storage.md`, `formats-files.md` | `holm-data` | 0.2, 0.4 | L | Builder | no |
| 0.6 | Dialler: proxies, platform certificate check, address rules | `dialler.md` | `holm-net` (dialler part) | 0.1 | S | Builder | no |
| 0.7 | View models: views, intents, page state, drafts | `view-models.md` | `holm-view` | 0.3 | M | Builder | no |

### Wave 1: platform backends (no painter)

Can start with 0.3; each trait is done on its own, one recorded answer each (`platform-*.md`).

| # | Package | Documents | Crates | Needs | Size | Agent | Painter |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1.1 | Platform traits and `No*` fallbacks | `platform-windows.md`, `platform-linux.md` (trait list) | `holm-platform` | 0.3 | S | Builder | no |
| 1.2 | Windows backends (audio, media, power, Bluetooth, clipboard, keys, notifications, …) | `platform-windows.md` | `holm-platform-windows` | 1.1 | L, split by trait group | Builders in parallel | no |
| 1.3 | Linux backends (D-Bus, PulseAudio, X11/XWayland, inotify, …) | `platform-linux.md` | `holm-platform-linux` | 1.1 | L, split by trait group | Builders in parallel | no |
| 1.4 | First start: one running Holm, write permit, taking over old data, going back | `first-start.md` | `holm-core`, `holm-data` | 0.5, 1.1 | M | Builder + 2 Reviewers | no |

### Wave 2: services without a window (no painter)

| # | Package | Documents | Crates | Needs | Size | Agent | Painter |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 2.1 | Notes and relay protocol | `formats-notes.md`, `formats-relay.md` | `holm-wire` | 0.4 | M | Builder | no |
| 2.2 | Relay client: receiving, gatekeeper, pacing, reconnecting (against a loopback relay) | `relay.md` | `holm-net` | 0.6, 2.1 | M | Builder | no |
| 2.3 | Friends, presence, own computers, blocking | `friends.md` | `holm-social` | 2.2, 0.5 | L | Builder + Reviewer | no |
| 2.4 | Chat engine: messages, groups, reactions, waiting messages, history | `chat.md` | `holm-social` | 2.3 | L | Builder + 2 Reviewers | no |
| 2.5 | Beam: nearby, transit relay, send later | `transfer.md`, `formats-transfer.md`, `formats-channel.md` | `holm-social`, `holm-net` | 2.2 | L | Builder + 2 Reviewers | no |
| 2.6 | Streams and calls: frames, sound, bounded queues | `streams-and-calls.md`, `formats-streams.md` | `holm-social`, `holm-media` | 2.5, 1.2, 1.3 | L | Builder | no |
| 2.7 | Account sync: merge function, conflicts, identity change | `account-sync.md`, `formats-account.md` | `holm-account` | 0.5, 0.6 | L | Builder + Reviewer | no |
| 2.8 | Own updater: conditions of the old one, signature, rollback (release API faked) | `update.md`, `formats-update.md` | `holm-update` | 0.4, 0.6 | L | Builder + 2 Reviewers | no |
| 2.9 | Tools without a window: timers, calculator, notes, reminders, clipboard, shelf, clock | `tools.md` (logic) | `holm-tools` | 0.5 | L | Builder | no |
| 2.10 | Outside tools: weather, QR, two-factor codes, Focumon, search; AI usage reading and limits | `tools-outside.md`, `ai-usage.md` (logic), `formats-neighbours.md` | `holm-tools` | 0.5, 0.6 | L | Builders (2) | no |
| 2.11 | Notifications: messages, counts, downloads, network and battery notices | `notifications.md` (logic) | `holm-core`, `holm-tools` | 1.1 | M | Builder | no |
| 2.12 | Media logic: player choice, volume, devices, sleep timer, lyrics | `media.md` (logic) | `holm-media`, `holm-core` | 1.1 | L | Builder | no |

Note (package 2.1): `holm-wire` needed three text helpers the O1 table keeps it from taking from a library, so
package 2.1 added `clusters`, `is_letter` and `is_decimal_digit` to `holm-base` (`text.rs`); see `docs/findings-pkg-2-1.md`.

### Wave 3: the window (painter)

Starts when part D of `prototype.md` has chosen a painter, or is built on the `Painter` trait with
both candidates kept until then (costs a second CI build per change).

| # | Package | Documents | Crates | Needs | Size | Agent | Painter |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 3.1 | Overlay window: creation, presenter, input region, several screens | `overlay-window.md` | `holm`, platform crates | 1.2, 1.3 | M | Builder + 2 Reviewers | **yes** (presenter) |
| 3.2 | Motion: springs, view changes, drawing stops at rest | `motion.md` | `holm-ui`, `holm-view` | 0.7 | S | Builder | partly (logic no, drawing yes) |
| 3.3 | Widgets and text: widget set, focus, input methods, screen reader, fonts | `widgets-and-text.md` | `holm-ui`, `holm-view` (catalogue only) | 0.7 | M | Builder | **yes** |
| 3.4 | Look: designs, colours, contrast, artwork, cover colours, icons | `look.md` | `holm-ui`, `holm-core` | 3.3 | M | Builder | **yes** (colour math no) |
| 3.5 | Notch cards: which view wins, slots, sizes, closing rule | `notch-cards.md` | `holm-core`, `holm-ui` | 3.1, 3.2, 2.11, 2.12 | M | Builder | **yes** |
| 3.6 | Winter scenes and Verity | `winter-and-verity.md` | `holm-ui` | 3.4 | M | Builder | **yes** (snow cost was the failing step 4 of the prototype) |
| 3.7 | Hub window: pages, drafts with Apply, lock, achievements | `hub.md` | `holm-ui`, `holm-core` | 3.3, 3.4 | L | Builder | **yes** |
| 3.8 | Pages of the services: chat, friends, Beam, calls, tools, AI rings, media, settings | UI parts of the wave 2 documents | `holm-ui` | 3.7 and its wave 2 package | L, one per page | Builders in parallel | **yes** |

### Wave 4: CI, release, check

| # | Package | Documents | Crates | Needs | Size | Agent | Painter |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 4.1 | Reference data, picture comparison against the self-test pictures, measurement | `ci.md` | CI, `tools/` | 3.5, 3.7 | M | Builder | **yes** (pictures) |
| 4.2 | Release, website, update packages both systems | `ci.md` (release part), `formats-update.md` | CI | 2.8, 4.1 | M | Builder + Reviewer | no |
| 4.3 | Goldfish run of the built program, document by document | all | — | 4.1 | M | Goldfish (one per document group) | **yes** |

## Order and parallel work

- Wave 0 is mostly a chain (0.1, 0.2, then 0.3 to 0.7 in parallel once their *Needs* are done).
- Wave 1 and wave 2 run in parallel once wave 0 is done; 2.3 to 2.6 are a chain through `holm-social`,
  so only one builder writes that crate at a time.
- Wave 3 waits for the painter decision (see above); its logic parts (3.2 springs, 3.4 colour math)
  can start earlier.
- The risky packages (0.4, 1.4, 2.4, 2.5, 2.8, 3.1) follow the rule of README section 1: two
  reviewers, and the planner writes down what they found.

## Notes: a package that touches another package's crate

- **2.4 (chat)** writes, as `chat.md` *Where the code lives* asks: `holm-wire/src/chat.rs` (cleaning, splitting,
  GIF links; crate of 2.1), `holm-data/src/chats.rs` (the `chats.json` form; crate of 0.5), chat's receiving
  classes in `holm-social/src/pacing.rs` and `inbox.rs` (crate parts of 2.3), and the `chat` area of
  `holm-core` (`holm-core/src/chat/`).

## Still open

- The painter (`prototype.md` part D); until then wave 3 and 4.1, 4.3 are blocked or double-built.
- STOP 1 (owner's yes) and Phase 4 (`docs/status.md`) come before any package starts.
- Sizes are guesses from the feature counts of README section 3; the planner fixes them at STOP 2.
- Features left out by README section 3 (decided against, dead, built elsewhere, only if measured)
  have no package; the "only if measured" ones come back if a wave 4 measurement shows the need.
