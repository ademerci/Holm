# Design: updates, start at sign-in, version label

This document owns the update check, the offer, the download, the swap of the program on Windows with its way back, the
signature, the cleaning of left-overs, the sign-in switch and the version label. The bytes of a release and what the old
updater accepts are laid down in `formats-update.md`; this document never repeats them and names their sections instead.
Values marked *proposal* are guesses that the planner or the owner confirms.

**Open for the planner**

1. **Key 1 stays outside GitHub.** Architecture 8.7 says only that key 2's private half stays offline. A key the release job
   can read is in the hands of whoever takes over the GitHub account, which is the attack UPD-031 is meant to stop. This
   document keeps **both** private keys outside GitHub: the release job stops after the draft, the maintainer signs the
   draft's digest on their own computer, uploads the signature asset, and the job checks it with key 1's public half and
   publishes (part E.7). This is a hand step inside every release (`ci.md`, UPD-017); the owner confirms it.
2. **Algorithm.** Architecture 8.7 leaves the first algorithm open. This document chooses Ed25519 (established crates,
   simple offline tools; `crypto.md` picks the crate). The signature line begins with the algorithm's name, so a later
   algorithm can be added with a new key number without changing the format.
3. **Asking the program to end.** `events-and-effects.md` has the event `Ending { reason }` but no effect by which the core
   asks for the end. This document needs one: `RequestEnd(EndReason::Update)` (*proposal*). The program answers it with
   `Ending { reason: Update }` exactly as for *Quit*.
4. **A new name in the download folder.** UPD-007 lets clean-up delete only `<temp>/Holm-update-<id>/<id>/Holm.exe`. This
   document also keeps the download there as `download.zip` and `download.sig` while it runs, and adds both names to the
   clean-up list (part H). The chapter needs the same words.
5. **The failed copy.** `formats-update.md` 2.6 says the old helper keeps a failed new program as
   `.winnotch-failed-<id>.exe`; UPD-008's acceptance line says no backup or failed copy is left. Our own helper never makes
   a failed copy (the backup is renamed over it, step D.9); part H removes those of the old helper.
6. **New visible texts.** UPD-010, UPD-011, UPD-012, UPD-019 and UPD-031 say "the user is told" but give no words. The texts
   marked *proposal* in this document need entries in `docs/open-decisions.md` and translations (rule 5 of `ONBOARDING.md`).
7. **Checks after sleep.** The chapter says "every 2 hours" and nothing about sleep. The monotonic clock counts sleep on
   Windows and not on Linux. *Proposal* (step A.3): after waking, a check is due if 2 h of wall-clock time have passed.
