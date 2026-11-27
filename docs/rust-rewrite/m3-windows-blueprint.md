# M3.3 Handoff Report — `crates/holm-platform-windows` Blueprint

**Summary:** Complete Rust implementation blueprint for `crates/holm-platform-windows` covering all 37 `.cs` files in `Holm.Platform.Windows` (25 top-level + 12 `Native/`), exact `windows 0.62.2` / `windows-sys 0.61.2` feature flags, COM/WinRT/Win32/DPAPI/WASAPI/SetupDi/SQLite mechanics, pure-logic cross-OS modules testable on Linux, and Windows cross-compilation analysis.

---

## 1. Observation

### 1.1 Source Inventory (`Holm.Platform.Windows` & Related Core/Platform Files)
Inspected all 37 `.cs` files in `/home/m3m0ka/Documents/code/Holm/Holm.Platform.Windows/` (and `Native/`), `Holm.Core/Notify/NotificationBadges.cs`, `Holm.Core/Notify/Messengers.cs`, `Holm.Core/{Outage.cs,CapsKey.cs,UsbDrives.cs,Settings.cs,SensorUse.cs,AppVolumeList.cs}`, all 23 trait files in `Holm.Platform/`, and `Holm.App/{Program.cs,App.axaml.cs}`:

- **Project config**: `Holm.Platform.Windows/Holm.Platform.Windows.csproj` targets `net10.0-windows10.0.19041.0`; `AssemblyInfo.cs:3` enforces `[assembly: DefaultDllImportSearchPaths(DllImportSearchPath.System32)]`.
- **Service container**: `WindowsPlatformServices.cs:5-30` wires 23 service implementations (`NotchWindow`, `Media`, `Audio`, `Power`, `Bluetooth`, `Autostart`, `Clipboard`, `Screen`, `AppVolumes`, `Shell`, `Connectivity`, `CapsLock`, `HotKey`, `Drives`, `ClickAway`, `Foreground`, `Sensors`, `Notifications`, `Identity`, `Dictation`, `MediaKeys`, `Location`, `Sound`), plus `WindowsStoreInstance.cs` (`Program.cs:30`) and `Native::{EnableEcoQoS, TrimWorkingSet, EndCurrentProcess, Screens}`.
- **Rust workspace state**:
  - `Cargo.toml:1-17` uses Cargo `resolver = "3"`, `edition = "2024"`, `version = "2.4.2"`, with `crates/holm-platform-windows` already listed as a workspace member.
  - `crates/holm-platform-windows/Cargo.toml:1-8` currently depends only on `holm-platform`.
  - Cargo registry cache (`~/.cargo/registry/cache/index.crates.io-1949cf8c6b5b557f/`) contains `windows-core-0.62.2.crate`, `windows-implement-0.60.2.crate`, `windows-interface-0.59.3.crate`, `windows-link-0.2.1.crate`, `windows-result-0.4.1.crate`, `windows-strings-0.5.1.crate`, and `windows-sys-0.61.2.crate`.
  - `windows-link-0.2.1/src/lib.rs:18-28` uses `#[link(name = $library, kind = "raw-dylib", modifiers = "+verbatim")]` on Windows targets (and plain `extern` on non-Windows).
  - Local toolchain (`rustup target list --installed`) currently has only `x86_64-unknown-linux-gnu`; neither `x86_64-w64-mingw32-gcc` nor `clang`/`lld-link` is installed.

### 1.2 Exact C# -> Rust Module Mapping (All 37 C# Files)

