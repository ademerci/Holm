# Handoff Report — M3.2 (`crates/holm-platform-linux`) Implementation Blueprint

**Summary:** `crates/holm-platform-linux` replaces all 24 types across the 23 C# files in `Holm.Platform.Linux/` using pure-Rust Wayland (`wayland-client 0.31`, `wayland-protocols 0.32`, `wayland-protocols-wlr 0.3`), pure-Rust X11 (`x11rb 0.13`), pure-Rust D-Bus (`zbus 5` over `tokio`), runtime `libloading` for `libpulse.so.0` (with verified 64-bit LP64 `#[repr(C)]` ABI structs), and `rustix`/`libc` for `statx`, `inotify`, `/proc`, `/sys`, and `malloc_trim`, requiring zero Linux `-dev` C headers.

---

## 1. Observation

### 1.1 Existing C# Inventory (`Holm.Platform.Linux/`)
Inspected all 24 `.cs` files + `Holm.Platform.Linux.csproj`:
- `Holm.Platform.Linux.csproj` (1–27): `net10.0`, `AllowUnsafeBlocks=true`, references `SkiaSharp 3.119.4` and `Tmds.DBus.Protocol 0.94.1`.
- `Bus.cs` (1–196): Lazy `Session`/`System` D-Bus connections with auto-reconnect on disconnect, `GetAllAsync`, `GetAsync`, `SetAsync`, `CallAsync`, `WatchAsync`, `FirstString`/`FirstBool`.
- `LinuxPlatformServices.cs` (1–30): Wires 23 domain properties (`Identity` -> `UnixIdentityPlatform`, `MediaKeys` -> `NoMediaKeysPlatform`, `Location` -> `NoLocationPlatform`, and 20 `Linux*Platform` services).
- `LinuxNotchWindowPlatform.cs` (1–136): `_NET_WM_STATE_{ABOVE,STICKY,SKIP_TASKBAR,SKIP_PAGER}` via `ClientMessage` to root, `XShapeCombineRectangles(ShapeInput, ShapeSet)`, `SetKeyboard` (`XGetInputFocus` + `_NET_ACTIVE_WINDOW` source=2 + `XSetInputFocus` + `XQueryTree` child check on release), `TrimMemory` -> `libc::malloc_trim(0)`.
- `LinuxMediaPlatform.cs` (1–343): MPRIS2 `NameOwnerChanged` (in-process prefix filter avoiding `arg0namespace` quirk), `PropertiesChanged`, `Seeked`, player ranking `(Playing?4 : hasTrack?2 : 1) + (chosen?1 : 0)`, `Seek` (`SetPosition(ox)` only if `trackId.StartsWith('/')`), `Identity` cache (cap 32), `FallbackName`, `Number` variant coercion, `JoinStrings`, `LoadCoverAsync` (`data:;base64`, `file://` via `LinuxFileChecks`, `https://` without userinfo and `allowRedirects: false`, `MaxCoverBytes = 8 MiB`, 6s timeout, 3s retry cooldown).
- `LinuxFileChecks.cs` (1–121): `IsRegularFile(path, maxBytes)` using `statx(AT_FDCWD, path, AT_SYMLINK_NOFOLLOW, STATX_TYPE, buf)` (`mask` at `+0`, `mode` at `+28`, `(mode & 0xF000) == 0x8000`, `ENOSYS=38` fallback), `ReadBoundedFileAsync` / `ReadBoundedFile` (16 KiB chunks, rejects 0-byte or `> maxBytes`).
- `LinuxAudioPlatform.cs` (1–468): `libpulse.so.0` via `pa_threaded_mainloop`, `PA_CONTEXT_NOFAIL = 2`, `@DEFAULT_SINK@`, `@DEFAULT_MONITOR@` 8000 Hz `SampleFloat32 = 5` mono 10 ms (`ChunkSamples = 80`) `PA_STREAM_ADJUST_LATENCY = 0x2000` -> `sqrt(sum/80) * 4f` -> `LevelEnvelope::Push`, `Outputs`/`SetDefaultOutput`, `GlyphOf(formFactor, port)`, `Reconnect` backoff `2000 * failures` (`MaxFailures = 6`).
- `LinuxAppVolumePlatform.cs` (1–287): Separate `libpulse.so.0` connection (`"Holm mixer"`), `SubscribeSinkInput = 0x0004`, `pa_sink_input_info` -> `AppVolumeList.Build`, `WaitForWrite` blocking on `pa_operation_get_state == 0`, `FindIcon` scanning 5 icon roots × 7 sizes (`48x48`..`24x24`) + `/usr/share/pixmaps`, rejecting `/`, `\`, `\0`, `..`.
- `LinuxDevicePlatforms.cs` (1–231):
  - `LinuxPowerPlatform` (16–106): `/sys/class/power_supply` (skips `scope == "Device"`, averages `capacity`, `onAc = mainsSeen ? mainsOnline : !discharging`), UPower `PropertiesChanged` + `login1.Manager.PrepareForSleep(bool)`.
  - `LinuxBluetoothPlatform` (112–231): `org.bluez` `ObjectManager.GetManagedObjects` for `Device1`+`Battery1` (`ScanBatteries`), `Adapter1` (`RadioAsync`/`SetRadioAsync`), `Paired` (`CanConnect: true`), `SetConnected`, `GlyphFor` mapping to `DeviceGlyphs`.
- `LinuxNotificationsPlatform.cs` (1–319): Separate `BecomeMonitor` connection for `org.freedesktop.Notifications.Notify` (`susssasa{sv}i`) + shared `Bus.Session` watch for `com.canonical.Unity.LauncherEntry.Update` (`sa{sv}`), HTML markup strip + decode, web-host last-line move, `Keep = 60`, `MaxLogos = 64`, `MaxLogoBytes = 2 MiB`, `MaxDesktopFileBytes = 256 KiB`, `IsSafeDesktopEntry`, `.desktop` `Icon=` lookup, plus legacy `ParseNotify`/`IsLastArgument` test helpers.
- `LinuxSensorPlatform.cs` (1–405): `libpulse.so.0` (`"Holm privacy"`, `SubscribeSource | SubscribeSourceOutput | SubscribeServer`, excludes `_monitors` and `pavucontrol`/`Peak detect` and `corked != 0` and own PID, `pa_context_set_source_mute_by_name`) + background `inotify_init1(0x80000)` on `/dev` (`InCreate | InDelete`) and `/dev/video*` (`InOpen | InCloseWrite | InCloseNoWrite`) with `poll(..., 1000)` and 250 ms timer -> `/proc/{pid}/fd` symlink + `/proc/{pid}/comm`, `Key()`/`NameOf()` normalization, sorted `Camera` first then `Since`.
- `LinuxScreenPlatform.cs` (1–376): `IsWayland` (`WAYLAND_DISPLAY` or `XDG_SESSION_TYPE=wayland`) -> `grim` (3s timeout) -> `org.freedesktop.portal.Screenshot` (4s timeout, deletes temp file) -> `spectacle` -> `gnome-screenshot` -> X11 `XGetImage` (error-guarded, root-clamped, 24/32 bpp, `ByteOrder` 0/1), `DecodeImage` (`allowScaledWhole`), `CanReadText`/`ReadTextAsync` (`tesseract <path> stdout`).
- `LinuxScreenGrabber.cs` (1–192): Box-averaging downscaler (`Bounds(count, over)`) over 32-bpp `ByteOrder=0` `XGetImage` + `XFixesGetCursorImage` premultiplied ARGB cursor composite (`size = scale < 1 ? max(12, 32*scale)/32 : 1`).
- `LinuxClickAwayPlatform.cs` (1–78): XInput2 `XIQueryVersion(2, 0)` + `XISelectEvents` (`DeviceId = 1`, `XI_RawButtonPress = 15`) on root window, filtering `GenericEvent (35)`.
- `LinuxClipboardPlatform.cs` (1–67): `XFixesSelectSelectionInput(root, CLIPBOARD, 1)`.
- `LinuxCapsLockPlatform.cs` (1–77): `XkbOpenDisplay` + `XkbSelectEvents(0x0100, 1<<4, 1<<4)` + `XkbGetIndicatorState` (`(state & 1) != 0`).
- `LinuxHotKeyPlatform.cs` (1–85): `XKeysymToKeycode(XK_h = 0x68)` + `XGrabKey` across `LockStates = [0, LockMask(2), Mod2Mask(16), LockMask|Mod2Mask]` + `IgnoreErrors`.
- `LinuxConnectivityPlatform.cs` (1–138): `org.freedesktop.NetworkManager` `Connectivity == 4` + `PropertiesChanged` + fallback link-up check; `CurrentLink()` via `/proc/net/route` (`00000000`), `/sys/class/net/{dev}/wireless`, `speed * 1_000_000`, `nmcli -t -f ACTIVE,SSID,SIGNAL,RATE device wifi list ifname {dev}`.
- `LinuxRemovableDrivesPlatform.cs` (1–154): `FileSystemWatcher` on `/run/media/$USER` and `/media/$USER`, 20×250ms mount poll against `/proc/self/mounts` (`\040` unescape), `Eject` via `gio mount -e` then `udisksctl unmount -b` + `udisksctl power-off -b`, 20s timeout killing process tree.
- `LinuxAutostartPlatform.cs` (1–62): `$XDG_CONFIG_HOME/autostart/holm.desktop`, `Exec` escapes `\`, `"`, `` ` ``, `$`.
- `LinuxShellPlatform.cs` (1–118): `user-dirs.dirs` (`XDG_DOWNLOAD_DIR`, `XDG_PICTURES_DIR`, `$HOME` expansion), `xdg-open`, `gtk-launch`, `org.freedesktop.FileManager1.ShowItems`, `OpenStorage` (`baobab`, `filelight`, `qdirstat`, fallback `$HOME`).
- `LinuxSoundPlatform.cs` (1–140): `/usr/share/sounds/freedesktop/stereo/{alarm-clock-elapsed,complete,bell}.oga` via `paplay`/`pw-play` (skipping `aplay` for `.oga`), fallback `Tone(880, 0.12, 0.10, 3)` 22050 Hz 16-bit mono WAV written to `0700`/`0600` private temp dir.
- `LinuxForegroundPlatform.cs` (1–105): `_NET_ACTIVE_WINDOW`, `_NET_WM_STATE` (`FULLSCREEN`, `MAXIMIZED_VERT`, `MAXIMIZED_HORZ`), `XGetWindowAttributes` + `XTranslateCoordinates` screen-center bounds check & heuristic fullscreen/max (`>=98%` W, `>=85%` H), `_NET_WM_PID` -> `/proc/{pid}/comm`.
- `LinuxDictationPlatform.cs` (1–48): `FindHandy` (`$PATH` `"handy"`, `~/Applications` / `~/.local/bin` `"Handy*.AppImage"` descending), `Launch` (`--start-hidden` if no `"handy"` process), `ReportsListening => false`.

