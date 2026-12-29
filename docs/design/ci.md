# Design: CI, reference data, self-test, measurement, release and website

Conflicts for the planner (each is also named under *Not in this document*):

1. **Who signs a release.** `docs/architecture.md` 10.3 says "the release job signs the package description with the offline
   key's daily counterpart (8.7)". `update.md` (merged from three drafts) keeps both private keys outside GitHub: the job stops
   after the draft and the maintainer signs by hand. This document follows `update.md` (step R5), because a key the job can read
   is in the hands of whoever takes over the GitHub account. Architecture 10.3 needs the same correction.
2. **Threshold of the picture comparison.** OVL-047 says a pixel differs "if a channel is off by more than 24"; SRV-023,
   UPD-040 and architecture 5.3 say "24 or more". The comparison tool of 2.10.1 counts 24 as different. This document uses
   **24 or more** (step P3); OVL-047's wording needs the same correction.
3. **Account jobs in tests.** `account-sync.md` N1 and `formats-account.md` 4 say that under automated tests no account job
   is started and the service is never contacted. Job *interop* must run the account job (account merge, SRV-019). This
   document reads both sentences as the *live* service: against the account fake or the local emulator the job runs.
4. **Checks of OVL-046 that need the core, not a picture.** OVL-046 lists checks on content (notifications after a restart,
   read marks without sender) inside the self-test. Architecture 5.3 says the self-test uses view models written by hand, which
   cannot test a restart. UPD-040 allows either. This document moves every check that tests logic into ordinary core tests
   (table T2) and keeps in the self-test only what needs a drawn picture or the real window.
5. **New against old, random pictures.** Architecture 5.3 item 4 compares every new picture with 2.10.1. Some pictures of
   2.10.1 hold random places (Verity, snow) that no new program can repeat. Step P4 names them; the maintainer compares them
   with the reference by eye before the first acceptance.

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
| Accepted differences to 2.10.1 | `reference/owner-looked.txt` (step P6) | the maintainer, in a commit | until the line is removed |
| Owner's approval of live use | repository variable `HOLM_LIVE_APPROVED` = `1` | the owner, after SRV-027 and SRV-034 | until removed |
| Checksums of the files of a release run | artifact `release-files` with `SHA256SUMS` | job *release* | 90 days |
| Measurement numbers of the last green run on the rewrite branch (C) | artifact `measure-<System>` of that run, 90 days | job *measure* | 90 days; a newer run replaces it (*guess*: a committed file would also do; the artifact needs no commit by CI) |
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
| `HOLM_SELFTEST_HUB=<page>` | every build, only with `HOLM_SELFTEST` | also `hub.png` of that page of the Holm window; `<page>` is a page key of `hub.md`, any other value fails the check `hub page` |
| `HOLM_DATA`, `HOLM_DEV_TOP` (OVL-053), `HOLM_DEV_RELAY`, `HOLM_DEV_NTFY`, `HOLM_DEV_ACCOUNT`, `HOLM_DEV_TRANSIT` (`dialler.md`) and the other `HOLM_DEV_*` | `dev` builds only (`storage.md` S2) | ignored by `release` builds |

Its outputs are the picture files and `report.txt` in `<folder>`, the exit code, and nothing else: in self-test mode the
program sends no effect to the disk thread, the relay, the account, the jobs that fetch from the internet, or the sign-in entry
(`storage.md` S2, `update.md` `phase = Off`).

## Steps

### B. Builds

1. **Build kind.** The program crate's build script reads `HOLM_BUILD` at compile time: exactly `release`, or anything else
   (also unset), which means `dev`. There is no third kind. Only the jobs *release* (R) and *prerelease* (D) set `release`, and both stop at once
   unless `HOLM_LIVE_APPROVED` is `1` (SRV-028, SRV-034). A prerelease is the "approved test build" of SRV-028. A `release`
   build ignores every `HOLM_DEV_*` and `HOLM_DATA` (OVL-053, `storage.md` S2) and may use the live services. A `dev` build
   reads them and refuses the live services' fixed hosts unless an address is given explicitly (`dialler.md` step 1). A `dev`
   build with `HOLM_DATA` runs beside the user's own Holm (`first-start.md` P1, step 3). Unit tests are
   `dev` and additionally `cfg(test)` (`storage.md` S4).
2. **Test builds** (UPD-039). Job *build* compiles the shipped targets of architecture 10.3 with `HOLM_BUILD` unset and names
   them `Holm-<version>-test-build.<n>.exe` and `Holm-<version>-test-build.<n>-linux-x64`, `<version>` from the program
   crate's `Cargo.toml`, `<n>` the CI run number. Both are uploaded together or not at all: each runner of the matrix first
   uploads its program as `built-<System>` (1 day, used by the later jobs), and one more step, job *test builds*, which needs
   both, uploads the two named artifacts. No artifact is ever called `Holm.exe` or `Holm`. The version resource is checked by `update.md` E.5 and U31.
3. **Release builds.** As B2, with `HOLM_BUILD=release`, `GIPHY_API_KEY` from the secret (`formats-neighbours.md` 8.3), and the
   names `Holm.exe` and `Holm`. Only job *release* does this; job *prerelease* does it under the test-build names and without
   the secret. No push and no pull request makes a release build, so CI needs no update key (`update.md` S4).

### C. On every push and pull request (UPD-037)

"Every push" means a push to any branch. The *rewrite branch* is `feature/rust-rewrite` until it is merged, then `main`.
Every job runs on `windows-latest` and `ubuntu-latest` unless table J says otherwise; neither is ever removed from a matrix,
and a feature one system cannot offer is hidden there, never split off (rule 6).

1. *check*: `cargo fmt --check`; `cargo clippy` on all targets with warnings as errors; `xtask edges` (`crates.md`); all tests
   that need no device (those of `xtask` included), with the network cut (N2). On Linux under Xvfb and a private D-Bus
   (architecture 10.3).
2. *deny* (Linux): `cargo deny check` with `deny.toml` (`crates.md` L1): licences, RustSec advisories, yanked versions, two
   versions. Also daily. GitHub runs a schedule only from the default branch, so the daily run starts when the workflow
   reaches `main`; until then every push runs it.
