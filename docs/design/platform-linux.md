# Platform backend: Linux

Binding sources: `docs/architecture.md` chapters 3 and 6, `docs/design/crates.md`, `docs/design/events-and-effects.md`,
`docs/design/overlay-window.md`, `docs/design/first-start.md`, `docs/design/storage.md`, `docs/design/dialler.md`,
`docs/design/formats-files.md` and the chapter `docs/features/platform-linux.md`. A value marked *proposal* is a guess that the
prototype or the planner must confirm. Message names of other areas are those of their owning documents; where that document
is not written yet, the name here is a *proposal* for it.

**Conflicts for the planner**

1. **"Without `libXext`, `libXfixes`, `libXi`" (chapter, runtime dependencies).** `x11rb` speaks the X protocol itself and
   loads no X library. In the new Holm "missing" therefore means the X server does not offer the extension (`QueryExtension`
   says no), not a missing library file. The user sees the same result. The chapter's table names libraries; the planner
   rewrites those three rows or accepts this reading.
2. **Escape grab and input hook.** `overlay-window.md` conflict 5 asks this document to name the Escape grab. It is the
   `Keyboard` operation `GrabEscape(bool)` in step K.3. Linux needs no extra thread for it.
3. **Media keys while the notch is hidden.** LNX-033 says the seven keys stay grabbed while the switch is on; the owner chose in
   MED-015 to give them back while the user has hidden the notch. The backend only grabs and releases on request
   (`TakeKeys(set)`); `media.md` decides when. Nothing here depends on the answer.
4. **Sound for calls.** LNX-030 says "the sound server" without naming an interface. This document uses the same `libpulse.so.0`
   (asynchronous interface) for call streams instead of a second library (`libpulse-simple`), so one loaded library serves
   LNX-012 to LNX-015, LNX-026 and LNX-030. Not tried with echo cancellation.
5. **Owner of LNX-035.** README gives LNX-035 to `first-start.md`. This document only supplies the folder calls it uses.
6. **Where helpers are searched.** Architecture 3.1 says "only in system folders"; the chapter (LNX-001) says the absolute
   folders of `PATH`. This document follows the chapter; the planner changes architecture 3.1 to match.
7. **When the sensors are watched.** LNX-026 says "for as long as it runs". This document watches while the topic `Privacy` is
   wanted (`notifications.md`: `Privacy`, `Calls` or `PauseForCalls` on; Handy has its own topic). With all three off nothing
   would show or use the lists, so the user sees no difference.

## Purpose

This backend gives Holm everything it needs from a Linux computer: the notch window above all others, keys, clicks, clipboard,
sound, music players, battery, Bluetooth, network, sticks, notifications, camera, screen pictures, opening things and sealing
secrets. Each capability tells the core truthfully whether it works on this computer, so the user never sees a switch that
cannot work. At rest the backend wakes the computer 0 times a minute (architecture 3.5).

## Features

| ID | Where it is explained |
| --- | --- |
| LNX-001 | *Steps* S.1 to S.4 (capabilities, start without parts, helper program rule), *Windows and Linux* |
| LNX-002 | *Steps* B.1 to B.5 and the bus state table |
| LNX-003 | *Steps* W.1, W.2 |
| LNX-004 | *Steps* W.3 |
| LNX-005 | *Steps* W.4 |
| LNX-006 | *Steps* W.6: not built (rule R9, `README.md` section 3); designed only if a measurement asks for it |
| LNX-007 | *Steps* W.5 |
| LNX-008 | *Steps* K.1, K.2 |
| LNX-009 | *Steps* K.4 |
| LNX-010 | *Steps* K.5 |
| LNX-011 | *Steps* K.6 |
| LNX-012 | *Steps* P.1 to P.4 and the sound state table |
| LNX-013 | *Steps* P.5 |
| LNX-014 | *Steps* P.6 |
| LNX-015 | *Steps* P.7 |
| LNX-016 | *Steps* M.1, M.2 |
| LNX-017 | *Steps* M.3 |
| LNX-018 | *Steps* D.1, D.2 |
| LNX-019 | *Steps* D.3 |
| LNX-020 | *Steps* F.1 |
| LNX-021 | *Steps* D.4, D.5 |
| LNX-022 | *Steps* F.2, F.3 |
| LNX-023 | *Steps* N.1 to N.3 |
| LNX-024 | *Steps* N.4 |
| LNX-025 | *Steps* N.5 |
| LNX-026 | *Steps* P.8, C.1 |
| LNX-027 | *Steps* C.2 |
| LNX-028 | *Steps* C.3 |
| LNX-029 | *Steps* C.4 |
| LNX-030 | *Steps* C.5, P.9 |
| LNX-031 | *Steps* F.4 to F.6 |
| LNX-032 | *Steps* F.7 |
| LNX-033 | *Steps* K.3 |
| LNX-034 | *Steps* D.6 |

## State

All state lives in the crate `holm-platform-linux` and is lost at the end of the program, except the files named below.

| State | Owner (thread) | On disk |
| --- | --- | --- |
| The one X connection of the backend, its atom cache, the list of extensions the server offers | the backend value; events read by the system events thread (T) | no |
| Grabs held: shortcut (4 grabs), Escape (4), media keys (up to 7 × 4), the click watch selection | system events thread | no |
| The window that had the keyboard before Holm took it (LNX-005) | system events thread | no |
| The watched front window and its properties (LNX-007) | system events thread | no |
| `inotify` watches: `/dev`, `/etc`, the stick parents, and the folders the core asked for (F.10) | system events thread | no |
| The netlink socket, the adapter list last sent | system events thread | no |
| What was asked for: wanted topics, grabs, watched folders, open streams, window handles with their kinds, the clipboard `seq` | the `LinuxPlatform` object (main thread), for a restarted thread | no |
| Holm's window ids with their `WindowId`, the clipboard content Holm owns, a running drag | system events thread | no |
| One shared-memory segment per Holm window (W.8) | main thread | no |
| Session and system bus connections, their subscriptions, the bus state of the state table | D-Bus thread (`zbus`) | no |
| Known MPRIS players and their last properties | D-Bus thread | no |
| The monitoring connection, badge counts (at most 256 apps), the icon field of the last notification of at most 128 apps, 128 logos | D-Bus thread | no |
| `libpulse` handle, the threaded main loop, the sound state of the state table, open streams | sound client thread (inside `libpulse`) | no |
| Helper processes that run, each with its deadline | the job that started it | no |
| `secret.key` (not held by this crate; listed for completeness) | `holm-data`, disk thread | yes, `formats-files.md` 4.3 |
| `autostart/holm.desktop` | a job | yes, `formats-files.md` 11.3 |
| Lock and wake socket | system events thread | yes, `formats-files.md` 11.1 and 11.2; owned by `first-start.md` |

The backend keeps no app state: which player shows, which notification counts, what is offered, is decided in the core.

## Inputs and outputs

The backend implements the traits of architecture 6.1. Effects arrive with target `Platform`; the program hands each to the
trait function of the same name. Events leave through the `EventSender` given to `start`, into the area that owns them.
Every event that answers an effect carries its `OpId` first (`events-and-effects.md`).

| Trait | Effects in (owner) | Events out (area) |
| --- | --- | --- |
| `OverlayWindow` | `Create`, `Show`, `Hide`, `ReassertKinds`, `Place`, `SetHitRect`, `TakeKeyboard`, `GiveKeyboard`, `Activate`, `SetMinimized`, `SetMaximized`, `SetFullscreen`, `BeginDrag`, `SetCorners`, `SetBackdrop`, `ExcludeFromCapture`, `Destroy(WindowId)`; the calls `present` and `pointer_x()` (`overlay-window.md`) | `WindowCreated`, `WindowLost`, `WindowState`, `HitAreaSet`, `KeyboardGranted`, `KeyboardGone`, `CaptureResult`, `WindowBounds(WindowId, Option<Rect>)` (Overlay) |
| `Screens` | none; on by `Want(Front, true)` | `ScreensChanged`, `FrontWindow { fullscreen, covers_notch, program, maximized, on_notch_display }` (Overlay, Notify), `ReducedMotion(bool)` (`motion.md`) |
| `Keyboard` | `RegisterHotKey`, `UnregisterHotKey`, `GrabEscape(bool)`, `WatchClicks(bool)`, `TakeKeys(set)`, `Want(CapsLock, bool)` | `HotKeyResult`, `HotKeyLost`, `HotKeyPressed`, `EscapePressed`, `PointerPressed` (Overlay); `MediaKey(key, repeat)`, `MediaKeysHeld(n)` (Media); `CapsLock(bool)` (Notify) |
| `Clipboard`, `DragDrop` | `Want(Clipboard, bool)`, `ReadClipboardFormats`, `ReadClipboard`, `WriteClipboard`, `ClearClipboard`, `StartDrag(paths)` (`tools.md`) | `ClipboardChanged { seq, owner }`, `ClipboardFormats(OpId, Ok(names, can_include) or Unreadable)`, `ClipboardRead`, `ClipboardWritten`, `ClipboardCleared`, `DragEntered { paths, from_holm }`, `DragOver { point }`, `DragLeft`, `DropOffered { paths, from_holm }`, `DropDone` (Tools, Beam) |
| `MediaControl` | `MediaCommand(OpId, player, command)`, `ReadCover(OpId, player)`, `RaisePlayer(OpId, player)` (`media.md`) | `Players(Vec<PlayerSnapshot>)`, `PlayersFailed`, `Cover(OpId, Option<CoverBytes>)`, `MediaCommandDone`, `PlayerRaised(OpId, ok)` (Media) |
| `AudioControl`, `AudioStreams` | `SetVolume`, `SetMute`, `ReadOutputs`, `ChooseOutput`, `SetAppVolume`, `SetAppMute`, `MuteMic`, `OpenCallDevices(OpId, devices, queues)`, `CloseCallDevices(devices)` | `Volume`, `OutputsChanged`, `OutputChosen`, `AppVolumes(Option<Vec<AppRow>>)`, `Loudness`, `LoudnessLost` (Media); `Recording(Vec<{ name, key, since }>)`, `MicMuted(Option<bool>)`, `MicMuteDone` (Notify, Calls); `CallDevice(OpId, device, result)` and the sound blocks (Calls) |
| `Power`, `Bluetooth`, `Connectivity`, `Location` | `ReadPower`, `ReadBluetooth`, `SetRadio`, `ConnectDevice`, `ReadLink(OpId)`, `AskPosition(OpId)` | `Power`, `System(Resumed)`, `BluetoothChanged`, `BluetoothList(OpId, Option<Vec<BtDevice>>)`, `Radio`, `RadioDone(OpId, ok)`, `ConnectDone(OpId, ok)`, `Online(Online, Offline or Unknown)`, `Adapters(Vec<Adapter>)`, `NetworkChanged`, `Link(OpId, Option<LinkInfo>)`, `PositionFound`, `PositionFailed` (Media, Notify, Beam, Outside) |
| `Notifications` | `Want(Notifications, bool)`, `AppLogo(op, app_id)`, `AskNotificationAccess(op)`, `RefreshNotifications(op)` (`notifications.md`) | `Notification(SystemToast)`, `Badge(app_id, count)`, `NotifyAccess(Capability)`, `NotificationAccess(op, granted)`, `Logo(op, Option<picture>)` (Notify) |
| `Privacy` | `Want(Privacy, bool)` | `Recording(Vec<{ name, key, since }>)` (microphone), `Camera(Vec<{ name, key, since }>)` (Notify, Calls) |
| `Capture` | `GrabScreen(OpId, ScreenId)`, `ReadText(OpId, file)`, the camera of a call; the call `grab_frame` | `ScreenGrabbed(OpId, ..)`, `TextRead`, `TextFailed`, camera frames (Tools, Outside, Calls) |
| `Drives`, `Shell`, dialogs | `Eject`, `CheckPaths`, `WatchFolder(Downloads, on)`, `ReadFileFacts(OpId, paths)`, `ReadSystemDisk(OpId)`, `OpenStorage(OpId)`, `Want(Screenshots, bool)`, `Open`, `ShowInFolder`, `Activate(OpId, app_id)`, `OpenTarget` job, `Play(Alarm)`, `Play(Chime)`, `StopSound` (target `Sound`), `Job(FindHandy)`, `StartHandy(path)`, `Want(Dictation, bool)`, `PickFiles(op)`, `PickProgram(op)`, `PickDesignFile(op)`, `PickCodeFile(op)` | `DriveArrived`, `DriveGone`, `Ejected`, `PathExists(OpId, Vec<(path, Present { folder: bool } or Missing or Unreachable)>)` in the order asked, `FolderListing`, `FileAppeared`, `FileRenamed`, `FileDeleted`, `FileFacts`, `SystemDisk`, `ShotFolderChanged`, `ShotFile`, `HandyFound`, `HandyListening(bool)`, `Opened(op)`, `OpenFailed(op)` (Notify, Tools, Outside, Update) |
| `Secrets` | none | answers "no system seal" (architecture 6.1); `holm-data` uses `secret.key` |
| `Autostart`, `Instance` | `Autostart(OpId, on)`, `AutostartRead`, lock, wake, `FreeSpace(OpId, folder)` | `AutostartDone(OpId, Result<bool>)`, `AutostartState(bool)` (Hub); `FreeSpace(OpId, Option<u64>)` (asking area, BEA-014); `Data::Woken` (`first-start.md`) |
| `Proxy`, `Locale`, `Processes`, `ForeignDb`, the zone and the monotonic clock | plain calls, no effects (F.11, F.12) | — |
| every trait | `TrimMemory` (`hub.md`): accepted, does nothing (rule R9) | `Capability(name, Available or Missing(reason) or Limited(what))` (System) |

