# Design: updates, start at sign-in, version label

This document owns the update check, the offer, the download, the swap of the program on Windows with its way back, the
signature, the cleaning of left-overs, the sign-in switch and the version label. The bytes of a release and what the old
updater accepts are laid down in `formats-update.md`; this document never repeats them and names their sections instead.
Values marked *proposal* are guesses that the planner or the owner confirms.

**Open for the planner**

1. **Key 1 stays outside GitHub.** Architecture 8.7 says only that key 2's private half stays offline. A key the release job
   can read is in the hands of whoever takes over the GitHub account, which is the attack UPD-031 is meant to stop. This
   document keeps **both** private keys outside GitHub: the release job stops after the draft, the maintainer signs the
   draft's digest on their own computer, uploads the signature asset, and the job checks it with the built-in public
   keys (either one) and publishes (part E.7). The owner also makes both key pairs before the first release (S4). This is a
   hand step inside every release (`ci.md`, UPD-017); the owner confirms it.
2. **Algorithm.** Ed25519, as decided in architecture chapter 13 (`crypto.md` picks the crate). The signature line begins
   with the algorithm's name, so a later algorithm can be added with a new key number without changing the format.
3. **A quit in the last instant.** Once the core has asked for the `go` mark (C.9) the update is committed. A *Quit*
   handled in the milliseconds before the answer can still be followed by the swap. UPD-007 asks that a quit while
   preparing keeps the old program; everything before that instant does.
4. **A new name in the download folder.** UPD-007 lets clean-up delete only `<temp>/Holm-update-<id>/<id>/Holm.exe`. This
   document also keeps the download there as `download.zip` and `download.sig` while it runs, and has both names on the
   clean-up list (part H), as UPD-007 does.
5. **The failed copy.** The old helper deletes a failed new program after putting the backup back and keeps it as
   `.winnotch-failed-<id>.exe` only if that deletion fails (`formats-update.md` 2.6). Our own helper never makes a failed
   copy (the backup is renamed over it, step D.9); part H removes a left-over one of the old helper.
6. **New visible texts.** UPD-010, UPD-011, UPD-012, UPD-019 and UPD-031 say "the user is told" but give no words. The texts
   marked *proposal* in this document (the `Unsigned` text of T1 and row 12 of T3) and the *proposal* texts of T4 need entries
   in `docs/open-decisions.md` and, with their translations, a place in the text catalogue (`widgets-and-text.md`).