| # | C# Source File | Rust Module (`crates/holm-platform-windows/src/`) | `cfg` Gate | Notes |
|---|---|---|---|---|
| 1 | `AssemblyInfo.cs` | `win32/dll_security.rs` | `cfg(windows)` | Calls `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS)` and wraps `LoadLibraryExW(..., LOAD_LIBRARY_SEARCH_SYSTEM32)` |
| 2 | `WindowsPlatformServices.cs` | `lib.rs` | Public cross-OS; `WindowsPlatformServices` under `cfg(windows)` (+ `NoPlatformServices` or compile-time alias / pure-logic re-exports) | Exposes `WindowsPlatformServices` implementing `holm_platform::PlatformServices` |
| 3 | `Native/Native.cs` | `win32/native.rs` + `logic/power.rs` | `win32/native.rs`: `cfg(windows)`; `logic/power.rs`: cross-OS | Split: Win32 window/process/display/EcoQoS/working-set/folder/power FFI vs `PowerInfo::decode` pure parser |
| 4 | `WindowsNotchWindowPlatform.cs` | `notch_window.rs` | `cfg(windows)` | `WS_EX_TOOLWINDOW`, `WS_EX_NOACTIVATE`, `HWND_TOPMOST`, `CreateRectRgn`/`CombineRgn`/`SetWindowRgn`, `CreateRoundRectRgn`, `timeBeginPeriod(1)`, `K32EmptyWorkingSet`, `IsCovered` |
| 5 | `WindowsIdentityPlatform.cs` | `identity.rs` | `cfg(windows)` | DPAPI `CryptProtectData`/`CryptUnprotectData` (`"WinNotch friends key"`, `"Holm account"`) + `GetUserNameExW(NameDisplay)` |
| 6 | `WindowsAudioPlatform.cs` | `audio.rs` | `cfg(windows)` | Adapter over `win32/volume_service.rs` + `win32/audio_meter.rs` |
| 7 | `Native/VolumeService.cs` | `win32/volume_service.rs` + `logic/audio.rs` | `cfg(windows)` + cross-OS | CoreAudio `IMMDeviceEnumerator`, `IAudioEndpointVolume`, `IAudioEndpointVolumeCallback`, `IMMNotificationClient`, custom `#[interface]` `IPolicyConfig`; `OutputDevice::glyph` in `logic/audio.rs` |
| 8 | `Native/AudioMeter.cs` | `win32/audio_meter.rs` + `logic/audio.rs` | `cfg(windows)` + cross-OS | WASAPI loopback (`AUDCLNT_STREAMFLAGS_LOOPBACK`) on MTA thread; `describe_wave_format` in `logic/audio.rs` |
| 9 | `WindowsAppVolumePlatform.cs` | `app_volume.rs` + `logic/audio.rs` | `cfg(windows)` + cross-OS | `PrivateExtractIconsW` + `GetIconInfo` + `GetDIBits`; alpha-fallback fixer in `logic/audio.rs` |
| 10 | `Native/AppVolumes.cs` | `win32/app_volumes.rs` + `logic/audio.rs` | `cfg(windows)` + cross-OS | `IAudioSessionManager2`, `IAudioSessionControl2`, `ISimpleAudioVolume`, `IAudioSessionNotification`, `IAudioSessionEvents`, `GetFileVersionInfoW`; `@` resource-name filter in `logic/audio.rs` |
| 11 | `WindowsMediaPlatform.cs` | `media.rs` + `logic/media_aumid.rs` | `cfg(windows)` + cross-OS | WinRT `GlobalSystemMediaTransportControlsSessionManager` + 8 MiB cover cap; `friendly_app_name` + `KNOWN_APPS` in `logic/media_aumid.rs` |
| 12 | `WindowsDevicePlatforms.cs` (part 1: `WindowsPowerPlatform`) | `power.rs` + `logic/power.rs` | `cfg(windows)` + cross-OS | Hidden message window + `RegisterPowerSettingNotification` (`GUID_BATTERY_PERCENTAGE_REMAINING`, `GUID_ACDC_POWER_SOURCE`) + `WM_POWERBROADCAST` |
| 13 | `WindowsDevicePlatforms.cs` (part 2: `WindowsBluetoothPlatform`) | `bluetooth.rs` | `cfg(windows)` | Adapter over `win32/bt_battery.rs` + `win32/bt_control.rs` |
| 14 | `WindowsDevicePlatforms.cs` (part 3: `WindowsAutostartPlatform`) | `autostart.rs` + `logic/autostart.rs` | `cfg(windows)` + cross-OS | HKCU `Software\Microsoft\Windows\CurrentVersion\Run` (`"Holm"`, `TakeOver` former name, `!AppSettings::read_only`) |
| 15 | `Native/BluetoothBattery.cs` | `win32/bt_battery.rs` + `logic/bluetooth.rs` | `cfg(windows)` + cross-OS | `SetupDiGetClassDevsW` (`BTHENUM`/`BTHLE`/`BTHLEDEVICE`, 7 `DEVPROPKEY`s); `ClassOfDevice` + LE name -> `DeviceGlyphs`, `AddressInId`, noise-suffix cleaner, `DEVPROP_*` decoders in `logic/bluetooth.rs` |
| 16 | `Native/BluetoothControl.cs` | `win32/bt_control.rs` + `logic/bluetooth.rs` | `cfg(windows)` + cross-OS | WinRT `Radio` + CoreAudio `IDeviceTopology`/`IConnector`/`IPart`/`IKsControl` (`KSPROPSETID_BtAudio`); `belongs`/`is_bluetooth` in `logic/bluetooth.rs` |
| 17 | `WindowsSensorPlatform.cs` | `sensors.rs` + `logic/sensors.rs` | `cfg(windows)` + cross-OS | `ConsentStore` HKCU registry watches (`RegNotifyChangeKeyValue`) + 300ms settle + 5s verify + merge with live mic/cam |
| 18 | `Native/SensorRecord.cs` | `win32/sensor_record.rs` + `logic/sensors.rs` | `cfg(windows)` + cross-OS | Registry reading + `IsRunning`/`ExeName`; FILETIME/Active/Stale/KnownNames/`NameOfPackage`/`MatchesRecording`/`StableLive` in `logic/sensors.rs` |
| 19 | `Native/MicrophoneActivity.cs` | `win32/mic_activity.rs` + `logic/sensors.rs` | `cfg(windows)` + cross-OS | `IMMDeviceEnumerator(eCapture)` + per-device `AppVolumes`; `active_from_sessions` in `logic/sensors.rs` |
| 20 | `Native/CameraActivity.cs` | `win32/camera_activity.rs` | `cfg(windows)` | `MFStartup(0x20070, 0)` + dynamic `mfsensorgroup.dll` `MFCreateSensorActivityMonitor` + `IMFSensorActivitiesReportCallback` |
| 21 | `WindowsNotificationsPlatform.cs` | `notifications.rs` | `cfg(windows)` | WinRT `UserNotificationListener`, `ReadDirectoryChangesW` + 700ms settle + 2s `Stamp()` poll, 8 MiB logo cap |
| 22 | `Holm.Core/Notify/NotificationBadges.cs` (Windows-coupled parts) | `win32/wpn_badges.rs` + `logic/notifications.rs` | `cfg(windows)` + cross-OS | `winsqlite3.dll` dynamic loader + shared-file copy + `ReadSnapshot`; `format_stamp`, badge XML `value="..."` parser, toast fingerprint builder, `BadgeCounter` in `logic/notifications.rs` (or `holm-core`) |
| 23 | `WindowsCapsLockPlatform.cs` | `caps_lock.rs` + `logic/input.rs` | `cfg(windows)` + cross-OS | `WH_KEYBOARD_LL` + `GetKeyState(VK_CAPITAL)` + 60ms delay; `CapsKey` state machine in `logic/input.rs` |
| 24 | `WindowsMediaKeysPlatform.cs` | `media_keys.rs` + `logic/input.rs` | `cfg(windows)` + cross-OS | `WH_KEYBOARD_LL` swallowing `0xAD..=0xB3` when `takes(key)` is true; `map_media_vk` in `logic/input.rs` |
| 25 | `WindowsHotKeyPlatform.cs` | `hotkey.rs` | `cfg(windows)` | Message-only window (`HWND_MESSAGE`) + `RegisterHotKey(0x484F, MOD_CONTROL | MOD_NOREPEAT, VK_H)` |
| 26 | `WindowsClipboardPlatform.cs` | `clipboard.rs` + `logic/clipboard.rs` | `cfg(windows)` + cross-OS | Message-only window + `AddClipboardFormatListener` + `GetClipboardOwner` -> `ProcessNameOf`; PID cache / stem normalizer in `logic/clipboard.rs` |
| 27 | `WindowsForegroundPlatform.cs` | `foreground.rs` + `logic/foreground.rs` | `cfg(windows)` + cross-OS | `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)`, `MonitorFromWindow`/`MonitorFromPoint`, `SHQueryUserNotificationState` (`2\|3\|4`), `IsZoomed` |
| 28 | `WindowsClickAwayPlatform.cs` | `click_away.rs` | `cfg(windows)` | 35ms timer while watching, `GetAsyncKeyState(0x01\|0x02)`, `GetCursorPos`, `WindowFromPoint`, `GetAncestor(GA_ROOT)`, `GetWindowThreadProcessId` |
| 29 | `WindowsScreenPlatform.cs` | `screen.rs` | `cfg(windows)` | `GetDC(0)` + `CreateDIBSection` + `BitBlt(SRCCOPY \| CAPTUREBLT)` + WinRT OCR delegate + `HideFromCapture` |
| 30 | `WindowsScreenGrabber.cs` | `screen_grabber.rs` | `cfg(windows)` | Persistent DC + `CreateCompatibleBitmap` + `SetStretchBltMode(HALFTONE)` + `StretchBlt` + `GetCursorInfo`/`GetIconInfo`/`DrawIconEx` + `GetDIBits` + `SetWindowDisplayAffinity` |
| 31 | `Native/ScreenText.cs` | `win32/screen_text.rs` + `logic/ocr.rs` | `cfg(windows)` + cross-OS | WinRT `OcrEngine` + `BitmapDecoder`; `OcrText::{fit, join, count}` in `logic/ocr.rs` |
| 32 | `WindowsDictationPlatform.cs` | `dictation.rs` | `cfg(windows)` | Adapter over `win32/handy_bridge.rs`, `handy.exe --start-hidden`, `ShellExecute` installer |
| 33 | `Native/HandyBridge.cs` | `win32/handy_bridge.rs` + `logic/handy.rs` | `cfg(windows)` + cross-OS | `SetWinEventHook` (`DESTROY..HIDE` global, `LOCATIONCHANGE` per-PID), `SetWindowPos(-32000, -32000)`, HKCU Uninstall reg; JSON/URL/SHA-256/path parsers in `logic/handy.rs` |
| 34 | `WindowsRemovableDrivesPlatform.cs` | `drives.rs` + `logic/drives.rs` | `cfg(windows)` + cross-OS | Hidden top-level `WS_EX_TOOLWINDOW` window (`WM_DEVICECHANGE`), `DBT_DEVTYP_VOLUME`; `decode_volume_event`, `drive_letters`, `describe_size` in `logic/drives.rs` |
| 35 | `WindowsConnectivityPlatform.cs` | `connectivity.rs` + `logic/connectivity.rs` | `cfg(windows)` + cross-OS | COM `CLSID_NetworkListManager` + `IConnectionPoint` (`INetworkListManagerEvents`) + WinRT `NetworkInformation`; `has_internet` (`0x40 \| 0x400`) in `logic/connectivity.rs` |
| 36 | `WindowsShellPlatform.cs` | `shell.rs` | `cfg(windows)` | `SHGetKnownFolderPath` (Downloads/Screenshots), `ShellExecuteW` / `explorer.exe shell:AppsFolder\<id>` / `explorer.exe /select,"<path>"`, `AllowSetForegroundWindow(ASFW_ANY)` |
| 37 | `WindowsSoundPlatform.cs` | `sound.rs` | `cfg(windows)` | `PlaySoundW` (`SND_FILENAME \| SND_MEMORY \| SND_ASYNC \| SND_NODEFAULT`), pinned buffer kept alive until next sound, fallback `MessageBeep` |
| 38 | `WindowsLocationPlatform.cs` + `Native/WeatherLocation.cs` | `location.rs` + `logic/location.rs` | `cfg(windows)` + cross-OS | WinRT `Geolocator` (`DesiredAccuracyInMeters=10_000`, `AllowFallbackToConsentlessPositions`); `approximate(lat, lon)` in `logic/location.rs` |
| 39 | `WindowsStoreInstance.cs` | `store_instance.rs` + `logic/store.rs` | `cfg(windows)` + cross-OS | `CreateToolhelp32Snapshot` / `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `GetPackageFamilyName` matching `"HolmTeam.HolmforWindows_2jmhnt2pkv2gj"` |

*(Note: `Holm.Platform.Windows` has 37 `.cs` files total: 25 in the root directory including `AssemblyInfo.cs` and `WindowsDevicePlatforms.cs` which defines 3 classes, plus 12 in `Native/`. Including `NotificationBadges.cs` gives 38 source units.)*

---

## 2. Logic Chain

### 2.1 Dependency Selection & Exact `Cargo.toml` Features
Based on the workspace registry cache (`windows-core 0.62.2`, `windows-sys 0.61.2`, `windows-link 0.2.1`) and `Holm.Platform.Windows` API surface:

1. **Why `windows = "0.62"` (and optionally `windows-sys` only if needed, or purely `windows = "0.62"`)**:
   - `windows-sys 0.61.2` lacks COM interfaces (`IMMDeviceEnumerator`, `IAudioEndpointVolumeCallback`, `IMMNotificationClient`, `IAudioClient`, `IAudioCaptureClient`, `IAudioSessionManager2`, `IDeviceTopology`, `IKsControl`, `INetworkListManager`, `IMFSensorActivityMonitor`) and WinRT namespaces (`Media.Control`, `Devices.Geolocation`, `Media.Ocr`, `Devices.Radios`, `UI.Notifications.Management`, `Networking.Connectivity`).
   - Using `windows = { version = "0.62", features = [...] }` under `[target.'cfg(target_os = "windows")'.dependencies]` provides **both** all Win32 functions/structs and all COM/WinRT bindings plus `windows::core::implement` and `windows::core::interface` from a single coherent `windows-core 0.62.2` version (zero duplicate binding layers).
   - Pure-logic dependencies (`serde_json`, `sha2`, `hex`, `reqwest` if `HandyBridge` HTTP stays here or in `holm-core`) can be standard workspace deps (or `HandyBridge` HTTP download can reuse `holm-core`'s `reqwest`+`rustls` client, keeping `holm-platform-windows` slim).

2. **Verified `windows = "0.62"` Feature List (`[target.'cfg(target_os = "windows")'.dependencies]`)**:
```toml
[target.'cfg(target_os = "windows")'.dependencies.windows]
version = "0.62"
features = [
    "implement",
    # WinRT
    "Foundation",
    "Foundation_Collections",
    "Devices_Geolocation",
    "Devices_Radios",
    "Graphics_Imaging",
    "Media",
    "Media_Control",
    "Media_Ocr",
    "Networking_Connectivity",
    "Storage",
    "Storage_Streams",
    "UI_Notifications",
    "UI_Notifications_Management",
    # Win32 Core & COM
    "Win32_Foundation",
    "Win32_System_Com",
    "Win32_System_Com_StructuredStorage",
    "Win32_System_Variant",
    "Win32_System_LibraryLoader",
    "Win32_System_Memory",
    "Win32_System_Threading",
    "Win32_System_ProcessStatus",
    "Win32_System_Diagnostics_ToolHelp",
    "Win32_System_Power",
    "Win32_System_Registry",
    "Win32_System_DataExchange",
    "Win32_System_IO",
    "Win32_System_Ioctl",
    "Win32_System_SystemInformation",
    # Security & Identity
    "Win32_Security_Cryptography",
    "Win32_Security_Authentication_Identity",
    # Windowing, GDI, DWM, Hooks, Shell
    "Win32_UI_WindowsAndMessaging",
    "Win32_UI_Accessibility",
    "Win32_UI_Input_KeyboardAndMouse",
    "Win32_UI_Shell",
    "Win32_UI_Shell_PropertiesSystem",
    "Win32_Graphics_Gdi",
    "Win32_Graphics_Dwm",
    # Audio, Media Foundation, Kernel Streaming
    "Win32_Media",
    "Win32_Media_Audio",
    "Win32_Media_Audio_Endpoints",
    "Win32_Media_KernelStreaming",
    "Win32_Media_MediaFoundation",
    # Devices & Storage
    "Win32_Devices_DeviceAndDriverInstallation",
    "Win32_Devices_Properties",
    "Win32_Storage_FileSystem",
    "Win32_Storage_Packaging_Appx",
    # Networking
    "Win32_Networking_NetworkListManager",
]
```
*(Verification note on `windows-sys-0.61.2` checked in local registry: `timeBeginPeriod` is in `Win32_Media`; `PlaySoundW` is in `Win32_Media_Audio`; `K32EmptyWorkingSet` is in `Win32_System_ProcessStatus`; `SetProcessInformation`/`ProcessPowerThrottling` is in `Win32_System_Threading`; `GetPackageFamilyName` is in `Win32_Storage_Packaging_Appx`; `GetUserNameExW` is in `Win32_Security_Authentication_Identity`; `GetFileVersionInfoW`/`VerQueryValueW`/`GetLogicalDrives` are in `Win32_Storage_FileSystem`; `AddClipboardFormatListener` is in `Win32_System_DataExchange`; `SetWinEventHook` is in `Win32_UI_Accessibility`; `PrivateExtractIconsW`/`SetWindowDisplayAffinity`/`AllowSetForegroundWindow` are in `Win32_UI_WindowsAndMessaging`; `SHGetKnownFolderPath`/`SHQueryUserNotificationState` are in `Win32_UI_Shell`; `CM_Request_Device_EjectW`/`SetupDiGetClassDevsW` are in `Win32_Devices_DeviceAndDriverInstallation`; `DwmGetWindowAttribute` is in `Win32_Graphics_Dwm`; `CryptProtectData` is in `Win32_Security_Cryptography`; `LoadLibraryExW`/`LOAD_LIBRARY_SEARCH_SYSTEM32` are in `Win32_System_LibraryLoader`.)*

### 2.2 Critical Win32 / COM / WinRT Implementation Details

1. **DPAPI & Identity (`identity.rs`)**:
   - `CryptProtectData(&data_in, None, Some(&entropy_blob), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut data_out)` and `CryptUnprotectData(&data_in, None, Some(&entropy_blob), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut data_out)`.
   - Must pass `CRYPTPROTECT_UI_FORBIDDEN` (`0x1`) and free `data_out.pbData` with `LocalFree(Some(HLOCAL(data_out.pbData.cast())))` after copying to `Vec<u8>`.
   - Exact entropy byte slices for compatibility with existing C# encrypted files:
     - Friends key: `b"WinNotch friends key"` (UTF-8, no null terminator, matching `Encoding.UTF8.GetBytes` in C#)
     - Account vault: `b"Holm account"`
   - `account_name()`: `GetUserNameExW(NameDisplay /* 3 */, ...)` from `secur32.dll`; fallback `std::env::var("USERNAME")`; trim and cap at 40 UTF-16/char units (`chars().take(40)`).

2. **Overlay Window & Process Tuning (`notch_window.rs`, `win32/native.rs`)**:
   - `make_overlay(hwnd)`: `GetWindowLongPtrW(GWL_EXSTYLE)` OR `(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)`, `SetWindowPos(HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)`.
   - `keep_on_top(hwnd)`: `is_covered(hwnd)` walks `GetWindow(hwnd, GW_HWNDPREV)` up to 1000 siblings, skips `!IsWindowVisible`, non-intersecting `GetWindowRect`, `GetWindowThreadProcessId == current_pid`, and `DwmGetWindowAttribute(DWMWA_CLOAKED) != 0`; only calls `SetWindowPos(HWND_TOPMOST, ..., SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER)` if covered.
   - `set_hit_regions(hwnd, rects)`: `CreateRectRgn` + `CombineRgn(RGN_OR)` + `SetWindowRgn(hwnd, Some(rgn), true)`. **Ownership rule**: if `SetWindowRgn` returns non-zero (success), Windows owns the `HRGN` — do **not** call `DeleteObject`; only call `DeleteObject` if `SetWindowRgn` returns `0`.
   - `set_rounded_window_region(hwnd, radius)`: `CreateRoundRectRgn(0, 0, w, h, diameter, diameter)`.
   - `begin_animation_timing()`: RAII guard calling `timeBeginPeriod(1)` on creation and `timeEndPeriod(1)` on `Drop`.
   - `trim_memory()`: `K32EmptyWorkingSet(GetCurrentProcess())`.
   - `enable_eco_qos()`: `SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &PROCESS_POWER_THROTTLING_STATE { Version: 1, ControlMask: 1, StateMask: 1 }, size_of::<...>())`.

3. **CoreAudio, WASAPI Loopback, `IPolicyConfig`, & AppVolumes (`win32/{volume_service,audio_meter,app_volumes}.rs`)**:
   - **COM Apartment**: `VolumeService` & `AppVolumes` callbacks arrive on audio worker threads; `AudioMeter` MUST spawn a dedicated OS thread calling `CoInitializeEx(None, COINIT_MULTITHREADED)` (matching `Thread.SetApartmentState(ApartmentState.MTA)` in `AudioMeter.cs:26`).
   - **`IAudioEndpointVolumeCallback`**: `#[implement(IAudioEndpointVolumeCallback)]`, reads `AUDIO_VOLUME_NOTIFICATION_DATA` pointer (`guidEventContext` at +0, `bMuted: BOOL` at +16, `fMasterVolume: f32` at +20) — check `guidEventContext != self.context` so Holm's own slider drags don't re-trigger the notch popup.
   - **`IMMNotificationClient`**: `#[implement(IMMNotificationClient)]`, `OnDefaultDeviceChanged` filters `flow == self.flow && role == self.role`.
   - **`IPolicyConfig` (undocumented)**: Define via `#[windows::core::interface("F8679F50-850A-41CF-9C72-430F290290C8")]` with 10 padding stub slots (`GetMixFormat`..`SetPropertyValue`) before `SetDefaultEndpoint(&self, id: PCWSTR, role: u32) -> HRESULT`, instantiated via `CoCreateInstance(&GUID::from_u128(0x870AF99C_171D_4F9E_AF0D_E63DF40C2BC9), None, CLSCTX_ALL)`. Call `SetDefaultEndpoint` for roles `0, 1, 2` (`eConsole`, `eMultimedia`, `eCommunications`).
   - **WASAPI Loopback**: `IAudioClient::Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, format, None)` -> `IAudioCaptureClient`, 10ms poll loop, checks default device change every 1000ms, supports `WAVE_FORMAT_PCM` 16-bit and `WAVE_FORMAT_IEEE_FLOAT` / `WAVE_FORMAT_EXTENSIBLE` 32-bit float, frees `format` with `CoTaskMemFree`.
   - **`AppVolumes`**: Must call `manager.GetSessionEnumerator()` once **before** `RegisterSessionNotification` (`AppVolumes.cs:124`) or Windows won't emit `OnSessionCreated`.
   - **App Icons (`app_volume.rs`)**: `PrivateExtractIconsW(exe, 0, 48, 48, ...)` -> `GetIconInfo` -> `GetDIBits` (top-down 32bpp `biHeight = -48`) -> if all alpha bytes are `0`, set every alpha byte to `0xFF` -> `DeleteObject(hbmColor/hbmMask)` + `DestroyIcon`.

