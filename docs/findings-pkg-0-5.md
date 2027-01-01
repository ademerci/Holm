# Findings of package 0.5 (storage)

Gaps and readings of `storage.md` and `formats-files.md` that the builder did not guess. Each waits for the planner.

## Built (`holm-data`, two files in `holm-base`)

- File rules: links (Windows reparse points, Linux symlinks) checked on the handle, private creation, error kinds
  (`DiskFull` from `ERROR_DISK_FULL`/`ERROR_HANDLE_DISK_FULL`/`ENOSPC`/`EDQUOT`).
- S3 steps 1 to 4: one read without following links, type and size on the handle, `Missing`/`Got`/`Failed`.
- S5 steps 2 to 7: atomic write with `<name>.<12 hex>.tmp`, `sync_all`, the *last seen* SHA-256 check (`Changed`), the
  sealed-helper re-check hook, the size limit (`TooLarge`), Windows retry every 100 ms for 2 s around the handed-in rename,
  `fsync` of the folder on Linux.
- S5 helper files: the exact patterns and the sweep (SET-032).
- S6 rule 5: set-aside copies, their names (`totp.json.unreadable` first), copy never move, read back and compared.
- S7 and `formats-files.md` 4: the `SystemSeal` trait (Windows seal handed in), the Linux `secret.key` checks and its
  creation with `link(2)`; `totp.json` envelope; 4.4 texts. Vectors S1, S2, A2, A3, T1, G1 are tests.
- S9: the logger (only `&'static str`, numbers, `ErrorCode`; one lock; one write per line; 512 KiB plus `.1`; `diag.on`).
- `settings.json`: F1 as data, the type table of 5.2 and 5.3, wrong type = defaulted member or `Damaged` for the
  critical members, `Scale` (F4), the writer that keeps raw text and order, adds missing F1 members in place, never
  writes `Scale`, puts `Holm3` last. S3 step 8 clamps for width, sizes, bounce and position.
- S1: folder choice by build kind (SET-028), `HOLM_DEV_TOP`, Linux place, link refusal, private creation, rights
  tightening (SET-001); temporary-folder purposes and `Later/` ids.
- `holm-base`: `ErrorCode` with the nine codes of SET-023 (S10) and the S11 checks (dangerous files, links that open,
  paths to show, app ids). Written in `holm-base` because S10 and S11 name it; package 0.2's crate, no other file changed.

## Not built, needs another package or a decision

1. **The disk thread** (effects and events of *Inputs and outputs*, S4 due times, retry timers, `SaveTogether`, `Flush`,
   the write permit) needs the message types of `events-and-effects.md` (package 0.3) and the permit of
   `first-start.md` (package 1.4). The functions above are its pieces; the thread is not written.
2. **S10 mapping function** is in `holm-wire` and maps `TransferError` and the stream and call errors, which do not
   exist yet (packages 2.5, 2.6). Only `ErrorCode` is built.
3. **S12** (addresses from others) is built by package 0.6 in `holm-net` (`dialler/addr.rs`); not built twice here.
4. **Typed parts**: `chats.json` (6), `account.json` (7), TOTP entries and tidying (8), `achievements.json` (9),
   `holm3.json` and `sync.journal` (S8), the friends tidying (S3 step 9), the merge of S3 steps 14 and 15. Their
   meaning is owned by `chat.md`, `account-sync.md`, `tools-outside.md`, `hub.md` and `friends.md`; this package gives
   the generic `Doc` they build on. Asked: which package writes each typed part.
5. **S3 step 8** for `HotKeyCombo` (OVL-039 rules), start page lists (`hub.md` S6.6), `Language`, `Monitor`,
   `SearchEngine` and `Design` need those documents' lists; not built.
6. **SET-013 "16 processes"** is tested with 16 threads in one process (`link(2)` behaves the same); a test with child
   processes needs a helper binary. **Linux `euid`** is read as the owner of `/proc/self`, because no crate row gives
   `geteuid` to `holm-data` (no `libc`/`rustix` in O1). **Rename without overwrite** on file systems without hard links
   is check-then-rename (marked `shortcut:` in the code), for the same reason.
7. **`O_NOFOLLOW`** is a constant per architecture in `fsx.rs` (no `libc`); x86, x86_64 use `0o400000`, other Linux
   `0o100000`.
8. **Tests that need the program or CI jobs** (self-test SET-004, reference data SET-013/S3, kill and power-cut tests
   SET-032, the planted fake real folder SET-029, the design picture test SET-026, the matrix SET-033) are not written.
