# Findings of package 1.2c, group 3 (Windows backend, C.16 to C.22)

Section C of `platform-windows.md` has 30 capabilities. Split into four consecutive parts at floor(i·30/4): 1–7, 8–15,
16–22, 23–30. Group 3 is C.16 to C.22. (With rounding instead, C.23 would also fall here; most of C.23 was built by the
first 1.2 builder.)

## Done

- **C.16 `Eject`** (WIN-032): the five answers on a job: drive type checked again, volume device number, disk interface
  list and `CM_Get_Parent`, `CM_Request_Device_EjectW` three tries 500 ms apart (`win/eject.rs`, `pure/eject.rs`).
  Tested: the system drive and a non-drive answer "Not a removable drive" (T32 real part). Cap `DiskEject` built.
- **C.17 registry records** (WIN-033 to WIN-035): a thread while `Privacy` is wanted, `RegNotifyChangeKeyValue` on
  `microphone` and `webcam` (subtree, names and values), settled 300 ms, the 5 s check only while anything is in use,
  running-program and 12 h package rules, names, merge, Holm's own left out (`win/privacy.rs`). T33 real part runs on a
  test `ConsentStore` under `HKCU\Software\HolmTest`, never the real one.
- **C.18 listener part** (WIN-037): `AskNotificationAccess`, `RefreshNotifications` (status checked every time, never two
  at once, every read answered, `NoListener` / `AccessRefused` / `Failed`, unreadable toasts skipped), cap
  `NotificationTexts` set from the answer (`win/winrt.rs`). The test never asks for access (that shows a prompt).
- **C.19**: built earlier (group 1/2).
- **C.20 Handy** (WIN-041, WIN-042): `FindHandy` (10.2, links refused), `HandyOverlayOff`, `StartHandy` (10.3, hidden,
  `--start-hidden`, no shell), `Dictation` window hooks on the system events thread, `EnumWindows` at start, location
  hook for Handy's process, 1 s check, `MoveHandyBar` async, title read with `SendMessageTimeoutW` 200 ms
  (`win/handy.rs`, `pure/handy.rs`). Cap `Dictation` built.
- **C.21 location**: `Geolocator`, 10 km, 24 h / 10 s, cut at 12 s (polled and cancelled, no thread left), rounded to
  0.1°; `E_ACCESSDENIED` is `Refused`, late `TimedOut`, else `Unavailable`. Sounds were built earlier. Cap `Location`.

## Not done / gaps

1. **Microphone session source and camera monitor** (C.17): `IAudioSessionManager2` sessions and
   `MFCreateSensorActivityMonitor` are not built. C.17's own fallback holds: the records are the list for both, and
   `CameraMonitor` is `Limited("registry only")`. The file description of a program is not read (known name, else the
   file name; marked `shortcut:`).
2. **C.18 database watch, badges and logos, built in round 5** (`win/badges.rs`, `winrt::logo`): a thread while
   `Notifications` is wanted; fingerprint 0.7 s and 2.5 s after a folder notice and every 60 s; `NotificationsChanged`
   at every changed fingerprint (at most once a minute while reads fail); the database and `-wal` copied with full
   sharing into `%TEMP%\Holm\Badges\<pid>-<n>` (links refused), opened read-write without create
   (`sqlite::copy_rows`), queried and deleted at once; leftovers removed at start; `Badges` at the start of the topic
   and after each read; another structure gives `BadgeCounts` `Limited("no numbers")`, one `Log`, no copy for 60 s.
   `AppLogo`: `AppInfo::GetFromAppUserModelId`, `GetLogo` 64 px, 1 MiB and 5 s, `BitmapDecoder` to premultiplied BGRA,
   cached (`pure::logos`). Tests: T38 real part on a made-up database in a test folder (set at start, 2 to 3 within
   3 s, unknown structure), T39 unknown app once. Gaps: a `FindFirstChangeNotificationW` notice instead of
   `ReadDirectoryChangesW` names (marked `shortcut:`; the fingerprint filters other files); the read runs on the watch
   thread, not the job pool; `diag.log` does not yet count safety looks that found an unannounced change; T38's proof
   of the file-time unit on a real badge is manual.
3. **C.22 call devices, partly built** (round 4, `win/calldev.rs`, `pure/calldev.rs`): `OpenCallDevices` starts one
   `Session` thread per device and answers each on its own; `CloseCallDevices` stops and releases them. Microphone and
   speakers: default *communications* endpoint, `IAudioClient2` category Communications, shared, 16 kHz mono 16-bit
   with `AUTOCONVERTPCM`, render buffer 500 ms, read every 10 ms. Camera: `MediaCapture`, front panel first, exclusive
   else `SharedReadOnly`. Error codes to `Blocked` / `Missing` / `InUse` / `Failed` and the vanished-device retry waits
   (0.3 s doubling to 3 s, speakers 1 s) are pure and tested; T45's automatic part checks one answer per device. Caps
   `Calls`, `CallSound`, `Camera` are Available. **Not built:** the queues (`traits.rs` has no `queues` argument yet,
   findings 6 of 1.2), so microphone blocks are read and dropped, the speakers play nothing and the camera has no frame
   reader and no WIN-046 format pick; the `IMMNotificationClient` switch to a new *communications* default and
   `CallDeviceSwitched` (needs the `windows` `implement` feature). T45's manual part is not done.
4. **`StartHandy` has no answer event** in `PlatformEvent`; the backend sends a `Log` line.
5. **`NotificationAccess` when the listener type is missing**: the doc names no answer; the backend sends `false`.
6. **`cargo deny` and `windows-link`**: fixed by the planner's D1 row (round 3) and the `skip` in `deny.toml`, merged in
   from `feature/rust-app`; `cargo deny check` passes here.
7. **Round 5 merge**: group 2 had built eject too (C.16 overlap); its `win/eject.rs` and T32 are kept, this
   branch's copy and test dropped. Handy's window message moved to `WM_APP + 3` (group 2 took `+ 2`).
8. **Cargo.lock after the merge**: the merge of `feature/rust-app` had dropped `windows` from `holm-platform-windows`
   in the lock; it is back.
