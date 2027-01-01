# Findings of package 1.2a (Windows backend, group 1 of 4)

Group 1 owns section A, section B and the first quarter of section C of `platform-windows.md`: C.1 to C.8 (30 items
split 8, 8, 7, 7). It continues `docs/findings-pkg-1-2.md`; the findings there still hold.

## Gaps for the planner

1. **C.1 has no trait to build against.** `first-start.md` names `Instance::claim/listen/unlisten/tell/free_space` and a
   `Claim` type "in `holm-platform`", but `holm-platform` has neither (only the capability name `Instance`). The folder
   tag of the wake event needs the case-folding table of `formats-files.md` (SHA-256 `2614df9c…`), which is not in the
   repository. Not built; needs the trait (owner 1.1) and the table as a file (owner 0.x, `formats-files.md`).
2. **No `ScreensChanged` event.** C.3 sends the monitor list as `ScreensChanged`; `PlatformEvent` has no such variant.
   The list is built (`WindowsPlatform::screens()`, friendly names by `QueryDisplayConfig`, scaling, refresh) and read on
   demand; sending it waits for the variant (owner 1.1) and for the notch's subclass (C.2).
3. **Volume notices need the handle wait of B.1.** `IMMNotificationClient` and `RegisterControlChangeNotify` (C.6) need
   COM objects living on the system events thread, which still runs a plain message loop. Built now: the current value on
   `Want(Volume)` and after each `SetVolume`/`SetMute`, `ReadOutputs`, `MuteMic` with `MicMuteDone` and `MicMuted`, all on
   the job pool (marked `shortcut:`). Not heard yet: outside changes, a new default device. T17 (manual) is therefore open.
4. **C.2 `attach` is not in the trait.** C.2 says the program hands the raw handle through
   `attach(WindowId, WindowKind, handle, owner)`; `OverlayWindow` of 1.1 has `create`, no `attach`. Without a notch handle
   `CheckFront` uses the primary monitor for the notch's and reports `covers_notch = true` (C.3: a notch rectangle that
   cannot be read is covered). `Raise` stays `Missing`, so the core does not call `CheckFront` yet.
5. **`ChooseOutput`, per-app volume, loudness and players** need the undocumented policy interface, session
   notifications, a loopback thread and WinRT media sessions (C.6 to C.8); not built this round, capabilities stay
   `Missing("not built yet")`.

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

## Not done (group 1)

C.1 (finding 1), C.2 (finding 4), C.4 hook thread (B.3), C.6 notices, `ChooseOutput` and per-app volume, C.7 (loopback
thread), C.8 (WinRT media sessions). C.1 and C.2 still wait for findings 1 and 4 (traits of 1.1).