8. **Where the swap code lives.** Architecture table 2 gives `holm-update` "swap with rollback" but forbids it input and
   output. Here every decision (is this release for us, is the package genuine, is the plan safe, the helper's phases) is a
   pure function in `holm-update`; the program crate `holm` carries out the file and process work they order. If the planner
   reads "swap" as the code that renames files, that code moves and `crates.md` changes.
9. **UPD-027 and UPD-019 overlap with `first-start.md`** (P3, SET-007, OVL-042). `first-start.md` owns the "at least 6 s"
   timer; this document only lists which paths must obey it and exempts the helper mode (part "At least 6 s").
10. **Linux and the signature.** UPD-031 allows "offered for checking by hand" on Linux. Nothing is built for it: Linux Holm
    only opens the release page (UPD-010); the signature asset stays on the release for anyone who wants it.

## Purpose

The user learns within 2 hours, and at once on a click, that a newer Holm exists, and can install it with one click on
Windows or open its download page on Linux. An update never leaves the user without a working program: at every moment,
also after a power cut, the program's path holds a whole program, old or new, and anything that goes wrong before the new
version runs for 5 s puts the old one back. An installed old Holm (1.5.1 to 2.10.1) can install the new Holm, and the new
Holm installs only releases signed by the maintainers.

## Features

Five parts cover every feature. Every section below refers to them by these names.

| Part | Where | Does |
| --- | --- | --- |
| **Judge** | crate `holm-update`, no input or output of its own | turns GitHub's answer into *no update*, *limited*, *error* or an *offer*; checks a downloaded package, the program inside and the signature; checks the plan; decides each helper phase |
| **Update state** | area `Update` in `holm-core` | timers, the offer, the pop-out once per version, dismissal, buttons and texts, the sign-in switch |
| **Update job** | program crate `holm`, run as a job | fetches the answer, downloads, stages the new file beside the program, writes the plan, starts the helper, opens the release page |
| **Helper** | the same `Holm.exe`, copied to the private `Updates` folder and started with `--update-helper <plan>`, Windows only | after the old Holm has ended: backup, swap, start, 5 s watch, putting back |
| **Release** | built by CI (`ci.md`), read by every Holm | the assets of part E |

No second program is built or shipped: the helper is a byte copy of the running program (architecture 3.1 allows exactly
this one helper).

| ID | Explained in |
| --- | --- |
| UPD-001 | *Steps* A.1 to A.4 (timers, switch, no pop-out on failure, no user data in the request) |
| UPD-002 | *Steps* A.5, B.3 and table T1 (page, texts, 403 and 429) |
| UPD-003 | *Steps* A.6 (Judge, order of checks of `formats-update.md` 4) |
| UPD-004 | *Steps* B.1 (pop-out once per version, retried after the next check) |
| UPD-005 | *Steps* B.2 (row, badge, dismissal) |
| UPD-006 | *Steps* C.1 to C.5 (activity check, download, checks, failure text in the notch and on the page) |
| UPD-007 | *Steps* C.6 to C.9 and D (staging beside the program, links, names, no administrator rights) |
| UPD-008 | *Steps* D.8 to D.11 (5 s watch, putting back, message "Holm update") |
| UPD-009 | *Steps* A.6, C.2 and C.7 (strictly higher, checked at the offer, before staging and in the helper) |
| UPD-010 | *Steps* C.10 (Linux opens the release page; address shown if no browser) |
| UPD-011 | *Steps* F (Windows Run entry) |
| UPD-012 | *Steps* F (Linux autostart file) |
| UPD-013 | not built: the take-over of the `WinNotch` entry is dead since 1.13.0 (decided with SET-006) |
| UPD-014 | *Steps* G (version and island label, one source for both) |
| UPD-019 | *Steps* C.11 and "At least 6 s" (portable beside the Store version). A Store version of the new Holm is not built now |
| UPD-020 | part E (repository, tag, latest) |
| UPD-021 | part E (one package, digest read back, address read back) |
| UPD-022 | part E (flat ZIP, allowed names, `THIRD-PARTY.txt`) |
| UPD-023 | part E (x64 GUI program) |
| UPD-024 | part E and *Steps* G (file version `X.Y.Z.0`) |
| UPD-025 | part E (product name `Holm` in block `040904B0`) |
| UPD-026 | part E (one file, static C runtime, `asInvoker`) |
| UPD-027 | *Steps* "At least 6 s" |
| UPD-029 | part E and *Tests* U29 (size, so the old helper's copy is fast) |
| UPD-030 | *Tests* U30 (old updater code of 2.9.1 and 2.10.1 installs the real package) |
| UPD-031 | *Steps* A.6, C.3 and E.7 (signature asset, two keys) |
| UPD-033 | *Steps* A.7 (copy that cannot update itself) |
| UPD-035 | *Steps* H and table T7 (left-overs) |
| CRY-033 | *Steps* C.3 and C.4 (size, digest and signature before anything is installed) |
| SRV-021 | part E (a release in the form old Holm accepts) |

## State

**S1. The switch** `CheckForUpdatesAutomatically` in `settings.json`, default `true`, synced with the account. Owned by
`storage.md`; this document reads it from the settings snapshot and reacts to its change.

**S2. In memory, owned by the Update state in the core**, lost at the end of the program on purpose (the chapter wants a
dismissal and the pop-out to come back after a restart):

| Name | Type | Meaning |
| --- | --- | --- |
| `phase` | `Off`, `Idle`, `Checking { op, manual }`, `Downloading { op, offer, origin, percent }`, `Staging { op, offer, origin }`, `HandingOver { op }`, `Closing` | what runs now; exactly one. `Off`: a self-test; never changes in a run |
| `last` | `Never`, `Ok`, `Limited`, `Failed`, `Unsigned` | result of the last finished check; drives the status line |
| `last_install` | `None` or `Failed(row of T3)` | the last install failure in this run, for the status line |
| `offer` | `Option<Offer>` | the newest release that passed every check of A.6. Stays after a later failed check (UPD-001) |
| `popped` | `Option<Version>` | the version whose pop-out was shown in this run |
| `dismissed` | `Option<Version>` | the version whose row the user dismissed in this run |
| `next_check` | `Option<Mono>` | due time of the next automatic check; `None` while the switch is off |
| `last_check_wall` | `Option<Wall>` | wall time the last check began (A.3) |
| `self_update` | `Can` or `Cannot(reason)` | fixed at the start (A.7); on Linux always `Can` in the meaning "opens the page" |
| `autostart` | `Unknown`, `On`, `Off`, `Busy` | the sign-in switch as the system has it (F) |

`Origin` is where the user clicked: `Popout`, `Row` or `Page`. It decides only where a failure is told (UPD-006).

`Offer` is the value made by the one parser of `update::package` (architecture 8.5): version, tag text, package name, size,
SHA-256, package address, signature asset name, size and address, release page address. Nothing else from GitHub's answer is
kept; the release notes are dropped while reading.

**S3. On disk, owned here, only while an update runs.** `<id>` is 32 lower-case hex digits from the system's random source,
new for every update. `<prog>` is the folder of the running program. The names beside the program and in `<temp>` are the
old updater's (`formats-update.md` 2.7), on purpose: one clean-up rule covers both, and a person who finds one knows what it is.
The work folder is the private temporary folder of purpose `Updates` (`formats-files.md` 10.4).

| File | Made in | Removed in | Holds |
| --- | --- | --- | --- |
| `<temp>/Holm-update-<id>/<id>/download.sig` | C.3 | C.9, or on any failure | the signature asset |
| `<temp>/Holm-update-<id>/<id>/download.zip` | C.4 | C.9, or on any failure | the package as downloaded |
| `<prog>/.winnotch-write-<id>` | C.6 | C.6, at once | write probe, empty |
| `<prog>/.winnotch-update-<id>.tmp` | C.6 | D.6 (renamed onto the program), or on any failure | the checked new program |
| `<prog>/.winnotch-previous-<id>.exe` | D.5 | D.10 after a good start; kept when D.11 cannot put it back, or after a power cut | a complete copy of the old program |
| `Updates/<id>/helper.exe` | C.8 | H, at a later start | a byte copy of the running program, which acts as helper |
| `Updates/<id>/plan.json` | C.8 | H | the plan of S5 |
| `Updates/<id>/ready`, `cancel`, `error.txt` | D.1, C.9 / state table, D.12 | H | empty marks; the reason of a failure |

**S4. Built into the program:** the running version, the island name, two Ed25519 public keys with the key numbers `1` and
`2` (owned by `crypto.md`), the repository `ademerci/Holm`, and whether this is a release build. A program that knows key 2
only as a reserve accepts it at once; there is no switch between them.

**S5. The plan** (`plan.json`), written by the running Holm and read only by a helper made from the same program file, so
its form is private to one version and not a contract. Default encoder, at most 16 KiB. Members: `Id`, `Program` (full
path), `Staged` (the `.tmp` path), `Backup` (the `.winnotch-previous-<id>.exe` path), `DownloadFolder`, `OldSha256` (the
running program), `NewSha256`, `Version` (`X.Y.Z.0`), `ParentPid`, `ParentStart` (the process start time as the system
reports it), and the texts of table T4 already in the user's language.

**S6. The helper's phase**, in the helper process only, lost when it ends: `Plan`, `WaitOld`, `Recheck`, `Backup`, `Swap`,
`Verify`, `Launch`, `Watch`, `Done`, `Restore`, `Report`. Table T6.

**S7. Autostart:** the system entry is the only truth (`formats-files.md` 11.3). Nothing is kept in `settings.json`, nothing
is synced; the switch reads the entry every time the *General* page is shown.

## Inputs and outputs

All messages are variants of the area `Update` in the four top types of `events-and-effects.md`. Names are *proposal*
where that document has not named them yet.

**Events into the core**

| Event | From | Carries |
| --- | --- | --- |
| `System(Timer(Update(Check)))` | main loop | due time reached |
| `System(Timer(Update(Cleanup)))` | main loop | 60 s after the start (H) |
| `System(Resumed { .. })` | platform backend | the computer woke |
| `System(Ending { reason })` | program | quit, session end, a second start, or the answer to `RequestEnd` |
| `Data(PermitChanged(Open))` | `first-start.md` | data may be written; clean-up may run |
| `Update(Fetched { op, verdict })` | update job | `NoUpdate`, `Limited`, `Error(CheckError)`, `Unsigned`, `Offer(Offer)` |
| `Update(Progress { op, percent })` | update job | 0 to 100, at most one per whole percent |
| `Update(Downloaded { op, result })` | update job | `Ok(VerifiedPackage)` or `Err(InstallError)` |
| `Update(Staged { op, result })` | update job | `Ok(Plan)` or `Err(InstallError)` |
| `Update(HelperReady { op, result })` | update job | `Ok` when `ready` appeared, else `Err(InstallError::Helper)` |
| `Update(PageOpened { op, ok })` | update job | Linux and UPD-033 link: did the browser start |
| `Update(Autostart { op, result })` | update job | `Ok(on)` or `Err(AutostartError)` |
| `Ui(Update(CheckClicked))`, `Ui(Update(UpdateClicked { origin }))`, `Ui(Update(RowDismissed))`, `Ui(Update(AutoCheckSwitched(bool)))`, `Ui(Update(AutostartSwitched(bool)))`, `Ui(Update(LinkClicked))` | UI | |

**Effects out of the core**

| Effect | Target | Meaning |
| --- | --- | --- |
| `Fetch { op }` | `Job` | ask GitHub for the latest release (A.6) |
| `Download { op, offer }` | `Job` | signature, then package, then checks (C.3, C.4) |
| `Stage { op, package }` | `Job` | put `Holm.exe` beside the program, check it, write the plan (C.6 to C.8) |
| `StartHelper { op, plan }` | `Job` | copy is made; start it and wait for `ready` (C.9) |
| `OpenPage { op, url }` | `Job` | Linux, and the link of UPD-033 |
| `ReadAutostart { op }`, `SetAutostart { op, on }` | `Job` | F, through the backend trait `Autostart` |
| `Clean` | `Job` | H |
| `Cancel(op)` | `Job` | stop and delete what the operation made; after `StartHelper` also write `cancel` |
| `Popout(UpdateAvailable { version })` | `Ui` | asks `notch-cards.md` for the 8 s pop-out |
| `NotchMessage(text)` | `Ui` | the 8 s message of UPD-006 in the notch |
| `Fact(UpdateInstalling(bool))` | core fact table | other areas pause sharing and refuse new activity (`transfer.md`) |
| `RequestEnd(EndReason::Update)` | program | end as on *Quit* (open point 3) |
| `Log { area: "update", code, number }` | `Log` | one line per failure; `number` is the row of the failure tables; never a path, a version text from GitHub or release notes (architecture 9.3) |

The core asks the fact table "is an activity running?" (a transfer, a stream or call, a shared view, a card). It reads it,
it does not own it.

## Steps

### A. Checking

1. **Timers.** At `Started`, if the switch is on and `phase` is not `Off`, `next_check = start + 20 s`. When a check ends
   (any verdict), `next_check = now + 2 h`. The scheduler entry is `Update(Check)` with the tolerance of
   `events-and-effects.md` (a tenth of the period, at most 5 s). No check runs before the write permit is open
   (`first-start.md` P2); a due check waits for it.
2. **Switch.** Turning it off sets `next_check = None` and cancels nothing that runs; the answer of a running check is still
   used. Turning it on sets `next_check = now + 20 s`. A change that arrives from the account acts the same way.
3. **Sleep** (*proposal*, open point 7). On `Resumed`, if `last_check_wall` is more than 2 h ago, `next_check = now + 20 s`.
4. **Who may start a check.** A check starts only in `Idle`. A due timer in another phase is moved to `now + 2 h`. The
   request carries the headers of `formats-update.md` 2.2 and nothing else: no user id, no sign-in, no installed version.
5. **Manual check.** `CheckClicked` in `Idle` starts a check with `manual = true`, also with the switch off. The button reads
   "Checking…" and the status "Checking GitHub for a new release…". In any other phase the button is disabled (B.3).
6. **The job.** `Fetch` goes through `dial` with the GitHub row of `dialler.md` (system proxy, certificate check, the
   redirect rule of `formats-update.md` 2.3: at most 5, each to a GitHub host, HTTPS, default port; 1,048,576 bytes; 30 s).
   The Judge reads status and body in exactly the order of `formats-update.md` 4 *Check*, steps 1 to 11, against the running
   version, and adds one check after step 10: exactly one asset named `Holm-X.Y.Z-win-x64.zip.sig` with state `uploaded`,
   size 1 to 512, and address `https://github.com/ademerci/Holm/releases/download/vX.Y.Z/Holm-X.Y.Z-win-x64.zip.sig`;
   otherwise `Unsigned`. The same rules hold on Linux, so both systems offer exactly the same releases and nobody is offered
   an update that can never install.
7. **Can this copy update itself?** Fixed once at the start. Windows: if the process does not run as x64 natively, reason
   "Automatic updates are available for the Windows x64 version."; else if this is not a release build or the program
   file name does not end in `.exe` (any case), reason "Run the published Holm executable to install updates
   automatically."; else if the program file or its folder is a link, reason "Holm cannot update this folder. Move the app
   to a folder you can write to, then try again."; else `Can`. Linux: always the page (C.10). With a reason, the offer is
   still found and shown, but the update button is disabled, the reason is its tooltip and the line under the status, with
   the link "release page" that opens `https://github.com/ademerci/Holm/releases/tag/<tag>`.
8. **Verdict.**
   - `Offer`: `offer` is replaced; `last = Ok`. Then B.1.
   - `NoUpdate`: `offer = None`; `last = Ok`.
   - `Limited`: `last = Limited`; `offer` stays.
   - `Unsigned`: `last = Unsigned`; `offer` stays.
   - `Error`: `last = Failed`; `offer` stays. Never a pop-out, also not for a manual check: the page says it.

### B. Showing the offer

1. **Pop-out.** After a check whose verdict is `Offer`, if `popped` is not this version and `phase = Idle`, the core sends
   `Popout(UpdateAvailable)`. `notch-cards.md` shows it for 8 s ("Holm x.y.z is available", second line "Click to update
   and restart Holm" on Windows, "Click to get it" on Linux) only if the notch is visible, not under the pointer, not
   busy, not sharing, not showing a card or another pop-out. Quiet hours and *Mute pop-outs* do not stop it. Only when it
   was really shown does it answer, and `popped` becomes this version; otherwise the next check tries again. A click on it
   is `UpdateClicked { origin: Popout }`; once another message has taken the pop-out, a click on it is that message's.
2. **Row and badge.** While `offer` is set and `dismissed` is not its version, the offer counts as one notification
   (`notifications.md`, also with `ClosedNotchMessages` off): the blue round download icon in the closed notch and beside
   the music, and the row "Holm x.y.z is available" in the open notch. A click on the row closes the notch and is
   `UpdateClicked { origin: Row }`. Dismissing sets `dismissed`; the *Updates* page still offers it; an install that starts
   clears it. In `Downloading`, `Staging` and `HandingOver` the row shows the progress text and cannot be clicked, the icon
   gets the green ring, and the badge shows also in the instrument layout.
3. **The page.** *Settings › Updates* shows "Holm x.y.z" (running version), the switch with the tooltip "Checks at startup
   and every two hours. You choose when to install.", the status line of table T1, the button "Check for updates", and,
   while `offer` is set, the second button "Update to x.y.z and restart" (Windows) or "Get x.y.z" (Linux, tooltip "Opens
   the release page to download it."). Both buttons are disabled unless `phase = Idle`. Every text is in the user's
   language.

Table T1, status line:

| State | Text |
| --- | --- |
| `Checking` | "Checking GitHub for a new release…" |
| `Downloading` | "Downloading update… N%" |
| `Staging`, `HandingOver`, `Closing` | "Preparing to restart…" |
| `Idle`, `last_install` set | the failure text of table T3 |
| `Idle`, `offer` set | "Version x.y.z is ready to download" |
| `Idle`, `last = Limited` | "GitHub is limiting update checks. Try again later." |
| `Idle`, `last = Unsigned` | "This update isn't signed by the Holm team, so it can't be installed." (*proposal*) |
| `Idle`, `last = Failed` | "Couldn't check for updates. Please try again." |
| `Idle`, `last = Ok`, no offer | "You're up to date · x.y.z" |
| `Idle`, `last = Never` | empty (*proposal*: as 2.10.1 before the first check) |

### C. Installing

1. **Click.** `UpdateClicked` in `Idle` with an `offer`: on Linux go to C.10. On Windows with `Cannot(reason)`: the reason
   shows in the notch for 8 s if the origin was the pop-out or the row, else on the page; stop. If an activity runs:
   "Finish or dismiss the current activity, then try again." where the user clicked; stop. Otherwise `dismissed = None`,
   `last_install = None`, fact `UpdateInstalling(true)`, `phase = Downloading`, effect `Download`.
2. **Version again.** The job compares the offer with the running version once more (strictly higher, `formats-update.md`
   2.1); else `Err(NotNewer)`.
3. **Signature first.** The job creates `<temp>/Holm-update-<id>/<id>/` (private, no link at any level) and downloads the
   signature asset to `download.sig` (at most 512 bytes, 30 s, same redirect rule, `User-Agent` of `formats-update.md` 2.2).
   The Judge checks it (E.7) against the tag, the package name, the size and the digest of the offer. A missing, unreadable
   or wrong signature is `Err(Signature)`; nothing else is downloaded, so a package that GitHub's digest does not match the
   signature is never written to disk.
4. **Package.** Download into `download.zip`, created new (never opened if it exists), and the Judge's checks in the order
   of `formats-update.md` 4 *Download and unpack*, steps 1 to 9: `Content-Length` if present equals the size, more bytes
   than the size end the download at once, fewer at the end are an error, digest over exactly the bytes read, archive,
   program header, file version `X.Y.Z.0`, product name. The worker writes bytes and computes no hash (`crates.md`:
   `holm-net` does not call `holm-crypto`); the stage job hashes. A progress event at each new whole percent of `size`. Both
   files together have 15 minutes, with no resume and no automatic retry. The result is `VerifiedPackage` (architecture
   8.5): the path of `download.zip`, the place of `Holm.exe` in it, its size and the version.
5. **Activity again.** At `Downloaded(Ok)` the core asks again; if an activity started meanwhile: "Finish or dismiss the
   current activity, then try updating again.", `Cancel`, the download folder is deleted, `phase = Idle`, fact
   `UpdateInstalling(false)`.
6. **Stage.** `phase = Staging`, effect `Stage`. The program path is the running process's own path. Refuse if the program
   or its folder is a link (any reparse point, as `symlink_metadata` and the file attributes show it). Refuse if any of
   `.winnotch-write-<id>`, `.winnotch-update-<id>.tmp`, `.winnotch-previous-<id>.exe`, `.winnotch-failed-<id>.exe` exists;
   then nothing is overwritten or deleted and a new `<id>` is **not** tried: the user tries again. Probe the folder: create
   `.winnotch-write-<id>` with "create new" and delete it; access denied means the folder is not writable (T3 row 7). Create
   `.winnotch-update-<id>.tmp` with "create new", unpack only `Holm.exe` into it, writing at most its stated size and never
   beyond 536,870,912 bytes, flush it to the disk, close it. Administrator rights are never asked for.
7. **Check the copy.** Read the staged file again: SHA-256 equal to the unpacked bytes, size equal, the PE rules of
   `formats-update.md` 2.5 (machine, not a DLL, GUI subsystem, `VS_FIXEDFILEINFO` equal to `X.Y.Z.0` of the offer,
   `ProductName` exactly `Holm` and a non-empty `FileVersion` in the same block), version strictly higher than the running
   one, not the running program (not the same path, not the same file id).
8. **Plan.** Create `Updates/<id>/`, copy the running program to `Updates/<id>/helper.exe` and compare its SHA-256 with the
   running program's. Write `plan.json` (S5). Delete `download.zip` and `download.sig`. Answer `Staged(Ok(plan))`. On any
   failure in C.6 to C.8 delete exactly the names this `<id>` made.
9. **Hand-over.** At `Staged(Ok)`: `phase = HandingOver`, the status reads "Preparing to restart…". Check the activity
   again (row 2 of T3 if one runs; the staged file and the work folder are deleted). Effect `StartHelper`: the job starts
   `helper.exe --update-helper <plan>` without a console and not through the shell, and waits at most 30 s for `ready`.
   No `ready` in time, or the helper ended: `HelperReady(Err)`, row 9 of T3, the staged file is deleted, Holm keeps
   running and nothing was replaced. On `HelperReady(Ok)`: `phase = Closing`, effect `RequestEnd(Update)`. The ending is
   that of *Quit* (architecture 3.7, `first-start.md` P3): the disk thread finishes its queue, sockets close, the lock is
   released when the process ends; the 10 s latest end of UPD-034 holds. Until the process has ended, the installed
   program is untouched.
10. **Linux.** `OpenPage` with `https://github.com/ademerci/Holm/releases/tag/<tag>` through the backend's "open address"
    call; `phase` stays. If it fails: the notch (from pop-out or row) or the page shows "Couldn't open the browser. The
    release is at <address>" (*proposal*) with the address selectable. Nothing is downloaded or replaced.
11. **Store version running** (Windows, UPD-019). At the start, after the lock (`first-start.md`), the backend reports
    whether a process named `Holm` in this session belongs to the package family `HolmTeam.HolmforWindows_2jmhnt2pkv2gj`
    (`platform-windows.md`). If yes: the notch is not shown, the message "The Microsoft Store version of Holm is already
    running." (*proposal*) is shown, and the process ends by the rule of "At least 6 s". Skipped with a developer data
    folder.

During `Downloading` or `Staging`, `Ending` (the user quits) sends `Cancel(op)`; the job deletes what this `<id>` made, and
Holm ends normally with the old program. During `HandingOver` before `ready`, `Cancel` also writes `cancel`; the helper then
ends and touches nothing. A failure in C.2 to C.9 shows the text of table T3 for 8 s in the notch when the origin was the
pop-out or the row, and on the page in any case; then `phase = Idle`, fact `UpdateInstalling(false)`, so sharing starts
again. No automatic retry.

### D. The helper (Windows)

`helper.exe --update-helper <plan>`. In this mode the program opens no notch or window, takes no lock, reads and writes no
data file and has no core: it runs the phases of S6 with `holm-update` deciding and the Windows backend acting, and ends.
`P` is `Program`, `T` `Staged`, `B` `Backup`. Each step names the row of table T4 it ends in.

1. **Plan.** Read and check `plan.json`: size, every path of the exact form of S3 with the plan's `Id`, `T` and `B` in the
   folder of `P`, the work folder is the helper's own folder. Else T4 row 1, nothing touched. Create `ready`.
2. **WaitOld.** Open the old Holm's process by `ParentPid` and compare its start time with `ParentStart`; a process with that
   number and another start time counts as ended and is never waited for or touched. Wait on its handle at most 90 s. Not
   ended in time: T4 row 2. `cancel` present: end without a message, delete `T`, touch nothing else.
3. **Recheck.** `P` and its folder are not links; SHA-256 of `P` equals `OldSha256`; SHA-256 of `T` equals `NewSha256`;
   numeric file version of `T` equals `Version`; `B` does not exist. Else T4 row 3.
4. **Room.** The volume of `P` has free space for `B` (the size of `P` plus 1 MiB, *proposal*). Else T4 row 3 (disk full).
5. **Backup.** Copy `P` to `B` with "create new", flush it to the disk, compare its SHA-256 with `OldSha256`. Else delete
   `B`, T4 row 3. `P` is not changed by this step.
6. **Swap.** Rename `T` onto `P`, replacing it, in one rename on the same volume with write-through (`MoveFileEx` with
   replace and write-through, `platform-windows.md`). A sharing violation (a scanner holds a file) is retried every 250 ms
   for 10 s. The rename never succeeded: `P` is still the old program; T4 row 4.
7. **Verify.** SHA-256 of `P` equals `NewSha256`. Else D.11.
8. **Launch.** Start `P` (the user's own file name is kept) without arguments, working folder = its folder, not through the
   shell. A program that cannot be started counts as ended: D.11.
9. **Watch.** Watch exactly that process for 5 s. If it ends within 5 s, for any reason and with any exit code: D.11.
10. **Done.** Still running after 5 s: delete `B` and the download folder; end. The work folder stays for H, because a
    running program cannot delete itself. The new Holm treats this run as the first start of a new version (`Holm3` names
    another version, architecture 4.4) and keeps its first process alive 6 s.
11. **Restore** (UPD-008). Rename `B` onto `P`, replacing the new program (retries as in D.6), compare `P` with `OldSha256`,
    start `P` as in D.8, then T4 row 5. No failed copy is made or kept.
12. **Report.** Write the message to `error.txt` and show a system message box titled "Holm update". If putting back failed,
    the message ends with " The previous version is available at: <path of B>" and `B` is not deleted (T4 row 6).

Every replacement is one rename and the backup is complete on the disk before it, so the user's path always holds a whole
program, old or new, also after a power cut between any two steps. The helper never renames a running program, so the
design needs no measurement of that.

### At least 6 s alive (UPD-027)

`first-start.md` P3 owns the timer: every run keeps its first process alive until 6,000 ms of `Mono` have passed since its
start; the window and the notch may go earlier. Exceptions: the system ends the session (sign-out, shut-down), the self-test
(OVL-046), and the helper mode of part D, which the old updater never starts and which on success runs longer than 5 s
anyway. The rule holds for: *Quit* in the first seconds, a second start that only wakes the running Holm, the Store case of
C.11, a restart for a design change (`--restart`), a panic on the main thread (architecture 9.4), and a failed load of data.
No path of the program starts another process and ends instead (architecture 3.1), except the update helper of part D.

### E. The release (built by CI, read by every Holm)

The jobs are `ci.md`'s; what they must produce is laid down here and byte for byte in `formats-update.md` 3.

1. Repository `ademerci/Holm`, a published release marked *Latest*, not a draft, not a prerelease, tag `vX.Y.Z` higher
   than every earlier release. The first Rust release is `v3.0.0` "Grassholm" (UPD-020).
2. Exactly one `Holm-X.Y.Z-win-x64.zip`, 1 to 268,435,456 bytes. The release job reads its own draft back (name, state
   `uploaded`, size, digest equal to the file built, answer at most 1,048,576 bytes) before publishing, and reads
   `releases/latest` after publishing to compare the download address. Any difference: nothing is published, or the job
   fails and says so.
3. The ZIP: `Holm.exe`, `LICENSE`, `README.txt`, `THIRD-PARTY.txt` in this order, Deflate, no folders
   (`formats-update.md` 3.3; `THIRD-PARTY.txt` by the planner's default for UPD-022, vector Z3).
4. `Holm.exe`: x64, Windows GUI subsystem (the program crate sets `windows_subsystem = "windows"` for every build that is
   not a test), not a DLL.
5. Version resource made by `winresource` from the one version in `Cargo.toml` (G): fixed file version `X.Y.Z.0`, one string
   block `040904B0` with `ProductName` `Holm` and `FileVersion` `X.Y.Z.0`, translation `0x0409, 0x04B0`.
6. One file: icons, fonts and sounds are inside; the C runtime is linked statically (`+crt-static`, `crates.md`); the
   manifest asks for `asInvoker`; no DLL outside the system's is loaded at the start; Windows 10 2004 and later on x64. It
   is far smaller than 2.10.1's 185,603,711 bytes, which keeps the old helper's copy well inside its time (UPD-029).
7. **Signature.** One more asset, `Holm-X.Y.Z-win-x64.zip.sig`, never inside the ZIP. Its content is ASCII, exactly one line
   ending in LF, at most 512 bytes:

   `ed25519 <key> <signature>`

   with single spaces, `<key>` `1` or `2`, and `<signature>` the 64 signature bytes in padded standard Base64 (88
   characters). The signed message is the ASCII text of these five lines, each ending in LF:
   `Holm update` / `vX.Y.Z` / `Holm-X.Y.Z-win-x64.zip` / `<size in decimal, no leading zeros>` / `<SHA-256 in lower-case hex>`.
   The first line keeps an update key from signing anything else by mistake. The Judge refuses: another first word (also
   `Ed25519`), another key number, other white space or a second line, a Base64 that `formats-basics.md` refuses, a wrong
   length, and a signature that `holm-crypto` does not verify with the named key. The maintainer signs with key 1, held
   outside GitHub (open point 1); key 2's private half is kept offline and used only if key 1 is lost. Old Holm ignores
   this asset (`formats-update.md` 2.1, "Other files").
8. The Linux archive and the separate `Holm.exe` as `formats-update.md` 2.8 and UPD-017 (`ci.md`).

### F. Start at sign-in (UPD-011, UPD-012)

1. When the *General* page is shown, `ReadAutostart`; the switch shows `On` only if the system entry names this very program
   (`formats-files.md` 11.3; Windows: the value contains the full path, case ignored; Linux: the file contains
   `Exec=<command>` and LF). A moved program reads `Off`. An entry written by 2.10.1 for the same path reads `On`.
2. A click sends `SetAutostart`; the switch shows the new value and is `Busy` until the answer. Windows writes or deletes
   the value `Holm` in the current user's Run key: the full path in double quotes, no arguments. Linux writes
   `holm.desktop` completely or not at all, mode 0600, creating the folder; refuses a path with CR, LF or NUL; neither
   writes nor deletes a link; off twice is fine. The system calls are WIN-024's and LNX-020's.
3. On failure the switch goes back to the value read before, the page says "Couldn't change the start at sign-in."
   (*proposal*), and `ReadAutostart` runs again. During a self-test the switch is disabled and no effect is sent.
4. An update keeps the program's path, so an entry made by old Holm stays valid; an update never writes the entry.

### G. Version and island

The version is `version` in the program crate's `Cargo.toml` (`X.Y.Z`); the island is the text
`package.metadata.holm.island`. The build reads both once: the label of the Holm window reads `X.Y.Z • <island>`, or
`X.Y.Z` with no island; the Judge compares with `X.Y.Z`; the version resource (E.5) is `X.Y.Z.0`. Each part is at most
65535; the build fails otherwise. The release job refuses a version or island that differs from these two (UPD-017,
`ci.md`).

### H. Left-overs (UPD-035)

When both have happened, `Data(PermitChanged(Open))` and `Update(Cleanup)` (once, 60 s after `Started`, tolerance 5 s), and
only if `phase = Idle`, the core sends `Clean` once per run. The job deletes regular files and then folders that are empty
(never links, never anything modified in the last 60 s) of exactly these forms, `<id>` being 32 lower-case hex digits:

- beside the running program: `.winnotch-write-<id>`, `.winnotch-update-<id>.tmp`, `.winnotch-failed-<id>.exe`;
- in `<temp>`: `Holm-update-<id>/<id>/` with `Holm.exe`, `download.zip`, `download.sig`, then the two folders;
  `WinNotch-update-<id>/<id>/Holm.exe` the same way;
- `<temp>/Holm/Updates/<id>/` and `<temp>/WinNotch/Updates/<id>/` with only `install.ps1`, `helper.exe`, `plan.json`,
  `ready`, `cancel`, `error.txt`; a folder with any other entry keeps that entry and the folder;
- `Holm-badges-<number>-<id>` and `WinNotch-badges-<number>-<id>` directly in `<temp>`, where `<number>` is not a running
  process (SET-020).

Never touched: `.winnotch-previous-<id>.exe` (it may be the only working copy), the unpacked libraries of the old .NET app
(owner's decision for UPD-035: update left-overs only), and any other name, also a similar one (`.winnotch-update-xyz.tmp`,
`Holm-update-notes`). A file that cannot be deleted (in use) is left and tried at the next start. Linux: only the private
`Updates` folder. Table T7.

### Table T5: core phase against event

"ignore" means the event changes nothing; answers of finished operations are dropped by `events-and-effects.md` part A
before they reach this table. `Off` answers every event with "ignore" and is not repeated.

| Event \ phase | `Idle` | `Checking` | `Downloading` | `Staging` | `HandingOver` | `Closing` |
| --- | --- | --- | --- | --- | --- | --- |
| Timer `Check` | start check (A.4) | move to now + 2 h | move to now + 2 h | move to now + 2 h | move to now + 2 h | ignore |
| `CheckClicked` | start check, manual | ignore (button disabled) | ignore | ignore | ignore | ignore |
| `AutoCheckSwitched` | set or clear `next_check` (A.2) | same; the running check ends normally | same | same | same | ignore |
| `Fetched` (own op) | dropped | verdict (A.8), `Idle`, B.1 | dropped | dropped | dropped | dropped |
| `UpdateClicked` Windows | C.1 | ignore (disabled) | ignore | ignore | ignore | ignore |
| `UpdateClicked` Linux | C.10, stays `Idle` | C.10, stays `Checking` | not reached | not reached | not reached | ignore |
| `Progress` | dropped | dropped | `percent`, status, ring | dropped | dropped | dropped |
| `Downloaded Ok` | dropped | dropped | C.5, then `Staging` | dropped | dropped | dropped |
| `Downloaded Err` | dropped | dropped | T3 text, `Idle` | dropped | dropped | dropped |
| `Staged Ok` | dropped | dropped | dropped | C.9, `HandingOver` (or activity: T3 row 2, `Idle`) | dropped | dropped |
| `Staged Err` | dropped | dropped | dropped | T3 text, `Idle` | dropped | dropped |
| `HelperReady Ok` | dropped | dropped | dropped | dropped | `RequestEnd`, `Closing` | dropped |
| `HelperReady Err` | dropped | dropped | dropped | dropped | T3 row 9, `Idle` | dropped |
| `RowDismissed` | set `dismissed` | set `dismissed` | ignore (row not clickable) | ignore | ignore | ignore |
| `PageOpened` false | C.10 text | C.10 text | ignore | ignore | ignore | ignore |
| `Autostart` result | F.3 | F.3 | F.3 | F.3 | F.3 | ignore |
| `Resumed` | A.3 | ignore (the request fails or ends by itself) | ignore (the 15 min limit counts on) | ignore | ignore | ignore |
| `Cleanup` timer | H | wait for `Idle`, then H | wait | wait | wait | ignore |
| `WorkerDied` with our op | ignore | `last = Failed`, `Idle` | T3 row 10, `Idle` | T3 row 10, `Idle` | T3 row 10, `Idle` | ignore |
| `Ending` (user, system, second start) | disarm, end | `Cancel`, end | `Cancel`, download folder deleted, end | `Cancel`, staged file and work folder deleted, end | `Cancel`, `cancel` written, staged file deleted, end | expected end: the helper takes over |

### Table T6: helper phase against outcome

| Phase | Passes | Fails | `cancel` seen | Time limit |
| --- | --- | --- | --- | --- |
| `Plan` | `WaitOld` | T4 row 1, nothing touched | end, nothing touched | none |
| `WaitOld` | `Recheck` | process unreadable: T4 row 2 | end, `T` deleted | 90 s: T4 row 2 |
| `Recheck` | `Backup` | T4 row 3 | not read any more | none |
| `Backup` | `Swap` | `B` deleted, T4 row 3 | not read | none |
| `Swap` | `Verify` | rename never succeeded: T4 row 4 | not read | 10 s of retries |
| `Verify` | `Launch` | `Restore` | not read | none |
| `Launch` | `Watch` | `Restore` ("The new version could not be started.") | not read | none |
| `Watch` | `Done` | process ended: `Restore` ("The new version closed during startup.") | not read | 5 s, then passes |
| `Done` | end | a delete fails: end; H removes it later, `B` stays | not read | none |
| `Restore` | `Report` with "restored" | `Report` naming `B`; `B` kept | not read | 10 s of retries |
| `Report` | end | message box cannot show: `error.txt` stays for the next start's log line | not read | none |

### Table T7: clean-up against what it finds

| Found | Action |
| --- | --- |
| exact name, regular file, older than 60 s | deleted |
| exact name, link | left |
| exact name, modified in the last 60 s | left; next start |
| similar name (other length, upper-case hex, other ending) | left |
| `.winnotch-previous-<id>.exe` | left, always |
| folder with an unknown entry inside | the known files deleted, the folder left |
| delete fails (in use) | left; tried again at the next start |

## When something goes wrong

The user never sees an error code here (architecture 9.2: codes only for transfers, streams and calls). Each row logs one
line with area `update`, the code given and the row number.

Table T2, check (A.6). The offer found before stays in every row.

| Row | What | User sees | Code | Again |
| --- | --- | --- | --- | --- |
| 1 | no network, DNS, no TCP in 15 s, proxy refused or wants NTLM, certificate not valid (`dialler.md` 4, 5, 7) | page: "Couldn't check for updates. Please try again."; automatic: nothing pops out | `HM-I01` | next check in 2 h, or a click |
| 2 | redirect to another host, scheme or port, or a sixth | same | `HM-I01` | same |
| 3 | 403 or 429 | page: "GitHub is limiting update checks. Try again later."; never "up to date" | `HM-I01` | same |
| 4 | other status outside 200 to 299, except 404; 5xx | same as row 1 | `HM-I01` | same |
| 5 | body over 1,048,576 bytes, over 30 s, not JSON | same as row 1 | `HM-P01` | same |
| 6 | steps 6 to 10 of `formats-update.md` 4: package missing, doubled, incomplete, no digest, other address (also on Linux) | same as row 1 | `HM-P01` | same |
| 7 | no valid signature asset | page: the `Unsigned` text of T1; no pop-out, no row | `HM-C01` | same |
| 8 | 404, draft, prerelease, tag not a version, not higher | nothing; "You're up to date · x.y.z" | none | same |
| 9 | a check comes due while another check or an install runs, or while ending | nothing | none | next period |
| 10 | pop-out not allowed now | nothing; the badge and row count it | none | next check (up to 2 h) |

Table T3, install (C.1 to C.9). Shown on the page, and in the notch for 8 s when the click came from the pop-out or row.
After each row: the files of this `<id>` deleted, the installed program byte-identical, `phase = Idle`, sharing starts
again, the offer kept. No automatic retry; the user clicks again.

| Row | What | User sees | Code |
| --- | --- | --- | --- |
| 1 | activity at the click | "Finish or dismiss the current activity, then try again." | none |
| 2 | activity after the download or after staging | "Finish or dismiss the current activity, then try updating again." | none |
| 3 | network breaks, sleep, redirect, status, 15 minutes over, wrong length, download folder a link or cannot be made | "Update couldn't finish. Your current version is unchanged; try again." | `HM-I01` |
| 4 | digest, archive rule, `Holm.exe` too large or not its stated size, header, version, product name (`formats-update.md` 4) | same as row 3 | `HM-C01` (digest), `HM-P01` (others) |
| 5 | signature asset malformed, unknown algorithm or key, other name, size or digest, signature refused | the `Unsigned` text of T1 (*proposal*); it fails again until a new release | `HM-C01` |
| 6 | not newer than the running version (C.2, C.7) | same as row 3 | `HM-P01` |
| 7 | folder not writable; program or folder a link | "Holm cannot update this folder. Move the app to a folder you can write to, then try again." for the first; row 3 for links. Never a request for administrator rights | `HM-F01` |
| 8 | a name of C.6 already exists (that file untouched); disk full; write error; read-back digest differs; staged file is the program; helper copy differs; plan cannot be written | row 3 | `HM-F01` |
| 9 | helper not started or no `ready` within 30 s (blocked by a scanner or Smart App Control) | row 3; Holm keeps running, nothing replaced | `HM-F01` |
| 10 | the job's worker died | row 3 | `HM-X00` |
| 11 | `Cannot(reason)` | the reason of A.7 | none |
| 12 | Linux: no browser | "Couldn't open the browser. The release is at <address>" (*proposal*) | none |
| 13 | old Holm crashes during C | nothing | partial files of `<id>` stay; H removes them at a later start |

Table T4, helper (part D). The core is gone; the only way to speak is the message box titled "Holm update".

| Row | What failed | What happens | User sees |
| --- | --- | --- | --- |
| 1 | the plan (D.1) | nothing touched, `T` stays for H | "Holm update": the reason and "Holm was not changed." (*proposal*) |
| 2 | old Holm not gone after 90 s, or its process unreadable (D.2) | `T` deleted; old Holm keeps or ends by itself (its 10 s latest end) | "Holm did not close in time. The original app was kept." |
| 3 | a file changed between staging and swap or became a link; backup cannot be made (D.3, D.5) | `T` and `B` deleted; `P` (the old program) started | the reason and "Holm was not changed." (*proposal*) |
| 4 | the swap rename failed for 10 s (D.6) | `T` and `B` deleted; `P` started | same as row 3 |
| 5 | verify, start or the 5 s watch of the new program (D.7 to D.9) | D.11 | the reason and "The previous version was restored." |
| 6 | putting back fails (D.11) | `B` kept, nothing deleted | the reason and "The previous version is available at: <path of `B`>" |
| 7 | power cut or crash between two steps of D | at the next sign-in either version starts from `P`, because `P` is always whole | nothing; `B` may stay beside the program, never removed by H; `T` and the work folder are removed by H |

The helper writes its log line to `error.log` itself, after the core is gone, with the same restrictions (architecture 9.3),
or leaves `error.txt` for the next start.

Sign-in switch (F): the Run value or the file cannot be written, or the path holds a line break: the switch goes back, F.3
text, the entry as before. Left-overs (H): a file in use is left and tried at the next start.

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| first check | 20 s after the start or after the switch is turned on, not before the permit | UPD-001 |
| period | 2 h | UPD-001 |
| answer about the release | 1,048,576 bytes, 30 s | UPD-021, `formats-update.md` 2.2 |
| redirects | 5, GitHub's hosts, HTTPS, default port | UPD-003, `formats-update.md` 2.3 |
| package | 1 to 268,435,456 bytes; package and signature together 15 minutes, no resume | UPD-021, UPD-006 |
| ZIP | 20 entries; `Holm.exe` 1 to 536,870,912 bytes unpacked; others 16,777,216 | UPD-022 |
| signature asset | 1 to 512 bytes, 30 s | *proposal*: the line is 101 bytes |
| plan | 16 KiB | *proposal* |
| pop-out and notch message | 8 s | UPD-004, UPD-006 |
| helper ready | 30 s | *proposal* |
| wait for the old Holm | 90 s | the same as the old updater; well above the 10 s latest end |
| locked file during swap and restore | retried every 250 ms for 10 s | UPD-007 (250 ms is a *proposal*) |
| watch of the new program | 5 s | UPD-008, the same as the old updater |
| minimum life of a process | 6 s (`first-start.md` P3) | UPD-027 |
| left-overs | once, 60 s after the start; nothing modified in the last 60 s | UPD-035 |
| `<id>` | 32 lower-case hex digits, 128 random bits | `formats-update.md` 2.7 |
| version parts | each at most 65535 in a build; up to 2^31−1 read from a tag | UPD-024, `formats-update.md` 2.1 |

## Windows and Linux

| | Windows | Linux |
| --- | --- | --- |
| check, offer, pop-out, row, page | yes | yes, same rules (also the Windows package and the signature asset must be valid) |
| button and click | download, stage, helper | open the release page |
| helper | yes | not built |
| UPD-033 reasons | yes | never |
| sign-in | Run key value `Holm` | `holm.desktop` in the autostart folder |
| left-overs | beside the program, `<temp>`, private `Updates` | private `Updates` only |
| Store version check (C.11) | yes | not applicable |
| at least 6 s | yes | yes (one rule for both) |

## Tests

Unit tests run in CI on both systems with no network: a test double answers in the place of GitHub through the dialler's test
root (`dialler.md` T7). No test reaches GitHub, the relay or any live service. Test keys only; no real data folder.

| Test | Proves |
| --- | --- |
| U1 | Judge on every vector of `formats-update.md` 5.1 and 5.2 (T1 to T14, R1 to R10), plus: missing, doubled or misnamed `.sig` asset is `Unsigned` (UPD-003, UPD-031) |
| U2 | Judge on Z2 to Z17 of `formats-update.md` 5.3, and on the variants of 5.4 once recorded (UPD-022 to UPD-025) |
| U3 | Signature: a good line with key 1 and key 2 passes; each refusal of E.7 refuses; a good signature with a changed digest, size, tag or name refuses (UPD-031, CRY-033). Vectors made with test keys by the vector job of `crypto.md` |
| U4 | Core with a fake clock: one `Fetch` at 20 s, the next 2 h later; none with the switch off; on again gives one at +20 s; none before the permit; no pop-out after a failed check, and the page says so (UPD-001) |
| U5 | Core: the status texts of T1 for each verdict; 403 and 429 give the limiting text, never "up to date"; the German catalogue has every text (UPD-002) |
| U6 | Core: pop-out once per version per run; refused by `notch-cards` gives a retry after the next check; fullscreen still counts the badge (UPD-004, UPD-005) |
| U7 | Core: dismissal holds within the run, is gone with a new core (restart), ends when an install starts (UPD-005) |
| U8 | Job with the double: one changed byte, a shorter and a longer body, a body over `size` without `Content-Length`: error, download folder gone, program byte-identical (UPD-006) |
| U9 | Core: activity at the click, after the download and after staging give rows 1 and 2 of T3; failure from the pop-out shows in the notch (UPD-006) |
| U10 | Stage: an existing `.winnotch-previous-<id>.exe` stops it and stays byte-identical; read-only folder gives the folder text; a link as program or folder is refused (UPD-007) |
| U11 | Stage and helper `Recheck`: a staged file whose version equals the running one is refused (UPD-009) |
| U12 | Linux core: a click opens `https://github.com/ademerci/Holm/releases/tag/<tag>`; a failing opener shows the address (UPD-010) |
| U13 | Autostart: Windows value is the quoted path; Linux `/opt/100% safe/Holm` gives `Exec="/opt/100%% safe/Holm"`; an entry of 2.10.1 reads on; a write failure puts the switch back (UPD-011, UPD-012) |
| U14 | Label reads `3.0.0 • Grassholm`; without island `3.0.0`; resource reads 3, 0, 0, 0 (UPD-014, UPD-024) |
| U15 | Left-overs: each name of H is removed after 60 s; a foreign `.winnotch-update-x.tmp`, a backup, a link and a fresh file stay; a folder with an unknown file keeps it (UPD-035) |
| U16 | 6 s: started without arguments, with an empty and a made-up 2.10.1 data folder, with *Quit* at 1 s, with another Holm holding the lock: the process lives at least 6 s (UPD-027, UPD-019) |
| U17 | Helper phases as pure functions: every row of T6, including `cancel` in `WaitOld`, a reused process number with another start time, a plan with a path outside its forms |

**Need a real Windows system** (CI runner, `windows-latest`):

| Test | Proves |
| --- | --- |
| W1 | Full update by our own updater, from a build `3.0.0` to `3.0.1`, in a folder with a space, an apostrophe, `&` and `[ ]`, named `My Holm.exe`: the path holds the new file, it runs, no `.winnotch-*` and no download folder left (UPD-007) |
| W2 | The same with a `3.0.1` that ends after 1 s: the old file is back with the same checksum, it runs, the message showed (by a test hook that records instead of showing), no backup or failed copy left (UPD-008) |
| W3 | Power cut simulated by killing the helper after each step of D (and a forced dirty unmount of an exFAT test volume after D.6): `P` always starts and has the old or the new checksum (Purpose) |
| W4 | A scanner double holds `P` for 3 s and for 12 s during D.6: the first swaps, the second ends in T4 row 4 with `P` unchanged |
| U29 | The old helper of 2.10.1 prepares the swap from the real 2.10.1 `Holm.exe` (checksum compared) to the new one in under 15 s (UPD-029) |
| U30 | The unchanged updater code of 2.9.1 and 2.10.1 installs the real package through a fake GitHub (one redirect to `githubusercontent.com` for 2.10.1, none for 2.9.1), into `My Holm.exe` in a folder with a space and an apostrophe, with an empty and a made-up 2.10.1 data folder: new checksum, alive after 5 s, no error file, no `.winnotch-*`, no `Holm-update-*`; old data files byte-identical at 1, 3 and 4.9 s; the seven bad packages are refused or rolled back; the `.sig` asset does not disturb it (UPD-020 to UPD-030, SRV-021). The job is `ci.md`'s |
| U31 | Program check without the updater: AMD64, GUI, not a DLL, version block, `asInvoker`, imports only system libraries, no `vcruntime140.dll` (UPD-023, UPD-025, UPD-026) |

**By hand, before the first Rust release:** one update from a real 2.10.1 and one from a real 1.12.11 on a test computer
(UPD-030); one portable start beside the old Store version (UPD-019).

## Not in this document

- Byte rules of the release and the old updater: `formats-update.md`.
- Building, signing and publishing a release, prereleases, test-build names, picture test, measurements: `ci.md`
  (UPD-016 to UPD-018, UPD-036 to UPD-040).
- What the first seconds may change in data, the backup, the write permit, the 6 s and 10 s timers: `first-start.md`
  (UPD-028, UPD-034, SET-034).
- Proxies, certificates, the GitHub row: `dialler.md` (UPD-032).
- Ed25519 verification, the crate and the two built-in keys: `crypto.md`. This document only names the key numbers.
- Pop-out arbitration: `notch-cards.md`. Notification count: `notifications.md`. The page shell: `hub.md`.
- Pausing sharing: `transfer.md`, by the fact `UpdateInstalling`.
- Memory hand-back, efficiency mode: UPD-015, UPD-041, `platform-windows.md`, only if measured.
- **How the three drafts were merged.** The base is draft c (fewest parts, one Judge, one state, one job). From draft a: every
  failure case (tables T2 to T4), the swap by a complete backup copy followed by one replacing rename, the plan with the
  parent's start time, the busy check after staging, the `RequestEnd` effect, the hand step for key 1. From draft b: the
  state pieces S1 to S7, the old updater's file names with the download in `<temp>/Holm-update-<id>/<id>/`, the helper
  work folder in the private `Updates` folder, tables T5 to T7, the split of decisions (`holm-update`) and actions (`holm`).
- **Why a helper copy and not the old process as swapper** (draft c). Draft c renamed the running program and watched
  the new one from the old process. That leaves a moment with no file at the user's path (between the two renames), so a
  power cut there leaves no program to start at sign-in, and it depends on renaming a running program file on every file
  system a user has, which nobody has measured. The helper copy needs neither: the old process has ended before anything
  is renamed, and the one replacing rename leaves a whole program at every moment. Its costs are one more process, the
  90 s wait, and test W3 and W4. Architecture 3.1 and `first-start.md` P3 already name this helper.
- **Why the backup is a copy and not a rename** (draft b renamed `P` to `B`, then `T` to `P`): the same gap between two
  renames. The copy costs one write of the program's size.
- **Why one signature line** (draft c) and not seven labelled lines (draft a): one line is the smallest format that begins
  with the algorithm's name (architecture 8.7), names the key, and leaves nothing to order or repeat; the five-line signed
  message with its fixed first line keeps the separation from other uses that draft a reached with its prefix.
- **Why the backup left by a power cut is never deleted** (draft a deleted it when its plan proved the swap complete): it
  is rare, it may be the only working copy (UPD-035), and keeping it needs no rule.
- **Why the old updater's names beside the program:** one pattern list for UPD-035, and the names already mean "update
  left-over" to anyone who has met them. Draft a's new `.holm-*` names would need a second list.
