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
   it and holds it (P1, steps 3 and 7). 1.12.x has no wake signal, so for it SET-007's "the running one opens Settings" cannot
   hold: a message is shown instead.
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
7. **Store data.** SET-035 says "the user is asked" but not when, or how one side is chosen without mixing or overwriting. This
   document asks after the quiet time, never mixes, and moves to the Store data only after a checked backup of the data here (P2,
   step 2). The permit stays `Quiet` while the question is open. Where the Store data lies is not proven (`open-decisions.md`, owner
   check 11); the feature stays off until it is. The Store package itself is not built now (`open-decisions.md` question 2, answer a).
8. **Names** (settled, nothing for the planner). The `Data` events, timer keys and facts below are defined here, the disk
   effects and answers also in `storage.md`; `events-and-effects.md` carries only the shared `System` messages. The answer to
   the Store offer is the fact `StoreAnswer(bool)`, sent by the Holm window (`hub.md`) or by the card (`notch-cards.md`).
9. **A file that cannot be read during a take-over.** SET-030 says the rest is taken over; SET-031 says that if the copy cannot be
   made, nothing is written to the old files. A file that cannot be opened or read cannot be copied, so this document follows
   SET-031 (P2, step 11): everything is shown and works in memory, nothing is saved until the file can be read.
