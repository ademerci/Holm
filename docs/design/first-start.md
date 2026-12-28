# First start: one running Holm, the write permit, the backup and the end of a run

Design document (Phase 2, step 5), merged from three drafts. Binding: `docs/design/README.md` sections 3 and 5,
`docs/architecture.md` 3.1, 3.7, 4.4, 7 and 9.4, `docs/open-decisions.md`, and the contracts `formats-basics.md` and
`formats-files.md` (sections 2, 5.6, 10.7 and 11). It leans on `storage.md` (parts, atomic write, set-aside copies, the backup
list of S8), `events-and-effects.md` (types, part F) and `crates.md`. Byte layouts of the lock, the wake signal and `Holm3` are in
`formats-files.md` and are not repeated.

**Conflicts for the planner**

1. **No lock possible on Linux.** SET-007 says: on a file system without locks, if nobody answers the wake signal, Holm is alone
   and saves as usual. `open-decisions.md` SET-007, second question, answer (a): a Holm that does not know whether another one
   runs saves and syncs nothing until it has the lock. This document separates two cases: *the file system has no locks* (the
   system answers "not supported"): the wake probe decides, as SET-007 says; *any other failure*: nothing is saved, as answer (a)
   says (P1, steps 2, 4 and 5). The planner confirms both readings in the chapter.
2. **Holm 1.12.x running at the same time.** SET-007 says the new Holm must not write while a Holm up to 1.12.x runs, but no
   chapter or contract says how it is seen. Versions up to 1.12.x ran only on Windows and held the named mutex
   `Local\Holm.SingleInstance` (`Local\Holm.SingleInstance.Dev` with a developer data folder); a 1.12.x that finds it taken says
   "Holm is already running. Only one instance can be open at a time." and quits. 2.10.1 does not look at it. This document checks
   it and holds it (P1, steps 3 and 7). `formats-files.md` 11.1 needs the two names.
3. **Texts.** OVL-041, OVL-042, LNX-035, SET-007, SET-031 and SET-035 ask for messages that 2.10.1 never showed. No chapter gives
   the words. The texts here are *proposals* in the tone of 2.10.1, each with a text id `first.*`; they need entries in
   `open-decisions.md` and the text catalogue (`widgets-and-text.md`).
4. **Quit before 6 s and OVL-052.** OVL-052 says Holm is gone 10 s after Quit; UPD-027 says no process ends earlier than 6 s after
   its start. Both hold with one rule (P3): the process ends at the later of the two times. OVL-052's acceptance line ("after 10 s")
   must read "at the latest 10 s after Quit, and not before 6 s after the start".
5. **Sending and saving while the backup fails.** `architecture.md` 4.4, step 7 starts saving, sending and sync only at `Open`.
   With a backup that keeps failing (disk full), changes of that run are lost at Quit and nothing is sent (SET-003 says changes are
   saved). This document keeps the architecture and tells the user so in `first.backup-failed`. The planner accepts the loss or
   allows sending in `BackingUp`.
6. **Name of the backup folder after 3.0.0.** `formats-files.md` 10.7 and `architecture.md` 4.4 fix the literal
   `backup-before-3.0.0`. This document uses that literal for every take-over, also one made by a later 3.x. Two drafts proposed
   `backup-before-<version that makes it>`; that needs a change in `formats-files.md` 2 and 10.7 first.
7. **Store data.** SET-035 says "the user is asked" but not what the choice offers or when. This document offers only "use the data
   of the Store place" or "start new", never a mix, after the quiet time, and holds the permit at `Quiet` while the question is
   open (P2, step 2). Where the Store data lies is not proven (`open-decisions.md`, owner check 11); the offer stays hidden until it
   is. The Store package itself is not built now (`open-decisions.md` question 2, answer a).
8. **Messages this document needs from others.** `events-and-effects.md` has `Started` without fields and no `Data` messages for the
   instance, the permit or the backup; the names in *Inputs and outputs* must be added there. The `Data` area has no intents, so the
   answer to the Store offer comes as a `Hub` intent (`hub.md` passes it on); the planner confirms that or gives `Data` an intent.

## Purpose

The user always has exactly one Holm working on their data, and a second start brings that one's Settings window forward instead
of failing in silence. Updating from old Holm never costs data: the new Holm changes no old file until it has clearly started well
and made a checked copy of the old files, so the old updater can put 2.10.1 back and the user can go back by hand. Quitting always
ends the process within 10 s, so a hanging Holm never blocks the next start or an update.

## Features