**Plain functions** (the program hands them to the crate that needs them, `crates.md` rule 5; same names as
`platform-windows.md`): `user_name()` and `computer_name()` (F.7), `known_folder(Downloads or Screenshots)` -> `Option<PathBuf>` (F.5),
`grab_frame(screen id)` (C.4), `foreign_rows(file, query, key)` (F.12), `lookup(url)`, `locale()`, `offset_at(wall)`,
`mono_now()`, `set_chime(&'static [u8])` (once, right after `start`: Holm's chime WAV), `adapters()` (D.4), `pointer_x()`, `info(pid)` and `run(..)` (F.12). `seal`, `open` and `open_foreign` answer
"no system seal".

**Wanted topics** (`Want(topic, bool)`, names of `platform-windows.md`). Off removes what on opened; a connection closes with its
last topic. A topic that reports a state sends its current value once when switched on; `CapsLock` and `Clipboard` report changes only (nothing for the state or content found at switch-on).

| Topic | Opens | Thread |
| --- | --- | --- |
| `Front` | RandR events, `PropertyNotify` on the root (W.5, W.7); the settings portal (W.9) | system events; D-Bus |
| `CapsLock` | XKB indicator events | system events |
| `MediaKeys` | nothing; the grabs follow `TakeKeys` | — |
| `Volume` | sound context, sink and server events | sound client |
| `AppVolume`, `Loudness` | sink input list; record stream | sound client |
| `Media` | MPRIS watch | D-Bus |
| `Power` | UPower signal | D-Bus |
| `Bluetooth` | BlueZ object manager | D-Bus |
| `Clipboard` | XFixes selection input | system events |
| `Connectivity` | NetworkManager signal; `Adapters` | D-Bus; system events |
| `Drives` | `inotify` on the mount parents | system events |
| `Privacy` | source output list and `MicMuted`; `/dev` watch | sound client; system events |
| `Notifications` | monitor connection, `LauncherEntry` signal | D-Bus |
| `Dictation` | source output list, for Handy | sound client |
| `Screenshots` | folder watch | system events |

Always on from start, whatever is wanted: the netlink socket (`NetworkChanged`, D.4), the `timerfd` and `/etc/localtime`
watch, the watch for `video*` entries appearing and going in `/dev` (for the capabilities `Camera` and `CameraMonitor`),
and the logind signals (D.2), for which the system bus is connected right after `start`.

**Which thread runs an effect.** `Create`, `Destroy` (the `winit` part), `SetMinimized`, `SetMaximized`, `BeginDrag`,
`Activate(WindowId)`, `Place` and `present`: the main thread. Other window, keyboard, clipboard, drag and folder effects: the
system events thread's queue; it also reads the answer (`FocusIn`, selection replies), so no thread waits for another.
Bus calls: the D-Bus thread. Sound: the sound client thread. `ReadCover`, `ReadPower`, `ReadLink`, `AppLogo`, `GrabScreen`,
`ReadText`, `Eject`, `CheckPaths`, `ReadFileFacts`, `ReadSystemDisk`, `Autostart`, opening and Handy: jobs. `Play` and `StopSound`: the main thread starts or kills the player at once; a thread of that player waits for its end (F.6). `grab_frame` and
call devices: the session threads of `streams-and-calls.md`.

`Proxy` is a blocking function `lookup(url) -> ProxyAnswer`; the rules are `dialler.md` step 2.

The backend cannot decode pictures (`crates.md`: it depends on `holm-base` and `holm-platform` only). `start` therefore gets,
besides the event sender, the wanted topics, the `Threads` value and the wake-up counter
(*Cancel, end and a dead thread*) and three functions (`crates.md` rule 5): `decode_png(bytes)` and `decode_jpeg(bytes)`,
made by the program from `holm-media`, each returning width, height and pixels, or an error; and
`private_folder(purpose) -> Option<PathBuf>`, made from `holm-data`, which applies `formats-files.md` 10.4 (creating the
folder) with the data folder in use. Every "private temp folder" of this document is its answer; with none, the step that
needs a file there fails as that step's failure says. The camera function of a call is not given to `start`: it arrives
inside the `queues` of `OpenCallDevices` (C.5).

Capabilities are reported once after `start` and again on every change. The list for Linux is in *Windows and Linux*.

## Steps

### S. Start and capabilities (LNX-001)

1. **X first.** The program claims the instance lock and reads the settings (architecture 3.7; `Instance` needs no X
   connection). Before it makes any `winit` object it calls the backend's `check_display()`, which opens and closes an
   X connection with `x11rb` (pure Rust) and then loads `libX11.so.6` once with `libloading`, because `winit` needs it. If
   `DISPLAY` is unset, the connection fails or the library is missing (or `winit`'s event loop then cannot be built,
   *proposal*), it returns `NoXServer`, and the program goes on as `first-start.md` P1 step 8 says (`tell`, the log code, `Ending { NoWindow }`, exit
   code 1; `tell` sends the desktop notification and prints to standard error, F.8). Else `start` opens the backend's own
   connection, which stays; it connects nothing else by itself, and only then the program creates the notch window.
2. **Extensions.** One `QueryExtension` per extension: SHAPE, XFIXES, XKEYBOARD, XInputExtension (version 2), MIT-SHM, RANDR,
   Composite. XFIXES, XInput, SHM and RandR then get their `QueryVersion` before first use. Each answer sets the capabilities of the table in *Windows and Linux*. A missing extension is `Missing`, never an
   error.
3. **Lazy parts.** At start no helper is started and `libpulse.so.0` and `libsqlite3.so.0` do not stay loaded; of the buses
   only the system bus is connected, for logind (*Always on* above). Everything else is opened when the first wanted topic
   needs it (architecture 6.1 `WantedEvents`), and a connection is closed with its last topic; a loaded library stays loaded.
   Until then a capability comes from a cheap check made once at start: a library is `Available` if it can be loaded (it is
   unloaded again at once), a helper program if S.4 finds it; the session bus if `DBUS_SESSION_BUS_ADDRESS` is set or
   `$XDG_RUNTIME_DIR/bus` exists; the system bus if `/run/dbus/system_bus_socket` exists; BlueZ with an adapter if the bus
   exists and `/sys/class/bluetooth` has an `hci` entry; logind, NetworkManager and GeoClue if the system bus exists;
   monitoring until it is refused. After the first real use the result replaces the guess.
4. **Helper program rule.** Every helper (`nmcli`, `gio`, `udisksctl`, `grim`, `spectacle`, `gnome-screenshot`, `tesseract`,
   `xdg-open`, `gtk-launch`, `gsettings`, `paplay`, `pw-play`, `aplay`, `baobab`, `filelight`, `qdirstat`, Handy) is found by walking the
   entries of `PATH` that are absolute folders; an empty entry, `.` and any relative entry are skipped. The match must be a
   regular executable file. It is started with `std::process::Command` and a list of arguments, never a shell, in its own
   process group, with standard input closed. A value from outside is checked by its own rule before (steps F.2, F.4, C.3)
   and is always exactly one argument, after `--` or directly after its option. Titles, message texts and Wi-Fi names never
   reach a command line. A helper with a deadline: at the deadline the whole group gets `SIGKILL` and is waited for, so no process stays behind.
   Programs that open something for the user have no deadline and are never killed (F.4).
5. **Other systems.** On a system that is neither Windows nor Linux, `EmptyPlatform` is used (architecture 6.4): every
   capability `Missing`.

### B. D-Bus (LNX-002)

1. For calls and signals one session and one system bus connection, made on the D-Bus thread by `zbus`. For monitoring
   (N.1) a further, private session connection, because a monitoring connection can do nothing else.
2. A connection is opened when the first topic of that bus is wanted. Two other uses count like a wanted topic in the state
   table: the system bus carries logind for the whole run (from right after `start`, so it never closes), and an effect that
   needs a bus while no topic of it is wanted (`ShowInFolder`, `AskPosition`, a file dialog, `ReadBluetooth`) is a use from
   the call until its answer. `zbus` is built without its internal executor; the D-Bus thread from `Threads::spawn` runs the
   executor itself, so `zbus` starts no thread. A refused call or a missing bus is "no value" for that
   topic, reported as the capability `Missing("no system bus")` or `Missing("no session bus")`.
3. All signals are subscribed by match rules that the backend keeps in a list per connection.
4. On a lost connection the state goes to `Waiting`; tries follow by the restart pauses of `events-and-effects.md` part E (at
   once, then 2, 4, 8, 16, 32, then every 60 s; 10 minutes of a working connection start again from the front). After a new
   connection every match rule of the list is added again, the monitor of N.1 is made again, and the current state of each
   topic is read once (players, battery, Bluetooth, network) and sent as if it had changed.
5. A call gets 5 s, BlueZ `Connect` and `Disconnect` 30 s (*proposal*); a call without answer is "no value" and does not change the connection state.

State table of one bus connection (events: W = a topic becomes wanted, U = the last topic is unwanted, O = connect succeeded,
F = connect failed, L = connection lost, T = retry timer due, E = `Ending`):

| State | W | U | O | F | L | T | E |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `Closed` | connect; `Connecting` | nothing | not possible | not possible | not possible | ignored | nothing |
| `Connecting` | add the topic to the list | mark to close; stays | subscribe all, read state; `Open` (or close if marked) | timer; `Waiting` | not possible | ignored | drop; `Closed` |
| `Open` | add match rule, read its state | remove match rules; if none left close; `Closed` | not possible | not possible | timer (part E); `Waiting` | ignored | close; `Closed` |
| `Waiting` | add to list | remove; if none left stop timer; `Closed` | not possible | not possible | not possible | connect; `Connecting` | stop timer; `Closed` |

### W. The notch window and the screen (LNX-003 to LNX-007)

1. **Kinds** (LNX-003). Every Holm window, menus included, is a `winit` window made by the program (`winit`'s own X
   connection, architecture 6.3): on the effect `Create(OpId, WindowId, WindowKind)` the program builds it hidden, without
   decorations, see-through (`winit` then picks a 32-bit visual; a visual cannot be changed later) and hands the backend its
   raw window handle (`raw-window-handle`) with `WindowId` and kind. The backend thus knows the X id of every Holm window.
   Menu, panel and tooltip windows are not made by a `Create` effect (`overlay-window.md`, trait `Popups`): the program hands
   their raw handle to the backend with `adopt_window(handle, WindowId, kind, owner)` before showing them, and calls
   `forget_window(WindowId)` before dropping them. Those of the notch are built override-redirect (a `winit` X11 option), so
   the window manager leaves them where placed, above the dock, and they never take the focus; those of a `Normal` window get
   type `_NET_WM_WINDOW_TYPE_POPUP_MENU` (tooltips `_TOOLTIP`) and `WM_TRANSIENT_FOR` the owner, so the window manager
   stacks them above it and a menu can take the keyboard (*proposal*, to be tried on real window managers).
   **Order between the two connections.** `winit` made the window on its own connection, so before first use of an id the
   backend asks `GetWindowAttributes`, repeated every 10 ms for at most 100 ms while the answer is `BadWindow`. `adopt_window`
   and `Create` set the properties and then make one round trip before they return or answer, so a map that follows sees them.
   A kind `Picker` (`tools.md`) is borderless, gets, as the property `_NET_WM_STATE` set before the first map, `_NET_WM_STATE_FULLSCREEN`, `_ABOVE` and `_SKIP_TASKBAR`, may take the
   keyboard, and its place and hit area are the whole display rectangle. For the notch it then sets, before the first map, `_NET_WM_WINDOW_TYPE` = `_NET_WM_WINDOW_TYPE_DOCK`, `WM_HINTS` input
   false and `_NET_WM_USER_TIME` 0, so mapping does not take the focus. `_NET_WM_STRUT` is never set. On every Holm window
   the backend selects `StructureNotify`, `FocusChange` and `PropertyChange` for its own connection and answers
   `WindowCreated`. It sends `WindowLost` on a `DestroyNotify` for which no `Destroy` effect came and, for a window of kind
   `Overlay`, also on an `UnmapNotify` for which no `Hide` came (a `Normal` window is unmapped when it is minimized). On `Destroy(WindowId)` the backend
   forgets the window and frees its segment, then the program drops the `winit` window.
   **Kinds by `WindowKind`.** `Overlay` (the notch) and `Badge` get the notch treatment above and W.2; neither gets the keyboard by being mapped, only by `TakeKeyboard` on the shown window. `Normal` (the Holm window and other ordinary windows), `Viewer` and `Call` get nothing: the window manager treats them as any window (the program builds them without decorations where `overlay-window.md` says so). `Picker` as above; it takes no part in W.2.
   **Holm window operations.** The program carries out `Activate`, `SetMinimized`, `SetMaximized`, `SetFullscreen` and `BeginDrag` with `winit` (`focus_window`, `set_minimized`, `set_maximized`, `set_fullscreen` borderless, `drag_window`, `drag_resize_window`), because the pointer grab
   of a move belongs to `winit`'s connection. The backend sends `WindowState(id, { minimized, maximized })` when
   `_NET_WM_STATE` of a `Normal` window changes these (`_HIDDEN`; both `_MAXIMIZED_` atoms). `SetCorners` and `SetBackdrop`
   do nothing; `Raise` and `CheckFront` are never sent; `HighResTimer` does nothing.
2. On each `Show` and on `ReassertKinds` of an `Overlay` or `Badge` window: four `_NET_WM_STATE` client messages to the root window, action add, for `_ABOVE`,
   `_STICKY`, `_SKIP_TASKBAR`, `_SKIP_PAGER`. Without a compositor (no owner of the selection `_NET_WM_CM_S<screen>`) the
   capability `Transparency` is `Limited("no compositor")`.
3. **Input shape** (LNX-004). `SetHitRect` becomes `ShapeRectangles` with kind Input and one rectangle in device pixels. The
   rectangle itself is computed in the core (`overlay-window.md`, *Limits*). An empty rectangle is refused with
   `HitAreaSet(op, false)` and the old shape stays. Without SHAPE the answer is `false` and the whole window takes the mouse.
4. **Keyboard** (LNX-005). `TakeKeyboard`: read `GetInputFocus` and keep that window as the earlier window; send
   `_NET_ACTIVE_WINDOW` for the notch with source 2 and time 0; then `SetInputFocus`. `FocusIn` on the notch answers
   `KeyboardGranted(op, true)`; none within 500 ms answers `false` *(proposal)*. `FocusOut` while held sends `KeyboardGone`.
   `GiveKeyboard`: only if the notch still has the focus, set it back to the earlier window if that still exists.
   `FocusOut` counts only with mode `Normal` or `WhileGrabbed` and a detail other than `Inferior` or `Pointer`, so a key grab
   does not send `KeyboardGone`. Map, unmap and `ConfigureNotify` of every Holm window but the notch send
   `WindowBounds(WindowId, Option<Rect>)`. `pointer_x()` is `QueryPointer` on the root window, or nothing if it fails.
5. **Front window** (LNX-007). With the topic wanted, the backend selects `PropertyNotify` on the root window. On a change of
   `_NET_ACTIVE_WINDOW` it moves `PropertyNotify` and `StructureNotify` from the old to the new front window. On any change of that window's `_NET_WM_STATE` or geometry, a RandR screen change, or a `ConfigureNotify` of the notch window (it was moved or placed on another screen), it computes once: the screen holding the window's
   centre; the notch's screen is the one holding the notch window's centre. If they differ, nothing is in front:
   `FrontWindow` with every field false and `program` empty. Else `on_notch_display` is true; fullscreen if `_NET_WM_STATE_FULLSCREEN` or the window
   covers the whole screen; maximized if at least 98 % of the screen's width and 85 % of its height (the screen, not the work area). The same is computed once when the topic is switched on. A window
   of type desktop or dock, or no active window, is sent the same "nothing"; while a Holm window is the active one the last value stays.
   `covers_notch` is always false on Linux (the core never raises here). The mask is moved only on windows that are not
   Holm's. The name is `/proc/<pid>/comm` of
   `_NET_WM_PID`, read with a limit of 64 bytes; the core maps short names to browser names (TLB-028). The event goes out only
   if a value changed. No timer exists.
6. **Giving memory back** (LNX-006): not built. If the prototype's resident memory stays above the budget of architecture 11,
   the planner adds one `malloc_trim(0)` call, loaded with `dlsym` so that non-glibc systems skip it.
7. **Screens.** RandR monitors give each screen: id and `name` = the monitor name (the atom's text, for example `HDMI-1`, as
   2.10.1 stored it). The `ScreenId` is that name's text, so it stays the same for a connected monitor. Primary as RandR says, place and size in device pixels, scale = `Xft.dpi` from the root window's
   `RESOURCE_MANAGER` ÷ 96, else 1.0. Each screen carries `refresh_mhz` from its RandR mode
   (`dot_clock ÷ (htotal × vtotal)`), none without a mode. `work` (device pixels) is `_NET_WORKAREA` of the current desktop
   intersected with the monitor; without it, the whole monitor (*proposal*, not measured). `ScreenChangeNotify`,
   `CrtcChangeNotify`, a change of `RESOURCE_MANAGER` or `_NET_WORKAREA` and every
   `Resumed` send `ScreensChanged`; so does the first `Want(Front, true)`. Under XWayland a scaled screen is not tested. Without RandR 1.5 monitors there is one screen: the root window's size, name `default`, primary, scale as above, no `refresh_mhz`.
8. **Presenter.** A `Show` of a notch window that has had no successful present is kept; the window is made visible
   (mapped) inside its first successful present (`overlay-window.md`, effect `Show`). `present(buffer, offset, changed rectangles)` runs on the main thread over the backend's connection. Pixels are
   premultiplied 32-bit, blue first, as the Windows presenter takes them, and fit the window's 32-bit visual. If the size
   from the last `ConfigureNotify` is not the box size, the answer is `NotYet`. Each window has one segment: a `memfd` of box
   size, mapped with `rustix::mm` and attached with MIT-SHM `ShmAttachFd`; a new size makes a new segment. A present first
   waits for the reply of the round-trip request sent after the previous `ShmPutImage` (the server has then read the
   segment; normally the reply is already there), copies the buffer at `offset` (outside it see-through), sends
   `ShmPutImage` for the changed rectangles (all after a new segment) and then that request again. When the box size or the
   buffer rectangle differ from the last successful present, the whole buffer and the areas cleared since then are sent with
   `ShmPutImage`, not only the changed rectangles (`overlay-window.md` step 3). Without MIT-SHM 1.2, or if
   attaching fails, the rectangles go with `PutImage`, cut to the server's largest request. An uncovered window is repainted by the program: `winit` reports `Expose` as `RedrawRequested`, and the program then calls `present` with the whole box as the changed rectangle. The backend selects no `Exposure` events. The window has no background pixmap, so nothing flashes before the first picture. An X error or a
   failed allocation answers `Failed`. `Place` is a `ConfigureWindow`.
9. **Reduced motion.** At the first `Want(Front, true)`: portal `org.freedesktop.portal.Settings.ReadOne("org.freedesktop.appearance",
   "reduced-motion")`, then `SettingChanged`; value 1, or else `org.gnome.desktop.interface` / `enable-animations` = false (*proposal*, to be
   confirmed on a real desktop), sends `ReducedMotion(true)`. Without the portal or both keys nothing is sent.

### K. Keys, clicks and the clipboard (LNX-008 to LNX-011, LNX-033)

1. **Shortcut** (LNX-008). `RegisterHotKey(op, combo)` first releases any held shortcut grabs. The combo is turned into X
   modifiers (Shift 1, Ctrl 4, Alt 8, Super 64) and a keysym (letters lower case, digits their ASCII code, space 0x20, F1 to F12 = 0xFFBE to 0xFFC9), the keysym into a keycode by K.2. The key is grabbed on the root window four times: plain, with Lock, with
   the Num Lock modifier (the modifier that the keyboard's modifier map gives the `Num_Lock` keysym; none: two grabs), with both. Each `GrabKey` is checked on its own reply. If any fails, all four are released and the
   answer is `Taken`; else `Registered`. A press sends `HotKeyPressed` once; auto-repeat presses are dropped (a press whose
   release came at the same server time).
2. **Keycodes and layout change.** The keycode of a keysym is the first key whose unshifted symbol in the active XKB group
   (XKB `GetState`, `GetMap`) is that keysym; none there: group 1, then the other groups; none at all: the answer is `Taken`.
   `UseExtension` 1.0 is asked once; `StateNotify` (group part) and `IndicatorStateNotify` are the XKB events selected. On
   `MappingNotify` and on a change of the active group, a registered shortcut is released and grabbed again at the new keycode of its keysym (*proposal* of LNX-008). If the new place is taken, the backend sends `HotKeyLost` (no
   `OpId`; an answer with the old `OpId` would be dropped, `events-and-effects.md` A.1).
3. **Escape grab and media keys.** `GrabEscape(true)` grabs Escape on the root window in the four lock states, without taking
   the focus; a press sends `EscapePressed`; `GrabEscape(false)` releases it. A refused grab is logged once and the drag goes
   on without Escape (`overlay-window.md` failure 7). `TakeKeys(set)` with a set that is not empty
   (LNX-033) grabs, each on its own and each in all
   four lock states or not at all, the keysyms `XF86AudioMute`, `XF86AudioLowerVolume`, `XF86AudioRaiseVolume`,
   `XF86AudioNext`, `XF86AudioPrev`, `XF86AudioStop`, `XF86AudioPlay`. A keysym without a keycode on this keyboard is skipped.
   The backend then sends `MediaKeysHeld(n)`. Each press sends `MediaKey(key, repeat)`, repeats included; the action is the
   core's (MED-015). An empty set releases every one of them. A layout change (step 2) grabs them again and sends
   `MediaKeysHeld(n)` again.
4. **Caps Lock** (LNX-009). With the topic wanted: XKB `SelectEvents` for `IndicatorStateNotify`. The backend reads the state of the indicator named `Caps Lock` when the topic starts (without sending it), keeps the last state and sends `CapsLock(on)` only when that bit changed.
5. **Click watch** (LNX-010). `WatchClicks(true)` selects XInput 2 `RawButtonPress` on the root window; `false` removes the
   selection, so with nothing open no mouse event reaches Holm. Only buttons 1 and 3 count (not 2, the middle button, and
   not 4 to 7, the wheel), and only presses after the watch was armed. Each press sends
   `PointerPressed` with `button` `Left` (1) or `Right` (3) and the pointer place from `QueryPointer`. `in_holm` is true when one of the windows under the pointer,
   followed from the root down by `QueryPointer`, is a Holm window, or the place is inside the notch's hit rectangle. The
   server honours input shapes there, so a click beside the notch is outside. If the query fails, nothing is sent.
   Raw events do not take the click from its window.
6. **Clipboard notice** (LNX-011). While `WatchClipboard(true)` is in force (the core decides, `tools.md` C1), one XFixes
   `SelectSelectionInput` for `CLIPBOARD` with set-owner; `false` removes it, so on and off leaves exactly one. Each owner change, Holm's own included, raises a counter `seq` and sends `ClipboardChanged { seq, owner }` with `owner` empty.
   Holm's own write (K.8) raises `seq` itself, watched or not; its notice sends the event with that `seq` without raising it
   again. The counter `seq` is held by the `LinuxPlatform` object, not by the system events thread, so it goes on from its
   last value after the thread is restarted; it never goes back during a run (`tools.md` C2). A `SelectionClear` of Holm's window also raises `seq`, so without the watch or without XFIXES a later
   `ClearClipboard` cannot remove content that another program wrote.
7. **Reading.** The requestor is Holm's own hidden window. `ReadClipboardFormats(op)` converts `TARGETS` and answers
   `ClipboardFormats(op, Ok(names, can_include))`, `can_include` none on Linux; no owner gives an empty list. If the list
   cannot be read (no answer in the times below, or a refusal by the owner) the answer is `Unreadable`, never an empty list. `ReadClipboard(op, TextOrPicture)` first reads `TARGETS`; with `x-kde-passwordManagerHint`
   in it the answer is `Nothing` and no content is asked for (TLA-017). `ReadClipboard(op, PasteText)`, a paste the user asked
   for, reads the text also with that hint and never reads a picture. The third mode, `Picture`, is the Windows snip read
   (`tools-outside.md` S5) and is never sent on Linux; if it is, the answer is `Nothing`. Else the first offered of `UTF8_STRING`,
   `text/plain;charset=utf-8`, `STRING` (Latin-1) gives text, else `image/png` gives a picture (header checked against
   *Limits*, then `decode_png`). Large content comes by `INCR`. No owner or no usable target: `Nothing`. An owner that does
   not answer within 2 s, or not the next `INCR` piece within 2 s, or not all within 10 s *(proposal)*: `Busy`. Content over
   the limit: `Nothing`. The answer is `ClipboardRead(op, ..)`.
8. **Writing.** `WriteClipboard(op, content, mark)`, content `Text(String)` or `PictureFile(path)`: the backend reads the file
   (unreadable: `ClipboardWritten(op, Busy)`), keeps the content, takes `CLIPBOARD` for its hidden window (with a server time taken from a `PropertyNotify` on that window, as ICCCM asks) and checks `GetSelectionOwner`; another owner is `ClipboardWritten(op, Busy)`, else `Ok(seq)` with the `seq` of this change.
   It answers requests for `TARGETS`, `TIMESTAMP`, `MULTIPLE` and: text as `UTF8_STRING` and `text/plain;charset=utf-8`; a
   picture as `image/png` (the content is PNG: the backend encodes nothing); nothing else (the content has no file variant). With the mark `Private` it also offers `x-kde-passwordManagerHint` with the value
   `secret`. Content larger than one request goes by `INCR`. The content is dropped on `SelectionClear`, and ends with Holm
   unless a clipboard manager kept a copy. `ClearClipboard(op, if_seq)`: if `seq` still equals `if_seq`, set the selection's
   owner to none, whoever owns it, and answer `ClipboardCleared(op, Cleared)`; if `seq` moved on, do nothing and answer
   `ClipboardCleared(op, Moved)`. A refused request is tried 3 times, 30 ms apart, then `Busy`.
9. **Drag and drop.** XDND version 5, spoken by the backend for the notch: it sets `XdndProxy` on the notch window to a window
   of its own (which carries `XdndProxy` to itself and `XdndAware`), so the messages arrive on the backend's connection and
   not on `winit`'s. On the first position message the backend reads `XdndSelection` and sends
   `DragEntered { paths, from_holm }`, once per drag (`paths` empty for a drag without files). Every `XdndPosition` is answered with `XdndStatus`, accept with action copy, for every drag (one without files is offered
   to the core too). `point` is the pointer in device pixels from the notch window's top left (`TranslateCoordinates`, also used for the front window's root place in W.5). Position sends `DragOver { point }`, leave sends `DragLeft`, drop reads `XdndSelection` as
   `text/uri-list` (only `file://` without host, decoded, absolute, without NUL) and sends
   `DropOffered { paths, from_holm }`, then `XdndFinished`. `from_holm` is true if the selection owner is Holm's own window.
   A drag without files sends `DropOffered` with no paths.
10. **Drag out** (`StartDrag(paths)`, the button is held on the notch). The press belongs to `winit`'s connection, so the backend
   does not grab the pointer: while the drag runs, and only then, it reads `QueryPointer` every 16 ms. It owns
   `XdndSelection` (`text/uri-list`), finds the deepest window under the pointer with `XdndAware` (or its proxy), and sends
   enter, position (action copy) and leave. When the button is up: a target that accepted gets `XdndDrop`, and
   `XdndFinished` is awaited 5 s *(proposal)*. The cursor's shape is left as it is, For the length of the drag the backend grabs Escape as in step 3 (released at every end; a refused grab is logged once). A
   press cancels the drag: `XdndLeave` to the target, `DropDone { accepted: false }` with no paths, and no `EscapePressed`
   (TLA-031). Without a cancel, then `DropDone { taken, accepted }`: accepted with all paths if the target
   finished with success, else not accepted with none.
11. **File dialogs.** `PickFiles`, `PickProgram`, `PickDesignFile` and `PickCodeFile` go to the `UI`, which has no dialog of its own on
   Linux: the program carries them out through the backend, which calls
   `org.freedesktop.portal.FileChooser.OpenFile`. Only `file://` answers without host count. The backend has no catalogue, so
   the program passes the title and the filter's name, translated with `holm_view::t`; `parent_window` is `x11:<window id in
   hex>` of the Holm window if it is open, else empty. Titles as 2.10.1: "Choose files to send", "Choose the app the AI button
   opens", "Import a Holm design", "Import authenticator backup (JSON or otpauth:// text)". Filter names: "Apps" (not
   translated), "Holm design", "Authenticator exports".

   | Effect | Options | Result |
   | --- | --- | --- |
   | `PickFiles(op)` (`transfer.md`) | several files | intent `Picked { paths }`; cancel or error: empty |
   | `PickProgram(op)` (`ai-usage.md`) | one file, `current_folder` `/usr/share/applications`, filter `*.desktop *.AppImage *` | `ProgramPicked(op, Option<PathBuf>)` |
   | `PickDesignFile(op)` (`look.md`) | one file, filter `*.json` | `FilePicked { op, path }` |
   | `PickCodeFile(op)` (`tools-outside.md`) | one file, filter `*.json *.txt *.uri *.2fas` | `FilePicked { op, path }` |

   Without the portal the capability `FileChooser` is `Missing`, nothing is opened and each answers with no path.

### P. Sound through `libpulse` (LNX-012 to LNX-015, LNX-026, LNX-030)

1. **Loading.** `libpulse.so.0` is opened with `libloading`; the about 40 functions are declared by hand (architecture 6.3).
   If the file or a symbol is missing, every sound capability is `Missing("libpulse was not found")`.
2. **Client.** One context on one `pa_threaded_mainloop` (one library thread while connected). Every call from Holm locks the
   loop, starts an operation and returns; answers come as callbacks on that thread, which only turn them into events.
3. **Connecting** (LNX-012). With no default sink, or no server, `Volume` carries `level` none. Subscribe to sink, source, sink input, source output and server events. On failure or when the
   server goes away: tries after 2, 4, 8, 16, then every 30 s, for ever (*proposal* of LNX-012). After a new connection every
   open stream and every subscription is made again and the current state is read once (LNX-015, LNX-026).
   **One-shot effects** (`SetVolume`, `SetMute`, `SetAppVolume`, `SetAppMute`, `ReadOutputs`, `ChooseOutput`, `MuteMic`) with
   no sound topic wanted count as a use in the state table from the call until their answer (or, without one, until the server
   has taken them): connect, do, disconnect. If no connection comes within 5 s *(proposal)*, or there is none while the
   table waits to retry, they end at once: `ChooseOutput` with `OutputChosen(op, false)`, `ReadOutputs` with an empty
   `OutputsChanged`, `MuteMic` with a failed `MicMuteDone` and `MicMuted(None)`, the setters with nothing.
4. **Volume.** The default sink is read with its channels. Level = the loudest channel ÷ `PA_VOLUME_NORM`, at most 100 %.
   Setting level `v`: if the loudest channel is above 0, every channel is multiplied by `v ÷ loudest`, else all are set to `v`
   (balance kept). `SetVolume(1.0)` while the loudest channel is above 100 % changes no channel, so "louder" never makes it
   quieter (the slider shows 100 % then; a lower value lowers it as usual). `SetVolume(level > 0)` also unmutes, as on
   Windows. The backend remembers, after each own `SetVolume` or `SetMute`, the channel volumes and mute it expects; a change read with both equal (each channel within 1 %, for server rounding) is Holm's own and is not reported. Any other difference, also in mute alone, is reported. The event is `Volume { level, muted, cause }` with `Read` for the first value and after a device change or a
   reconnect, else `Outside`. `SetMute` sets the default sink's mute, `SetAppMute` the mute of every stream of the row. A new default sink sends `OutputsChanged` and `Volume`, with no pop-out (the core decides that, MED-013).
5. **Loudness** (LNX-013). While wanted, one record stream on `<default sink>.monitor`, mono, 8000 Hz, `s16le`, fragment 80
   samples (10 ms), named "Loudness for the equalizer", without peak detection. Of each fragment the backend computes the root
   mean square of the samples, 0 to 1, and sends it as `Loudness` (`media.md` E2). Moved to the new monitor on a default sink
   change; closed when unwanted. While it cannot be read, `LoudnessLost`.
6. **Outputs** (LNX-014). The sink list is asked for without blocking; the answer comes as `OutputsChanged`; the notch never
   waits for it. Symbol: form factor `headphone` → headphones; `headset`, `handset`, `hands-free` → headset; `tv`, `display` →
   display; else the active port name containing `hdmi`, `displayport` or `headphone`; else speakers. `ChooseOutput` sets the
   default sink and answers `OutputChosen`.
7. **Mixer** (LNX-015). While the page is open: the sink input list and its events; a burst is read once, 150 ms after the
   last event, and a new default sink is followed (`media.md` X1). Left out: `media.role` = `event`, Holm's own process,
   inputs without `application.process.id`. Rows by `media.md` X2: grouped by `application.process.binary`, case ignored;
   name is the first `application.name`, else the binary; level is the loudest stream, a stream's level its loudest channel
   (LNX-015 with the balance decision in `open-decisions.md`); muted only if all are; `playing` if any is not corked;
   playing first, then by name; at most 6. `SetAppVolume` sets every stream of the row as in P.4, so each keeps its balance. On `Want(AppVolume, true)` without library or server, and when the server is lost while wanted, the backend sends `AppVolumes(None)` (`media.md` X4 shows its text).
   Icons: `application.icon_name`, else the binary name, found as in N.5.
8. **Recording programs** (LNX-026). While the topic `Privacy` is wanted (the core wants it while the setting `Privacy`, `Calls` or `PauseForCalls` is on, `notifications.md`): the source output list and its events. Left out:
   sources whose name ends in `.monitor`, corked streams, Holm's own process, the binaries `pavucontrol` and streams named
   `Peak detect`. `key` is the binary
   (else `application.name`), spelled: `google-chrome`, `google-chrome-stable`, `chrome` → `chrome`; `chromium`,
   `chromium-browser`, `chromium-browse` → `chromium`; `brave`, `brave-browser` → `brave`; `microsoft-edge`, `msedge` →
   `msedge`; `firefox`, `firefox-bin`, `firefox-esr` → `firefox`; `zoom`, `ZoomWebviewHost` → `Zoom`; `teams`,
   `teams-for-linux` → `Teams`; `discord` → `Discord`; `telegram-desktop` → `Telegram`; `signal-desktop` → `Signal`;
   `skypeforlinux` → `Skype`; `whatsapp-for-linux` → `WhatsApp`; else unchanged. `name` is `application.name` (else the
   binary) put through the same list, then: `chrome` Chrome, `chromium` Chromium, `brave` Brave, `msedge` Edge, `firefox`
   Firefox, `slack` Slack, `obs` OBS Studio, else a lower-case first letter is made upper case if the text has no blank.
   Each change sends `Recording(Vec<{ name, key, since }>)`; `since` is the time the program was first seen recording (for a stream
   already there, the time of that first read). A user that cannot be named (a `pipewire` or `wireplumber` holder) has an
   empty `name` and `key`. The list is sent once when the topic starts, also if empty. `MuteMic` sets the default source's mute and answers
   `MicMuteDone`. `MicMuted(Option<bool>)` is sent once when the topic starts, at each change and after `MuteMic`; none: no
   default source (a monitor source does not count) or no sound server.
9. **Call sound** (LNX-030). The interface is that of `platform-windows.md` C.22. `OpenCallDevices(op, devices, queues)`
   starts one session thread per device; `CloseCallDevices(devices)` ends the named ones. Microphone: a record stream, `s16le`,
   16000 Hz, mono, blocks of 160 samples (10 ms) onto the bounded queue. Speakers: a playback stream of the same format,
   fed from its queue under the 240 ms and 60 ms rules of `streams-and-calls.md` S.3. Both have `media.role` = `phone` and
   `filter.want` = `echo-cancel`. Each device answers on its own, `CallDevice(op, device, result)`, with `Opened`, or `Missing` (no library, server or
   default device), `Blocked` (access denied), `InUse` (busy), else `Failed`. A new default device is the sound server's
   business; `CallDeviceSwitched` is never sent. `CloseCallDevices` ends the streams and threads of the named devices. Call streams use the one client of P.2, which a call alone also connects (a use like a wanted topic); session threads lock its main loop for every call into the library.

Sound state table (events: W = sound wanted, U = nothing wanted, O = ready, F = failed, L = server gone, T = retry due,
E = `Ending`):

| State | W | U | O | F | L | T | E |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `Unloaded` | load library; if missing `Missing` and stay; else connect; `Connecting` | nothing | not possible | not possible | not possible | ignored | nothing |
| `Connecting` | remember; clear the mark | mark to close | if marked: disconnect; `Unloaded`; else subscribe, read state, reopen streams; `Ready` | if marked: `Unloaded`; else timer; `Backoff` | if marked: `Unloaded`; else timer; `Backoff` | ignored | disconnect; `Unloaded` |
| `Ready` | open the stream or read | close streams; disconnect; `Unloaded` | not possible | not possible | streams marked lost; timer 2 s; `Backoff` | ignored | close all; `Unloaded` |
| `Backoff` | remember | stop timer; `Unloaded` | not possible | not possible | not possible | connect; `Connecting` | stop timer; `Unloaded` |

The library stays loaded after the first load; `Unloaded` means no context.

### M. Music (LNX-016, LNX-017)

1. **Players** (LNX-016). On the session bus: `ListNames`, then `NameOwnerChanged` for names starting with
   `org.mpris.MediaPlayer2.`. Per player: `GetAll` on `org.mpris.MediaPlayer2` and `.Player` at `/org/mpris/MediaPlayer2`,
   then `PropertiesChanged` and `Seeked`. They go out as `Players(Vec<PlayerSnapshot>)`, or `PlayersFailed` when a reading
   fails; the snapshot fields are those of `media.md` (`can_raise` = `CanRaise`, `is_current` false, cover as `Url`). Values are read by the rules of the chapter: artists a list (joined with ", ",
   empty left out) or text; length and position in microseconds from any integer or float type, text is no number; rate ≤ 0
   counts as 1; `CanControl` missing means yes, every other `Can…` missing means no; shuffle and repeat only if reported;
   display name from `Identity`, else the part of the bus name after `org.mpris.MediaPlayer2.` up to the next `.`, with a
capital first letter (`media.md` M1; `…firefox.instance_1_23` gives "Firefox"). `RaisePlayer` calls `Raise`
   only if `CanRaise` is true and answers `PlayerRaised`. Which player shows is the
   core's (MED-002; `media.md` M2: a playing player before a paused one, among equals the one now shown stays). The backend
   merges events: it reads all players 120 ms after the last one, at the latest 1 s after the first of a burst, never two
   readings at once, and one more after an event during a reading (`media.md` M1). `can_seek` = `CanSeek` and a track id starting with `/`. Commands: play/pause, play, pause, next, previous and set position are the `Player` methods `PlayPause`, `Play`,
   `Pause`, `Next`, `Previous` and `SetPosition` (only with such a track id); shuffle and repeat are written to the properties
   `Shuffle` (boolean) and `LoopStatus` (`None`, `Track`, `Playlist`) with `org.freedesktop.DBus.Properties.Set`.
2. A vanished name removes its player at once.
3. **Cover** (LNX-017). `ReadCover(op, player)` runs on a job and reads `mpris:artUrl`: `file://` without host (decoded path,
   opened with `O_NOFOLLOW | O_NONBLOCK`, so a pipe cannot hold the job, then `fstat` must say regular file, at most 8 MiB);
   `data:` with base64 (decoded size at most 8 MiB, checked from the length before decoding, with the Base64 reader of
   `holm-base`). Reading a file ends after 6 s: it runs on a spare thread that is left behind, and the answer is none. The
   answer is `Cover(op, bytes or none)`. An `https://` address is only reported with the player; the core
   fetches it (`FetchCover`, `media.md` M4: public addresses only, no user name, no redirect, 6 s, 8 MiB), never the backend. Anything else is no cover. A failed address is not tried again
   for 3 s.