10. **A running Holm that hangs.** SET-007 says that if the running Holm does not react to the wake signal, the second start says
   that Holm is already running. The wake signal of 2.10.1 has no answer, so only a signal that cannot be delivered is seen
   (P1, step 6); a hung Holm that still takes the signal is not reported. The planner confirms this reading (OVL-042: "If waking
   fails").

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
`sync.journal` and backups are not data files. A data file
**exists** only if it is a regular file; an empty `designs/` or `Later/` folder does not count, a set-aside copy alone does. The **start time** is `Mono` 0 of this process, taken first thing in `main`. The
**quiet time** is the first 6 s after it. A **take-over start** finds data files last written by an old Holm (P2, step 1).

| What | Owner | On disk | Lost at the end of the program |
| --- | --- | --- | --- |
| Lock handle on `holm-app.lock` | P1, program crate | the empty lock file (`formats-files.md` 11.1) | handle yes, also after a crash; the file stays |
| Windows: handle of the mutex `Local\Holm.SingleInstance` (conflict 2) | P1, program crate | | yes |
| Wake listener (event `Local\Holm_Wake_<folder tag>`, or Linux socket) | P1; Windows: a thread-pool wait (`platform-windows.md` C.1), Linux: system events thread | Linux: `holm-wake.sock` or the socket in the private fallback folder | yes; the socket file stays and is replaced at the next start |
| Instance state (table *Instance*) | program; the core gets a copy with `Started` | | yes |
| Kind of start: `Unknown`, `New`, `Same`, `NewVersion`, `TakeOver` | disk thread; copy in the core | read from `settings.json` member `Holm3` | yes; decided again at every start |
| Permit state: `PermitState` is exactly `Quiet`, `BackingUp`, `Open`, `Never` | disk thread; the core holds a copy from `PermitChanged` | | yes |
| Backup state (table *Backup*) | disk thread | `backup-before-3.0.0`, `-2`, `-3` …, unfinished `.partial-<12 hex>` | finished folders never; Holm never deletes them |
| Store offer: none, open, answered | core | | yes; asked again at the next `New` start, for `Both` at the next take-over or new-version start |
| Unfinished Store take-over | disk thread | the empty helper file `store-take.pending` in the data folder | no; P2, step 2 finishes it |
| Changes and messages that wait for `Open` | their areas, in memory | | yes, if the permit never opens (conflict 5) |
| Earliest and latest end | P3 | | yes |

## Inputs and outputs

Types as in `events-and-effects.md`; disk answers use the names of `storage.md` (`DiskEvent`, inside the `Data` area). Names
marked *new* are defined by this table and the next (conflict 8).

**Before the core exists** (program crate, plain calls, no events; the trait is `claim`, `listen(sink)`, `unlisten`, `tell`,
`free_space`, and its backend object keeps the lock and the mutex until the process ends): `Instance::claim(folder, restart: bool, developer: bool, retry: bool) -> Claim` (`developer`: a developer data folder is in use;
`retry`: the call comes from `RetryClaim`, and no wake signal is sent) with
`Claim = Owner | Alone | Second(Woken | NoAnswer) | BesideStore | BesideOld | Unsure(reason)`, where `reason` is `NoFolder`,
`Link` or `LockFailed`. `listen(sink: Box<dyn Fn() + Send>) -> Result<()>` calls `sink` once per wake; the program keeps what comes before the main window exists. The self-test makes no claim at all (`ci.md`, part S). The same trait has `tell(title, text)`, which shows
a message with the title "Holm" without any Holm window and returns when it is closed (Windows: a system message box with *OK*; Linux: a desktop
notification, sent over the backend's own short D-Bus connection because no bus thread may exist yet, and a line on standard error, returning at once), and `free_space(folder)` (the function that answers the effect `FreeSpace` for Beam, here called directly), which the program hands
to the disk thread as a function; if it cannot be read, the check of P2, step 6 is skipped and a full disk shows while copying. Messages shown by `tell` are
in the system's language (English if Holm does not have it), because this process reads no setting.

The program creates the disk thread with the claim result (`Unsure` and the self-test mean permit `Never`), the `free_space`
function and the Store place (none while the Store feature is off, one build constant); only the disk thread looks into it. Its first answer, a plain call that the
main thread waits for as it waits for `settings.json` (architecture 3.7), gives the kind, the Store data found, the newest finished
backup, `settings` and the design texts: the content of `Started`.

**Events**

| Event | From | Meaning |
| --- | --- | --- |
| `System::Started` | program | as in `events-and-effects.md` F; carries the instance state, the kind of start, the Store data found (`None`, `OnlyStore`, `Both`, `Unfinished`: `store-take.pending` is there) and the name of the newest finished backup, the one with the highest number, if any, and the loaded `settings` (or why it could not be read), and the design texts (`look.md` S2) if the saved `Design` starts with `custom-` (*new* fields) |
| `Data::Woken` *new* | the `sink` of `listen` | a second start set the wake event or connected to the socket |
| `DiskEvent::PermitChanged(PermitState)` | disk thread | as `storage.md`; `Open` is the signal for saving, sending, sync and tidying. The disk thread raises it by itself once the kind is decided, also when the first state is `Open` (`Same`), and at every change |
| `DiskEvent::KindDecided(StartKind, store_data)` *new* | disk thread | a kind that was `Unknown` at `Started`, or was decided again (`Disk::Rejoin`, a Store copy whose source is gone); `store_data` as in `Started` |
| `DiskEvent::BackupDone(OpId, name)` *new* | disk thread | the backup of this start exists |
| `DiskEvent::BackupFailed(OpId, BackupCause)` *new* | disk thread | `NoSpace` (disk full, quota), `NoRights` (access denied, read-only), `Changed` (a source changed), `Mismatch` (read-back differs), `Other` (every other error, a failed rename and the stop time of P3 included) |
| `DiskEvent::TidyDone(OpId, moved)` *new* | disk thread | the file tidying of P2, step 9 has run; `moved` lists the new paths of moved send-queue files |
| `DiskEvent::StoreTaken(OpId)` / `StoreTakeFailed(OpId, StoreFailure)` *new* | disk thread | answer to `Disk::TakeStoreData`. `StoreFailure` is `Undone` (nothing is changed here), `Unfinished` (`store-take.pending` stays) or `SourceGone` (the Store place holds no data files any more; the marker is removed) (P2, step 2) |
| `System::ClaimResult(OpId, Claim)` *new* | program | answer to `RetryClaim`; only `Owner`, `Alone` or `Unsure` reach the core (P1, step 5) |
| `System::Timer(TimerKey::Data(QuietOver))` *new key* | main loop | start time + 6 s |
| `System::Timer(TimerKey::Data(BackupRetry))` *new key* | main loop | 10 minutes after a failed backup |
| `System::Timer(TimerKey::Data(LockRetry))` *new key* | main loop | 10 minutes after the lock could not be tried |
| `System::Timer(TimerKey::Data(StoreRetry))` *new key* | main loop | 10 minutes after a resumed Store copy failed |
| `System::Ending { reason }` | program | Quit, restart, update, end of the session, `LockLost` (*new*), `NoWindow` (*new*) |
| fact `StoreAnswer(bool)` | Holm window or card | the user's answer to the Store offer; `true` is the Store data |

**Effects**

| Effect | Target | Answer |
| --- | --- | --- |
| `Disk::Backup(OpId)` *new* | Disk | `BackupDone` or `BackupFailed`; the disk thread is `BackingUp` from the moment it takes the effect |
| `Disk::OpenPermit` *new* | Disk | `PermitChanged(Open)`; on a take-over the disk thread ignores it unless its last backup succeeded |
| `Disk::FirstTidy(OpId, send_queue)` *new* | Disk | `TidyDone` |
| `Disk::TakeStoreData(OpId)` *new* | Disk | `StoreTaken` or `StoreTakeFailed` |
| `RetryClaim(OpId)` *new* | program | `ClaimResult`, or `Ending { LockLost }` |
| `Disk::Rejoin` *new* | Disk | every part read again, then `KindDecided` and `PermitChanged` |
| fact `TidyDone(moved)` *new* | heard by `transfer.md` | none; the signal for the send queue |
| fact `OpenWindow(Hub(general))` | heard by `hub.md` | none; the wake answer (OVL-042) |
| `Ui::HideAll` | Ui | none; sent at every `Ending` (P3, step 2) |
| `Log::Error("first", code, cause)`, `Log::Diag("first", what, number)` (`storage.md`) | Log | permit changes, backup failures, the forced end; a text id such as `first.lock-lost` is the `cause` |
| `Exit` | program | carried out by P3, never before the earliest end |

The messages `first.*` of a Holm that runs are part of the `Data` view update and are shown as `storage.md` S6, rule 3 does:
once per cause as a card in the notch (`notch-cards.md`) and as a line at the top of the General page of the Holm window that stays until the cause is
gone (`hub.md`; architecture 9.2). The Store offer is such a card and line with two buttons (P2, step 2); each sends
`StoreAnswer`. Closing the card answers nothing, the line stays. The card kind is `FirstStart` of `notch-cards.md` (one `id`
per cause, `waits` true, button *Close*, which sends `CardDone`); the Store offer is the kind `StoreOffer`.

## Steps

### P1. Am I alone? (SET-007, OVL-041, OVL-042, LNX-035)

1. **Folder.** Find the data folder as `storage.md` S1. On Linux a missing `$XDG_CONFIG_HOME` or `~/.config` is created, then
   `Holm`, each 0700 at creation; a relative path is never used. If the folder cannot be created or opened, the answer is
   `Unsure(NoFolder)`; if the data folder or `settings.json` is a link (`storage.md` S1, step 2), it is `Unsure(Link)` (step 5). In
   both cases the lock is not tried. Links higher up (a linked `~/.config`) are followed.
2. **Lock.** Open `holm-app.lock` exactly as `formats-files.md` 11.1: Windows share mode 0, created if missing; Linux created 0600,
   then `flock(LOCK_EX | LOCK_NB)`. With `--restart` (OVL-043) a try that finds another holder is repeated up to 50 times, 200 ms
   apart; after that the start goes on as a plain start. Between two tries no lock and no mutex is held. Outcomes, checked in this order:

   | Outcome | Windows | Linux | Next |
   | --- | --- | --- | --- |
   | taken | open succeeds | open and `flock` succeed | step 3, then step 7 |
   | another Holm holds it | error 32 (sharing violation) | `EWOULDBLOCK` | step 3 (Store check), then step 6 |
   | the file system has no locks | cannot happen | `flock` gives `ENOLCK`, `EOPNOTSUPP` or `ENOTSUP` | step 4 |
   | anything else (disk full, no rights, read-only, path missing) | every other error | every other error | `Unsure(LockFailed)`, step 5 |

3. **Other kinds of Holm** (Windows). On Linux, and with a developer data folder (so that a developer build runs beside the
   user's own Holm, OVL-053), these checks are skipped: the answer is `Owner` for a taken lock and `Second` for a held one.
   If a process named `Holm` of the Store package family of `formats-files.md` 11.1 runs in this session, the
   answer is `BesideStore`, whether the lock was taken or is held; a lock that was taken is released, step 6. Else, if the lock is
   held by another, the answer is `Second`, step 6. Else, if the mutex `Local\Holm.SingleInstance` of conflict 2 exists, the answer
   is `BesideOld`: the lock is released, step 6. With `--restart` a found mutex counts like a held lock and is tried again within
   the same 50 tries, because the old process may still be ending. Else `Owner`. The name with `.Dev` is never used by new Holm.
4. **No locks on this file system** (Linux). Connect to the wake socket within 500 ms. If somebody accepts, the answer is
   `Second(Woken)`, step 6. With `--restart` an accepted connection is tried again like a held lock (step 2),
   because the process that started this one may still listen. If nobody accepts, the answer is `Alone` (two starts in the same
   instant may both be `Alone`; accepted): Holm is alone and saves as usual (SET-007), and binds the wake
   socket itself (step 7).
5. **`Unsure(reason)`.** First the checks of step 3 for a Store copy and the 1.12.x mutex run (Windows, not with a developer
   data folder; there is no lock to release): a Store copy gives `BesideStore`, step 6. Then, except in a retry, the wake
   signal of step 6 is sent once; if somebody takes it, the answer is `Second(Woken)`, so that no second notch appears. Only
   if nobody takes it does a found mutex give `BesideOld` (a new Holm holds that mutex too, and takes the signal). Else Holm starts, shows the notch, and creates only the wake listener of step 7 (no mutex) if it
   can, so that a later start wakes it (on Linux an old socket file is deleted only after the connect just made was refused;
   another Holm starting in that instant binds after it and replaces ours, accepted). The permit is `Never`: nothing is saved, synced or sent (open-decisions SET-007 (a)).
   - `NoFolder`: every part is `Failed(NoFolder)` (`storage.md` S1), so the notch shows defaults. `LockFailed`: it shows the
     user's data, read only. For both the message is the one of `storage.md` S6 for the data folder, with the path ("Holm can't
     use its data folder."), once.
   - `Link`: `storage.md` S1, step 2 applies: defaults in memory, every part `Failed(Link)`, nothing created or changed behind the
     link, and its message. On Linux the wake socket goes into the private fallback folder of `formats-files.md` 11.2, where a
     second start, which also sees the link, looks for it. If the data folder is a link and there is no usable runtime
     folder, no socket is made and nothing is created behind the link: a second start only ends (`formats-files.md` 11.2).

   For `NoFolder` and `LockFailed`, every 10 minutes (`LockRetry`, armed by the `Data` area when `Started` says `Unsure`, and again after each `ClaimResult(Unsure)`) the core sends
   `RetryClaim`; for `Link` only the next start tries. The program closes its own wake listener (so that it cannot answer itself)
   and runs steps 1 to 4 again with `retry` set (no wake signal for a held lock; the probe of step 4 on a file system
   without locks still connects, so there the other Holm opens Settings once, accepted, and answers `Second(Woken)`):
   - `Owner` or `Alone`: step 7 runs, then `ClaimResult`. The core sends `Disk::Rejoin` (the only way out of `Never`): every part is read again, what changed in
     memory meanwhile is merged as `storage.md` S3, step 14 says, and the kind and permit are set as in P2, step 1, with the quiet
     time counted from the start time, so usually already over.
   - `Unsure`: the listener is opened again, then `ClaimResult`.
   - `Second`, `BesideStore` or `BesideOld`: no wake signal is sent; the program, on a thread of its own, calls `tell`: "Another Holm is running now, so
     this one quits. Changes made here were not saved." (`first.lock-lost`, *proposal*). When it returns, the program sends
     `Ending { LockLost }`, and Holm ends as P3, without saving. Holm never ends silently (OVL-041).
6. **Another Holm.** For `Second` the wake signal is sent (`formats-files.md` 11.2: set the event; or connect and close within
   500 ms). It counts as received when that call succeeds (conflict 10); then nothing is shown. A call that fails is repeated every
   100 ms for 2 s, because the other Holm may be starting and not listen yet, or be ending. Each repeat first tries the lock
   again (not on a file system without locks); a lock that is taken goes on at step 3 as a normal start. With `--restart`
   this covers an old process that is forced to end 10 s after its `Ending`. If it still fails (`NoAnswer`), the message
   `first.already-running`, shown with `tell`: "Holm is already
   running, but it didn't answer." For `BesideStore`: "Holm from the Microsoft Store is already running." For `BesideOld`: "An older
   Holm is already running. Quit it first." (all *proposals*). This process creates no notch, reads no data file and writes no data (only the `error.log` line of a message it shows); it changes no rights either.
   It ends at the earliest end (P3), or when the message is closed, whichever is later, with exit code 0.
7. **Listening.** After `Owner` or `Alone`, also one reached by a retry, the wake listener is created (`formats-files.md` 11.2; Linux deletes an old socket file
   of that name first, safe because nobody else can hold the lock or has just answered). On Windows the program also creates the
   mutex `Local\Holm.SingleInstance` (not with a developer data folder), so that a Holm up to 1.12.x started later shows its own
   message and quits. Each wake becomes `Data::Woken`;
   the core sends the fact `OpenWindow(Hub(general))` on the first group, also when the notch is hidden (OVL-042). Wakes before the main window
   exists are kept and open Settings once. The signal carries no data. If listening fails, Holm runs on and logs it; a later second
   start then shows `first.already-running`. When the program sends `Ending` it calls `unlisten` first, so a start during
   the end of a run is never taken as answered: it gets the lock or shows that message (a signal in the instant before is
   accepted). The self-test sends `Started` with instance `Alone`, and `LockRetry` is armed only for `Unsure`.
8. **No window at all.** If the notch window cannot be made (`overlay-window.md`; on Linux no X server or no `libX11`,
   `platform-linux.md` S.1), the program says so with `tell`: "Holm can't show its window on this computer." and the system's
   reason (`first.no-window`, *proposal*), writes the code `overlay-window.md` names, and sends `Ending { NoWindow }` (the disk thread and the core exist by then; if `Started` was not sent yet, it goes first): the run ends as P3, so saves that are due under an
   open permit are still written, with exit code 1.

### P2. The write permit (SET-030, SET-031, SET-034, SET-035, UPD-028)

1. **Kind of start.** The disk thread reads every part (`storage.md` S3) with no permit. Then:
   - no data file exists: `New`;
   - `settings.json` is `Failed` with a passing cause (busy or no rights, `storage.md`, state *Busy*): `Unknown` for now; the kind
     is decided when the part loads or turns bad, by this same list;
   - `settings.json` is `Loaded` and `Holm3` is the text of this version: `Same`;
   - `settings.json` is `Loaded` and `Holm3` is another valid `MAJOR.MINOR.PATCH`, older or newer: `NewVersion`;
   - any other case with at least one data file (no `Holm3`, not a text, not that form, or `settings.json` missing, or `Failed`
     for good): `TakeOver`.

   The permit starts as `Never` for the self-test (OVL-046) and for `Unsure`, else `Open` for `Same` without an `Unfinished`
   Store copy, and `Quiet` otherwise (`Never` is `Quiet` that only the `Disk::Rejoin` of a late claim leaves (P1, step 5), not a fourth state of architecture 4.4), with
   `QuietOver` armed at start time + 6 s. While the kind is `Unknown` the permit stays `Quiet`. When it is decided the disk thread
   raises `KindDecided`; for `Same` the permit opens at once, for any other kind step 4 applies at `QuietOver`, or at once if that
   has passed. A `Failed` part stays `Failed` whatever the kind (`storage.md` S6).

   **A `settings.json` failed for good** (`architecture.md` 7.5; a passing cause is `Unknown`, above): the kind, the quiet time and the backup go as above and the permit may
   open, but while the part is `Failed` the core sends no save of any part, no tidying, no sync and nothing to friends. When the
   part loads, or after *Start fresh...*, step 9 runs as on a first `Open`. *Start fresh...* is offered only while the permit is
   `Open`; before that the card has only *Try again*.

   The folder `<config root>/WinNotch` and the sign-in entry `WinNotch` are never read or changed (SET-006, WIN-055).
2. **Store data** (Windows, portable build, off until owner check 11, conflict 7). Each time the disk thread sets the kind with a permit that is not `Never` (at the start and at `Disk::Rejoin`) it looks, changing nothing, at the Store place named in SET-035, and reports what it found in `Started` or `KindDecided`.
   - `OnlyStore` (the Store place holds data files, the portable folder none, so the kind is `New`): the offer `first.store-offer`
     appears after `QuietOver`: "Holm found your data from the Microsoft Store version. Use it here?" with *Use it* and *Start new*
     (*proposals*). *Start new*: `Disk::OpenPermit`; once Holm has saved, the folder holds data and the offer does not come back.
   - `Both`, on a `TakeOver` or `NewVersion` start (on others nothing is asked): `first.store-both` appears after `QuietOver`:
     "Holm has data here and from the Microsoft Store version. Which one is to be used? The other stays on this computer."
     with *Use the Store data* and *Keep this data* (*proposals*). *Keep this data*: step 4 follows at once. If the kind is
     decided only after `QuietOver` (it was `Unknown`), the question appears then; no backup starts before the answer.
   - While a question is open the permit stays `Quiet`.
   - *Use it* and *Use the Store data*: `Disk::TakeStoreData`. For `Both` it first makes the checked backup of steps 5 to 7 of
     the data here (no backup, no change). It writes `store-take.pending`, holding the name of that backup folder (empty for
     `OnlyStore`). It deletes each data file here whose path, size and sum are listed in that backup, then copies the Store data files byte for byte with the atomic write of `storage.md` S5, each under a temporary name and renamed, never onto an
     existing name (a file whose name is taken, such as a link that no backup lists, stays as it is and the Store file is left
     out, one `error.log` line `store-skipped`), and removes `store-take.pending` last. So nothing is mixed or overwritten, the Store folder stays
     byte-identical, and a sealed value is copied as bytes. Then the parts are read again and what changed in memory is merged
     as `storage.md` S3, step 14 says; while the question is open no new identity is made. The kind is now `TakeOver`
     (`KindDecided`) and step 4 follows at once.
   - A first copy fails (answer `Undone`; so is a failed backup before the copy, which changed nothing): the files this copy made are removed, the files it deleted are copied back from the backup,
     `store-take.pending` is removed, `first.store-failed` says "Holm couldn't take over the data of the Microsoft Store version.
     Nothing was changed there." (*proposal*), and the question is shown again, with the permit still `Quiet`. The marker is removed only after every step of this undo
     has worked. If one fails (a full disk), the marker stays, the start counts as `Unfinished` from then on (next item: no
     question, the copy is finished, because the user chose it), the answer is `Unfinished` and `first.store-failed` says "Holm couldn't finish taking over
     the data of the Microsoft Store version. It tries again." (*proposal*). The core arms `StoreRetry`.
   - `Unfinished` (a crash or Quit cut the copy off): no question. At `QuietOver` the core sends `Disk::TakeStoreData`, which
     finishes: it deletes what the named backup lists and is still here with the same path, size and sum (nothing if the marker
     names none), and copies the files still missing (an existing name is skipped as above). If the named backup folder is gone,
     it first makes a new one (steps 5 to 7) and writes its name into the marker. step 4 follows after
     `StoreTaken`, so the backup holds the whole copy. If it fails (`Unfinished`, also a failed new backup), nothing is removed,
     `store-take.pending` stays, `first.store-failed` shows once and the core tries again every 10 minutes (`StoreRetry`) and
     at the next start. If the Store place no longer holds data files (also at a first copy), the disk thread removes
     `store-take.pending`; if no data file is left here, it first copies the named backup's files back. It raises
     `KindDecided` (step 1, over what is there now), then `StoreTakeFailed(SourceGone)`: the core shows `first.store-gone`,
     "The data of the Microsoft Store version is no longer there." (*proposal*), arms no retry, and step 4 follows. The named
     backup holds the earlier data.
3. **Quiet.** No data file is created or changed, no helper file removed; only `diag.log` and `error.log` are written, and on Linux
   the rights of direct entries are tightened (`storage.md` S1, step 4; the bytes stay the same). The notch shows the user's design,
   position and content (`architecture.md` 3.7). The relay connects and shows messages (architecture 4.4, step 3; `relay.md` R1 must allow
   this); the inbox position, handled ids and received messages stay in memory. Nearby discovery, phone share and Beam codes are
   off until `Open`. Nothing goes to friends, the account or the user's other computers: no message, reaction, profile, presence answer,
   file offer or call. No account sync, update check, sign-in entry change or clean-up of update left-overs (UPD-035). What the
   user changes waits in memory, in order, for `Open`. A message or reaction shows as not yet sent and goes after `Open`. A call or a
   file offer cannot wait: starting or accepting one says "Holm can't send yet. Try again in a moment." (`first.not-yet`,
   *proposal*). All rules of this step hold in the same way while the permit is `BackingUp` or `Never`: the relay connects and shows messages, and nothing goes out.
4. **Quiet over.** `QuietOver` comes at start time + 6 s. Quitting, a crash or a kill before that leaves every old file
   byte-identical, because no permit existed. (The Store take-over of step 2 needs no permit, also into a folder with data files: it runs only after the quiet time,
   follows the user's answer, adds files, and removes only files of which a checked backup exists.) The backup of steps 5 to 7 writes only its own folder.) `Same` is open already. `New` and `NewVersion`: `Disk::OpenPermit` (no backup; our own updater rolls back the
   same way). `TakeOver`: the permit becomes `BackingUp` and the core sends `Disk::Backup`. `Never` stays.
5. **Is there a backup already?** The disk thread lists the data files with size and SHA-256. For every finished folder
   `backup-before-3.0.0`, `-2`, `-3` … (never a `.partial`), it reads `contents.txt` (`storage.md` S8). If one lists exactly the
   same relative paths, sizes and sums, and each listed copy is there with that size and sum, it is this start's backup: `BackupDone`, nothing is copied, step 9.
6. **Room and copy.** First remove older unfinished folders of the pattern `backup-before-3.0.0.partial-<12 hex>`
   (regular files and folders only, links not followed), so that a half copy left by a full disk does not block the retry. Then,
   if the free space of the volume is less than the sum of the sizes plus 16 MiB, the run fails with `NoSpace` before any byte
   is written. Otherwise create `backup-before-3.0.0.partial-<12 random hex>`, private (0700 on Linux), and copy
   each data file with its relative path, each created private from the first byte (0600 on Linux), opened without following links;
   a link is never copied, is left out of `contents.txt` and of the match of step 5, and gets one `error.log` line
   (`backup-link-skipped`, no path). Sealed content is copied as bytes and stays sealed. Each copy is
   forced to the disk, read back and its SHA-256 compared with the source's.
7. **Check that nothing moved, then finish.** Each source is read again; if its size or SHA-256 differs from step 5, the run fails
   with `Changed`. Then `contents.txt` is written (`storage.md` S8), forced to the disk, the folder synced (Linux), and the folder
   renamed in one step to the first free name of `backup-before-3.0.0`, `-2`, `-3` … up to `-999`; the data folder is synced.
   A rename onto an existing name is never done. A finished backup is never written to, renamed or deleted by Holm. Answer:
   `BackupDone`.
8. **Failed backup.** The permit stays `BackingUp`; no old file is written; the `.partial` folder stays until the next try or the
   tidying of step 9 removes it. The core arms `BackupRetry` on `BackupFailed`. The message `first.backup-failed`, shown once per cause (`storage.md` S6, rule 3; the line shows the latest cause):
   "Holm couldn't make a safety copy of your data (<cause>), so it won't save or send anything yet. It tries again every 10
   minutes." with <cause> "not enough space", "no rights", "a file changed", "the copy didn't match" or "an error" (*proposals*). It goes when a later try works. `BackupRetry`
   starts steps 5 to 7 again every 10 minutes, and once more at `Ending` (P3, step 2).
9. **Open.** On `BackupDone` (on `QuietOver` for `New` and `NewVersion`) the core sends `Disk::OpenPermit`;
   `PermitChanged(Open)` reaches every area. A `Same` start gets it from the disk thread unasked. The core first tidies the values
   it holds, only for parts that are `Loaded`: the friends part (SET-015, `storage.md` S3, step 9) and, on every start that is not `Same` (`storage.md` S3, step 7), `Design` (`instrument` if `InstrumentLook` is true, else `classic`) if it is empty (DSN-003; `look.md` S2). It does not wait between the following writes: they go to
   the disk thread in this order in one list (`events-and-effects.md`, effects rule 3):
   1. on every start that is not `Same`, one `Disk::SaveTogether`: `chats.json` if it has a change waiting (messages before the
      inbox position, architecture 7.7), then `holm3.json`, then `settings.json`, saved even if nothing else changed, with `Holm3`
      = this version as its last member (`formats-files.md` 5.6). A later file is not written if an earlier one failed. On such a
      start `Holm3` goes into no `settings.json` save before the filtered `holm3.json` is written (`Written`); a save made earlier
      goes without it, and the next start is a take-over again. The filtering is that of `storage.md` S8: nothing in `holm3.json`
      is used before `settings.json` is `Loaded`, and then, on a take-over, it is filtered first, also when the kind was
      `Unknown` or the files came from the Store. An absent `holm3.json` counts as `Loaded` and empty. If `holm3.json` is not `Loaded` (busy, no rights, link), the list leaves it out and `settings.json` is saved without `Holm3`,
      so the user's changes are not held back; when `holm3.json` loads in this run, the core filters it and sends one more
      `Disk::SaveTogether` of `holm3.json`, then `settings.json` with `Holm3`. While `settings.json` is `Failed`, this whole
      step waits (step 1: no save of any part) and runs when it loads;
   2. the other saves waiting in memory and those the tidying of the values caused; a plain chat file gets a save too, which seals
      it (SET-016);
   3. `Disk::FirstTidy`, at every start once `Open`, does the work on files only: move the files of the old send queue (SET-021;
      a file already at its new place only gets its entry changed), delete `Later/` folders without an entry, remove helper files by
      their exact names (SET-032) and left-over `.partial` folders of this document's pattern (regular files only, links not
      followed). A step whose part is `Failed` is skipped. Each step can be repeated; a later start finishes what was cut off.
      `TidyDone` is sent also when a step failed.

   Every area starts at `PermitChanged(Open)` (what waited to be sent goes out; account sync and the update check as
   `account-sync.md` and `update.md` say). Only the send queue (SET-021) also waits for the fact `TidyDone(moved)`, which the core
   sends after saving the changed queue entries, so that no file is sent from a path that is being moved. `send_queue` is the
   list of `SendQueue` items of `settings.json` (`formats-files.md` 5.3); `moved` is a list of (item `Id`, new paths).

   The line at the top of the General page shows the full path (data folder and folder name) of the backup of this start or, on a later start, of the newest
   finished one; with none there is no line (`hub.md`).
10. **The way back by hand, and forward again.** The old formats stay (`open-decisions.md` question 9, answer a), so 2.10.1 put back
    by hand reads them. 2.10.1 drops `Holm3` at its first save, so the next start of the new Holm is a `TakeOver` again: steps 3 to 9,
    with a new backup only if the files changed. Waiting messages then show "Not sent" instead of going out by themselves. An old Holm that changed other files
    but never saved `settings.json` leaves `Holm3` in place: that start is `Same` and makes no second backup (architecture 4.4,
    step 10).
11. **What cannot be taken over** (SET-030). A part that is `Failed` keeps its file byte for byte and is told once, as `storage.md`
    S6. A damaged file is copied into the backup like any other, and the other parts are taken over and work. A file that cannot be
    opened or read cannot be copied: the backup fails (step 8), so the other parts are shown and work, but nothing is saved until
    the file can be read (conflict 9). If that file is `settings.json`, the kind stays `Unknown`, no backup is tried yet, and the
    message is that of `storage.md` S6 for the settings.

12. **What stays the same** (SET-030). The new Holm reads and writes the files of 2.10.1 in their own forms (`formats-files.md`,
    `formats-identity.md`) and makes nothing anew at a take-over: the same identity key, friend code, inbox name and safety numbers
    are used, no friend request is sent, and messages that arrived while Holm was closed are delivered once, by the saved inbox
    position and handled ids. A friend who still runs old Holm notices nothing.

13. **A disk worker that dies** (`WorkerDied`, `events-and-effects.md` E). Kind, permit and backup state die with it. The core
    forgets the running `Backup`, `FirstTidy` or `TakeStoreData` (no message), disarms `BackupRetry` and `StoreRetry`, takes
    an open Store question away (card and line; a late `StoreAnswer` is ignored; `KindDecided` brings it back) and sets its
    copy of the permit to `Quiet`, or keeps `Never`. The instance state and `LockRetry` do not change. The program creates the new disk thread with the same inputs as the first, and with the claim
    result of now. On `WorkerBack(Disk)` the core first sends `Disk::Rejoin`, before the unanswered saves: the new thread reads
    every part and sets kind and permit as in step 1 (the quiet time is still counted from the start time) and raises
    `KindDecided` and `PermitChanged`. Then step 4 applies as at a start: `OpenPermit`, or `Backup` (which finds a finished
    backup by step 5), and `FirstTidy` at `Open`. A Store take-over that was running is sent again after `Rejoin`: with the
    marker there it resumes (it is this one sending, not a second one for the `Unfinished` that `KindDecided` reports),
    without it it starts again, and in both cases the backup comes first. At `Ending`, a core that
    has seen no `PermitChanged` since the death sends `Disk::Rejoin` first, then `Backup` (kind `TakeOver`) and `OpenPermit`
    (any kind but `Same`, after the quiet time only), then the saves. It sends neither `Backup` nor `OpenPermit` if a Store
    question was open or a Store take-over was running or unfinished when the thread died or since.

### P3. The end of a run (OVL-052, UPD-034)

1. At the start the program arms P3 with the earliest end = start time + 6 s.
2. `Ending` (Quit, restart, update, end of the session, `LockLost`) makes the notch and every window go at once (`Ui::HideAll`), and
   the areas return their last effects (`events-and-effects.md` F): with `Open` the pending saves; with `BackingUp` (not at the end of a
   session) `Disk::Backup`, then `Disk::OpenPermit`, then the pending saves (among them the `Holm3` save of P2, step 9.1), in this order in
   one list; the disk thread ignores
   `OpenPermit` after a failed backup, and without a permit it writes no save. The value tidying of P2, step 9 is done before
   these saves as at `Open`, so the filtered `holm3.json` and a `Design` written by DSN-003 are among them; no `FirstTidy` is
   sent. With `Quiet` or `Never` there are no saves. The program calls `unlisten` before it sends `Ending` (P1, step 7). P3 arms the latest end = now + 10 s.
3. When `Exit` arrives (the disk queue empty, the sockets closed), P3 ends the process at the earliest end, or at once if that has
   passed. P3 starts no process. For a restart asked by the user, `look.md` S7 has already started the new process with
   `--restart`: the program carries out `Program::StartSuccessor(OpId)` before `Ending` and answers it with
   `SuccessorStarted { op, ok }`. An update needs nothing started here: its helper already runs (`update.md` C.9).
4. If the latest end comes first, P3 writes one line to `error.log` (area `first`, cause `forced-end`) and ends the process with the exit code the run was ending with (0, or 1 after `NoWindow`). A file in the middle of its write is either the old or the new one (`storage.md` S5). At `Ending` P3 also sets a
   shared stop time, `Ending` + 7 s, which a running or queued backup checks between files and after each 1 MiB; past it the backup fails (`Other`; no message, the windows are gone), so the saves have 3 s. Its `.partial` folder is removed by the next try or at the next `Open`.
5. Exceptions to the earliest end: the system ends the session (Windows shutdown or sign-out), and the self-test. Then only the
   latest end counts. A system that gives less than 10 s ends the process itself; the saves come first in the queue, and every
   file stays whole (`storage.md` S5).
6. A panic on the main thread shows the message of `architecture.md` 9.4; the process stays while it is open (*Restart* starts
   with `--restart`). If it is closed inside the quiet time, the process ends at the earliest end. A panic in a worker is caught (`events-and-effects.md` E).
7. The lock, the mutex and the wake listener end with the process, also after the forced end or a crash, so a start right after
   finds the lock free at the latest 10 s after Quit.

### State table: Instance (P1)

| State \ event | lock taken | lock held by other | no locks on file system | other failure | Store copy or 1.12.x runs | wake arrives | `LockRetry` | 6 s since start | `Ending` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Locking | step 3 → `Owner` | step 3 → `Second` or `BesideStore` (with `--restart` try again) | probe: answered → `Second`, not → `Alone` | → `Unsure`, message | after the lock: → `BesideStore` / `BesideOld` | kept until the window exists | not armed | nothing (with `--restart` the tries can take 10 s; nothing is written meanwhile) | cannot happen: no core yet |
| `Owner` | cannot happen: held | cannot happen | cannot happen | cannot happen | cannot happen: checked once | open Settings | not armed | nothing | P3 |
| `Alone` | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | open Settings | not armed | nothing | P3 |
| `Unsure` | at a retry: `Owner`, `Disk::Rejoin` | at a retry: say `first.lock-lost`, end, reason `LockLost` | at a retry: probe; `Alone`, or as *held by other* | at a retry: stay, next try in 10 min | at a retry: as *held by other* | open Settings | `RetryClaim` (not for `Link`) | nothing | P3, nothing written |
| `Second` | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen: not listening | not armed | end; if a message is open, when it is closed | end at the earliest end |
| `BesideStore` / `BesideOld` | cannot happen | cannot happen | cannot happen | cannot happen | stays | cannot happen: not listening | not armed | end; if a message is open, when it is closed | end at the earliest end |

### State table: Permit (P2)

| State \ event | `QuietOver` | `BackupDone` | `BackupFailed` | `BackupRetry` | a save is due | something to send | `StoreAnswer` | lock taken late | `Ending` | crash or kill |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Never` | stays | cannot happen | cannot happen | not armed | kept in memory, lost at the end | relay messages shown; nothing sent | cannot happen | → by kind (P2, step 1) | nothing written; P3 | old files byte-identical |
| `Quiet` | by kind (P2, step 4); kind `Unknown` or Store offer open: stays; `Unfinished`: `Disk::TakeStoreData` | cannot happen | cannot happen | not armed | kept in memory | kept in memory | *Start new*: → `Open`; *Keep this data*: by kind; Store data: copy, then by kind; copy failed: ask again | cannot happen | nothing written; P3 | old files byte-identical |
| `BackingUp` | cannot happen: comes once | → `Open`, step 9 | stays, message once, retry armed | steps 5 to 7 again | kept in memory | kept in memory | cannot happen | cannot happen | backup, `OpenPermit`, saves (P3, step 2); P3 | old files byte-identical; a `.partial` may stay |
| `Open` | cannot happen (`Same`: not armed) | cannot happen | cannot happen | not armed | written (`storage.md` S5) | sent | cannot happen | cannot happen | pending saves written; P3 | files whole (`storage.md` S5) |

The other events of the permit's life:

| State \ event | `KindDecided` | `StoreTaken` | `StoreTakeFailed` | `StoreRetry` | `TidyDone` |
| --- | --- | --- | --- | --- | --- |
| `Never` | stays | cannot happen | cannot happen | not armed | cannot happen |
| `Quiet` | `Same` without `Unfinished`: → `Open`; else, once `QuietOver` passed, the Store step of P2, step 2 if one is due, else step 4 | kind `TakeOver`, step 4 | `Undone`: ask again; `Unfinished`: stays, retry armed; `SourceGone`: message, step 4 | `Disk::TakeStoreData` | cannot happen |
| `BackingUp` | cannot happen: decided before | cannot happen | cannot happen | not armed | cannot happen |
| `Open` | cannot happen | cannot happen | cannot happen | not armed | save entries, fact `TidyDone` |

The death of the disk thread and its return (P2, step 13) in each state:

| State \ event | `WorkerDied(Disk)` | `WorkerBack(Disk)` |
| --- | --- | --- |
| `Never` | stays; running work forgotten | `Disk::Rejoin`; stays `Never` |
| `Quiet` | stays; Store question and Store retry withdrawn | `Disk::Rejoin`, then by `KindDecided` |
| `BackingUp` | → `Quiet`; backup forgotten, `BackupRetry` disarmed | `Disk::Rejoin`, then by `KindDecided` |
| `Open` | → `Quiet`; tidying forgotten | `Disk::Rejoin`, then by `KindDecided` |

### State table: Backup (P2, steps 5 to 8)

| State \ event | `Disk::Backup` | a finished backup matches | none matches, room enough | not enough room | copy, read-back and sources agree | a write, read-back or source check fails | `Ending` | crash |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `NotNeeded` | → `Checking` | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | nothing | nothing |
| `Checking` | cannot happen | → `Done(name)` | → `Copying` | → `Failed(NoSpace)` | cannot happen | → `Failed(cause)` | finish the check | nothing |
| `Copying` | cannot happen | cannot happen | cannot happen | cannot happen | rename → `Done(name)` | → `Failed(cause)`, `.partial` stays | finish, or stop at 7 s after `Ending` | `.partial` stays; never taken for a backup |
| `Done(name)` | → `Checking` (the data may have changed: a Store copy) | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | nothing | folder stays |
| `Failed(cause)` | → `Checking` | cannot happen | cannot happen | cannot happen | cannot happen | cannot happen | one more try (not at the end of a session) | nothing |

`Disk::Backup`, and the backup that `Disk::TakeStoreData` makes itself, run from any idle state and always give a result.
The first is answered by `BackupDone` or `BackupFailed`; the second stays inside the take-over (the permit stays `Quiet`, a
failure is its `StoreTakeFailed`). A dead disk thread puts this table back to `NotNeeded`.

## When something goes wrong

| Step | What fails | What the user sees (texts are *proposals*, conflict 3) | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| P1.1 | `~/.config` or the data folder cannot be made (LNX-035) | notch with defaults, the data folder message of `storage.md` S6 naming the folder | nothing written | every 10 minutes, and at the next start |
| P1.1 | the data folder is a link | the message of `storage.md` S1, step 2 | everything behind the link | at the next start |
| P1.2 | lock fails for a reason other than another Holm | notch with the user's data, the data folder message of `storage.md` S6 | all files; changes in memory only | every 10 minutes |
| P1.3 | Store copy or Holm 1.12.x runs | `first.already-running` (Store or older text) | all files; this process writes nothing | at the next start |
| P1.6 | the wake signal cannot be delivered | `first.already-running` | all files | at the next start |
| P1.7 | wake listener cannot be made | nothing; one `diag.log` line | | at the next start |
| P1.8 | the notch window cannot be made (two tries, `overlay-window.md` step 2) | `first.no-window`, then Holm ends | all files; only saves already due under an open permit | at the next start |
| P2.1 | a part fails to read | `storage.md` S6 | the file, byte for byte | as `storage.md` S3 |
| P2.2 | first Store copy fails | `first.store-failed`, then the question again (if the undo fails too: no question, the copy is finished later) | Store folder unchanged; portable folder as before | when the user chooses it again, or at the next start |
| P2.2 | resumed Store copy fails | `first.store-failed` once | Store folder unchanged; copied files stay | every 10 minutes and at the next start |
| P2.2 | the Store data is gone before the copy is complete | `first.store-gone` | what is here, or the backup's files if nothing is; the named backup | not tried again |
| P2.2 | the user does not answer the Store question | the line on General stays; nothing is saved | both folders untouched | asked until answered |
| P2.3–4 | Quit, crash, kill or panic in the quiet time | the notch goes at once | every old file byte-identical | the next start is again the same kind |
| P2.3 | a friend writes in the quiet time | the message shows | the inbox position is not saved, so a restored 2.10.1 reads it again | by the old Holm after a rollback |
| P2.6–7 | no room, no rights, a file in use, read-back differs, a source changed, the rename fails | `first.backup-failed` with the cause, once | every old file byte-identical; changes in memory only (conflict 5) | every 10 minutes and at the end |
| P2.9 | the first save fails | as `storage.md` S5 | the old file | as `storage.md` |
| P2.9 | a tidying step fails | nothing new; logged | the file it worked on, whole | at the next start |
| P3.4 | something keeps the process alive | nothing; the process is gone | files whole | |

None of these ends the process before 6 s, and none ends it silently: a second start always ends with Settings opened in the other
Holm or with a message. Error codes: none of these is a transfer, stream or call error, so no code of `storage.md` S10 is shown.
`error.log` gets the causes `lock-unsure` (in practice only for `LockFailed`: while the folder is a link or unusable no log is
written, `storage.md` S1), `wake-failed` (`NoAnswer`), `beside-store`, `beside-old`, `backup-failed`, `backup-link-skipped`,
`store-skipped`, `forced-end` and `first.lock-lost`, each with area `first`, code `-` and no path or name (`storage.md` S9).
A wake listener that cannot be made is a `diag.log` line only.

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Quiet time and earliest end | 6 s from the start time | UPD-027: the old updater looks after 5 s; one second of margin |
| Latest end | 10 s after `Ending` | OVL-052, UPD-034; well inside the update helper's 90 s |
| Backup work after `Ending` | 7 s | leaves 3 s of the 10 s for the saves |
| Restart lock tries | 50, 200 ms apart (10 s), then the 2 s of the next rows, each repeat with a lock try | OVL-043; 12 s is longer than the latest end |
| Wake connect on Linux | 500 ms | OVL-042, `formats-files.md` 11.2 |
| Wake repeated while it fails | every 100 ms for 2 s | *proposal*: longer than the other Holm needs to start listening |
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
CI's reference job (`ci.md`). A developer data folder skips the Store and mutex checks (P1, step 3), so T9 and T10 call
`Instance::claim` with `developer = false` on the temporary folder, and their program part (message, 6 s) runs with a
scripted `Instance`; on a throwaway CI account without Holm data a release build may run them end to end. The core parts (kinds of start, the three state tables, the order of P2 step 9) are tested without a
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
| T25 `settings.json` of the same version locked for 10 s at the start | no backup, `holm3.json` not filtered, permit `Open` once read | no |
| T26 Kill in the middle of the Store copy, start again | SET-035: every file arrives, Store folder unchanged | no |
| T27 Take-over with a failing backup, then room made, then Quit | backup, then saves; next start `Same` or take-over, never a write without a backup | no |
| T28 Take-over, a relay note in the quiet time, kill between the saves of P2, step 9.1 | SET-034: the position is never saved without the message | local relay only |
| T29 `holm3.json` busy at `Open` on a take-over, settings changed, restart | no `Holm3` before the filtered `holm3.json` | no |
| T30 `Both`, each answer, with a kill inside the Store copy | SET-035: never a mix; the data replaced is in a backup | no |
| T24 Quit at second 1 | UPD-027 with P3: alive until 6 s, gone after | both |

## Not in this document

- File layouts, the lock and wake bytes, `Holm3`: `formats-files.md`. Reading parts, atomic writes, set-aside copies, the backup list
  `contents.txt`, `holm3.json`: `storage.md`.
- The 6 s rule itself, what the old updater checks, our own updater's rollback, left-overs of updates (UPD-027, UPD-035): `update.md`.
- When the relay, sync and sending start after `Open`: `relay.md`, `account-sync.md`, `chat.md`.
- The "Restart now" banner and `--restart` as the user sees them (OVL-043): `look.md` (design and accent) and `hub.md` (language);
  only the lock wait is here. Where the backup is shown on the Holm window: `hub.md`. The self-test (OVL-046): `ci.md`; it never gets a permit.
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
- Where the `first.*` lines stand: the General page, which is the page of that part (`hub.md`, *Data lines*); no data page is
  added (fewest parts).
- An answer from the running Holm to the wake signal: 2.10.1 sends none (conflict 10).
- Left open: conflicts 1 to 10 at the top.