4. **WinRT APIs (`media.rs`, `location.rs`, `win32/screen_text.rs`, `win32/bt_control.rs`, `notifications.rs`, `connectivity.rs`)**:
   - WinRT `IAsyncOperation<T>` / `IAsyncAction`: use `.get()` (blocking in `tokio::task::spawn_blocking` or dedicated MTA worker) — avoids needing a Rust WinRT async executor, and matches Holm's background-thread platform design (`spawn_blocking`).
   - **GSMTC (`media.rs`)**: `GlobalSystemMediaTransportControlsSessionManager::RequestAsync()`, subscribe `SessionsChanged` & `CurrentSessionChanged`, hook per-session `MediaPropertiesChanged`, `PlaybackInfoChanged`, `TimelinePropertiesChanged` (passing `false` on timeline-only). Selection priority: `current` if `Playing` -> first `Playing` session -> `current` -> first session. Cap cover read at `8 MiB`.
   - **Geolocator (`location.rs`)**: `Geolocator::new()` -> `SetDesiredAccuracyInMeters(10_000)` -> `AllowFallbackToConsentlessPositions()` -> `GetGeopositionWithAgeAndTimeoutAsync(24h, 10s)`.
   - **OCR (`win32/screen_text.rs`)**: `OcrEngine::AvailableRecognizerLanguages()?.Size()? > 0`, `OcrEngine::TryCreateFromUserProfileLanguages()`, `StorageFile::GetFileFromPathAsync`, `BitmapDecoder::CreateAsync`, `SoftwareBitmap` `Bgra8` + `Premultiplied` scaled to `OcrEngine::MaxImageDimension()`.
   - **Radio (`win32/bt_control.rs`)**: `Radio::GetRadiosAsync()` -> filter `RadioKind::Bluetooth`, `Radio::RequestAccessAsync() == Allowed`, `radio.SetStateAsync(On | Off)`.
   - **UserNotificationListener (`notifications.rs`)**: `UserNotificationListener::Current()`, `RequestAccessAsync()` / `GetAccessStatus()`, `NotificationChanged`, `GetNotificationsAsync(NotificationKinds::Toast)`, `KnownNotificationBindings::ToastGeneric()`, `AppInfo()?.DisplayInfo()?.GetLogo(Size { Width: 64.0, Height: 64.0 })` capped at `8 MiB`.

