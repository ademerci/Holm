# M3.1 Explorer Handoff — `crates/holm-platform` & Platform Dependency Blueprint

**Summary:** Inspected all 25 files in `Holm.Platform/`, workspace manifests (`Cargo.toml`, `Cargo.lock`, `crates/holm-core`), downstream C# usages, and `~/.cargo/registry/cache`. Produced the exact dependency manifests for `holm-platform`, `holm-platform-linux`, and `holm-platform-windows`, complete Rust signatures for all 25 traits (`23` `PlatformServices` interfaces + `UiDispatcher` + `ScreenGrabber`), all DTOs/enums, capability flags, `EventHub`/`Subscription` design, `raw-window-handle 0.6` `NativeWindow` abstraction, all `22` `No*` fallbacks, `UnixIdentityPlatform` (AES-256-GCM via `aws-lc-rs 1.19.0` + `0700`/`0600` non-symlink `secret.key` + `/etc/passwd` GECOS), pure helpers (`ClipboardFormats::judge`, `MediaKeysMath::step`, `AppCommand::current`), `holm-core` shared types, and unit test plan.

---

## 1. Observation

### 1.1 Workspace & Existing Cargo State
- `/home/m3m0ka/Documents/code/Holm/Cargo.toml:1-17`: `resolver = "3"`, `edition = "2024"`, `version = "2.4.2"`, `license = "MIT"`, members include `"crates/holm-core"`, `"crates/holm-platform"`, `"crates/holm-platform-linux"`, `"crates/holm-platform-windows"`, `"crates/holm-ui"`, `"crates/holm-app"`, `"crates/holm-tests"`, `"crates/holm-gif"`.
- `/home/m3m0ka/Documents/code/Holm/crates/holm-platform/Cargo.toml:1-7`, `holm-platform-linux/Cargo.toml:1-8`, `holm-platform-windows/Cargo.toml:1-8`: currently stub manifests (`holm-platform` has no deps yet; `holm-platform-{linux,windows}` depend only on `holm-platform`).
- `/home/m3m0ka/Documents/code/Holm/crates/holm-core/Cargo.toml:7-24` already pins and locks in `Cargo.lock`:
  - `aws-lc-rs = { version = "1.19.0", default-features = false, features = ["aws-lc-sys", "alloc"] }`
  - `jiff = { version = "0.2.41", features = ["serde"] }`
  - `rand = "0.10.4"`, `serde = "1.0.229"`, `serde_json = "1.0.154"`, `thiserror = "2.0.21"`, `tokio = "1.54.1"`, `tracing = "0.1.44"`
- **Cache check (`~/.cargo/registry/cache/index.crates.io-1949cf8c6b5b557f/`)**:
  - Present locally in cache: `aws-lc-rs-1.19.0`, `jiff-0.2.41`, `thiserror-2.0.21`, `tokio-1.54.1`, `tracing-0.1.44`, `zeroize-1.9.2`, `wayland-client-0.31.13`, `wayland-protocols-0.32.11`, `wayland-protocols-wlr-0.3.11`, `x11rb-0.13.2`, `libloading-0.8.9`, `inotify-0.11.1`, `notify-8.2.0`, `nix-0.32.0`, `rustix-1.1.6`, `windows-sys-0.61.2`, `windows-core-0.62.2`, `rusqlite-0.40.2`.
  - Present in index cache (`.cache/wi/nd/windows`): `windows` up to `0.62.2` (`0.62.2` verified latest on crates.io).
  - Verified latest via crates.io/docs.rs (not yet in `~/.cargo/registry/cache`, will fetch when Cargo resolves): `raw-window-handle = "0.6.2"`, `zbus = "6.5.0"` (pure-Rust D-Bus), `x11rb = "0.14.0"` (or cached `"0.13.2"`), `wayland-protocols-wlr = "0.3.12"` (or cached `"0.3.11"`).
- **Transitive `Cargo.lock` note**: `Cargo.lock:990,1097,1195` shows `ring 0.17.14` is currently pulled transitively by `quinn-proto 0.11.19` and `rustls-webpki 0.103.17` via `holm-core`'s `reqwest 0.13.5` (`rustls` feature). Neither `holm-platform` nor `holm-platform-{linux,windows}` will depend on `ring`, `once_cell`, `lazy_static`, `failure`, `time 0.1`, `openssl`, `native-tls`, `dbus-sys`, or `libpulse-sys`.

### 1.2 `Holm.Platform` C# Source Observations
All 25 files in `/home/m3m0ka/Documents/code/Holm/Holm.Platform/` were read completely:
- `Holm.Platform.csproj:3-8`: Zero project references (does NOT depend on `Holm.Core`), zero NuGet packages, pure `net10.0`.
- `IPlatformServices.cs:4-57`: `IPlatformServices` has **23** service properties. `NoPlatformServices` uses **22** `No*` fallback classes and `new UnixIdentityPlatform(Path.Combine(ApplicationData, "Holm"))` for `Identity`.
- Auxiliary interfaces: `IUiDispatcher.cs:9-13` (`CheckAccess`, `Post`), `IScreenPlatform.cs:39-43` (`IScreenGrabber : IDisposable` with `Grab()`).
- **Capability flags** (verified across files):
  - `IAppVolumePlatform.cs:19`: `bool Supported { get; }` (`NoAppVolumePlatform` => `false`)
  - `IAutostartPlatform.cs:10`: `bool CanChange { get; }` (`NoAutostartPlatform` => `false`)
  - `IScreenPlatform.cs:19`: `bool CanReadText { get; }` (`NoScreenPlatform` => `false`)
  - `IDictationPlatform.cs:18`: `bool ReportsListening { get; }` (`NoDictationPlatform` => `false`)
  - `INotificationsPlatform.cs:31`: `bool RetainsToastsAcrossRestarts => false;` (default `false`; `NoNotificationsPlatform` => `false`)
  - `IMediaKeysPlatform.cs:22`: `bool IsSupported { get; }` (`NoMediaKeysPlatform` => `false`)
  - `ILocationPlatform.cs:9`: `bool IsSupported { get; }` (`NoLocationPlatform` => `false`)
  - Note also `IConnectivityPlatform.cs:15` `bool? Online { get; }` (`NoConnectivityPlatform` => `null`) and `INotificationsPlatform.cs:30` `NotificationAccess Access { get; }` (`NoNotificationsPlatform` => `Unavailable`).
- **`IIdentityPlatform.cs:8-166`**:
  - `UnixIdentityPlatform(string folder)` sets `_keyFile = Path.Combine(folder, "secret.key")`.
  - Wire format (`Protect`, lines 34-45): `result[0] = 1` (1B version), `nonce` (12B random, `[1..13]`), `tag` (16B AES-GCM tag, `[13..29]`), `sealedData` (`ciphertext`, `[29..]`); `entropy` passed as AES-GCM AAD.
  - `Unprotect` (lines 47-54): checks `data.Length < 29 || data[0] != 1`, calls `Key(create: false)` (throws `"No key on this computer."` if missing), decrypts with `entropy` as AAD.
  - `Key(bool create)` (lines 56-107): guarded by `static readonly object KeyGate = new();`; if `_keyFile` exists calls `ReadVerifiedKey()` (checks `info.LinkTarget != null || (info.Attributes & FileAttributes.ReparsePoint) != 0` -> throws `"Key file must not be a symlink."`, on non-Windows checks `(mode & GroupOrOtherBits) != 0` -> throws `"Key file permissions are too broad."`, requires `key.Length == 32` -> else throws `"Key file is invalid."`). On create: ensures private dir `0700` (rejects symlink/reparse point dir -> `"Key directory must not be a symlink."`), generates 32 random bytes, writes to `.secret-<16 lowercase hex>.tmp` with `FileMode.CreateNew` + `0o600` + `Flush(flushToDisk: true)`, sets `0o600`, moves with `overwrite: false` (racing processes delete temp and call `ReadVerifiedKey()`).
  - `AccountName()` (lines 147-165): reads `/etc/passwd` line-by-line, splits on `':'`, checks `fields.Length > 4 && fields[0] == Environment.UserName`, extracts `fields[4].Split(',')[0].Trim()`, returns it if `full.Length > 0`, catches `IOException`/`UnauthorizedAccessException`, falls back to `Environment.UserName`. **Important**: `UnixIdentityPlatform.AccountName()` does NOT truncate to 40 chars (40-char truncation is only in `Holm.Platform.Windows/Native/Native.cs:197` `DisplayName()` and `FriendProfile.CleanText(..., FriendProfile.MaxName)` in `Holm.Core/FriendsService.cs:307`).