| ID | Explained in |
| --- | --- |
| SET-006 | not built: dropped (`open-decisions.md`, rule R4); *Not in this document*. The `WinNotch` folder is never touched (P2, step 1) |
| SET-007 | P1 (lock, wake, Store and 1.12.x checks, file systems without locks), state table *Instance* |
| SET-030 | P2, steps 1, 9 and 11 (which start is a take-over, what happens with each part, what cannot be taken over) |
| SET-031 | P2, steps 5 to 8 (backup: copy, check, names, retries), state table *Backup* |
| SET-034 | P2, steps 3, 4, 9 and 10 (quiet time, nothing written or sent, the way back by hand, `Holm3`) |
| SET-035 | P1, step 3 (Store copy running) and P2, step 2 (Store data on Windows) |
| OVL-041 | P1, steps 1 to 6, and *When something goes wrong* |
| OVL-042 | P1, steps 6 and 7 (wake opens Settings, "already running") |
| OVL-052 | P3 (forced end after 10 s, the line in `error.log`) |
| UPD-028 | P2, steps 3 and 4, state table *Permit* |
| UPD-034 | P3 (the same rule for Quit, restart and update) |
| WIN-055 | not built: dropped together with SET-006 (rule R4). The `WinNotch` sign-in entry is never touched |
| LNX-035 | P1, step 1 (creating `~/.config` and the data folder, message if that fails) |

## State

The design has **three parts** and nothing else:

- **P1 `Instance`** answers one question at the start: "Am I alone on this data folder?" It holds the lock and listens for the
  wake signal for the rest of the run. Trait `Instance` in `holm-platform`, one backend per system (architecture 6.1). The program
  crate calls it before anything else, because `settings.json` may only be read by the Holm that has the lock.
- **P2 `WritePermit`** decides when old files may be written. It lives in `holm-data` and is owned by the disk thread; it includes
  the backup and the Store take-over. Only `Open` holds the value `WritePermit` that `save` needs (architecture 7.2); `storage.md`
  S2 relies on this.
- **P3 `Reaper`** is one timer thread in the program crate with two times: the earliest end (start + 6 s) and the latest end
  (`Ending` + 10 s). It is the only code that ends the process by force.

**Words.** The **data files** are the entries of the backup list of `storage.md` S8: `settings.json`, `chats.json`,
`account.json`, `totp.json`, `achievements.json`, `secret.key` (Linux), the folders `designs/` and `Later/`, and the set-aside
copies of 2.10.1 and of `storage.md` S6. Logs, `diag.on`, helper files, `tmp/`, `gifs/`, the lock, the socket, `holm3.json`,
`sync.journal` and backups are not data files. The **start time** is `Mono` 0 of this process, taken first thing in `main`. The
**quiet time** is the first 6 s after it. A **take-over start** finds data files last written by an old Holm (P2, step 1).

| What | Owner | On disk | Lost at the end of the program |
| --- | --- | --- | --- |
| Lock handle on `holm-app.lock` | P1, program crate | the empty lock file (`formats-files.md` 11.1) | handle yes, also after a crash; the file stays |
| Windows: handle of the mutex `Local\Holm.SingleInstance` (conflict 2) | P1, program crate | | yes |
| Wake listener (event `Local\Holm_Wake_<folder tag>`, or Linux socket) | P1, system events thread | Linux: `holm-wake.sock` or the socket in the private fallback folder | yes; the socket file stays and is replaced at the next start |
| Instance state (table *Instance*) | program; the core gets a copy with `Started` | | yes |
| Kind of start: `New`, `Same`, `NewVersion`, `TakeOver` | disk thread; copy in the core | read from `settings.json` member `Holm3` | yes; decided again at every start |
| Permit state: `Quiet`, `BackingUp`, `Open`, `Never` | disk thread; the core holds a copy from `PermitChanged` | | yes |
| Backup state (table *Backup*) | disk thread | `backup-before-3.0.0`, `-2`, `-3` …, unfinished `.partial-<12 hex>` | finished folders never; Holm never deletes them |
| Store offer: none, open, answered | core | | yes; asked again at the next `New` start |
| Changes and messages that wait for `Open` | their areas, in memory | | yes, if the permit never opens (conflict 5) |
| Earliest and latest end | P3 | | yes |

## Inputs and outputs

Types as in `events-and-effects.md`; disk answers use the names of `storage.md` (`DiskEvent`, inside the `Data` area). Names
marked *new* must be added to `events-and-effects.md` (conflict 8).

**Before the core exists** (program crate, plain calls, no events): `Instance::claim(folder, restart: bool) -> Claim` with
`Claim = Owner | Alone | Second(Woken | NoAnswer) | BesideStore | BesideOld | Unsure(reason)`.

**Events**