7. **Where the swap code lives.** Architecture table 2 gives `holm-update` "swap with rollback" but forbids it input and
   output. Here every decision (is this release for us, is the package genuine, is the plan safe, the helper's phases) is a
   pure function in `holm-update`; the program crate `holm` carries out the file and process work they order. If the planner
   reads "swap" as the code that renames files, that code moves and `crates.md` changes.
8. **UPD-027 and UPD-019 overlap with `first-start.md`** (P3, SET-007, OVL-042). `first-start.md` owns the "at least 6 s"
   timer; this document only lists which paths must obey it and exempts the helper mode (part "At least 6 s").
9. **Linux and the signature.** UPD-031 allows "offered for checking by hand" on Linux. Nothing is built for it: Linux Holm
    only opens the release page (UPD-010); the signature asset stays on the release for anyone who wants it.

## Purpose

The user learns within 2 hours, and at once on a click, that a newer Holm exists, and can install it with one click on
Windows or open its download page on Linux. An update never leaves the user without a working program: at every moment,
also after a power cut, the program's path holds a whole program, old or new, and anything the helper sees go wrong before
the new version has run for 5 s puts the old one back (after a power cut, whichever whole program is at the path stays). A
new version that fails only later, or that stays alive although it is broken (a panic or a missing window, both of which
keep the process for 6 s, UPD-027), is not put back, as with the old updater. An installed old Holm (1.5.1 to 2.10.1) can install the new Holm, and the new
Holm installs only releases signed by the maintainers.

## Features

Five parts cover every feature. Every section below refers to them by these names.

| Part | Where | Does |
| --- | --- | --- |
| **Judge** | crate `holm-update`; opens no file or socket, reads and writes only through readers, writers and bytes handed to it | turns GitHub's answer into *no update*, *limited*, *error* or an *offer*; checks a downloaded package, the program inside and the signature; checks the plan; decides each helper phase |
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
| UPD-011 | *Steps* F (Windows Run entry; the switch itself is `hub.md` S5) |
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
| `phase` | `Idle`, `Checking { op, manual }`, `Downloading { op, offer, percent }`, `Staging { op, offer, package }`, `HandingOver { op, plan, committing }`, `Closing` | what runs now; exactly one. A self-test needs no phase of its own: its permit is `Never` (`first-start.md` P2), so nothing is checked, installed or cleaned |
| `last` | `Never`, `Ok`, `Limited`, `Failed`, `Unsigned` | result of the last finished check; drives the status line |
| `last_install` | `None` or `Failed(row of T3)` | the last refusal or failure of an install or of opening the page. Cleared by the next `UpdateClicked` and by the next finished check |
| `offer` | `Option<Offer>` | the newest release that passed every check of A.6. Stays after a later failed check (UPD-001) |
| `popped` | `Option<Version>` | the version whose pop-out was asked for and not refused in this run |
| `dismissed` | `Option<Version>` | the version whose row the user dismissed in this run |
| `next_check` | `Option<Mono>` | due time of the next automatic check; `None` while the switch is off |
| `self_update` | `Can` or `Cannot(reason)` | taken from `Started` (A.7); on Linux always `Can` in the meaning "opens the page" |
| `opening` | `Option<(op, address)>` | the release page being opened (C.10, A.7) |
| `clean_due` | `bool` | clean-up is due but `phase` was not `Idle` (H) |
| `check_due` | `bool` | an automatic check came due before the write permit was `Open` (A.1) |

The types `Offer`, `CheckVerdict`, `CheckError`, `InstallError`, `VerifiedPackage` and `Plan` are defined in `holm-update`,
and only its parsers and checks construct them (architecture 8.5); the core uses them, so `holm-core` depends on
`holm-update` (`crates.md` E1). "Its checks" include one constructor, `Plan::new`, which the `Stage` job calls and which
refuses any path not of the form of S3. `CheckError` is `Network`, `Redirect`, `Status`, `Answer` or `Release`: rows 1,
2, 4, 5 and 6 of table T2. `Offer` holds: version, tag text, package name, size, SHA-256, package address, signature
asset size and address, release page address. Nothing else from GitHub's answer is kept; the release notes are dropped while
reading. `VerifiedPackage` holds: `<id>`, the path of the checked `Holm.exe` in `<temp>`, its size, SHA-256 and version
(architecture 8.5 lists what is checked to build it, not its members).

`InstallError` has these variants, each with its row of table T3: `Network` and `DownloadFolder` (3), `Digest` and
`Package(rule)` (4), `Signature` (5), `NotNewer` (6), `ProgramFolder` (7), `Disk` (8: every other file failure, also a
write error while downloading), `Helper` (9).

**S3. On disk, owned here, only while an update runs.** `<temp>` is the user's temporary folder, `%TEMP%` as
`std::env::temp_dir` gives it (Windows only here). `<id>` is 32 lower-case hex digits from the system's random source,
new for every update. `<prog>` is the folder of the running program. The names beside the program and in `<temp>` are the
old updater's (`formats-update.md` 2.7), on purpose: one clean-up rule covers both, and a person who finds one knows what it is.
The work folder is the private temporary folder of purpose `Updates` (`formats-files.md` 10.4).

| File | Made in | Removed in | Holds |
| --- | --- | --- | --- |
| `<temp>/Holm-update-<id>/<id>/download.sig` | C.3 | C.4, or on any failure | the signature asset |
| `<temp>/Holm-update-<id>/<id>/download.zip` | C.4 | C.4, or on any failure | the package as downloaded |
| `<temp>/Holm-update-<id>/<id>/Holm.exe` | C.4 | C.8, or on any failure; then the two folders | the program unpacked from the package and checked |
| `<prog>/.winnotch-write-<id>` | C.6 | C.6, at once | write probe, empty |
| `<prog>/.winnotch-update-<id>.tmp` | C.6 | D.6 (renamed onto the program), or on any failure | the checked new program |
| `<prog>/.winnotch-previous-<id>.exe` | D.5 | D.10 after a good start; kept when D.11 cannot put it back, or after a power cut | a complete copy of the old program |
| `Updates/<id>/helper.exe` | C.8 | H, at a later start | a byte copy of the running program, which acts as helper |
| `Updates/<id>/plan.json` | C.8 | H | the plan of S5 |
| `Updates/<id>/ready`, `go` | D.1; C.9 | H | empty marks: the helper is ready; the old Holm ends in order to be replaced |
| `Updates/<id>/error.txt` | D (any failure) | H | line 1 the row of T4 as a digit, line 2 the message shown or that would have been shown |

The same `<id>` stands in both places of a path of one update of ours. The old updater uses two different ones (H).

**S4. Built into the program:** the running version, the island name, the repository `ademerci/Holm`, whether this is a release
build (`HOLM_BUILD`, `ci.md` B1; prereleases are release builds), and two Ed25519 public keys with the key numbers `1` and `2`,
each a constant of 32 bytes in `holm-update`. Both are accepted at any time; there is no switch between them. The owner makes
the two pairs once, on their own computer, before the first release (E.7); a release build fails while either constant is
all zero.

**S5. The plan** (`plan.json`), written by the running Holm and read only by a helper made from the same program file, so
its form is private to one version and not a contract. Default encoder, at most 16 KiB. Members: `Id`, `Program` (full
path), `Staged` (the `.tmp` path), `Backup` (the `.winnotch-previous-<id>.exe` path), `OldSha256` (the
running program), `NewSha256`, `Version` (the four numbers of the offer's tag, A.6), `ParentPid`, `ParentStart` (the process creation time as the system reports it, the 64-bit `FILETIME` unchanged), and the texts of table T4 (rows 2 to 6) already in the user's language.

**S6. The helper's phase**, in the helper process only, lost when it ends: `Plan`, `WaitOld`, `Recheck`, `Backup`, `Swap`,
`Verify`, `Launch`, `Watch`, `Done`, `Restore`, `Report`. Table T6.

**S7. Autostart:** the system entry is the only truth (`formats-files.md` 11.3). Nothing is kept in `settings.json`, nothing
is synced. The switch, its draft, its *Apply* and its messages belong to `hub.md` (S5); the Update area keeps nothing of it.

## Inputs and outputs

All messages are variants of the area `Update` in the four top types of `events-and-effects.md`. Names are *proposal*
where that document has not named them yet. The sign-in switch uses the messages of `hub.md`, none of its own.

**Events into the core**

| Event | From | Carries |
| --- | --- | --- |
| `System(Timer(Update(Check)))` | main loop | due time reached |
| `System(Timer(Update(Cleanup)))` | main loop | 60 s after the start (H) |
| `System(Ending { reason })` | program | quit, restart, session end, a lost lock, or the answer to `RequestEnd` |
| `Data(PermitChanged(..))` | `storage.md` | whether data may be written; checks and clean-up wait for `Open` |
| fact `SettingsChanged(names, origin)` | `hub.md`, `account-sync.md` | `CheckForUpdatesAutomatically` changed, by the user or by sync; the sender has saved it (A.2) |
| `Update(Fetched { op, verdict })` | update job | `NoUpdate`, `Limited`, `Error(CheckError)`, `Unsigned`, `Offer(Offer)` |
| `Update(Progress { op, percent })` | update job | 0 to 100, at most one per whole percent |
| `Update(Downloaded { op, result })` | update job | `Ok(VerifiedPackage)` or `Err(InstallError)` |
| `Update(Staged { op, result })` | update job | `Ok(Plan)` or `Err(InstallError)` |
| `Update(HelperReady { op, result })` | update job | `Ok` when `ready` appeared, else `Err(InstallError::Helper)` |
| `Update(Committed { op, ok })` | update job | was the `go` mark written (C.9) |
| `Opened(op)`, `OpenFailed(op)` | platform `Shell` (`platform-windows.md`) | Linux and UPD-033 link: the browser started, or not |
| `Update(Cleaned { op, failed_rows })` | update job | the T4 rows found in left `error.txt` files (H) |
| `Ui(Update(CheckClicked))`, `Ui(Update(UpdateClicked))`, `Ui(Update(RowClicked))`, `Ui(Update(RowDismissed))`, `Ui(Update(LinkClicked))` | UI | a click on the *update offer* pop-out and on the page button is `UpdateClicked`, a click on the row `RowClicked` |
| fact `PopoutRefused(kind, verdict)` | `notch-cards.md` | a pop-out asked for was not shown; `verdict` is not read here |

**Effects and facts out of the core**

| Message | Target | Meaning |
| --- | --- | --- |
| `Fetch { op }` | `Job` | ask GitHub for the latest release (A.6) |
| `Download { op, offer }` | `Job` | signature, package, unpack into `<temp>`, every check (C.3, C.4) |
| `Stage { op, package }` | `Job` | put `Holm.exe` beside the program, check it, write the plan (C.6 to C.8) |
| `StartHelper { op, plan }` | `Job` | start the copy made in C.8 and wait for `ready` (C.9) |
| `Platform::Open(op, url)` | `Shell` | Linux, and the link of UPD-033; answered `Opened(op)` or `OpenFailed(op)`, which go to the area that took `op`, here `Update` |
| `Commit { op, id }` | `Job` | create the empty file `Updates/<id>/go`; answered `Committed`. `op` is a new number, which `HandingOver` then holds |
| `Clean { op }` | `Job` | H; answered `Cleaned` |
| `Discard { id }` | `Job` | delete the files of a finished step of attempt `<id>`: the `.tmp` beside the program, the three files and two folders in `<temp>`, the files of `Updates/<id>/` except `error.txt` (H reads it first). Never a backup |
| `Cancel(op)` | `Job` | stop a running operation; the job deletes what it made; for `StartHelper`, while `ready` is awaited, it ends the helper it started |
| fact `Popout(Request { kind, look, length: 8 s })` | `notch-cards.md` | kind *update offer* (B.1) or *update note* (a refusal or failure, C) |
| fact `UpdateInstalling(bool)` | core fact table | `transfer.md` and `streams-and-calls.md` pause sharing and refuse new activity while `true`; also heard by `notifications.md` (the progress ring of the closed notch shows the update first, NTF-003) and `tools-outside.md` |
| fact `CloseNotch { stay_closed: false }` | `notch-cards.md` | a click on the row (B.2) |
| fact `SourceChanged(update_available)` | `notch-cards.md`, `notifications.md` | `offer` set and not dismissed |
| view update `UpdateView` | `Ui` | below |
| `RequestEnd(EndReason::Update)` | program | end as on *Quit* (`events-and-effects.md`) |
| `Log::Diag("update", "check", 200 + row)` | `Log` | one line in `diag.log` per failed check that has a code in T2 |
| `Log::Error("update", code, cause)` | `Log` | one line in `error.log` per row of T3 that has a code (cause `update.install-<row>`) and per row of T4 read from `error.txt` (no code, cause `update.helper-<row>`); never a path, a text from GitHub or release notes (architecture 9.3) |

`UpdateView` holds what the page, the row and the badge draw: the label of G, the status line (T1), the check button (text,
enabled), the update button (absent, or text, enabled, tooltip), the reason with its link (absent or both), the row (absent, or text, second line, clickable, percent for the ring; the second line is B.2's) and the auto-check switch. `view-models.md` owns its shape.

**Activity.** The area keeps the last value of each fact below from the start of the run; "an activity is running" is yes if
any row holds. Media, timers and tools do not count.

| Fact | Sender | Holds while | Covers |
| --- | --- | --- | --- |
| `Busy(true)` | `transfer.md` | until `Busy(false)` | a transfer |
| `TaskCardBusy(true)` | `notch-cards.md` | the card slot is taken | every task card, a finished one that still shows included (as 2.10.1); incoming and outgoing offers |
| `CallsRunning(true)` | `streams-and-calls.md` | until `CallsRunning(false)` | a live stream, also without a viewer card; a waiting stream invitation of this side; a call from its first ring, also a running one; with *Share activity* off too |
| `ShareView(true)` (new) | `notch-cards.md` | `sharing` or send-target picking (its view rank R2) | the share view |
| `PhoneLink(Some)` | `transfer.md` | until `PhoneLink(None)` | a phone page |

## Steps

### A. Checking

1. **Timers.** At `Started`, if the switch is on, `next_check = start + 20 s`. When a check ends
   (any verdict, or the death of its worker), `next_check = now + 2 h` if the switch is on, else `None`. If `Started` says that `settings.json` could not be loaded, the switch has its default, on, like every setting then (`storage.md` S3). The scheduler entry is `Update(Check)` with the
   tolerance of `events-and-effects.md` (a tenth of the period, at most 5 s). No check, automatic or manual, runs before the
   write permit is `Open` (`first-start.md` P2): a `Timer(Check)` that comes before sets `check_due`, and
   `PermitChanged(Open)` then clears it and starts the check, if the switch is still on. While the permit is not `Open` both page buttons are disabled. A run whose permit stays `Never` therefore never checks: nothing of such a run is sent (open-decisions SET-007 (a)), `first-start.md` P1 has already told the user why, and the *Updates* page adds no text. A later `Open` (the late claim of P1) enables both.
2. **Switch.** Turning it off sets `next_check = None` and cancels nothing that runs; the answer of a running check is still
   used. Turning it on sets `next_check = now + 20 s`. The area learns both from `SettingsChanged`, so a change that arrives
   from the account acts the same way; it never writes the setting. The check box on the page sends no `Update` intent: it
   is the hub's (`hub.md` S6.8), sends `Hub::Apply` with this one row at once, and the hub saves it and raises the fact.
3. **Sleep.** `Mono` counts sleep on both systems (`events-and-effects.md`), so a check that came due during sleep fires at
   the first wake-up and once. Nothing else is done, and `Resumed` is not read. A check that finds no network yet is an
   ordinary failed check (T2 row 1).
4. **Who may start a check.** A check starts only in `Idle`. A due timer in another phase is moved to `now + 2 h`. The
   request carries the headers of `formats-update.md` 2.2 and nothing else: no user id, no sign-in, no installed version.
5. **Manual check.** `CheckClicked` in `Idle` starts a check with `manual = true`, also with the switch off. While any check
   runs, the button reads "Checking…" and the status "Checking GitHub for a new release…". In any phase but `Idle` the button
   is disabled (B.3).
6. **The job.** `Fetch`, like every `Job` effect here, runs on a job thread of `events-and-effects.md` and goes through `dial` of `dialler.md`: service `UpdateCheck` for `api.github.com`, `UpdateDownload` for `github.com` and `githubusercontent.com` hosts, chosen again for each redirect target (system proxy, certificate check, the
   redirect rule of `formats-update.md` 2.3: at most 5, each to a GitHub host, HTTPS, default port; 1,048,576 bytes; 30 s
   for the whole exchange, redirects included).
   The Judge reads status and body in exactly the order of `formats-update.md` 4 *Check*, steps 1 to 11, against the running
   version, and adds one check after step 10: exactly one asset named `Holm-<v>-win-x64.zip.sig` with state `uploaded`,
   size 1 to 512, and address `https://github.com/ademerci/Holm/releases/download/<tag>/Holm-<v>-win-x64.zip.sig`;
   otherwise `Unsigned`. Here and below `<tag>` is `tag_name` byte for byte and `<v>` is `<tag>` without a leading `v`; the
   file version a package must have is the four numbers of the parsed tag (three parts completed with `.0`). The same rules hold on Linux, so both systems offer exactly the same releases and nobody is offered
   an update that can never install.
7. **Can this copy update itself?** Decided once, by the program before it creates the core, and handed in with the
   running version and the island (G) as the field `update: { version, island, self_update }` of the event `Started`, so no
   click can come before the core knows it. Windows: if the process does not run as x64 natively, reason
   "Automatic updates are available for the Windows x64 version."; else if this is not a release build or the program
   file name does not end in `.exe` (any case), reason "Run the published Holm executable to install updates
   automatically."; else if the program file or its folder is a link, reason "Holm cannot update this folder. Move the app
   to a folder you can write to, then try again."; else `Can`. Linux: always the page (C.10). With a reason, the offer is
   still found and shown, but the page's update button is disabled, the reason is its tooltip and the line under the status,
   with the link "release page" that opens `https://github.com/ademerci/Holm/releases/tag/<tag>`. The pop-out and the row
   stay clickable and show the reason (C.1).
8. **Verdict.**
   - `Offer`: `offer` is replaced; `last = Ok`. Then B.1.
   - `NoUpdate`: `offer = None`; `last = Ok`.
   - `Limited`: `last = Limited`; `offer` stays.
   - `Unsigned`: `last = Unsigned`; `offer` stays.
   - `Error`: `last = Failed`; `offer` stays. Never a pop-out, also not for a manual check: the page says it.

   Every verdict also clears `last_install`.

### B. Showing the offer

1. **Pop-out.** After a check whose verdict is `Offer`, if `popped` is not this version and `phase = Idle` (`dismissed` is
   not asked: a version whose pop-out was refused and whose row was then dismissed may still pop out, as 2.10.1), the core sets
   `popped` to it and asks `notch-cards.md` with the fact `Popout(Request)` for the 8 s update message ("Holm x.y.z is
   available", second line "Click to update and restart Holm" on Windows, "Click to get it" on Linux, logo the blue round
   download icon of B.2). `notch-cards.md` shows
   it only if the notch is visible, not under the pointer, not busy, not sharing, not showing a card or another pop-out;
   quiet hours and *Mute pop-outs* do not stop it. Otherwise it answers `PopoutRefused` and the core clears `popped`, so the
   next check with the verdict `Offer` asks again. A check that fails never asks, also with a kept offer. The *busy* of
   UPD-004 is `Busy(true)`. A click on the message sends `UpdateClicked` and is also an ordinary
   click on the closed notch, which opens it (`notch-cards.md` step 3.4); once another message has taken the pop-out, a click
   on it is that message's. A click on the *update note* starts nothing for the update (it opens the notch like a click on any
   message).
2. **Row and badge.** While `offer` is set and `dismissed` is not its version, the offer counts as one notification
   (`notifications.md`, also with `ClosedNotchMessages` off): the blue round download icon in the closed notch and beside
   the music, and the row "Holm x.y.z is available" in the open notch. On `RowClicked` the core first sends `CloseNotch`,
   then does what `UpdateClicked` does; in that order, so that a refusal's note is not dropped by the open notch. Dismissing sets `dismissed`; the *Updates* page still offers it; an install that starts
   clears it. The row's second line is, first match: in `Downloading`, `Staging`, `HandingOver` and `Closing` the status
   line of table T1; while `last_install` is set, the text of that row of table T3 (so a refusal or failure can be read in
   the open notch, also after a click on the pop-out, which opens it over the *update note*); else "Click to update and
   restart Holm" (Windows) or "Click to get it" (Linux). The row's tooltip is "Update and restart Holm". In
   `Downloading`, `Staging`, `HandingOver` and `Closing` the row cannot be clicked, the icon gets the green ring (the percent in `Downloading`, 100 in the two others), and the badge shows also in the instrument layout. The percent comes from `UpdateView`; that an
   install runs, from `UpdateInstalling`.
3. **The page.** *Settings › Updates* shows "Holm x.y.z" (running version), the switch with the tooltip "Checks at startup
   and every two hours. You choose when to install.", the status line of table T1, the button "Check for updates", and,
   while `offer` is set, the second button "Update to x.y.z and restart" (Windows) or "Get x.y.z" (Linux, tooltip "Opens
   the release page to download it."). While `Downloading`, `Staging`, `HandingOver` or `Closing` the second button reads
   "Updating…". On both systems both buttons are disabled unless `phase = Idle` and the permit is `Open` (UPD-002); on Linux
   the reasons of A.7 never disable "Get x.y.z". Every text is in the user's language.

Table T1, status line:

| State (the first row that matches) | Text |
| --- | --- |
| `Checking` | "Checking GitHub for a new release…" |
| `Downloading` | "Downloading update… N%" |
| `Staging`, `HandingOver`, `Closing` | "Preparing to restart…" |
| `Idle`, `last_install` set | the text of that row of table T3 |
| `Idle`, `last = Limited` | "GitHub is limiting update checks. Try again later." |
| `Idle`, `last = Unsigned` | "This update isn't signed by the Holm team, so it can't be installed." (*proposal*) |
| `Idle`, `last = Failed` | "Couldn't check for updates. Please try again." |
| `Idle`, `offer` set | "Version x.y.z is ready to download" (after a failed check the update button stays beside the failure text) |
| `Idle`, `last = Ok`, no offer | "You're up to date · x.y.z" |
| `Idle`, `last = Never` | empty (*proposal*: as 2.10.1 before the first check) |

### C. Installing

**Telling a refusal or failure** (UPD-006, UPD-033): wherever C says *tell row n*, the core sets `last_install = Failed(n)`
(the page shows the text) and asks `notch-cards.md` for the 8 s *update note*, wherever the click came from: the download
symbol (U+E896) and that text as its only line, no title above it (as 2.10.1). If the notch cannot show it, it is dropped; the page keeps it. A task card or the share view that is showing stays in
front of the note, which may then run out unseen (as 2.10.1); this is the usual case for rows 1 and 2. An open notch drops
the note or covers it (a click on the pop-out opens it, `notch-cards.md` step 3.4); the row then says it (B.2).

1. **Click.** `UpdateClicked` with an `offer` and the permit `Open`: on Linux go to C.10. On Windows it acts only in `Idle`:
   in every other phase, also `Checking`, it is ignored and nothing is told, as 2.10.1. In `Idle`, with `Cannot(reason)`:
   tell row 11; stop. If an activity runs: tell row 1; stop. Otherwise `dismissed = None`,
   `last_install = None`, fact `UpdateInstalling(true)`, `phase = Downloading`, effect `Download`.
2. **Version again.** The job compares the offer with the running version once more (strictly higher, `formats-update.md`
   2.1); else `Err(NotNewer)`. GitHub is not asked again. The old updater's second check of the kept tag, size, digest and
   address is met by the type: an `Offer` exists only as the Judge made it (S2).
3. **Signature first.** The job draws `<id>` (the random source is a parameter of the job, so that tests can fix it), creates `<temp>/Holm-update-<id>/<id>/` (private, no link at any level) and
   downloads the signature asset to `download.sig` (at most 512 bytes, 30 s, same redirect rule, `User-Agent` of
   `formats-update.md` 2.2). The Judge checks it (E.7) against the tag, the package name, the size and the digest of the
   offer; the signature asset's own size in GitHub's answer is bounded by A.6 and not compared with the bytes received. A network error, a time-out or a status outside 200 to 299 while fetching it is `Err(Network)` (T3 row 3). A file that
   arrives but is too long, malformed or does not verify is `Err(Signature)` (row 5). Either way the package is not downloaded.
4. **Package.** The same job downloads, with the same `User-Agent` and no other header, into `download.zip`, created new (never opened if it exists), and applies the checks
   of `formats-update.md` 4 *Download and unpack*, steps 1 to 9, in that order: `Content-Length` if present equals the size,
   more bytes than the size end the download at once, fewer at the end are an error, SHA-256 over exactly the bytes received
   (computed with `holm-crypto` by the job itself; `holm-net` only moves bytes), archive rules, `Holm.exe` unpacked into the
   same folder (created new, within the size limits), program header, file version, product name. A progress event at each
   new whole percent of `size`. Both downloads together have 15 minutes, timed by the job, with no resume and no automatic
   retry. Both downloads send `User-Agent:
   Holm-Updater/1.0` only. The reader refuses compression methods other than 0 and 8, any encrypted entry and a wrong CRC of
   `Holm.exe`; it refuses a program with more than one version resource (`formats-update.md` 2.5, 4). On success it deletes `download.zip` and `download.sig` and answers `VerifiedPackage`; on any failure it deletes
   what it made and answers `Err`.
5. **Activity again.** At `Downloaded(Ok)` the core asks again; if an activity started meanwhile: tell row 2, `Discard { id }`,
   `phase = Idle`, fact `UpdateInstalling(false)`.
6. **Stage.** Otherwise `phase = Staging`, effect `Stage`. The program path is the running process's own path. Refuse if the
   program or its folder is a link (any reparse point, as `symlink_metadata` and the file attributes show it; folders further
   up are not looked at, as 2.10.1). Refuse, before anything is written beside the program, if the checked `Holm.exe` is the
   running program (same path or same file id): `Err(Disk)`. Refuse if any of
   `.winnotch-write-<id>`, `.winnotch-update-<id>.tmp`, `.winnotch-previous-<id>.exe`, `.winnotch-failed-<id>.exe` exists;
   then nothing is overwritten or deleted and a new `<id>` is **not** tried: the user tries again. Probe the folder: create
   `.winnotch-write-<id>` with "create new" and delete it; access denied means the folder is not writable (T3 row 7). Copy the
   checked `Holm.exe` from `<temp>` into `.winnotch-update-<id>.tmp`, created new, flush it to the disk, close it.
   Administrator rights are never asked for.
7. **Check the copy.** Read the staged file again: SHA-256 and size equal to the `VerifiedPackage`, the PE rules of
   `formats-update.md` 2.5 (machine, not a DLL, GUI subsystem, `VS_FIXEDFILEINFO` equal to the version of the offer,
   `ProductName` exactly `Holm` and a non-empty `FileVersion` in the same block), version strictly higher than the running
   one. A copy whose SHA-256 or size differs is `Err(Disk)` (T3 row 8); a failed header, version-resource or name check is `Err(Package)` (row 4); a version that is not higher is `Err(NotNewer)` (row 6). `holm-update` reads the program header and the version resource with its own parser (no crate, no system call, so its tests run on both systems). It reads
   `VS_FIXEDFILEINFO` and only the string block `040904B0`, which every release of ours has (E.5); this is stricter than the
   old updater's search (`formats-update.md` 2.5), on purpose.
8. **Plan.** Create `Updates/<id>/`, copy the running program to `Updates/<id>/helper.exe` and compare its SHA-256 with the
   running program's. Write `plan.json` (S5). Delete the `Holm.exe` in `<temp>` and its two folders. Answer `Staged(Ok(plan))`.
   On any failure in C.6 to C.8 delete exactly the names this `<id>` made.
9. **Hand-over.** At `Staged(Ok)`: check the activity again (if one runs: tell row 2, `Discard { id }`, `Idle`, fact
   `UpdateInstalling(false)`). Else `phase = HandingOver`, effect `StartHelper`: the job starts `helper.exe --update-helper
   <plan>` without a console and not through the shell, and waits at most 30 s for `ready`. No `ready` in time, or the helper
   ended: it ends the helper process it started and answers `HelperReady(Err)`; tell row 9, `Discard { id }`, Holm keeps
   running and nothing was replaced. On `HelperReady(Ok)`: `committing = true`, effect `Commit`, which creates `go`. On
   `Committed(ok)`: `phase = Closing`, effect `RequestEnd(Update)`; if it failed: tell row 9, `Discard { id }`, `Idle`. The
   helper replaces nothing without `go`, so a Holm that ends for any other reason stays as it is. The ending is that of
   *Quit* (architecture 3.7, `first-start.md` P3): the disk thread finishes its queue, sockets close, the lock is released
   when the process ends; the 10 s latest end of UPD-034 holds. Until the process has ended, the installed program is
   untouched.
10. **Linux.** `UpdateClicked` in any phase but `Closing` (the page button is enabled only in `Idle`; the row and the
    pop-out also work during a check): `Platform::Open` with
    `https://github.com/ademerci/Holm/releases/tag/<tag>`; `phase` stays. If it fails: tell row 12, "Couldn't open the
    browser. The release is at <address>" (*proposal*). Nothing is downloaded or replaced. The link of A.7 behaves the same way.
11. **Store version running** (Windows, UPD-019). The check, its moment, its message and the end of the process are
    `first-start.md` P1 (steps 3 and 6) and `platform-windows.md`; nothing of the Update area runs in that process.

During `Downloading` or `Staging`, `Ending` (the user quits) sends `Cancel(op)`; the job deletes what this `<id>` made, and
Holm ends normally with the old program; if the process exits before the job is done, H removes the rest later. During
`HandingOver`, `Ending` sends `Cancel(op)` for the step that runs and nothing else. While `ready` is awaited, the job ends
the helper it started, and H removes what is left. While `go` is being written nothing is undone (a session that ends now also ends the helper; whichever whole program is at the path stays, D.9): with no `go` mark the ready
helper deletes `T` after Holm has ended and touches nothing; with one it swaps (open point 3). After a failure in
C.2 to C.9: tell the row of T3, `phase = Idle`, fact `UpdateInstalling(false)`, so sharing starts again. No automatic retry.

### D. The helper (Windows)

`helper.exe --update-helper <plan>`. In this mode the program opens no notch or window, takes no lock, reads and writes no
data file (no log either) and has no core: it runs the phases of S6 with `holm-update` deciding and the program crate `holm`
acting, and ends. The Windows-only file and process calls (here and in C) are in a module of `holm` built only for Windows:
the standard library where it can, else the `windows` crate (`crates.md` O1): process handle, start time and wait, the
replacing rename with write-through, free space, file id, native-x64 test, message box.
`P` is `Program`, `T` `Staged`, `B` `Backup`. Each step names the row of table T4 it ends in.

1. **Plan.** Read and check `plan.json`: size, every path of the exact form of S3 with the plan's `Id`, `T` and `B` in the
   folder of `P`, the work folder is the helper's own folder. Then open the old Holm's process by `ParentPid` and read its
   start time. A failed check, a process that cannot be opened (also: none with that number) or whose start time cannot be read, or one whose start time is not `ParentStart` (the number belongs to another program, UPD-007), is T4 row 1: nothing
   touched, no message box (the old Holm still runs and tells T3 row 9). Else create `ready`.
2. **WaitOld.** The handle opened in D.1 stays open, so the number cannot pass to another process. Wait on it at most 90 s.
   After the wait look for `go`. Absent: end without a message, delete `T`, touch nothing else (also when the 90 s ran
   out). Present and not ended in time: T4 row 2. The update is then given up (UPD-007): a Holm that ends later starts
   again at the user's click or the next sign-in.
3. **Recheck.** `P`, `T` and their folder are not links; SHA-256 of `P` equals `OldSha256`; SHA-256 of `T` equals `NewSha256`;
   numeric file version of `T` equals `Version`, and `Version` is strictly higher than the helper's own (it is a copy of
   the old program); `B` does not exist. Else T4 row 3.
4. **Room.** The volume of `P` has free space for `B` (the size of `P` plus 1 MiB, *proposal*). Else T4 row 3 (disk full).
5. **Backup.** Copy `P` to `B` with "create new", flush it to the disk, compare its SHA-256 with `OldSha256`. Else T4 row 3.
   The helper deletes `B` here or later only if this run created it: a file that "create new" found is left as it is.
   `P` is not changed by this step.
6. **Swap.** Rename `T` onto `P`, replacing it, in one rename on the same volume with write-through (`MoveFileExW` with
   replace and write-through). A sharing violation or access denied (a scanner holds a file, or the user has started Holm
   again) is retried every 250 ms for 10 s; any other error is not retried. The rename never succeeded: `P` is still the old program; T4 row 4.
7. **Verify.** SHA-256 of `P` equals `NewSha256`. Else D.11.
8. **Launch.** Start `P` (the user's own file name is kept) without arguments, working folder = its folder, not through the
   shell. A program that cannot be started counts as ended: D.11.
9. **Watch.** Watch exactly that process for 5 s. If it ends within 5 s, for any reason and with any exit code: D.11. This includes an end because the Windows session ends in these 5 s: the old version comes back and the offer returns at a later check.
10. **Done.** Still running after 5 s: delete `B` (a delete that fails is retried as in D.6; then `B` stays); end. The work folder stays for H, because a
    running program cannot delete itself; 60 s after its start the new Holm removes it, so UPD-007 leaves no file of the
    update (at a later start if the permit is not `Open` or an install runs then). The new Holm treats this run as the first start of a new version (`Holm3` names
    another version, architecture 4.4) and keeps its first process alive 6 s.
11. **Restore** (UPD-008). Rename `B` onto `P`, replacing the new program (retries as in D.6), compare `P` with `OldSha256`, write `error.txt` for row 5, start `P` as in D.8, then show the box of row 5. No failed copy is made or kept. If the rename never succeeds, `B` still exists: T4
    row 6, and nothing is started. If the rename succeeded, `B` is gone: if the compare then fails, `P` is not started; row 5 then goes without "The previous version was restored.". A failed start changes neither file nor message.
12. **Report.** In every failing row: write `error.txt` (S3) first, then start the old program if the row starts one, then
    show a system message box titled "Holm update" (rows 1 and 2: no box). `error.txt` is so older than 60 s when the started Holm
    cleans up (H). If the rename of D.11 failed, the message ends with " The previous version is available at: <path of B>"
    and `B` is not deleted (T4 row 6).

Before the old program is started again (rows 3 and 4), `P` must be a regular file, no link, with SHA-256 `OldSha256`;
otherwise nothing is started and the message says only what failed.

Every replacement is one rename and the backup is complete on the disk before it, so the user's path always holds a whole
program, old or new, also after a power cut between any two steps. The helper never renames a running program, so the
design needs no measurement of that.

### At least 6 s alive (UPD-027)

`first-start.md` P3 owns the timer: every run keeps its first process alive until 6,000 ms of `Mono` have passed since its
start; the window and the notch may go earlier. Exceptions: the system ends the session (sign-out, shut-down), the self-test
(OVL-046), and the helper mode of part D, which the old updater never starts and which on success runs longer than 5 s
anyway. The rule holds for: *Quit* in the first seconds, a second start that only wakes the running Holm, the Store case of
C.11, a restart for a design change (`--restart`), a panic on the main thread (architecture 9.4), and a failed load of data.
No path of the program starts another process and ends before the 6 s instead, except the update helper of part D; a restart
starts the new process only just before the old one ends (`first-start.md` P3, step 3).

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
   `Holm update` / `<tag>` / `Holm-<v>-win-x64.zip` / `<size in decimal, no leading zeros>` / `<SHA-256 in lower-case hex>`
   (A.6; a release of ours always has `<tag>` = `vX.Y.Z`).
   The first line keeps an update key from signing anything else by mistake. The Judge refuses: another first word (also
   `Ed25519`), another key number, other white space or a second line, anything but exactly 88 characters that the strict
   reading of `formats-basics.md` 6.3 turns into 64 bytes, and a signature that `holm-crypto` does not verify with the named
   key. The maintainer signs with key 1, held outside GitHub (open point 1); key 2's private half is kept offline and used
   only if key 1 is lost. Old Holm ignores this asset (`formats-update.md` 2.1, "Other files").

   **Keys and signing** use the OpenSSL command line, version 3, on the maintainer's computer; Holm has no signing code.
   Once per key: `openssl genpkey -algorithm ed25519 -aes-256-cbc -out key1.pem`; the built-in constant is the last 32 bytes
   of `openssl pkey -in key1.pem -pubout -outform DER`. Per release: the five lines go into `message.txt` (LF, no BOM), then
   `openssl pkeyutl -sign -rawin -inkey key1.pem -in message.txt -out sig.bin` and `openssl base64 -A -in sig.bin` give the
   signature of the line.
8. The Linux archive and the separate `Holm.exe` as `formats-update.md` 2.8 and UPD-017 (`ci.md`).

### F. Start at sign-in (UPD-011, UPD-012)

The switch on the *General* page, its draft, *Apply*, the failure text "Holm could not change the start at sign-in.", the
reading when a window opens and the self-test rule are `hub.md` S5. This document lays down the entry:

1. *On* means that the system entry names this very program (`formats-files.md` 11.3; Windows: the value contains the full
   path, case ignored; Linux: the file contains `Exec=<command>` and LF), and on Windows that Windows' own switch for the entry is not off (`formats-files.md` 11.3). A moved program reads *off*. An entry written by
   2.10.1 for the same path reads *on*.
2. Windows writes or deletes the value `Holm` in the current user's Run key: the full path in double quotes, no arguments
   (WIN-024). Linux writes `holm.desktop` completely or not at all, mode 0600, creating the folder; refuses a path with CR,
   LF or NUL; neither writes nor deletes a link; off twice is fine (`platform-linux.md` F.1, LNX-020).
3. A refused change is reported to the hub, which turns the switch back and reads the entry again.
4. An update keeps the program's path, so an entry made by old Holm stays valid; an update never writes the entry.

### G. Version and island

The version is `version` in the program crate's `Cargo.toml` (`X.Y.Z`); the island is the text
`package.metadata.holm.island`. The program crate `holm` reads both once at build time and hands them to the core in `Started` (A.7); the update job hands the version to the Judge and the helper compares with its own. `holm-core` and `holm-update` never read the version of their own crate. The label of the Holm window reads `X.Y.Z • <island>`, or
`X.Y.Z` with no island; the Judge compares with `X.Y.Z`; the version resource (E.5) is `X.Y.Z.0`. Each part is at most
65535; the build fails otherwise. The release job refuses a version or island that differs from these two (UPD-017,
`ci.md`).

### H. Left-overs (UPD-035)

When both have happened, `Data(PermitChanged(Open))` and `Update(Cleanup)` (once, 60 s after `Started`, tolerance 5 s), and
only if `phase = Idle` (else `clean_due` is set and it happens at the next return to `Idle`), the core sends `Clean` once per
run. The job first reads every left `error.txt` (UTF-8, two lines ending in LF; a first line that is one digit 1 to 6 becomes one log line through
`Cleaned`, which every job sends as its answer, also with no rows; an old updater's file without it is only deleted), then deletes regular files and then folders that are empty
(never links; no file, and no folder that was empty from the start, modified in the last 60 s; a folder's time is taken
before its files are deleted) of exactly these forms, `<id>` being 32 lower-case hex digits:

- beside the running program: `.winnotch-write-<id>`, `.winnotch-update-<id>.tmp`, `.winnotch-failed-<id>.exe`;
- in `<temp>`: `Holm-update-<id>/<id2>/` with `Holm.exe`, `download.zip`, `download.sig`, then the two folders (the two ids
  are any two of the form; the old updater's differ); `WinNotch-update-<id>/<id2>/Holm.exe` the same way;
- `<temp>/Holm/Updates/<id>/` and `<temp>/WinNotch/Updates/<id>/` with only `install.ps1`, `helper.exe`, `plan.json`,
  `ready`, `go`, `cancel` (the old updater's), `error.txt`; a folder with any other entry keeps that entry and the folder;
- folders `Holm-badges-<number>-<id>` and `WinNotch-badges-<number>-<id>` directly in `<temp>`, with only the files
  `wpndatabase.db`, `wpndatabase.db-wal` and `wpndatabase.db-shm` (copies an old version made), where `<number>` is in
  decimal digits and no process with that number runs (SET-020).

Never touched: `.winnotch-previous-<id>.exe` (it may be the only working copy), the unpacked libraries of the old .NET app
(owner's decision for UPD-035: update left-overs only), and any other name, also a similar one (`.winnotch-update-xyz.tmp`,
`Holm-update-notes`). A file that cannot be deleted (in use) is left and tried at the next start. Linux: only the private
`Updates` folder. Table T7.

### Table T5: core phase against event

"ignore" means the event changes nothing; answers of finished operations are dropped by `events-and-effects.md` part A
before they reach this table.

| Event \ phase | `Idle` | `Checking` | `Downloading` | `Staging` | `HandingOver` | `Closing` |
| --- | --- | --- | --- | --- | --- | --- |
| Timer `Check` | start check (A.4) | move to now + 2 h | move to now + 2 h | move to now + 2 h | move to now + 2 h | ignore |
| `CheckClicked` | start check, manual | ignore (button disabled) | ignore | ignore | ignore | ignore |
| `SettingsChanged` (the switch) | set or clear `next_check` (A.2) | same; the running check ends normally | same | same | same | ignore |
| `Fetched` (own op) | dropped | verdict (A.8), `Idle`, B.1 | dropped | dropped | dropped | dropped |
| `PermitChanged(Open)` | start a check if `check_due` | not possible | not possible | not possible | not possible | ignore |
| `UpdateClicked` Windows | C.1 | ignore | ignore | ignore | ignore | ignore |
| `UpdateClicked` Linux, `LinkClicked` | C.10 | C.10 | not reached on Linux; link: C.10 | link: C.10 | link: C.10 | ignore |
| `Progress` | dropped | dropped | `percent`, status, ring | dropped | dropped | dropped |
| `Downloaded Ok` | dropped | dropped | C.5, then `Staging` | dropped | dropped | dropped |
| `Downloaded Err` | dropped | dropped | tell, `Idle` | dropped | dropped | dropped |
| `Staged Ok` | dropped | dropped | dropped | C.9 | dropped | dropped |
| `Staged Err` | dropped | dropped | dropped | tell, `Idle` | dropped | dropped |
| `HelperReady Ok` | dropped | dropped | dropped | dropped | `Commit` | dropped |
| `Committed` true | dropped | dropped | dropped | dropped | `RequestEnd`, `Closing` | dropped |
| `Committed` false | dropped | dropped | dropped | dropped | T3 row 9, `Discard`, `Idle` | dropped |
| `HelperReady Err` | dropped | dropped | dropped | dropped | T3 row 9, `Discard`, `Idle` | dropped |
| `PopoutRefused` (update offer) | clear `popped` | same | same | same | same | ignore |
| `RowClicked` | `CloseNotch`, then as `UpdateClicked` | same | not clickable | not clickable | not clickable | ignore |
| `RowDismissed` | set `dismissed` | set `dismissed` | ignore (row not clickable) | ignore | ignore | ignore |
| `OpenFailed` | tell row 12 | tell row 12 | tell row 12 | tell row 12 | tell row 12 | ignore |
| `Cleanup` timer | H | set `clean_due` | set `clean_due` | set `clean_due` | set `clean_due` | ignore |
| `Cleaned` | one log line per row | same | same | same | same | ignore |
| `WorkerDied` naming the op of the phase | not possible | `last = Failed`, `next_check` as A.1, `Idle` | tell row 10, `Idle` | tell row 10, `Discard`, `Idle` | tell row 10, `Discard`, `Idle` | ignore |
| `WorkerDied` naming `opening` | as `OpenFailed` | as `OpenFailed` | as `OpenFailed` | as `OpenFailed` | as `OpenFailed` | ignore |
| `WorkerDied` naming the `Clean` op | ignore | ignore | ignore | ignore | ignore | ignore |
| `Ending` (user, system, lost lock) | disarm, end | `Cancel`, end | `Cancel`, end | `Cancel`, end | `Cancel`, end | expected end: the helper takes over |

Every step from `Downloading`, `Staging` or `HandingOver` to `Idle` also sends the fact `UpdateInstalling(false)`. An
`OpenFailed` of a link is handled in every phase but `Closing`; `Opened` changes nothing but clearing `opening`, and
`OpenFailed` clears it too. A second click while an address is `opening` replaces it.

### Table T6: helper phase against outcome

| Phase | Passes | Fails | No `go` after the wait | Time limit |
| --- | --- | --- | --- | --- |
| `Plan` | `WaitOld` | plan refused, old process unreadable or its start time not `ParentStart`: T4 row 1, nothing touched, no message box | not read | none |
| `WaitOld` | `Recheck` | old Holm still running with `go`: T4 row 2 | end, `T` deleted | 90 s: T4 row 2 (no `go`: end) |
| `Recheck` | `Backup` | T4 row 3 | not read | none |
| `Backup` | `Swap` | `B` deleted, T4 row 3 | not read | none |
| `Swap` | `Verify` | rename never succeeded: T4 row 4 | not read | 10 s of retries |
| `Verify` | `Launch` | `Restore` | not read | none |
| `Launch` | `Watch` | `Restore` ("The new version could not be started.") | not read | none |
| `Watch` | `Done` | process ended: `Restore` ("The new version closed during startup.") | not read | 5 s, then passes |
| `Done` | end | `B` cannot be deleted in 10 s: end, `B` stays (H never removes it) | not read | none |
| `Restore` | `Report` with "restored" | `Report` naming `B`; `B` kept | not read | 10 s of retries |
| `Report` | end | message box cannot show: `error.txt` stays; H logs its row | not read | none |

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

The user never sees an error code here (architecture 9.2: codes only for transfers, streams and calls). Each row with a
code logs one line (*Effects*).

Table T2, check (A.6). The offer found before stays in rows 1 to 7, is cleared in row 8 and is not touched in rows 9 and 10.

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
| 10 | pop-out not allowed now | nothing; the badge and row count it | none | next check with an offer (up to 2 h) |

Table T3, install (C.1 to C.10). Shown on the page and, for 8 s, in the notch (*Telling*, part C). After each row of C.2 to
C.9: the files of this `<id>` deleted (by the job or by `Discard`; a dead worker in `Downloading`, where the core does not
know `<id>`, leaves them to H), the installed program byte-identical, `phase = Idle`, sharing starts again, the offer
kept. No automatic retry; the user clicks again.

| Row | What | User sees | Code |
| --- | --- | --- | --- |
| 1 | activity at the click | "Finish or dismiss the current activity, then try again." | none |
| 2 | activity after the download or after staging | "Finish or dismiss the current activity, then try updating again." | none |
| 3 | network breaks (also by sleep), redirect, status, 15 minutes over, wrong length, download folder a link or cannot be made | "Update couldn't finish. Your current version is unchanged; try again." | `HM-I01` |
| 4 | digest, archive rule, `Holm.exe` too large or not its stated size, header, version, product name (`formats-update.md` 4; the last three also in C.7) | same as row 3 | `HM-C01` (digest), `HM-P01` (others) |
| 5 | signature asset malformed, unknown algorithm or key, other name, size or digest, signature refused | the `Unsigned` text of T1 (*proposal*); it fails again until a new release | `HM-C01` |
| 6 | not newer than the running version (C.2, C.7) | same as row 3 | `HM-P01` |
| 7 | folder not writable; program or program folder a link | "Holm cannot update this folder. Move the app to a folder you can write to, then try again." Never a request for administrator rights | `HM-F01` |
| 8 | a name of C.6 already exists (that file untouched); disk full; write error; read-back digest differs; staged file is the program; helper copy differs; plan cannot be written | row 3 | `HM-F01` |
| 9 | helper not started, no `ready` within 30 s (blocked by a scanner or Smart App Control), or `go` cannot be written | row 3; Holm keeps running, nothing replaced | `HM-F01` |
| 10 | the job's worker died | row 3 | `HM-X00` |
| 11 | `Cannot(reason)` | the reason of A.7 | none |
| 12 | the browser did not start (Linux, and the link of A.7 on Windows) | "Couldn't open the browser. The release is at <address>" (*proposal*) | none |
| 13 | old Holm crashes during C | nothing | partial files of `<id>` stay; H removes them at a later start |

Table T4, helper (part D). The core is gone; the only way to speak is the message box titled "Holm update". The texts of
rows 2, 3 (first), 5 and 6 are 2.10.1's; the others are *proposals*. Row 2 has no box, as in 2.10.1: its text goes to
`error.txt` only (a box would be a visible difference and the owner's decision).

| Row | What failed | What happens | User sees |
| --- | --- | --- | --- |
| 1 | the plan, or old Holm's process unreadable or its number taken by another program (D.1) | nothing touched; the helper leaves `T`, which `Discard` of the old Holm or H removes | no box; the old Holm still runs and shows T3 row 9 |
| 2 | old Holm not gone after 90 s (D.2) | `T` deleted; nothing is started (old Holm is still running) | no box; `error.txt` holds "Holm did not close in time. The original app was kept." |
| 3 | a file changed between staging and swap or became a link (D.3); no room or backup cannot be made (D.4, D.5) | `T` deleted, and `B` if this run created it; `P` started if it passes the test under D.12 | changed or link: "An update file changed unexpectedly. Nothing else will be replaced." Room or backup: "Holm could not make a backup of the program. The original app was kept." |
| 4 | the swap rename failed for 10 s (D.6) | as row 3 | "Holm could not replace the program. The original app was kept." |
| 5 | verify, start or the 5 s watch of the new program (D.7 to D.9) | D.11 | "An update file changed unexpectedly. Nothing else will be replaced.", "The new version could not be started." or "The new version closed during startup.", then " The previous version was restored." |
| 6 | putting back fails (D.11) | `B` kept, nothing deleted | the first sentence of row 5, then " The previous version is available at: <path of `B`>" |
| 7 | power cut or crash between two steps of D | at the next sign-in either version starts from `P`, because `P` is always whole | nothing; `B` may stay beside the program, never removed by H; `T` and the work folder are removed by H |

The helper writes no log; `error.txt` carries the row to the next start, where H logs it.

Sign-in switch (F): the Run value or the file cannot be written, or the path holds a line break: the switch goes back,
`hub.md`'s text, the entry as before. Left-overs (H): a file in use is left and tried at the next start.

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| first check | 20 s after the start or after the switch is turned on, not before the permit | UPD-001 |
| period | 2 h | UPD-001 |
| answer about the release | 1,048,576 bytes, 30 s | UPD-021, `formats-update.md` 2.2 |
| redirects | 5, GitHub's hosts, HTTPS, default port | UPD-003, `formats-update.md` 2.3 |
| package | 1 to 268,435,456 bytes; package and signature together 15 minutes, no resume | UPD-021, UPD-006 |
| ZIP | 20 entries; `Holm.exe` 1 to 536,870,912 bytes unpacked; others 16,777,216 | UPD-022 |
| signature asset | 1 to 512 bytes, 30 s | *proposal*: the line is 99 bytes |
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
| U1 | Judge on every vector of `formats-update.md` 5.1 and 5.2 (T1 to T14, R1 to R14), plus: missing, doubled or misnamed `.sig` asset is `Unsigned`; with x running, a release tagged x or lower is `NoUpdate` (UPD-003, UPD-020, UPD-031) |
| U2 | Judge on Z2 to Z26, D1 to D4, P1, P2 of `formats-update.md` 5.3, R15 to R18, Z27, P3 to P9 and I1, and on the redirect rows H1 to H11 of `formats-update.md` 5.2. Job *package* also runs new Holm's verifier over the seven packages of 5.4 that it has just made (none is committed): six refused, the one that ends after 1 s accepted (UPD-022 to UPD-025) |
| U3 | Signature: a good line with key 1 and key 2 passes; each refusal of E.7 refuses; a good signature with a changed digest, size, tag or name refuses (UPD-031, CRY-033). Vectors made with test keys by the vector job of `crypto.md`. The verify function takes the two public keys as a parameter, so these tests need no feature; the program passes the built-in constants |
| U4 | Core with a fake clock: one `Fetch` at 20 s, the next 2 h later; none with the switch off; on again gives one at +20 s; none before the permit; no pop-out after a failed check, and the page says so; a worker death in `Checking` leaves the next check armed (UPD-001); with permit `Never`, as in a self-test, no `Fetch` and no `Clean` |
| U5 | Core: the status texts of T1 for each verdict; 403 and 429 give the limiting text, never "up to date"; the German catalogue has every text (UPD-002) |
| U6 | Core: pop-out once per version per run; `PopoutRefused` gives a retry after the next check with an offer; fullscreen still counts the badge (UPD-004, UPD-005) |
| U7 | Core: dismissal holds within the run, is gone with a new core (restart), ends when an install starts (UPD-005) |
| U8 | Job with the double: one changed byte, a shorter and a longer body, a body over `size` without `Content-Length`: error, download folder gone, program byte-identical; the redirect vectors H1 to H11 of `formats-update.md` 5.2, a refused one downloading nothing (UPD-003, UPD-006) |
| U9 | Core: activity at the click, after the download and after staging give rows 1 and 2 of T3 and a `Discard`; every refusal and failure asks for the update note and stands on the page and as the row's second line; in `Checking` a click tells nothing (UPD-006) |
| U10 | Stage: an existing `.winnotch-previous-<id>.exe` stops it and stays byte-identical; read-only folder gives the folder text; a link as program or folder is refused; the running program given as the update is refused and nothing is made beside it (UPD-007) |
| U11 | Stage and helper `Recheck`: a staged file whose version equals the running one is refused (UPD-009) |
| U12 | Linux core: a click opens `https://github.com/ademerci/Holm/releases/tag/<tag>`; a failing opener shows the address (UPD-010) |
| U13 | Autostart: Windows value is the quoted path; Linux `/opt/100% safe/Holm` gives `Exec="/opt/100%% safe/Holm"`; an entry of 2.10.1 reads on; off removes the value or the file; a write failure is reported (UPD-011, UPD-012) |
| U14 | Label reads `3.0.0 • Grassholm`; without island `3.0.0`; resource reads 3, 0, 0, 0 (UPD-014, UPD-024) |
| U15 | Left-overs: each name of H is removed after 60 s; a foreign `.winnotch-update-x.tmp`, a backup, a link and a fresh file stay; a folder with an unknown file keeps it (UPD-035) |
| U16 | 6 s: started without arguments, with an empty and a made-up 2.10.1 data folder, with *Quit* at 1 s, with another Holm holding the lock: the process lives at least 6 s (UPD-027, UPD-019) |
| U17 | Helper phases as pure functions: every row of T6, including a missing `go` after the wait, a process number whose start time is not `ParentStart` (T4 row 1, nothing replaced), a plan with a path outside its forms, a `B` that exists and stays, a `T` that is a link (T4 row 3) |
| `release_signature` | Ignored test of `holm-update`, run by `ci.md` R5: reads `HOLM_SIGNATURE_ZIP`, `HOLM_SIGNATURE_SIG`, `HOLM_SIGNATURE_TAG` and applies the Judge's rules of E.7 with the two built-in keys |

**Need a real Windows system** (CI runner, `windows-latest`). W1 and W2 use a build of the program crate with the cargo
feature `update-test`, which also turns on the feature of the same name of `holm-update`: there the two built-in keys are
constants holding test keys (never handed in at run time), the "release build" condition of A.7 is off, and the
helper shows no message box (`error.txt` records the message). The program crate fails to compile with this feature and
`HOLM_BUILD=release`, so it cannot be released. GitHub is played as in `dialler.md` T7 (local proxy, test root installed on
the runner). The fake serves the package once and answers 404 to every later release request, so a restored old build
finds no offer again.

The `update-test` feature also adds three hooks to the program and the helper; no other build holds their code. The
program sends `Ui(Update(UpdateClicked))` itself the first time its `UpdateView` carries an enabled update button. With
`HOLM_UPDATE_TEST_EXIT=<version>` set, the build of that version, not in helper mode, ends with exit code 1 one second
after its start (the "3.0.1 that ends after 1 s"; the helper passes the variable on). With
`HOLM_UPDATE_TEST_STOP=<phase of S6>` the helper ends itself as soon as that phase has done its work (W3). These are `dev` builds with `HOLM_DATA` set to a test folder; GitHub is not one of the four services a `dev`
build refuses (`dialler.md`, step 1 of its rules), so it needs no `HOLM_DEV_*` address.

| Test | Proves |
| --- | --- |
| W1 | Full update by our own updater, from a build `3.0.0` to `3.0.1`, in a folder with a space, an apostrophe, `&` and `[ ]`, named `My Holm.exe`: the path holds the new file, it runs, no `.winnotch-*` and no download folder left, and 70 s after its start the work folder in `Updates` is gone (UPD-007) |
| W2 | The same with a `3.0.1` that ends after 1 s: the old file is back with the same checksum, it runs, `error.txt` holds row 5 and the message, no backup or failed copy left (UPD-008) |
| W3 | Power cut simulated by killing the helper after each step of D (and a forced dirty unmount of an exFAT test volume after D.6): `P` always starts and has the old or the new checksum (Purpose) |
| W4 | A scanner double opens `P` before the old Holm ends, sharing reads only, and closes it 3 s and, in a second run, 20 s after that end: the first swaps, the second ends in T4 row 4 with `P` unchanged |
| U29 | The old helper of 2.10.1 prepares the swap from the real 2.10.1 `Holm.exe` (checksum compared) to the new one in under 15 s (UPD-029) |
| U30 | The unchanged updater code of 2.9.1 and 2.10.1 installs the real package through a fake GitHub (one redirect to `githubusercontent.com` for 2.10.1, none for 2.9.1), into `My Holm.exe` in a folder with a space and an apostrophe, with an empty and a made-up 2.10.1 data folder: new checksum, alive after 5 s, no error file, no `.winnotch-*`, no `Holm-update-*`; old data files byte-identical at 1, 3 and 4.9 s; the seven bad packages are refused or rolled back; the `.sig` asset does not disturb it (UPD-020 to UPD-030, SRV-021; its helper is Windows PowerShell 5.1, so this also shows the version reading of UPD-025). The job is `ci.md`'s |
| U31 | Program check without the updater: AMD64, GUI, not a DLL, version block, `asInvoker`, imports only system libraries, no `vcruntime140.dll` (UPD-023, UPD-025, UPD-026; the import list is the proof that it starts without the C++ runtime) |

**By hand, before the first Rust release:** one update from a real 2.10.1 and one from a real 1.12.11 on a test computer
(UPD-030); one portable start beside the old Store version (UPD-019).

## Not in this document

- Byte rules of the release and the old updater: `formats-update.md`.
- Building, signing and publishing a release, prereleases, test-build names, picture test, measurements: `ci.md`
  (UPD-016 to UPD-018, UPD-036 to UPD-040).
- What the first seconds may change in data, the backup, the write permit, the 6 s and 10 s timers: `first-start.md`
  (UPD-028, UPD-034, SET-034).
- Proxies, certificates, the two GitHub rows: `dialler.md` (UPD-032).
- Ed25519 verification and the crate behind it: `crypto.md`. The keys, the signed message and the signing are E.7 and S4.
- The sign-in switch on the *General* page: `hub.md`.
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
