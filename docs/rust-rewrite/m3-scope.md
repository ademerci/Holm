# Scope: M3 — `holm-platform`, `holm-platform-linux`, and `holm-platform-windows` (Dual-OS Platform Layer)

## Architecture
- **Three-crate layered boundary**:
  - `holm-platform`: Pure cross-platform OS abstraction crate. Contains all 23 domain traits, `PlatformServices` container, `UiDispatcher`, `ScreenGrabber`, DTOs, capability flags (`supported`, `is_supported`, `can_change`, `can_read_text`, `reports_listening`, `retains_toasts_across_restarts`), `No*` fallback implementations, pure-logic helpers (`ClipboardFormats::judge`, `MediaKeysMath::step`, `AppCommand::current`), `raw-window-handle 0.6` / `WindowHandle` surface abstractions (Wayland `zwlr_layer_shell_v1` + `wl_surface`, X11 `Window`, Win32 `HWND`), and `UnixIdentityPlatform` (`secret.key` `0700`/`0600` non-symlink, `[0x01][12B nonce][16B tag][ciphertext]` AES-256-GCM with `entropy` AAD, `/etc/passwd` GECOS name).
  - `holm-platform-linux`: Linux backend implementing `PlatformServices` via pure-Rust protocols and runtime `libloading`:
    - Native Wayland (`wayland-client` + `wayland-protocols` + `wayland-protocols-wlr`: `zwlr_layer_shell_v1`, `wl_surface::set_input_region`, `KeyboardInteractivity::{None, OnDemand}`, `zwlr_screencopy_manager_v1` / Portal fallback)
    - X11/XWayland (`x11rb` pure Rust: `_NET_WM_WINDOW_TYPE_DOCK`, `_NET_WM_STATE_*`, `shape::rectangles`, `xfixes`, `randr`, `xkb`, `xinput` `XI_RawButtonPress`, `XGrabKey` Ctrl+H, `XGetImage`)
    - D-Bus (`zbus` pure Rust): MPRIS2, BlueZ, UPower/login1, NetworkManager, `org.freedesktop.DBus.Monitoring.BecomeMonitor` + `com.canonical.Unity.LauncherEntry`, `org.freedesktop.FileManager1.ShowItems`, `org.freedesktop.portal.Screenshot`
    - Audio (`libloading` `libpulse.so.0`): volume, `@DEFAULT_MONITOR@` 8000 Hz meter -> `LevelEnvelope`, per-app mixer, mic activity (`SourceOutput`)
    - Sensors/FS/XDG: `/proc/*/fd` + `inotify` camera monitor, `statx(AT_SYMLINK_NOFOLLOW)` regular-file guard (`LinuxFileChecks`), `/sys/class/power_supply`, XDG autostart/shell/drives/sound/dictation (`Handy`), plus comprehensive unit tests (`Holm.Tests/Linux/*.cs` parity + protocol/parser/envelope tests).
  - `holm-platform-windows`: Windows backend implementing `PlatformServices` under `#[cfg(target_os = "windows")]` using `windows` / `windows-sys` (DPAPI `CryptProtectData`/`CryptUnprotectData` with `"WinNotch friends key"` and `"Holm account"`, Win32 overlay/hit-regions/`WDA_EXCLUDEFROMCAPTURE`/`timeBeginPeriod(1)`/`EmptyWorkingSet`/`EcoQoS`, CoreAudio/WASAPI/AppVolumes/PolicyConfig, GSMTC, `SetupDi`/`IKsControl` BT, `ConsentStore`/MF camera, `wpndatabase.db-shm` 48B + `winsqlite3`, `WH_KEYBOARD_LL`, `RegisterHotKey`, GDI `BitBlt`, WinRT OCR & Geolocator, `HandyBridge`, `WM_DEVICECHANGE`, `INetworkListManager`, `PlaySoundW`, Store check), PLUS cross-OS pure-logic parsers, validators, and unit tests that run on Linux too.