### 1.2 Existing Tests & Workspace State
- `Holm.Tests/Linux/`: `LinuxPlatformTests.cs` (264 lines), `AppVolumeTests.cs` (50 lines), `AutostartTests.cs` (31 lines), `LinuxSoundTests.cs` (18 lines).
- `Holm.Tests/LinuxNotificationsTests.cs` (50 lines) + `Holm.Tests/SecurityRemediationTests.cs` (483–514).
- Workspace `Cargo.toml` uses `edition = "2024"`, `resolver = "3"`. `crates/holm-core/Cargo.toml` already uses `tokio 1.54.1`, `reqwest 0.13.5` (`rustls`), `base64 0.23.1`, `thiserror 2.0.21`, `tracing 0.1.44`, `url 2.5.9`.
- `~/.cargo/registry/cache` already holds: `wayland-client 0.31.13`, `wayland-protocols 0.32.11`, `wayland-protocols-wlr 0.3.11`, `x11rb 0.13.2`, `x11rb-protocol 0.13.2`, `libloading 0.8.9`, `rustix 1.1.6`, `libc 0.2.191`, `inotify 0.11.1`, `image 0.25.10`, `png 0.18.1`, `tokio 1.54.1`.

---

## 2. Logic Chain

1. **Zero `-dev` Header Policy -> Pure-Rust Protocols + `libloading`**:
   - Inspecting `wayland-client-0.31.13/Cargo.toml` confirms that omitting the `system` feature uses the pure-Rust `wayland-backend` (`client_rs`), requiring zero `libwayland-dev`.
   - Inspecting `x11rb-0.13.2/Cargo.toml` confirms that `RustConnection` with `features = ["shape", "xfixes", "randr", "xkb", "xinput"]` requires zero `libxcb-dev`/`libX11-dev` and avoids `dl-libxcb` (which would pull in `once_cell`).
   - `zbus 5` (`default-features = false, features = ["tokio"]`) speaks D-Bus wire protocol directly over the Unix socket on the existing `tokio` runtime, avoiding `libdbus-1-dev` and `async-io`.
   - PulseAudio/PipeWire client communication uses `libloading 0.8` to open `libpulse.so.0` at runtime, avoiding `libpulse-dev`.

2. **64-bit LP64 PulseAudio ABI Offsets -> Verified `#[repr(C)]` Structs**:
   - All magic offsets in `LinuxAudioPlatform.cs`, `LinuxAppVolumePlatform.cs`, and `LinuxSensorPlatform.cs` correspond 1:1 with standard 64-bit LP64 C layouts of `pa_server_info`, `pa_sink_info`, `pa_sink_port_info`, `pa_source_info`, `pa_sink_input_info`, and `pa_source_output_info`.
   - Defining `#[repr(C)]` structs in Rust and verifying every field offset with `core::mem::offset_of!` unit tests eliminates raw pointer arithmetic bugs while guaranteeing ABI parity.

3. **Dual Wayland + X11/XWayland Dispatch**:
   - Unlike Avalonia (which always runs under XWayland), `holm-ui` supports native Wayland (`zwlr_layer_shell_v1`) as well as X11/XWayland (`x11rb`).
   - Therefore, `LinuxNotchWindowPlatform`, `LinuxScreenPlatform`, `LinuxScreenGrabber`, `LinuxClipboardPlatform`, `LinuxClickAwayPlatform`, `LinuxHotKeyPlatform`, and `LinuxForegroundPlatform` must inspect `WindowHandle` / session type (`WAYLAND_DISPLAY` / `XDG_SESSION_TYPE`) and dispatch to native Wayland protocols first where available, with X11/XWayland fallback and explicit capability/caveat handling.

---

## 3. Caveats