5. **Bluetooth SetupDi & `IKsControl` (`win32/bt_battery.rs`, `win32/bt_control.rs`)**:
   - Enumerators `"BTHENUM"`, `"BTHLE"`, `"BTHLEDEVICE"` with `SetupDiGetClassDevsW(None, enumerator, None, DIGCF_PRESENT | DIGCF_ALLCLASSES)`.
   - Exact 7 `DEVPROPKEY`s:
     - `KeyBattery`: `{104EA319-6EE2-4701-BD47-8DDBF425BBE5}, pid=2` (`DEVPROP_TYPE_BYTE = 0x3`)
     - `KeyAddress`: `{2BD67D8B-8BEB-48D5-87E0-6CDA3428040A}, pid=1` (`DEVPROP_TYPE_STRING = 0x12`)
     - `KeyClassOfDevice`: `{2BD67D8B-8BEB-48D5-87E0-6CDA3428040A}, pid=10` (`DEVPROP_TYPE_UINT32 = 0x7`)
     - `KeyFriendlyName`: `{A45C254E-DF1C-4EFD-8020-67D146A850E0}, pid=14` (`DEVPROP_TYPE_STRING = 0x12`)
     - `KeyDeviceDesc`: `{A45C254E-DF1C-4EFD-8020-67D146A850E0}, pid=2` (`DEVPROP_TYPE_STRING = 0x12`)
     - `KeyContainerId`: `{8C7ED206-3F8A-4827-B3AB-AE9E1FAEFC6C}, pid=2` (`DEVPROP_TYPE_GUID = 0xD`)
     - `KeyConnected`: `{83DA6326-97A6-4088-9453-A1923F573B29}, pid=15` (`DEVPROP_TYPE_BOOLEAN = 0x11`)
   - Audio connect/disconnect: `IMMDeviceEnumerator::EnumAudioEndpoints(eAll, DEVICE_STATEMASK_ALL)` -> `device.Activate::<IDeviceTopology>` -> `GetConnector(0)` -> `GetDeviceIdConnectedTo` (contains `\\?\bth`) -> `GetConnectedTo()` -> cast to `IPart` -> `part.Activate::<IKsControl>` -> `KsProperty` with `KSPROPERTY { Set: {7FA06C40-B8F6-4C7E-8556-E8C33A12E54D}, Id: 0 (reconnect) | 1 (disconnect), Flags: KSPROPERTY_TYPE_GET (1) }`.