### D. Devices, network and place (LNX-018, LNX-019, LNX-021, LNX-034)

1. **Battery** (LNX-018). Read `/sys/class/power_supply/*`: `type`, `scope`, `capacity`, `status`, `online`. Computer
   batteries are `type` = `Battery` without `scope` = `Device`. Level: average, half rounded up. Mains: an entry of type
   `Mains`, `USB`, `USB_C`, `USB_PD` or `Wireless` with `online` = 1; without such an entry, no battery `Discharging`.
   Charging: a status exactly `Charging`. Read again on UPower's `PropertiesChanged` of its display device and on every
   `ReadPower` (the core sends it each full minute and on opening, `media.md`), so without UPower no own timer is needed. The
   event is `Power { percent: Option<u8>, charging, on_mains }`; `percent` none means no computer battery.
2. **Sleep and clocks.** logind `PrepareForSleep(true)` sends `System(Suspending)`; `PrepareForSleep(false)` sends `System(Resumed { slept: true })`; the `LockedHint` of Holm's session (`GetSession($XDG_SESSION_ID)`, else `GetSessionByPID` of itself) going from true to false sends `Resumed { slept: false }`. No inhibitor is taken. `ClockChanged`: a `timerfd` with
   `TFD_TIMER_CANCEL_ON_SET` in the system events thread's `poll` (the clock was set), and an `inotify` event for
   `/etc/localtime` (the zone changed; `tzset` is called first). `Locale`'s `offset_at(Wall) -> i32` (minutes) gives the
   UTC offset of a given moment by `localtime_r` (crate `libc`), without waiting, and reflects a changed zone once
   `ClockChanged` is sent. `Clock`'s `mono_now()` reads `CLOCK_BOOTTIME`, which counts sleep. logind
   `PrepareForShutdown(true)`, `SIGTERM` and `SIGHUP` (the signals through the thread wake-up socket) send the program `SessionEnding`,
   and it sends `System(Ending { reason: SessionEnd })`.