- **Dependency Hygiene Policy**: Zero deprecated/unmaintained/out-of-date crates; zero Linux `-dev` C headers (`libwayland-dev`, `libx11-dev`, `libpulse-dev`, `libdbus-1-dev`, etc.).

## Feature Inventory
Every M3 feature from `PROJECT.md` (Items 16–18) assigned to a sub-milestone:

| # | Feature | Description | Milestone | Source |
|---|---------|-------------|-----------|--------|
| 16a | `holm-platform` 23 Domain Traits & DTOs | All 23 service traits, `PlatformServices`, `UiDispatcher`, `ScreenGrabber`, DTOs, capability flags | M3.1 | PROJECT.md #16, Survey 2 |
| 16b | `holm-platform` `No*` Fallbacks & Pure Helpers | 22 `No*` implementations + `ClipboardFormats::judge`, `MediaKeysMath::step`, `AppCommand::current` | M3.1 | PROJECT.md #16, Survey 2 |
| 16c | `holm-platform` `WindowHandle` & `UnixIdentityPlatform` | `raw-window-handle` Wayland/X11/Win32 handle abstractions + `secret.key` AES-256-GCM `[0x01][12B][16B][ct]` + `/etc/passwd` GECOS | M3.1 | PROJECT.md #16, Survey 1 & 2 |
| 17a | `holm-platform-linux` Wayland & X11 Surfaces/Input | `zwlr_layer_shell_v1` + `x11rb` dock/shape/xfixes/randr/xkb/xinput/`XGrabKey`/screen grabbers | M3.2 | PROJECT.md #17, Survey 2 |
| 17b | `holm-platform-linux` D-Bus (`zbus`) Services | MPRIS2, BlueZ, UPower/login1, NM, `BecomeMonitor` + `Unity.LauncherEntry`, `FileManager1`, Portal | M3.2 | PROJECT.md #17, Survey 2 |
| 17c | `holm-platform-linux` PulseAudio (`libloading`) & System/XDG | `libpulse.so.0` volume/8kHz meter/app mixer/mic, `/proc`+`inotify` camera, `statx`, `/sys`, XDG autostart/shell/drives/sound/dictation + unit tests | M3.2 | PROJECT.md #17, Survey 2 |
| 18a | `holm-platform-windows` Win32/DPAPI/Window/Audio/BT/Sensors | `#[cfg(target_os = "windows")]` DPAPI, overlay/EcoQoS/EmptyWorkingSet, CoreAudio/WASAPI/PolicyConfig, GSMTC, SetupDi/IKsControl, ConsentStore/MF | M3.3 | PROJECT.md #18, Survey 2 |
| 18b | `holm-platform-windows` Notifications/Input/Screen/Misc & Cross-OS Tests | `wpndatabase.db-shm` 48B + `winsqlite3`, `WH_KEYBOARD_LL`/`RegisterHotKey`/GDI/OCR/Geolocator/HandyBridge/Drives/Connectivity/Shell/Sound/Store + cross-OS pure-logic tests | M3.3 | PROJECT.md #18, Survey 2 |

## Milestones
| # | Name | Scope | Dependencies | Status |
|---|------|-------|-------------|--------|
| M3.1 | `holm-platform` Traits, DTOs, Fallbacks, `WindowHandle` & `UnixIdentityPlatform` | Items 16a–16c | M1 (external) | PHASE_A_READY (blueprint: `explorer_m3_1/handoff.md`) |
| M3.2 | `holm-platform-linux` Dual Wayland/X11, `zbus`, `libpulse.so.0`, `/proc`/`inotify`/`statx` & Tests | Items 17a–17c | M3.1 | PHASE_A_READY (blueprint: `explorer_m3_2/handoff.md`) |
| M3.3 | `holm-platform-windows` Win32/COM/WinRT/DPAPI + Cross-OS Pure-Logic Tests | Items 18a–18b | M3.1 | PHASE_A_READY (blueprint: `explorer_m3_3/handoff.md`) |

## Interface Contracts