6. **Sensors (`sensors.rs`, `win32/{sensor_record,mic_activity,camera_activity}.rs`)**:
   - HKCU `Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{microphone,webcam}` watched via `RegNotifyChangeKeyValue(hkey, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_THREAD_AGNOSTIC, event, true)` + wait thread (`WaitForMultipleObjects` on signal events + shutdown event, avoiding threadpool handles).
   - **Dynamic `mfsensorgroup.dll` loading**: Do NOT let `windows` emit an eager PE IAT import for `mfsensorgroup.dll` via `MFCreateSensorActivityMonitor`! Instead call `MFStartup(0x20070, 0)` + `LoadLibraryExW(w!("mfsensorgroup.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)` + `GetProcAddress("MFCreateSensorActivityMonitor")` and invoke via typed `extern "system" fn(Option<&IMFSensorActivitiesReportCallback>, *mut Option<IMFSensorActivityMonitor>) -> HRESULT`. This prevents startup failure on stripped Windows SKUs while still using the `windows 0.62` `IMFSensorActivityMonitor` / `IMFSensorActivitiesReportCallback` COM interfaces.
   - Preserve `SensorRecord` merge semantics: live mic replaces registry mic; live camera replaces registry camera **only** for keys seen in `_observed_live_cameras` (keeping legacy DirectShow virtual cameras from registry).