3. *build*: B2.
4. *selftest*: S on the test build of B2.
5. *compare* (Linux, after both *selftest*): P.
6. *package* (the test build of B2, packed as in R2 by `xtask package`; inside the job the program is copied to `Holm.exe` or `Holm` and that
   copy is never uploaded). Windows: `update.md` U31, U29 and the old-updater run U30 (vector `formats-update.md` 5.4,
   *recorded*). The old-updater run U30 drives the old code as `formats-update.md` 5.4, *How the old code is driven*, says. The job makes the three programs of `formats-update.md` open point 1 from one empty program in
   `tools/fakes/versions/` with three version resources: the strings only in `040904B0`; only in `040904E4`; `ProductName`
   without `FileVersion`. Linux: the `tar.gz` check of architecture 10.3: one program, licences, start in a clean container
   without libpulse and without a notification service. The container is the oldest distribution with the glibc of
   architecture 10.3, with Xvfb and the X libraries the program loads installed; the check passes if the program still runs
   10 s after its start and the archive holds `LICENSE` and a `THIRD-PARTY.txt` that is not empty. The seven refused variants
   of `formats-update.md` 5.4 are made on the spot by `xtask package --refused` from the same empty programs and the real
   package, one fault each; nothing of them is committed. The old-updater run needs the tags `v2.9.1` and `v2.10.1` fetched, the
   .NET 10 SDK and the harness `tools/old-updater/` (`formats-update.md` 5.4); it also runs the vectors of `formats-update.md`
   5.1 to 5.3 against both.
7. *measure*: M on the test build of B2. It differs from a release build only in what it reads from the environment and which
   hosts it accepts.
8. *interop*: N3, old and new Holm against a local relay and a local transit relay.
9. All third-party actions are pinned to a full commit; every job has `contents: read` unless table J gives more; secrets are
   not passed to runs from forks (UPD-037). A run is green only when every job of both systems is green. The branch protection
   of the rewrite branch requires every job of table J marked *gate*. A job that concerns only some paths (*website*,
   *relay*) has no path filter on its trigger: its first step looks for changed paths and ends green when there are none, so a
   required check always reports.

**Licence files.** `LICENSE` is the repository's file. `README.txt` for Windows is `formats-update.md` 3.4 with the second line
`Run Holm.exe. No installation required.`; for Linux the same text with `Linux x64` and `Run ./Holm.`, LF line ends.
`xtask licences` writes `THIRD-PARTY.txt` from `cargo metadata` of the target: for each shipped crate, font and sound
that is not Holm's own, sorted by name: name, version, licence name, licence text. A crate without a licence file gets the
standard text of its licence from `tools/ci/licence-texts/`; a licence with no text there fails the job. Fonts, sounds, icons and pictures that are not Holm's own are listed in
`tools/ci/licence-texts/assets.toml` (path, name, version, licence, text file); a file of the program's asset folders that
is neither listed there nor listed as Holm's own fails the job. In the Linux
archive `Holm` and the `./` entry have mode 0755, the other files 0644 (`formats-update.md` 2.8).

### N. No live service, no real data (SRV-028)