3. **Bluetooth** (LNX-019). `org.bluez` `GetManagedObjects`, then `InterfacesAdded`, `InterfacesRemoved` and
   `PropertiesChanged` of `Device1`, `Battery1`, `Adapter1`; each sends `BluetoothChanged`, and `ReadBluetooth` answers
   `BluetoothList(op, Option<Vec<BtDevice>>)`: a reading that fails answers none; every `ReadBluetooth` is answered. Paired devices with name, kind (icon name table of the chapter),
   connected, battery level. A device seen by two adapters is two entries, keyed by object path. Radio: the first adapter's
   `Powered`. Connect, disconnect and `Powered` are set by D-Bus calls; an error reply is sent as failed, and the radio value is the one BlueZ reports afterwards. "First adapter" is the one with the lowest object path. `Radio` is sent when the topic starts and at each change; the reply to `Powered` gives `RadioDone(op, ok)`, the reply to `Connect` or `Disconnect` gives `ConnectDone(op, ok)`. No discovery is ever started.
4. **Online and adapters** (LNX-021). `Online(Online, Offline or Unknown)` and `Adapters` are sent once at every start of the topic
   `Connectivity`. NetworkManager `Connectivity` = 4 is `Online`, every other value, 0 (unknown) too, `Offline` (LNX-021); this backend
   never sends `Unknown`;
   `PropertiesChanged` follows it, and `Online` is sent again only when the value differs from the last one sent. A netlink route socket (link, address and route groups) sits in the system events thread's
   `poll` for the whole run. On its messages the backend reads `getifaddrs`, 1 s after the last, and if the list changed sends
   `NetworkChanged` (`transfer.md`) and, with the topic `Connectivity` wanted, `Adapters`. The list is every interface that is up and running, without loopback, with its name, addresses and
   masks, `description` (the name again), `windows_vpn` false, `tunnel` (`/sys/class/net/<name>/tun_flags` exists or its
   `type` is not 1, *proposal*) and `default_route`. The default route belongs to the interface whose address the system picks for a UDP socket
   "connected" to `192.0.2.1`, else to `2001:db8::1` (documentation addresses; connecting sends nothing, and routing rules of
   a VPN are honoured). The same list is also the `Connectivity` call "list adapters with addresses and masks", handed to `holm-net` for the nearby
   broadcast (`crates.md` rule 5). Without
   NetworkManager, the value is `Online` while any interface but loopback is up and running, else `Offline` (chapter
   LNX-021), sent on each change.