7. **Notifications & `wpndatabase` (`notifications.rs`, `win32/wpn_badges.rs`)**:
   - `Stamp`: `%LOCALAPPDATA%\Microsoft\Windows\Notifications\wpndatabase.db` size + NTFS ticks (`(mtime_unix_ns / 100) + 116_444_736_000_000_000`), optional `-wal` size + ticks, optional first 48 bytes of `-shm` opened with `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`.
   - Snapshot copy: copy `.db` and `-wal` to private temp dir (`std::env::temp_dir()/Holm-badges-<pid>-<uuid>`) using `OpenOptions::share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)`.
   - **Dynamic `winsqlite3.dll` loading**: `LoadLibraryExW(w!("winsqlite3.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)` + `GetProcAddress` for `sqlite3_open_v2`, `sqlite3_close_v2`, `sqlite3_prepare_v2`, `sqlite3_step`, `sqlite3_finalize`, `sqlite3_column_blob`, `sqlite3_column_bytes`, `sqlite3_errmsg`.
   - Exact queries (`NotificationBadges.cs:82,94`):
     1. `select h.PrimaryId, n.Payload, n.Id, n.ArrivalTime from Notification n join NotificationHandler h on h.RecordId = n.HandlerId where n.Type = 'badge' order by n.ArrivalTime, n.Id`
     2. `select rowid, Id, ArrivalTime, Payload from Notification where Type = 'toast' order by rowid`
   - Directory watch: `ReadDirectoryChangesW` (`FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_FILE_NAME`) + 700ms settle + 2000ms `Stamp()` poll.

8. **Hooks, Message-Pump Windows, GDI & Misc**:
   - **Dedicated Win32 Message Thread (`win32/msg_loop.rs`)**: `WH_KEYBOARD_LL` (CapsLock, MediaKeys), `SetWinEventHook` (Foreground, HandyBridge), `AddClipboardFormatListener` (Clipboard), `RegisterHotKey` (`0x484F`, `MOD_CONTROL | MOD_NOREPEAT`, `VK_H`), `WM_DEVICECHANGE` (Drives — MUST be a top-level `WS_EX_TOOLWINDOW` window, NOT `HWND_MESSAGE`!), and `WM_POWERBROADCAST` + `RegisterPowerSettingNotification` (Power — MUST also be a top-level window) all require an active Win32 `GetMessageW`/`DispatchMessageW` pump on the thread that created/installed them. Running a shared lightweight Win32 hidden-window message thread (or dispatching onto the winit main UI thread where `SetWinEventHook` / `WH_KEYBOARD_LL` can run with sub-millisecond latency) with `PostThreadMessageW` shutdown ensures reliable delivery even before/outside window creation. Note: `WH_KEYBOARD_LL` and `SetWinEventHook` callbacks must avoid blocking; forward events via lock-free/non-blocking `mpsc` / timer channel (`CapsLock` 60ms delay via timer/task, `HandyBridge` `SWP_ASYNCWINDOWPOS`).
   - **ClickAway (`click_away.rs`)**: 35ms timer active ONLY when `Watch(true)`, checks `GetAsyncKeyState(0x01) < 0 || GetAsyncKeyState(0x02) < 0`, `GetCursorPos`, `WindowFromPoint`, `GetAncestor(GA_ROOT)`, `GetWindowThreadProcessId == current_pid`.
   - **GDI Capture (`screen.rs`, `screen_grabber.rs`)**: `SRCCOPY | CAPTUREBLT`, top-down 32bpp DIB (`biHeight = -height`), cursor overlay via `GetCursorInfo` + `GetIconInfo` + `DrawIconEx` scaled proportionally (`max(12, round(32 * scale))` when `scale < 1`, `0` otherwise), force alpha `0xFF`, `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE | WDA_NONE)`.
   - **Connectivity (`connectivity.rs`)**: COM `CLSID_NetworkListManager` (`DCB00C01-570F-4A9B-8D69-199FDBA5723B`) -> `INetworkListManager::GetConnectivity()` -> `IConnectionPointContainer::FindConnectionPoint(IID_INetworkListManagerEvents)` -> `Advise`.
   - **Shell (`shell.rs`)**: `AllowSetForegroundWindow(ASFW_ANY = u32::MAX)`, `ShellExecuteW` for `open` and `ms-settings:storagesense`, `explorer.exe shell:AppsFolder\<appId>`, `explorer.exe /select,"<path>"` (exact quoting from `WindowsShellPlatform.cs:39`).
   - **Sound (`sound.rs`)**: Keep pinned `Vec<u8>` buffer alive in a `Mutex<Option<Vec<u8>>>` until the next `PlayWav` calls `PlaySoundW(None, None, SND_FLAGS(0))`, preventing use-after-free by `winmm.dll`'s async playback thread!
   - **Store Instance (`store_instance.rs`)**: `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)` -> filter `szExeFile` == `"Holm.exe"` (case-insensitive), skip `pid == current_pid`, check `ProcessIdToSessionId(pid) == current_session`, `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` -> `GetPackageFamilyName` == `"HolmTeam.HolmforWindows_2jmhnt2pkv2gj"`.

---

## 3. Pure-Logic Modules (Cross-OS Compilable & Unit-Testable on Linux)

All modules under `src/logic/` compile unconditionally on Linux and Windows with zero OS dependencies, enabling full `cargo test` coverage on Linux CI:

1. **`logic/media_aumid.rs`** (`WindowsMediaPlatform.cs:18-24, 212-234`):
   - `KNOWN_APPS` map (`chrome` -> `Chrome`, `308046B0AF4A39CB` -> `Firefox`, `zunemusic` -> `Media Player`, `applemusicwin` -> `Apple Music`, etc.).
   - `friendly_app_name(aumid: Option<&str>) -> String`: parses `Publisher.Package_hash!AppId` vs desktop `.exe` path, strips `_hash`, falls back to `Package` if `AppId == "App"`, takes segment after last `.`, checks `KNOWN_APPS`, capitalizes first char.
2. **`logic/bluetooth.rs`** (`BluetoothBattery.cs:10-53, 94-95, 118-181`, `BluetoothControl.cs:151-156`):
   - `BtDevice` struct + `device_glyph(class_of_device: u32, name: &str) -> &'static str` (exact `ClassOfDevice` major/minor bitmasks `0x04`, `0x05`, `0x02` + LE name regex/substring rules for Keyboard, Mouse, Headphones, Controller, Pen, Phone, Other).
   - `extract_address_from_instance_id(id: &str)` (`(?:DEV_|&|_)([0-9A-F]{12})(?:_|\\|$)`), `is_zero_address`, `is_device_node` (`BTHENUM\DEV_` / `BTHLE\DEV_`), `clean_noise_suffix` (`" Hands-Free AG"`, `" Hands-Free"`, `" Avrcp Transport"`, `" Stereo"`).
   - `decode_devprop_{string,u8,bool,guid,u32}(prop_type, bytes)` typed `DEVPROP_TYPE_*` buffer parsers.
   - `belongs_to_bt_device(filter_id, container, device)` & `is_bluetooth_filter(filter_id)` (`\\?\bth`).