- **`aws-lc-rs-1.19.0/src/aead.rs:703-825`**: `LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key)?)` exposes `seal_in_place_separate_tag(nonce, Aad::from(entropy), &mut buf) -> Result<Tag, Unspecified>` and `open_in_place_separate_tag(nonce, Aad::from(entropy), tag, &mut buf) -> Result<&mut [u8], Unspecified>`.
- **Pure helpers in `Holm.Platform/`**:
  - `ClipboardFormats.Judge` (`IClipboardPlatform.cs:51-67`): `"ExcludeClipboardContentFromMonitorProcessing"` / `"x-kde-passwordManagerHint"` -> `ClipPrivacy.Private` (immediate return); `"Clipboard Viewer Ignore"` or `historyAllowed == false` -> `ClipPrivacy.Skip`; else `ClipPrivacy.Keep`. Verified by `Holm.Tests/ClipboardFormatsTests.cs:8-25`.
  - `MediaKeysMath.Step` (`IMediaKeysPlatform.cs:30-35`): `percent = (int)MathF.Round(Math.Clamp(level, 0, 1) * 100); percent = up ? (percent / 2 + 1) * 2 : (percent + 1) / 2 * 2 - 2; return Math.Clamp(percent, 0, 100) / 100f;`. Verified by `Holm.Tests/MediaKeysTests.cs:8-18`.
  - `AppCommand.Current` (`IAutostartPlatform.cs:24-35`): returns command-line argv to relaunch Holm (`[Environment.ProcessPath]`, or `[dotnet, entry_dll]` if hosted under `dotnet`).
  - `DeviceGlyphs` (`IDevicePlatform.cs:86-90`) & `AudioOutput` glyphs (`IAudioPlatform.cs:51`).
- **`Holm.Core` dependencies of backends**:
  - Already in `crates/holm-core`: `Diag::folder()`, `Diag::log()`, `LevelEnvelope`, `SecurityGuards::get_private_temp_directory()`, `SecurityGuards::create_private_temp_file()`, `SecurityGuards::is_safe_public_https_uri()`.
  - Not yet ported to `crates/holm-core`: `AppVolumeList` (`Holm.Core/AppVolumeList.cs`), `Messengers::all()` (`Holm.Core/Notify/Messengers.cs`), `NotificationBadges` (`Holm.Core/Notify/NotificationBadges.cs`), `SensorUse` (`Holm.Core/SensorUse.cs`, used internally by `WindowsSensorPlatform` before mapping to `SensorActivity`).

---

## 2. Logic Chain

1. **Crate dependency isolation**: Since `Holm.Platform.csproj` has zero references to `Holm.Core`, keeping `crates/holm-platform` independent of `crates/holm-core` avoids any coupling or circularity while matching `PROJECT.md` (`holm-core` and `holm-platform` as sibling foundational crates; `holm-platform-linux` and `holm-platform-windows` depend on both `holm-platform` and `holm-core`).
2. **Crypto choice (`aws-lc-rs 1.19.0`)**: `holm-core` already locks `aws-lc-rs 1.19.0` (`default-features = false, features = ["aws-lc-sys", "alloc"]`). Reusing `aws-lc-rs 1.19.0` + `zeroize 1.9.2` in `holm-platform` avoids pulling `ring`, `aes-gcm`, or duplicate crypto stacks, while `LessSafeKey::seal_in_place_separate_tag` / `open_in_place_separate_tag` match `[0x01][12B nonce][16B tag][ciphertext]` byte-for-byte.
3. **Dyn-compatible async & thread-safe events**: `PlatformServices` is injected as an `Arc` container of `Arc<dyn Trait>` across `holm-ui` and `holm-app`. Using `pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;` avoids `async-trait` proc-macros and keeps every trait `Send + Sync` and object-safe. C# `event Action...` translates cleanly to `EventHub<T>` (mutex-guarded `Vec<(u64, Arc<dyn Fn(&T) + Send + Sync>)>` returning an RAII `Subscription`) so backends never block on UI/Tokio tasks and never need Tokio broadcast channels in `holm-platform`.
4. **`raw-window-handle 0.6` surface bridge**: Because `raw_window_handle::WindowHandle<'_>` is lifetime-borrowed and Wayland's `zwlr_layer_shell_v1` needs the layer surface pointer alongside `wl_surface` + `wl_display`, defining an owned `NativeWindow` enum (`Wayland { display, surface, layer_surface }`, `X11 { window, visual_id }`, `Win32 { hwnd }`, `Headless`) with `TryFrom<raw_window_handle::RawWindowHandle>` / `DisplayHandle` covers `INotchWindowPlatform` (`make_overlay`, `set_hit_regions`, `set_keyboard`, `keep_on_top`) and `IScreenPlatform::hide_from_capture` cleanly on all backends.
5. **Non-overwriting atomic key install (`UnixIdentityPlatform`)**: `std::fs::rename` overwrites an existing destination on POSIX, violating `File.Move(temp, _keyFile, overwrite: false)`. Using `std::fs::hard_link(&temp, &self.key_file)` + `remove_file(&temp)` (handling `ErrorKind::AlreadyExists` by deleting `temp` and calling `read_verified_key()`) is POSIX-atomic and race-free; on filesystems/OSes where `hard_link` returns `Unsupported`, fallback to `renameat2(RENAME_NOREPLACE)` / Windows `MoveFileExW` (`flags = 0`).

---

## 3. Dependency Blueprint (`Cargo.toml`)

### 3.1 `crates/holm-platform/Cargo.toml`
```toml
[package]
name = "holm-platform"
version.workspace = true
edition.workspace = true
license.workspace = true

[dependencies]
aws-lc-rs = { version = "1.19.0", default-features = false, features = ["aws-lc-sys", "alloc"] }
jiff = "0.2.41"
raw-window-handle = "0.6.2"
thiserror = "2.0.21"
zeroize = "1.9.2"
```
- **Notes**:
  - `aws-lc-rs 1.19.0`, `jiff 0.2.41`, `thiserror 2.0.21`, `zeroize 1.9.2` are already in `Cargo.lock` and `~/.cargo/registry/cache`.
  - `raw-window-handle = "0.6.2"` is pure Rust, zero transitive dependencies, verified latest in `0.6.x` on crates.io (needs one-time crates.io fetch when Cargo resolves).
  - Zero `once_cell`, `lazy_static`, `ring`, `async-trait`, `tokio` (no runtime lock-in in the trait crate), `time 0.1`, or C headers.