| Event | From | Meaning |
| --- | --- | --- |
| `System::Started` | program | as in `events-and-effects.md` F; carries the instance state, the kind of start and the Store data found (`None`, `OnlyStore`, `Both`) (*new* fields) |
| `Data::Woken` *new* | system events thread | a second start set the wake event or connected to the socket |
| `DiskEvent::PermitChanged(PermitState)` | disk thread | as `storage.md`; `Open` is the signal for saving, sending, sync and tidying |
| `DiskEvent::BackupDone(OpId, name)` *new* | disk thread | the backup of this start exists |
| `DiskEvent::BackupFailed(OpId, BackupCause)` *new* | disk thread | `NoSpace`, `NoRights`, `Changed` (a source changed), `Mismatch` (read-back differs), `Other` |
| `DiskEvent::TidyDone(OpId)` *new* | disk thread | the tidying of P2, step 9 has run |
| `DiskEvent::StoreTaken(OpId)` / `StoreTakeFailed(OpId, SaveError)` *new* | disk thread | answer to `Disk::TakeStoreData` |
| `System::Timer(TimerKey::Data(QuietOver))` *new key* | main loop | start time + 6 s |
| `System::Timer(TimerKey::Data(BackupRetry))` *new key* | main loop | 10 minutes after a failed backup |
| `System::Timer(TimerKey::Data(LockRetry))` *new key* | main loop | 10 minutes after the lock could not be tried |
| `System::Ending { reason }` | program | Quit, restart, update, end of the session |
| `Ui(Intent::Hub(StoreAnswer(bool)))` *new* | Holm window | the user's answer to the Store offer (conflict 8) |

**Effects**

| Effect | Target | Answer |
| --- | --- | --- |
| `Disk::Backup(OpId)` *new* | Disk | `BackupDone` or `BackupFailed` |
| `Disk::OpenPermit` *new* | Disk | `PermitChanged(Open)` |
| `Disk::FirstTidy(OpId)` *new* | Disk | `TidyDone` |
| `Disk::TakeStoreData(OpId)` *new* | Disk | `StoreTaken` or `StoreTakeFailed` |
| `Disk::RetryLock` *new* | Disk (through the program crate) | `PermitChanged` if the lock was taken |
| `Ui::OpenSettings` | Ui | none; the wake answer (OVL-042) |
| `Ui::HideAll` | Ui | none; Quit inside the quiet time |
| `Log { level, area: "first", code, number }` | Log | permit changes, backup failures, the forced end |
| `Exit` | program | carried out by P3, never before the earliest end |

The messages `first.*` are part of the `Data` view update: each is shown once per cause and stays reachable on the Holm window
(architecture 9.2).

## Steps

### P1. Am I alone? (SET-007, OVL-041, OVL-042, LNX-035)

1. **Folder.** Find the data folder as `storage.md` S1. On Linux a missing `$XDG_CONFIG_HOME` or `~/.config` is created, then
   `Holm`, each 0700 at creation; a relative path is never used. If a folder cannot be created or opened, or is a link, the answer
   is `Unsure(NoFolder)` (step 5); a link gets the message of `storage.md` S1, step 2 instead of `first.folder-problem`.
2. **Lock.** Open `holm-app.lock` exactly as `formats-files.md` 11.1: Windows share mode 0, created if missing; Linux created 0600,
   then `flock(LOCK_EX | LOCK_NB)`. With `--restart` (OVL-043) a try that finds another holder is repeated up to 50 times, 200 ms
   apart; after that the start goes on as a plain start. Outcomes, checked in this order:

   | Outcome | Windows | Linux | Next |
   | --- | --- | --- | --- |
   | taken | open succeeds | open and `flock` succeed | step 3 |
   | another Holm holds it | error 32 (sharing violation) | `EWOULDBLOCK` | step 6 |
   | the file system has no locks | cannot happen | `flock` gives `ENOLCK`, `EOPNOTSUPP` or `ENOTSUP` | step 4 |
   | anything else (disk full, no rights, read-only, path missing) | every other error | every other error | `Unsure(reason)`, step 5 |

3. **Holders that do not use the lock** (Windows, release builds). If a process named `Holm` of the Store package family of
   `formats-files.md` 11.1 runs in this session, the answer is `BesideStore`: the lock is released, step 6. If the mutex of
   conflict 2 exists, the answer is `BesideOld`: the lock is released, step 6. Otherwise `Owner`.
4. **No locks on this file system** (Linux). Connect to the wake socket within 500 ms. If somebody accepts, the answer is
   `Second(Woken)`, step 6. If nobody does, the answer is `Alone`: Holm is alone and saves as usual (SET-007), and binds the wake
   socket itself (step 7).