5. **Details** (`ReadLink(op)`). The answer `Link(op, Option<LinkInfo>)` comes within 3 s with what is known; `LinkInfo` has
   the fields of `notifications.md`, without `dhcp`. All rows describe the default-route interface: kind (`/sys/class/net/<name>/wireless`
   means Wi-Fi), addresses (one IPv4, one IPv6, no link-local; a temporary one, by the flags in `/proc/net/if_inet6`, only if
   there is no other), gateway from `/proc/net/route` and `ipv6_route`, DNS servers and suffix from
   `/run/systemd/resolve/resolv.conf`, else `/etc/resolv.conf` *(proposal)*, MAC from `/sys/class/net/<name>/address`, no
   DHCP row. Cable speed: `/sys/class/net/<name>/speed`. Wi-Fi: `nmcli -t -f ACTIVE,SSID,SIGNAL,RATE device wifi list ifname
   <name>` with `LC_ALL=C`, 3 s in all. The line whose first field is `yes` is used. `name` is the SSID (empty: hidden); a cable has none. A rate `<n> Mbit/s` gives `link_bps` = n × 1,000,000. Fields split at `:` not preceded by `\`,
   then `\:` becomes `:` and `\\` becomes `\`. Signal 0 to 100 becomes 0 to 5 bars by `ceil(signal ÷ 20)`. Interface name
   rule: `[A-Za-z0-9._@-]{1,15}`, not starting with `-`.
6. **Location** (LNX-034). Each time the core sends `AskPosition(op)` (it asks again after the switch went off and on,
   TLB-004): GeoClue2 `Manager.GetClient`, `DesktopId` = `holm`,
   `RequestedAccuracyLevel` = 4 (city), `Start`, then wait for `LocationUpdated` up to 12 s. The position is checked
   (latitude −90..90, longitude −180..180, finite) and rounded to 0.1° on the D-Bus thread; only the rounded value leaves the
   backend. `Stop` is called in every case. The answer is `PositionFound` or `PositionFailed` within 12 s.

### F. Files, sticks, opening, sealing (LNX-020, LNX-022, LNX-031, LNX-032)

1. **Autostart** (LNX-020). Text and rules of the file are `formats-files.md` 11.3. Write: the `autostart` folder is opened
   with `O_DIRECTORY | O_NOFOLLOW` (created 0700 if missing); a link there refuses. The backend cannot call `holm-data`, so it follows the
   steps of `storage.md` S5 itself (helper `holm.desktop.<12 hex>.tmp` made new with 0600, write, `fsync`, rename). A link in place of the file refuses. Off: `unlinkat` unless it is a
   link. On: the file holds `Exec=<command>` and LF. Turning off with no file there is success. Each result is an event; a refusal carries the reason for SET-008's text.
   `AutostartRead`: on when the file (not a link) holds the line `Exec=<command>` of this running program
   (`formats-files.md` 11.3).
2. **Sticks** (LNX-022). `inotify` on `/run/media/<user>` and `/media/<user>` (`<user>` is the login name of `getpwuid_r`). While one does not
   exist, the nearest existing folder above it (`/run/media`, else `/run`; `/media`, else `/`) is watched for `IN_CREATE` and
   `IN_MOVED_TO` of the next part, and the watch moves down as parts appear. After each watch is added, the folder is read
   once, so a folder made just before is not missed; a mount seen twice is sent once. A new entry is looked up in
   `/proc/self/mounts` every 250 ms for at most 5 s (mount field decoding: `\040`, `\011`, `\012`, `\134` and every other
   octal escape). Size and free space by `statvfs`.
   A mount counts if its folder is directly inside one of the two user folders and its source starts with `/dev/`. The drive
   is `{ id: the folder's path, label: the folder's name, free, total, at_start }` and sends `DriveArrived`; a removed folder sends
   `DriveGone(id)`. When the topic is switched on, the mount list is read once and every such mount is sent the same way, with `at_start` true; it is false for later ones.
3. **Eject.** `Eject(op, id)` answers `Ejected(op, Ok or Err(reason))`. Path rule: absolute, no control character. `gio mount -e -- <folder>` (20 s). If `gio` is missing or fails:
   device rule (starts with `/dev/`, no `..`, no blank) on the mount source, then `udisksctl unmount -b <device>` and
   `udisksctl power-off -b <device>` (20 s each). All with `LC_ALL=C`, so "busy" is recognised by `target is busy` or
   `GDBus.Error:org.freedesktop.UDisks2.Error.DeviceBusy` in any system language. The texts (`reason`), `<tool>` being the program concerned: path rule failed → "Invalid drive path"; `gio` failed and the
   folder has no mount-list line with a source that passes the device rule → "It's no longer mounted"; a tool not found →
   "<tool> isn't installed"; it cannot be started → "Couldn't start <tool>"; deadline → "<tool> timed out"; another exit code:
   standard error with "busy" → "An app still uses it", else its first non-empty line, else "It didn't let go"; `power-off`
   failing after `unmount` → "The drive was unmounted. Power off failed. " followed by that text. A failure of `gio` alone is
   never shown: `udisksctl` decides.
4. **Open** (LNX-031). A target must pass the one check of `storage.md` S11 ("a link or path opens", in `holm-base`), and on
   Linux `ms-settings:` is refused too. Then `xdg-open <target>`, standard streams closed, not killed: a thread waits up to 10 s; exit 0, or still running then, is success (the thread then goes on waiting, so the process is reaped; the same for every program that is never killed). Success sends `Opened(op)`, also for the two
   ways below; a missing tool or another exit code sends `OpenFailed(op)`, which the core
   shows (*proposal* of LNX-031). `Activate(op, app_id)`: app ids by the Linux pattern of S11; then `gtk-launch -- <id>`, 3 s, success is exit code 0.
   "Show in folder": the path rule of S11, then `FileManager1.ShowItems` with the file as `file://` address; without it
   `xdg-open <parent>`. A program the user picked (`OpenTarget`, `ai-usage.md`): a `.desktop` file by `gio launch <path>`,
   anything else started directly, never killed. Storage tools are started the same way.