1. **Wayland Global Input / Clipboard / Focus Isolation**:
   - **No global key grab (`LinuxHotKeyPlatform`)**: Wayland compositors prohibit X11-style `XGrabKey`. On XWayland, `x11rb` `grab_key` catches keys only when an XWayland window is focused; on pure Wayland without XWayland, `HotKey::start()` returns `false` unless `org.freedesktop.portal.GlobalShortcuts` is wired later.
   - **No global raw pointer tap (`LinuxClickAwayPlatform`)**: Wayland compositors do not send `XI_RawButtonPress` to unfocused surfaces. On Wayland, click-away must combine `zwlr_layer_surface_v1` keyboard-focus loss / `wl_pointer::leave` (handled by `holm-ui` surface events) with `x11rb` `XI_RawButtonPress` when `DISPLAY` is active.
   - **Clipboard monitoring (`LinuxClipboardPlatform`)**: Standard `wl_data_device` only delivers selection offers to the focused surface. On wlroots compositors, `zwlr_data_control_manager_v1` (`wayland-protocols-wlr`) or `ext_data_control_manager_v1` (`wayland-protocols` `staging`) receives background selection updates; on GNOME/KDE without data-control, fall back to XWayland `xfixes::select_selection_input` when `DISPLAY` is set.
   - **Foreground window (`LinuxForegroundPlatform`)**: `_NET_ACTIVE_WINDOW` only sees XWayland windows on Wayland; bind `zwlr_foreign_toplevel_manager_v1` (or `ext_foreign_toplevel_list_v1`) on wlroots compositors when available, falling back to `x11rb` `_NET_ACTIVE_WINDOW`.
   - **Capture hiding (`HideFromCapture`)**: Neither X11 nor standard Wayland exposes Windows' `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`; `hide_from_capture` returns `false` on both.
2. **64-bit LP64 PulseAudio Offsets**: The PulseAudio struct layouts in §4.4 assume 64-bit LP64 (`x86_64`/`aarch64`). On 32-bit targets (out of scope for `x86_64-unknown-linux-gnu`), pointer/alignment padding would differ.
3. **`holm-platform` Trait Signatures**: M3.1 (`explorer_m3_1`) is finalizing exact Rust trait names and async/callback signatures concurrently. Module skeletons in §4 assume the 1:1 trait mapping from `Holm.Platform/*.cs` and `PROJECT.md`/`SCOPE.md` (async methods returning futures or tokio-backed handles, `Arc<dyn ...>` or concrete `LinuxPlatformServices`).

---

## 4. Conclusion — Complete Blueprint for `crates/holm-platform-linux`

### 4.1 `crates/holm-platform-linux/Cargo.toml`

```toml
[package]
name = "holm-platform-linux"
version.workspace = true
edition.workspace = true
license.workspace = true

[dependencies]
holm-core = { path = "../holm-core" }
holm-platform = { path = "../holm-platform" }

base64 = "0.23.1"
libc = "0.2.191"
libloading = "0.8.9"
png = "0.18.1"
raw-window-handle = "0.6"
reqwest = { version = "0.13.5", default-features = false, features = ["rustls", "http2"] }
rustix = { version = "1.1.6", features = ["fs", "event", "process"] }
thiserror = "2.0.21"
tokio = { version = "1.54.1", features = ["rt-multi-thread", "sync", "time", "process", "io-util", "fs", "net"] }
tracing = "0.1.44"
url = "2.5.9"
wayland-client = "0.31.13"
wayland-protocols = { version = "0.32.11", features = ["client", "staging", "unstable"] }
wayland-protocols-wlr = { version = "0.3.11", features = ["client"] }
x11rb = { version = "0.13.2", features = ["shape", "xfixes", "randr", "xkb", "xinput"] }
zbus = { version = "5", default-features = false, features = ["tokio"] }

[dev-dependencies]
tokio = { version = "1.54.1", features = ["macros", "rt-multi-thread", "test-util"] }
```

### 4.2 Exact Module Layout & 24-Type Mapping

| C# Source File (`Holm.Platform.Linux/`) | C# Class | Rust Module (`crates/holm-platform-linux/src/`) | Rust Type(s) |
|---|---|---|---|
| `LinuxPlatformServices.cs` | `LinuxPlatformServices` | `lib.rs` | `LinuxPlatformServices` (`pub use` submodules) |
| `Bus.cs` | `Bus`, `SignalInfo`, `MessageWriterBox` | `bus.rs` | `Bus` (`Bus::session()`, `Bus::system()`, reconnect-on-drop `zbus::Connection`) |
| `LinuxFileChecks.cs` | `LinuxFileChecks` | `file_checks.rs` | `is_regular_file`, `read_bounded_file`, `read_bounded_file_async` (`statx`) |
| `LinuxNotchWindowPlatform.cs` | `LinuxNotchWindowPlatform` | `window.rs` | `LinuxNotchWindowPlatform` (Wayland `layer_shell` + X11 `x11rb` + `malloc_trim`) |
| `LinuxMediaPlatform.cs` | `LinuxMediaPlatform` | `media.rs` | `LinuxMediaPlatform` (MPRIS2 via `zbus`, `load_cover`, `fallback_name`) |
| `LinuxAudioPlatform.cs` | `LinuxAudioPlatform` | `pulse/mod.rs`, `pulse/abi.rs`, `audio.rs` | `PulseLib` + `LinuxAudioPlatform` (volume, `@DEFAULT_MONITOR@` 8kHz -> `LevelEnvelope`, outputs) |
| `LinuxAppVolumePlatform.cs` | `LinuxAppVolumePlatform` | `app_volume.rs` | `LinuxAppVolumePlatform` (`pa_sink_input_info` mixer, `find_icon`) |
| `LinuxDevicePlatforms.cs` | `LinuxPowerPlatform` | `power.rs` | `LinuxPowerPlatform` (`/sys/class/power_supply` + UPower/login1 `zbus`) |
| `LinuxDevicePlatforms.cs` | `LinuxBluetoothPlatform` | `bluetooth.rs` | `LinuxBluetoothPlatform` (BlueZ `ObjectManager` + `DeviceGlyphs`) |
| `LinuxNotificationsPlatform.cs` | `LinuxNotificationsPlatform` | `notifications.rs` | `LinuxNotificationsPlatform` (`BecomeMonitor` + `Unity.LauncherEntry` + legacy test parsers) |
| `LinuxSensorPlatform.cs` | `LinuxSensorPlatform` | `sensors.rs` | `LinuxSensorPlatform` (PulseAudio mic + `inotify`/`/proc/*/fd` camera) |
| `LinuxScreenPlatform.cs` | `LinuxScreenPlatform` | `screen.rs` | `LinuxScreenPlatform` (wlroots `screencopy` -> `grim` -> Portal -> `spectacle`/`gnome-screenshot` -> `x11rb` `get_image`, `tesseract`) |
| `LinuxScreenGrabber.cs` | `LinuxScreenGrabber` | `screen_grabber.rs` | `LinuxScreenGrabber` (wlroots `screencopy` / `x11rb` `get_image` + `xfixes` cursor) |
| `LinuxClickAwayPlatform.cs` | `LinuxClickAwayPlatform` | `click_away.rs` | `LinuxClickAwayPlatform` (`x11rb::xinput` `XI_RawButtonPress`) |
| `LinuxClipboardPlatform.cs` | `LinuxClipboardPlatform` | `clipboard.rs` | `LinuxClipboardPlatform` (`zwlr_data_control_v1` / `ext_data_control_v1` + `x11rb::xfixes`) |
| `LinuxCapsLockPlatform.cs` | `LinuxCapsLockPlatform` | `caps_lock.rs` | `LinuxCapsLockPlatform` (`x11rb::xkb` indicator state) |
| `LinuxHotKeyPlatform.cs` | `LinuxHotKeyPlatform` | `hot_key.rs` | `LinuxHotKeyPlatform` (`x11rb` `grab_key` `Ctrl+H` × 4 lock masks) |
| `LinuxConnectivityPlatform.cs` | `LinuxConnectivityPlatform` | `connectivity.rs` | `LinuxConnectivityPlatform` (NetworkManager `zbus` + `/proc/net/route` + `/sys/class/net` + `nmcli`) |
| `LinuxRemovableDrivesPlatform.cs` | `LinuxRemovableDrivesPlatform` | `drives.rs` | `LinuxRemovableDrivesPlatform` (`inotify` + `/proc/self/mounts` + `statvfs` + `gio`/`udisksctl`) |
| `LinuxAutostartPlatform.cs` | `LinuxAutostartPlatform` | `autostart.rs` | `LinuxAutostartPlatform` (`~/.config/autostart/holm.desktop`) |
| `LinuxShellPlatform.cs` | `LinuxShellPlatform` | `shell.rs` | `LinuxShellPlatform` (`user-dirs.dirs`, `xdg-open`, `gtk-launch`, `FileManager1`) |
| `LinuxSoundPlatform.cs` | `LinuxSoundPlatform` | `sound.rs` | `LinuxSoundPlatform` (freedesktop `.oga`, `tone()` WAV, `0700`/`0600` temp file, `paplay`/`pw-play`/`aplay`) |
| `LinuxForegroundPlatform.cs` | `LinuxForegroundPlatform` | `foreground.rs` | `LinuxForegroundPlatform` (`zwlr_foreign_toplevel_v1` + `x11rb` `_NET_ACTIVE_WINDOW`) |
| `LinuxDictationPlatform.cs` | `LinuxDictationPlatform` | `dictation.rs` | `LinuxDictationPlatform` (`handy` / `Handy*.AppImage` discovery & `--start-hidden`) |