5. **`Unsure(reason)`.** Holm starts and shows the notch with the user's data, read only. The permit is `Never`: nothing is saved,
   synced or sent (open-decisions SET-007 (a)). No wake listener is created. The message `first.folder-problem`, once: "Holm can't
   use its data folder <folder> right now (<reason>), so it won't save anything for now." (*proposal*). Every 10 minutes
   (`LockRetry`) step 2 is tried again. When the lock is taken, step 3 runs and the permit goes on as P2, step 1 says, with the
   quiet time counted from the start time, so usually already over. When another Holm holds it by then, this one ends as P3 with
   reason "lock lost", without saving. Holm never ends silently because of this (OVL-041).
6. **Another Holm.** For `Second` the wake signal is sent (`formats-files.md` 11.2: set the event; or connect and close within
   500 ms). If it was received, nothing is shown. If not (`NoAnswer`), the message `first.already-running`: "Holm is already
   running, but it didn't answer." For `BesideStore`: "Holm from the Microsoft Store is already running." For `BesideOld`: "An older
   Holm is already running. Quit it first." (all *proposals*). This process creates no notch, reads no data file and writes nothing.
   It ends at the earliest end (P3), or when the message is closed, whichever is later.
7. **Listening.** After `Owner` or `Alone`, the wake listener is created (`formats-files.md` 11.2; Linux deletes an old socket file
   of that name first, safe because nobody else can hold the lock or has just answered). On Windows the program also creates the
   mutex of conflict 2, so that a Holm up to 1.12.x started later shows its own message and quits. Each wake becomes `Data::Woken`;
   the core answers `Ui::OpenSettings` on the first group, also when the notch is hidden (OVL-042). Wakes before the main window
   exists are kept and open Settings once. The signal carries no data. If listening fails, Holm runs on and logs it; a later second
   start then shows `first.already-running`.

### P2. The write permit (SET-030, SET-031, SET-034, SET-035, UPD-028)

1. **Kind of start.** The disk thread reads every part (`storage.md` S3) with no permit. Then:
   - no data file exists: `New`;
   - `settings.json` is `Loaded` and `Holm3` is the text of this version: `Same`;
   - `settings.json` is `Loaded` and `Holm3` is another valid `MAJOR.MINOR.PATCH`, older or newer: `NewVersion`;
   - any other case with at least one data file (no `Holm3`, not a text, not that form, or `settings.json` missing or `Failed`):
     `TakeOver`.

   The permit starts as `Open` for `Same`, `Never` for the self-test (OVL-046) and for `Unsure`, and `Quiet` otherwise, with
   `QuietOver` armed at start time + 6 s. A `Failed` part stays `Failed` whatever the kind (`storage.md` S6). The folder
   `<config root>/WinNotch` and the sign-in entry `WinNotch` are never read or changed (SET-006, WIN-055).
2. **Store data** (Windows, portable build, only when `New`, hidden until owner check 11, conflict 7). At start the program looks,
   changing nothing, at the Store place named in SET-035. If it holds data files and the portable folder holds none (`OnlyStore`),
   the offer `first.store-offer` appears after `QuietOver`: "Holm found your data from the Microsoft Store version. Use it here?"
   with *Use it* and *Start new* (*proposals*). While it is open the permit stays `Quiet`. *Start new*: `Disk::OpenPermit`; the
   offer comes again at the next `New` start. *Use it*: `Disk::TakeStoreData` copies the data files byte for byte into the empty
   portable folder with the atomic write of `storage.md` S5; the Store folder stays byte-identical. Then the parts are read again;
   the kind is `TakeOver` and, the quiet time being over, step 4 follows at once. If the copy fails, the files this copy made are
   removed, the portable folder is as before, `first.store-failed` says "Holm couldn't take over the data of the Microsoft Store
   version. Nothing was changed there." (*proposal*), and the offer comes again at the next start. If both places hold data
   (`Both`), nothing is taken over and `first.store-both` names the two folders and says Holm uses the portable one.
3. **Quiet.** No data file is created or changed, no helper file removed; only `diag.log` and `error.log` are written, and on Linux
   the rights of direct entries are tightened (`storage.md` S1, step 4; the bytes stay the same). The notch shows the user's design,
   position and content (`architecture.md` 3.7). The relay may connect and show messages; the inbox position and handled ids stay
   in memory. Nothing goes to friends, the account or the user's other computers: no message, reaction, profile, presence answer,
   file offer or call. No account sync, update check, sign-in entry change or clean-up of update left-overs (UPD-035). What the
   user changes or sends waits in memory, in order, for `Open`.
4. **Quiet over.** `QuietOver` comes at start time + 6 s. Quitting, a crash or a kill before that leaves every old file
   byte-identical, because no permit existed. `New` and `NewVersion`: `Disk::OpenPermit` (no backup; our own updater rolls back the
   same way). `TakeOver`: the permit becomes `BackingUp` and the core sends `Disk::Backup`. `Never` stays.
