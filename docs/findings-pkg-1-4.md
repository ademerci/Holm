# Findings of package 1.4 (first start)

Builder of `feature/rust-pkg-1-4`. Built from `docs/design/first-start.md` only.

## Built

- `holm-data::first`: kind of start (P2, step 1), first permit and the disk thread's `Permit` (`OpenPermit` ignored on a
  take-over without a good backup, never out of `Never`), the data-file list of `storage.md` S8, the checked backup of
  steps 5 to 7 (match of an existing backup by `contents.txt`, free-space check, private `.partial` copy, read-back, source
  check, `contents.txt`, rename to the first free `backup-before-3.0.0`, `-2` … `-999`, stop time between blocks), removal
  of left-over `.partial` folders, the newest finished backup. Tests T14, T15, T16, T18, T21 (disk part), links (Linux).
- `holm-core` area `Data`: the permit copy and the tables *Permit* (rows `Never`, `Quiet`, `BackingUp`, `Open`) and the
  death/return table, `QuietOver`, `BackupRetry`, `LockRetry` / `RetryClaim` / `ClaimResult`, the wake answer, `Ending`
  (P3, step 2 and P2, step 13). Facts `OpenSettings` (Hub), `PermitOpen` (every area that sends), `TidyDone` (Beam).

## Gaps for the planner

1. **`System::Started` has no fields.** The doc says `Started` carries instance, kind, Store data, newest backup, settings
   and design texts. Changing the unit variant breaks every area and package that matches it; this package added the
   stand-in event `Data::Began { kind, permit, retry_claim, newest_backup }` instead. The planner decides whether
   `Started` gets a struct (then `Began` goes).
2. **P1 `Instance` and P3 `Reaper` are not in `holm-core`/`holm-data`.** The trait lives in `holm-platform`, the backends in
   the two platform crates and the reaper and `tell` in the program crate `holm`. Package 1.4 owns only `holm-core` and
   `holm-data` (waves.md), so T1–T13, T23, T24 are not built. They need a package that owns `holm-platform*` and `holm`.
3. **Disk thread wiring.** There is no disk thread on `feature/rust-app` yet; `holm_data::first` gives the functions
   (`backup`, `Permit`, `decide_kind`, `remove_partials`) and the core sends `Disk::Backup/OpenPermit/FirstTidy/Rejoin`, but
   nobody carries them out. `FirstTidy` itself (moving the send queue, `Later/` without entry, helper files) needs the
   settings model of `transfer.md`; only the `.partial` removal is built.
4. **Store take-over (SET-035, P2 step 2)** is off until owner check 11; not built (`StoreTaken`, `StoreRetry`, `StoreAnswer`).
5. **Value tidying and the `Holm3` save order at `Open` (P2, step 9.1/9.2)** belong to the owners of `settings.json`,
   `chats.json` and `holm3.json` values; the core here only raises `PermitOpen`. The `first.*` texts are held as
   `data::Notice` but no view shows them yet (`hub.md`, `notch-cards.md`).
6. **Rename without replace.** `std::fs::rename` is used after a free-name check; on Linux an empty folder made in between
   under that name could be replaced. `renameat2(RENAME_NOREPLACE)` needs `libc`, which `holm-data` may not use
   (`crates.md`). Marked `shortcut:` in the code.
7. **Tests not built here (reviewer 1).** T17 (put the backup back, run 2.10.1, compare self-test pictures) and T19
   (fixture of each system, every item equal to what 2.10.1 showed) need the CI reference data of the old version; T20
   needs `chat.md` and a local test relay; T22 waits for the Store take-over (gap 4). None of them is in this branch.