Plus shared helper module `src/x11.rs` (pure-Rust `x11rb::rust_connection::RustConnection` helpers: atom interning, client-message EWMH sender, keysym lookup, `get_property_u32`, `DisplayEnv` detection).

---

### 4.3 Dual Native Wayland + X11/XWayland Blueprint

#### Session Detection (`src/x11.rs` / `src/window.rs`)
```rust
pub fn is_wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var("XDG_SESSION_TYPE")
            .is_ok_and(|v| v.eq_ignore_ascii_case("wayland"))
}
```
Window methods accept `WindowHandle` (carrying `raw-window-handle 0.6` `RawWindowHandle` plus optional Wayland `wl_surface` / `zwlr_layer_surface_v1` / `wl_compositor` proxy IDs or `wayland_client::Connection` handle from `holm-ui`):
- `RawWindowHandle::Wayland(_)` -> Wayland branch.
- `RawWindowHandle::Xlib(_)` | `RawWindowHandle::Xcb(_)` -> X11 branch.

#### Wayland Path (`wayland-client 0.31`, `wayland-protocols 0.32`, `wayland-protocols-wlr 0.3`)
1. **`LinuxNotchWindowPlatform` (`window.rs`)**:
   - `holm-ui` owns the `wayland_client::Connection`, `wl_compositor`, `wl_surface`, and `ZwlrLayerSurfaceV1` (created via `zwlr_layer_shell_v1::get_layer_surface(&surface, output, Layer::Overlay, "holm")`, `set_anchor(Anchor::TOP)`, `set_exclusive_zone(0)`, `set_keyboard_interactivity(KeyboardInteractivity::None)`).
   - `make_overlay(window)`: If `ZwlrLayerSurfaceV1` handle is attached, ensures `set_layer(Layer::Overlay)` + `set_anchor(Anchor::TOP)` + `set_exclusive_zone(0)` + `wl_surface::commit()`. (If running under XWayland, delegates to X11 path.)
   - `set_hit_regions(window, rects: &[HitRect])`:
     - Calls `wl_compositor.create_region(&qh, ())`.
     - For each `HitRect { x, y, width, height }` with `width > 0 && height > 0`, calls `region.add(x, y, width, height)`.
     - Calls `wl_surface.set_input_region(Some(&region))`, `region.destroy()`, `wl_surface.commit()`, `conn.flush()`.
     - Note: empty `rects` passes an empty `wl_region` (full click-through) rather than `None` (which means full-surface input in Wayland!).
   - `set_keyboard(window, take: bool)`:
     - Calls `layer_surface.set_keyboard_interactivity(if take { KeyboardInteractivity::OnDemand } else { KeyboardInteractivity::None })`, then `wl_surface.commit()` + `conn.flush()`.
   - `keep_on_top`: No-op on Wayland (`Layer::Overlay` stays above normal/fullscreen windows per wlroots spec).
   - `trim_memory`: `#[cfg(target_env = "gnu")] unsafe { libc::malloc_trim(0); }`.

2. **Wayland Screen Capture (`screen.rs`, `screen_grabber.rs`)**:
   - **Order in `CaptureAsync`**:
     1. Native `zwlr_screencopy_manager_v1` (`capture_output_region(overlay_cursor=0, &wl_output, x, y, w, h)` into `memfd` `wl_shm_pool` with `wl_shm::Format::{Argb8888, Xrgb8888}` — handles `flags & Flags::YInvert` row-flip!).
     2. `grim -g "{x},{y} {w}x{h}" -t png -` (3s timeout, kills child on timeout).
     3. `org.freedesktop.portal.Screenshot` via `zbus` (4s timeout; matches `/org/freedesktop/portal/desktop/request/{sender_clean}/{token}`; reads `uri`, deletes file).
     4. `spectacle -b -n -f -o <tmp.png>` (4s timeout).
     5. `gnome-screenshot -f <tmp.png>` (4s timeout).
     6. X11 `x11rb` `get_image` fallback.
   - **PNG Decoding (`decode_image`)**: Uses `png 0.18` (zero Skia dependency!) converting RGB/RGBA/Gray/GrayAlpha/Indexed to 32-bit **BGRA** (`[b, g, r, 0xFF]`). Preserves exact `allow_scaled_whole` crop heuristic from `LinuxScreenPlatform.cs:213-226`:
     - Exact `(w, h)` match -> no crop.
     - Else if `x >= 0 && y >= 0 && dec_w >= x + w && dec_h >= y + h && (x > 0 || y > 0 || !allow_scaled_whole || ((dec_w as f64 / dec_h as f64) - (w as f64 / h as f64)).abs() > 0.05)` -> crop `(x, y, w, h)`.
     - Else if `!allow_scaled_whole` -> `None`.

#### X11 / XWayland Path (`x11rb 0.13.2`, features: `["shape", "xfixes", "randr", "xkb", "xinput"]`)
1. **`LinuxNotchWindowPlatform` (`window.rs`)**:
   - Opens dedicated `RustConnection::connect(None)` (held in `Mutex<X11WindowState>`).
   - `make_overlay(win)`: Sends two `ClientMessageEvent::new(32, win, _NET_WM_STATE, [1, a1, a2, 1, 0])` to `screen.root` with `EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT`:
     - Pair 1: `_NET_WM_STATE_ABOVE`, `_NET_WM_STATE_STICKY`
     - Pair 2: `_NET_WM_STATE_SKIP_TASKBAR`, `_NET_WM_STATE_SKIP_PAGER`
     - Plus sets `_NET_WM_WINDOW_TYPE` = `[_NET_WM_WINDOW_TYPE_DOCK]` (`change_property32`) if not already set by `holm-ui`, then `conn.flush()`.
   - `set_hit_regions(win, rects)`: Converts to `x11rb::protocol::xproto::Rectangle` (`x as i16, y as i16, width.max(0) as u16, height.max(0) as u16`), calls `x11rb::protocol::shape::rectangles(&conn, SO::SET, SK::INPUT, ClipOrdering::UNSORTED, win, 0, 0, &xrects)` + `flush()`.
   - `set_keyboard(win, take)`:
     - `take == true`: `get_input_focus` -> store `focus_before`; send `_NET_ACTIVE_WINDOW` `[2, 0, 0, 0, 0]` to root; `set_input_focus(InputFocus::PARENT, win, CURRENT_TIME)`.
     - `take == false`: if `focus_before` != 0/`win` and `get_input_focus().focus` == `win` or `query_tree(now).parent == win`, call `set_input_focus(InputFocus::PARENT, focus_before, CURRENT_TIME)` and clear `focus_before`.

