# Design: CI, reference data, self-test, measurement, release and website

Conflicts for the planner (each is also named under *Not in this document*):

1. **Who signs a release.** `docs/architecture.md` 10.3 says "the release job signs the package description with the offline
   key's daily counterpart (8.7)". `update.md` (merged from three drafts) keeps both private keys outside GitHub: the job stops
   after the draft and the maintainer signs by hand. This document follows `update.md` (step R5), because a key the job can read
   is in the hands of whoever takes over the GitHub account. Architecture 10.3 needs the same correction.
2. **Threshold of the picture comparison.** OVL-047 says a pixel differs "if a channel is off by more than 24"; SRV-023,
   UPD-040 and architecture 5.3 say "24 or more". The comparison tool of 2.10.1 counts 24 as different. This document uses
   **24 or more** (step P3); OVL-047's wording needs the same correction.
3. **The switch for the live services.** SRV-028 demands that a build which is neither a release nor an approved test build
   refuses `relay.holmnotch.ch` inside the app. `dialler.md` has no such row, and `crates.md` names the compile-time build kind
   only in passing (`storage.md` S2). This document defines the build kind (step B1) and asks `dialler.md` for one rule: in a
   `dev` build, every *fixed* host of the four live Holm services (relay, account service, ntfy.sh, transit relay) is refused
   unless the address was given explicitly by a test or by `HOLM_DEV_*`.
4. **Checks of OVL-046 that need the core, not a picture.** OVL-046 lists checks on content (notifications after a restart,
   read marks without sender) inside the self-test. Architecture 5.3 says the self-test uses view models written by hand, which
   cannot test a restart. UPD-040 allows either. This document moves every check that tests logic into ordinary core tests
   (table T2) and keeps in the self-test only what needs a drawn picture or the real window.

## Purpose

Every change to Holm is built, tested, drawn and measured on Windows and on Linux before anyone can use it, and a release reaches
every existing Holm only when both systems pass. The user gets a new Holm that looks exactly like 2.10.1, is smaller and faster
than it, talks to old Holm byte for byte, and is installed by the old updater without losing data. No job ever touches a real
user's data or Holm's live services.

## Features

| ID | Where |
| --- | --- |
| OVL-046 | *Steps* S (self-test mode of the program), T1, T2 |
| OVL-047 | *Steps* P (comparison of both systems) |
| OVL-053 | *Steps* B1 (build kinds; developer variables only in `dev`) |
| OVL-054 | *Steps* S2, S6 (nothing private in pictures or report) |
| UPD-016 | not built: only if a measurement shows a need (README, R9). The program draws on the processor; *Steps* M measures it |
| UPD-017 | *Steps* R (release for both systems, hand signature) |
| UPD-018 | *Steps* D (prereleases for testers) |
| UPD-036 | *Steps* M4 (limits of architecture 11.1, CI fails at a limit) |
| UPD-037 | *Steps* C (every push and pull request, both systems) |
| UPD-038 | *Steps* M (measuring old and new the same way) |
| UPD-039 | *Steps* B2 (test build names) |
| UPD-040 | *Steps* S, P (picture test on both systems) |
| SRV-020 | *Steps* W (website, its release list) |
| SRV-023 | *Steps* P3 (comparison rule) |
| SRV-024 | measuring script: *Steps* M; the icon script: not built (README, dead in 2.10.1; the finished icon file is taken over) |
| SRV-025 | not built: the leftover folders are not taken over (README, dead); the one live leftover, the prerelease version file, is kept in *Steps* D1 |
| SRV-028 | *Steps* B1, N (no test and no `dev` build contacts a live service) |
| SRV-033 | *Steps* W3 (privacy page against the network inventory); the usage counter itself is an owner decision (`open-decisions.md`) |

## State

CI keeps no state inside Holm. What it keeps lives in the repository or with GitHub:

| What | Where | Who writes it | Kept |
| --- | --- | --- | --- |
| Workflow files, one per row of table J | `.github/workflows/` on the branch | people, in a commit | for ever |
| Reference data recorded from 2.10.1 (*Steps* V) | folder `reference/<System>/` of the workspace, `<System>` is `Windows` or `Linux` | the job *reference data* makes an artifact; the maintainer reviews and commits it | for ever; recorded once per system |
| Reference pictures of 2.10.1 (architecture 5.3 item 3) | `reference/<System>/pictures/` | the same job | for ever |
| Last accepted new pictures | `reference/<System>/accepted/` | the maintainer, in a commit, after looking at them | until the next accepted change of look |
| Measurement numbers of the last green run on `main` of the rewrite | artifact `measure-<System>` of that run, 90 days | job *measure* | 90 days; a newer run replaces it (*guess*: a committed file would also do; the artifact needs no commit by CI) |
| Self-test pictures and differences of a run | artifacts `selftest-<System>`, `compare` | jobs *selftest*, *compare* | 7 days (UPD-040) |
| Test builds | artifacts `Holm-<version>-test-build.<n>.exe`, `Holm-<version>-test-build.<n>-linux-x64` | job *build* | 7 days (UPD-039) |
| Prerelease version | `docs/cross-platform/dev-release-version.txt` on `dev` | people | for ever |
| Secrets | GitHub secrets: `GIPHY_API_KEY`, the website deploy token | the owner | never in the repository, never in a log, never for pull requests from forks |
| Test key pair for `update-test` | committed test data | the maintainer | trusted by no shipped build |
| Update key 1 and key 2, private halves | outside GitHub, with the maintainer (`update.md` open point 1) | the owner | never in CI |

A run that is cancelled or fails leaves no file in the repository: only artifacts, which expire.

## Inputs and outputs

CI is outside the program, so it uses none of the event or effect types of `events-and-effects.md`. Its inputs are git
events (push, pull request, schedule, a run started by hand) and the files above; its outputs are a green or red run, artifacts,
and, only in the jobs started by hand, a draft release, a published release or a prerelease.

The one part inside the program is the **self-test mode** (OVL-046). Its inputs are environment variables read once by the
program crate before `Started`:

| Variable | Read in | Meaning |
| --- | --- | --- |
| `HOLM_SELFTEST=<folder>` | every build | run the self-test, write into `<folder>`, exit |
| `HOLM_SELFTEST_WINTER_ONLY=1` | every build, only with `HOLM_SELFTEST` | only the winter pictures; exit 0 |
| `HOLM_SELFTEST_HUB=<page>` | every build, only with `HOLM_SELFTEST` | also `hub.png` of that page of the Holm window |
| `HOLM_DATA`, `HOLM_DEV_TOP` (OVL-053) and the other `HOLM_DEV_*` | `dev` builds only (`storage.md` S2) | ignored by `release` builds |

Its outputs are the picture files and `report.txt` in `<folder>`, the exit code, and nothing else: in self-test mode the
program sends no effect to the disk thread, the relay, the account, the jobs that fetch from the internet, or the sign-in entry
(`storage.md` S2, `update.md` `phase = Off`).

## Steps

### B. Builds

1. **Build kind.** The program crate's build script reads `HOLM_BUILD` at compile time: `release` or anything else, which
   means `dev`. Only the jobs *release* (R) and *prerelease* (D) set `release`. A `release` build ignores every `HOLM_DEV_*`
   and `HOLM_DATA` (OVL-053, `storage.md` S2) and may use the live services. A `dev` build reads them and refuses the live
   services' fixed hosts unless an address is given explicitly (SRV-028, conflict 3). Unit tests are `dev` and additionally
   `cfg(test)` (`storage.md` S4).
2. **Test builds** (UPD-039). Job *build* compiles the shipped targets of architecture 10.3 with `HOLM_BUILD` unset and names
   them `Holm-<version>-test-build.<n>.exe` and `Holm-<version>-test-build.<n>-linux-x64`, `<version>` from the program
   crate's `Cargo.toml`, `<n>` the CI run number. Both are uploaded together or not at all. No artifact of this job is ever
   called `Holm.exe` or `Holm`. Version and product name inside are checked as in a release (R2 item 6).
3. **Release builds.** As B2, with `HOLM_BUILD=release`, `GIPHY_API_KEY` from the secret (`formats-neighbours.md` 8.3), and the
   names `Holm.exe` and `Holm`. Only job *release* does this.

### C. On every push and pull request (UPD-037)

Every job runs on `windows-latest` and `ubuntu-latest` unless table J says otherwise; neither is ever removed from a matrix,
and a feature one system cannot offer is hidden there, never split off (rule 6).

1. *check*: `cargo fmt --check`; `cargo clippy` on all targets with warnings as errors; `xtask edges` (`crates.md`); all tests
   that need no device, with the network cut (N2). On Linux under Xvfb and a private D-Bus (architecture 10.3).
2. *deny* (Linux): `cargo deny check` with `deny.toml` (`crates.md` L1): licences, RustSec advisories, yanked versions, two
   versions. Also on a daily schedule on the rewrite branch, because new advisories come without a change of code.