### 3.2 `crates/holm-platform-linux/Cargo.toml`
```toml
[package]
name = "holm-platform-linux"
version.workspace = true
edition.workspace = true
license.workspace = true

[dependencies]
holm-core = { path = "../holm-core" }
holm-platform = { path = "../holm-platform" }
tracing = "0.1.44"

# Pure-Rust Linux protocols & runtime dlopen (no -dev C headers required)
base64 = "0.23.1"
image = { version = "0.25.10", default-features = false, features = ["png"] }
inotify = "0.11.1"
libloading = "0.8.9"
rustix = { version = "1.1.6", features = ["fs", "process", "thread"] }
tokio = { version = "1.54.1", features = ["rt-multi-thread", "sync", "time", "process", "net", "io-util"] }
wayland-client = "0.31.13"
wayland-protocols = { version = "0.32.11", features = ["client", "staging", "unstable"] }
wayland-protocols-wlr = { version = "0.3.11", features = ["client"] }
x11rb = { version = "0.13.2", features = ["shape", "xfixes", "randr", "xkb", "xinput", "allow-unsafe-code"] }
zbus = { version = "6.5.0", default-features = false, features = ["tokio"] }
```
- **Verification**:
  - `wayland-client 0.31.13`, `wayland-protocols 0.32.11`, `wayland-protocols-wlr 0.3.11` (all in `~/.cargo/registry/cache`; `0.3.12` is latest on crates.io — `0.3.11` works offline/cached; pure-Rust wire backend unless `wayland-sys` is enabled, so do NOT enable `wayland-sys`).
  - `x11rb 0.13.2` (in `~/.cargo/registry/cache`; `0.14.0` latest on crates.io): 100% pure-Rust X11 protocol over Unix socket; `allow-unsafe-code` only if wrapping raw `xcb_connection_t` is ever needed, otherwise pure safe Rust (`shape`, `xfixes`, `randr`, `xkb`, `xinput`). Zero `libx11-dev`.
  - `libloading 0.8.9` (cached): runtime `dlopen("libpulse.so.0")` (and optional `libc::malloc_trim` / `libwayland-client.so` only if needed for `NativeWindow` raw pointers). Zero `libpulse-dev`.
  - `zbus 6.5.0` (verified latest on crates.io, pure-Rust D-Bus; `tokio` feature avoids `async-io`/`smol` duplicate runtime). Zero `libdbus-1-dev`.
  - `inotify 0.11.1` (cached), `rustix 1.1.6` (cached, for `statx(AT_SYMLINK_NOFOLLOW)`), `image 0.25.10` (cached, `png` only for decoding portal/grim screenshots without `skia-safe` or `libpng-dev`).

### 3.3 `crates/holm-platform-windows/Cargo.toml`
```toml
[package]
name = "holm-platform-windows"
version.workspace = true
edition.workspace = true
license.workspace = true

[dependencies]
holm-core = { path = "../holm-core" }
holm-platform = { path = "../holm-platform" }
jiff = "0.2.41"
tokio = { version = "1.54.1", features = ["rt-multi-thread", "sync", "time"] }
tracing = "0.1.44"

[target.'cfg(target_os = "windows")'.dependencies]
libloading = "0.8.9"
windows-sys = { version = "0.61.2", features = [
    "Win32_Foundation",
    "Win32_Graphics_Gdi",
    "Win32_Media_Audio",
    "Win32_Media_Multimedia",
    "Win32_Security_Cryptography",
    "Win32_Storage_FileSystem",
    "Win32_System_Com",
    "Win32_System_LibraryLoader",
    "Win32_System_Power",
    "Win32_System_ProcessStatus",
    "Win32_System_Threading",
    "Win32_UI_Input_KeyboardAndMouse",
    "Win32_UI_Shell",
    "Win32_UI_WindowsAndMessaging",
] }
windows = { version = "0.62.2", features = [
    "Devices_Geolocation",
    "Devices_Radios",
    "Foundation_Collections",
    "Graphics_Imaging",
    "Media_Control",
    "Media_Ocr",
    "Networking_Connectivity",
    "Storage_Streams",
    "UI_Notifications_Management",
    "Win32_Media_Audio",
    "Win32_Media_Audio_Endpoints",
    "Win32_Networking_NetworkListManager",
    "Win32_Security_Credentials",
    "Win32_System_Com",
    "Win32_System_WinRT",
] }
```
- **Verification**:
  - `windows 0.62.2` (verified latest on crates.io & in `.cache/wi/nd/windows`), `windows-core 0.62.2` (cached), `windows-sys 0.61.2` (cached). Zero `winapi`.
  - Pure-logic modules (e.g., `ConsentStore` parser, `BluetoothBattery` HID/BTH parser, `NotificationBadges` stamp/SQLite query logic, `WpnDatabase` reader tests) live outside `#[cfg(target_os = "windows")]` so `cargo test` on Linux tests them too.
  - `winsqlite3.dll` loaded via `libloading 0.8.9` (`LOAD_LIBRARY_SEARCH_SYSTEM32` via `windows-sys` or `Library::new`) — zero bundled `libsqlite3-sys` C compilation on Windows.

---

## 4. `crates/holm-platform` Complete Rust Blueprint

### 4.1 Module Layout
```text
crates/holm-platform/src/
├── lib.rs              # Re-exports, BoxFuture, PlatformServices, NoPlatformServices, Subscription/EventHub
├── window.rs           # NativeWindow (raw-window-handle 0.6), HitRect, NotchWindowPlatform, NoNotchWindowPlatform, UiDispatcher
├── media.rs            # MediaState, MediaTimeline, MediaPlatform, NoMediaPlatform
├── audio.rs            # AudioOutput, AudioPlatform, NoAudioPlatform, AppVolumeEntry, AppIcon, AppVolumePlatform, NoAppVolumePlatform
├── device.rs           # PowerState, PowerPlatform, BluetoothDeviceState, PairedDevice, BluetoothPlatform, DeviceGlyphs, NoPowerPlatform, NoBluetoothPlatform
├── system.rs           # AutostartPlatform, NoAutostartPlatform, AppCommand, ShellPlatform, NoShellPlatform, ConnectivityPlatform, NetworkLinkInfo, NoConnectivityPlatform, RemovableDrive, RemovableDrivesPlatform, NoRemovableDrivesPlatform, SoundPlatform, NoSoundPlatform
├── input.rs            # ClipPrivacy, ClipboardFormats, ClipboardPlatform, NoClipboardPlatform, CapsLockPlatform, NoCapsLockPlatform, HotKeyPlatform, NoHotKeyPlatform, ClickAwayPlatform, NoClickAwayPlatform, MediaKey, MediaKeysMath, MediaKeysPlatform, NoMediaKeysPlatform
├── screen.rs           # ScreenImage, ScreenGrabber, ScreenPlatform, NoScreenPlatform, ForegroundWindow, ForegroundPlatform, NoForegroundPlatform
├── sensors.rs          # SensorActivity, SensorPlatform, NoSensorPlatform, NotificationAccess, SystemNotification, NotificationSnapshot, NotificationsPlatform, NoNotificationsPlatform
├── extras.rs           # DictationPlatform, NoDictationPlatform, ApproximateLocation, LocationPlatform, NoLocationPlatform
└── identity.rs         # IdentityError, IdentityPlatform, UnixIdentityPlatform
```