2. **`LinuxScreenGrabber` (`screen_grabber.rs`)**:
   - Dedicated `RustConnection` (`open(x, y, area_w, area_h, w, h)`), precomputes `column_start[0..=w]` and `row_start[0..=h]` via `i * over / count`.
   - Calls `xfixes::query_version(&conn, 5, 0)` on init to enable `xfixes::get_cursor_image`.
   - Each `grab()`: `get_geometry(root)` -> clamp `[x0..x1, y0..y1]` -> `get_image(ImageFormat::Z_PIXMAP, root, x0 as i16, y0 as i16, rw as u16, rh as u16, u32::MAX)`. Checks `depth == 24 || depth == 32` and `setup.image_byte_order == ImageOrder::LSB_FIRST`. Box-averages `[cx0..cx1, cy0..cy1]` into `BGRA` (`alpha = 0xFF`).
   - `draw_pointer`: `xfixes::get_cursor_image(&conn)` returns premultiplied ARGB `u32` pixels (`cursor_image`). Scales via `size = if scale < 1.0 { (32.0 * scale).max(12.0) / 32.0 } else { 1.0 }`, alpha-composites over `pixels`.

3. **X11 Input/Monitor Threads (`click_away.rs`, `clipboard.rs`, `caps_lock.rs`, `hot_key.rs`, `foreground.rs`)**:
   - **`click_away.rs`**: `xinput::xi_query_version(2, 0)`, `xinput::xi_select_events(root, &[EventMask { deviceid: 1 /* ALL_MASTER */, mask: vec![XIEventMask::RAW_BUTTON_PRESS] }])`; event loop matches `Event::XinputRawButtonPress(_)`.
   - **`clipboard.rs`**: Wayland (`zwlr_data_control_manager_v1` / `ext_data_control_manager_v1` `DataDevice::Selection` event) when available; else X11 `xfixes::query_version(5, 0)` + `xfixes::select_selection_input(root, root, ATOM_CLIPBOARD, SelectionEventMask::SET_SELECTION_OWNER)` matching `Event::XfixesSelectionNotify(_)`.
   - **`caps_lock.rs`**: `xkb::use_extension(1, 0)` -> `xkb::select_events(ID::USE_CORE_KBD as u16, EventType::INDICATOR_STATE_NOTIFY, ...)` -> `xkb::get_indicator_state(ID::USE_CORE_KBD as u16)` (`(state & 1) != 0`), deduplicated via `_last` bool.
   - **`hot_key.rs`**: `get_keyboard_mapping(setup.min_keycode, count)` to locate `XK_h (0x0068)` keycode; `grab_key` for `ModMask::CONTROL | lock` over `lock ∈ [0, LOCK, M2, LOCK | M2]` (`GrabMode::ASYNC`, `owner_events = false`); `ungrab_key` on `stop()`. Listens for `Event::KeyPress(_)`.
   - **`foreground.rs`**: Checks `zwlr_foreign_toplevel_manager_v1` on Wayland if bound; else `x11rb` `get_property` for `_NET_ACTIVE_WINDOW` (cardinal/window), `_NET_WM_STATE` (`FULLSCREEN`, `MAXIMIZED_VERT`, `MAXIMIZED_HORZ`), `get_geometry` + `translate_coordinates(win, root, 0, 0)`, `_NET_WM_PID` -> `/proc/{pid}/comm`.

---

### 4.4 Pure-Rust D-Bus (`zbus 5`) Blueprint

Use `zbus = { version = "5", default-features = false, features = ["tokio"] }` with a shared `Bus` (`src/bus.rs`):
- `Bus::session()` and `Bus::system()` hold `tokio::sync::Mutex<Option<zbus::Connection>>` and reconnect lazily if `connection.monitor_stream()` / RPC returns a disconnect error.
- Expose thin typed helpers: `get_all_props(service, path, iface)`, `get_prop(service, path, iface, prop)`, `set_prop(service, path, iface, prop, value)`, `call(service, path, iface, method, body)`.
- **MPRIS2 (`media.rs`)**:
  - Watch `org.freedesktop.DBus.NameOwnerChanged` (filter in Rust for `arg0 == "org.mpris.MediaPlayer2"` or `arg0.starts_with("org.mpris.MediaPlayer2.")`), `PropertiesChanged` on `/org/mpris/MediaPlayer2` (`arg0 == "org.mpris.MediaPlayer2.Player"`), and `Seeked` on `org.mpris.MediaPlayer2.Player`.
  - List services via `org.freedesktop.DBus.ListNames`, filter `org.mpris.MediaPlayer2.*`, sort lexically, rank `(Playing?4 : has_track?2 : 1) + (chosen?1 : 0)`.
  - Coerce `zvariant::Value` numbers (`I64/U64/I32/U32/F64/U8/I16/U16 -> f64`), artist `Array<Str>|Str`, `mpris:trackid` (`ObjectPath|Str`), `Identity` cache (cap 32), `fallback_name`.
  - `load_cover`: `data:...;base64,...` (`MAX_COVER_BYTES = 8 MiB`, `MAX_BASE64_CHARS = ((MAX_COVER_BYTES + 2) / 3) * 4`), `file://` (`file_checks::read_bounded_file_async`), `https://` (`url::Url` with empty `username()`/`password()`, `reqwest::redirect::Policy::none()`, SSRF public-IP check matching `SecurityGuards::IsSafePublicHttpsUri`, 6s timeout, streaming chunk loop aborting at `> 8 MiB`), plus 3s cooldown (`Instant`) per URL.
- **BlueZ (`bluetooth.rs`)**:
  - `org.bluez` `/` `org.freedesktop.DBus.ObjectManager.GetManagedObjects` -> `HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>`.
  - `scan_batteries`: pairs `org.bluez.Device1` + `org.bluez.Battery1`, extracts `Percentage`, `Address`, `Alias`/`Name`, `Connected`, maps `Icon` -> `DeviceGlyphs`.
  - `radio` / `set_radio`: lexicographically first `org.bluez.Adapter1` `Powered` property.
  - `paired` / `set_connected`: `Device1` (`Paired == true`, optional `Battery1` else `-1`, `CanConnect = true`), `Device1.{Connect,Disconnect}`.
- **UPower / login1 (`power.rs`)**:
  - System bus signal matches: `PropertiesChanged` under `path_namespace = "/org/freedesktop/UPower"` -> `Changed`; `PrepareForSleep(bool)` on `/org/freedesktop/login1` `org.freedesktop.login1.Manager` -> `Sleeping(bool)`.
- **NetworkManager (`connectivity.rs`)**:
  - System bus `org.freedesktop.NetworkManager` `/org/freedesktop/NetworkManager` property `Connectivity` (`u32 == 4`) + `PropertiesChanged` (`arg0 = "org.freedesktop.NetworkManager"`). Fallback without NM: scan `/sys/class/net/*/operstate == "up"` (excluding `lo`) on demand/inotify.
