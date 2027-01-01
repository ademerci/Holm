# Findings of package 1.2a (Windows backend, group 1 of 4)

Group 1 owns section A, section B and the first quarter of section C of `platform-windows.md`: C.1 to C.8 (30 items
split 8, 8, 7, 7). It continues `docs/findings-pkg-1-2.md`; the findings there still hold.

## Gaps for the planner

1. **C.1 has no trait to build against.** `first-start.md` names `Instance::claim/listen/unlisten/tell/free_space` and a
   `Claim` type "in `holm-platform`", but `holm-platform` has neither (only the capability name `Instance`). The folder
   tag of the wake event needs the case-folding table of `formats-files.md` (SHA-256 `2614df9c…`), which is not in the
   repository. Not built; needs the trait (owner 1.1) and the table as a file (owner 0.x, `formats-files.md`).
2. **Solved (round 5): `ScreensChanged`.** The variant exists now. It is sent at `Want(Front)` (D) and, while wanted, on
   `WM_DISPLAYCHANGE`, `WM_DPICHANGED` and `WM_SETTINGCHANGE` of window *H* when the list changed; the notch's subclass
   (C.2) is not needed for it.
3. **Solved (round 5): volume notices.** `IMMNotificationClient` and `RegisterControlChangeNotify` are registered on the
   system events thread while `Volume` is wanted; outside changes send `Volume` (`Outside`), Holm's own (its context GUID)
   are dropped, a new default for *multimedia* moves the notice and sends `Volume` (`Read`) and `OutputsChanged`, a device
   added, removed or changed sends `OutputsChanged` if the list changed. Still open: the outside `MicMuted` notice on the
   capture device, which belongs to the `Privacy` topic (C.17, another group); T17 stays manual.
4. **C.2 `attach` is not in the trait.** C.2 says the program hands the raw handle through
   `attach(WindowId, WindowKind, handle, owner)`; `OverlayWindow` of 1.1 has `create`, no `attach`. Without a notch handle
   `CheckFront` uses the primary monitor for the notch's and reports `covers_notch = true` (C.3: a notch rectangle that
   cannot be read is covered). `Raise` stays `Missing`, so the core does not call `CheckFront` yet.
5. **Solved (round 6): `ChooseOutput` and per-app volume** (C.6). `ChooseOutput` declares the policy interface with a
   raw table (slot 3 + 10 is `SetDefaultEndpoint`), reads the three old defaults, sets console, multimedia, communications
   and sets back the ones already changed when one fails (`pure::audio::choose`, T18 as a pure test with scripted
   answers); an interface that cannot be made turns the capability to `Missing("system refuses")`. Per-app volume:
   `IAudioSessionManager2` of the default render device for *multimedia*, the session notice, one listing, a notice per
   session; a burst is read once 150 ms after the last; a new default re-registers (MED-016); `SetAppVolume`/`SetAppMute`
   set every session of the row with Holm's context and answer the rows read again. Icon: the program file's icon at
   32 px (`PrivateExtractIconsW`). Real test `c6_app_volume_and_choose_output`; T19's "all move" stays manual.

6. **Solved (round 4): `cargo deny` refused two `windows-link` versions.** After merging `feature/rust-app`, `windows` 0.101.0 (O1,
   this crate) brings `windows-link` 0.101.0, while `windows-sys` 0.61.2 (through `socket2` and
   `rustls-platform-verifier` of `holm-net`) brings `windows-link` 0.2.1. This already happens with the branch of package 1.2
   as it was, before any change of this group. D1 has no `windows-link` row, and a row (with its `skip` in `deny.toml`)
   needs the planner's word, so neither was added. The planner added the D1 row and the one `skip` of `windows-link@0.2.1`
   on `feature/rust-app`; merged here, `multiple-versions` stays "deny".
7. **B.1 waits on messages only, not on an effect-queue event.** The core's asks reach the thread as posted `SYNC`/`RUN`
   messages, which the same `MsgWaitForMultipleObjectsEx` wakes for; a separate event would add nothing. Say if the
   event is wanted anyway.