3. *build*: B2.
4. *selftest*: S on the test build of B2.
5. *compare* (Linux, after both *selftest*): P.
6. *package*: Windows: the program check of `update.md` U31 and the old-updater run of U30 (vector `formats-update.md` 5.4,
   *recorded*). Linux: the `tar.gz` check of architecture 10.3: one program, licences, start in a clean container without
   libpulse and without a notification service.
7. *measure*: M on the release-kind build of the same commit, made inside this job without the GIPHY secret.
8. *interop*: N3, old and new Holm against a local relay and a local transit relay.
9. All third-party actions are pinned to a full commit; every job has `contents: read` unless table J gives more; secrets are
   not passed to runs from forks (UPD-037). A run is green only when every job of both systems is green. The branch protection
   of the rewrite branch requires every job of table J marked *gate*.

### N. No live service, no real data (SRV-028)

1. No job, test, benchmark, self-test or recording contacts `relay.holmnotch.ch`, the account service, `ntfy.sh` or the
   transit relay, and none opens an inbox address in any way. Stand-ins: the relay's own source run locally on port 8787,
   a local transit relay, and fakes for the account service, GitHub, GIPHY and the rest (`dialler.md` T7).
2. **Network cut.** Dependencies are fetched first; then the test step runs without outside network: on Linux in a network
   namespace with loopback only, on Windows behind an outbound firewall rule that allows loopback only. A test that needs the
   internet is marked and never runs in CI (UPD-037). A `dev` build that tries a live host fails at the dialler (B1) before
   any packet leaves.
3. **Interop.** Job *interop* builds 2.10.1 from its tag with the .NET SDK, starts the local relay and transit relay, and runs
   the pairs of architecture 10.1 row "Old and new talk to each other": friend, chat, group, file, stream, call signals,
   account merge against a local Firestore emulator (SRV-019). The old tests marked *Online* or *Local* are never run.
4. **Real data.** Every job runs under the runner's throwaway user with an empty profile. Before the tests, a planted fake data
   folder at the real place gets a checksum list; after them, any change fails the run (`storage.md` SET-029 test).

### V. Reference data from 2.10.1 (recorded vectors)

Started by hand on the rewrite branch, once per system and again only when a contract adds an input. It builds the tag
`v2.10.1` with the .NET SDK and a small **recorder** program of our own that calls the unchanged 2.10.1 functions with the test
keys and inputs of the contracts, writes every output as a file under `reference/<System>/`, and uploads that folder as an
artifact. The maintainer reviews and commits it; afterwards the ordinary tests compare new Holm against it on every push. The
recorder uses throwaway keys and made-up data only, and the network is cut as in N2 except for the local relay.

The jobs every contract names, collected (column *Contract* names the section that lists them):