- **Notifications (`notifications.rs`)**:
  - **Separate dedicated `zbus::Connection::session()`** calls `org.freedesktop.DBus.Monitoring.BecomeMonitor(&["type='method_call',interface='org.freedesktop.Notifications',member='Notify'"], 0u32)` and reads `zbus::MessageStream`. Never reuse this connection for normal RPCs (D-Bus spec forbids sending non-monitoring calls after `BecomeMonitor`).
  - Parses body signature `susssasa{sv}i`, extracts `hints["desktop-entry"]`.
  - Shared `Bus::session()` watches `com.canonical.Unity.LauncherEntry.Update` (`sa{sv}` -> strip `"application://"` & `".desktop"`, clamp `count` `0..9999`, `visible.unwrap_or(count > 0)`).
  - Strips HTML tags (`<[^>]{1,200}>`) + decodes HTML entities (`&amp;`, `&lt;`, `&gt;`, `&quot;`, `&#39;`, numeric `&#...;`/`&#x...;`), moves messenger web-host line (`len <= 60`, matching `holm_core::notify::Messengers`) to last line, deduplicates `(app_id, lines)`, caps `KEEP = 60` toasts and `MAX_LOGOS = 64` logos (`MAX_LOGO_BYTES = 2 MiB`, `MAX_DESKTOP_FILE_BYTES = 256 KiB`), validates `is_safe_desktop_entry`.
- **Shell & Portal (`shell.rs`, `screen.rs`)**:
  - `org.freedesktop.FileManager1.ShowItems(&[file_uri], "")` -> fallback `xdg-open <parent>`.
  - `org.freedesktop.portal.Screenshot.Screenshot("", {"handle_token": token, "interactive": false})` listening on `org.freedesktop.portal.Request.Response` (`u, a{sv}`).

---

### 4.5 `libloading` (`libpulse.so.0`) FFI Blueprint (`src/pulse/`)

Load `"libpulse.so.0"` once via `std::sync::OnceLock<Option<PulseLib>>`. Zero `libpulse-dev` needed.

#### `src/pulse/abi.rs` — Verified 64-bit LP64 C ABI Structs & Offsets
```rust
pub const PA_CONTEXT_READY: i32 = 4;
pub const PA_CONTEXT_FAILED: i32 = 5;
pub const PA_CONTEXT_TERMINATED: i32 = 6;
pub const PA_CONTEXT_NOFAIL: i32 = 2;
pub const PA_SUBSCRIPTION_MASK_SINK: u32 = 0x0001;
pub const PA_SUBSCRIPTION_MASK_SOURCE: u32 = 0x0002;
pub const PA_SUBSCRIPTION_MASK_SINK_INPUT: u32 = 0x0004;
pub const PA_SUBSCRIPTION_MASK_SOURCE_OUTPUT: u32 = 0x0008;
pub const PA_SUBSCRIPTION_MASK_SERVER: u32 = 0x0080;
pub const PA_SUBSCRIPTION_EVENT_FACILITY_MASK: i32 = 0x000F;
pub const PA_SUBSCRIPTION_EVENT_SINK: i32 = 0;
pub const PA_SUBSCRIPTION_EVENT_SERVER: i32 = 7;
pub const PA_VOLUME_NORM: u32 = 0x10000;
pub const PA_SAMPLE_FLOAT32LE: i32 = 5;
pub const PA_STREAM_ADJUST_LATENCY: u32 = 0x2000;
pub const PA_OPERATION_RUNNING: i32 = 0;
pub const PA_INVALID_INDEX: u32 = u32::MAX;

#[repr(C)] #[derive(Copy, Clone)]
pub struct PaSampleSpec { pub format: i32, pub rate: u32, pub channels: u8 } // 12 bytes

#[repr(C)] #[derive(Copy, Clone)]
pub struct PaChannelMap { pub channels: u8, pub map: [i32; 32] } // 132 bytes

#[repr(C)] #[derive(Copy, Clone)]
pub struct PaCVolume { pub channels: u8, pub values: [u32; 32] } // 132 bytes

#[repr(C)] #[derive(Copy, Clone)]
pub struct PaBufferAttr {
    pub maxlength: u32, pub tlength: u32, pub prebuf: u32, pub minreq: u32, pub fragsize: u32,
}

#[repr(C)]
pub struct PaServerInfo {
    pub user_name: *const c_char,           // +0
    pub host_name: *const c_char,           // +8
    pub server_version: *const c_char,      // +16
    pub server_name: *const c_char,         // +24
    pub sample_spec: PaSampleSpec,          // +32 (12B + 4B pad)
    pub default_sink_name: *const c_char,   // +48 (matches C# ServerDefaultSinkName = 48)
    pub default_source_name: *const c_char, // +56 (matches C# ServerDefaultSource = 56)
}

#[repr(C)]
pub struct PaSinkPortInfo { pub name: *const c_char /* +0 (matches PortName = 0) */ }

#[repr(C)]
pub struct PaSinkInfo {
    pub name: *const c_char,                     // +0   (SinkName = 0)
    pub index: u32,                              // +8
    pub description: *const c_char,              // +16  (SinkDescription = 16)
    pub sample_spec: PaSampleSpec,               // +24
    pub channel_map: PaChannelMap,               // +36
    pub owner_module: u32,                       // +168
    pub volume: PaCVolume,                       // +172 (SinkVolumeChannels = 172, SinkVolumeValues = 176)
    pub mute: i32,                               // +304 (SinkMute = 304)
    pub monitor_source: u32,                     // +308
    pub monitor_source_name: *const c_char,      // +312
    pub latency: u64,                            // +320
    pub driver: *const c_char,                   // +328
    pub flags: i32,                              // +336 (+4B pad)
    pub proplist: *const c_void,                 // +344 (SinkProplist = 344)
    pub configured_latency: u64,                 // +352
    pub base_volume: u32,                        // +360
    pub state: i32,                              // +364
    pub n_volume_steps: u32,                     // +368
    pub card: u32,                               // +372
    pub n_ports: u32,                            // +376 (+4B pad)
    pub ports: *const *const PaSinkPortInfo,     // +384
    pub active_port: *const PaSinkPortInfo,      // +392 (SinkActivePort = 392)
}

#[repr(C)]
pub struct PaSourceInfo {
    pub name: *const c_char,                     // +0   (SourceName = 0)
    pub index: u32,                              // +8   (SourceIndex = 8)
    pub description: *const c_char,              // +16
    pub sample_spec: PaSampleSpec,               // +24
    pub channel_map: PaChannelMap,               // +36
    pub owner_module: u32,                       // +168
    pub volume: PaCVolume,                       // +172
    pub mute: i32,                               // +304 (SourceMute = 304)
    pub monitor_of_sink: u32,                    // +308 (SourceMonitorOf = 308)
}

#[repr(C)]
pub struct PaSinkInputInfo {
    pub index: u32,                              // +0   (InputIndex = 0)
    pub name: *const c_char,                     // +8
    pub owner_module: u32,                       // +16
    pub client: u32,                             // +20
    pub sink: u32,                               // +24
    pub sample_spec: PaSampleSpec,               // +28
    pub channel_map: PaChannelMap,               // +40
    pub volume: PaCVolume,                       // +172 (InputVolumeChannels = 172, InputVolumeValues = 176)
    pub buffer_usec: u64,                        // +304
    pub sink_usec: u64,                          // +312
    pub resample_method: *const c_char,          // +320
    pub driver: *const c_char,                   // +328
    pub mute: i32,                               // +336 (InputMute = 336)
    pub proplist: *const c_void,                 // +344 (InputProplist = 344)
    pub corked: i32,                             // +352 (InputCorked = 352)
}

#[repr(C)]
pub struct PaSourceOutputInfo {
    pub index: u32,                              // +0
    pub name: *const c_char,                     // +8
    pub owner_module: u32,                       // +16
    pub client: u32,                             // +20
    pub source: u32,                             // +24  (OutputSource = 24)
    pub sample_spec: PaSampleSpec,               // +28
    pub channel_map: PaChannelMap,               // +40  (132B -> 172, +4B pad -> 176)
    pub buffer_usec: u64,                        // +176
    pub source_usec: u64,                        // +184
    pub resample_method: *const c_char,          // +192
    pub driver: *const c_char,                   // +200
    pub proplist: *const c_void,                 // +208 (OutputProplist = 208)
    pub corked: i32,                             // +216 (OutputCorked = 216)
}
```