### 4.2 Core Concurrency, Async & Event Primitives (`lib.rs`)
```rust
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// RAII token returned when subscribing to a platform event. Dropping unsubscribes automatically.
pub struct Subscription {
    unsub: Option<Box<dyn FnOnce() + Send + Sync>>,
}

impl Subscription {
    pub fn empty() -> Self {
        Self { unsub: None }
    }

    pub fn from_fn(f: impl FnOnce() + Send + Sync + 'static) -> Self {
        Self { unsub: Some(Box::new(f)) }
    }

    /// Keeps the subscription alive for the lifetime of the service (equivalent to `+=` without `-=`).
    pub fn detach(mut self) {
        self.unsub = None;
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(f) = self.unsub.take() {
            f();
        }
    }
}

/// Thread-safe multicast event hub mirroring C# `event Action<T>?`.
pub struct EventHub<T: Clone + Send + 'static> {
    inner: Arc<Mutex<(u64, Vec<(u64, Arc<dyn Fn(&T) + Send + Sync>)>)>>,
}

impl<T: Clone + Send + 'static> Default for EventHub<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Clone + Send + 'static> EventHub<T> {
    pub fn new() -> Self {
        Self { inner: Arc::new(Mutex::new((0, Vec::new()))) }
    }

    pub fn subscribe(&self, cb: Arc<dyn Fn(&T) + Send + Sync>) -> Subscription {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.0 += 1;
        let id = guard.0;
        guard.1.push((id, cb));
        let weak = Arc::downgrade(&self.inner);
        Subscription::from_fn(move || {
            if let Some(arc) = weak.upgrade() {
                let mut g = arc.lock().unwrap_or_else(|e| e.into_inner());
                g.1.retain(|(entry_id, _)| *entry_id != id);
            }
        })
    }

    pub fn emit(&self, value: &T) {
        let listeners: Vec<Arc<dyn Fn(&T) + Send + Sync>> = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.1.iter().map(|(_, cb)| Arc::clone(cb)).collect()
        };
        for cb in listeners {
            cb(value);
        }
    }
}
```
- **Why `EventHub<T>` + `Subscription`?**
  - Non-blocking on any thread (`"raised on any thread"` in C# docstrings).
  - Cleanly handles `No*` fallbacks: `No*` traits return `Subscription::empty()` without allocating listeners.
  - Cloning the `Vec<Arc<...>>` before invoking callbacks guarantees no deadlock if a callback unsubscribes or calls back into the platform service.

### 4.3 `raw-window-handle 0.6` Surface Abstraction (`window.rs`)
```rust
use std::num::{NonZeroIsize, NonZeroU32};
use std::ptr::NonNull;
use std::ffi::c_void;
use raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
    WaylandDisplayHandle, WaylandWindowHandle, Win32WindowHandle, XcbWindowHandle,
    XlibWindowHandle,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HitRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Owned, Send+Sync-safe native window reference bridging `raw-window-handle 0.6`
/// across Wayland (`wl_surface` + optional `zwlr_layer_surface_v1`), X11 (`Window`), Win32 (`HWND`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeWindow {
    Wayland {
        display: usize,               // *mut wl_display
        surface: usize,               // *mut wl_surface
        layer_surface: Option<usize>, // *mut zwlr_layer_surface_v1 (or internal surface id)
    },
    X11 {
        window: NonZeroU32,           // X11 Window XID (Xlib c_ulong fits u32 XID; XCB xcb_window_t is u32)
        visual_id: Option<u32>,
    },
    Win32 {
        hwnd: NonZeroIsize,           // HWND
        hinstance: Option<NonZeroIsize>,
    },
    Headless,
}

// Note: NativeWindow stores raw IDs/pointer addresses as integers so it is Send + Sync;
// backends convert back to pointers only on the owning UI/compositor thread.
```
- **Interoperability methods on `NativeWindow`**:
  - `pub fn from_rwh(window: &impl HasWindowHandle, display: Option<&impl HasDisplayHandle>) -> Option<Self>`
    - `RawWindowHandle::Win32(h)` => `NativeWindow::Win32 { hwnd: h.hwnd, hinstance: h.hinstance }`
    - `RawWindowHandle::Xlib(h)` => `NonZeroU32::new(h.window as u32).map(|w| NativeWindow::X11 { window: w, visual_id: (h.visual_id != 0).then_some(h.visual_id as u32) })`
    - `RawWindowHandle::Xcb(h)` => `NativeWindow::X11 { window: h.window, visual_id: h.visual_id.map(|v| v.get()) }`
    - `RawWindowHandle::Wayland(h)` => extracts `surface: h.surface.as_ptr() as usize`, and `display` from `RawDisplayHandle::Wayland(d) => d.display.as_ptr() as usize` (returns `None` if Wayland display handle missing).
  - `pub fn with_wayland_layer_surface(self, layer_surface: NonNull<c_void>) -> Self`
  - `pub fn to_raw_window_handle(&self) -> Option<RawWindowHandle>` (constructs `Win32WindowHandle`, `XcbWindowHandle` / `XlibWindowHandle`, or `WaylandWindowHandle`)
  - `pub fn to_raw_display_handle(&self) -> Option<RawDisplayHandle>` (constructs `WaylandDisplayHandle` for Wayland; `WindowsDisplayHandle` for Win32)

### 4.4 All 25 Trait Signatures, DTOs, Capability Flags & 22 `No*` Fallbacks

#### A. `UiDispatcher` (`window.rs`)
```rust
pub trait UiDispatcher: Send + Sync {
    fn check_access(&self) -> bool;
    fn post(&self, action: Box<dyn FnOnce() + Send>);
}
```

#### B. `NotchWindowPlatform` + `NoNotchWindowPlatform` (`window.rs`)
```rust
/// RAII guard for `begin_animation_timing`; dropping restores normal OS timer resolution.
pub trait AnimationTimingLease: Send + Sync {}

pub trait NotchWindowPlatform: Send + Sync {
    fn make_overlay(&self, window: NativeWindow);
    fn set_hit_region(&self, window: NativeWindow, x: i32, y: i32, width: i32, height: i32);
    fn set_hit_regions(&self, window: NativeWindow, rects: &[HitRect]) {
        if let Some(first) = rects.first() {
            self.set_hit_region(window, first.x, first.y, first.width, first.height);
        }
    }
    fn set_rounded_window_region(&self, _window: NativeWindow, _radius: i32) {}
    fn set_keyboard(&self, window: NativeWindow, take: bool);
    fn keep_on_top(&self, _window: NativeWindow) {}
    fn begin_animation_timing(&self) -> Option<Box<dyn AnimationTimingLease>> { None }
    fn trim_memory(&self) {}
}

pub struct NoNotchWindowPlatform;
impl NotchWindowPlatform for NoNotchWindowPlatform {
    fn make_overlay(&self, _window: NativeWindow) {}
    fn set_hit_region(&self, _window: NativeWindow, _x: i32, _y: i32, _w: i32, _h: i32) {}
    fn set_keyboard(&self, _window: NativeWindow, _take: bool) {}
}
```

#### C. `MediaPlatform` + `NoMediaPlatform` (`media.rs`)
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaTimeline {
    pub position_ms: i64,     // or jiff::SignedDuration
    pub duration_ms: i64,
    pub stamp: jiff::Timestamp,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaState {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app: String,
    pub app_id: String,
    pub is_playing: bool,
    pub shuffle: Option<bool>,
    pub repeat: Option<i32>, // 0 off, 1 repeat one, 2 repeat all
    pub can_shuffle: bool,
    pub can_repeat: bool,
    pub can_seek: bool,
    pub can_previous: bool,
    pub can_next: bool,
    pub can_play_pause: bool,
    pub rate: f64,           // default 1.0
    pub timeline: Option<MediaTimeline>,
}
impl Default for MediaState { /* rate: 1.0, strings empty, bools false, options None */ }

pub trait MediaPlatform: Send + Sync {
    /// Argument is `false` when only a timeline moved.
    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription;
    fn start_async(&self) -> BoxFuture<'_, ()>;
    fn read_async(&self) -> BoxFuture<'_, Option<MediaState>>;
    fn read_timeline(&self) -> Option<MediaTimeline>;
    fn read_cover_async(&self) -> BoxFuture<'_, Option<Vec<u8>>>;
    fn play_pause(&self);
    fn play(&self);
    fn pause(&self);
    fn next(&self);
    fn previous(&self);
    fn seek(&self, position_ms: i64);
    fn set_shuffle(&self, on: bool);
    fn set_repeat(&self, mode: i32);
}

pub struct NoMediaPlatform; // all no-op, start -> ready(()), read/cover -> None, subscribe -> empty
```
*(Note: using `jiff::SignedDuration` for `position`/`duration` & `seek(jiff::SignedDuration)` is even cleaner and type-safe since `jiff 0.2.41` is already in `Cargo.lock`!)*

#### D. `AudioPlatform` + `NoAudioPlatform` (`audio.rs`)
```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioOutput {
    pub id: String,
    pub name: String,
    pub glyph: String,
}
impl AudioOutput {
    pub const SPEAKERS: &'static str = "\u{E7F5}";
    pub const HEADPHONES: &'static str = "\u{E7F6}";
    pub const HEADSET: &'static str = "\u{E95B}";
    pub const DISPLAY: &'static str = "\u{E7F4}";
}

pub trait AudioPlatform: Send + Sync {
    fn subscribe_volume_changed(&self, cb: Arc<dyn Fn(f32, bool) + Send + Sync>) -> Subscription;
    fn subscribe_default_device_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn start(&self);
    fn stop(&self);
    fn try_get_volume(&self) -> Option<(f32, bool)>;
    fn set_volume(&self, level: f32);
    fn set_mute(&self, mute: bool);
    fn toggle_mute(&self);
    fn start_meter(&self);
    fn stop_meter(&self);
    fn meter_working(&self) -> bool;
    fn meter_bar(&self, bar: usize, bars: usize) -> f32;
    fn outputs(&self) -> (Vec<AudioOutput>, Option<String>);
    fn set_default_output(&self, id: &str) -> bool;
}

pub struct NoAudioPlatform; // try_get_volume -> None, meter_working -> false, meter_bar -> 0.0, outputs -> (vec![], None), set_default_output -> false
```

#### E. `AppVolumePlatform` + `NoAppVolumePlatform` (`audio.rs`)
```rust
#[derive(Debug, Clone, PartialEq)]
pub struct AppVolumeEntry {
    pub key: String,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
    pub playing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppIcon {
    File(String),
    Pixels(ScreenImage),
}

pub trait AppVolumePlatform: Send + Sync {
    fn supported(&self) -> bool;
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn start(&self);
    fn stop(&self);
    fn read(&self) -> Vec<AppVolumeEntry>;
    fn set_volume(&self, key: &str, level: f32);
    fn set_mute(&self, key: &str, mute: bool);
    fn icon_of(&self, key: &str) -> Option<AppIcon>;
}

pub struct NoAppVolumePlatform; // supported -> false, read -> vec![], icon_of -> None
```

#### F. `PowerPlatform`, `BluetoothPlatform`, `DeviceGlyphs` + `No*` (`device.rs`)
```rust
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PowerState {
    pub has_battery: bool,
    pub percent: i32,
    pub on_ac: bool,
    pub charging: bool,
}

pub trait PowerPlatform: Send + Sync {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn subscribe_sleeping(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription;
    fn start(&self);
    fn stop(&self);
    fn read(&self) -> PowerState;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothDeviceState {
    pub address: String,
    pub name: String,
    pub glyph: String,
    pub battery: i32,
    pub is_connected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    pub glyph: String,
    pub connected: bool,
    pub battery: i32,
    pub can_connect: bool,
}

pub struct DeviceGlyphs;
impl DeviceGlyphs {
    pub const HEADPHONES: &'static str = "\u{E7F6}";
    pub const MOUSE: &'static str = "\u{E962}";
    pub const KEYBOARD: &'static str = "\u{E965}";
    pub const CONTROLLER: &'static str = "\u{E7FC}";
    pub const PEN: &'static str = "\u{EDC6}";
    pub const PHONE: &'static str = "\u{E8EA}";
    pub const COMPUTER: &'static str = "\u{E7F8}";
    pub const OTHER: &'static str = "\u{E702}";
}

pub trait BluetoothPlatform: Send + Sync {
    fn scan_batteries(&self) -> Vec<BluetoothDeviceState>;
    fn radio_async(&self) -> BoxFuture<'_, Option<bool>>;
    fn set_radio_async(&self, on: bool) -> BoxFuture<'_, bool>;
    fn paired(&self) -> Vec<PairedDevice>;
    fn set_connected(&self, id: &str, connect: bool) -> bool;
    fn settings_link(&self) -> Option<&str>;
}

pub struct NoPowerPlatform;     // read -> PowerState::default()
pub struct NoBluetoothPlatform; // scan_batteries/paired -> vec![], radio_async -> None, set_radio_async -> false, set_connected -> false, settings_link -> None
```

#### G. `AutostartPlatform`, `AppCommand`, `ShellPlatform`, `ConnectivityPlatform`, `RemovableDrivesPlatform`, `SoundPlatform` + `No*` (`system.rs`)
```rust
pub trait AutostartPlatform: Send + Sync {
    fn can_change(&self) -> bool;
    fn is_enabled(&self) -> bool;
    fn set(&self, enabled: bool);
}
pub struct NoAutostartPlatform; // can_change -> false, is_enabled -> false

pub struct AppCommand;
impl AppCommand {
    /// Returns `[current_exe_path]` (or empty string element if unavailable, matching C#).
    pub fn current() -> Vec<String> {
        let exe = std::env::current_exe()
            .ok()
            .and_then(|p| p.into_os_string().into_string().ok())
            .unwrap_or_default();
        vec![exe]
    }
}

pub trait ShellPlatform: Send + Sync {
    fn downloads_folder(&self) -> PathBuf;
    fn open(&self, path: &Path);
    fn open_app(&self, app_id: &str) -> bool;
    fn reveal(&self, path: &Path);
    fn system_drive(&self) -> String;
    fn open_storage(&self);
    fn screenshots_folder(&self) -> Option<PathBuf>;
    fn is_screenshot(&self, path: &Path) -> bool;
}
pub struct NoShellPlatform; // downloads_folder -> home_dir().join("Downloads"), open_app -> false, system_drive -> "/", screenshots_folder -> None, is_screenshot -> false

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkLinkInfo {
    pub is_wifi: bool,
    pub ssid: Option<String>,
    pub signal_bars: Option<i32>,
    pub link_bits_per_second: u64,
    pub adapter_id: Option<String>,
}

pub trait ConnectivityPlatform: Send + Sync {
    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription;
    fn online(&self) -> Option<bool>;
    fn start(&self);
    fn stop(&self);
    fn current_link(&self) -> Option<NetworkLinkInfo>;
}
pub struct NoConnectivityPlatform; // online -> None, current_link -> None

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovableDrive {
    pub id: String,
    pub name: String,
    pub root: String,
    pub total: i64,
    pub free: i64,
}

pub trait RemovableDrivesPlatform: Send + Sync {
    fn subscribe_arrived(&self, cb: Arc<dyn Fn(&RemovableDrive) + Send + Sync>) -> Subscription;
    fn subscribe_removed(&self, cb: Arc<dyn Fn(&str) + Send + Sync>) -> Subscription;
    fn start(&self);
    fn stop(&self);
    fn present(&self) -> Vec<RemovableDrive>;
    /// `None` when safe to remove, else `Some(reason)`.
    fn eject(&self, id: &str) -> Option<String>;
}
pub struct NoRemovableDrivesPlatform; // present -> vec![], eject -> Some("Not supported here".into())

pub trait SoundPlatform: Send + Sync {
    fn play_alarm(&self);
    fn play_wav(&self, wav: &[u8]);
}
pub struct NoSoundPlatform; // no-op
```

#### H. `ClipboardPlatform`, `ClipboardFormats`, `CapsLockPlatform`, `HotKeyPlatform`, `ClickAwayPlatform`, `MediaKeysPlatform`, `MediaKeysMath` + `No*` (`input.rs`)
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipPrivacy {
    Keep,
    Skip,
    Private,
}

pub struct ClipboardFormats;
impl ClipboardFormats {
    pub fn judge<'a, I>(formats: I, history_allowed: Option<bool>) -> ClipPrivacy
    where
        I: IntoIterator<Item = &'a str>,
    {
        let mut skip = history_allowed == Some(false);
        for format in formats {
            match format {
                "ExcludeClipboardContentFromMonitorProcessing" | "x-kde-passwordManagerHint" => {
                    return ClipPrivacy::Private;
                }
                "Clipboard Viewer Ignore" => skip = true,
                _ => {}
            }
        }
        if skip { ClipPrivacy::Skip } else { ClipPrivacy::Keep }
    }
}

pub trait ClipboardPlatform: Send + Sync {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn start(&self);
    fn stop(&self);
    fn owner_process(&self) -> Option<String> { None }
}
pub struct NoClipboardPlatform;

pub trait CapsLockPlatform: Send + Sync {
    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription;
    fn start(&self);
    fn stop(&self);
}
pub struct NoCapsLockPlatform;

pub trait HotKeyPlatform: Send + Sync {
    fn subscribe_pressed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn start(&self) -> bool;
    fn stop(&self);
}
pub struct NoHotKeyPlatform; // start -> false

pub trait ClickAwayPlatform: Send + Sync {
    fn subscribe_clicked_elsewhere(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn watch(&self, on: bool);
}
pub struct NoClickAwayPlatform;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKey {
    VolumeMute,
    VolumeDown,
    VolumeUp,
    NextTrack,
    PreviousTrack,
    StopMedia,
    PlayPause,
}

pub struct MediaKeysMath;
impl MediaKeysMath {
    pub fn step(level: f32, up: bool) -> f32 {
        let clamped = if level.is_finite() { level.clamp(0.0, 1.0) } else { 0.0 };
        let percent = (clamped * 100.0).round() as i32;
        let next = if up {
            (percent / 2 + 1) * 2
        } else {
            (percent + 1) / 2 * 2 - 2
        };
        (next.clamp(0, 100) as f32) / 100.0
    }
}

pub trait MediaKeysPlatform: Send + Sync {
    fn is_supported(&self) -> bool;
    fn start(
        &self,
        takes: Arc<dyn Fn(MediaKey) -> bool + Send + Sync>,
        press: Arc<dyn Fn(MediaKey) + Send + Sync>,
    ) -> bool;
    fn stop(&self);
}
pub struct NoMediaKeysPlatform; // is_supported -> false, start -> false
```

#### I. `ScreenPlatform`, `ScreenGrabber`, `ForegroundPlatform` + `No*` (`screen.rs`)
```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenImage {
    pub width: i32,
    pub height: i32,
    pub bgra: Vec<u8>,
}

pub trait ScreenGrabber: Send + Sync {
    fn grab(&mut self) -> Option<ScreenImage>;
}

pub trait ScreenPlatform: Send + Sync {
    fn capture_async(&self, x: i32, y: i32, width: i32, height: i32) -> BoxFuture<'_, Option<ScreenImage>>;
    fn can_read_text(&self) -> bool;
    fn read_text_async(&self, path: &Path) -> BoxFuture<'_, Option<String>>;
    fn open_grabber(
        &self,
        x: i32,
        y: i32,
        area_width: i32,
        area_height: i32,
        width: i32,
        height: i32,
    ) -> Option<Box<dyn ScreenGrabber>>;
    fn hide_from_capture(&self, window: NativeWindow, hide: bool) -> bool;
}
pub struct NoScreenPlatform; // capture -> None, can_read_text -> false, read_text -> None, open_grabber -> None, hide_from_capture -> false

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ForegroundWindow {
    pub fullscreen: bool,
    pub process_name: String,
    pub maximized: bool,
}

pub trait ForegroundPlatform: Send + Sync {
    fn read(&self, x: i32, y: i32, width: i32, height: i32) -> ForegroundWindow;
    fn watch_changes(&self, _changed: Arc<dyn Fn() + Send + Sync>) {}
}
pub struct NoForegroundPlatform; // read -> ForegroundWindow::default()
```

#### J. `SensorPlatform`, `NotificationsPlatform` + `No*` (`sensors.rs`)
```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SensorActivity {
    pub camera: bool,
    pub name: String,
    pub key: String,
    pub since: jiff::Timestamp,
}

pub trait SensorPlatform: Send + Sync {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn start(&self);
    fn stop(&self);
    fn in_use(&self) -> Vec<SensorActivity>;
    fn try_get_microphone_mute(&self) -> Option<bool>;
    fn set_microphone_mute(&self, mute: bool);
}
pub struct NoSensorPlatform; // in_use -> vec![], try_get_microphone_mute -> None

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationAccess {
    Off,
    Allowed,
    Denied,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemNotification {
    pub id: u32,
    pub app_id: Option<String>,
    pub app_name: Option<String>,
    pub lines: Vec<String>,
    pub time: jiff::Timestamp,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotificationSnapshot {
    pub toasts: Option<Vec<SystemNotification>>,
    pub badges: Option<std::collections::HashMap<String, String>>,
    pub revisions: Option<std::collections::HashMap<String, String>>,
}

pub trait NotificationsPlatform: Send + Sync {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn access(&self) -> NotificationAccess;
    fn retains_toasts_across_restarts(&self) -> bool { false }
    fn start_async(&self, ask: bool) -> BoxFuture<'_, ()>;
    fn stop(&self);
    fn read_async(&self) -> BoxFuture<'_, NotificationSnapshot>;
    fn logo_of(&self, app_id: &str) -> Option<Vec<u8>>;
    fn access_hint(&self) -> Option<String>;
    fn open_access_settings(&self);
}
pub struct NoNotificationsPlatform; // access -> Unavailable, retains -> false, read_async -> default(), logo_of/access_hint -> None
```

#### K. `DictationPlatform`, `LocationPlatform` + `No*` (`extras.rs`)
```rust
pub trait DictationPlatform: Send + Sync {
    fn find_handy(&self) -> Option<String>;
    fn reports_listening(&self) -> bool;
    fn subscribe_listening_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription;
    /// `ticker_factory` registers a 1s periodic callback and returns a cancel/toggle handle (`Fn(bool)` or `Subscription`).
    fn start(
        &self,
        dispatcher: Arc<dyn UiDispatcher>,
        ticker_factory: Box<dyn Fn(Box<dyn Fn() + Send + Sync>) -> Box<dyn Fn(bool) + Send + Sync> + Send + Sync>,
    );
    fn stop(&self);
    fn overlay_off(&self) -> bool;
    fn launch(&self, program: &str);
    fn install_async(&self) -> BoxFuture<'_, bool>;
}
pub struct NoDictationPlatform; // find_handy -> None, reports_listening -> false, overlay_off -> false, install_async -> false

#[derive(Debug, Clone, PartialEq)]
pub struct ApproximateLocation {
    pub label: String,
    pub latitude: f64,
    pub longitude: f64,
}

pub trait LocationPlatform: Send + Sync {
    fn is_supported(&self) -> bool;
    fn try_get_approximate_async(&self) -> BoxFuture<'_, Option<ApproximateLocation>>;
}
pub struct NoLocationPlatform; // is_supported -> false, try_get_approximate_async -> None
```
*(Note: for `install_async`, pass a cancellation token `tokio::sync::watch::Receiver<bool>` or `Arc<AtomicBool>` if caller cancellation is needed without tying `holm-platform` to `tokio_util::sync::CancellationToken`!)*

#### L. `PlatformServices` & `NoPlatformServices` (`lib.rs`)
```rust
pub struct PlatformServices {
    pub notch_window: Arc<dyn NotchWindowPlatform>,
    pub media: Arc<dyn MediaPlatform>,
    pub audio: Arc<dyn AudioPlatform>,
    pub power: Arc<dyn PowerPlatform>,
    pub bluetooth: Arc<dyn BluetoothPlatform>,
    pub autostart: Arc<dyn AutostartPlatform>,
    pub clipboard: Arc<dyn ClipboardPlatform>,
    pub screen: Arc<dyn ScreenPlatform>,
    pub app_volumes: Arc<dyn AppVolumePlatform>,
    pub shell: Arc<dyn ShellPlatform>,
    pub connectivity: Arc<dyn ConnectivityPlatform>,
    pub caps_lock: Arc<dyn CapsLockPlatform>,
    pub hot_key: Arc<dyn HotKeyPlatform>,
    pub drives: Arc<dyn RemovableDrivesPlatform>,
    pub click_away: Arc<dyn ClickAwayPlatform>,
    pub foreground: Arc<dyn ForegroundPlatform>,
    pub sensors: Arc<dyn SensorPlatform>,
    pub notifications: Arc<dyn NotificationsPlatform>,
    pub identity: Arc<dyn IdentityPlatform>,
    pub dictation: Arc<dyn DictationPlatform>,
    pub media_keys: Arc<dyn MediaKeysPlatform>,
    pub location: Arc<dyn LocationPlatform>,
    pub sound: Arc<dyn SoundPlatform>,
}

impl PlatformServices {
    /// Equivalent of `NoPlatformServices`: all 22 `No*` fallbacks + `UnixIdentityPlatform(<config_root>/Holm)`.
    pub fn none() -> Self { /* ... */ }
}
```

---

## 5. `UnixIdentityPlatform` Exact Blueprint (`identity.rs`)

Matches `Holm.Platform/IIdentityPlatform.cs:8-166` line-by-line:

```rust
#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("{0}")]
    Crypto(&'static str),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub trait IdentityPlatform: Send + Sync {
    fn protect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, IdentityError>;
    fn unprotect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, IdentityError>;
    fn account_name(&self) -> String;
}
```
1. **Wire format**:
   - `protect`:
     1. Obtain 32-byte key via `load_or_create_key(true)`.
     2. Generate 12-byte nonce via `aws_lc_rs::rand::fill(&mut nonce)`.
     3. Build `LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &*key)?)`.
     4. Copy `data` into `sealed_buf`, call `key.seal_in_place_separate_tag(Nonce::assume_unique_for_key(nonce), Aad::from(entropy), &mut sealed_buf)` -> 16-byte `Tag`.
     5. Return `[0x01] || nonce[12] || tag[16] || sealed_buf`.
   - `unprotect`:
     1. If `data.len() < 29 || data[0] != 0x01`, return `Err(IdentityError::Crypto("Not sealed here."))`.
     2. Obtain 32-byte key via `load_or_create_key(false)` (if missing: `Err(IdentityError::Crypto("No key on this computer."))`).
     3. Slice `nonce = &data[1..13]`, `tag = &data[13..29]`, `ct = &data[29..]`.
     4. Copy `ct` into `plain`, call `key.open_in_place_separate_tag(Nonce::try_assume_unique_for_key(nonce)?, Aad::from(entropy), tag, &mut plain)?`.
     5. Return `plain`.
2. **Key file lifecycle (`<folder>/secret.key`)**:
   - Process-wide mutex `static KEY_GATE: Mutex<()> = Mutex::new(());`.
   - `read_verified_key()`:
     - Use `fs::symlink_metadata(&self.key_file)` (never follows symlinks).
     - Reject if `meta.file_type().is_symlink()` (and on Windows `(meta.file_attributes() & 0x0400) != 0` reparse point) -> `"Key file must not be a symlink."`.
     - On Unix: check `(meta.permissions().mode() & 0o077) != 0` -> `"Key file permissions are too broad."`.
     - Read bytes (wrap in `zeroize::Zeroizing<Vec<u8>>`), check `len() == 32` -> else `"Key file is invalid."`.
   - `ensure_private_directory(dir)`:
     - On Unix: check `symlink_metadata(dir)` — if `Ok(m)`: reject if `m.file_type().is_symlink()` -> `"Key directory must not be a symlink."` or `!m.is_dir()`; if `NotFound`: `DirBuilder::new().recursive(true).mode(0o700).create(dir)?`; enforce `fs::set_permissions(dir, Permissions::from_mode(0o700))`.
     - On Windows: check reparse point if exists, else `fs::create_dir_all(dir)?`.
   - Key generation (`create == true`):
     - Generate `Zeroizing<[u8; 32]>` with `aws_lc_rs::rand::fill`.
     - Temp file `.secret-<16 hex>.tmp` in `dir`, `OpenOptions::new().write(true).create_new(true)` + `.mode(0o600)` on Unix.
     - `write_all(&*key)` + `sync_all()`.
     - `set_permissions(&temp, 0o600)` on Unix.
     - Atomic non-overwriting install: `fs::hard_link(&temp, &self.key_file)`:
       - `Ok(())` => `let _ = fs::remove_file(&temp); Ok(key)`
       - `Err(e) if e.kind() == ErrorKind::AlreadyExists || self.key_file.exists()` => `let _ = fs::remove_file(&temp); self.read_verified_key()`
       - `Err(e)` (e.g., `Unsupported` on FAT) => fallback `if self.key_file.exists() { remove temp; read_verified_key() } else { fs::rename(&temp, &self.key_file)?; Ok(key) }`.
3. **GECOS display name (`account_name`)**:
   - Determine login user (`std::env::var("USER")` / `LOGNAME` / `USERNAME`, or `getpwuid_r` on Unix when `USER` is unset).
   - Helper `parse_gecos_name(passwd_text: &str, username: &str) -> Option<String>`:
     - For each line: split on `':'`; require `fields.len() > 4 && fields[0] == username`.
     - Extract `fields[4].split(',').next().unwrap_or("").trim()`.
     - If non-empty, return `Some(full.to_string())`.
   - Read `/etc/passwd`; if readable and `parse_gecos_name` returns `Some(name)`, return `name`; otherwise fall back to `username`. (NO 40-char truncation here, matching `UnixIdentityPlatform.cs:147-165`.)

---

## 6. `holm-core` Shared Types Needed by `holm-platform-*`

| Type | Used by | Current Status in `crates/holm-core` |
|---|---|---|
| `Diag::folder()`, `Diag::log()` | `LinuxPlatformServices`, `LinuxNotificationsPlatform`, `LinuxDictationPlatform`, `Windows*Platform` | **Implemented** (`crates/holm-core/src/diag.rs`) |
| `LevelEnvelope` | `LinuxAudioPlatform`, `WindowsAudioPlatform` (`AudioMeter`) | **Implemented** (`crates/holm-core/src/audio_math.rs`) |
| `SecurityGuards::get_private_temp_directory`, `create_private_temp_file`, `is_safe_public_https_uri` | `LinuxSoundPlatform`, `LinuxMediaPlatform` | **Implemented** (`crates/holm-core/src/security.rs`) |
| `AppVolumeList`, `AudioSessionInfo`, `AppVolume` | `LinuxAppVolumePlatform`, `WindowsAppVolumePlatform`, `WindowsMicrophoneActivity` | **Needs porting** from `Holm.Core/AppVolumeList.cs` (into `holm-core::audio_math` or `holm-core::system::app_volume`) |
| `Messengers::all()` (`web_hosts`) | `LinuxNotificationsPlatform` | **Needs porting** from `Holm.Core/Notify/Messengers.cs` (into `holm-core::notify::messengers`) |
| `NotificationBadges` (`default_folder`, `stamp`, `read_snapshot`) | `WindowsNotificationsPlatform` | **Needs porting** from `Holm.Core/Notify/NotificationBadges.cs` (into `holm-core::notify::notification_badges`) |
| `SensorUse` / `Sensor` | `WindowsSensorPlatform` (internal before mapping to `SensorActivity`) | **Needs porting** from `Holm.Core/SensorUse.cs` (into `holm-core::system::sensor_use`) |

---

## 7. Planned Unit Tests for `holm-platform`

1. **`UnixIdentityPlatform` suite (`identity.rs` tests)**:
   - `protect_unprotect_roundtrip_and_wire_format`: verifies `out[0] == 0x01`, `out.len() == 29 + plain.len()`, distinct nonces across calls, decrypt recovers exact plaintext including empty `&[]` and binary payloads.
   - `unprotect_rejects_wrong_entropy_aad`: sealing with `b"WinNotch friends key"`, unsealing with `b"Holm account"` fails.
   - `unprotect_rejects_tampered_ciphertext_tag_or_nonce`: flipping 1 bit in nonce `[1..13]`, tag `[13..29]`, or ciphertext `[29..]` fails.
   - `unprotect_rejects_malformed_or_missing_key`: `< 29` bytes, version `!= 1`, or calling `unprotect` before `secret.key` exists returns `Err` without creating `secret.key`.
   - `key_file_and_dir_permissions_and_symlink_guards` (`#[cfg(unix)]`):
     - Creating key sets dir mode `0o700` and `secret.key` mode `0o600`.
     - Symlinked `secret.key` rejected (`"Key file must not be a symlink."`).
     - Symlinked parent directory rejected (`"Key directory must not be a symlink."`).
     - Key file with `0o644` / `0o640` permissions rejected (`"Key file permissions are too broad."`).
     - Key file with length `!= 32` (e.g. 31 or 33 bytes) rejected (`"Key file is invalid."`).
   - `concurrent_protect_creates_single_key`: 8 threads concurrently call `protect` on a fresh folder; all succeed and decrypt each other's ciphertexts under the single installed `secret.key`.
   - `gecos_parser_extracts_full_name_or_falls_back`: tests `"lena:x:1000:1000:Lena Hoffmann,Room 4,,:/home/lena:/bin/bash"` -> `"Lena Hoffmann"`, `"lena:x:1000:1000:  ,,,:/home/lena:/bin/bash"` -> `None` (fallback to `"lena"`), missing user -> `None`, fewer than 5 fields -> `None`.
2. **`ClipboardFormats::judge` suite** (matching `Holm.Tests/ClipboardFormatsTests.cs`):
   - `"ExcludeClipboardContentFromMonitorProcessing"` & `"x-kde-passwordManagerHint"` return `ClipPrivacy::Private` (even if `"Clipboard Viewer Ignore"` is also present).
   - `"Clipboard Viewer Ignore"` returns `ClipPrivacy::Skip`.
   - `history_allowed = Some(false)` returns `ClipPrivacy::Skip`; `Some(true)` and `None` return `ClipPrivacy::Keep`.
3. **`MediaKeysMath::step` suite** (matching `Holm.Tests/MediaKeysTests.cs`):
   - Exact vectors: `(0.38, true)->0.40`, `(0.38, false)->0.36`, `(0.37, true)->0.38`, `(0.37, false)->0.36`, `(0.0, false)->0.0`, `(0.01, false)->0.0`, `(1.0, true)->1.0`, `(0.99, true)->1.0`, plus `NaN` / `-0.5` / `1.5` clamping.
4. **`AppCommand::current` suite**:
   - Returns non-empty 1-element `Vec<String>` pointing to the test binary path.
5. **`No*` fallbacks & capability flags suite**:
   - `PlatformServices::none()` constructs all 22 `No*` + `UnixIdentityPlatform`.
   - Verifies all capability flags (`supported() == false`, `can_change() == false`, `can_read_text() == false`, `reports_listening() == false`, `retains_toasts_across_restarts() == false`, `is_supported() == false`, `online() == None`, `access() == NotificationAccess::Unavailable`, `eject("E") == Some("Not supported here")`), and verifies `EventHub` subscribe/emit/drop-unsubscribe behavior.
6. **`NativeWindow` / `raw-window-handle 0.6` suite**:
   - Round-trip `RawWindowHandle::{Win32, Xlib, Xcb, Wayland}` -> `NativeWindow` -> `RawWindowHandle`, plus `with_wayland_layer_surface`, plus `Headless` -> `None`.

---

## 8. Caveats
- **Offline sandbox network restriction**: `cargo search` could not reach `crates.io` from this sandbox. Exact versions for `raw-window-handle = "0.6.2"` and `zbus = "6.5.0"` were verified via `search_web` (`crates.io` / `docs.rs`) and are not yet in `~/.cargo/registry/cache` (they will be fetched when M3 Phase B runs `cargo` with registry access, or `x11rb 0.13.2` / `wayland-protocols-wlr 0.3.11` can stay at cached versions).
- **Transitive `ring` in `Cargo.lock`**: `holm-core`'s `reqwest 0.13.5` currently pulls `ring 0.17.14` transitively via `quinn-proto` / `rustls-webpki` in `Cargo.lock`. M3 crates (`holm-platform*`) do not pull `ring`, but M1/M6 dependency hygiene should note/strip `ring` from `reqwest` if strict zero-`ring` across the entire `Cargo.lock` tree is enforced.
- **No builds run**: Per strict dispatch rules, `cargo build` / `cargo test` / `cargo clippy` were NOT executed and `/home/m3m0ka/Documents/code/Holm` was not modified.

---

## 9. Verification Method
When M3.1 Phase B creates `crates/holm-platform/`:
1. Inspect `crates/holm-platform/Cargo.toml` and `Cargo.lock` to confirm zero `ring`, `once_cell`, `lazy_static`, `failure`, `openssl`, `native-tls`, `dbus-sys`, `libpulse-sys`, or `winapi` in `holm-platform`'s dependency tree (`cargo tree -p holm-platform`).
2. Run `cargo test -p holm-platform` to verify all `UnixIdentityPlatform`, `ClipboardFormats`, `MediaKeysMath`, `AppCommand`, `EventHub`, `NativeWindow`, and `No*` tests pass.
3. Cross-verify `[0x01][12B nonce][16B tag][ciphertext]` golden vector generated by C# `UnixIdentityPlatform.Protect` decrypts identically in Rust `UnixIdentityPlatform::unprotect` (and vice-versa) in `holm-tests`.
