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

1. **Microphone session source and camera monitor (C.17), built in round 6** (`win/sessions.rs`, `win/privacy.rs`,
   `pure::privacy::camera_list`): `IAudioSessionManager2` of every active capture endpoint, session notices and the
   state notice of every session set an event of the privacy thread; active sessions (muted or not) are the microphone
   list, sent after 150 ms without further change; "since" is when the backend first saw the process. Camera:
   `MFCreateSensorActivityMonitor` (MF started lite), processes streaming per camera; the list is the monitor's plus
   every open record whose program the monitor never named in this run, package records matched by
   `GetPackageFamilyName` and giving their earlier "since". `CameraMonitor` is `Available` when the monitor starts,
   else stays `Limited("registry only")`. The file description is now read (`calls::file_description`). Tests: pure
   `camera_list` cases; T33 real part with its test root checks the records alone (the live sources start only with
   the real `ConsentStore`, so a test never reads the user's records); `t33_live_sources` opens this test's own
   microphone and finds its own process among the active sessions (skipped without a microphone, as on CI).
   Gaps: the capture endpoints are those active when the topic starts (a microphone plugged in later shows through
   the records only; marked `shortcut:`).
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
   thread, not the job pool (`diag.log` now counts safety looks that found an unannounced change, a `Log` each); T38's proof
   of the file-time unit on a real badge is manual.
3. **C.22 call devices, built in round 6** (`win/calldev.rs`, `pure/calldev.rs`, `holm_base::msg::CallQueues`):
   `OpenCallDevices(op, devices, queues)` now carries the call's queues (`traits.rs`, findings 6 of 1.2 closed).
   `CallQueues` (holm-base): microphone queue of 160-sample blocks, speaker queue of pieces, and the camera function
   (`FrameSink`, top-down BGRA, width, height). Microphone: every packet joined into 160-sample blocks (silent
   packets as zeros) and pushed. Speakers: each piece judged by S.3 against the device padding plus the queue behind
   it (over 240 ms dropped, 60 ms silence after a gap), what does not fit the 500 ms buffer dropped. Camera: the colour
   frame source, the format of WIN-046 (`pick_format`) within 640 x 480, a `BGRA8` frame reader, the newest frame
   handed on at most every 66 ms. An `IMMNotificationClient` on each sound thread: a new *communications* default is
   opened, the old closed after it, then `CallDeviceSwitched`; a failed new one keeps the old and sends
   `CallDevice(.., Failed)`. Caps `Calls`, `CallSound`, `Camera` Available. Tests: pure `place`, `blocks`,
   `pick_format`; T45 automatic part also checks a 160-sample block from an opened microphone and that opened
   speakers take their piece. Gaps: T45's manual part (access off, unplug, default change within 1 s, camera
   released) is not done; the queue sizes (8 blocks, 16 pieces) are not named by the documents (marked `shortcut:`).
4. **`StartHandy` has no answer event** in `PlatformEvent`; the backend sends a `Log` line.
5. **`NotificationAccess` when the listener type is missing**: the doc names no answer; the backend sends `false`.
6. **`cargo deny` and `windows-link`**: fixed by the planner's D1 row (round 3) and the `skip` in `deny.toml`, merged in
   from `feature/rust-app`; `cargo deny check` passes here.
7. **Round 5 merge**: group 2 had built eject too (C.16 overlap); its `win/eject.rs` and T32 are kept, this
   branch's copy and test dropped. Handy's window message moved to `WM_APP + 3` (group 2 took `+ 2`).
8. **Cargo.lock after the merge**: the merge of `feature/rust-app` had dropped `windows` from `holm-platform-windows`
   in the lock; it is back.
9. **COM callbacks without `implement`** (round 6): `windows-core`'s `implement` macro (crates.md names it for the
   callbacks) pulls `windows-implement` and `windows-interface`, which use `syn` 2 next to the workspace's `syn` 3;
   `cargo deny` refuses the second `syn` (D1). The four callbacks (`IMMNotificationClient`,
   `IAudioSessionNotification`, `IAudioSessionEvents`, `IMFSensorActivitiesReportCallback`) are hand-built objects with
   static vtables and one shared `IUnknown` (`win/com.rs`, tested for reference counts and interfaces); `windows-core`
   is not a dependency. The crates.md row for `windows-core` should say so (planner).