#### Exact Symbol List Loaded via `libloading`
`pa_threaded_mainloop_{new, start, stop, free, lock, unlock, wait, signal, in_thread, get_api}`, `pa_context_{new, unref, connect, disconnect, get_state, set_state_callback, set_subscribe_callback, subscribe, get_server_info, get_sink_info_by_name, get_sink_info_list, set_default_sink, set_sink_volume_by_name, set_sink_mute_by_name, get_sink_input_info_list, set_sink_input_volume, set_sink_input_mute, get_source_info_list, get_source_output_info_list, set_source_mute_by_name}`, `pa_stream_{new, unref, connect_record, disconnect, set_read_callback, peek, drop}`, `pa_operation_{unref, get_state}`, `pa_proplist_gets`.

#### Operational Guarantees
- **Lifetime**: Keep `Arc<PulseState>` pinned via `Arc::into_raw` userdata; disarm all callbacks (`set_state_callback(ctx, None, null)`, `set_subscribe_callback(ctx, None, null)`, `set_read_callback(stream, None, null)`) under `pa_threaded_mainloop_lock` *before* `disconnect`/`unref`/`unlock`/`stop`/`free`.
- **Meter (`audio.rs`)**: `@DEFAULT_MONITOR@` 8000 Hz `PA_SAMPLE_FLOAT32LE` 1 ch, `fragsize = 80 * 4`, `PA_STREAM_ADJUST_LATENCY`. In `on_read`, loop `pa_stream_peek` until `bytes == 0`; if `data.is_null()` (hole), still call `pa_stream_drop`; otherwise accumulate `sample * sample` and every 80 samples push `(chunk_sum / 80.0).sqrt() as f32 * 4.0` into `holm_core::LevelEnvelope`.
- **Reconnect (`audio.rs`)**: On `PA_CONTEXT_FAILED` / `PA_CONTEXT_TERMINATED`, increment `failures`; up to `MaxFailures = 6`, spawn timer for `2000 * failures` ms to lock loop, unref failed context if unchanged, and reconnect.
- **App Mixer (`app_volume.rs`)**: Separate connection `"Holm mixer"`, `WaitForWrite` polling `pa_operation_get_state == 0 && pa_context_get_state == 4` via `pa_threaded_mainloop_wait`.

---

### 4.6 Linux Kernel / `/proc` / `/sys` / XDG Subsystems

1. **`file_checks.rs` (`statx`)**:
   - Use `rustix::fs::statx(CWD, path, AtFlags::SYMLINK_NOFOLLOW, StatxFlags::TYPE)` (handles `ENOSYS` internally or via `unsafe { libc::statx(...) }` fallback).
   - Reject `\0`, whitespace-only, symlinks (`FileType::Symlink`), non-regular files (`FileType::RegularFile` only), size `== 0` or `> max_bytes`.
   - `read_bounded_file` / `read_bounded_file_async` read in 16 KiB chunks with `max_bytes` re-check and timeout.
2. **`sensors.rs` (`/proc/*/fd` + `inotify`)**:
   - Dedicated camera thread using `rustix::fs::inotify::inotify_init(CreateFlags::CLOEXEC)` (or `inotify` crate) watching `/dev` (`IN_CREATE | IN_DELETE`) and existing `/dev/video*` (`IN_OPEN | IN_CLOSE_WRITE | IN_CLOSE_NO_WRITE`).
   - `rustix::event::poll` with 1000 ms timeout; on `IN_CREATE` of `video*`, add watch on `/dev/<name>`; coalesce bursts with 250 ms debounce before `read_cameras()`.
   - `read_cameras()` scans numeric `/proc/<pid>/fd/*` `read_link` targets starting with `/dev/video` (skipping own PID), reads `/proc/<pid>/comm`, normalizes via `key()` / `name_of()`, and publishes sorted (`camera` desc, `since` asc).
3. **`power.rs` (`/sys/class/power_supply`)**:
   - Iterates entries in configurable root (default `/sys/class/power_supply`), ignores `type == "Battery"` when `scope == "Device"`, clamps `capacity` `0..=100`, averages across system batteries (`round()` half-away-from-zero: `(sum as f64 / count as f64).round() as i32`), computes `on_ac = mains_seen ? mains_online : !discharging` for `Mains`/`USB`/`USB_C`/`USB_PD`/`Wireless`.
4. **`connectivity.rs` (`/proc/net/route` + `/sys/class/net`)**:
   - Reads `/proc/net/route` tab-separated fields where field `[1] == "00000000"`.
   - Checks `/sys/class/net/{dev}/wireless` dir; if absent, reads `/sys/class/net/{dev}/speed` (`mbps * 1_000_000`); if present, spawns `nmcli -t -f ACTIVE,SSID,SIGNAL,RATE device wifi list ifname {dev}`, splits lines on unescaped `:`, unescapes `\:` -> `:`, `bars = ((signal + 19) / 20).clamp(0, 5)`.
5. **`drives.rs` (`/proc/self/mounts` + `inotify` + `statvfs`)**:
   - Watches `/run/media/$USER` and `/media/$USER` via `inotify` (`CREATE | DELETE | ONLYDIR`).
   - On dir create, polls up to 20 × 250 ms checking `is_mount_point(path, "/proc/self/mounts")` (decoding `\040` -> `" "`) and `rustix::fs::statvfs(path)` (`total = f_blocks * f_frsize`, `free = f_bavail * f_frsize`).
   - `eject(id)`: runs `gio mount -e <id>` (20s timeout, kills child group on timeout); on failure looks up device in `/proc/self/mounts` and runs `udisksctl unmount -b <dev>` then `udisksctl power-off -b <dev>`.
6. **`autostart.rs`, `shell.rs`, `sound.rs`, `dictation.rs`**:
   - `autostart.rs`: `$XDG_CONFIG_HOME/autostart/holm.desktop` (default `~/.config`), `Exec` quotes each arg and escapes `\`, `"`, `` ` ``, `$`.
   - `shell.rs`: Parses `user-dirs.dirs` (`XDG_DOWNLOAD_DIR`, `XDG_PICTURES_DIR`, `$HOME` expansion, must start with `/`, strip trailing `/`), `ScreenshotsFolder()` checks `<pictures>/Screenshots` then `<pictures>`, `Open` (`xdg-open`), `OpenApp` (`gtk-launch`, 3s timeout), `OpenStorage` (`baobab`, `filelight`, `qdirstat`, fallback `$HOME`).
   - `sound.rs`: Plays freedesktop `.oga` (`alarm-clock-elapsed`, `complete`, `bell`) via `paplay`/`pw-play` (skipping `aplay` for `.oga`), fallback `tone(880.0, 0.12, 0.10, 3)` 22050 Hz 16-bit mono WAV written to `0700`/`0600` private temp dir (`SecurityGuards`), cleaned up on replacement/drop.
   - `dictation.rs`: `find_handy()` checks `$PATH` for `handy`, then `~/Applications` & `~/.local/bin` for `Handy*.AppImage` (reverse-sorted); `launch()` checks `/proc/*/comm` == `"handy"` before spawning `program --start-hidden`.