5. **Is there a backup already?** The disk thread lists the data files with size and SHA-256. For every finished folder
   `backup-before-3.0.0`, `-2`, `-3` … (never a `.partial`), it reads `contents.txt` (`storage.md` S8). If one lists exactly the
   same relative paths, sizes and sums, it is this start's backup: `BackupDone`, nothing is copied, step 9.
6. **Room and copy.** If the free space of the volume is less than the sum of the sizes plus 16 MiB, the run fails with `NoSpace`
   before any byte is written. Otherwise create `backup-before-3.0.0.partial-<12 random hex>`, private (0700 on Linux), and copy
   each data file with its relative path, each created private from the first byte (0600 on Linux), opened without following links;
   a link is never copied and is named in the list as skipped. Sealed content is copied as bytes and stays sealed. Each copy is
   forced to the disk, read back and its SHA-256 compared with the source's.
7. **Check that nothing moved, then finish.** Each source is read again; if its size or SHA-256 differs from step 5, the run fails
   with `Changed`. Then `contents.txt` is written (`storage.md` S8), forced to the disk, the folder synced (Linux), and the folder
   renamed in one step to the first free name of `backup-before-3.0.0`, `-2`, `-3` … up to `-999`; the data folder is synced.
   A rename onto an existing name is never done. A finished backup is never written to, renamed or deleted by Holm. Answer:
   `BackupDone`.
8. **Failed backup.** The permit stays `BackingUp`; no old file is written; the `.partial` folder stays until the tidying of step 9
   removes it. The message `first.backup-failed`, once per run: "Holm couldn't make a safety copy of your data (<cause>), so it
   won't save or send anything yet. It tries again every 10 minutes." (*proposal*). It goes when a later try works. `BackupRetry`
   starts steps 5 to 7 again every 10 minutes, and once more at `Ending` (P3, step 2).
9. **Open.** The permit becomes `Open`; `PermitChanged(Open)` reaches every area. In this order, each waiting for the answer of the
   one before (`events-and-effects.md` effects rule 3):
   1. the saves waiting in memory are made; the first save of `settings.json` adds `Holm3` with this version as its last member
      (`formats-files.md` 5.6). If `settings.json` is `Failed`, it is not saved and `Holm3` is not written; the next start is a
      take-over again and step 5 finds the existing backup;
   2. `Disk::FirstTidy`: encrypt a plain chat file (SET-016), move the old send queue (SET-021), tidy the friends part (SET-015),
      write `Design` if DSN-003 decides so, remove helper files by their exact names (SET-032) and left-over `.partial` folders of
      this document's pattern (regular files only, links not followed). Each step can be repeated; a later start finishes what was
      cut off;
   3. after `TidyDone`: on a take-over start, `holm3.json` is filtered as the last column of `architecture.md` 7.1 says; then what
      waited to be sent goes out, and account sync (5 s later, `architecture.md` 3.7) and the update check start.

   The Holm window's data page shows where the backup is (the line belongs to `hub.md`).
10. **The way back by hand, and forward again.** The old formats stay (`open-decisions.md` question 9, answer a), so 2.10.1 put back
    by hand reads them. 2.10.1 drops `Holm3` at its first save, so the next start of the new Holm is a `TakeOver` again: steps 3 to 9,
    with a new backup only if the files changed. Waiting messages then show "Not sent" instead of going out by themselves.
11. **What cannot be taken over** (SET-030). A part that is `Failed` keeps its file byte for byte and is told once, as `storage.md`
    S6; the backup still copies its bytes. The other parts are taken over and work.

### P3. The end of a run (OVL-052, UPD-034)

1. At the start the program arms P3 with the earliest end = start time + 6 s.
2. `Ending` (Quit, restart, update, end of the session, lock lost) makes the notch and every window go at once (`Ui::HideAll`), and
   the areas return their last effects (`events-and-effects.md` F): with `Open` the pending saves; with `BackingUp` one more
   `Disk::Backup` first, and the saves after it if it works; with `Quiet` or `Never` none. P3 arms the latest end = now + 10 s.
3. When `Exit` arrives (the disk queue empty, the sockets closed), P3 ends the process at the earliest end, or at once if that has
   passed. A restart starts the new process with `--restart` just before; an update starts the update helper as `update.md` says.
4. If the latest end comes first, P3 writes one line to `error.log` (`area "first"`, code `forced-end`, number 10) and ends the
   process. A file in the middle of its write is either the old or the new one (`storage.md` S5). A backup still running is stopped
   by the disk thread 7 s after `Ending`, so the saves after it have 3 s; its `.partial` folder is removed at the next `Open`.
5. Exceptions to the earliest end: the system ends the session (Windows shutdown or sign-out), and the self-test. Then only the
   latest end counts.