5. **Folders.** `user-dirs.dirs` in the config folder: `XDG_DOWNLOAD_DIR` and `XDG_PICTURES_DIR`, `$HOME/` expanded, relative
   values ignored; else `~/Downloads` and `~/Pictures`. Screenshots: `<pictures>/Screenshots`. Storage tool: the first found of
   `baobab`, `filelight`, `qdirstat`, else `xdg-open $HOME`; `OpenStorage(op)` starts it and answers `Opened(op)` or `OpenFailed(op)`. `ReadSystemDisk(op)` answers `SystemDisk(op, Option<{ free, total }>)` of `/`
   (`statvfs`).
6. **Sounds and Handy.** Alarm: the first file of `alarm-clock-elapsed`, `complete`, `bell` (`.oga`, `.ogg`) under
   `sounds/freedesktop/stereo` of each entry of `$XDG_DATA_DIRS` (unset: `/usr/local/share:/usr/share`), played by `paplay`
   or `pw-play`; without such a file or without one of these two players, three beeps (`media.md` N1) written as a WAV to Holm's private temp folder (`storage.md`) and played by
   `paplay`, `pw-play` or `aplay`. `Play(Chime)`: the WAV handed over by `set_chime`, written and played the same way; the
   temp files are deleted when the player ends, and at Holm's end a running player is killed and its file deleted, so none
   is left (MED-026). No player: silent. One sound at a time: `StopSound` or the next `Play` kills
   the running player's group; a player still running after 30 s is killed *(proposal)*. Handy: `HOLM_HANDY_PATH` if absolute, else `handy` by S.4, else `Handy*.AppImage` in
   `~/Applications` and `~/.local/bin` that is a regular executable and not a link; looked up again right before starting;
   started with `--start-hidden` only if no process with that executable runs (`/proc/*/exe`, and for an AppImage the `APPIMAGE` value in `/proc/*/environ` of the same user). `Job(FindHandy)` answers `HandyFound(Option<PathBuf>)`, `StartHandy(path)` starts it as
   above, and while `Want(Dictation, true)` `HandyListening(true)` is sent when the microphone list of P.8 (kept for this topic too) gets an entry whose binary is `handy`, any case, and `false` when the last such entry goes.
7. **Sealing** (LNX-032). The trait `Secrets` reports "no system seal". `holm-data` then seals with `secret.key` exactly as
   `formats-files.md` 4.3 (format, checks, creation with `link`) and `storage.md` S7 (no new key while sealed data exists).
   A key file or folder with wider rights than 0600 / 0700 is refused until the next start repairs the rights (`storage.md` S1 step 5). The backend gives only the suggested user name: the full name field of `getpwuid_r` (`libc`) up to the first `,`, else the
   login name. It also gives `computer_name()`: `gethostname` (`libc`) up to the first `.`, as 2.10.1
   (`formats-notes.md` 5, item 2).
8. **Lock and wake.** `Instance` opens the lock and the wake socket as `first-start.md` P1 says; it gets
   `private_folder` when it is made, for the fallback socket. `claim` and `listen` run before `start`, so `listen` only binds
   and listens (connections wait in the backlog) and leaves the listener in the object shared with the backend. `start` hands
   it to the system events thread, which accepts and calls `sink` once per connection; `listen` and `unlisten` after `start`
   (a late claim, `Ending`) go to that thread's queue. `listen` returns a `Result`. `Instance::unlisten`, called before
   `Ending`, closes the listening wake socket, so a connect is refused; the socket file stays (`first-start.md` P1, step 7). `flock` errors are mapped:
   `EWOULDBLOCK` → another Holm; `ENOLCK`, `EOPNOTSUPP`, `ENOTSUP` → no locks on this file system; anything else → failed.
   `Instance::tell(title, text)` runs before `start`: over its own short session bus connection it calls `org.freedesktop.Notifications.Notify` (app name `Holm`, id 0, no icon, no actions, expiry -1), waits at most 1 s for the reply, closes, prints the text to standard error and returns; `free_space` is
   `statvfs` of the folder and answers the effect `FreeSpace` (BEA-014).

9. **Existing paths.** `CheckPaths(op, paths)` runs `stat` for each path on a job, 2 s each (each `stat` on a spare thread that is left behind when it does not return). It answers
   `PathExists(op, ..)`, one `(path, result)` for each path in the order asked (`tools.md`): `Present { folder }`; `Unreachable` on a time-out, `ENOTCONN`, `EHOSTDOWN`, `ESTALE`, or when the path lies in a
   folder under `/run/media`, `/media` or `/mnt` that is gone; else `Missing`.
10. **Folder watches** (`WatchFolder(Downloads, on)`, `Want(Screenshots, bool)`). `inotify` with `IN_CREATE`,
    `IN_MOVED_FROM`, `IN_MOVED_TO`, `IN_DELETE`, `IN_DELETE_SELF`, `IN_MOVE_SELF`, only on the folder itself. While a folder
    is missing its parent is watched, and the folder is watched when it appears. Downloads (the folder of step 5): when the
    watch starts, `FolderListing(paths)` of the files directly in it; if the folder is missing then, an empty
    `FolderListing` is sent at once, and when it appears `FileAppeared` for each file in it (no second listing). Then create or
    move in from outside is `FileAppeared(path)`, two moves with one cookie are `FileRenamed(from, to)`, delete or move out
    is `FileDeleted(path)`. `ReadFileFacts(op, paths)` answers `FileFacts(op, Vec<Option<{ size, modified, head: Option<bytes>, link: bool, folder: bool }>>)`,
    `head` the first 256 bytes; links are not followed (`O_NOFOLLOW`). `head` is absent if the content could not be read
    (`storage.md` S11 rule 5), empty for a folder or a link. Screenshots: the backend watches `<pictures>/Screenshots` and
    sends `ShotFolderChanged { path, named_only: false }`; while it is missing it watches the pictures folder, sends
    `ShotFolderChanged { path: pictures, named_only: true }`, and changes over when `Screenshots` appears. A `Screenshots` folder
    that appears after the watch began is watched at once, and each PNG already in it sends `ShotFile`. A `.png` created
    or moved in sends `ShotFile(path)`. `IN_Q_OVERFLOW` is logged.
11. **Proxy** (`dialler.md` step 2 has the rules). A blocking call on the caller's thread: the environment variables; with none
    set, on KDE (`XDG_CURRENT_DESKTOP` holds `KDE`) the section `Proxy Settings` of `kioslaverc` in the config folder, else
    `gsettings get` of `org.gnome.system.proxy mode` and `ignore-hosts` and of `org.gnome.system.proxy.https host` and
    `port`, all `gsettings` calls of one question together at most 4 s, so that the answer arrives before the dialler's 5 s.
    Only GNOME `mode` `'manual'` with a host and a port above 0 names a proxy. KDE keys: `ProxyType` (only 1, manual, names
    one), `httpsProxy` (`http://host port` or `http://host:port`), `NoProxyFor` (comma list), `ReversedException`. Everything
    else is `Direct`; the list rules are `dialler.md` step 2. Parsing is in the pure half.
    **Locale:** `locale()` returns `LocaleInfo` (`events-and-effects.md`). `language` and `format_locale` are both the first
    non-empty of `LC_ALL`, `LC_MESSAGES`, `LANG`, without encoding; none set: both none (*proposal*: 2.10.1 took both from
    one locale, not measured). `decimal_sign` is that locale's radix character, read by `libc` `newlocale` (with the whole
    value, encoding included), `nl_langinfo_l(RADIXCHAR)` and `freelocale`, without changing the process locale; `.` if the
    locale is not installed or none is set.
12. **Processes and foreign databases** (`ai-usage.md`). `info(pid)`: start time from `/proc/<pid>/stat` with the boot time,
    program path by `readlink` of `/proc/<pid>/exe`. `run(program, args, folder, time_limit, output_limit)`: S.4 with these
    limits, error output discarded; `agy` is looked for where `formats-neighbours.md` 9.13 says. `ForeignDb`:
    `libsqlite3.so.0` with `libloading`, another program's file opened read only (`mode=ro`, never created), links refused,
    busy timeout 500 ms, the key bound as a parameter.

### N. Notifications (LNX-023 to LNX-025)

1. **Monitor** (LNX-023). A private session connection calls `org.freedesktop.DBus.Monitoring.BecomeMonitor` with one rule:
   `type='method_call',interface='org.freedesktop.Notifications',member='Notify'`. A refusal sets the capability
   `NotificationTexts` to `Limited("Session D-Bus monitoring is unavailable – app badge counts only")` and sends
   `NotifyAccess` with that value; it is tried again only with
   the next new session connection. A lost connection sends `NotifyAccess(Missing)`; it reconnects by the bus state table,
   calls `BecomeMonitor` again. Every successful `BecomeMonitor`, the first included, sends `NotifyAccess(Available)`.
   `NotifyAccess(value)` (`Available`, `Limited` or `Missing`) is sent at every start of the topic `Notifications` and at
   each change. `AskNotificationAccess(op)` is answered at once with `NotificationAccess(op, true)`.
   `RefreshNotifications` is ignored (no answer).
2. Each message is decoded by `zbus` as a typed body `(s u s s s as a{sv} i)`; a body of another signature is dropped. So no
   text can pass as another message or field. App name at most 256 characters, title and text at most 4096. `lines` is the title,
   then the body split at its line breaks, each as sent; the core removes markup and empty lines and finds a web address line
   (`notifications.md` N2, N3). App id: the `desktop-entry` hint if it passes the app id rule (F.4), else the app name
   if it is not empty, at most 256, does not start with `-` and holds no `..`, `/`, `\`, `=` or control character; else the
   notification is dropped. Each `Notify` call sends one `Notification(SystemToast { id: replaces_id (0 = none), app_id, app_name, lines,
   ticks: arrival time in .NET UTC ticks })`. The `app_icon` field (at most 4096 characters) is kept per app id, the newest
   128, for N.5; picture hints are not read (LNX-023).
3. The backend keeps no notification list: which ones are unread, the newest 60 and the replacing of one by a later one with
   the same app and lines are the core's (`notifications.md`). Switching reading off clears the badges, logos and icon fields.
4. **Badges** (LNX-024). Signal `com.canonical.Unity.LauncherEntry.Update(s app_uri, a{sv} props)` on the session connection.
   The id is `app_uri` without `application://` and `.desktop`, checked by the app id rule. `count` 0 to 9999 (clamped);
   `count-visible` false gives 0; missing means visible if count > 0. An `Update` without `count` uses the last count of that app (0 if none). The event is `Badge(app_id, count)`. At most 256 apps; a new one beyond that is ignored.