---

### 4.7 Complete Unit Test Inventory

#### A. Direct Ports from `Holm.Tests`
1. `Holm.Tests/Linux/LinuxPlatformTests.cs`:
   - `no_power_supplies_means_no_battery`
   - `desktop_with_only_mains_has_no_battery`
   - `laptop_on_battery`
   - `laptop_charging`
   - `plugged_in_and_full_is_on_mains_but_not_charging`
   - `without_mains_entry_battery_says_plugged_in`
   - `mouse_battery_is_not_computers` (`scope == "Device"` vs `"System"`)
   - `two_batteries_show_their_average` (`100` & `41` -> `71` half-away-from-zero)
   - `bluetooth_device_gets_icon_of_its_kind` (8 inline cases -> `DeviceGlyphs`)
   - `player_without_name_is_called_after_bus_name` (3 inline cases)
   - `lengths_are_read_whatever_number_type_player_sends` (`i64`, `u64`, `f64`, `u8`, `str` -> `None`)
   - `artists_are_joined_and_plain_string_taken_as_is`
   - `cover_is_read_from_file_or_data_url` (including space in filename -> percent-encoded `file://`)
   - `cover_that_cannot_be_read_is_no_cover` (5 invalid URLs)
   - `failed_cover_load_can_recover_after_short_cooldown` (deterministic clock injection)
   - `downloads_folder_comes_from_user_dirs` (4 cases)
   - `folder_is_drive_once_it_is_mount_point` (`\040` space unescape)
   - `drive_command_times_out_while_output_streams_are_open` (`sh -c "sleep 20"`, 1s timeout)
   - `decodes_and_crops_multi_monitor_portal_screenshot` (`png`-encoded 200×100 cropped at `(100,0,100,100)` -> BGRA byte order check `[0x33, 0x22, 0x11, 0xFF]`)
   - `keeps_full_resolution_when_single_screen_scale_differs` (200×100 for 100×50)
   - `returns_null_for_corrupt_screenshot_bytes`
2. `Holm.Tests/Linux/AppVolumeTests.cs`:
   - `streams_of_one_program_are_one_app_and_event_sounds_left_out`
   - `icons_come_from_hicolor_theme_at_fitting_size` (48×48 preferred over 256×256; rejects `../`, `""`, missing)
3. `Holm.Tests/Linux/AutostartTests.cs`:
   - `linux_entry_is_written_recognised_and_removed`
   - `linux_exec_line_quotes_and_escapes_each_argument`
4. `Holm.Tests/Linux/LinuxSoundTests.cs`:
   - `fallback_beeps_are_playable_wav` (`RIFF`, `WAVE`, `len-8`, `len-44`, `22050`, non-zero PCM payload)
5. `Holm.Tests/LinuxNotificationsTests.cs`:
   - `notify_call_gives_app_text_and_desktop_entry` (multiline body, embedded quotes, `desktop-entry` variant)
   - `call_is_complete_at_its_timeout_not_before`
6. `Holm.Tests/SecurityRemediationTests.cs` (lines 483–514):
   - `is_safe_desktop_entry_blocks_path_traversal` (10 cases)
   - `load_cover_rejects_unsafe_remote_urls` (`http://`, `127.0.0.1`, `169.254.169.254`, `user:pass@`)
   - `load_cover_rejects_oversized_data_uri` (12 MiB base64)

#### B. Additional Rust Pure-Logic / Protocol / ABI / Guard Tests
7. **PulseAudio C ABI Layout Tests (`pulse/abi.rs`)**:
   - `core::mem::offset_of!` assertions for every offset in `PaServerInfo` (`48`, `56`), `PaSinkInfo` (`0`, `16`, `172`, `176`, `304`, `344`, `392`), `PaSinkPortInfo` (`0`), `PaSourceInfo` (`0`, `8`, `304`, `308`), `PaSinkInputInfo` (`0`, `172`, `176`, `336`, `344`, `352`), `PaSourceOutputInfo` (`24`, `208`, `216`).
8. **`statx` & `LinuxFileChecks` Security Tests (`file_checks.rs`)**:
   - Rejects symlink to regular file (`AT_SYMLINK_NOFOLLOW`), directory, `/dev/null` / `/dev/zero`, FIFO (`mkfifo`), empty file, file exceeding `max_bytes`, and path containing `\0`; accepts valid regular file within `max_bytes`.
9. **Sensor Normalization & Audio Helpers (`sensors.rs`, `audio.rs`, `connectivity.rs`)**:
   - `sensors::key` & `sensors::name_of` matrix (`google-chrome`, `firefox-esr`, `ZoomWebviewHost`, `teams-for-linux`, `obs` -> `"OBS Studio"`, `pavucontrol` exclusion).
   - `audio::glyph_of` matrix (`headphone`, `headset`, `tv`, `hdmi`, `displayport`, default `speakers`).
   - `connectivity` `nmcli` escaped-colon parser (`yes:My\:Home\:5G:72:540 Mbit/s` -> SSID `"My:Home:5G"`, 4 bars, `540_000_000` bps) and `/proc/net/route` fixture parser.
10. **MPRIS Ranking, Seek Guard & Notification Processing (`media.rs`, `notifications.rs`)**:
    - MPRIS player ranking tie-breaker (playing > paused-with-track > empty; chosen `+1` tie-break; `Stopped && no track` skipped).
    - `seek` skips non-`/` `track_id`.
    - `notifications`: HTML markup stripping (`<b>`, `<a href="...">`), browser web-host last-line reordering (`web.whatsapp.com`), duplicate toast replacement, `KEEP = 60` & `MAX_LOGOS = 64` eviction bounds, `Unity.LauncherEntry` URI stripping & `0..9999` clamping.
11. **Grabber & X11/Wayland Pure-Math Tests (`screen_grabber.rs`, `window.rs`)**:
    - `Bounds(count, over)` monotonic partition & box-averaging 2×2 downscale + premultiplied cursor alpha composite arithmetic.
    - `HitRect` clamping (`width.max(0)`, `height.max(0)`) and Wayland session detection (`WAYLAND_DISPLAY` / `XDG_SESSION_TYPE`).

---

## 5. Verification Method

When implementing `crates/holm-platform-linux` in Phase B:
1. **Compile & Test (including ABI offset checks & non-desktop unit tests)**:
   ```bash
   cargo test -p holm-platform-linux
   ```
2. **Clippy & Workspace Check**:
   ```bash
   cargo clippy -p holm-platform-linux --all-targets -- -D warnings
   ```
3. **Headerless / Dependency Audit**:
   - Confirm `Cargo.lock` contains NO `wayland-sys` `client_system` linkage, NO `x11`/`xcb` C `-sys` crates, NO `libpulse-sys`/`libpulse-binding`, NO `dbus-sys`, NO `once_cell` direct deps, and NO `openssl`/`ring`.
4. **Invalidation Conditions**:
   - If M3.1 (`explorer_m3_1`) changes trait names, async vs sync signatures, or `WindowHandle` fields in `crates/holm-platform`, update the trait `impl` wrappers in §4.2–4.3 accordingly while keeping all protocol/OS logic intact.
