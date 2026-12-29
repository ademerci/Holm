# Windows backend

Binding sources: `docs/architecture.md` chapters 3, 6 and 9, `docs/design/events-and-effects.md`, `docs/design/crates.md`,
`docs/design/overlay-window.md`, `docs/design/first-start.md`, `docs/design/storage.md`, `docs/design/dialler.md`,
`docs/design/formats-files.md`, and the chapters `platform-windows.md`, `updates.md`, `media.md`, `notifications.md` and
`calls.md`. A value marked *proposal* is a guess that the prototype or the planner must confirm.

**Conflicts for the planner**

1. **Pace of the notification database (WIN-038).** The chapter says: compare the fingerprint every 2 s, a folder watcher makes
   it faster. Architecture 3.5, after a measurement, says: the folder event replaces the 2 s poll, the fingerprint is compared
   0.7 s and 2.5 s after an event, and a safety look runs once a minute. This document follows architecture 3.5, because it is the
   planner's measured decision; the acceptance line "within about 3 s" still holds (*Limits*). Build it as written here: this
   is the one known place where a design goes against its chapter before both are settled, and the owner is asked to change
   the chapter text.
2. **Traits missing in architecture 6.1.** Handy (WIN-041, WIN-042), sounds (WIN-044), known folders (WIN-048), the foreign
   seal (WIN-050) and the small database reader (WIN-051) have no trait there. This document puts Handy into a trait `Dictation`,
   sounds into `Sounds`, known folders and opening into `Shell`, the foreign seal into `Secrets`, and the database reader into
   `ForeignDb`; process information and programs run with limits (`ai-usage.md`) into `Processes`. Architecture 6.1 needs these rows.
3. **Names of messages.** Effects and events carry the names of the document that owns the feature. Where two owners name the
   same thing differently (microphone mute, recording list, opening a page), *Inputs and outputs* picks one and the others are
   the same message. The clipboard keeps the names of `tools.md` (`WriteClipboard`, `ClipboardWritten`), not a second
   `Clipboard::Put` path, because one set of names is the fewest parts and the Linux backend uses the same.

4. **A camera program that cannot be read.** WIN-034 calls it "Camera"; the decision of NTF-015 says "An app is using the
   camera", and `notifications.md` does that for an empty name. This document follows NTF-015 and sends an empty name.
5. **When microphone and camera are watched.** WIN-033 says the watching always runs. This document watches while `Privacy`
   is wanted, which is while any of the three settings that use it is on (C.17); with all three off nothing could show it.

## Purpose

This document says how the Windows backend gives Holm everything it needs from Windows: the overlay, the keyboard and mouse
hooks, players, sound, battery, Bluetooth, clipboard, notifications, camera and microphone notices, USB sticks, screen
pictures, call devices and sealed secrets. The user has the same features as in 2.10.1, keys are never delayed by a busy Holm,
and a switch Windows cannot serve is hidden. A Windows call that fails never ends Holm.

## Features

| ID | Explained in |
| --- | --- |
| WIN-001 | *State* (capability table); *Steps* A.4 |
| WIN-002 | *Steps* C.1 |
| WIN-003 | *Steps* C.2 |
| WIN-004 | *Steps* C.2 |
| WIN-005 | *Steps* C.3 |
| WIN-006 | *Steps* C.2 |
| WIN-007 | not built: rule R9; measured first (*Steps* C.25) |
| WIN-008 | not built: rule R9; measured first (UPD-015) |
| WIN-009 | *Steps* C.2 |
| WIN-010 | *Steps* C.3 |
| WIN-011 | *Steps* C.3 |
| WIN-012 | *Steps* B.3 and C.4 |
| WIN-013 | *Steps* C.5 |
| WIN-014 | *Steps* B.3 and C.4 |
| WIN-015 | *Steps* B.3 and C.4 |
| WIN-016 | *Steps* C.6 |
| WIN-017 | *Steps* C.6 |
| WIN-018 | *Steps* C.7 |
| WIN-019 | *Steps* C.6 |
| WIN-020 | *Steps* C.8 |
| WIN-021 | *Steps* C.9 |
| WIN-022 | *Steps* C.10 |
| WIN-023 | *Steps* C.10 |
| WIN-024 | *Steps* C.11 |
| WIN-025 | *Steps* C.12 |
| WIN-026 | *Steps* C.13 |
| WIN-027 | *Steps* C.13 |
| WIN-028 | *Steps* C.13 |
| WIN-029 | *Steps* C.14 |
| WIN-030 | *Steps* C.15 |
| WIN-031 | *Steps* C.15 |
| WIN-032 | *Steps* C.16 |
| WIN-033 | *Steps* C.17 |
| WIN-034 | *Steps* C.17 |
| WIN-035 | *Steps* C.17 |
| WIN-036 | *Steps* C.17 |
| WIN-037 | *Steps* C.18 |
| WIN-038 | *Steps* C.18 |
| WIN-039 | *Steps* C.18 |
| WIN-040 | *Steps* C.19 |
| WIN-041 | *Steps* C.20 |
| WIN-042 | *Steps* C.20 (only the page, decision 21 of `open-decisions.md`) |
| WIN-043 | *Steps* C.21 |
| WIN-044 | *Steps* C.21 |
| WIN-045 | *Steps* C.22 |
| WIN-046 | *Steps* C.22 |
| WIN-047 | *Steps* C.23 |
| WIN-048 | *Steps* C.23 and C.26 |
| WIN-049 | not built: rule R4; none of the unused helpers exists (*Tests* T40) |
| WIN-050 | *Steps* C.19 |
| WIN-051 | *Steps* C.24 |
| WIN-052 | *Steps* A.1 and A.2 |
| WIN-053 | *Windows and Linux*; decision 20 of `open-decisions.md`: unsigned, said on the download page |
| WIN-054 | not built: rule R9; decided after the idle measurement |
| UPD-015 | not built as a step: rule R9; the goal (idle memory within the limit of UPD-036) is measured by `ci.md` |
| UPD-041 | not built: rule R9, the same as WIN-054 |

## State

The backend is the crate `holm-platform-windows`. It holds no app state: settings, unread counts, chosen output and everything
the user sees live in the core (architecture 3.3). The backend owns only system registrations and the last raw answers it
needs to report real changes.

**Threads of the backend** (architecture 3.2; stack 256 KiB unless said otherwise):

| Thread | Lives | Owns | Waits on |
| --- | --- | --- | --- |
| main (shared with the program) | always | the Holm windows and their presenter (`overlay-window.md`), the foreground event hook, the screen list, the front-window and raise checks | the window system's event queue |
| system events | always | one hidden top-level window *H* (not message-only, WIN-032), the hot key, the Handy event hooks, the clipboard listener, power, session and device notices, registry and folder watches, Core Audio registrations | `MsgWaitForMultipleObjectsEx` over its message queue and its wait handles |
| input hook | while a key or click watch is wanted (B.3) | the low-level keyboard hook and the low-level mouse hook | its own message queue |
| media | while the topic `Media` is wanted | the system media session manager and its event registrations | its own message queue |
| loopback | while the topic `Loudness` is wanted | the loopback capture of WIN-018 | a 10 ms wait |
| call microphone, speakers, camera | while that device is open (C.22); the backend starts them, `WorkerId` `Session` | one device each | the device and its queue |
| jobs (`WorkerId` `Job`) | on demand, at most 4, each ends after 10 s without work (architecture 3.2) | one call that can take time: Bluetooth reading, text recognition, app logo, location, cover, database copy, screen picture, eject | the job queue |