### `holm-platform` <-> `holm-platform-linux` / `holm-platform-windows` / `holm-ui` / `holm-app`
- **Full Trait & DTO Blueprint**: `/home/m3m0ka/.gemini/antigravity-cli/scratch/teamwork/b0ff92a6-1f6a-422b-b8a6-e2199052dd66/.agents/teamwork/sub_orch_m3/explorer_m3_1/handoff.md` (§3–§7).
- **Root Container**: `PlatformServices` holding `Arc<dyn Trait>` for all 23 domain traits (`NotchWindowPlatform`, `MediaPlatform`, `AudioPlatform`, `PowerPlatform`, `BluetoothPlatform`, `AutostartPlatform`, `ClipboardPlatform`, `ScreenPlatform`, `AppVolumePlatform`, `ShellPlatform`, `ConnectivityPlatform`, `CapsLockPlatform`, `HotKeyPlatform`, `RemovableDrivesPlatform`, `ClickAwayPlatform`, `ForegroundPlatform`, `SensorPlatform`, `NotificationsPlatform`, `IdentityPlatform`, `DictationPlatform`, `MediaKeysPlatform`, `LocationPlatform`, `SoundPlatform`) + `PlatformServices::none()` (22 `No*` + `UnixIdentityPlatform`). Auxiliary traits: `UiDispatcher`, `ScreenGrabber`, `AnimationTimingLease`.
- **Async & Events**: Dyn-compatible `BoxFuture<'a, T>` (`Pin<Box<dyn Future<Output = T> + Send + 'a>>`) avoiding `async-trait`; thread-safe `EventHub<T>` + RAII `Subscription` (`detach()` for persistent listeners).
- **Capability Flags**: `AppVolumePlatform::supported()`, `AutostartPlatform::can_change()`, `ScreenPlatform::can_read_text()`, `DictationPlatform::reports_listening()`, `NotificationsPlatform::retains_toasts_across_restarts()` (default `false`), `MediaKeysPlatform::is_supported()`, `LocationPlatform::is_supported()`, `ConnectivityPlatform::online() -> Option<bool>`, `NotificationsPlatform::access() -> NotificationAccess`.
- **Window Surface Bridge (`raw-window-handle 0.6.2`)**: `NativeWindow` (`Wayland { display, surface, layer_surface }`, `X11 { window, visual_id }`, `Win32 { hwnd, hinstance }`, `Headless`) + `HitRect`.
- **Identity & Wire Formats**: `UnixIdentityPlatform` (`<folder>/secret.key` `0700`/`0600` non-symlink, atomic non-overwriting install, `[0x01][12B nonce][16B tag][ciphertext]` AES-256-GCM via `aws-lc-rs 1.19.0` with `entropy` AAD, `/etc/passwd` GECOS name without truncation).
- **Linux Blueprint**: `/home/m3m0ka/.gemini/antigravity-cli/scratch/teamwork/b0ff92a6-1f6a-422b-b8a6-e2199052dd66/.agents/teamwork/sub_orch_m3/explorer_m3_2/handoff.md` (pure-Rust `wayland-client`/`wayland-protocols`/`wayland-protocols-wlr`, `x11rb`, `zbus`, `rustix`, `inotify`, `image` PNG-only + runtime `libloading` `libpulse.so.0` with `offset_of!`-verified LP64 structs).
- **Windows Blueprint**: `/home/m3m0ka/.gemini/antigravity-cli/scratch/teamwork/b0ff92a6-1f6a-422b-b8a6-e2199052dd66/.agents/teamwork/sub_orch_m3/explorer_m3_3/handoff.md` (`windows 0.62.2` `raw-dylib` + dynamic `LoadLibraryExW(..., LOAD_LIBRARY_SEARCH_SYSTEM32)` for `winsqlite3.dll`/`mfsensorgroup.dll`, 13 cross-OS pure-logic modules in `src/logic/` testable on Linux + `#[cfg(target_os = "windows")]` services).