6. A panic on the main thread inside the quiet time shows the message of `architecture.md` 9.4 and keeps the process alive until
   the earliest end. A panic in a worker is caught (`events-and-effects.md` E).
7. The lock, the mutex and the wake listener end with the process, also after the forced end or a crash, so a start right after
   finds the lock free at the latest 10 s after Quit.

### State table: Instance (P1)

| State \ event | lock taken | lock held by other | no locks on file system | other failure | Store copy or 1.12.x runs | wake arrives | `LockRetry` | 6 s since start | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Locking | step 3 → `Owner` | → `Second` (with `--restart` try again) | probe: answered → `Second`, not → `Alone` | → `Unsure`, message | after the lock: → `BesideStore` / `BesideOld` | kept until the window exists | not armed | stays (cannot take 6 s) | cannot happen: no core yet |
| `Owner` | cannot happen: held | cannot happen | cannot happen | cannot happen | cannot happen: checked once | open Settings | not armed | nothing | P3 |
| `Alone` | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | open Settings | not armed | nothing | P3 |
| `Unsure` | at a retry: step 3, permit as P2 step 1 | at a retry: end, reason "lock lost" | at a retry: stay | at a retry: stay, next try in 10 min | cannot happen: checked after the lock | cannot happen: not listening | try step 2 | nothing | P3, nothing written |
| `Second` | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen: not listening | not armed | end, or when the message is closed | end at the earliest end |
| `BesideStore` / `BesideOld` | cannot happen | cannot happen | cannot happen | cannot happen | stays | cannot happen: not listening | not armed | end, or when the message is closed | end at the earliest end |

### State table: Permit (P2)