8. **`t12_clipboard` fails on this desktop** (also without this round's change): the write answers `None` while another
   program holds the clipboard. CI's runners decide.

9. **Caps Lock is read through the front window's input (C.4, T14).** `GetKeyState` on the system events thread answers
   from that thread's own input state, which no keyboard input reaches, so it never saw the new toggle. The read joins
   the front window's thread for a moment (`AttachThreadInput`). That thread takes the key in when it runs: on a loaded
   machine 60 ms can be too early, and the read gives the old state. The doc could say how the state is read; a later
   read or a second one is the planner's choice.
10. **`windows-core`'s `implement` macro is not used.** Turning on its `proc-macros` brings `windows-implement` 0.101,
    which needs `syn` 2 while the tree has `syn` 3: `cargo deny` refuses the second `syn`. The COM callbacks of C.6 are
    static objects with hand-made tables (no reference count, they live for the whole run). The O1 row of
    `windows-core` is therefore unused by this crate.
11. **Loudness has no bounded queue of 4 (C.7).** The values go straight to the event sender, marked `shortcut:`; the
    queue needs the core's channel (holm-platform findings 4).
12. **`RaisePlayer` for Store apps (C.8).** `ActivateApplication` is not built; a Store app is matched by its window
    only, and `can_raise` is true only when such a window is there (marked `shortcut:`).
13. **Not tested on a real system:** the click poll after a refused mouse hook (a refusal cannot be forced), T15 (blocked
    main thread timing), T14's panic in the procedure (the procedure catches it and passes the key, no test injects a
    panic), T19 and T20's manual parts (pause ends loopback, 20 MB cover, manager missing at start).

## Done

- C.3: `Want(Front)` sends `ReducedMotion` (first time and on change) and `FrontWindow`; `CheckFront` computes the front
  window (program by process id and creation time, maximized, fullscreen rule, same monitor) and sends it only on change;
  `screens()` lists monitors. Pure: `Last<T>`. Real test `c3_front_window_and_screens`.
- C.6: default render volume and mute (Holm's own event-context GUID), outputs named, kinded, sorted and marked
  (`pure/audio.rs`, tested on both systems), microphone mute on *console* and *communications*, both always tried.
  Real test `c6_volume_outputs_and_mic` (works with and without a sound device; writes back the values it read).
- Capabilities `Screens`, `FrontWindow`, `Volume`, `MicMute` moved to `BUILT`.

- B.1 (round 4): the system events thread waits with `MsgWaitForMultipleObjectsEx` on its message queue, up to 64
  handles (`sys::on_handle`/`stop_handle`) and the earliest due time (`sys::after`), no timeout when nothing is due;
  `on_system` runs a job on that thread. Pure: `wait::timeout` (both systems). Real test `b1_handle_and_timer_wait`.
  No user of the handles yet (C.6 notices, C.17, C.18), marked `shortcut:`.

- Round 5, C.4 and B.3: the input hook thread (`win/hook.rs`): `WH_KEYBOARD_LL` for `Want(CapsLock)`, `TakeKeys` and
  `GrabEscape`, `WH_MOUSE_LL` for `WatchClicks`; started when a cause appears, ended by itself when none is left and no
  press is taken; above-normal priority; desktop switch, unlock and resume clear the marks; a refused mouse hook polls
  both buttons every 35 ms with `ClickWatch` `Limited("clicks by poll")`. Pure: `keys::decide` (existing). Real test
  `c4_hooks` (taken play/pause and its repeat, Escape, Caps Lock twice so it ends as it was, the thread ends).
- Round 5, C.6 notices (finding 3) with `c6_volume_outputs_and_mic` extended: outputs at the start, own change not
  reported, an outside notice reported once, nothing after the topic goes.
- Round 5, C.7: the loopback thread (`win/loopback.rs`), float 32 and integer 16 only, one RMS per 10 ms block, 0 for a
  stretch without packets, a new default followed within 1.5 s, `LoudnessLost` and retries 0.5 s, 1 s ... 5 s. Pure:
  `loudness.rs` (formats, samples, blocks, retries). Real test `c7_loudness`.
- Round 5, C.8: the media thread (`win/media.rs`): manager, session and per-session notices, a reading 120 ms after the
  last notice and at most 1 s after the first, `Players` or `PlayersFailed`, retries 2, 4, 8, then 60 s; `MediaCommand`,
  `ReadCover` (8 MiB, 10 s), `RaisePlayer` on the job pool. Pure: `players.rs` (app names of M1, `#2` ids, settle,
  retries, timeline, window match). Real test `c8_players` (never commands a real player).
- Round 5, C.3: `ScreensChanged` (finding 2), real test `c3_front_window_and_screens` extended.
- Capabilities `CapsLock`, `MediaKeys`, `ClickWatch`, `Loudness`, `Music` moved to `BUILT`.
- Round 6, C.6: `ChooseOutput` and per-app volume (finding 5); `AppVolume` and `ChooseOutput` moved to `BUILT`.
- Merging `feature/rust-app`: the folder watches (C.26) now share the B.1 wait of the system events thread.

## Not done (group 1)

C.1 (finding 1) and C.2 (finding 4) still wait for the traits of 1.1 (planner decision). The outside `MicMuted` notice
(finding 3, `Privacy`, another group), Store app activation (finding 12), the loudness queue of 4 (finding 11).