5. **Logos** (LNX-025). `AppLogo(op, app_id)` runs on a job and answers `Logo(op, Option<picture>)`, decoded pixels. Order:
   the picture file of the app's last notification (`file://` without host, query or fragment, or a plain
   absolute path in `app_icon`), else `app_icon` as icon name, then `Icon=` of the desktop file in `/usr/share/applications`,
   `/var/lib/flatpak/exports/share/applications`, `~/.local/share/applications`. Icon names with `/`, `\`, NUL or `..` are
   refused; search order: PNG only, hicolor sizes 48, 64, 32, 128, 256, 96, 24 in `~/.local/share/icons`, `/usr/share/icons`,
   `/usr/local/share/icons`, `/var/lib/flatpak/exports/share/icons`, then `/var/lib/snapd/desktop/icons`, then
   `/usr/share/pixmaps` (chapter LNX-015).
   Files are opened with `O_NOFOLLOW | O_NONBLOCK` and must be regular by `fstat`, desktop files too. A link is followed only inside the listed folders and only if `openat2` with
   `RESOLVE_NO_MAGICLINKS` gives a file below `/usr/share`, `/var/lib/flatpak` or `~/.local/share`; the checks run on the
   opened handle (`fstat`, `/proc/self/fd` path), so the link cannot change in between. PNG checked by its signature, at
   most 1 MiB; desktop files at most 64 KiB. A kernel without `openat2` follows no link. 128 logos kept, oldest dropped.

### C. Camera, screen and text (LNX-026 to LNX-030)

1. **Camera in use** (LNX-026). `inotify` on `/dev` for `IN_CREATE`, `IN_DELETE` of `video*`, and on each `/dev/video*` for
   `IN_OPEN`, `IN_CLOSE_WRITE`, `IN_CLOSE_NOWRITE`. 250 ms after the last of these, one scan of `/proc/<pid>/fd` of the
   same user's processes for links to a `/dev/video*`; the result goes out if it changed. A holder named `pipewire` or
   `wireplumber` stays in the list, with an empty `name` and `key` (*proposal*; the "unknown app" of NTF-015), so its
   service is never named as the app. Holm's own opens are
   left out. This runs while `Privacy` is wanted. The list goes out as `Camera(Vec<{ name, key, since }>)`, filled like the microphone list (P.8, with the
   process name as the binary and as `application.name`; `since` is
   when the holder was first seen), also once when the topic starts, empty or not. No timer runs when no camera is opened.
2. **One picture** (LNX-027). `GrabScreen(op, screen id)` answers `ScreenGrabbed(op, Ok(picture, rect, scale, x11_only) or
   Err)`; `x11_only` is true only for the last way below. Wayland is `WAYLAND_DISPLAY` set or `XDG_SESSION_TYPE` = `wayland`. On X11: `GetImage` (MIT-SHM
   if offered) of the whole screen (`rect`, its place and size in device pixels). `scale` is the same for every way: the
   picture's width ÷ (the screen's width ÷ the screen's scale), the picture's pixels per view unit. Under Wayland, in order: `grim -g "<x>,<y> <w>x<h>" -t png -` (3 s; area divided by the
   screen's scale, *proposal*); portal `Screenshot` with `interactive` = false, answer awaited up to 60 s; a response code 1
   (user refused) stops the chain with "refused"; the answer must be a `file://` address without host of a regular file that
   is not a link (opened like a logo, at most 32 MiB), deleted after reading; `spectacle -b -n -f -o <file>` (4 s); `gnome-screenshot -f <file>` (4 s); last the X
   server; this one answer carries the flag "X11 windows only", so the core adds its notice. `<file>` is a new name in Holm's private temp
   folder, deleted afterwards. A picture of the portal, `spectacle` or `gnome-screenshot` shows either the wanted screen alone or all screens. If it has the
   screen's aspect ratio (within 1 %) and is at least the screen's size, and the other screens make the desktop's ratio
   differ, it is the screen's own picture and is kept as it is. Else it is all
   screens: with `f` = picture width ÷ desktop width, the screen's area times `f` is cut out, not scaled down; if the
   picture's height differs from desktop height × `f` by more than 1 %, the area cannot be right and the next way is tried.
   Outside the screen is black. Limits of *Limits*
   are checked on the PNG header before `decode_png`; cropping works on the decoded pixels.
3. **Text** (LNX-028). `ReadText(op, file)` answers `TextRead`, or `TextFailed(NotInstalled)` if `tesseract` can no longer be
   started, else `TextFailed(Unreadable)`. Offered only if `tesseract` is found at start. The file rule: absolute, regular, not a link, no control
   character, at most 4096 characters. The file is checked with `lstat`, so nothing is opened. `tesseract <file> stdout` with no language option, 15 s, output at most 1 MiB; lines
   trimmed, empty ones dropped.
4. **Stream pictures** (LNX-029). `grab_frame(screen id) -> Result<Picture, GrabError>` (`Picture`: width, height,
   premultiplied 32-bit pixels, blue first, and the box of the screen in desktop device pixels at that moment), called by the capturer's thread. A wanted area (only here; C.2 takes the whole screen) is first intersected with the screen, so (−10, 20, 200, 100) on 1920×1080 reads (0, 20, 190, 100): `GetImage` (MIT-SHM if offered) of the screen, scaled to the size of
   `formats-streams.md` 6.1 (at most 1280 on the longer side, never enlarged), with the pointer from XFixes
   `GetCursorImage` drawn at factor `max(scale, 12/32)` and skipped if broken, empty or above 256×256
   (`streams-and-calls.md` G.1). `GrabError` is `Unavailable` (the system refuses the picture: lock screen, secure desktop, a
   failed read) or `NoScreen` (no screen with that id, or no display can be opened). `ExcludeFromCapture` is never sent on Linux (if it is, it answers
   `Refused`); the backend paints nothing black: the capturer does (`CaptureMask`). Under Wayland the capability
   `ScreenShare` is `Limited("X11 windows only")`, which the core turns into the CAL-005 sentence.
5. **Camera for calls** (LNX-030). `/dev/video0` to `/dev/video63`, opened read and write, `O_NONBLOCK`; the first with
   `V4L2_CAP_VIDEO_CAPTURE` and `V4L2_CAP_STREAMING` and a format YUYV or MJPEG (YUYV first). The call's size is 640 × 480
   (`formats-streams.md` 6.1): of the listed sizes the largest that fits it, else the camera's smallest; none listed: 640 × 480
   is asked for; sizes of 0 or less are ignored; a picture wider than 4096 is refused.
   A device that answers `EBUSY` is skipped for the next one; `EBUSY` is reported only if no other opens. The structs are those of the kernel's `linux/videodev2.h`, declared `#[repr(C)]`, their size asserted against the size field of the ioctl number. YUYV is BT.601 limited range: with c = 298 × (Y − 16), d = U − 128, e = V − 128: R = (c + 409 e + 128) >> 8, G = (c − 100 d − 208 e + 128) >> 8, B = (c + 516 d + 128) >> 8, each clamped to 0..255, alpha 255; one U and V serve two pixels. Calls through `rustix::ioctl` with the numbers of the chapter; 4 buffers mapped with `rustix::mm`; an MJPEG frame goes through `decode_jpeg`; `S_PARM` for 15 frames a second. It is one
   of the devices of `OpenCallDevices` with its own session thread, which gives the newest frame (top-down BGRA with width and height, at most every
   66 ms) to the camera function in the `queues` of this call (made by `holm`); that function takes a frame only when the
   link is ready, scales, encodes at the current quality and fills the waiting place and the preview queue
   (`streams-and-calls.md`). The backend only hands over frames.
   Rows are read by `bytesperline`, never less than width × 2. `CallDevice(op, camera, ..)` errors: `EACCES`/`EPERM` → blocked; no device → missing;
   `EBUSY` → in use; else failed. An unplugged camera ends the picture with "missing", not the call.

### T. Threads

The one X connection is shared: the main thread presents, a stream's session thread grabs pictures, jobs may call. Only the
system events thread reads X events. Another thread that has waited for a reply writes the thread wake-up socket, so events the library
queued meanwhile are not left lying. (This *thread wake-up socket* is a socket pair inside the process, not the
`holm-wake.sock` of *Lock and wake*.) Requests for the system events thread go into its queue, followed by a byte on the
same socket. Its `poll` holds the X socket, `inotify`, the `timerfd`, netlink, the wake-up socket and the `holm-wake.sock` listener. Bus retry timers run on the
D-Bus thread's executor, the sound retry as a timer of the `libpulse` main loop.

**Cancel, end and a dead thread.** `Cancel(OpId)`: a position request calls `Stop` and drops the answer; a portal request is
closed (`Request.Close`); a helper of that operation gets `SIGKILL` on its group; a cover or logo job's answer is dropped.
`Ending`: grabs and selections are released, the buses and the sound context closed, helpers with a deadline killed; programs
opened for the user are left running.

**Starting and death of threads** (`events-and-effects.md` part E). The backend starts its threads (system events, D-Bus,
the camera and call device session threads, jobs and the threads that only wait for a helper, a `stat` or a sound player)
with `Threads::spawn(WorkerId, stack size, body)` and with no other call; the thread inside `libpulse` is a library
thread, and Linux has no loopback thread of its own (P.5 is a stream of that client). The program so sees a panic or an
end, sends `WorkerDied` with the operation numbers from its own map, and calls `clear(WorkerId)` when it handles the
death, which empties that thread's queue (not for `Job` and `Session`), and later `restart(WorkerId)`, which spawns a new
body and empties nothing; the queues live in the backend value. A job thread calls `Threads::took(OpId)` when it takes a
job from the queue (`events-and-effects.md` part E). Every trait method
that starts an operation returns `Result<Option<WorkerId>, Unsupported>`: the thread that took it, or none for work done at
once on the main thread or on the `libpulse` thread. A call whose capability is `Missing` returns `Err(Unsupported)` at
once; a `Limited` one runs; `Want` is always accepted, and where this document names an answer for a missing part (S, W.3,
P.7, F.4) that answer is sent instead. A dead system events or D-Bus thread is reported as `WorkerDied` and started again on
`RestartWorker` (`events-and-effects.md` part E). The X connection belongs to the backend value, not to a thread: it stays,
so shared-memory segments stay valid; the new system events thread releases and takes the grabs and selections again, makes
new `inotify`, `timerfd` and netlink handles and takes the wake listener over. A new D-Bus thread opens its bus
connections anew. Both apply what was asked for (*State*) and send current values; operations named in `WorkerDied` have
failed.

## When something goes wrong

| Step | What fails | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| W | the X connection is lost while running (XWayland ends) | Holm ends (the backend tells the program, `Ending { reason: SessionEnd }`) | saved data | next start |
| S.1 | no X server | the start message of LNX-001 (`first.no-window`, `first-start.md` P1, step 8), exit code 1 | nothing written | next start |
| S.2, S.3 | an extension, library, bus or program missing | the feature is hidden, or shown with its hint (architecture 6.2) | everything | when the topic is wanted again; libraries and programs at the next start |
| S.4 | a helper hangs | the feature's time-out text ("<tool> timed out" for sticks) | — | on the next user action |
| B | bus lost | live values pause; no message | last values | state table |
| W.2 | the window manager drops the kinds | the notch may sink below others | — | next `Show` or `ReassertKinds` |
| W.3 | no SHAPE | clicks beside the notch are caught by the window | — | never; `Limited` |
| W.4 | focus refused | the field has no caret (`overlay-window.md`) | text | next click on the field |
| K.1, K.2 | a grab refused | "{0} is taken by another app" (`overlay-window.md`) | the setting | on a new combo or after a layout change |
| K.3 | some media keys held by others | the settings say how many of seven Holm got (MED-015) | — | when the switch is turned on again |
| K.5 | no XInput 2 | the notch closes only when the pointer leaves | — | never; `Limited` |
| K.6 | no XFIXES, or content over the limit | no history entry | — | next copy |
| P | no `libpulse`, or the server gone | no volume row; the mixer says it is not possible (MED-016); bars move by themselves (MED-008) | last level | sound state table |
| M.3 | cover not loadable | no cover | — | 3 s later at the earliest, on the next track |
| D.3 | BlueZ refuses | the switch goes back (NTF-024) | — | on the next user action |
| D.5 | `nmcli` missing or slow | the page without Wi-Fi rows within 3 s | — | next opening of the page |
| D.6 | no GeoClue, refused, 12 s | the notch offers to choose a city | — | next start, or the switch off and on |
| F.1 | folder not writable, or a link | the switch goes back and the user is told (SET-008) | the old file | next change |
| K.7, K.8 | the clipboard owner does not answer, or another takes the clipboard | no history entry; the asking area says it could not copy | the clipboard | next copy |
| K.9, K.10 | a drag is refused or the target does not finish | the files stay | the shelf | next drag |
| F.10 | a watch cannot be added (limit reached) | no download or screenshot notices | — | next start |
| F.3 | eject fails | the chapter's text for the cause | the stick | next eject |
| F.4 | nothing can open the target | Holm says it could not open it (*proposal* of LNX-031) | — | next click |
| F.7 | key refused or missing with sealed data | `storage.md` S7 text | key file and sealed data unchanged | *Try again* (`storage.md`) |
| N.1 | monitoring refused | the hint "Session D-Bus monitoring is unavailable – app badge counts only" | badges | bus state table |
| C.2 | no way under Wayland, or refused | the picker or QR card says so (TLB-011); after a refusal no other tool starts | — | next use |
| C.3 | no `tesseract` | no "Copy text" button; "Requires Tesseract." in the settings | — | next start |
| C.5 | camera blocked, missing, in use | the call says which (CAL-022) and goes on | the call | next call |

Every failure is one `Log` line with a code and a number (architecture 9.3); no path, name or text from outside is logged.

## Limits