3. **`logic/notifications.rs`** (`NotificationBadges.cs:26-165` — or shared with `holm-core` if `NotificationBadges` pure parts live there):
   - `parse_badge_value(payload: &str) -> Option<String>` (`value="([^"]*)"`).
   - `format_stamp(db_len, db_ticks, wal: Option<(u64, i64)>, shm_header: Option<&[u8]>) -> String` (48-byte `-shm` hex header encoding).
   - `format_toast_fingerprint(rows: &[(i64, String, String, u64)]) -> String`.
   - `BadgeCounter` state machine (`update`, `mark_seen`, `reset`, `unread`, `refreshed` semantics).
4. **`logic/sensors.rs`** (`SensorRecord.cs:19-141`, `MicrophoneActivity.cs:74-78`):
   - `KNOWN_NAMES` map (`chrome`..`MicrosoftTeams`), `STALE_AFTER = 12h`.
   - `filetime_to_system_time(ft: i64) -> Option<SystemTime>` (rejecting `<= 0` or out-of-range).
   - `decode_non_packaged_path(key_name: &str) -> String` (`#` -> `\`), `name_of_package(pkg: &str) -> String` (`Publisher.AppName_hash` + CamelCase space insertion `(?<=[a-z])(?=[A-Z])`).
   - `active_sensor_entries(sensor, entries, is_running, now, exe_name)` (12h stale check for Store apps; `matches_recording(recorded_path, since, process_path, process_started)` for crash-stale desktop apps).
   - `stable_live(current, previous)` preserving `Since` timestamps.
   - `active_mic_from_sessions(sessions, now)` (`State == Active && !IsSystemSounds && pid != 0 && !exe.is_empty()`).
   - `merge_sensor_uses(registry, live_mic, live_cam, observed_live_cam_keys)` (DirectShow virtual camera fallback preservation).
5. **`logic/handy.rs`** (`HandyBridge.cs:161-254`):
   - `overlay_style(settings_json: &str) -> Option<String>`.
   - `parse_install_location(install_location: Option<&str>, display_icon: Option<&str>) -> Option<String>` (unquoting + `,0` icon index stripping + `.exe` suffix check).
   - `pick_installer(release_json: &str) -> Option<String>` & `pick_digest(release_json: &str, url: &str) -> Option<String>`.
   - `is_trusted_download(url: &str) -> bool` (`https://github.com/cjpais/Handy/releases/download/..._x64-setup.exe`, default port, no query/host spoofing) & `is_valid_sha256(hex: &str) -> bool`.
6. **`logic/input.rs`** (`WindowsMediaKeysPlatform.cs:52-62`, `CapsKey.cs:4-17`):
   - `map_media_vk(vk: u32) -> Option<MediaKey>` (`0xAD..=0xB3`).
   - `CapsKey` press/release edge-trigger deduplicator (`VK_CAPITAL = 0x14`, ignoring key-repeat `WM_KEYDOWN`).
7. **`logic/audio.rs`** (`VolumeService.cs:31-37`, `AudioMeter.cs:151-165`, `AppVolumes.cs:169-175`, `WindowsAppVolumePlatform.cs:91-95`):
   - `output_device_glyph(form_factor: i32) -> &'static str` (`3`, `5|6`, `9`, `_`).
   - `describe_wave_format(bytes: &[u8]) -> Option<WaveFormatDesc>` (parses `WAVEFORMATEX` / `WAVEFORMATEXTENSIBLE` header + `KSDATAFORMAT_SUBTYPE_IEEE_FLOAT` GUID `00000003-0000-0010-8000-00aa00389b71`, validates 16-bit PCM or 32-bit float).
   - `app_display_name(display: Option<&str>, file_desc: Option<&str>) -> String` (skips `@%SystemRoot%...` resource strings).
   - `fix_bgra_icon_alpha(bgra: &mut [u8])` (sets all alpha bytes to `0xFF` when every 4th byte is `0`).
8. **`logic/ocr.rs`** (`ScreenText.cs:42-62`):
   - `OcrText::{fit, join, count}` (`"1 line"` / `"N lines"`, `\r\n` joining skipping blank lines).
9. **`logic/location.rs`** (`WeatherLocation.cs:20-24`):
   - `approximate(lat: f64, lon: f64) -> Option<WeatherPlace>` (finiteness, `|lat| <= 90`, `|lon| <= 180`, 0.1-deg rounding).
10. **`logic/power.rs`** (`Native.cs:254-262`):
    - `decode_power_status(ac_line: u8, battery_flag: u8, life_percent: u8) -> PowerState`.
11. **`logic/connectivity.rs`** (`Outage.cs:13-20`):
    - `has_internet(nlm_connectivity: i32) -> bool` (`(c & (0x40 | 0x400)) != 0`).
12. **`logic/drives.rs`** (`UsbDrives.cs:22-43`, `WindowsRemovableDrivesPlatform.cs:72-80`):
    - `drive_letters(unit_mask: u32) -> Vec<char>`, `is_plain_volume_change(dev_type: u32, flags: u16) -> bool` (`dev_type == 2 && (flags & 0x3) == 0`), `describe_drive(total, free)`.
13. **`logic/clipboard.rs` & `logic/store.rs`**:
    - `exe_stem(full_path: &str) -> &str` (handles `\` and `/`, strips `.exe` case-insensitively), `PidNameCache` 1-entry cache.
    - `matches_store_package_family(candidate: &str) -> bool` (case-insensitive check against `"HolmTeam.HolmforWindows_2jmhnt2pkv2gj"`).

---

## 4. Cross-Compilation & Non-Windows Stub Design

### 4.1 Compiling `holm-platform-windows` on Linux (`cargo test` / `cargo check`)
- **Non-Windows build (`#[cfg(not(target_os = "windows"))]`)**:
  - `src/logic/` compiles unconditionally on all targets, and `#[cfg(test)]` unit tests run under `cargo test -p holm-platform-windows` natively on Linux.
  - Provide a tiny `#[cfg(not(target_os = "windows"))] pub struct WindowsPlatformServices;` (or only export `WindowsPlatformServices` under `#[cfg(target_os = "windows")]` plus `pub mod logic;` unconditionally — recommend gating `WindowsPlatformServices` under `#[cfg(target_os = "windows")]` and optionally providing `pub fn is_supported() -> bool` so `holm-app` only constructs `WindowsPlatformServices` inside `#[cfg(target_os = "windows")]`, matching `Holm.App/App.axaml.cs:40`).
- **Windows cross-typechecking from Linux (`cargo check --target ...`)**:
  - Because `windows 0.62.2` / `windows-link 0.2.1` emits `#[link(..., kind = "raw-dylib", modifiers = "+verbatim")]`, **no Windows SDK `.lib` files or C headers are needed for `cargo check`**!
  - Adding `rustup target add x86_64-pc-windows-gnu` (or `x86_64-pc-windows-msvc`) allows CI/local developers on Linux to run `cargo check -p holm-platform-windows --target x86_64-pc-windows-gnu` (or `msvc`) immediately without `mingw-w64` or MSVC installed.
- **Full Windows binary linking (`cargo build --target ...`)**:
  - **MinGW (`x86_64-pc-windows-gnu`)**: Requires `mingw-w64` (`x86_64-w64-mingw32-gcc`) for CRT startup objects (`crt2.o`, `libmingwex.a`). Note one subtle GNU caveat: `raw-dylib` is supported by `rustc` + GNU `dlltool` (bundled in newer Rust / mingw-w64 binutils), though historically `x86_64-pc-windows-msvc` (via `cargo-xwin` on Linux or native `windows-latest` runner in `.github/workflows/*.yml`) is the primary tier-1 target for `windows 0.62` + WinRT.
  - **MSVC (`x86_64-pc-windows-msvc`)**: Works natively on `windows-latest` GitHub runners with zero extra setup, and from Linux via `cargo-xwin` (`clang` + `lld-link` + `xwin` CRT cache).
  - **C/SDK Pitfalls Avoided**:
    1. Dynamic loading (`LoadLibraryExW(..., LOAD_LIBRARY_SEARCH_SYSTEM32)`) of `winsqlite3.dll` and `mfsensorgroup.dll` prevents missing-DLL startup errors on older/stripped Windows builds and avoids `dlltool` import issues.
    2. Zero `-sys` C/C++ build scripts (`cc::Build`) anywhere in `holm-platform-windows`.
    3. `IPolicyConfig` uses `#[windows::core::interface]` directly in Rust without C++ headers.

---

## 5. Caveats
- **M3.1 Trait Signatures**: Exact Rust method signatures in `holm-platform` (currently being finalized in M3.1 Phase A) will determine minor adapter wrappers (e.g., callback closures vs `tokio::sync::watch`/`broadcast` channels, `&WindowHandle` vs `isize`/`HWND`). Every Windows mechanism above adapts cleanly to either callbacks or channels.
- **UI Thread vs Worker Message Loop**: In C#, Avalonia runs a Win32 message loop on the UI thread, so `WindowsCapsLockPlatform`, `WindowsMediaKeysPlatform`, `WindowsClipboardPlatform`, `WindowsHotKeyPlatform`, `WindowsForegroundPlatform`, and `HandyBridge` piggyback on it. In Rust (`holm-app`/`holm-ui`), if `winit` owns the UI loop on Windows, either install `SetWinEventHook` / `WH_KEYBOARD_LL` on the UI thread OR spin one dedicated low-overhead hidden-window Win32 message thread inside `holm-platform-windows` (recommended for `Clipboard`, `HotKey`, `Drives`, `Power`, and optionally hooks, since `WH_KEYBOARD_LL` and `SetWinEventHook(WINEVENT_OUTOFCONTEXT)` work cleanly on any thread with a `GetMessageW` loop and isolate hook latency from UI rendering!). Note: `HandyBridge` explicitly checks `on_ui_thread` in C# (`HandyBridge.cs:147`), which can be simplified if its hooks live on the dedicated Win32 message thread.
- **`Windows.Devices.Radios.Radio` on Desktop/CI**: Like C#, `Radio::RequestAccessAsync` can fail on headless/VM Windows without Bluetooth hardware; handle `Err` gracefully as `None`/`false` and log via `holm_core::diag`.
- **`windows 0.62` Feature Verification**: Exact `Win32_*` module layout was verified directly against `windows-sys 0.61.2` and `windows-link 0.2.1` in `~/.cargo/registry/src/`, and `windows 0.62` WinRT/MediaFoundation/`implement` features were verified via `docs.rs` / `windows-rs` documentation. Running `cargo check --target x86_64-pc-windows-gnu` after `rustup target add` in Phase B will provide compiler-level verification.

---

## 6. Conclusion
`crates/holm-platform-windows` should be structured into:
1. **`src/logic/` (unconditional, cross-OS)**: 13 pure-logic modules (`media_aumid`, `bluetooth`, `notifications`, `sensors`, `handy`, `input`, `audio`, `ocr`, `location`, `power`, `connectivity`, `drives`, `clipboard`/`store`) housing all non-OS parsing, bitmask decoding, formatting, regex/JSON/XML extraction, and state-machine logic with comprehensive `#[cfg(test)]` unit tests runnable on Linux.
2. **`src/win32/` & top-level service adapters (`#[cfg(target_os = "windows")]`)**: `WindowsPlatformServices` implementing all 23 `holm-platform` traits + `WindowsStoreInstance` + process utilities (`enable_eco_qos`, `trim_working_set`, `end_current_process`) backed exclusively by `windows = "0.62"` (`windows-core 0.62.2` + `raw-dylib`), plus dynamic `System32`-scoped `LoadLibraryExW` for `winsqlite3.dll` and `mfsensorgroup.dll`, and a dedicated hidden-window Win32 message-pump thread for `WM_DEVICECHANGE`, `WM_POWERBROADCAST`, `WM_CLIPBOARDUPDATE`, `WM_HOTKEY`, `WH_KEYBOARD_LL`, and `SetWinEventHook`.

---

## 7. Verification Method (For Phase B Implementation)
1. **Linux Pure-Logic & Compilation Check**:
   - `cargo test -p holm-platform-windows` (verifies non-Windows compilation and runs all `logic::*` unit tests on Linux).
2. **Windows Cross-Typecheck from Linux** (once `x86_64-pc-windows-gnu` or `x86_64-pc-windows-msvc` target is added):
   - `rustup target add x86_64-pc-windows-msvc` (or `x86_64-pc-windows-gnu`)
   - `cargo check -p holm-platform-windows --target x86_64-pc-windows-msvc`
3. **Windows Native Build & Integration Verification (CI `windows-latest` / Windows host)**:
   - `cargo test -p holm-platform-windows`
   - Golden DPAPI interop check: encrypt with `b"WinNotch friends key"` / `b"Holm account"` and verify round-trip + C#-generated DPAPI blob compatibility.
   - Golden `wpndatabase.db` SQLite + `-shm` 48-byte stamp test using a synthetic SQLite database on Windows.
4. **Invalidation Conditions**:
   - Any M3.1 change to `holm-platform` trait signatures or `WindowHandle` representation requires updating the trait adapter signatures in `notch_window.rs`, `screen.rs`, and `lib.rs`.
   - Any missing `windows 0.62` sub-feature discovered by `cargo check --target x86_64-pc-windows-msvc` should be added to `[target.'cfg(target_os = "windows")'.dependencies.windows].features`.