1. No job, test, benchmark, self-test or recording contacts `relay.holmnotch.ch`, the account service, `ntfy.sh` or the
   transit relay, and none opens an inbox address in any way. Stand-ins:
   - relay: the relay's own source run locally on port 8787
   - (started from the folder `relay/` with `npm ci` and `npm run dev`; `firebase/` and `relay/` are taken from the tag checkout
     of step 3 until the branch holds them);
   - transit relay: the package `magic-wormhole-transit-relay`, version and hashes pinned in
     `tools/fakes/requirements.txt`, on `127.0.0.1:4001`;
   - GitHub and GIPHY: small scripts in `tools/fakes/` with made-up answers, reached as in `dialler.md` T7;
   - account service in unit tests: the *account fake* (`account-sync.md` *Tests*), a test module of the program crate,
     where the account job runs. It takes a request and returns an answer without a socket, holds documents with their
     update times, applies the preconditions and rules of `formats-account.md` 6, answers from a queue of recorded errors
     when the test fills it, and records every request;
   - account service in *interop*: the Firebase emulators (`firebase emulators:start --only auth,firestore --project
     holm-accounts`, rules `firebase/firestore.rules`, the tool's version pinned in `tools/fakes/package-lock.json`)
     (SRV-019). Holm takes one dev address for the three account hosts, so `tools/fakes/account.py` listens on one loopback
     port and forwards by path: `/v1/projects/` to the Firestore emulator; `/v1/accounts:` and `/v1/token` to the sign-in
     emulator, with the path prefix it expects for that host.
2. **Network cut.** Cut are the steps that run Holm or its tests: the test step of *check*, the program runs of *selftest*,
   *measure*, *interop*, *update-test*, the old-updater run of *package*, the OVL-053 run of R2 and the recording of
   *reference data*. Fetching (dependencies, the 2.10.1 release files, emulators), *deny*, *website*, *relay* and uploads are
   not cut. On Linux the step runs in a network namespace with loopback and one dummy interface with a broadcast address
   (nearby discovery sends broadcasts); on Windows the firewall blocks outbound traffic, with allow rules for loopback, for
   UDP port 47811 and for the programs of the runner agent, removed after the step. The first CI setup proves that two
   programs on one runner find each other this way. A test that needs the internet is marked and never runs in CI
   (UPD-037). A `dev` build that tries a live host fails at the dialler (B1) before any packet leaves.
3. **Interop.** Job *interop* checks out the commit of the tag `v2.10.1`, `575524cac9b09bf85e5816e0dd70369c7547bafd`, and
   builds with the .NET 10 SDK (exact version pinned in `tools/recorder/global.json`) the program *peer* of `tools/recorder/` (V1). *peer* drives the unchanged 2.10.1 logic without a window: before
   anything starts it sets, through reflection, the relay address to `http://127.0.0.1:8787`, the `ntfy.sh` address to a
   closed local port, the user's transfer server to `127.0.0.1:4001`, and it allows loopback
   inboxes. It hands the account logic a web client of its own, which sends the sign-in and document requests to the emulator. It reads one JSON object per line on standard input, `{"cmd":"<name>", …}`, and writes one per line on standard
   output, `{"event":"<name>", …}`; each step of a pair below is one command, each thing the other side receives is one
   event with the received values (text, names, the SHA-256 of a file), `ready` comes first and `error` carries a text. Both
   ends are written together, so the list of names lives in *peer*. The new side is the test module `interop` inside the
   program crate (marked ignored, run only by this job, so it can call the program's own jobs without a window and without a
   library target). It is a `dev` build with temporary folders, is given the same addresses, starts *peer* and runs the pairs: friend, chat, group, file, nearby discovery (BEA-008, SRV-025), stream, call signals,
   account merge (SRV-019). Each pair runs once with each side starting. The old tests marked *Online* or *Local* are never run.
4. **Real data.** Every job runs under the runner's throwaway user with an empty profile. In the jobs *check* and *selftest*
   only, a planted fake data folder is put at the real place and gets a checksum list before the tests or the self-test;
   after them, any change fails the run (`storage.md` SET-029 test). *measure* and *package* use that place themselves.

### V. Reference data from 2.10.1 (recorded vectors)

1. **The recorder.** `tools/recorder/` is a console project of our own. It references the projects of a second checkout of
   2.10.1 (path given at build time) and changes nothing in them. It calls public members directly and all others through
   reflection; its writer finds them in the old code by the behaviour the contract names. The recorder is therefore the one
   part of CI that cannot be written from `docs/` alone: whoever writes it has a 2.10.1 checkout open. It has two programs: *record*
   (`record <contract> <out folder>`) and *peer* (N3). The Windows-only rows are built for the Windows target only.
2. **Files.** One file per case: `reference/<System>/<contract>/<case>.<type>`, `<contract>` the contract's file name without
   `.md`, `<case>` the vector or case id of the contract's table, `<type>` `bin` for bytes exactly as made, `txt` for text in
   UTF-8 without a byte order mark, `json` for text that is JSON. A refusal is a `txt` file holding `refused`.
   `reference/<System>/manifest.txt` lists every file, one relative path with `/` per line, sorted, UTF-8, LF. A test that
   needs a listed file that is missing fails. A test that compares with a reference file is committed together with that
   file or later; no test skips because a file is not there. A row marked "one" is recorded on Linux.
3. **When.** The job *reference data* runs on a push to the rewrite branch that changes `tools/recorder/`, and by hand once the
   workflow is on `main`; once per system and again only when a contract adds an input. It uploads the folder as an artifact.
   The maintainer reviews and commits it; afterwards the ordinary tests compare new Holm against it on every push. The
   recorder uses throwaway keys and made-up data only, and the network is cut as in N2 except for the local relay.
   The reference pictures (last row of the table) need no recorder. Their step runs alone, already during the prototype
   (`prototype.md`, part A), with the released 2.10.1 on both runners; the artifact is committed by a person as usual.

The jobs every contract names, collected (column *Contract* names the section that lists them):

| Contract | What the recorder records | System |
| --- | --- | --- |
| `formats-basics.md` 9 | 2.10.1's serializer options and text functions on the inputs of the O, E, T, R, J, F, B, U, W, L and C vectors; every BMP code point through the relaxed encoder on the shipped runtime; the general category of every BMP unit; one file with an invalid UTF-8 byte read by 2.10.1; 10,000 random doubles and floats written by .NET | both |
| `formats-identity.md` 10 | sections 2 to 8 on their inputs; the Windows seal of K1 both ways under one test user, and a blob with another entropy refused; a PKCS#8 of key A from OpenSSL with `[0]` and without `[1]` read by 2.10.1; 200 server texts through the host check | both; seal on Windows |
| `formats-notes.md` 8 | sealing and opening with the test keys of 7.1 and a fixed nonce for all 22 kinds, one own note per kind that has one, every refusal of 7.5 and everything 7.5 names as *Missing*; V1 with a padded and with a compressed sender key; `EF BB BF` before V1's JSON; a 41-unit name whose unit 40 is a high surrogate | both |
| `formats-channel.md` 9 | the inputs of S, C, G, N and F; other SubjectPublicKeyInfo encodings fed to 2.10.1's import; N10 on Linux | both |
| `formats-transfer.md` 6 | 2.10.1 sends N1 and M1, parses N2 to N21 and R1 to R14, reads W1 to W10, and makes the safe names of F1 to F21, T1 to T3, U1, U2; every BMP code point through the safe name; `CONıN$` and `cOn`; an emoji at unit 40, 64 and 150; GUID forms `N`, `B`, `P` and upper case. Also an offer with non-ASCII as plain UTF-8, read by 2.10.1 (`transfer.md`). Expected differences: F20 (new Holm replaces more) | both |
| `formats-streams.md` 9.6 | over the local relay: one stream with a paced viewer, one with a one-byte Watch, one accepted call with a reconnect at attempt 2, one declined call; the reconnect secrets of 9.1 | both |
| `formats-relay.md` 6 | 2.10.1 sends R3, polls an invite and follows an inbox on the local relay; requests and answers stored, including the exact `X-Holm-Client` text | Linux |
| `formats-files.md` 12 | 2.10.1 writes every file of the contract from fixed inputs; compared byte for byte except nonces and DPAPI blobs, which are opened instead; S3: seals of every purpose of 4.1 made by new Holm open in 2.10.1 and the reverse | both; S3 on Windows |
| `formats-account.md` 10 | key derivation, sealing and section serialization on K1 to K8, S1, S2, P1, G1, A1, F1, I1, AJ1 and on all 76 settings with emoji, umlauts, whole and broken numbers and empty lists; F1, I1 and `account.json` with a fixed P-256 test key and a test user seal; the table of every BMP unit where the invariant simple upper case differs from the unit, which `holm-base` `same_name` carries (`crypto.md` H); NFC of every code point and of combining sequences, in .NET and Rust; `char.ToLowerInvariant` on every unit 0000 to FFFF on both systems against the SHA-256 of `formats-account.md` 2.1; 2.10.1's picture check on accepted and refused WebP pictures | both |
| `formats-neighbours.md` 11 | the 2.10.1 readers on every input of sections 3 to 10; a Handy window session and a Windows `v10` Cursor value (Windows runner); a Gemini `.json` snapshot, Pi and Antigravity transcripts and GIPHY answers, all made-up sample files; one request of 2.10.1 to a local test server for its `Holm/<version>` text; 200 time forms; 100 addresses through the URL normalisation | both; two on Windows |
| `crypto.md` *Tests* | the seal D.1 both ways for every purpose; every function F1 to F19 on the contracts' inputs; `char.ToLowerInvariant` and `char.ToUpperInvariant` of all 65,536 UTF-16 units on the shipped .NET 10 runtime, the two tables committed as constants (`crypto.md` E.1 and H) | both |
| `chat.md` *Tests* | the 2.10.1 reader on recorded old files, and a file written by new Holm read by 2.10.1 | both |
| `friends.md` F6 | the table of six badge key texts, copied unchanged | one |
| `tools.md` TLA-013 | the display texts around the switch between plain digits and exponent; inputs: 999999999999, 999999999999.5, 1000000000000, 0.0001, 0.00009999999999999995, 0.00001, 1e-12, 9e-13, 1/3, 2/3, -1/3, 123456789012345, 1e300 (and their negatives) | both |
| `relay.md` T8 | 2.10.1's handled list after the same notes | both |
| `first-start.md` T19 | the data folder 2.10.1 writes from fixed inputs, and what it shows of it | both |
| `formats-update.md` 5.4 | not here: the complete package and its seven refused variants are made by job *package* (C6) | Windows |
| Architecture 5.3 item 3 | the reference pictures: the unchanged 2.10.1 program run with `HOLM_SELFTEST` in an empty profile holding only `settings.json` with `{"AccountOffered": true, "WinterFeatures": 0, "WinterSidebarHat": false}` | both |

Motion numbers (architecture 5.3 item 5) are *computed* from the spring equations by `motion.md`'s tests, not recorded. The
vectors of the update signature are made with test keys by `crypto.md`'s vector job, not here.

### S. Self-test mode (OVL-046, OVL-054)

1. The program reads `HOLM_SELFTEST` before anything else. If set, it creates `<folder>` (a link, or a folder that cannot be made, gives exit code 1 and
   nothing is written), holds no lock,
   gets no write permit (`first-start.md`), and the update state is `Off` (`update.md`). In a folder that exists, files of the
   same name are overwritten and nothing is deleted.
2. **Made-up content.** Before the first picture every source of personal content is replaced by the self-test's own fixture
   or by nothing (OVL-054). The view models are written by hand (architecture 5.3 item 2); no platform backend is read for
   content, only for the window. The fixture is a fresh install, so that it matches the reference pictures of V:
   - every setting at its default (design Classic, Verity off), except `AccountOffered` true, `WinterFeatures` 0 and
     `WinterSidebarHat` false (as the reference pictures, V), language English, and what a row of table S3 sets for its own
     picture;
   - no messages, notes, reminders, clipboard entries, send-later entries, shelf files, weather place, paired devices,
     friends, account, lyrics or playing media; no battery; volume 50 %, not muted;
   - fullscreen watch and "Hide the notch" off; clock 09:41 local time, date 16 November 2026; no seasonal decoration;
   - every random number comes from the generator of `winter-and-verity.md` with the fixed seed 4.
3. **Pictures.** After 2.5 s the program poses each view and takes each picture from the painter's buffer on a transparent
   ground, in the order of the table. Scale 2 for pictures of the notch, 3 for strips, 1 for Holm window pictures (the
   window's content at its default size).
   - A picture of the notch is 1120 px wide (2 × 560, the base box width) and 2 × (ceil(1.15 × h) + 2) px high, `h` being
     the notch's height in layout units; this is what the notch needs, not the height of the window.
   - A *strip* is its items side by side with the spacing of its row (layout units), cut to the items' common bounding box,
     width and height rounded down to whole layout units, then drawn at scale 3.
   - "Set to rest" means every spring jumps to its target and no animation runs on.

| File | Pose |
| --- | --- |
| `closed.png` | closed notch, no pointer |
| `notification-badges.png` | strip, spacing 4: the logo (size 20) of every messenger in the order of `notifications.md`, the update icon, then the update icon at 0, 50 and 100 % |
| `ai-launcher-icons.png` | strip, spacing 4: every AI launcher tile in its order, size 20 |
| `verity.png` | strip, spacing 8, on black, bottom aligned: Verity at 16 and 30 awake; at 96 awake, asleep, hungry, surprised, cheering, chewing |
| `verity-moves.png` | strip, no spacing, on black: one jump on a floor 480 wide with her size 30, stepped in 1/30 s; one face after steps 3, 9, 15 and so on, 18 faces. Each item is 34 wide (2 px margin left and right) and 64 high; the face's top is at 34 minus her height above the floor, with her squash, angle and gaze |
| `open.png` | the notch opened with animation, waited 3 s, then set to rest |
| `verity-open.png`, `verity-open-music.png` | open, Verity on, after the 20 s simulation of check `Verity`; the second with a track "Playing for Verity" playing |
| `ai-usage.png` | AI page with: Claude Code 24 %, reset in 3 h, 1200 tokens; Codex weekly 15 %, reset in 3 days, one session "WinNotch"; Antigravity weekly 8 % and 5-hour 23 % (group "Gemini Models"), weekly 50 % and 5-hour 100 % (group "Claude and GPT models"), resets in 6 days and 4 h, local 102200 tokens, 8, 7; Gemini CLI 4800 tokens, 0, 1; GitHub Copilot 9200, 2, 1; Pi 2600, 1, 1; Cursor weekly "Included usage" 42 %, and in group "By model" "Auto and Composer" 30 % and "API models" 12 %, reset in 5 days |
| `ai-usage-antigravity.png` | the same page scrolled to 10 px above the Antigravity title |
| `ai-usage-scrolled.png` | the same page scrolled to the end |
| `beam.png` | the Beam tool page as a fresh install shows it (no friends, nobody nearby) |
| `search.png` | the search tool page, `WebSearch` on, the field empty, engine at its default (google) |
| `calculator.png`, `calculator-scientific.png`, `calculator-keypad.png`, `calculator-keypad-scientific.png` | the calculator, typed or keypad, without or with scientific keys; typed field `sqrt(2) × 3! + 15%`; keypad after the keys `1 2 + 3 *`; no history |
| `snow.png` | winter effects at their defaults, Verity on, clock 31 December 2026 23:59:12, open notch, track "Winter Lights" playing, at 1:04 of 3:12, accent (78, 148, 212), cover a 32 × 32 vertical gradient `#284669` to `#172236` |
| `winter-verity-compact.png` | the same, animations off, Verity in the closed notch, notch closed |
| `winter-clock.png` | the same date, no track, a 25-minute timer running, large clock |
| `winter-settings.png` | the *Winter* page of the Holm window, all switches on, animations off |
| `account.png` | the *Account* page of the Holm window, signed out, the service details of the build present, so the sign-in form shows (nothing is contacted) |
| `design-<id>.png` | `open.png`'s pose once in each of the 25 built-in designs, `<id>` as in `look.md` |
| `ai-usage-<language>.png` | `ai-usage.png`'s pose in `de`, `fr`, `it`, `es` and `gsw`, `<language>` being that code (`ai-usage.md` T21) |
| `hub.png` | only with `HOLM_SELFTEST_HUB` |

   With `HOLM_SELFTEST_WINTER_ONLY=1` only the four winter pictures. The three winter notch pictures and
   `winter-settings.png` set `WinterFeatures` to its default, `WinterSidebarHat`, `MediaControls` and `ShowVerity` on and
   `Animations` as their row says (on for `snow.png`); `winter-verity-compact.png` also sets `VerityInClosedNotch`. The AI
   pictures turn `AiUsage` on; the calculator rows set the keypad and scientific switches they name.
4. **Checks in the picture run** (table T1). Each failed check is named in `report.txt`.
5. **Report.** A picture that cannot be written is the line `check picture <file>: FAILED <reason>`; if the report itself
   cannot be written the exit code is 1. `report.txt`, ASCII, one `name: value` per line, in this order: `system`, `backend`, `scaling`, `animation
   frames`, `volume`, `meter`, `battery`, `media`, `state and shape` (`<state> <width> x <height>`), `window`
   (`<width> x <height>`), `corners` (`open.png` at the left edge, right edge, middle and top left, each
   `(x,y)=A,R,G,B`); then one line per check, `check <name>: ok` or `check <name>: FAILED <reason>`, `<name>` as in table T1;
   The values: `system` the system's name and version and
   the processor architecture; `backend` `Windows` or `Linux`; `scaling` the window's scale as a decimal number;
   `animation frames` `<frames a second>/s, <90th percentile interval> ms, <count> frames` of the opening, or `no sample`;
   `volume` `0.50` (the fixture's); `meter` `follows the sound` or `bounces`, as the backend reports; `battery` `none`;
   `media` `nothing playing`; `<state>` `Expanded`. Then one line `text: <file> <x> <y> <w> <h>` for every run of text in every picture, in pixels of that picture. Values are
   the fixture's, never a real name, text, place or title (OVL-054).
6. Exit code 0 if every check passed (always 0 in winter-only mode), else 1. The process then ends as at *Quit*
   (`events-and-effects.md` F).

T1, checks inside the self-test (they need the real window or a drawn picture). A check reads the same element boxes that
`ui` uses for drawing and hit testing:

| Check | Fails when |
| --- | --- |
| closed layout | the closed notch lays out any element of the open view |
| media buttons | in a 42 × 42 button the middle of the drawn glyph (previous, next, play, pause) is more than 0.1 px off the button's middle, across or down |
| phone buttons | with a file name of 240 characters, *Done* and *Copy link*, or *Accept* and *Decline*, are under 25 px high or end below the card |
| colour picker | a visible toolbar button (colour picker, settings, Beam, AI) is not what a hit test at its middle finds, or the colour button's visibility differs from the start page settings |
| weather while playing | with a track playing, choosing a place does not show the field, or closing it does not restore the player |
| volume feedback | with the status line hidden, a volume change does not show the volume in the open notch |
| wide frame | with the width spring at 1.25 times its target, an edge of the notch lies outside the window or the input region |
| window steady | the window resizes or moves at the end of an opening or closing (OVL-001), or the closed notch keeps the open input region |
| content steady | the middle of the open view moves more than 0.01 px across while opening |
| small display | on a 400 px display the window or the notch is wider than the display |
| reminder list | with 8 added reminders the list is not higher than its view, or does not scroll |
| Verity | she overlaps another visible control after the first 3 s of a 20 s simulation, with and without music |
| hub page | `HOLM_SELFTEST_HUB` names no page |

T2, checks of OVL-046 and UPD-040 that are ordinary core tests on every push (conflict 4): winter decorations stand still with
animations off; a Focumon session has its candle; at 00:00:03 on 1 January sparkle and no snow; the Christmas Eve sleigh runs
once and not at the second opening; a transfer has the ribbon as progress bar; the winter page has one switch per effect, all
on at first, each independent, the notch follows, closing the window stops its decoration; yesterday's message counts but does
not pop out at the start; a read message stays read after a restart; a new message with an old id pops out; the saved read marks
hold neither sender nor text. Their owners (`winter-and-verity.md`, `notifications.md`) write the tests; this document only
requires that each fails the run.

### P. Picture comparison (OVL-047, SRV-023, UPD-040)

1. Job *selftest* runs S twice on each system, first on the empty profile, then with a planted data folder full of marked
   texts at the real place (OVL-054: no marked text in `report.txt`, every picture byte-identical to the first run). It runs: Linux under Xvfb with a screen of 1920 × 1080 × 24, Windows on the runner's desktop.
   A run that has not ended after 3 minutes is killed and fails. The folder is uploaded as `selftest-<System>`.
2. Job *compare* downloads both and runs `xtask pictures <folder with selftest-Windows and selftest-Linux> <output folder>`
   (crate `png`, `crates.md`), which works on picture and report files only. It exits 1 if any pair fails, else 0.
3. **Rule.** For each pair, the red, green and blue of each picture are taken as laid over opaque black, and its transparency
   is kept as it was. A pixel differs if the largest difference of these four values is **24 or more** of 255 (conflict 2). A
   pair fails if more than 1 % of its pixels differ, if the sizes differ, or if one file is missing. For each pair a
   difference picture, amplified 4 times, is written and uploaded (7 days), and the log names the 8 squares of 40 × 40 px with
   the most differing pixels.
4. **Three comparisons** (architecture 5.3 item 4):
   - new Windows against new Linux: `closed.png` and `open.png` (OVL-047);
   - new against the 2.10.1 reference of the same system: every picture both have, except `verity-moves.png`,
     `verity-open.png`, `verity-open-music.png`, `snow.png`, `winter-verity-compact.png`, `winter-clock.png` and
     `winter-settings.png` (random places, conflict 5);
   - new against `reference/<System>/accepted/`: every new picture, with 0.2 % instead of 1 % (*guess*: architecture says only
     "stricter"). A picture with no accepted file is missing and fails; the maintainer commits the first set from the
     artifacts of a run after comparing it with the reference by eye.
5. **Text exception** (architecture 5.3 item 6). Applies to a pair that fails the 1 % rule. The boxes are the `text:` lines
   of the new report; for a `systems` pair, those of both new reports. The pair passes this step only if (a) the pixels outside all boxes still differ in at most 1 % of the
   picture, and (b) in every box both pictures agree: the *ink* (pixels differing by 24 or more from the box's most frequent
   colour) has its left edge, top, width and height within 2 px, and the mean brightness of the box differs by at most 8 of
   255 (both numbers *guess*). Such a pair is then *owner looks*: it is red until step 6 lists it.
6. **Owner's acceptance.** `reference/owner-looked.txt` holds one line per accepted pair:
   `<pair> <file> <entry>`, `<entry>` being `text` or the ID in the first column of the row of
`open-decisions.md` (such as `WIN-053`), `<pair>` one of `systems`, `old-Windows`, `old-Linux`. A listed
   pair is reported and does not fail. A line with `text` is honoured only while step 5 passes. A line with a decision entry
   is for a change of look the owner decided (rule 5) and is allowed only for the `old-` pairs. The comparison against
   `accepted/` is never switched off.

### M. Measurement (UPD-036, UPD-038, SRV-024)

1. Job *measure* runs `tools/measure.py` with two programs on each system: the 2.10.1 release files, downloaded from the
   GitHub release page (GitHub is not one of Holm's live services), and the test build of the commit (C7), in R2 the
   release build. The script exists for the baseline (one program); it is extended to what this part says.
2. The script refuses to start if any process named Holm runs that it did not start, or if a Holm data folder exists before
   its first run (so it never runs on a user's computer), and ends only processes it started. Both programs, one after the
   other, use the data folder of the runner's profile: before every start the script empties it (it made it) and writes
   `settings.json` with `{"AccountOffered": true, "WinterFeatures": 0, "WinterSidebarHat": false}` (`docs/baseline.md`), so
   both start alike with no offer window and no snow. No `HOLM_DATA` is used, so a release build measures the same way. The
   network is cut (N2) and the hosts entries of `docs/baseline.md` are kept; nothing plays; the pointer is away.
3. One uncounted start per program fills the disk cache. Then, old and new alternating:
   - 10 starts each: time from process start until the first visible window exists, watched from outside, as
     `docs/baseline.md` (this is UPD-038's "until the notch is first drawn": the notch window appears with its first
     picture); median;
   - 3 idle readings each: after 25 s private memory, working set and peak (Windows), RSS and PSS (Linux), threads; median;
   - one idle window of 10 minutes each: processor time, given per minute, and wake-ups a minute: the growth of the voluntary
     context switches, on Linux summed over every thread of the process, on Windows as `psutil` reports them for the process.
   File size is read once; download size is that of the ZIP or `tar.gz` that `xtask package` makes of the same program. The summary of the run shows one table per system with both programs.
4. **Limits** are those of architecture 11.1 (Windows private memory 35 MiB, working set 43 / resident 75 MiB, peak 80 MiB,
   program 40 MiB, download 20 MiB, start 0.45 / 0.50 s, idle processor 80 ms a minute, wake-ups 50 / 10 a minute). The job
   fails and names the value when a median exceeds a limit, or when new is not lower than 2.10.1 in program size, idle private
   memory (Linux: PSS), median start time or idle processor time (UPD-036). The 10-minute window is long enough that a clock
   tick does not decide the last one. Only the owner changes a limit, in architecture 11.1; the job has no override. It warns
   when a value grows by more than 5 % against the last green run on the rewrite branch. The limit of architecture 11.1 for
   the open window with snow is not checked: the script cannot yet start both programs with that window open and a fixed
   date (`docs/baseline.md`).
5. The program is never packed (UPD-036). Drawing on the graphics card (UPD-016) is not built; if the measured processor cost of
   drawing breaks a limit, that is a new owner question.

### R. Release (UPD-017), started by hand

Only the maintainer starts it, on `main`, with version `X.Y.Z` and island. Agents never start it (rule 2). Nothing is
published unless every step passes; the byte rules are `formats-update.md` 3 and `update.md` E.

1. **Check inputs.** `HOLM_LIVE_APPROVED` is `1`; version is three whole numbers without leading zeros and equals the program
   crate's `version`; the island equals `package.metadata.holm.island` (`update.md` G); tag `vX.Y.Z` does not exist and no
   draft for it exists; `publish/release-X.Y.Z-release-notes.md` exists and contains the three texts `Holm.exe`,
   `Holm-X.Y.Z-win-x64.zip` and `Holm-X.Y.Z-linux-x64.tar.gz` (download table), a heading `Requirements` and, while the build
   is not signed, the words `not signed` and `Smart App Control` (`platform-windows.md` T53); `CHANGELOG.md` has `## X.Y.Z – YYYY-MM-DD`; the secret `GIPHY_API_KEY` is set; `X.Y.Z` is strictly higher
   than 2.10.1 and than the tag of every published release of `ademerci/Holm` (UPD-009, UPD-020). Any miss stops here.
2. **Gates on both systems.** All of C on this commit (tests, *interop* and *update-test* with their own builds), and on the release build B3: self-test and comparison, the
   package checks with the old updater (UPD-021 to UPD-025, UPD-030), measurement, and the OVL-053 test (the release build
   with `HOLM_DATA` set uses the profile folder: network cut, `HOLM_DATA` an empty temporary folder, start, wait 30 s after the
   first window, end it; the temporary folder is still empty and the profile's data folder exists). **Signing** (WIN-053): a
   step before packing that is skipped while the repository holds no signing secret; with one it signs `Holm.exe` with a time
   stamp, verifies the signature and stops the release if that fails. Then the files: `Holm.exe`; `Holm-X.Y.Z-win-x64.zip` (`Holm.exe`,
   `LICENSE`, `README.txt`, `THIRD-PARTY.txt`, `update.md` E.3); `Holm-X.Y.Z-linux-x64.tar.gz` (`./Holm`, `./LICENSE`,
   `./README.txt`, `./THIRD-PARTY.txt`). If either system's file is missing, nothing goes further. The job uploads the
   artifact `release-files` with their `SHA256SUMS`.
3. **Draft.** The job creates a draft release `vX.Y.Z`, titled `Holm X.Y.Z — <island>`, with the notes and the three files, and
   reads the draft back (`update.md` E.2): names, state `uploaded`, sizes, digests equal to the built files. A difference: the
   job deletes the draft it has just made and fails. Else it prints its own run number and the five lines of the signed
   message of `update.md` E.7 and ends green. A draft is invisible to every updater and to the website.
4. **Hand signature.** The maintainer downloads the ZIP from the draft on their own computer, checks its SHA-256 against the
   printed line, signs the message with key 1 offline, and uploads `Holm-X.Y.Z-win-x64.zip.sig` to the draft.
5. **Publish** (a second workflow, started by hand with the version and the run number of step 3). It downloads `SHA256SUMS`
   of that run and reads the draft again: the three files have those digests, and the `.sig` is the only other asset. It
   downloads ZIP and `.sig`, checks out the commit that R2 wrote into the file `COMMIT` of `release-files`, and runs the
   ignored test `release_signature` of `holm-update` (paths and tag in `HOLM_SIGNATURE_ZIP`, `HOLM_SIGNATURE_SIG`,
   `HOLM_SIGNATURE_TAG`), which applies the Judge's rules
   of `update.md` E.7 with the two built-in keys. Then it publishes the release as *Latest*, not a prerelease, and reads
   `releases/latest` to compare the download address (`formats-update.md` 3 item 2) and check again that the whole answer
   is at most 1,048,576 bytes. While there is no 200 answer with this tag (another tag, any other status, no answer), the job
   asks again every 30 s for at most 10 minutes (*proposal*), then fails. A difference fails the job, and the
   maintainer is told in the run summary. If the artifact has expired, the draft is deleted by hand and R starts again.
6. **Website.** The publish job starts the website workflow with *deploy* on (W1), because a release made with the workflow
   token starts no workflow by itself, and checks that this run passed.
7. Published files are never changed, deleted or uploaded again; a broken release is fixed by the next version (UPD-009).

### D. Prerelease for testers (UPD-018)

1. A push to `dev` that changes `docs/cross-platform/dev-release-version.txt` starts it. The file holds `X.Y.Z.N`; `X.Y.Z` must
   equal the program crate's version.
2. It stops unless `HOLM_LIVE_APPROVED` is `1` (B1). Both systems build as in B3 under the test-build names, `<n>` the run
   number of this workflow; then one job publishes the prerelease `dev-vX.Y.Z.N` with both, flagged *prerelease*. It publishes
   nothing if the tag exists or a system's file is missing. No GIPHY secret is used (*guess*: testers enter their own key).
   Before the approval testers use the artifacts of job *build*, which reach no live service.
3. No Holm, old or new, offers a prerelease (`formats-update.md` 2.1; `update.md` C). Agents never start it (rule 2).

### W. Website (SRV-020, SRV-033)

1. The website stays outside the rewrite. The folders `website/`, `relay/` and `firebase/` are taken over unchanged from
   `main` before the rewrite is merged; the jobs *website* and *relay* start with that. On a push or pull request touching
   the website, its workflow runs `npm ci`, `npm run lint`, `npm run check`, `npm test` and `npm run build` in `website/`
   (the job *relay*: `npm ci` and `npm test` in `relay/`); a deploy happens only on `main`, by a push or by hand with *deploy* on.
2. **Release list.** The page finds a release only in `ademerci/Holm`, not a prerelease, holding a file named exactly
   `Holm.exe`; R2 guarantees that file. The website test feeds the page a fake GitHub answer in the form of R and checks that
   the download button leads to that release (SRV-020 acceptance). The desktop app never contacts the website.
3. **Truthful privacy page** (SRV-033). The privacy page has one element per row of the tables under *Network inventory* in
   the servers chapter, marked `data-host="<first cell of the row, without markup>"`, whose text names what the row's
   *What is sent* cell says. A website test fails if a row has no element or an element no row. It also keeps one SHA-256 of
   each *What is sent* cell in the committed file `website/privacy-inventory.sha256`: a changed cell fails until the page and that line are updated together. Until the owner decides the usage
   counter, the app contains no counter request and no switch for it, and the page must not describe one. The home page,
   changelog and chat page are corrected to the current invite code form and to messages waiting 7 days. The website test also
   fails if `website/` or `relay/README.md` says that the relay sees "only ciphertext" (SRV-029); such a text is corrected in
   the change that takes the folders over.

### Table J, the jobs

| Job | Trigger | Systems | Rights beyond `contents: read` | Gate |
| --- | --- | --- | --- | --- |
| check | push, pull request | both | none | gate |
| deny | push, pull request, daily (from `main`) | Linux | none | gate |
| build, then test builds | push, pull request | both, then Linux | none | gate |
| selftest | after build | both | none | gate |
| compare | after both selftest | Linux | none | gate |
| package | after build | both | none | gate |
| measure | push, pull request | both | `actions: read` (the last green run's numbers) | gate |
| interop | push, pull request | both | none | gate |
| update-test | push, pull request | both | none | gate. Windows: W1 to W4 of `update.md` and T7 to T9 of `dialler.md`; Linux: T7 to T9. W1 to W4 build `holm` with the cargo feature `update-test` (no `HOLM_BUILD`) as versions 3.0.0 and 3.0.1; the proxy's test root is installed on the runner. The *release* and *prerelease* jobs never set this feature; the build fails if they do |
| fuzz | nightly | Linux | none | no; the fuzzer's output goes nowhere and nothing is uploaded, because logs and artifacts of this repository are public. On a finding the run ends red with "a fuzz target failed", no target and no input; the maintainer runs the targets on their own computer to find it (rule 1) |
| reference data | push changing `tools/recorder/`, by hand | both | none | no |
| release | by hand | both, then Linux | `contents: write` in the draft step only | — |
| publish | by hand | Linux | `contents: write`, `actions: write` (reads the release run, starts the website) | — |
| prerelease | push to `dev` changing the version file | both, then Linux | `contents: write` in the publish step only | — |
| website | push, pull request, by hand (C9) | Linux | `pages: write` and the deploy secret, deploy step only | gate for website changes |
| relay | push, pull request (C9) | Linux | none; its deploy stays a hand step of the owner (`relay.md`) | gate for relay changes |

Until the program can do what a gate needs (views for *selftest* and *compare*, the first accepted pictures, a startable
program for *measure*, *package*, *interop* and *update-test*) that job is red and says so. The branch protection starts to
require each such job at its first green run on the rewrite branch and never stops afterwards. All of them are required for a
release (R2).

The version in the program crate's `Cargo.toml` during the rewrite is that of the next release, higher than 2.10.1. W1 to
W4 write `3.0.0` and `3.0.1` into the `Cargo.toml` of their own checkout before they build; that is never committed.

State table of one release (states against events; "stop" means the run ends red and nothing is published):

| Event \ state | `Idle` | `Gating` | `Drafted` | `Signed` | `Published` |
| --- | --- | --- | --- | --- | --- |
| release started | R1, then `Gating` | waits (concurrency group `release`), then as `Drafted` | refused by R1: publish or delete the draft first | refused by R1 | R1 for a new version only |
| a gate or file fails | — | stop, `Idle`; no draft | — | — | — |
| all gates pass | — | R3: `Drafted`; read-back differs: draft deleted, `Idle` | — | — | — |
| `.sig` uploaded | — | — | `Signed` | replaced upload refused by R5 (two `.sig`) | — |
| publish started | refused: no draft | refused | stop: no `.sig` | R5, `Published` or stop | refused: tag exists |
| `.sig` does not verify | — | — | — | stop; the draft stays, the maintainer signs again | — |
| draft changed by hand | — | — | R5 sees a digest that is not in `SHA256SUMS`: stop | same | — |
| website run fails | — | — | — | — | R6 reports it; started again by hand |

## When something goes wrong

| Step | What fails | What people see | What is kept | Again |
| --- | --- | --- | --- | --- |
| C | one system's build or test | red run naming the job; merge blocked | artifacts of the run, 7 days | next push |
| C2 | new advisory on a schedule | red scheduled run | nothing | next day; an advisory that does not touch our use may get a dated exception in `deny.toml` (`crates.md`) |
| N2 | a test reaches outside | the dialler refuses, the test fails and names the host | nothing | after the test is fixed |
| N4 | the planted real folder changed | red run, the changed file named | the checksum lists | never silenced |
| V | 2.10.1 does not build from its tag (SDK gone) | red run | nothing recorded | after pinning the SDK version |
| S | the folder is a link or cannot be made, or the report cannot be written | exit 1, red | nothing, or the pictures | next push |
| S | a check fails | exit 1, `check <name>: FAILED <reason>` in `report.txt` | pictures and report | next push |
| S | the self-test hangs | killed after 3 minutes, red | what was written | next push |
| P | pictures differ | red, difference pictures uploaded, squares named | difference pictures, 7 days | next push |
| M | a limit or "lower than 2.10.1" broken | red, value and limit named in the summary | the numbers | next push |
| M | another Holm runs on the runner | the script stops before measuring, touches nothing | nothing | next run |
| R1 to R3 | any check or file, or the draft read back differs | red, nothing published; a draft this run made is deleted | nothing | after the fix, same version |
| B1 | `HOLM_LIVE_APPROVED` is not `1` | release or prerelease stops at once | nothing | after the owner sets it |
| P | a picture has no accepted file | red, "missing" | the new pictures, 7 days | after the maintainer commits it |
| R5 | signature refused, draft changed, latest address differs | red; before publishing nothing changes; after publishing the release stays and the maintainer is told | the draft or the release | a new signature; after publishing only a new version |
| R6 | website run fails | red publish job | the release | website started by hand with *deploy* on |
| D | tag exists, a file missing | red, nothing published | nothing | next version number |

Error codes of the app are not involved; CI names its failures in the run summary.

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Self-test wait before pictures | 2.5 s | OVL-046 |
| Self-test run time | 3 minutes, then killed | UPD-040 |
| Picture scale | 2 for the notch, 3 for strips, 1 for the Holm window | OVL-046; the reference pictures of 2.10.1 |
| Frozen time, volume | 09:41, 16 November 2026; 50 % | OVL-046 |
| Pixel threshold | 24 of 255 in one channel, alpha included | SRV-023, UPD-040 |
| Share of differing pixels | more than 1 % fails; 0.2 % against accepted new pictures (*guess*) | OVL-047; architecture 5.3 |
| Difference amplification | 4 times | OVL-047 |
| Linux virtual screen | 1920 × 1080 × 24 | OVL-047 |
| Artifacts of pictures and test builds | 7 days | UPD-039, UPD-040 |
| Measurement numbers | 90 days | *guess*, the longest GitHub keeps an artifact |
| Measurement runs | 1 uncounted, 10 starts, 3 memory readings after 25 s, one 10-minute window, each per program | UPD-038 |
| Text exception | ink within 2 px, mean brightness within 8 of 255 | *guess* |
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
| OVL-047, SRV-023, UPD-040: equal pictures pass; 10 px wider, another size, a button moved or a missing file fails | unit tests of `xtask pictures` on small made-up PNGs (a moved button that stays under 1 % is caught by the 0.2 % comparison with the accepted pictures), including one pixel at exactly 23 and 24, a difference in transparency only, and text moved by 3 px |
| UPD-040: each listed behaviour broken makes the run red and names the check | T1 checks in the self-test; T2 core tests |
| OVL-053: a release build with `HOLM_DATA` uses the normal folder; a dev build beside the user's own Holm | on every push a unit test of the folder choice with both build kinds, and `first-start.md`'s test of a developer folder beside the user's Holm; the release build itself in R2 |
| OVL-054: unread messages and notes on the computer, no real sender, text, place or title in pictures or report | the second self-test run of job *selftest* (P1) |
| UPD-017: one system's build fails, nothing is published; a release has exactly its files, is latest, the website offers it | a dry run of R against a fake GitHub in a test repository (never `ademerci/Holm`); W2 website test |
| UPD-018: a prerelease is never offered | `update.md` U1 vectors and `formats-update.md` 5.1 |
| UPD-036, UPD-038: both programs in one table per system; another Holm stops the script | job *measure*; a test of the script with a dummy process named Holm |
| UPD-037: a Linux-only break, one clippy warning or a crate with an advisory turns the run red | three planted commits on a test branch, run once when CI is set up |
| UPD-039: both test builds with the same `n`, none named `Holm.exe` or `Holm` | a step of job *build* that lists the artifact names |
| SRV-020: the download button leads to the new release | website test with a fake GitHub answer (W2) |
| SRV-028: a dev build refuses the live relay; a full run with outside network blocked passes; no live build before the owner agrees | `dialler.md` test of the B1 rule; every gate job runs with N2; R and D stop without `HOLM_LIVE_APPROVED` (tried once in a test repository) |
| SRV-025: old and new Holm in one network find each other | job *interop*, pair nearby discovery |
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
- A shorter `formats-basics.md` row in *Steps* V without the invalid UTF-8 file: the file stays, so no recorded check is lost.
- **Conflicts 1 to 5** at the top wait for the planner. This document follows `update.md` for 1, the old tool and three chapters
  for 2, reads 3 as the live service, splits the checks for 4, and names the excluded pictures for 5.
- **Left open:** where the measurement numbers live (artifact or committed file); the stricter limit against accepted pictures
  (0.2 % is a guess); whether prereleases carry the GIPHY key; the exact firewall and namespace commands of N2, which the first
  CI setup measures.