| What | Value | Reason |
| --- | --- | --- |
| Wake-ups at rest from this backend | 0 a minute while the buses and the sound server are there; a missing one that is wanted is retried at the pauses below | LNX-007, LNX-026, architecture 3.5 |
| D-Bus call answer | 5 s | *proposal*; a refused call is "no value" (LNX-002) |
| Bus reconnect pauses | at once, 2, 4, 8, 16, 32, then 60 s | `events-and-effects.md` part E |
| Sound reconnect pauses | 2, 4, 8, 16, then 30 s, for ever | LNX-012 |
| Back within | 35 s after the sound server returns | LNX-012 acceptance |
| Focus answer | 500 ms | *proposal* |
| Shortcut grabs | 4 | LNX-008 |
| Media keys | 7, each × 4 lock states | LNX-033 |
| Loudness stream | mono, 8000 Hz, 10 ms | LNX-013 |
| Mixer rows | 6; burst read after 150 ms | LNX-015, `media.md` X1 |
| Player events merged | 120 ms after the last, at most 1 s | `media.md` M1 |
| Cover | 8 MiB, 6 s (a file here; `https` in the core, `media.md` M4), retry after 3 s | LNX-017 |
| Sound connection for a one-shot effect | 5 s | *proposal* |
| Battery without UPower | the core's `ReadPower` | LNX-018 |
| Clipboard owner answer | 2 s a step, 10 s all | *proposal* |
| Drag out pointer reading; finish | every 16 ms, only while dragging; 5 s | *proposal* |
| `CheckPaths` | 2 s | *proposal* |
| `gsettings`, all calls of one proxy question | 4 s | below the dialler's 5 s |
| `xdg-open` wait; sound player | 10 s, not killed; 30 s, killed | *proposal* |
| `nmcli` | 3 s | LNX-021 |
| Stick mount wait | every 250 ms, at most 5 s | LNX-022 |
| `gio`, `udisksctl` | 20 s each | LNX-022 |
| Notifications kept | 60; text 4096, app name 256 | LNX-023 |
| Badges | 0 to 9999; 256 apps | LNX-024 |
| Logos | PNG 1 MiB; desktop file 64 KiB; 128 kept | LNX-025 |
| Camera scan delay | 250 ms after the last event | LNX-026 |
| Screen or clipboard picture | 32 MiB, 16384 pixels a side, 64 million pixels | LNX-027 |
| `grim` / portal / `spectacle`, `gnome-screenshot` | 3 s / 60 s / 4 s | LNX-027 |
| `tesseract` | 15 s; path 4096; text 1 MiB | LNX-028 |
| Pointer picture | 256 × 256 | LNX-029 |
| Camera devices, width, rate | `/dev/video0` to `63`; 4096; about 15 a second | LNX-030 |
| `gtk-launch` | 3 s | LNX-031 |
| Links opened | `https` 8192 characters; app schemes 200 | `storage.md` S11 (TLB-027, settled in `open-decisions.md`) |
| App id | 128 characters | LNX-031, `storage.md` S11 |
| Location | 12 s, rounded to 0.1° | LNX-034 |
| Clipboard content | as `tools.md` sets for history; text 1 MiB *(proposal)* | TLA-016 |
| `/proc/<pid>/comm` read | 64 bytes | LNX-007 |
| Own X connections | 1 (plus `winit`'s) | architecture 6.3 |

## Windows and Linux

The Windows backend is `platform-windows.md`. The capabilities this backend reports, and when (a name that Windows also
has is the same):

| Capability | `Available` when | Otherwise |
| --- | --- | --- |
| `Transparency` | a compositor owns `_NET_WM_CM_S<n>` | `Limited("no compositor")` |
| `ClickThrough` | SHAPE | `Limited("no SHAPE")` |
| `ClickWatch` | XInput 2 | `Limited("no XInput 2")`; the notch closes on leave |
| `Clipboard` | XFIXES | `Missing`: no history |
| `CapsLock` | XKEYBOARD | `Missing` |
| `HotKey`, `MediaKeys` | always under X11; under Wayland `Limited("only while an X11 window has the keyboard")` | — |
| `FrontWindow` | `_NET_ACTIVE_WINDOW` supported by the window manager; under Wayland `Limited("X11 windows only")` | `Missing` |
| `Volume` | `libpulse.so.0` loads; with no server or output still `Available`, `Volume { level: None }` says so | `Missing("libpulse was not found")` |
| `AppVolume`, `Loudness`, `Outputs`, `ChooseOutput`, `MicMute`, `Calls`, `CallSound` | `libpulse.so.0` loads (the guess of S.3); once a connection was tried, a server answers | `Missing("libpulse was not found")` or `Missing("no sound server")` |
| `Music`, `Notifications`, `NotificationTexts`, `BadgeCounts`, `ShowInFolder` | session bus | `Missing`; `NotificationTexts` `Limited` without monitoring |
| `Battery` | a computer battery in `/sys` (D.1) | `Missing("no battery")` |
| `Sleep` | system bus, logind | `Missing("no logind")` |
| `BluetoothBatteries`, `BluetoothRadio` | BlueZ with an adapter | `Missing("no radio")` |
| `Online` | always | — |
| `Location` | system bus; after a try, GeoClue2 answers | `Missing("no location service")` |
| `Dictation` | Handy found (F.6) | `Missing("not installed")` |
| `Sticks` | a user mount folder can be watched | `Missing` |
| `DiskEject` | `gio` or `udisksctl` found | `Missing` |
| `CameraMonitor`, `Camera` | `/dev/video*` exists and is readable; checked at start, on every change in `/dev` and at `OpenCallDevices` | `Missing("no camera")` or `Missing("camera access is blocked")` |
| `ScreenPicture` | X11; under Wayland `grim`, `spectacle` or `gnome-screenshot` found, or a session bus (the portal) | `Limited("X11 windows only")` |
| `TextRecognition` | `tesseract` found | `Missing` |
| `ScreenShare` | X11 | `Limited("X11 windows only")` under Wayland |
| `CaptureExclusion` | never | `Missing`: the capturer paints the windows black |
| `FileChooser` | the file chooser portal | `Missing` |
| `Open` | always (hiding it would hide the message of LNX-031) | without `xdg-open` each opening sends `OpenFailed` |
| `Overlay`, `Screens`, `Shell`, `Instance` | always | — |
| `Sounds` | always (without a player sounds are silent) | — |
| `Raise` | never; reported right after `start`, so `Raise` and `CheckFront` are not sent | `Missing` |
| `ForeignDb` | `libsqlite3.so.0` loads | `Missing("no SQLite")` |
| `Autostart` | always | — |
| `Secrets` | never | `Missing`: `secret.key` is used |
| `ProgramThatCopied` | never | `Missing` (TLB-009 is Windows only) |

Linux has no update installation (UPD-010), no notification consent page, no system Bluetooth settings link and no own window
region for drawing: only the input shape. Wayland has no native window of Holm's; the notch always runs under XWayland
(architecture 6.3).

## Tests

Kinds: **R** recorded answers (parsing half, runs on Windows and Linux, architecture 6.4 point 2); **X** Xvfb with a private
D-Bus and scripted services in CI; **M** manual list per release on GNOME, KDE and a wlroots desktop.

| Acceptance | Test | Kind |
| --- | --- | --- |
| LNX-001 none of the optional parts | start with an empty `PATH`, no buses, no `libpulse`: notch shows | X |
| LNX-001 no volume row without `libpulse` | capability `Missing`; core hides the row | R, X |
| LNX-001 switches offered | capability list file has `MediaKeys` and `Location` | R |
| LNX-001 hostile names, `gio` in the start folder, `.` in `PATH` | argument builder and `PATH` walker with those inputs; `/tmp/x` absent | R, X |
| LNX-002 no system bus; session bus restart | scripted bus killed and restarted; a fake player's new track arrives | X |
| LNX-003 above, every workspace, no taskbar; after hide and show; editor keeps focus | real window manager | M (X for the properties set) |
| LNX-004 click beside the notch | input shape read back with `ShapeGetRectangles` | X; M for compositors |
| LNX-005 focus back; third window keeps it | two Xvfb clients | X |
| LNX-006 | not built | — |
| LNX-007 fullscreen within 1.5 s, other screen, 0 wake-ups | fake client sets `_NET_WM_STATE`; wake-up count with `perf`/`strace` for 10 minutes | X |
| LNX-008 lock states, taken, layout change | Xvfb with `xdotool`, a second client holding the grab, `setxkbmap dvorak` | X |
| LNX-009 one notice, none for Num Lock | XKB indicator changes | X |
| LNX-010 click closes, scroll does not, no events while closed | XInput 2 raw events from `xdotool`; event counter | X |
| LNX-011 one notice, KDE hint, all off | second client owns `CLIPBOARD` | X |
| LNX-012 balance, own change silent, output switch, 5 minutes down | volume math on numbers (R); `pipewire-pulse` in CI stopped and started | R, X |
| LNX-013 no stream when idle; no microphone dot | stream list of the server | X |
| LNX-014 headset chosen; slow server | form factor table (R); delayed scripted server | R, X |
| LNX-015 two streams one row; page closed no connection; `../x` icon | grouping and icon path (R); stream count | R, X |
| LNX-016 player choice, quit | recorded property bodies (R); fake MPRIS players | R, X |
| LNX-017 unsafe addresses, pipe, 12 MiB, file with `%20` | cover reader | R |
| LNX-018 four cases | `/sys` fixture folders | R |
| LNX-019 level change, refused radio | fake BlueZ | X |
| LNX-020 on, off twice, `%` path, unwritable folder | temp `XDG_CONFIG_HOME` | X |
| LNX-021 cable pulled, `a:b`, hanging `nmcli` | fake NetworkManager; fake `nmcli` script | R, X |
| LNX-022 first stick, busy in German, hanging tool, bad sources | inotify on a temp folder; fake tools with `LANG=de_DE` | R, X |
| LNX-023 fields, embedded text, refused, restart | real `Notify` calls on a private bus with and without monitoring policy | X |
| LNX-024 3 visible, not visible, `../` | recorded signals | R |
| LNX-025 hicolor PNG, bad file address, Flatpak link, link to `/etc` | fixture trees with links | R; M on a Flatpak system |
| LNX-026 recording listed, pavucontrol, 0 wake-ups, server restart | fake recorder; `v4l2loopback` where CI allows, else M | X, M |
| LNX-027 X11 pixels, two-screen crop, consent 10 s and refused, bad answers, hanging `grim`, no tools | crop on numbers (R); fake portal and fake `grim` (X) | R, X, M |
| LNX-028 no tesseract; bad paths | argument checks | R, X |
| LNX-029 X11 picture and pointer; clamp; Wayland sentence | Xvfb `GetImage`; clamp on numbers | R, X |
| LNX-030 in use, size choice, padded rows | size rule and row copy (R); real camera | R, M |
| LNX-031 refused targets, `XDG_DOWNLOAD_DIR`, beeps, no `xdg-open` | rules (R); empty `PATH` (X) | R, X |
| Presenter: size not yet applied, with and without MIT-SHM, `Expose` | Xvfb, `GetImage` of the window | X |
| Clipboard write, private mark, `INCR` both ways, silent owner, clear only if unchanged | second client | X |
| Drop in through the proxy; drag out to an accepting and a refusing target; drag on a real desktop | second XDND client | X, M |
| `SetVolume(1.0)` above 100 % changes nothing, unmute by a level above 0; mixer order and names | numbers | R |
| File dialogs: three effects and their results; `WindowState`, `WindowLost` for a minimized `Normal` window | fake portal; Xvfb with a window manager | X |
| Folder watches: create, rename, delete, file facts, folder appearing later | temp folder | X |
| Adapters and default route; proxy answers from environment, `kioslaverc`, fake `gsettings` | recorded lists; private network namespace | R, M |
| LNX-032 old and new open each other, refusals, 0600/0700, links, 31 bytes, missing key | vectors of `formats-files.md` 12; fixture folders | R, X |
| LNX-033 42 %, one key held elsewhere, released, none taken | Xvfb grabs by a second client | X |
| LNX-034 rounding, no GeoClue, 91 and NaN | fake GeoClue | R, X |

One contract test (architecture 6.4 point 4) runs the same calls against this backend and `ScriptedPlatform`.

## Not in this document

- What is shown and when, with its texts: `overlay-window.md`, `media.md`, `notifications.md`, `tools.md`,
  `tools-outside.md`, `streams-and-calls.md`, `hub.md`.
- Lock, wake socket, the first start and LNX-035: `first-start.md`. Files, atomic write, rights and `secret.key` rules:
  `storage.md`, `formats-files.md`. Proxy, address rule for covers: `dialler.md`. Message types and the scheduler:
  `events-and-effects.md`. Crate names and features: `crates.md`.
- Choices between change requests: the clipboard keeps `WriteClipboard` and `ClipboardWritten` (not `Clipboard::Put` and
  `Copied`), as `tools.md` and `platform-windows.md` use them (fewest parts). Microphone and camera are the two events `Recording` and `Camera`, as `platform-windows.md` and `notifications.md` define them; `MicUse` is made by the core. Capability names stay
  those `platform-windows.md` uses (`AppVolume`, `TextRecognition`), not `Mixer` and `ScreenText`: one name per capability
  on both systems.
- Left open: conflicts 1 to 7; the Wayland shortcut portal (LNX-008, later); the desktop portal for screen sharing (CAL-005,
  later); SVG and Snap logos (LNX-025, later); which tesseract languages (LNX-028: default, as 2.10.1); whether GeoClue
  accepts `holm` without a desktop file (LNX-034); every value marked *proposal*.
