# Findings of package 1.2d (Windows backend, group 4 of 4)

Group 4 is the last quarter of `platform-windows.md` section C by order: C.24 to C.30 (C.25 was already an accepted
no-op). Gaps for the planner; where a rule was missing the code takes the narrower reading and says so.

1. **No trait names the plain functions of C.24, C.28 and C.29.** `Plain` of 1.1 has no `foreign_rows`, `Proxy`
   `lookup`, `locale`, `offset_at`, `mono_now`, process `info` or `run`. They are inherent methods of `WindowsPlatform`
   (`foreign_rows`, `proxy_lookup`, `locale`, `offset_at`, `mono_now`, `process_info`, `run_process`) until the owner of
   `holm-platform` adds them with a Linux side.
2. **`Cell` and `ForeignError` live in this crate** (`pure::sqlite`), as `holm-platform` has none. A real number in a
   column is answered as its text (the doc's `Cell` has no real).
3. **`ProxyAnswer`.** `holm-net` owns `ProxyAnswer { Direct, Proxies(Vec<Proxy>) }`, out of reach of this crate's layer
   (crates.md: base, platform). The backend answers its own `pure::proxy::ProxyAnswer { Direct, Via(Vec<"host:port">) }`;
   `holm` maps it. The automatic lookup (WPAD/script) has no CI test: it would ask the network.
4. **Drag and drop (C.27) is pure only.** `RegisterDragDrop` needs the notch window of C.2 (group 1) and
   `IDropTarget`/`IDropSource`/`IDataObject` COM objects (`windows` `implement`, which pulls `windows-implement` not in
   O1). Built and tested: the effect decision (copy only for files, never during Holm's own drag) and `taken`. Also
   `DropDone` of 1.1 carries `taken: bool`; the doc says `taken` is a list of paths.
5. **`mono_now` counts from the system's start**, not the program's (`Mono` says "since the start of the program"); the
   caller subtracts its start value.
6. **File dialogs have no owner window** yet (`WindowId::Hub` is built by the overlay part); the dialog is unowned.
   Not testable on CI (it waits for a user); the filter table is tested.
7. **`WorkerId` has no name for the dialog thread**; it is spawned as `WorkerId::Job` through `Threads`.
8. **`Want(Screenshots)` needs `ScreenPicture`** (the topic's capability, C.13, group 3). Until that is `Available`
   the call answers `Unsupported` (A.4); the real test turns it on by hand.
9. **Screenshots folder missing at the start:** Windows may not know `FOLDERID_Screenshots` until it exists; then
   `%USERPROFILE%\Pictures\Screenshots` is watched through its parent.
10. **T53** (release page text) belongs to `ci.md`, not this crate. **T55** needs `session_done()` (findings-pkg-1-2.md 7).

11. **deny fails on `windows-link` twice (blocks the merge).** `holm-net` now names `socket2` 0.6, which pulls
    `windows-sys` 0.61 and `windows-link` 0.2.1; this crate names `windows` 0.101.0 (O1), which pulls `windows-link`
    0.101.0. Every branch carrying both fails `cargo deny` (`duplicate`); it is not caused by group 4's code. Not
    skipped here (a twice-allowed row needs the planner's word). Choices: a `windows-link` row pulled in by `socket2`
    in the twice-allowed table, or a `windows` version of the 0.2 `windows-link` line in O1. (Reviewer: `socket2`
    0.5 alone does not help: `rustls-platform-verifier` on Windows also pulls `windows-sys` 0.61 and `windows-link`
    0.2.1, so the row would then name both.)

    **Resolved (round 4):** the planner added the `windows-link` D1 row (crates.md) and `deny.toml` skips exactly
    `windows-link@0.2.1`; merged from `feature/rust-app`, `multiple-versions` stays on deny.

## Done

- C.24 `foreign_rows`: `winsqlite3.dll` from System32 only, `mode=ro` URI with escaped name, links and missing files
  refused before opening, busy timeout 500 ms, key bound as parameter, 64 KiB value limit (T51, T52 real; URI pure).
- C.26 folder watches on the system events thread (overlapped `ReadDirectoryChangesW`, the loop now waits with
  `MsgWaitForMultipleObjectsEx`), parent watch for a missing folder, lost-batch relisting, Downloads and Screenshots
  events (pure record parser and event table on both systems; real test in temp folders); `ReadFileFacts`.
- C.28 proxy lookup (WinHTTP, fixed text and bypass pure-tested), `locale`, `offset_at`, `mono_now` (real test).
- C.29 process `info` and `run` in a kill-on-close job object, no window, input closed, output capped (T54 real;
  command-line quoting pure).
- C.30 `PickFiles`, `PickDesignFile`, `PickCodeFile`, `PickProgram`; `FileChooser` moved to `BUILT`.

## Not done

C.27's COM part (finding 4); T49 and T48 stay manual.