| Contract | What the recorder records | System |
| --- | --- | --- |
| `formats-basics.md` 9 | 2.10.1's serializer options on the E, J, T, B and U inputs; every BMP code point through the relaxed encoder on the shipped runtime; one file with an invalid UTF-8 byte read by 2.10.1; 10,000 random doubles and floats written by .NET | both |
| `formats-identity.md` 10 | sections 2 to 8 on their inputs; the Windows seal of K1 both ways under one test user, and a blob with another entropy refused; a PKCS#8 of key A from OpenSSL with `[0]` and without `[1]` read by 2.10.1; 200 server texts through the host check | both; seal on Windows |
| `formats-notes.md` 8 | sealing and opening with the test keys of 7.1 and a fixed nonce for all 22 kinds and every refusal of 7.5; V1 with a padded and with a compressed sender key; `EF BB BF` before V1's JSON; a 41-unit name whose unit 40 is a high surrogate | both |
| `formats-channel.md` 9 | the inputs of S, C, G, N and F; other SubjectPublicKeyInfo encodings fed to 2.10.1's import; N10 on Linux | both |
| `formats-transfer.md` 6 | 2.10.1 sends N1 and M1, parses N2 to N11 and R1 to R9, and makes the safe names of F1 to F19, T1 to T3, U1, U2; every BMP code point through the safe name; `CONıN$` and `cOn`; an emoji at unit 40, 64 and 150; GUID forms `N`, `B`, `P` and upper case. Also an offer with non-ASCII as plain UTF-8, read by 2.10.1 (`transfer.md`) | both |
| `formats-streams.md` 9.6 | over the local relay: one stream with a paced viewer, one with a one-byte Watch, one accepted call with a reconnect at attempt 2, one declined call; the reconnect secrets of 9.1 | both |
| `formats-relay.md` 6 | 2.10.1 sends R3, polls an invite and follows an inbox on the local relay; requests and answers stored, including the exact `X-Holm-Client` text | Linux |
| `formats-files.md` 12 | 2.10.1 writes every file of the contract from fixed inputs; compared byte for byte except nonces and DPAPI blobs, which are opened instead; S3: seals of every purpose of 4.1 made by new Holm open in 2.10.1 and the reverse | both; S3 on Windows |
| `formats-account.md` 10 | key derivation, sealing and section serialization on K1 to K8, S1, S2, P1, G1, A1, F1, I1, AJ1 and on all 76 settings with emoji, umlauts, whole and broken numbers and empty lists; F1, I1 and `account.json` with a fixed P-256 test key and a test user seal | both |
| `formats-neighbours.md` 11 | the 2.10.1 readers on every input of sections 3 to 10; a Handy window session and a Windows `v10` Cursor value (Windows runner); a Gemini `.json` snapshot, Pi and Antigravity transcripts and GIPHY answers, all made-up sample files; one request of 2.10.1 to a local test server for its `Holm/<version>` text; 200 time forms; 100 addresses through the URL normalisation | both; two on Windows |
| `crypto.md` *Tests* | the seal D.1 both ways for every purpose; every function F1 to F19 on the contracts' inputs | both |
| `chat.md` *Tests* | the 2.10.1 reader on recorded old files, and a file written by new Holm read by 2.10.1 | both |
| `formats-update.md` 5.4 | not here: the complete package and its seven refused variants are made by job *package* (C6) from the real release build, with the three version-resource programs of open point 1 | Windows |
| Architecture 5.3 item 3 | the 2.10.1 self-test pictures, with the made-up data of S2, as reference pictures | both |

Motion numbers (architecture 5.3 item 5) are *computed* from the spring equations by `motion.md`'s tests, not recorded. The
vectors of the update signature are made with test keys by `crypto.md`'s vector job, not here.

### S. Self-test mode (OVL-046, OVL-054)

1. The program reads `HOLM_SELFTEST` before anything else. If set, it creates `<folder>` (refusing a link), holds no lock,
   gets no write permit (`first-start.md`), and the update state is `Off` (`update.md`).
2. **Made-up content.** Before the first picture every source of personal content is replaced by the self-test's own fixture
   or by nothing: messages, notes, reminders, clipboard list, send-later list, shelf, weather place, paired devices, friends,
   playing media, AI usage, account, lyrics (OVL-054). The view models are written by hand (architecture 5.3 item 2); no
   platform backend is read for content, only for the window. Fullscreen watch and "Hide the notch" are off. The clock is
   frozen at 09:41 on 16 November 2026, volume 50 %.
3. After 2.5 s the program poses each view and takes each picture at scale 2 from the painter's buffer on a transparent ground,
   in this order: `closed.png`, `notification-badges.png`, `ai-launcher-icons.png`, `verity.png`, `verity-moves.png`,
   `open.png`, `verity-open.png`, `verity-open-music.png`, `ai-usage.png` (with a Cursor section), `ai-usage-antigravity.png`,
   `ai-usage-scrolled.png`, `beam.png`, `search.png`, `calculator.png`, `calculator-scientific.png`, `calculator-keypad.png`,
   `calculator-keypad-scientific.png`, `snow.png`, `winter-verity-compact.png`, `winter-clock.png`, `winter-settings.png`,
   `account.png`; `hub.png` only with `HOLM_SELFTEST_HUB`. With `HOLM_SELFTEST_WINTER_ONLY=1` only the four winter pictures.
4. **Checks in the picture run** (table T1). Each failed check is named in `report.txt`.
5. **Report.** `report.txt`, ASCII, one `name: value` per line: system, backend, scaling, animation frames, volume, meter,
   battery, media, state and shape, window, corners, then one line per check `check <name>: ok` or `check <name>: FAILED
   <reason>`. Values are the fixture's, never a real name, text, place or title (OVL-054).
6. Exit code 0 if every check passed (always 0 in winter-only mode), else 1. The process then ends as at *Quit*
   (`events-and-effects.md` F).

T1, checks inside the self-test (they need the real window or a drawn picture):