| State \ event | `QuietOver` | `BackupDone` | `BackupFailed` | `BackupRetry` | a save is due | something to send | `StoreAnswer` | lock taken late | `Ending` | crash or kill |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Never` | stays | cannot happen | cannot happen | not armed | kept in memory, lost at the end | relay messages shown; nothing sent | cannot happen | → `Quiet` if under 6 s since start, else as `QuietOver` | nothing written; P3 | old files byte-identical |
| `Quiet` | by kind (P2, step 4); Store offer open: stays | cannot happen | cannot happen | not armed | kept in memory | kept in memory | *Start new*: → `Open`; *Use it*: copy, then → `BackingUp` | cannot happen | nothing written; P3 | old files byte-identical |
| `BackingUp` | cannot happen: comes once | → `Open`, step 9 | stays, message once, retry armed | steps 5 to 7 again | kept in memory | kept in memory | cannot happen | cannot happen | one more backup, then saves if it worked; P3 | old files byte-identical; a `.partial` may stay |
| `Open` | cannot happen (`Same`: not armed) | cannot happen | cannot happen | not armed | written (`storage.md` S5) | sent | cannot happen | cannot happen | pending saves written; P3 | files whole (`storage.md` S5) |

### State table: Backup (P2, steps 5 to 8)

| State \ event | `Disk::Backup` | a finished backup matches | none matches, room enough | not enough room | copy, read-back and sources agree | a write, read-back or source check fails | `Ending` | crash |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `NotNeeded` | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | nothing | nothing |
| `Checking` | cannot happen | → `Done(name)` | → `Copying` | → `Failed(NoSpace)` | cannot happen | → `Failed(cause)` | finish the check | nothing |
| `Copying` | cannot happen | cannot happen | cannot happen | cannot happen | rename → `Done(name)` | → `Failed(cause)`, `.partial` stays | finish, or stop at 7 s after `Ending` | `.partial` stays; never taken for a backup |
| `Done(name)` | nothing (already done) | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | nothing | folder stays |
| `Failed(cause)` | → `Checking` | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | one more try | nothing |

## When something goes wrong

| Step | What fails | What the user sees (texts are *proposals*, conflict 3) | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| P1.1 | `~/.config` or the data folder cannot be made (LNX-035) | notch with defaults, `first.folder-problem` naming the folder | nothing written | every 10 minutes, and at the next start |
| P1.1 | the data folder is a link | the message of `storage.md` S1, step 2 | everything behind the link | at the next start |
| P1.2 | lock fails for a reason other than another Holm | notch with the user's data, `first.folder-problem` with the reason | all files; changes in memory only | every 10 minutes |
| P1.3 | Store copy or Holm 1.12.x runs | `first.already-running` (Store or older text) | all files; this process writes nothing | at the next start |
| P1.6 | the running Holm does not answer | `first.already-running` | all files | at the next start |
| P1.7 | wake listener cannot be made | nothing; one `diag.log` line | | at the next start |
| P2.1 | a part fails to read | `storage.md` S6 | the file, byte for byte | as `storage.md` S3 |
| P2.2 | Store copy fails | `first.store-failed` | Store folder unchanged; portable folder as before | at the next `New` start |
| P2.2 | both places hold data | `first.store-both` naming both folders | both folders untouched | at the next `New` start |
| P2.3–4 | Quit, crash, kill or panic in the quiet time | the notch goes at once | every old file byte-identical | the next start is again the same kind |
| P2.3 | a friend writes in the quiet time | the message shows | the inbox position is not saved, so a restored 2.10.1 reads it again | by the old Holm after a rollback |
| P2.6–7 | no room, no rights, a file in use, read-back differs, a source changed, the rename fails | `first.backup-failed` with the cause, once | every old file byte-identical; changes in memory only (conflict 5) | every 10 minutes and at the end |
| P2.9 | the first save fails | as `storage.md` S5 | the old file | as `storage.md` |
| P2.9 | a tidying step fails | nothing new; logged | the file it worked on, whole | at the next start |
| P3.4 | something keeps the process alive | nothing; the process is gone | files whole | |

None of these ends the process before 6 s, and none ends it silently: a second start always ends with Settings opened in the other
Holm or with a message. Error codes: none of these is a transfer, stream or call error, so no code of `storage.md` S10 is shown.
`error.log` gets `lock-unsure`, `wake-failed`, `beside-store`, `beside-old`, `backup-failed`, `forced-end`, each with area `first`
and no path or name (`storage.md` S9).

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Quiet time and earliest end | 6 s from the start time | UPD-027: the old updater looks after 5 s; one second of margin |
| Latest end | 10 s after `Ending` | OVL-052, UPD-034; well inside the update helper's 90 s |
| Backup work after `Ending` | 7 s | leaves 3 s of the 10 s for the saves |
| Restart lock tries | 50, 200 ms apart (10 s) | OVL-043 |
| Wake connect on Linux | 500 ms | OVL-042, `formats-files.md` 11.2 |
| Wake socket path | at most 100 bytes, else the private fallback folder | `formats-files.md` 11.2 |
| Wake socket backlog | 4 | `formats-files.md` 11.2 |
| Lock retry when `Unsure` | 10 minutes | *proposal*: the same rhythm as the backup retry, cheap at rest |
| Backup retry | every 10 minutes and once at the end | `architecture.md` 4.4, step 6 |
| Free space needed for a backup | sum of the data files + 16 MiB | *proposal*: room for the list, folder entries and the logs |
| Backup folder names | `backup-before-3.0.0`, then `-2` up to `-999` | `architecture.md` 4.4, step 5; the bound ends the name search, reaching it counts as `Failed(Other)` (*proposal*) |
| Backups kept | all, until the user deletes them | `open-decisions.md`, details set by the planner |

## Windows and Linux

| Topic | Windows | Linux |
| --- | --- | --- |
| Lock | share mode 0; error 32 means another Holm | `flock(LOCK_EX \| LOCK_NB)`; `EWOULDBLOCK` means another Holm; without lock support the wake probe decides |
| Wake | auto-reset event `Local\Holm_Wake_<folder tag>` | Unix socket, 0600 |
| Folder tag | path lower-cased before hashing | path as it is |
| Store copy running, Store data | checked; the Store offer stays hidden until owner check 11 has proven the place | not present |
| Holm 1.12.x mutex | checked and held | not present (1.12.x did not run on Linux) |
| Creating the config root | `%APPDATA%` exists; only `Holm` is made | `~/.config` too, 0700 (LNX-035) |
| Rights of the backup | the user profile protects it | 0700 folders, 0600 files |
| Syncs after a copy | `FlushFileBuffers` on each file | `fsync` on each file and on the folders |
| Automatic way back by the old updater | yes | no (old Linux Holm only opens the release page); the quiet time is kept anyway, one rule for both |

## Tests

Every test uses its own temporary data folder (`storage.md` S2, step 4) and never a live service. "Old Holm" means 2.10.1 run by
CI's reference job (`ci.md`). The core parts (kinds of start, the three state tables, the order of P2 step 9) are tested without a
system, with fake disk answers and a fake clock, one test per table cell (`events-and-effects.md` *Tests*).

| Test | Proves | Needs a real system |
| --- | --- | --- |
| T1 Two new Holms on one folder; the second is started | SET-007, OVL-041: one notch; the first opens Settings (OVL-042) | both |
| T2 Old Holm runs, new is started; and the reverse | SET-007: each sees the other's lock and wake | Windows and Linux CI |
| T3 A Holm is killed, then started | OVL-041, SET-007 | both |
| T4 Lock open fails with "disk full" and with "no rights" (scripted backend); one run on a tiny full volume | OVL-041, SET-007: notch and message, permit `Never`, no file changed | Linux CI for the full volume |
| T5 Folders `X` and `X/`, and on Windows `x` and `X` (folder tag vectors of `formats-files.md`) | SET-007: same instance | no |
| T6 Linux: home without `.config`; home not writable | LNX-035: `~/.config/Holm` 0700 and notch; message | Linux |
| T7 Linux file system without `flock`, with and without a listener | SET-007 | Linux |
| T8 Notch hidden, second start from the menu | OVL-042 | both |
| T9 Store copy running (fake process list; once on a machine with the Store version) | OVL-042, SET-035: user told, alive 6 s | Windows, manual once |
| T10 Mutex `Local\Holm.SingleInstance` held by a helper process | SET-007: `BesideOld` message, nothing written | Windows |
| T11 Fixture of 2.10.1; process forced to end at 1, 3, 4 and 4.9 s; old updater puts 2.10.1 back | SET-034, UPD-028: every file byte-identical | Windows CI for the updater part |
| T12 As T11, a local test relay sends a friend's note at 2 s | SET-034: the restored 2.10.1 shows it | local relay only |
| T13 Another Holm holds the lock when the updater starts the new one | SET-034: alive after 6 s | both |
| T14 Fixture of 2.10.1, run past `Open`, change a setting | SET-031: backup equals the files before the start, byte for byte | no |
| T15 Fake free space below the sum; run and quit | SET-031: data files byte-identical, message shown | no |
| T16 Kill points inside steps 6 and 7 (test hook), start again | SET-031: a complete backup before the first write; `.partial` removed at `Open` | no |
| T17 Put the backup back, start 2.10.1, compare self-test pictures | SET-031 | CI on both |
| T18 Take-over, then files changed as 2.10.1 would and `Holm3` dropped, then new Holm | SET-031: `-2` holds the new files, the first backup unchanged | no |
| T19 Fixture of each system, take-over | SET-030: every item equal to what 2.10.1 showed; keys, inbox and safety numbers unchanged | CI reference data |
| T20 Friend with old Holm writes after the take-over, both ways, local test relay | SET-030 (with `chat.md`) | no live service |
| T21 Only `chats.json` damaged | SET-030: rest there, file unchanged, user told | no |
| T22 Store place filled, portable empty; answer *Use it* and *Start new*; hash the Store folder before and after | SET-035: offer shown, Store data unchanged | no; the real place needs owner check 11 |
| T23 A worker that never ends; Quit | OVL-052, UPD-034: process gone within 10 s, one line in `error.log`, files readable | both |
| T24 Quit at second 1 | UPD-027 with P3: alive until 6 s, gone after | both |

## Not in this document

- File layouts, the lock and wake bytes, `Holm3`: `formats-files.md`. Reading parts, atomic writes, set-aside copies, the backup list
  `contents.txt`, `holm3.json`: `storage.md`.
- The 6 s rule itself, what the old updater checks, our own updater's rollback, left-overs of updates (UPD-027, UPD-035): `update.md`.
- When the relay, sync and sending start after `Open`: `relay.md`, `account-sync.md`, `chat.md`.
- The "Restart now" banner and `--restart` as the user sees them (OVL-043): `overlay-window.md` and `hub.md`; only the lock wait is
  here. Where the backup is shown on the Holm window: `hub.md`. The self-test (OVL-046): `ci.md`; it never gets a permit.
- SET-006 and WIN-055, the take-over from WinNotch, are not built: dropped by rule R4, nothing has called it since 1.13.0.
- A new Store version that takes over its own users' data (SET-035, first half): left for the Store release (`open-decisions.md`
  question 2 (a)).
- **How the three drafts were merged.** Base: the draft with the fewest parts (three parts P1 to P3, the earliest/latest-end timer).
  Taken whole from the failure-case draft: the holding of the 1.12.x mutex, the 7 s cut-off of a backup at the end, the free-space
  check before copying, the link rules of the copy, the failure list behind *When something goes wrong*. Taken whole from the
  data-and-states draft: the full permit start table, the backup state table, the order of `Open` with `TidyDone`, the `Both` case
  of the Store data, the bound of 999 names. Settled by the binding documents: the backup list is `contents.txt` (`storage.md` S8),
  not a new file; the folder name stays the literal `backup-before-3.0.0` (`formats-files.md` 10.7, conflict 6); a lock error keeps
  the permit `Never`, not `Quiet` (open-decisions SET-007 (a)); `Ending` comes at once and only `Exit` waits for 6 s
  (`events-and-effects.md` F). Left out: a *Try again* button on the backup message (the 10-minute retry and the try at the end
  cover it with one part less); a 30 s lock retry (10 minutes costs less at rest); never deleting `.partial` folders (they hold
  nothing that a data file does not, and would pile up).
- Left open: conflicts 1 to 8 at the top.