Every thread of the backend that calls COM or WinRT (system events, media, loopback, jobs, call sound, call camera, the
capturer's grab) joins the multithreaded apartment with `CoInitializeEx(COINIT_MULTITHREADED)` at its start, because Core Audio
session notices reach only that apartment (WIN-019) and WinRT event sources are free-threaded. The main thread is in the
single-threaded apartment with `OleInitialize`, for drag and drop (C.27).

**`HookTable`**: one 64-bit atomic value that only the main thread writes, with `fetch_or` and `fetch_and`, and the hook
procedures only read. Bits: Caps Lock watch on; the seven media keys each "take"; mouse watch armed; Escape grab on.
**`HookState`**: a second atomic value that only the keyboard hook writes: per media key, Caps Lock and Escape "is down" and
"this press is taken". The hook procedure reads no other state.

A callback that Windows calls on a thread of its own (Core Audio, WinRT, sensor monitor) only pushes its raw values to a
queue and posts one message to the owning thread (window *H* for the system events thread, the thread's queue else). The
`WorkerId`s are `SystemEvents`, `Media`, `Keyboard` (input hook), `Loopback`, `Job` (also each file-dialog thread) and
`Session` (call devices).

**Starting, death and cancel** (`events-and-effects.md` part E). The backend starts every thread named above with
`Threads::spawn(WorkerId, stack size, body)`, a value the program hands to `start`, and with no other call (one exception:
the path helpers of C.23); so the program sees
a panic or an end, sends `WorkerDied` with the operation numbers from its own map, calls `clear(WorkerId)` when it handles
the death, which empties that thread's queue (not for `Job` and `Session`), and later `restart(WorkerId)`, which spawns a new
body and empties nothing. A job thread calls `Threads::took(OpId)` when it takes a job from the queue, so the program knows
which operation it holds (`events-and-effects.md` part E). Every trait method that starts an operation
returns `Result<Option<WorkerId>, Unsupported>`: the thread that took it, or none for work done at once on the main thread.
`cancel(op)` takes a queued job out of the queue and sets a flag on a running one, which is looked at between steps (cover
chunks, database copy, path checks, eject tries). A single Windows call already under way finishes and its answer is sent; the
core drops it. An open file dialog stays open. This pool of at most 4 is the backend's own, beside the program's job pool.

**The thread queues and what was asked for** are kept in the backend value, outside every thread: the wanted topics, the two bit sets above, the
shortcut text, the Downloads watch and the armed click watch. A restarted thread (*When something goes wrong*) registers again from these, so
neither the core nor the program has to repeat anything. What a document sends again after `WorkerBack` is harmless: a
`Want(true)` for a topic that is on changes nothing, and `RegisterHotKey` always unregisters first.

**Per run** (lost at the end): the screens list last sent; the front-window answer last sent; the last volume, mute and default
device id; the audio session table; the last battery values; the last Bluetooth list; the clipboard sequence number; the
removable drives seen; the recording and camera tables with their start times; the database fingerprint; a map process id to
program name keyed also by the process creation time (WIN-011 fix); the logo cache (128 logos, 256 names without a logo); the
"Bluetooth radio once found" flag.

**On disk:** nothing of its own. The lock file, the wake event's name, the `Run` value, the seal of secrets and the settings
are laid down in `formats-files.md` and written through `storage.md` and `first-start.md`; this backend only makes the calls.
The copy of the notification database is a temporary file that never outlives one read (C.18).

**Capabilities** (architecture 6.2), checked by the call named, never by the Windows version alone:

| Capability | `Available` when | Otherwise |
| --- | --- | --- |
| `Overlay`, `Screens`, `HotKey`, `Clipboard`, `Shell`, `Autostart`, `Instance`, `Secrets`, `Sounds`, `Raise`, `FileChooser`, `Volume` (without an output: `Volume { level: None, .. }`) | always on Windows 10 2004 and later | — |
| `Transparency`, `ClickThrough`, `CapsLock`, `FrontWindow`, `Loudness`, `Music`, `Online`, `Sleep`, `Sticks`, `ScreenPicture`, `Open`, `ShowInFolder`, `ProgramThatCopied` (names shared with `platform-linux.md`) | always on Windows 10 2004 and later | — |
| `MediaKeys` (7 keys), `AppVolume`, `Location`, `Calls` | always on Windows (WIN-001) | — |
| `Outputs` | a default multimedia render device exists | `Missing("no output")`, changes by event |
| `ChooseOutput` | the policy interface is created | `Missing("system refuses")`; the list stays |
| `Battery` | the system power status reports a battery | `Missing("no battery")` |
| `BluetoothBatteries`, `BluetoothRadio` | a Bluetooth radio was found once in this run | `Missing("no radio")` |
| `CaptureExclusion` | `SetWindowDisplayAffinity` with "exclude from capture" accepted on a test call at the first share | `Limited("black")` |
| `TextRecognition` | the OCR engine has at least one recogniser language; checked on a job at each start of the topic `Screenshots`, so before the first card with *Copy text* | `Missing("no OCR language")`; the settings switch stays (WIN-029) |
| `NotificationTexts` | the user notification listener exists | `Missing("no listener")`, text of WIN-037; access refused is `Limited("no access")` |
| `BadgeCounts` | the database file exists and the query of C.18 runs | `Limited("no numbers")` |
| `CameraMonitor` | the sensor activity monitor starts | `Limited("registry only")` |
| `Dictation` | Handy's install path is found | `Missing("not installed")`, the button opens the page |
| `ForeignDb` | `winsqlite3.dll` loads from the system folder | `Missing("no SQLite")` |
| `Notifications`, `DiskEject`, `MicMute` | always on Windows (no microphone is `MicMuted(None)`, not a capability) | — |
| `ScreenShare`, `CallSound`, `Camera` (screen capture, microphone and speakers, camera of `streams-and-calls.md`) | always on Windows; a failed open is answered per device (C.22). One name `CallSound` for microphone and speakers, as `streams-and-calls.md` reads it, not one for each | — |
| `ClickWatch` | the mouse hook installs | `Limited("clicks by poll")` |

The two rows above and the table are every capability name there is. `capabilities()` answers all of them at once, without a
Windows call: a capability that was not checked yet counts as `Available`, so its switch shows. Right after `start` one
`Capability` event per name carries that answer, because a name never reported counts as `Missing` (`overlay-window.md`). Its check runs when its topic is first wanted or its call first made (WIN-001: no Windows work for an unused
capability), and a different result is sent as `CapabilityChanged`. The one check that runs before its call is
`TextRecognition` (its row above), because *Copy text* must not be offered without a language (WIN-029).

## Inputs and outputs

All messages follow `events-and-effects.md`: effects come with target `Platform` and are routed by the program to the thread in
the table below; events go into the area of the document that owns the feature. The types live in `holm-platform`: each effect
is one method of its trait (the trait of each effect and call is the one in the table of `platform-linux.md`, *Inputs and
outputs*), named like the effect, with the same arguments and the `OpId` first; each event is a variant of
`PlatformEvent`, which the program turns into the event of the owning area. Names marked *proposal* are fixed by nobody yet.

**Wanted topics** (architecture 6.1, `WantedEvents`), sent as `Want(topic, bool)`: `Front`, `CapsLock`, `MediaKeys`, `Volume`,
`AppVolume`, `Loudness`, `Media`, `Power`, `Bluetooth`, `Clipboard`, `Connectivity`, `Drives`, `Privacy`, `Notifications`,
`Dictation`, `Screenshots`. `WatchClipboard(bool)` is `Want(Clipboard, bool)`. Off means: hook, listener, watch and
timer are removed. The click watch and the Escape grab are switched only by `WatchClicks` and `GrabEscape`.
`Want(Front, true)` turns on the screen list and the front-window watch. `Want(MediaKeys, ..)` does nothing on Windows: the
keys are switched by `TakeKeys`. The Downloads folder has its own effect,
`WatchFolder(Downloads, bool)`.

**Effects in**

| Effect | Runs on | Feature |
| --- | --- | --- |
| `Want(topic, bool)` | the thread that owns the topic | WIN-001 |
| `Create(OpId, WindowId, WindowKind)` (C.2: the program makes the window and calls `attach`), `Show`, `Hide`, `ReassertKinds`, `Place`, `SetHitRect`, `TakeKeyboard`, `GiveKeyboard`, `Raise`, `ExcludeFromCapture`, `Destroy(WindowId)` (all `overlay-window.md`; its `Activate`, `SetMinimized`, `SetMaximized`, `BeginDrag`, `SetMinSize` and `SetFullscreen` are carried out by the program through `winit`, the backend has no call for them); `SetCorners(WindowId, radius)`, `SetBackdrop(WindowId, Acrylic or Blur or None)` (`look.md`, sent by `hub.md`) | main | WIN-003, WIN-004, WIN-006, WIN-009, WIN-028 |
| `CheckFront` | main | WIN-005, WIN-011 |
| `HighResTimer(bool)` (`events-and-effects.md`) | accepted, does nothing (rule R9) | WIN-007 |
| `WatchClicks(bool)`, `GrabEscape(bool)`, `TakeKeys(set)` | main writes `HookTable`; hook thread started or ended | WIN-012, WIN-014, WIN-015 |
| `RegisterHotKey(OpId, combo)`, `UnregisterHotKey` | system events | WIN-013 |
| `SetVolume(level)`, `SetMute(bool)`, `SetAppVolume(app, level)`, `SetAppMute(app, bool)`, `ReadOutputs`, `ChooseOutput(OpId, id)`, `MuteMic(OpId, bool)` (also `SetMicMute`) | system events | WIN-016, WIN-017, WIN-019, WIN-036 |
| `MediaCommand(OpId, player, command)`, `ReadCover(OpId, player)`, `RaisePlayer(OpId, player)` | media (cover: a job) | WIN-020 |
| `ReadPower` | system events | WIN-021 |
| `ReadBluetooth(OpId)`, `SetRadio(OpId, on)`, `ConnectDevice(OpId, id, on)` | job | WIN-022, WIN-023 |
| `Autostart(OpId, on)`, `AutostartRead` | job | WIN-024 |
| `ReadClipboardFormats(OpId)`, `ReadClipboard(OpId, TextOrPicture, Picture or PasteText)`, `WriteClipboard(OpId, Text(String) or PictureFile(path), Private or None)`, `ClearClipboard(OpId, if_seq)` (`tools.md`) | system events | WIN-025 |
| `FreeSpace(OpId, folder)` | job | BEA-014 |
| `GrabScreen(OpId, screen id)` (also `CapturePicture`) | job | WIN-026 |
| `ReadText(OpId, file)` | job | WIN-029 |
| `ReadLink(OpId)` (`notifications.md`) | job | WIN-031 |
| `Eject(OpId, drive)` | job | WIN-032 |
| `AskNotificationAccess(OpId)`, `RefreshNotifications(OpId)`, `AppLogo(OpId, app)` | job | WIN-037, WIN-038, WIN-039 |
| `Job(FindHandy)`, `StartHandy(path)`, `MoveHandyBar` | job; bar: system events | WIN-041, WIN-042 |
| `AskPosition(OpId)` | job | WIN-043 |
| `Play(Alarm)`, `Play(Chime)`, `StopSound` (target `Sound`; `Sound::Alarm`, `Sound::Chime` are the same) | main; the call returns at once | WIN-044 |
| `OpenCallDevices(OpId, devices, queues)`, `CloseCallDevices(devices)` (`streams-and-calls.md`; `devices` is any of microphone, speakers, camera) | main; starts or ends the call threads | WIN-045, WIN-046 |
| `Open(OpId, target)`, `ShowInFolder(OpId, path)`, `Activate(OpId, app_id)`, `CheckPaths(OpId, paths)` | job | WIN-047, TLA-029 |
| `OpenTarget(OpId, AiTarget)` (`ai-usage.md`) | job | AI-015 |
| `StartDrag(paths)` | main | TLA-031 |
| `PickFiles(OpId)` (`transfer.md`), `PickDesignFile(OpId)` (`look.md`), `PickCodeFile(OpId)` (`tools-outside.md`), `PickProgram(OpId)` (`ai-usage.md`) | a thread of its own per dialog (C.30) | BEA-003, `look.md`, `tools-outside.md` |
| `WatchFolder(Downloads, bool)` | system events | NTF-013 |
| `ReadFileFacts(OpId, paths)`, `ReadSystemDisk(OpId)`, `OpenStorage(OpId)` | job | NTF-013, NTF-022 |
| `OpenSettings(Bluetooth or Sound)` (`media.md`) | job | WIN-017, WIN-023 |
| `TrimMemory` (`hub.md`) | accepted, does nothing (rule R9) | WIN-008 |

**Plain functions, not effects** (the program hands them to the crate that needs them, because `holm-data`, `holm-net` and
`holm-tools` have no edge to the backend, `crates.md`): `seal(purpose, bytes)`, `open(purpose, bytes)`, `open_foreign(bytes)`,
`user_name()` (WIN-040, WIN-050), `computer_name()`, `grab_frame(screen id)` (WIN-027), `foreign_rows(file, query, key)` (WIN-051),
`set_chime(&'static [u8])` (once, right after `start`, WIN-044), `known_folder(which)` (WIN-048), `lookup(url)` (the `Proxy` trait), `locale()`, `offset_at(wall)`, `mono_now()`,
`adapters()`, `pointer_x()`, and `info(pid)` and `run(..)` of `Processes` (C.29). A job that needs one of them, such as the
AI pass for Cursor's database and its sealed value, calls it directly, with no round trip through the core.

**Events out**

| Event (area) | Sent when | Feature |
| --- | --- | --- |
| `Capability(name, Available or Missing(reason) or Limited(what))` | a check gave another result than the last one | WIN-001 |
| `Suspending` (*proposal*), `Resumed { slept: bool }`, `ClockChanged` (`System`) | going to sleep; wake, screen unlocked; `WM_TIMECHANGE` | WIN-021 |
| `SessionEnding` (to the program, which sends `System(Ending { reason: SessionEnd })`) | `WM_ENDSESSION` with a true `wParam` on *H* (C.9) | OVL-052 |
| `ReducedMotion(bool)` (`Overlay`) | at the first `Want(Front)` and when the system setting changes | OVL-019 |
| `WindowCreated` (sent by the program, C.2), `WindowLost`, `WindowState`, `ScreensChanged`, `FrontWindow { fullscreen, covers_notch, program, maximized, on_notch_display }`, `HitAreaSet`, `KeyboardGranted`, `KeyboardGone`, `PointerPressed`, `EscapePressed`, `HotKeyPressed`, `HotKeyResult`, `CaptureResult`, `WindowBounds(WindowId, Option<Rect>)` (`Overlay`); `HotKeyLost` is never sent on Windows | as `overlay-window.md` says | WIN-003 to WIN-013, WIN-028 |
| `CapsLock(bool)` (`Notify`) | 60 ms after a Caps Lock press | WIN-014 |
| `MediaKey(key, repeat)` (`Media`) | a taken key was pressed | WIN-015 |
| `Volume { level: Option<f32>, muted, cause: Read or Outside }`, `OutputsChanged(Vec<Output>)`, `OutputChosen(OpId, ok)`, `AppVolumes(Option<Vec<AppRow>>)`, `Loudness(f32)` (bounded queue), `LoudnessLost` (`Media`) | by Core Audio and loopback | WIN-016 to WIN-019 |
| `Players(Vec<PlayerSnapshot>)`, `PlayersFailed`, `Cover(OpId, Option<CoverBytes>)`, `MediaCommandDone(OpId, ok)`, `PlayerRaised(OpId, ok)` (`Media`) | as `media.md` says | WIN-020 |
| `Power { percent: Option<u8>, charging, on_mains }` (`Media`); `percent` is none without a battery | each percent, each plug, and on `ReadPower` | WIN-021 |
| `BluetoothChanged`, `Radio(Option<bool>)`, `BluetoothList(OpId, Option<Vec<BtDevice>>)`, `RadioDone(OpId, ok)`, `ConnectDone(OpId, ok)` (`Media`) | | WIN-022, WIN-023 |
| `AutostartDone(OpId, Result<bool>)`, `AutostartState(bool)` (`Hub`) | after `Autostart`; after `AutostartRead` | WIN-024 |
| `ClipboardChanged { seq, owner }`, `ClipboardFormats(OpId, Ok(names, can_include) or Unreadable)`, `ClipboardRead(OpId, Text or Picture or Nothing or Busy)` (a `Picture` request never gives `Text`), `ClipboardWritten(OpId, Ok(seq) or Busy)`, `ClipboardCleared(OpId, Cleared or Moved or Busy)` (`Tools`, or the asking area) | | WIN-025 |
| `FreeSpace(OpId, Option<u64>)` (asking area) | bytes free on the drive that holds the folder; `None` if unreadable | BEA-014 |
| `ScreenGrabbed(OpId, Ok(picture, rect, scale, x11_only) or Err)`; `x11_only` is always false here | | WIN-026 |
| `TextRead(OpId, Vec<String>)`, `TextFailed(OpId, NoLanguage or Unreadable)` | | WIN-029 |
| `Online(Online, Offline or Unknown)`, `Adapters(Vec<Adapter>)`, `Link(OpId, Option<LinkInfo>)` | as C.15 | WIN-030, WIN-031 |
| `NetworkChanged` (`Beam`, `transfer.md`) | the adapter list changed, with or without the topic `Connectivity` | WIN-030 |
| `DriveArrived(Drive { id, label, free, total, at_start })`, `DriveGone(id)`, `Ejected(OpId, Ok or Err(reason))`; `reason` is a `&'static str`, one of the texts of C.16 | | WIN-032 |
| `Recording(Vec<{ name, key, since: Wall }>)` (microphone), `Camera(Vec<{ name, key, since: Wall }>)`, `MicMuted(Option<bool>)`, `MicMuteDone { op, result: Result<(), i32> }` (the HRESULT) | | WIN-033 to WIN-036 |
| `Notifications(OpId, Result<Vec<SystemToast>, AccessRefused, NoListener or Failed>)`, `NotificationsChanged`, `NotificationAccess(OpId, granted)`, `Badges(Vec<(app_id, Option<u32>, at)>)`, `Logo(OpId, picture or none)`. `SystemToast { id: u32, app_id, app_name, lines, ticks: i64 }`, `ticks` the creation time in .NET UTC ticks | | WIN-037 to WIN-039 |
| `HandyListening(bool)`, `HandyFound(Option<PathBuf>)`, `HandyOverlayOff` | | WIN-041, WIN-042 |
| `PositionFound(OpId, lat, lon)`, `PositionFailed(OpId, Refused or TimedOut or Unavailable)` | | WIN-043 |
| `CallDevice(OpId, device, Opened or Blocked or Missing or InUse or Failed)`, `CallDeviceSwitched(device)` (`Calls`) | | WIN-045, WIN-046 |
| `Opened(OpId)`, `OpenFailed(OpId)`, `PathExists(OpId, Vec<(path, Present { folder: bool } or Missing or Unreachable)>)`, in the order asked (`tools.md`). `Opened` and `OpenFailed` are heard by the asking area, `Update` included (`update.md`, effect `Platform::Open`) | | WIN-047 |
| `FolderListing(Vec<path>)`, `FileAppeared(path)`, `FileRenamed(from, to)`, `FileDeleted(path)`, `ShotFolderChanged { path, named_only: false }`, `ShotFile(path)` | while the folder is watched | WIN-048 |
| `FileFacts(OpId, Vec<Option<{ size, modified, head: Option<first 256 bytes>, link: bool, folder: bool }>>)`, `SystemDisk(OpId, Option<{ free, total }>)` | answers to `ReadFileFacts`, `ReadSystemDisk` | NTF-013, NTF-022 |
| `DragEntered { paths, from_holm }`, `DropOffered { paths, point, from_holm }`, `DragOver { point }`, `DragLeft`, `DropDone { taken, accepted }`; `point` is in device pixels from the notch window's top left | | TLA-028, TLA-031 |
| `Picked(OpId, paths)` (the intent `Picked`, `transfer.md`), `FilePicked { op, path: Option<PathBuf> }`, `ProgramPicked(OpId, Option<PathBuf>)` (`ai-usage.md`) | a file dialog closed | C.30 |
| `Data::Woken` (`first-start.md`) | a second start set the wake event | WIN-002 |
| `Log` (`Diag`, area `win`, what, number) | each failure, once per run and kind; the number is the Windows error or HRESULT | all |

**Pictures** handed out are top-down BGRA, 8 bits a channel: premultiplied for icons and for the presenter, alpha 255 for
screen pictures and frames. Covers are handed out as the encoded bytes Windows gave;
notification logos as decoded pixels (C.18).

## Steps

### A. Start of the backend

1. **System files only (WIN-052).** The exe is linked with `/DEPENDENTLOADFLAG:0x800`, so the libraries it imports directly are
   loaded from System32 before any code of Holm runs. The first thing `main` does is
   `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`, which covers everything loaded later. Every library loaded at run
   time (`winsqlite3.dll` and the WinRT activation) goes through `LoadLibraryExW` with the same flag. The manifest of `holm.exe`
   (built by `winresource`, `crates.md`) declares: `asInvoker` (no administrator prompt), per-monitor DPI awareness version 2,
   Windows 10 and 11 as supported systems, UTF-8 as the active code page.
2. **Minimum system.** Windows 10 version 2004 (build 19041) or later, x64. The release build targets `x86_64-pc-windows-msvc`
   with the static C runtime (`crates.md`). No check refuses an older build at run time; WIN-052 is met by the manifest and the
   release notes.
3. **`start(events: EventSender, wanted: WantedEvents, threads: Arc<dyn Threads>, wakes)`** (architecture 6.1; `wakes`
   is the wake-up counter of `events-and-effects.md`, a type of `holm-base`). It starts the system
   events thread and returns the backend value. It creates window *H* on that thread (class `HolmSystemEvents`, *proposal*,
   hidden, top-level, never shown) and registers what `wanted` holds, plus what stays on for the whole run and costs no
   wake-up: suspend, resume, unlock, clock change and session end (C.9) and the network change watch (C.15; `dialler.md` and
   `transfer.md` need it with no switch on). It returns at once; registrations report later as events. The backend has no stop call, and `Ending` is not
   sent to it: what is to be switched off before the end comes as ordinary effects, and the end of the process releases the
   rest.
4. **Capabilities (WIN-001).** As under the table in *State*. A call on a `Missing` capability returns `Err(Unsupported)` at
   once and never panics (architecture 6.4, contract test). Not so where the missing thing can appear during the run:
   `FindHandy`, `StartHandy` and `Want(Dictation)` (Handy installed later), `ReadText` (a language added later),
   `ReadOutputs`, `ReadPower` and `ReadBluetooth` are always carried out, and a changed finding is sent as
   `CapabilityChanged`.

### B. Thread loops

1. **System events thread.** Loop: `MsgWaitForMultipleObjectsEx` over its effect queue's event, the registry change events (C.17),
   the folder change events (C.18, C.26) and its message queue, with no timeout unless a wait of this document is due (the 60 ms
   Caps Lock read, the 150 ms, 300 ms and 1 s settle times, the 5 s privacy check, the Handy 1 s check, the database compare
   and safety look of C.18, retries). These waits belong to the backend. Messages are dispatched;
   every handler turns raw answers into our types through the pure half (architecture 6.4) and sends one event. A handler never
   waits for the core, with the one exception of the session end (C.9).
2. **Main thread.** Window messages of the Holm windows go to `overlay-window.md`'s window code. `CheckFront` runs here because
   it compares Holm's own window position (C.3).
3. **Input hook thread.** It is *wanted* while `CapsLock` is wanted, `TakeKeys` holds a key, `GrabEscape` is on, a press is
   still taken in `HookState`, or `WatchClicks` is on. The main thread starts it when it becomes wanted. It ends itself: after each
   table change the main thread posts it a message, and the hook procedure posts one to its own thread when it clears the
   last taken press; on either, the message loop (not the procedure) removes the hooks no cause needs and, with no cause
   and no taken press left, ends the thread. A mutex, never taken in a procedure, orders that exit against a new start. It installs `WH_KEYBOARD_LL` for the first four causes and `WH_MOUSE_LL` only for the
   last. Rules of the hook procedures:
   1. Read the two atomics once; decide; return. No lock, no allocation, no system call except `CallNextHookEx`, one
      `PostThreadMessageW` to its own thread (above) and one to the system events thread (key or button and flags in `wParam`, the point in `lParam`), which sends
      the event.
   2. Keys that are not taken are passed on with `CallNextHookEx` at once. The procedure does not read or keep any key code
      other than Caps Lock, Escape and the seven media keys. Nothing is logged about keys.
   3. Keys and clicks made by programs (remote desktop, macro keys, tests) count like physical ones. Holm itself sends no
      input.
   4. The thread runs at "above normal" priority, so that Windows' hook time limit (`LowLevelHooksTimeout`) is never reached by
      waiting for a processor.

### C. Per capability

1. **One running copy (WIN-002).** `first-start.md` owns the order. The calls: the lock file `holm-app.lock` in the data folder
   is opened with `share_mode(0)`; error 32 means another Holm has it. The running Holm creates the auto-reset event
   `Local\Holm_Wake_<folder tag>` (tag and its vector: `formats-files.md`); the second Holm opens it and calls `SetEvent`. The
   calls of `first-start.md` run before the backend is started: `Instance::claim(folder, restart, developer, retry) -> Claim`
   takes the lock; `listen(sink: Box<dyn Fn() + Send>) -> Result` creates the event and waits on it with
   `RegisterWaitForSingleObject` (the system's thread pool, so no thread of Holm; `sink` is called once per wake, a panic in it
   is caught); `unlisten()` is `UnregisterWaitEx(.., INVALID_HANDLE_VALUE)`, which waits for a running `sink`, then closes the
   event. `unlisten` is called before `Ending`, so a second start can no longer open the event (`first-start.md` P1, step 7).
   A restart with `--restart` retries the lock every 200 ms, up to 50 times. Any failure
   other than error 32 is `Unsure` (`first-start.md` P1, step 5: its message, nothing saved, its retry). The wake signal reaches
   the core as `Data::Woken`. Store check (UPD-019, `update.md` C.11):
   `CreateToolhelp32Snapshot` of processes, each process named `Holm.exe` in the same session (`ProcessIdToSessionId`) is opened
   with "query limited information" and `GetPackageFamilyName`; a match with the Store family makes the claim `BesideStore`.
   Mutex of versions up to 1.12.x: `OpenMutexW` of `Local\Holm.SingleInstance` checks it (`BesideOld`), `CreateMutexW` holds it. The Store
   check and the mutex are skipped with a developer data folder. `Instance::tell` is `MessageBoxW` (title, text, OK);
   `free_space` is `GetDiskFreeSpaceExW` on the drive that holds the folder, and answers the effect `FreeSpace` (BEA-014).
2. **Overlay window (WIN-003, WIN-004, WIN-006, WIN-009).** `overlay-window.md` owns when; the calls:
   - `Create`: the program `holm` makes the window with `winit` (which delivers pointer, key and text input to the UI, with
     its own drag and drop switched off, undecorated and transparent) and hands the raw handle to the backend with
     `attach(WindowId, WindowKind, handle, owner: Option<handle>) -> Result<(), &'static str>`, on the main thread; from that
     result the program sends `WindowCreated(op, window, ..)`. The backend sets the styles
     and subclasses the window (`SetWindowSubclass`) for the messages below; all other messages go on to `winit`.
     Styles of the notch: `WS_POPUP`, extended `WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST`. On every `Show` and
     `ReassertKinds`: the extended styles again and `SetWindowPos(HWND_TOPMOST, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)`.
     `ShowWindow(SW_SHOWNOACTIVATE)`. A `Show` of a notch window that has had no
     successful present is kept; the window is made visible inside its first successful present (`overlay-window.md`,
     effect `Show`). `WM_MOUSEACTIVATE` answers `MA_NOACTIVATE` unless a `TakeKeyboard` is under way.
   - `pointer_x()`: `GetCursorPos`, the desktop x in device px, or nothing if it fails.
   - Presenter: keeps one bitmap of the window's size, copies the changed rectangles into it and raises alpha 0 to 1 inside
     the last `SetHitRect` rectangle before `UpdateLayeredWindow`. `UpdateLayeredWindow` with premultiplied alpha sets place, size and picture in one call. `present` answers
     `Done` or `Failed` at once. `Place` without a size change moves at once; with a size change it is applied by the next
     `UpdateLayeredWindow`. `Destroy(WindowId)` removes the subclass, the drop target and the presenter
     bitmap; the program then drops the `winit` window, which destroys it. `Raise` is
     `SetWindowPos(HWND_TOPMOST, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)`. `WM_WINDOWPOSCHANGED`, show and hide of every Holm window
     but the notch, menus included, send `WindowBounds(WindowId, Option<Rect>)` (`None` when hidden). The subclass also sends
     `WindowState` when `WM_SIZE` changes between minimized, maximized and restored, and `WindowLost` on a `WM_NCDESTROY`
     that no `Destroy` asked for.
   - Menu, panel and tooltip windows are made by the program through `Popups` (`widgets-and-text.md`), not by `Create`. The
     program calls the same `attach` with kind `Menu` or `Tooltip` and the owner's handle before it shows one, and `Destroy`
     before it drops it, so the backend reports their bounds and can exclude them from capture. Both: `WS_POPUP`, extended
     `WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST`, owned by the owner window, with the presenter of the notch. A menu or
     panel of the notch adds `WS_EX_NOACTIVATE` and answers `MA_NOACTIVATE`; a tooltip adds those two and
     `WS_EX_TRANSPARENT`, so it never takes input. No `SetWindowRgn`: the whole window takes the mouse.
   - Hit area: `SetWindowRgn` with the rectangle of `SetHitRect`, in device px of the window; an empty rectangle is never sent
     (`overlay-window.md`). The rectangle already holds the room for the spring's overshoot (the box of `overlay-window.md`); the
     backend adds nothing. If `SetWindowRgn` returns 0, the old region stays and `HitAreaSet(op, false)` is sent.
   - Window kind `Picker` (`tools.md` F3): borderless, above all other windows, not in the task bar, may take the keyboard;
     place and hit area are the whole display rectangle. The UI sets a crosshair pointer. Styles `WS_POPUP`, extended
     `WS_EX_TOOLWINDOW | WS_EX_TOPMOST`; no `SetWindowRgn`, and drawn as `winit` windows are, not by the notch's presenter.
   - The other kinds: `Normal` (Holm window, shortcut dialog), `Viewer` and `Call` keep the styles `winit`
     gave them; `Show` is `ShowWindow(SW_SHOW)` and `SetForegroundWindow`, `Hide` is `ShowWindow(SW_HIDE)`; `Badge` (the LIVE badge of `streams-and-calls.md`) has the styles,
     presenter and `WM_MOUSEACTIVATE` answer of the notch. Its place and hit area come from the owner.
   - Explorer restart: on the message registered as `TaskbarCreated` the backend sets the kinds of its shown Holm windows
     again by itself (as for `ReassertKinds`); no event goes to the core.
   - Keyboard: `TakeKeyboard` removes `WS_EX_NOACTIVATE`, calls `SetForegroundWindow`, and answers `KeyboardGranted(op, ok)`
     with the result. Windows grants it only during a user action; a refusal is `ok = false` and nothing is retried.
     `GiveKeyboard` and `WM_KILLFOCUS` put the style back; `WM_KILLFOCUS` also sends `KeyboardGone`.
   - Hub window corners (WIN-009): `SetCorners` sets a rounded region (`CreateRoundRectRgn`) sized to the client box, set
     again on every `WM_SIZE` (so also after `WM_DPICHANGED` has applied the suggested rectangle); maximized: no region. The radius is in device-independent px (36 for the
     Prism design, `look.md`). `SetBackdrop` (*proposal*, compared by eye with 2.10.1): `Acrylic` on Windows 11 22H2 and later is
     `DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW = 3)`, earlier
     `SetWindowCompositionAttribute` with `ACCENT_ENABLE_ACRYLICBLURBEHIND` (4); `Blur` is
     `SetWindowCompositionAttribute` with `ACCENT_ENABLE_BLURBEHIND` (3) on every version; `None` sets both back. A refused call:
     plain transparency, `Log` once.
3. **Screens, front window, staying on top (WIN-005, WIN-010, WIN-011).**
   - Screens: `EnumDisplayMonitors` and `GetMonitorInfoW` (`id` = the device name `szDevice`; name = the friendly name of the monitor, as 2.10.1 stored it:
     `GetDisplayConfigBufferSizes`, `QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS)`, for the path whose source GDI name equals
     `szDevice` take `DISPLAYCONFIG_TARGET_DEVICE_NAME.monitorFriendlyDeviceName`; if the query fails, the device name
     (`\\.\DISPLAY1`); an empty friendly name stays an empty text, which is "no name" and the core then uses `X,Y`; `ScreenId`
     is a `holm-base` type that holds the `szDevice` text; rectangle =
     the full monitor, not the work area; `work` = `MONITORINFO.rcWork`; primary flag), `GetDpiForMonitor(MDT_EFFECTIVE_DPI)` / 96 as scaling and
     `refresh_mhz` from `EnumDisplaySettingsW` (`dmDisplayFrequency`; 0 or 1 = none). Sent as
     `ScreensChanged` at the first `Want(Front)`, after `WM_DISPLAYCHANGE`, after `WM_SETTINGCHANGE` with `SPI_SETWORKAREA` or a DPI
     change, and after `Resumed`. An unchanged list is not sent. The main thread reads the monitors: these messages reach the
     notch's subclass (it is a top-level window), and after a resume *H* posts a message to the notch.
   - Reduced motion: `SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION)` at the first want and after `WM_SETTINGCHANGE`;
     `ReducedMotion(!on)` is sent the first time and when the value changed.
   - Front window, on `EVENT_SYSTEM_FOREGROUND` (`SetWinEventHook`, out of context, skipping Holm's own process) and on
     `CheckFront`: `GetForegroundWindow`; its process by `GetWindowThreadProcessId`; the program name from
     `QueryFullProcessImageNameW`, kept in the map keyed by process id **and** creation time (`GetProcessTimes`), so a reused id
     never gives an old name; unreadable: empty name. **Program name** everywhere in this document (`FrontWindow.program`, clipboard `owner`,
     `Recording` `key`) is the file name without folder and without `.exe`, such as `chrome`; only the mixer's grouping and
     `Processes` (C.29) use the full path. The main thread installs the foreground hook itself, so Windows delivers it
     through the main thread's own message loop with no window or message of Holm's in between, and the main thread alone
     computes the front window and keeps the last answer sent. `fullscreen` holds only if all three hold: `SHQueryUserNotificationState`
     gives 2, 3 or 4; the program is not `explorer.exe`; the window rectangle covers the whole monitor of the notch. A front
     window on another monitor gives `fullscreen = false`. No answer from the shell: not fullscreen. `maximized` is `IsZoomed`; `on_notch_display` is true when
     `MonitorFromWindow` of the front window is the notch's monitor.
   - Covered (WIN-005): walk from the notch window upwards with `GetWindow(GW_HWNDPREV)`, at most 1000 windows; skip invisible,
     cloaked (`DwmGetWindowAttribute(DWMWA_CLOAKED)`), Holm's own and non-overlapping windows; the first one left is a cover.
     The notch's rectangle is its whole window (`GetWindowRect`, the box of `overlay-window.md`), not the click area.
     If the notch's rectangle cannot be read: covered. The core sends `Raise` only when `covers_notch` is true, never while a
     Holm menu is open or the notch is hidden (`overlay-window.md`).
   - `FrontWindow` is sent only if a field changed since the last one. The 1.5 s repeat that `notifications.md` wants is made
     by the `Overlay` area from the last value.
4. **Hooks (WIN-012, WIN-014, WIN-015).**
   - Click watch: while armed, the mouse hook reports `WM_LBUTTONDOWN` and `WM_RBUTTONDOWN` (the hook sees physical buttons;
     swapped buttons are both counted, middle and X buttons are not) with the point and time. The system events thread looks up
     `WindowFromPoint`; a window of Holm's process gives `in_holm = true`; no window under the point gives no event. The result is `PointerPressed`. Hook
     refused: the system events thread polls `GetAsyncKeyState` of both buttons every 35 ms (one of its waits) while armed, reports `Limited("clicks by poll")`
     and tries the hook again at the next `WatchClicks(true)` (`overlay-window.md` failure 9). When the watch arms, both
     buttons are read once; only presses after that are reported, by the hook and by the poll.
   - Caps Lock: on the first `VK_CAPITAL` key down of a press ("is down" in `HookState`, so a held key counts once; other keys
     meanwhile do not end it) the system events thread reads `GetKeyState(VK_CAPITAL) & 1` 60 ms later and sends
     `CapsLock(state)`. T14 checks that this thread reads the new state.
   - Media keys: the seven keys are `VK_VOLUME_MUTE`, `VK_VOLUME_DOWN`, `VK_VOLUME_UP`, `VK_MEDIA_NEXT_TRACK`,
     `VK_MEDIA_PREV_TRACK`, `VK_MEDIA_STOP`, `VK_MEDIA_PLAY_PAUSE`. `TakeKeys(set)` sets the "take" bits; which keys are in the
     set is `media.md` K1. Whether a press is taken is decided **only at its first key down**: with "take" set, the hook marks
     "this press is taken", swallows (returns 1) and posts `MediaKey`. Repeats and the release follow that mark, not the "take"
     bit: a taken press is swallowed to its release (repeats posted as `MediaKey(key, repeat = true)`), a press that began
     untaken passes on to its release even if the bit turns on meanwhile.
   - A release can get lost on the secure desktop or lock screen. On `EVENT_SYSTEM_DESKTOPSWITCH` (a second
     `SetWinEventHook`, on the hook thread, so only while it runs) and on unlock or resume (posted to it by *H*), the hook
     thread clears all "is down" and "taken" marks in its message loop.
   - Escape grab: while `GrabEscape` is on, a first `VK_ESCAPE` down is taken and posted as `EscapePressed`; its repeats and
     release are swallowed by the same mark.
   - When no cause of B.3 is left, the keyboard hook is removed and the thread ends (acceptance of WIN-014: `CapsLock` and
     `NotchOnlyPopups` off means no keyboard hook).
5. **Global shortcut (WIN-013).** `RegisterHotKey(H, 1, modifiers | MOD_NOREPEAT, key)` on the system events thread. The combo is
   a `HotKeyCombo`, a type of `holm-base` (Ctrl, Alt, Shift, Win and one key: A to Z, 0 to 9, F1 to F12, Space); how its
   text is read and recorded is `overlay-window.md`. Letters and digits are their own virtual-key codes, then `VK_F1` to
   `VK_F12` and `VK_SPACE`. Error 1409 (`ERROR_HOTKEY_ALREADY_REGISTERED`) is `Taken`; any
   other error is `Taken` too, with `Log`. `WM_HOTKEY` sends `HotKeyPressed`. `UnregisterHotKey` before every new registration
   and while the shortcut dialog records.
6. **Volume, outputs, per-app volume, microphone mute (WIN-016, WIN-017, WIN-019, WIN-036).** On the system events thread:
   - `IMMDeviceEnumerator` with an `IMMNotificationClient`; the default render device for role *multimedia*; its
     `IAudioEndpointVolume` with `RegisterControlChangeNotify`. Level is `GetMasterVolumeLevelScalar` (the device level, not the
     channels). Holm's own changes pass a fixed event-context GUID (*proposal*: one constant of this crate); a notice with that
     GUID is not reported; another notice is `Volume` with cause `Outside`, the first value and the value after a device change
     have cause `Read`. `SetVolume(level > 0)` also unmutes. `OnDefaultDeviceChanged` for render and *multimedia*
     re-registers on the new device and sends `Volume` and `OutputsChanged`. No device: `Volume` with `level = None`.
   - Outputs: active render endpoints, name from `PKEY_Device_FriendlyName` ("Unknown device" when empty), kind from the form
     factor property (headphones, headset, HDMI or digital display, speakers, else speakers), sorted by name. Sent on `ReadOutputs` and when the default or the list changes, the current one marked.
   - `ChooseOutput`: the undocumented policy configuration interface, declared by this crate: class
     `870AF99C-171D-4F9E-AF0D-E63DF40C2BC9`, interface `F8679F50-850A-41CF-9C72-430F290290C8`, in which
     `SetDefaultEndpoint(PCWSTR id, ERole role) -> HRESULT` is the eleventh method after the three of `IUnknown` (the ten before
     it are declared only to keep the place). It is called for console, then multimedia, then
     communications. The three old defaults are read first. If any of the three fails, those already changed are set back,
     `OutputChosen(op, false)` is sent and the core shows the message and the way to `ms-settings:sound` (WIN-017). If the
     interface cannot be created: `ChooseOutput` capability `Missing`.
   - Per-app volume (only while `AppVolume` is wanted): `IAudioSessionManager2` of the default render device for role *multimedia*, a
     `SessionNotification` registration, then one `GetSessionEnumerator` (Windows reports new sessions only after one listing).
     Rows are `AppRow { app, name, level, muted, playing, icon }` (`media.md`); `app` is a text: the process image path, or
     `pid:<process id>` for a session without a known file; `playing` is true if a session of the row is in state
     `AudioSessionStateActive`. Rows are made by the pure half: grouped by `app`; loudest level;
     muted only if all are; left out: system sounds session, expired sessions, Holm's process; at most 6, playing first, then by
     name; name from the session display name unless empty or starting with `@`, then the file description, then the file name;
     icon from the program file at 32 px (*proposal* size). `SetAppVolume` sets every session of the row with Holm's event
     context. A default device change while wanted re-registers on the new device (decision MED-016). A burst of changes is read once, 150 ms after the
     last (`media.md` X1); if the sound service cannot be reached: `AppVolumes(None)`. The registration is removed when the topic
     goes.
   - Microphone mute: `SetMute` on the default capture device for *console* **and** for *communications*; the state reported is
     that of *console*; no capture device: `MicMuted(None)`. Both are always tried; if one fails, `MicMuteDone` carries the error
     and `MicMuted` the state really read; nothing is set back.
     `MicMuted` belongs to the topic `Privacy`: sent at its start, after every `MuteMic` (also while unwanted), and on an
     outside change, heard by `RegisterControlChangeNotify` on the default capture device for *console*, registered again when
     `OnDefaultDeviceChanged` names another one.
7. **Loudness (WIN-018).** While `Loudness` is wanted, the loopback thread opens `IAudioClient` of the default render device for
   *multimedia* (the device of the volume, decision MED-008) in shared mode with `AUDCLNT_STREAMFLAGS_LOOPBACK`, reads every
   10 ms, and accepts 32-bit float and 16-bit integer only. One `Loudness` value goes out for every 10 ms of time while the
   client is open; loopback delivers no packet while nothing plays, and such a stretch is sent as 0. The RMS over all channels of each 10 ms block (`media.md` E2) is sent as `Loudness` on a
   bounded queue of 4, oldest dropped. Default device change: the thread reopens within 1.5 s. On an error: `LoudnessLost`, then retry after 0.5 s,
   1 s, 1.5 s and so on, at most every 5 s. Topic off: the client is stopped and released, the thread ends.
8. **Player (WIN-020).** The media thread asks `GlobalSystemMediaTransportControlsSessionManager::RequestAsync`, registers for
   `CurrentSessionChanged` and `SessionsChanged`, and per session for media properties, timeline and playback info. It reads all
   players 120 ms after the last event, at the latest 1 s after the first one, never two readings at once, and sends `Players`
   (the snapshot of `media.md`, its app name rules in M1) or `PlayersFailed`. `id` is the session's app id
   (`SourceAppUserModelId`); a second and further session of the same app id gets `#2`, `#3` in the order of the listing
   (*proposal*), and a command goes to the session that had that `id` in the last reading. Which player shows is decided by the core
   (`media.md` M2). Position and seek are relative to the reported start. `ReadCover`: the thumbnail stream on a job, at most
   8 MiB and 10 s, else `Cover(op, None)`. The snapshot names the picture by `Revision(n)`; `n` rises each time the system
   reports new media properties. A command the player refuses gives `MediaCommandDone(op, false)` and nothing else.
   `RaisePlayer`: an app id with `!` that passes the check of C.23 is a package and is started with `ActivateApplication`.
   Any other is matched to a window: the first visible top-level window without owner and without `WS_EX_TOOLWINDOW` whose
   program name (C.3) equals the app id without `.exe`, ignoring case; it is restored if minimised and gets
   `SetForegroundWindow`. `can_raise` is true if the app id is a package or such a window is there at the reading
   (*proposal*, to be tried on a real system). The answer is `PlayerRaised(op, ok)`. If the manager cannot be reached, the media thread
   tries again after 2 s, 4 s, 8 s, then every 60 s while `Media` is wanted (decision WIN-020, *proposal* for the pace).
9. **Battery, sleep and the end of the session (WIN-021).** On *H*, while `Power` is wanted:
    `RegisterPowerSettingNotification` for `GUID_BATTERY_PERCENTAGE_REMAINING` and `GUID_ACDC_POWER_SOURCE`. From `start`, for the
    whole run: `RegisterSuspendResumeNotification` and `WTSRegisterSessionNotification` for unlock. Values from
    `GetSystemPowerStatus`: `percent` is `BatteryLifePercent`, none if 255; `charging` is flag 8 of `BatteryFlag` (false if the
    flag byte is 255); `on_mains` is `ACLineStatus == 1`. Flag 128 (no battery): `Battery` capability `Missing` and `percent`
    none; 255 (unknown) leaves the capability as it is. `PBT_APMSUSPEND` sends
    `Suspending`; `PBT_APMRESUMEAUTOMATIC` sends `Resumed { slept: true }`; `WTS_SESSION_UNLOCK` sends `Resumed { slept: false }`. `ReadPower` reads the values again
    and sends `Power` (`media.md` B4), so a refused registration (`Log`) costs only the instant notice.
    End of the session: `WM_QUERYENDSESSION` answers `TRUE` and does nothing else, because another program may still cancel it;
    `WM_ENDSESSION` with a false `wParam` does nothing. With a true one the handler sends `SessionEnding` and does not return
    yet, because Windows may end the process as soon as it does: it goes on carrying out the effects queued for this thread
    (the password wipe, `tools.md`) until the program calls `session_done()`, at most 4 s (*proposal*, under Windows' own
    patience of 5 s). The program calls it where it would carry out `Exit` (`events-and-effects.md` F.3); the core and the disk
    thread run on meanwhile.
10. **Bluetooth (WIN-022, WIN-023).** Every `ReadBluetooth` is answered; a reading that fails answers `BluetoothList(op, None)`.
    A reading fails only if none of the three enumerators can be opened; one enumerator or property that cannot be read
    leaves out just that, and a failed walk of the sound filters gives `can_connect = false`.
    `ReadBluetooth` runs on a job, never twice at once (a second request while one runs gets
    the same answer).
    - Listing: for each of the enumerators `BTHENUM`, `BTHLE`, `BTHLEDEVICE`, `SetupDiGetClassDevsW(DIGCF_PRESENT |
      DIGCF_ALLCLASSES)` and `SetupDiGetDevicePropertyW`. Property keys (format id, number): address
      `{2BD67D8B-8BEB-48D5-87E0-6CDA3428040A},1`, class of device the same id `,10`; battery percent (a byte, at most 100)
      `{104EA319-6EE2-4701-BD47-8DDBF425BBE5},2`; friendly name `{A45C254E-DF1C-4EFD-8020-67D146A850E0},14`, else device
      description `,2`; container id `{8C7ED206-3F8A-4827-B3AB-AE9E1FAEFC6C},2`; "connected" (undocumented, boolean)
      `{83DA6326-97A6-4088-9453-A1923F573B29},15`, absent is `None`. Without an address property the address is the 12 hex digits
      of the instance id that follow `DEV_`, `&` or `_` and end it or are followed by `_` or `\`. No address, or all zeros: left
      out (the PC itself).
    - A device is **paired** if it has a device node (instance id `BTHENUM\DEV_…` or `BTHLE\DEV_…`); name, class, container and
      "connected" come from that node, battery from any entry of the address. The list holds every paired device and any other one
      with a battery level, merged by address, sorted by name. Of several battery values of one address the last one in the
      order of the listing wins. A device whose node has no name takes the first friendly name of its other entries, and
      only that name has its ending cut. Cutting the four name endings, the empty name "Bluetooth device"
      and the icon rule with its word lists are the pure half and copy WIN-022 exactly. The class of device is read so:
      major = bits 8 to 12; major 4 is headphones; major 2 is phone; major 5 (input) with bits 6-7 = 2 is mouse, 1 or 3
      keyboard, 0 with bits 2-5 = 1 or 2 controller. Everything else goes by the name.
    - `BtDevice { id: address, name, kind, paired, connected: Option<bool>, can_connect, battery: Option<u8> }`. `can_connect`
      is true if a Bluetooth sound filter (below) belongs to the device; the menu shows the other paired devices greyed
      (`media.md` B2).
    - Radio: WinRT `Radio::GetRadiosAsync` for kind Bluetooth; `SetRadio` first needs `Radio::RequestAccessAsync` to answer
      allowed, then `SetStateAsync`. A radio once found keeps the capability for the run. `Radio` is sent at the start of the
      topic, `None` without a radio.
    - Sound filters: every audio endpoint of any state (`EnumAudioEndpoints(eAll, DEVICE_STATEMASK_ALL)`), its
      `IDeviceTopology`, connector 0, `GetDeviceIdConnectedTo`; a filter id that contains `\\?\bth` is Bluetooth. It belongs to
      a device if it contains the address or the endpoint's container id equals the device's (hands-free parts carry no address).
    - Connect and disconnect: on each such filter part (`GetConnectedTo`, `IPart::Activate` of `IKsControl`), the property set
      `7FA06C40-B8F6-4C7E-8556-E8C33A12E54D`, id 0 (reconnect) or 1 (disconnect), flag "get", no data; done when at least one
      part accepted. The message texts are those of WIN-023 and `media.md`.
    - `BluetoothChanged` while `Bluetooth` is wanted, settled 1 s: the radio's `StateChanged` (also `Radio`), `WM_DEVICECHANGE`
      with `DBT_DEVNODES_CHANGED` on *H*, `OnDeviceStateChanged` of Core Audio, and a WinRT `DeviceWatcher` over the paired
      Bluetooth devices (*proposal*, not measured). No poll (NTF-024). Not measured: whether a
      change of a battery level alone raises one of these; if not, it shows at the next opening of the notch (*proposal*).
11. **Start with Windows (WIN-024).** The value `Holm` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, form in
    `formats-files.md`. "On" only if the value is a text that contains the running program's full path, ignoring case (`formats-files.md`
    11.3), **and** Windows' own switch is not off: the value `Holm` under
    `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run` whose first byte is odd means off (decision
    WIN-024; *proposal* for the bit, to be recorded, *Tests* T24). Turning on writes the quoted path; it does not touch the
    `StartupApproved` value; `AutostartDone` carries the state read back, so the switch then still shows what Windows will do. In a self-test the core sends neither effect (`hub.md`).
12. **Clipboard (WIN-025).** While `Clipboard` is wanted: `AddClipboardFormatListener(H)`; `WM_CLIPBOARDUPDATE` with a new
    `GetClipboardSequenceNumber` sends `ClipboardChanged { seq, owner }` (`owner`: program name from `GetClipboardOwner`, empty
    if unreadable) and reads nothing. The backend adds no delay; the waits and the judging of a new change are `tools.md` C1.
    - `ReadClipboardFormats`: `EnumClipboardFormats` names (registered names by `GetClipboardFormatNameW`, standard formats by
      their `CF_` name) and the raw bytes of `CanIncludeInClipboardHistory`; no content. If the clipboard cannot be opened or the list cannot be read, the answer
      is `Unreadable`, never an empty list.
    - `ReadClipboard(TextOrPicture)`: `Nothing` if the content then on the clipboard carries a mark:
      `ExcludeClipboardContentFromMonitorProcessing`, `x-kde-passwordManagerHint`, `Clipboard Viewer Ignore`, or
      `CanIncludeInClipboardHistory` equal to 0, short or unreadable. Else `CF_UNICODETEXT`, else `CF_DIBV5` or `CF_DIB`; else
      `Nothing`. A bitmap format gets a BMP file header in front and is decoded with `BitmapDecoder`, so every depth and
      compression it knows works; if alpha is 0 in every pixel it is set to 255; a picture that does not decode is `Nothing`.
    - `ReadClipboard(Picture)` (`tools-outside.md`): as above with the same marks, but only `CF_DIBV5` or `CF_DIB`; text on
      the clipboard is ignored.
    - `ReadClipboard(PasteText)`, a paste the user asked for (`widgets-and-text.md`, step 8.6): `CF_UNICODETEXT` only, also
      when the content is marked.
    - `WriteClipboard(content, marks)`: the content is `Text` or `PictureFile(path)`; an unreadable file answers `Busy`.
      `EmptyClipboard`, then `CF_UNICODETEXT`, or for a picture the file decoded by WinRT
      `BitmapDecoder` and set as `CF_DIBV5`, plus, for a PNG file, its bytes in the registered format `PNG` (*proposal*);
      `Private` adds an empty
      `ExcludeClipboardContentFromMonitorProcessing`. The answer carries the sequence number after the close.
    - `ClearClipboard(if_seq)`: if the sequence number is still `if_seq`, `EmptyClipboard` and `ClipboardCleared(Cleared)`. The
      backend tries 3 times, 30 ms apart, while another program holds the clipboard, then `Busy`; as soon as the number is no
      longer `if_seq` it answers `Moved` and touches nothing.
    - Reads and writes open the clipboard with 3 tries 30 ms apart (TLB-009), then `Busy`. A snipping tool is known by
      the owners `SnippingTool`, `ScreenClippingHost`, `ScreenSketch` (`tools-outside.md`).
13. **Screen pictures and capture exclusion (WIN-026, WIN-027, WIN-028).** `GrabScreen` on a job, the whole screen of that id: `GetDC(NULL)`,
    `CreateCompatibleDC`, a DIB section, `BitBlt` with `SRCCOPY | CAPTUREBLT`; if that fails, once more without `CAPTUREBLT`.
    Every handle is released in reverse order on every path, also on error (T26). `grab_frame`, called by the capturer on its own thread: the same
    with `StretchBlt` in `HALFTONE` mode, longest side 1280, and the pointer drawn with `GetCursorInfo` and `DrawIconEx`, at
    least 12 px when scaled. The signature is `grab_frame(screen id) -> Result<Picture, GrabError>`; `Picture` also carries the
    box of the screen in desktop device px at that moment; `GrabError` is `Unavailable` (the system refuses the picture: lock
    screen, secure desktop, a failed read) or `NoScreen` (no screen with that id). The screen device context is taken for each frame on that thread. No picture (`Unavailable`):
    the stream goes on (CAL-005). Exclusion: `SetWindowDisplayAffinity(hwnd,
    WDA_EXCLUDEFROMCAPTURE = 0x11)` per Holm window, `WDA_NONE` when the share ends; refused for one window: `CaptureResult`
    `Refused` and the black-rectangle rule of `overlay-window.md`.
14. **Text in a picture (WIN-029).** On a job: `OcrEngine::TryCreateFromUserProfileLanguages`; if that gives no engine but
    `AvailableRecognizerLanguages` is not empty: `TextFailed(NoLanguage)` (text of WIN-029); if that list is empty: the same, and
    capability `Missing`. The picture is decoded with `BitmapDecoder` honouring its orientation and scaled so that neither side exceeds
    `OcrEngine::MaxImageDimension`. An empty result is `TextRead` with no lines, not an error. No network is used.
15. **Network (WIN-030, WIN-031).** `INetworkListManager` with an `INetworkListManagerEvents` connection point on the system
    events thread. `Online(Online)` if the connectivity has 0x40 or 0x400, else `Online(Offline)`; if Windows cannot say (an
    error), `Online(Unknown)` is sent, which the core ignores, so nothing is announced (WIN-030). `Online` is sent once at every start of the topic, when it can be
    said, and then on each change.
    `NotifyIpInterfaceChange` is registered too; on either notice, settled 1 s, `Adapters` is sent if it changed, and once at
    every start of the topic: every adapter that is up (`GetAdaptersAddresses`) as `Adapter { name, description, windows_vpn, tunnel,
    addresses, default_route }`. `windows_vpn` is interface type PPP (a connection of Windows' VPN settings), `name` then its
    name; `tunnel` is interface type tunnel; `default_route` marks the holder of the default route with the lowest metric
    (`GetIpForwardTable2`, IPv4 and IPv6 routes; an adapter holds the mark if it has either). Loopback adapters are left
     out; `name` is the friendly name and `description` the adapter description; `addresses` are all unicast IPv4 and IPv6
     addresses; in `LinkInfo` "temporary" is `SuffixOrigin == IpSuffixOriginRandom` and `adapter` is the description. The `NotifyIpInterfaceChange` watch is registered at `start` and stays for the whole run;
    `NetworkChanged` is sent whenever the adapter list changes, with or without the topic `Connectivity`. The program also tells the dialler `network_changed()`. `adapters()`, a plain function callable
    from a network thread, returns the same `Vec<Adapter>` as the event; each of its addresses carries its prefix length. `ReadLink` answers within 3 s with
    `Link(op, Option<LinkInfo>)`, holding what is known by then, `None` without a network. `LinkInfo { wifi, name: Known or
    Hidden or none, bars, link_bps, addresses with a temporary flag, gateways, dns, dhcp, dns_suffix, mac, adapter }` comes
    from one adapter: that of the internet profile (WinRT `NetworkInformation::GetInternetConnectionProfile`), else the first
    with a gateway. Addresses, gateways, DNS servers, DHCP, suffix, MAC, speed and name come from `GetAdaptersAddresses`; Wi-Fi
    or cable, the Wi-Fi name (`WlanConnectionProfileDetails`; refused: `Hidden`, page text of WIN-031) and the signal bars from
    the profile. No packet is sent.
16. **USB sticks (WIN-032).** `WM_DEVICECHANGE` on *H* (the reason it is a real top-level window): `DBT_DEVICEARRIVAL` and
    `DBT_DEVICEREMOVECOMPLETE` of type volume. A drive counts if `GetDriveTypeW` is `DRIVE_REMOVABLE` and
    `GetVolumeInformationW` succeeds; label empty: "USB drive"; size and free space from `GetDiskFreeSpaceExW`. Drives already
    there at the first want are listed without A and B, with `at_start` set. `Drive.id` is the drive's root (`E:\`); `label`
    carries no drive letter (the core adds "(E:)"). `ReadSystemDisk` reads free and total of
    `%SystemDrive%` on a job; `OpenStorage` opens `ms-settings:storagesense` (C.23). `Eject` on a job, answered by `Ejected`,
    the five answers of WIN-032:
    - not `DRIVE_REMOVABLE` (checked again now): "Not a removable drive", and nothing more;
    - the volume cannot be opened or gives no device number (`IOCTL_STORAGE_GET_DEVICE_NUMBER`): "Can't find the drive";
    - no disk in the disk interface list has that number, or `CM_Get_Parent` fails: "Can't find the device";
    - `CM_Request_Device_EjectW` on the parent, three tries 500 ms apart; vetoed at the last: "It's still in use – close what's
      open on it"; any other failure: "It didn't let go".
17. **Microphone and camera in use (WIN-033 to WIN-035).** Always on while `Privacy` is wanted, which the core wants while the
    setting `Privacy`, `Calls` or `PauseForCalls` is on (call recognition).
    What is sent is `Recording` (the microphone list) and `Camera`, each the full list, once when the topic starts (also if
    empty) and at each change. `key` is the program name (C.3), or for a package record the package name: the subkey (the package family name) up to
      its `_`; `name` is the shown name; `since` is a wall
      time. Holm's own sessions and records are left out. A microphone program whose file cannot be read is not listed
      (WIN-033). A camera program that cannot be read is listed with an empty `name` and an empty `key`
      (conflict 4); `notifications.md` then says "An app is using the camera" (NTF-015).
    - Microphone: every active capture endpoint's `IAudioSessionManager2`, session notifications and session states; a session
      that is active counts, muted or not; the program from the session's process id. A change is sent
      after 150 ms without further change. "Since" is when this backend first saw the session.
    - Camera: the Media Foundation sensor activity monitor (`MFCreateSensorActivityMonitor`); reports give the processes per
      camera. If the monitor cannot start: capability `Limited("registry only")`.
    - Registry record (both, read always): `RegNotifyChangeKeyValue` (subtree, name and value changes,
      asynchronous with an event) on `HKCU\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone`
      and `\webcam`; settled 300 ms; a subkey is in use if `LastUsedTimeStart > 0` and `LastUsedTimeStop == 0`; `NonPackaged\`
      subkeys name a path with `#` for `\`. While anything is in use, every 5 s:
      package records older than 12 h are dropped, and the program of each open `NonPackaged` record must run with a creation time before the record's start, otherwise it is dropped. No
      timer runs while nothing is in use.
    - Merging. Microphone: while the session source works, its list is the list and microphone records are not used; if it
      fails, the records are. Camera: the monitor's list, plus every open record whose program the monitor has never named in this
      run (old virtual cameras appear only there). A packaged app is matched by family name: the backend asks each process the
      monitor names with `GetPackageFamilyName`, and a package record with a family name seen there counts as named; its
      earlier "since" goes to that process's entry, whose `key` stays the program name. The same program twice is one entry with the earlier "since"; a program still
      in the next list keeps its "since".
    - Names: the known product name, else the file description if at most 30 characters, else the file name; for packages the
      known name of the package's last dotted part (before `_`), else that part with a blank before each inner capital. Known
      names, by file name, any case: chrome Chrome, msedge Edge, firefox Firefox, brave Brave, opera Opera, librewolf LibreWolf,
      discord Discord, teams, ms-teams, msteams and microsoftteams Teams, zoom Zoom, slack Slack, telegram Telegram, signal
      Signal, skype Skype, whatsapp and whatsappdesktop WhatsApp, obs64 and obs32 OBS Studio, resolve DaVinci Resolve,
      ciscocollabhost and webexmta Webex, windowscamera Camera, windowssoundrecorder Sound Recorder.
18. **Notifications (WIN-037 to WIN-039).** Only while `Notifications` is wanted.
    - Listener: `UserNotificationListener::Current`; `GetAccessStatus`; `RequestAccessAsync` only on `AskNotificationAccess`,
      which the core sends only as `notifications.md` N7.3 says (never for a synced change); it is answered by
      `NotificationAccess(op, granted)`. No listener type: capability `NotificationTexts` is `Missing`; refused:
      `Limited("no access")`.
    - `RefreshNotifications` runs on a job, never two at once: check the access status **every time** (decision WIN-037), then
      `GetNotificationsAsync(Toast)`, and answer `Notifications(op, ..)` with the whole list, or `AccessRefused` (the status
      is not "allowed"), `NoListener` (no listener type) or `Failed` (any other error, with `Log`: the core keeps what it
      has, the read is over, the next cause reads again). Every read is answered. What is new, changed or gone is judged by
      `notifications.md`.
      Each `SystemToast`: `id` = `UserNotification.Id`; `app_id` = `AppInfo.AppUserModelId` (empty if none; `AppInfo.Id` is
      often empty), the same text as the database's `PrimaryId`; `app_name` = `AppInfo.DisplayInfo.DisplayName`; `lines` =
      the text elements of the `ToastGeneric` binding, in order; `ticks` from `CreationTime`. A notification that cannot be
      read is skipped.
    - Database watch (WIN-038, architecture 3.5): `ReadDirectoryChangesW` on `%LOCALAPPDATA%\Microsoft\Windows\Notifications`,
      file names and last write. After a change of `wpndatabase.db` or its `-wal` file the backend compares the fingerprint
      0.7 s and 2.5 s later, and also once every 60 s as a safety look: size and write time of `wpndatabase.db` and `-wal`, plus
      the first 48 bytes of `-shm` read with full sharing. Unchanged: nothing more. After every change of the fingerprint
      `NotificationsChanged` is sent, also when the badges cannot be read.
    - Changed: on a job, copy `wpndatabase.db` and `-wal` (opened sharing read, write and delete) into a new folder under the
      private temporary folder of purpose `Badges` (`formats-files.md` 10.4), open the copy **for reading and writing** (never
      create; SQLite must be able to take in the log), query, and delete the folder at once, also after an error. Folders left
      over by a crash are removed when `Notifications` is first wanted. Query:
      `select h.PrimaryId, n.Payload, n.Id, n.ArrivalTime from Notification n join NotificationHandler h on h.RecordId =
      n.HandlerId where n.Type = 'badge' order by n.ArrivalTime, n.Id`.
    - Badges: `PrimaryId` is the app id (compared ignoring case); the payload is UTF-8 XML and the badge's value is the text of
      `value="…"`; the last row per app wins. `Badges` carries the whole set as `(app_id, count, at)`, `at` the arrival time
      as `Wall`: the column is read as a Windows file time (100 ns since 1601, *proposal*, proven by T38 with a badge made
      on the test system); a value that gives a time before 2000 or more than a day ahead is replaced by the time of the
      read. The count:
      a whole number of 0 or more is `Some`, a symbol or any other value `None`; an app without a badge is not in the set.
    - `Badges` is also sent once at every start of the topic `Notifications`, with the whole set (also if empty), when the
      database can be read.
    - The database is missing, locked or of another structure: `CapabilityChanged(BadgeCounts, Limited("no numbers"))`, `Log`
      once, no `Badges`, no new copy until the fingerprint changes again and at least 60 s have passed (WIN-038 proposal);
      `NotificationsChanged` is still sent at a changed fingerprint (at most once a minute then), so texts still arrive.
      `diag.log` counts how often the 60 s look found a change that no folder event announced.
    - Logos: `AppInfo` of the notification's app, `DisplayInfo::GetLogo` at 64 px, at most 1 MiB and 5 s; caches as in *State*.
      The job decodes it with `BitmapDecoder`; `Logo(op, picture)` carries the pixels (width, height, premultiplied BGRA as
      under *Pictures*, not RGBA, so that there is one pixel format), not the encoded bytes.
19. **Secrets and the user name (WIN-040, WIN-050).** Plain functions. `seal`: `CryptProtectData(plain, entropy = purpose bytes,
    CRYPTPROTECT_UI_FORBIDDEN)`; `open`: `CryptUnprotectData` with the same entropy. The three purposes are the ASCII texts of
    `formats-files.md` and `formats-identity.md` without an end mark; this backend takes them as `&'static [u8]` from
    `holm-data` and never builds them. A blob that does not open (another user, PC or purpose, or one changed byte) is
    answered as `NotMine`, not an error. So is every other failure, a system that is not ready included: there is no third
    answer, because 2.10.1 treats every failure alike and nothing is written either way (`crypto.md` A.5 tries again).
    `open` and `open_foreign` return `Result<Vec<u8>, NotMine>`; `seal` returns `Result<Vec<u8>, SealFailed>`, on which the
    caller refuses the change (`storage.md` S7, `SaveError::Seal`).
    `open_foreign` passes no entropy and is called only by the AI pass after consent (AI-018).
    A buffer Windows returned with a plain secret is overwritten with zeros (volatile writes) before `LocalFree`; the returned
    copy belongs to the caller, which wipes it, and is never logged. `user_name`:
    `GetUserNameExW(NameDisplay)` trimmed, else (empty or failed) `GetUserNameW`, cut to at most 40 UTF-16 units; a cut
    that would split a surrogate pair drops both halves.
    `computer_name()`: a plain function, `GetComputerNameW` (the NetBIOS name, what 2.10.1 sends as the sender of own notes,
    `formats-notes.md` 5, item 2). The app reads it once and hands it on as a text; it is not cleaned or cut.
20. **Handy (WIN-041, WIN-042).** The rules are `formats-neighbours.md` 10.1 to 10.3. `Job(FindHandy)`: the uninstall entry of
    this user (`HKCU` `…\Uninstall\Handy` only), else `%LOCALAPPDATA%\Handy\handy.exe`, a file and not a link; sends `HandyFound(path)` and, when Handy's
    `settings_store.json` says its bar is off, `HandyOverlayOff`. `StartHandy(path)`: only if no process `handy` runs and the path
    found again equals it; `CreateProcessW` with `--start-hidden`, hidden, no shell. The release page is opened with `Open`
    (decision 21: Holm downloads nothing). While `Dictation` is wanted: `SetWinEventHook` for show, hide and destroy over all
    processes, out of context; a window of process `handy` with class `Tauri Window` and title `Recording` shown means listening:
    a location hook for that process only is added. Listening means such a window exists and is visible, on a screen or
    not (`formats-neighbours.md` 10.1). `HandyListening(true)` is sent when that becomes so (also at the start of the topic, if a
    bar is there already: one `EnumWindows`) and again each time the visible bar is found back on a screen,
    and the core answers with `MoveHandyBar` (to −32000, −32000; size, order and focus unchanged, `SWP_ASYNCWINDOWPOS`; never
    hidden or closed). While listening, a check every 1 s that the window still exists and is visible. Hidden or gone:
    `HandyListening(false)`. A call into Handy's window uses `SendMessageTimeoutW` with 200 ms and `SMTO_ABORTIFHUNG`, so a
    hanging Handy never blocks.
21. **Location and sounds (WIN-043, WIN-044).** `AskPosition` on a job: WinRT `Geolocator` with `DesiredAccuracyInMeters =
    10000`, `GetGeopositionAsync(maximumAge 24 h, timeout 10 s)`, the whole call cut at 12 s; refused, off or late:
    `PositionFailed`. The result is rounded to 0.1° (half to even, `formats-neighbours.md` 6.2) before it leaves the backend; no
    permission is asked. Sounds: `PlaySoundW` with `SND_ASYNC | SND_NODEFAULT`. `Play(Alarm)`: `%WINDIR%\Media\Alarm01.wav`, else
    `MessageBeep(MB_ICONEXCLAMATION)`. `Play(Chime)`: the bundled WAV, compiled into the program and handed to the backend by
    `set_chime` as `&'static [u8]`, played with `SND_MEMORY`; refused: `MessageBeep(MB_ICONASTERISK)`. `StopSound`:
    `PlaySoundW(null)`. A new sound replaces the running one (async play does that by itself).
22. **Call devices (WIN-045, WIN-046).** `OpenCallDevices` starts one thread for each named device; `CloseCallDevices`
    ends the threads of the named devices and releases them (the camera is switched off and on this way). Each device is
    answered on its own by `CallDevice`. The queues are types of `holm-base`, made by `holm` and handed to the backend with
    the call (`streams-and-calls.md`, *What the links and threads do by themselves*):
    - the queues of a call also carry the camera function (below);
    - microphone: the thread pushes blocks of 160 samples, 16 kHz mono 16-bit (10 ms), to a bounded queue;
    - speakers: the thread takes pieces of the same format from a second queue and applies the 240 ms and 60 ms rules of
      S.3 there;
    - camera: the thread calls the function that `holm` put into the queues with the newest frame, top-down BGRA with width and height,
      at most every 66 ms; that function scales, encodes and passes on the picture.
    - Sound: default capture and render devices for role *communications*, `IAudioClient2::SetClientProperties` with category
      `AudioCategory_Communications`, shared mode, 16 kHz mono 16-bit through the audio engine's conversion
      (`AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM`). Read and write every 10 ms. Render buffer 500 ms; what does not fit is dropped. An
      `IMMNotificationClient` on the session thread: a new default for *communications* is opened at once and the old one closed
      after the new one runs (decision WIN-045), then `CallDeviceSwitched`; if the new one fails, the old one stays and
      `CallDevice(.., Failed)` is sent. A
      vanished device: retry 0.3 s, doubling to 3 s (microphone), at most once a second (speaker). Errors: 0x80070005
      `Blocked`, 0x80070490 `Missing`, 0x8889000A `InUse`, else `Failed`.
    - Camera: WinRT `MediaCapture` with `SharingMode::SharedReadOnly` when exclusive fails; front panel first; the format rule
      of WIN-046 within 640 × 480 (`streams-and-calls.md`, step S.5); a frame reader asks for `Bgra8` and keeps only the newest frame. 0xC00D3704 and 0xC00DABE4 are `InUse`; access denied is `Blocked`.
      `CloseCallDevices` disposes everything.
23. **Open, show, known folders (WIN-047, WIN-048).** The target check is the pure function of SET-024 (`storage.md` S11) and
    runs first: for a link, and for a local path the rules 1, 2, 4 and 5 (the backend reads the link state and the first
    256 bytes). Rule 3 (no ending) is for the asking area, which knows where the file came from and sends `ShowInFolder`
    instead. A refused target is `OpenFailed(op)`. `OpenTarget` (`ai-usage.md` step 17): after its path checks,
    `ShellExecuteExW` with verb `open`; answers `Opened(op, bool)`. `Open` (web pages, files, `ms-settings:` pages): `ShellExecuteExW` with verb `open`. `ShowInFolder`:
    `%WINDIR%\explorer.exe` (path from `GetWindowsDirectoryW`, never searched) with `/select,"<path>"`; a whole drive opens the
    drive. `Activate`: `IApplicationActivationManager::ActivateApplication` with the checked app id. Success is `Opened(op)`,
    refusal or failure `OpenFailed(op)`. `CheckPaths`: per path `Present`;
    `Unreachable` if the root of the path (the drive `X:\` or `\\server\share`) cannot be opened (no such drive letter, device
    not ready, network name or path not found) or does not answer within 3 s (*proposal*; each path is asked on a helper thread
    that is left behind when the time is up; this helper is a plain `std::thread`, because it owns nothing and may never
    end, and its panic counts as `Unreachable`); `Missing` only if the root is there and the file or folder is not. `known_folder`: `SHGetKnownFolderPath` for Downloads (fallback `%USERPROFILE%\Downloads`) and Screenshots (none:
    `None`); system drive from `%SystemDrive%`; the storage page is `ms-settings:storagesense`.
24. **Small database reader (WIN-051).** `winsqlite3.dll` loaded at run time (architecture 6.3). `foreign_rows` opens another
    program's live file with `sqlite3_open_v2` read only (URI `file:…?mode=ro`); only Holm's own copy of C.18 is opened for
    writing (never `SQLITE_OPEN_CREATE`); links refused before opening; `sqlite3_busy_timeout(500)`; the key is bound as a parameter,
    never put into the text; one value at most 64 KiB, larger is refused. The signature is
    `foreign_rows(file, query, key: Option<&str>) -> Result<Vec<Vec<Cell>>, ForeignError>`, `Cell` being null, integer, text or
    bytes; it is read only. `ForeignError` is `Unavailable` (no `winsqlite3.dll`, no file, or a link), `Open`, `Query` or `TooLarge`. The badge query of C.18 is inside the backend and does not go through it.

25. **Exact timing (WIN-007): not built** (rule R9). The effect `HighResTimer` is accepted and does nothing; Windows'
    timer resolution is never raised. A measurement of the new program decides whether that changes.
26. **Folder watches (`WatchFolder(Downloads)`, topic `Screenshots`).** At each start of a watch the folder is asked from
    Windows (C.23), so a moved folder is found. `ReadDirectoryChangesW`, not recursive, on the system events thread. A missing
    Downloads folder: its parent is watched until it appears. A lost batch (buffer overflow): the folder is listed and compared with the
    last listing.
    - Downloads: `FolderListing` with the files directly in it when the watch starts. If the folder is missing then,
      `FolderListing` is sent empty at once; when the folder appears, `FileAppeared` is sent for each file in it (no second
      listing). After that `FileAppeared`, `FileRenamed(from, to)` (one event for a rename) and `FileDeleted`. The backend reads no sizes on a
      timer: `ReadFileFacts` (a job) answers per path the size, the write time, the first 256 bytes and whether it is a link or a folder.
      Links are not followed. `head` is absent if the content could not be read (`storage.md` S11 rule 5) and empty for a
      folder or a link.
    - Screenshots: `ShotFolderChanged { path, named_only: false }` when the folder is found at the start of the watch, `ShotFile(path)` for
      each PNG created or renamed directly in it. No Screenshots folder at the start of the watch: its parent is watched until it
      appears, as for Downloads; then `ShotFolderChanged` is sent and `ShotFile` for each PNG already in it (TLB-008, chosen
      over the restart edge case of WIN-048).
27. **Drag and drop (TLA-028 to TLA-031).** On the main thread. After `Create` of the notch, `RegisterDragDrop` with the
    backend's `IDropTarget`; `Destroy` revokes it.
    `DoDragDrop` runs its own message loop, so it must not be called from inside a `winit` callback, which would hold back
    all later events: `StartDrag` posts a message to the notch and the subclass procedure calls `DoDragDrop`, so timers and
    drawing go on during the drag (*proposal*, T49). `DragEnter` sends `DragEntered { paths, from_holm }`, once per drag and before
    the first `DragOver` (`paths` empty for a drag without files); `DragEnter` and `DragOver` send `DragOver { point }`, `DragLeave` sends
    `DragLeft`. The effect returned at once is decided here without asking the core:
    `DROPEFFECT_COPY` if the data holds `CF_HDROP` and Holm's own drag is not running, else `DROPEFFECT_NONE` (never move or
    link, so a source never deletes its file). `Drop` sends `DropOffered` with the paths of `CF_HDROP` (none for text or pictures from a browser) and
    `from_holm` false: Holm's own drag is refused above, only its `DragEntered` says `from_holm`. `StartDrag`: `DoDragDrop` with a `CF_HDROP` data object (its
    `IDropSource::QueryContinueDrag` cancels on Escape: `DropDone { accepted: false }`, TLA-031), effects copy, move and
    link (*proposal*); it returns when the user lets go: `DropDone { taken, accepted }`, `accepted` if a target took it (then
    `taken` is all paths), else `taken` is the paths that no longer exist.
28. **Proxy, locale and clock** (architecture 6.1; plain functions). `Proxy` is a blocking function
    `lookup(url) -> ProxyAnswer`; its rules are `dialler.md` step 2, certificate checks `dialler.md` step 7. The calls:
    `WinHttpGetIEProxyConfigForCurrentUser`; with automatic detection or a script address, `WinHttpGetProxyForUrl` (auto detect
    by DHCP and DNS, or the script); if neither is set or both fail, the fixed proxy text: of `http=…;https=…` the `https`
    entry, of a bare `host:port` list every entry, unless the host matches the bypass list (entries split at `;` or blanks, `*`
    as wildcard, `<local>` = names without a dot); else `Direct`. Windows gives no user or password. Returned strings are freed
    with `GlobalFree`. `locale()`: the interface language (first of `GetUserPreferredUILanguages`), the format locale
    (`GetUserDefaultLocaleName`) and its decimal sign (`GetLocaleInfoEx`, `LOCALE_SDECIMAL`). `offset_at(wall) -> i32` gives the
    UTC offset of that moment in minutes from the system's zone rules, without waiting; it reflects a changed zone once
    `ClockChanged` is sent. `mono_now()` counts sleep (interrupt time including suspend).
29. **Processes** (`ai-usage.md`). `info(pid) -> Option<{ started, program }>` (`program` is the full path): `OpenProcess` with "query limited
    information", `GetProcessTimes`, `QueryFullProcessImageNameW`. `run(program, args, folder, time_limit, output_limit) ->
    { exit, output }`: `CreateProcessW` with `CREATE_NO_WINDOW`, input closed, error output discarded, no shell; the process
    is in a job object before it runs, and closing the job at the time limit ends the whole tree. `output` keeps the first
    `output_limit` bytes and the rest is read and thrown away, so a length of `output_limit` means "too long"; `exit` is none
    for a program ended at the time limit or not started.

30. **File dialogs.** `IFileOpenDialog` on a thread of its own in the single-threaded apartment (*proposal*), so no other
    thread waits for it. `PickFiles`: existing files, several. `PickDesignFile`: one existing file, filter `*.json`.
    `PickCodeFile`: one existing file, filter `*.json *.txt *.uri *.2fas`. `PickProgram`: one existing file, filters `*.exe;*.lnk;*.url;*.appref-ms` and any
    file; answers `ProgramPicked(OpId, Option<PathBuf>)`. Cancel or failure answers no path. The dialog's owner
    is the Holm window (`WindowId::Hub`) if it is open, so it is modal to it as usual; else it has none.

### D. State table of a wanted topic

Every topic of `WantedEvents` (and each hook) has these states. Events: W+ (`Want(true)`), W− (`Want(false)`), OK (the
registration succeeded), ERR (it failed), CH (the system reports a change), T (the backend's retry time came). There is no
event for the end of the program (A.3).

| State | W+ | W− | OK | ERR | CH | T |
| --- | --- | --- | --- | --- | --- | --- |
| `Off` | register; `Starting` | stays | not possible: ignored | not possible: ignored | ignored (nothing registered) | ignored |
| `Starting` | stays | unregister when OK arrives; `Stopping` | send current value; `On` | `Log`; `Retrying` if timed, else `Failed` | queued; sent after OK | ignored |
| `On` | stays | unregister; `Off` | ignored | `Log`; `Retrying` if timed, else `Failed` | send if changed | ignored |
| `Retrying` | stays | cancel timer; `Off` | not possible: ignored | ignored | ignored | register; `Starting` |
| `Failed` | hooks: register; `Starting`. Others: stays | hooks: `Off`. Others: stays | not possible: ignored | ignored | ignored | ignored |
| `Stopping` | `Starting` again after removal | stays | unregister; `Off` | `Off` | ignored | ignored |

A failed registration changes no capability by itself, so no switch disappears because of it. Capabilities change only as
the table in *State* and the steps say (a refused mouse hook: `ClickWatch`; a refused keyboard hook: none).

"Send current value", per topic: `Front`: `ScreensChanged`, `ReducedMotion`, `FrontWindow`. `Volume`: `Volume` (cause
`Read`) and `OutputsChanged`. `AppVolume`: `AppVolumes`. `Media`: `Players` or `PlayersFailed`. `Power`: `Power`. `Bluetooth`:
`Radio`. `Connectivity`: `Online` and `Adapters`. `Drives`: one `DriveArrived` (`at_start`) per drive. `Privacy`: `Recording`,
`Camera`, `MicMuted`. `Notifications`: `Badges`. `Dictation`: `HandyListening(true)` if a bar is there. `Screenshots`:
`ShotFolderChanged` if the folder exists. `CapsLock`, `MediaKeys`, `Loudness` and `Clipboard` send nothing until something
happens.

Timed topics and their pace: the media manager as in C.8; loopback as in C.7; registry and folder watches (the Downloads
watch included, which this table treats like a topic) after 60 s. Hooks are tried again at the next want only; all others
never (`Missing` until the next start).

## When something goes wrong

| Step | What fails | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| A.1 | a system library cannot load | the feature behind it is hidden | everything else | next start |
| C.1 | the lock file cannot be opened (no rights, disk full) | "Holm can't use its data folder."; Holm runs, saves nothing (`first-start.md` P1) | the data, read only | every 10 minutes |
| C.2 | `SetWindowRgn` refused | nothing; old click area stays | old region | next `SetHitRect` |
| C.2 | `SetForegroundWindow` refused | the text field does not get keys; the notch stays usable by mouse | — | next click |
| C.3 | program name unreadable | browser and fullscreen rules see an empty name | — | next front change |
| C.4 | hook refused | very short clicks may be missed (poll); Caps Lock hint or key takeover silent; `Log` | other features | next want |
| C.5 | shortcut taken | the texts of `overlay-window.md` | setting | next change |
| C.6 | output switch refused | the old output stays ticked; the message of WIN-017 and a button to Windows' sound settings | all three defaults as before | next pick |
| C.6 | no output device | "none" instead of a level | — | default-device event |
| C.7 | loopback cannot open | bouncing bars | — | 0.5 s up to 5 s |
| C.8 | media manager unreachable | no player until it answers | — | C.8 pace |
| C.10 | Bluetooth read fails | last values stay; `Log` | last list | next notch open or device notice |
| C.10 | radio or connect refused | "Can't turn Bluetooth on" / "Can't turn Bluetooth off" / "Can't connect …" / "Can't disconnect …" | — | next click |
| C.11 | `Run` key not writable | the message of SET-008 | value as before | next switch |
| C.12 | clipboard busy | the item is not taken | — | next clipboard change |
| C.13 | grab fails | "no picture" | — | next request |
| C.13 | exclusion refused | black rectangles in the stream | — | next share |
| C.14 | no OCR language | the button is not offered, or the text of WIN-029 | — | next request |
| C.16 | eject vetoed or failed | one of the five texts of WIN-032 | the drive | next click |
| C.18 | access withdrawn | texts gone at the next opening, counts stay, the hint returns | counts | each opening with `Messages` on |
| C.18 | database unknown or locked | no numbers; everything else works | last counts are dropped | after the next change, at most once a minute |
| C.19 | a seal does not open | handled by SET-014 and CRY-004 | the file, untouched | — |
| C.20 | Handy's settings say its bar is off | "Turn Handy's overlay on" / "Handy › Settings" for 5 s (`tools-outside.md`) | — | next `FindHandy` |
| C.26 | a folder cannot be watched | no download line or screenshot card; `Log` | — | after 60 s |
| C.28 | the proxy question fails | as `Direct` (`dialler.md`) | — | next connection |
| C.22 | call device | "blocked", "missing", "in use", "failed" (CAL-020 to CAL-022) | the call | as C.22 |
| any | a panic in a backend thread | nothing; the program reports `WorkerDied`, the core sends `RestartWorker` (`events-and-effects.md` part E); the new thread registers again from what was asked for (*State*) and sends current values | the core's state, the asked-for set | growing pauses |

A panic inside a hook procedure is caught at the procedure's edge; the key is passed on and the hook stays (*Tests* T14).
Every `Log` line carries area `win`, a code and the Windows error number, never a name, path or text (architecture 9.3).

## Limits

| What | Value | Set by |
| --- | --- | --- |
| Front-window check | 1.5 s, plus each foreground event | WIN-005, WIN-011, architecture 3.5 |
| Windows walked for "covered" | 1000 | WIN-005 |
| Click poll when the hook fails | 35 ms, only while armed | WIN-012 |
| Caps Lock read delay | 60 ms | WIN-014 |
| Volume key step | to the next even percent | WIN-015 |
| Loudness read | 10 ms; queue 4; retry 0.5 s steps to 5 s; follow a new default within 1.5 s | WIN-018 |
| Mixer rows | 6 | WIN-019 |
| Cover | 8 MiB, 10 s | WIN-020 |
| Mic settle, registry settle, record check | 150 ms, 300 ms, 5 s only while in use | WIN-033, WIN-035 |
| Store records | 12 h | WIN-035 |
| Clipboard clear tries | 3, 30 ms apart | `tools.md` |
| Network details | answered within 3 s | NTF-025 |
| Clipboard open tries | 3, 30 ms apart; the waits before a read are those of `tools.md` C1 | WIN-025 |
| Frame size and pace | longest side 1280, every 42 ms (asked by the stream); pointer at least 12 px | WIN-027 |
| Black rim | 8 px | WIN-028 |
| Eject | 3 tries, 500 ms apart | WIN-032 |
| Fingerprint | 48 bytes of `-shm`; compare 0.7 s and 2.5 s after a folder event; safety look 60 s | WIN-038, architecture 3.5 |
| Logos | 1 MiB, 5 s, 128 kept, 256 names without logo | WIN-039 |
| User name | 40 characters | WIN-040 |
| Handy check | 1 s, only while dictating; 200 ms per message to Handy | WIN-041 |
| Location | 10 km, 24 h old, 10 s, 12 s in all, 0.1° | WIN-043 |
| Call devices | 10 ms; speaker buffer 500 ms; mic retry 0.3 to 3 s; speaker retry 1 s | WIN-045 |
| App id | 200 characters, `[A-Za-z0-9._!-]`, starts with a letter or digit, no `..` | WIN-047 |
| Foreign database | one value 64 KiB, busy 500 ms | WIN-051 |
| Restart wait for the lock | 10 s | WIN-002 |
| Hook procedure | no lock, no allocation; budget 1 ms (*proposal*, measured in T15) | WIN-014 |
| Settle times | Bluetooth and adapters 1 s; mixer 150 ms; players 120 ms, at most 1 s | NTF-024, WIN-019, MED-004 |
| Idle wake-ups of this backend | front check 40 a minute, database safety look 1 a minute; nothing else | architecture 3.5 |

## Windows and Linux

This whole document is the Windows half; `platform-linux.md` is the other with the same traits. Only on Windows: capture
exclusion (Linux paints black), the registry privacy record, the notification database and its badge counts, the Store
process check, moving Handy's bar, the foreign DPAPI value, and `Raise`. The pure halves (row building, icon words, fingerprint
compare, clipboard marks, combo text, path checks) compile and are tested on Linux too (architecture 6.4).

WIN-053: Holm is not signed until the owner buys a certificate (decision 20). The release job is built so that signing can be
switched on: then `Holm.exe`, also inside the ZIP, is signed with a time stamp and verified before anything is published, and
the release stops if that fails. No text of Holm tells users to turn SmartScreen or Smart App Control off. A blocked first start after an update is
handled by `update.md` (UPD-008).

## Tests

Pure tests run everywhere with recorded answers; "real" tests run on the Windows CI runner with real windows, registry and
clipboard; "manual" are on the release list. A recorded answer is a plain struct of raw values (the input of a pure function),
written as a literal in the test; database fixtures are built by the test from SQL text, with made-up data.

| Test | Proves | Kind |
| --- | --- | --- |
| T1 | WIN-001: with `EmptyPlatform` and the scripted backend with every capability forced `Missing`, every call returns `Unsupported` (the Windows exceptions are those of A.4) and nothing panics; on Windows `MediaKeys`, `AppVolume`, `Location`, `Calls` are `Available` | pure + real |
| T2 | WIN-002: two copies, new against 2.10.1 both ways, one runs and the first is woken; the tag vector of `formats-files.md` | real |
| T3 | WIN-003: a test editor keeps the focus after a click on the notch; the notch is not in the Alt+Tab list or taskbar after hide and show | real |
| T4 | WIN-004: a click 50 px beside the closed notch reaches the window below; region recomputed at 150 % | real |
| T5 | WIN-005: a second topmost window over the notch is undercut within 1.5 s; no `SetWindowPos` in 10 minutes uncovered; none while a menu is open | real |
| T6 | WIN-006: typing lands in Holm after a click; after Escape the next click does not take the focus; a timer-driven take is refused | real |
| T9 | WIN-009: Prism corners round after a DPI change, square when maximized | manual |
| T10 | WIN-010: recorded monitor lists: unplugged chosen screen gives the primary; scaling change gives a new `ScreensChanged` | pure + manual |
| T11 | WIN-011: rule table of the three conditions with recorded shell states 2, 3, 4 and others; a reused process id with a new creation time gives the new name; F11 in a browser is seen within 1.5 s | pure + manual |
| T12 | WIN-012: injected press of 10 ms closes; press in a Holm menu does not; no hook and no timer while `Off` | real |
| T13 | WIN-013: `alt+ctrl+n` registers Ctrl+Alt+N; a second program holding Ctrl+H gives `Taken` | real |
| T14 | WIN-014: holding Caps Lock 2 s gives one "on", read correctly on the system events thread; a panic in the procedure passes the key | real |
| T15 | WIN-014, WIN-015: with the main thread blocked 2 s, injected keys reach a test window without delay (time measured) | real |
| T16 | WIN-015: 38 % plus "louder" gives 40 %; with no player play/pause passes; player gone between press and release: both swallowed; "take" turned on during a held key: press and release both pass | pure + real |
| T17 | WIN-016: an outside volume change gives `Volume`; Holm's own does not; a new default is followed | manual |
| T18 | WIN-017: forced failure of the second default sets the first back and sends `Err` | pure (scripted COM answers) |
| T19 | WIN-018, WIN-019: loopback ends on pause; three sessions of one program are one row and all move | manual |
| T20 | WIN-020: player choice table; a 20 MB cover gives none without a hang; the manager missing at start is found later | pure + manual |
| T21 | WIN-021: recorded power broadcasts give one event per percent; a desktop gives no battery; resume gives `Resumed` | pure + manual |
| T22 | WIN-022: name endings, icon words ("MX Keys" keyboard, "MX Master 3" mouse), merge by address; two opens during a 3 s read run one read | pure |
| T23 | WIN-023: no radio hides the button; a mouse is listed and its row cannot be clicked; a headset connects | manual |
| T24 | WIN-024: on writes the quoted path, off removes it; an entry written by 2.10.1 reads "on"; the `StartupApproved` bit recorded from a real switch | real |
| T25 | WIN-025: a copy marked by a password manager is `private` and never read; all five switches off: no listener | real |
| T26 | WIN-026: red pixel reads red; 1000 grabs leave the GDI and user object counts unchanged | real |
| T27 | WIN-027: lock and unlock during a share: frames `None`, then frames again, share goes on | manual |
| T28 | WIN-028: a frame grabbed during exclusion holds no Holm pixel; forced refusal gives black | real |
| T29 | WIN-029: no OCR language hides the button; a picture over the limit still gives text; works offline | manual |
| T30 | WIN-030: recorded flags 0x40, 0x400 online, others offline; the same state twice is sent once | pure |
| T31 | WIN-031: location off gives `Hidden` and the rest | manual |
| T32 | WIN-032: an internal disk letter is never ejected; an open file gives "It's still in use – close what's open on it" | manual |
| T33 | WIN-033 to WIN-035: recorded registry trees; a crashed recorder is dropped within 5 s; no timer when nothing records; muted recording stays listed | pure + real |
| T36 | WIN-036: both defaults muted and unmuted | manual |
| T37 | WIN-037: access withdrawn, then opening: texts gone, counts stay, hint shown | manual |
| T38 | WIN-038: recorded database copies; a badge 2 to 3 shows within 3 s; no copy in 10 minutes without change; unknown structure: no counts, no copy every 2 s | pure + real |
| T39 | WIN-039: an app without logo is asked once for 10 notifications | pure |
| T40 | WIN-040, WIN-050: for each of the three purposes a blob sealed by 2.10.1 opens to equal bytes and the reverse; one changed byte or another purpose gives `NotMine`; a one-byte secret; a blob without entropy opens by `OpenForeign`; WIN-049: none of the unused helpers is in the crate (review list) | real |
| T41 | WIN-041: dictation start: notch shows it and the bar is off every screen; `Dictation` off: no window hook | manual |
| T42 | WIN-042: not installed: the page opens, nothing is downloaded; a link as install path is refused | real |
| T43 | WIN-043: location off: weather with a chosen place; only rounded values leave the backend | pure + manual |
| T44 | WIN-044: two sounds in a row: the second replaces the first; missing `Alarm01.wav`: a system sound | real |
| T45 | WIN-045, WIN-046: access off gives "blocked"; unplug goes to the new default; choosing another default changes over within 1 s; camera released at the end | manual |
| T47 | WIN-047: `ms-msdt:…` and app id `app" /c calc` refused; a file name with spaces is selected; Explorer path from the Windows folder | pure + real |
| T48 | WIN-048: a moved Screenshots folder is found; `CheckPaths` on a removed USB drive gives `Unreachable` at once | manual |
| T54 | `Processes`: a program that starts a child and overruns the time limit leaves neither running; no window | real |
| T51 | WIN-051: a key with SQL text returns exactly its row; a missing file is not created; no file appears beside an opened live database | real |
| T49 | drag and drop: a file dropped on the notch gives its path; a drag of Holm's own gives `from_holm` | manual |
| T50 | a killed system events thread comes back with its hot key and wanted topics; a proxy bypass table | real + pure |
| T55 | end of the session: a sent `WM_ENDSESSION` returns only after `session_done()` or 4 s, a queued clipboard wipe is carried out meanwhile; a cancelled query does nothing; a menu window attached by `attach` gives `WindowBounds` | real |
| T52 | WIN-052: a fake `winsqlite3.dll` and a fake `version.dll` beside `holm.exe` are not loaded; no administrator prompt as a standard user | real |
| T53 | WIN-053: the release page text names the warning and the block | CI text check (`ci.md`) |

WIN-007, WIN-008, WIN-054, UPD-015 and UPD-041 have no test here: they are not built (rule R9); `ci.md` measures the idle limits
that would bring them back.

## Not in this document

- When the notch shows, hides, raises, takes the keyboard or watches clicks: `overlay-window.md`. Springs and drawing pace:
  `motion.md`, `events-and-effects.md`.
- Lock, wake, quiet time and ending: `first-start.md`. File forms of the lock, wake tag, `Run` value and seals:
  `formats-files.md`. The three purposes and key files: `formats-identity.md`, `crypto.md`.
- Which connections use the proxy, and certificate checks: `dialler.md`.
- What the user sees from volume, players, Bluetooth and the mixer: `media.md`; from notifications, badges, drives, network and
  privacy dots: `notifications.md`; from clipboard, screenshots and text: `tools.md`, `tools-outside.md`; calls and streams:
  `streams-and-calls.md`; Cursor's sign-in: `ai-usage.md`; the update helper's file swap (`MoveFileExW` with replace and
  write-through): `update.md`.
- Not built: WIN-007, WIN-008, WIN-054, UPD-015, UPD-041 (rule R9: only if a measurement of the new program shows a need),
  WIN-049 (rule R4), WIN-055 (`first-start.md`). The Handy installer download (decision 21).
- Left open: the `StartupApproved` bit (T24 records it); the exact class name of window *H*; the event-context GUID of C.6; the
  media manager retry pace of C.8; the hook time budget; the 4 s held at the end of a session (C.9). Each is marked *proposal* above.
- The `windows` API modules are not listed: the crate enables the feature of each module whose calls it makes (`crates.md` O1).