| Check | Fails when |
| --- | --- |
| closed layout | the closed notch lays out the open view |
| media buttons | not aligned within 0.1 px |
| phone buttons | do not fit |
| colour picker | button not clickable |
| weather while playing | location missing |
| volume feedback | wrong with the status line hidden |
| wide frame | a frame during motion is cut |
| window steady | the window resizes or moves at the end of a move (OVL-001) |
| content steady | moves more than 0.01 px while opening |
| small display | does not fit a 400 px display |
| reminder list | does not scroll |
| Verity | overlaps another control after the first 3 s of a 20 s simulation, with and without music |

T2, checks of OVL-046 and UPD-040 that are ordinary core tests on every push (conflict 4): winter decorations stand still with
animations off; a Focumon session has its candle; at 00:00:03 on 1 January sparkle and no snow; the Christmas Eve sleigh runs
once and not at the second opening; a transfer has the ribbon as progress bar; the winter page has one switch per effect, all
on at first, each independent, the notch follows, closing the window stops its decoration; yesterday's message counts but does
not pop out at the start; a read message stays read after a restart; a new message with an old id pops out; the saved read marks
hold neither sender nor text. Their owners (`winter-and-verity.md`, `notifications.md`) write the tests; this document only
requires that each fails the run.

### P. Picture comparison (OVL-047, SRV-023, UPD-040)

1. Job *selftest* runs S on each system: Linux under Xvfb with a screen of 1920 × 1080 × 24, Windows on the runner's desktop.
   A run that has not ended after 3 minutes is killed and fails. The folder is uploaded as `selftest-<System>`.
2. Job *compare* downloads both and runs `xtask pictures`, which works on picture files only.
3. **Rule.** For each pair, each picture is first laid over opaque black. A pixel differs if the largest difference of its
   four channels (red, green, blue, transparency) is **24 or more** of 255 (conflict 2). A pair fails if more than 1 % of its
   pixels differ, if the sizes differ, or if one file is missing. For each pair a difference picture, amplified 4 times, is
   written and uploaded (7 days), and the log names the 40 × 40 px squares with the most differing pixels.
4. **Three comparisons** (architecture 5.3 item 4): new Windows against new Linux for `closed.png` and `open.png` (OVL-047);
   new against the 2.10.1 reference of the same system for every picture both have, same rule; new against
   `reference/<System>/accepted/` for every picture with 0.2 % instead of 1 % (*guess*: architecture says only "stricter").
5. **Text exception** (architecture 5.3 item 6). If a pair fails only inside text areas, which the self-test lists in
   `report.txt` as boxes, those areas are compared by position, width and mean brightness instead, and the pair is marked
   *owner looks*. The run stays green only after the owner has accepted that pair once in `accepted/`.

### M. Measurement (UPD-036, UPD-038, SRV-024)

1. Job *measure* takes two programs on each system: the 2.10.1 release files, downloaded from the GitHub release page (GitHub
   is not one of Holm's live services), and the release-kind build of the commit (C7).
2. The script refuses to start if any process named Holm runs that it did not start, and ends only processes it started.
   Each program gets an empty data folder: the new one through `HOLM_DATA` is not possible in a release build, so both run under
   a fresh runner profile. The network is cut (N2), so no update check, weather or relay request happens; nothing plays; the
   pointer is away.
3. One uncounted run fills the disk cache. Then at least 10 runs alternate old and new and record: file size; start time from
   process start until the notch is first drawn (median); after 25 s private memory and working set (Windows), RSS and PSS
   (Linux); processor time over 60 s idle; threads; wake-ups a minute counted from outside for 10 minutes once
   (`events-and-effects.md` *Tests*). The summary of the run shows one table per system with both programs.
4. **Limits** are those of architecture 11.1 (Windows private memory 35 MiB, working set 43 / resident 75 MiB, peak 80 MiB,
   program 40 MiB, download 20 MiB, start 0.45 / 0.50 s, idle processor 80 ms a minute, wake-ups 50 / 10 a minute). The job
   fails and names the value when a median exceeds a limit, or when new is not lower than 2.10.1 in program size, idle private
   memory (Linux: PSS), median start time or idle processor time (UPD-036). It warns when a value grows by more than 5 % against
   the last green run on the rewrite's main branch.
5. The program is never packed (UPD-036). Drawing on the graphics card (UPD-016) is not built; if the measured processor cost of
   drawing breaks a limit, that is a new owner question.

### R. Release (UPD-017), started by hand

Only the maintainer starts it, on the main branch, with version `X.Y.Z` and island. Agents never start it (rule 2). Nothing is
published unless every step passes; the byte rules are `formats-update.md` 3 and `update.md` E.

1. **Check inputs.** Version is three whole numbers without leading zeros and equals the program crate's `version`; the island
   equals `package.metadata.holm.island` (`update.md` G); tag `vX.Y.Z` does not exist; `publish/release-X.Y.Z-release-notes.md`
   exists with the download table, the requirements and the note that the program is not signed by a certificate; `CHANGELOG.md`
   has `## X.Y.Z – YYYY-MM-DD`; the secret `GIPHY_API_KEY` is set. Any miss stops here.
2. **Gates on both systems.** All of C on this commit, with the release-kind build B3: tests, self-test and comparison, the
   package checks with the old updater (UPD-021 to UPD-025, UPD-030), measurement. Then the files: `Holm.exe`;
   `Holm-X.Y.Z-win-x64.zip` (`Holm.exe`, `LICENSE`, `README.txt`, `THIRD-PARTY.txt` as `update.md` E.3); `Holm-X.Y.Z-linux-x64.tar.gz`
   (`./Holm`, `./LICENSE`, `./README.txt`, `./THIRD-PARTY.txt`). If either system's file is missing, nothing goes further.
3. **Draft.** The job creates a draft release `vX.Y.Z`, titled `Holm X.Y.Z — <island>`, with the notes and the three files, and
   reads the draft back (`update.md` E.2): names, state `uploaded`, sizes, digests equal to the built files. It prints the five
   lines of the signed message of `update.md` E.7 and ends green. A draft is invisible to every updater and to the website.
4. **Hand signature.** The maintainer downloads the ZIP from the draft on their own computer, checks its SHA-256 against the
   printed line, signs the message with key 1 offline, and uploads `Holm-X.Y.Z-win-x64.zip.sig` to the draft.
5. **Publish** (a second workflow, started by hand with the version). It reads the draft again, checks that the `.sig` asset
   is the only new asset and that it verifies with one of the two built-in public keys by the rules of `update.md` E.7 (the same verifier as the
   Judge, `holm-crypto`), publishes the release as *Latest*, not a prerelease, and reads `releases/latest` to compare the
   download address (`formats-update.md` 3 item 2). A difference fails the job, and the maintainer is told in the run summary.
6. **Website.** The publish job starts the website workflow with *deploy* on (W2), because a release made with the workflow
   token starts no workflow by itself, and checks that this run passed.
7. Published files are never changed, deleted or uploaded again; a broken release is fixed by the next version (UPD-009).

### D. Prerelease for testers (UPD-018)

1. A push to `dev` that changes `docs/cross-platform/dev-release-version.txt` starts it. The file holds `X.Y.Z.N`; `X.Y.Z` must
   equal the program crate's version.
2. Job *build* (B2, with `HOLM_BUILD=release` only once the owner has approved live use, SRV-034; until then `dev`) on both
   systems; then one job publishes the prerelease `dev-vX.Y.Z.N` with both test builds, flagged *prerelease*. It publishes
   nothing if the tag exists or a system's file is missing. No GIPHY secret is used (*guess*: testers enter their own key).
3. No Holm, old or new, offers a prerelease (`formats-update.md` 2.1; `update.md` C). Agents never start it (rule 2).

### W. Website (SRV-020, SRV-033)

1. The website stays outside the rewrite. On a push or pull request touching the website, its workflow builds it and runs its
   tests; a deploy happens only on `main`, by a push or by hand with *deploy* on.
2. **Release list.** The page finds a release only in `ademerci/Holm`, not a prerelease, holding a file named exactly
   `Holm.exe`; R2 guarantees that file. The website test feeds the page a fake GitHub answer in the form of R and checks that
   the download button leads to that release (SRV-020 acceptance). The desktop app never contacts the website.
3. **Truthful privacy page** (SRV-033). A website test reads the privacy page and the *Network inventory* of the servers chapter
   as two lists of hosts and kinds of data and fails if one side has an entry the other lacks. Until the owner decides the usage
   counter, the app contains no counter request and no switch for it, and the page must not describe one. The home page,
   changelog and chat page are corrected to the current invite code form and to messages waiting 7 days.

### Table J, the jobs

| Job | Trigger | Systems | Rights beyond `contents: read` | Gate |
| --- | --- | --- | --- | --- |
| check | push, pull request | both | none | gate |
| deny | push, pull request, daily | Linux | none | gate |
| build | push, pull request | both | none | gate |
| selftest | after build | both | none | gate |
| compare | after both selftest | Linux | none | gate |
| package | after build | both | none | gate |
| measure | push to the rewrite's main branch, pull request | both | none | gate |
| interop | push, pull request | both | none | gate |
| update-test | push, pull request | Windows | none | gate; tests W1 and W2 of `update.md`: builds `holm` with the cargo feature `update-test` (no `HOLM_BUILD`) as versions 3.0.0 and 3.0.1 and installs the proxy's test root on the runner (`dialler.md` T7). The *release* and *prerelease* jobs never set this feature; the build fails if they do |
| fuzz | nightly | Linux | none | no; a finding opens nothing public, the maintainer is told privately (rule 1) |
| reference data | by hand | both | none | no |
| release | by hand | both, then Linux | `contents: write` in the draft step only | — |
| publish | by hand | Linux | `contents: write`, `actions: write` (starts the website) | — |
| prerelease | push to `dev` changing the version file | both, then Linux | `contents: write` in the publish step only | — |
| website | push, pull request, by hand | Linux | `pages: write` and the deploy secret, deploy step only | gate for website changes |
| relay | push, pull request touching the relay | Linux | none; its deploy stays a hand step of the owner (`relay.md`) | gate for relay changes |

State table of one release (states against events; "stop" means the run ends red and nothing is published):

| Event \ state | `Idle` | `Gating` | `Drafted` | `Signed` | `Published` |
| --- | --- | --- | --- | --- | --- |
| release started | R1, then `Gating` | refused: one release run at a time | refused: publish or delete the draft first | refused | R1 for a new version only |
| a gate or file fails | — | stop, `Idle`; no draft | — | — | — |
| all gates pass | — | R3, `Drafted` | — | — | — |
| `.sig` uploaded | — | — | `Signed` | replaced upload refused by R5 (two `.sig`) | — |
| publish started | refused: no draft | refused | stop: no `.sig` | R5, `Published` or stop | refused: tag exists |
| `.sig` does not verify | — | — | — | stop; the draft stays, the maintainer signs again | — |
| draft changed by hand | — | — | R5 sees another digest: stop | same | — |
| website run fails | — | — | — | — | R6 reports it; started again by hand |

## When something goes wrong

| Step | What fails | What people see | What is kept | Again |
| --- | --- | --- | --- | --- |
| C | one system's build or test | red run naming the job; merge blocked | artifacts of the run, 7 days | next push |
| C2 | new advisory on a schedule | red scheduled run | nothing | next day; an advisory that does not touch our use may get a dated exception in `deny.toml` (`crates.md`) |
| N2 | a test reaches outside | the dialler refuses, the test fails and names the host | nothing | after the test is fixed |
| N4 | the planted real folder changed | red run, the changed file named | the checksum lists | never silenced |
| V | 2.10.1 does not build from its tag (SDK gone) | red run | nothing recorded | after pinning the SDK version |
| S | a check fails | exit 1, `check <name>: FAILED <reason>` in `report.txt` | pictures and report | next push |
| S | the self-test hangs | killed after 3 minutes, red | what was written | next push |
| P | pictures differ | red, difference pictures uploaded, squares named | difference pictures, 7 days | next push |
| M | a limit or "lower than 2.10.1" broken | red, value and limit named in the summary | the numbers | next push |
| M | another Holm runs on the runner | the script stops before measuring, touches nothing | nothing | next run |
| R1 to R3 | any check or file | red, nothing published, no draft | nothing | after the fix, same version |
| R5 | signature refused, draft changed, latest address differs | red; before publishing nothing changes; after publishing the release stays and the maintainer is told | the draft or the release | a new signature; after publishing only a new version |
| R6 | website run fails | red publish job | the release | website started by hand with *deploy* on |
| D | tag exists, a file missing | red, nothing published | nothing | next version number |

Error codes of the app are not involved; CI names its failures in the run summary.

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Self-test wait before pictures | 2.5 s | OVL-046 |
| Self-test run time | 3 minutes, then killed | UPD-040 |
| Picture scale | 2 | OVL-046 |
| Frozen time, volume | 09:41, 16 November 2026; 50 % | OVL-046 |
| Pixel threshold | 24 of 255 in one channel, alpha included | SRV-023, UPD-040 |
| Share of differing pixels | more than 1 % fails; 0.2 % against accepted new pictures (*guess*) | OVL-047; architecture 5.3 |
| Difference amplification | 4 times | OVL-047 |
| Linux virtual screen | 1920 × 1080 × 24 | OVL-047 |
| Artifacts of pictures and test builds | 7 days | UPD-039, UPD-040 |
| Measurement numbers | 90 days | *guess*, the longest GitHub keeps an artifact |
| Measurement runs | 1 uncounted, then at least 10 alternating; memory after 25 s; processor over 60 s | UPD-038 |
| Footprint limits | architecture 11.1 | UPD-036 |
| Growth warning | 5 % | architecture 11.1 |
| Fuzz time | 10 minutes per target | `crypto.md` |
| Draft answer read back | at most 1,048,576 bytes | `update.md` E.2 |
| Signature asset | at most 512 bytes | `update.md` E.7 |
| Version parts | each at most 65535 | `update.md` G |
| Time of `xtask edges` | under 30 s | `crates.md` |

## Windows and Linux

- Every gate job runs on both; *compare*, *deny*, *fuzz* and the publish steps run on Linux once, on the files of both.
- Linux runs graphical tests under Xvfb without a compositor and with a private D-Bus; Windows on the runner's desktop.
- Windows only: the old-updater run, the program check, the DPAPI seals and the Handy and Cursor recordings, which need a
  Windows user. Linux only: the clean-container start of the `tar.gz`.
- The self-test, its checks and the comparison rule are the same on both; nothing is hidden on either system.

## Tests

| Acceptance line | Proved by |
| --- | --- |
| OVL-046: clean machine, `HOLM_SELFTEST=out` gives `closed.png`, `open.png`, `report.txt`, exit 0; a failing check gives 1 and names it | job *selftest*; a unit test that forces one check to fail and reads the report |
| OVL-047, SRV-023, UPD-040: equal pictures pass; 10 px wider, another size, a button moved or a missing file fails | unit tests of `xtask pictures` on small made-up PNGs, including one pixel at exactly 23 and 24 |
| UPD-040: each listed behaviour broken makes the run red and names the check | T1 checks in the self-test; T2 core tests |
| OVL-053: a release build with `HOLM_DATA` uses the normal folder; a dev build beside the user's own Holm | `storage.md` SET-028 test with two builds |
| OVL-054: unread messages and notes on the computer, no real sender, text, place or title in pictures or report | self-test run on a runner with a planted fake data folder full of marked texts; `report.txt` searched for every marked text; every picture byte-identical to the run without the planted folder |
| UPD-017: one system's build fails, nothing is published; a release has exactly its files, is latest, the website offers it | a dry run of R against a fake GitHub in a test repository (never `ademerci/Holm`); W2 website test |
| UPD-018: a prerelease is never offered | `update.md` U1 vectors and `formats-update.md` 5.1 |
| UPD-036, UPD-038: both programs in one table per system; another Holm stops the script | job *measure*; a test of the script with a dummy process named Holm |
| UPD-037: a Linux-only break, one clippy warning or a crate with an advisory turns the run red | three planted commits on a test branch, run once when CI is set up |
| UPD-039: both test builds with the same `n`, none named `Holm.exe` or `Holm` | a step of job *build* that lists the artifact names |
| SRV-020: the download button leads to the new release | website test with a fake GitHub answer (W2) |
| SRV-028: a dev build refuses the live relay; a full run with outside network blocked passes | `dialler.md` test of the B1 rule; every gate job runs with N2 |
| SRV-033: privacy page and network inventory match | website test W3 |

Need a real system: the self-test on both runners, the old-updater run and DPAPI recordings on Windows, the measurement on both.
By hand before the first release: the list of real devices and desktops of architecture 10.1.

## Not in this document

- What a release must contain byte for byte and what the old updater accepts: `formats-update.md`, `update.md` E.
- The signature format, the two keys and the verifier: `update.md` E.7, `crypto.md`.
- Edge table, forbidden crates, licence list: `crates.md`. Network rules and the list of hosts: `dialler.md`.
- The self-test's place in the start order, the write permit: `first-start.md`, `storage.md` S2.
- The relay's own tests and its deploy: `relay.md`; the relay deploy stays a hand step of the owner and is not changed here.
- The Microsoft Store package: `update.md` (UPD-019); it is not part of this CI.
- **Conflicts 1 to 4** at the top wait for the planner. This document follows `update.md` for 1, the old tool and three chapters
  for 2, defines the switch for 3, and splits the checks for 4.
- **Left open:** where the measurement numbers live (artifact or committed file); the stricter limit against accepted pictures
  (0.2 % is a guess); whether prereleases carry the GIPHY key; the exact firewall and namespace commands of N2, which the first
  CI setup measures.
