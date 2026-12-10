# Project: Holm Rust Rewrite

## Architecture
- **Goal**: Rebuild Holm (cross-platform desktop notch overlay) in Rust alongside the existing C#/.NET 10 implementation through Phase 6 on branch `feature/rust-rewrite` (local branch if `gh` auth is unavailable for remote fork creation), preserving 100% behavioral, storage, wire-protocol, and visual parity on both Linux and Windows.
- **Dependency Hygiene Policy**: Zero deprecated, unmaintained, or out-of-date crates/libraries. Avoid `ring`, `lazy_static`, `once_cell`, `failure`, `time 0.1`, `openssl`/`native-tls`, `skia-safe`, and `-sys` crates requiring absent Linux `-dev` headers (`libwayland-dev`, `libx11-dev`, `libpulse-dev`, `libdbus-1-dev`, `libfreetype-dev`, `libfontconfig1-dev`, `libvulkan-dev`). Use pure-Rust crates (`tokio`, `reqwest` w/ `rustls`+`aws-lc-rs`, `tokio-tungstenite`, `serde`/`serde_json`, `jiff`/`time 0.3`, `aws-lc-rs`/RustCrypto, `wayland-client`+`wayland-protocols-wlr`, `x11rb`, `zbus`, `taffy`, `parley`/`swash` or `cosmic-text`, `wgpu`, `tiny-skia`, `softbuffer`, `zip`, `image`, `qrcode`, `windows`/`windows-sys`, `winresource`) plus runtime `libloading` (`libpulse.so.0`) and dedicated in-house crates/modules (`holm-gif`, `SecureChannel`, `ShareCode`, `RelayLink`, `PhoneShare`, `FocumonLink`, `UnixIdentityPlatform`, `Calculator`, `ReminderParser`).
- **Rendering Architecture (`holm-ui`)**: Retained 2D node tree with `taffy` flexbox/grid layout, unhinted greyscale text shaping (`parley`/`swash` or `cosmic-text` with bundled `Inter`, `HolmIcons.ttf`, `IBMPlexMono`, `Spectral`), primary `wgpu` 2D SDF/quad/atlas GPU renderer when a hardware GPU adapter is available, and shared-display-list `tiny-skia` + `softbuffer` CPU fallback for `HOLM_CPU=1`, `HOLM_SELFTEST`, or headless/software-only systems.
- **Native Surface Mapping**:
  - Wayland: `zwlr_layer_shell_v1` (`Layer::Overlay`/`Top`, `Anchor::TOP`, `exclusive_zone(0)`, `KeyboardInteractivity::{None, OnDemand}`), `wl_surface::set_input_region` (`SetHitRegions`), `xdg_toplevel` for `SettingsWindow`/`StreamViewerWindow`, `Layer::Overlay` fullscreen for `ColorPickerWindow`.
  - X11 / XWayland: `x11rb` `_NET_WM_WINDOW_TYPE_DOCK`, `_NET_WM_STATE_{ABOVE,STICKY,SKIP_TASKBAR,SKIP_PAGER}`, `shape::rectangles` (`ShapeInput`), `_NET_ACTIVE_WINDOW`/`XSetInputFocus`.
  - Windows: `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | HWND_TOPMOST`, `CreateRectRgn`/`CombineRgn`/`SetWindowRgn`, `WDA_EXCLUDEFROMCAPTURE`, `timeBeginPeriod(1)`, `EmptyWorkingSet`, `EcoQoS`.

## Code Layout
Existing C# projects (`Holm.slnx`, `Holm.Core/`, `Holm.Platform/`, `Holm.Platform.Linux/`, `Holm.Platform.Windows/`, `Holm.App/`, `Holm.Tests/`) remain intact alongside the Rust Cargo workspace:

```text
Cargo.toml                          # Workspace manifest (members under crates/)
Cargo.lock
crates/
├── holm-core/                      # Pure domain logic, state, crypto, sharing, account, notify, updates
│   ├── Cargo.toml
│   └── src/
│       ├── lib.rs
│       ├── settings.rs             # AppSettings, FormerName migration, Diag, SecurityGuards
│       ├── design.rs               # 24 built-in designs, JSON parser, contrast >= 2.5
│       ├── spring.rs               # Analytical damped harmonic oscillator, Bounce, Jelly
│       ├── cover_math.rs           # 24x24 box blur, 1.35x saturation, adaptive shade, accent
│       ├── audio_math.rs           # LevelEnvelope, AppVolumeList
│       ├── layout.rs               # NotchPlacement, HomeLayout, Sky, BigClock
│       ├── tools/                  # calculator, notepad, reminders, countdown, sleep_timer, clipboard, color_pick, today, shelf, verity
│       ├── system/                 # disk_space, usb_drives, vpn_names, outage, browsers, calls, caps_key, folder_pack, quiet_hours, sensor_use, weather, speed_test, network_info, ai_usage, claude_limits, focumon, achievements
│       ├── notify/                 # download_watcher, messengers, notification_badges
│       ├── sharing/                # share_code, relay_link, secure_channel, nearby, file_transfer, screen_stream, friends, friend_invite, chat, send_later, waves, phone_share
│       ├── account/                # account_keys, account_vault, account_sync, account_service, firebase
│       └── updates/                # update_service, update_installer, pe_check
├── holm-gif/                       # Dedicated in-house hardened GIF inspector, capped decoder, cache & player
│   ├── Cargo.toml
│   └── src/
├── holm-platform/                  # 23+ OS domain traits, DTOs, capability flags, No* fallbacks, UnixIdentityPlatform
│   ├── Cargo.toml
│   └── src/
├── holm-platform-linux/            # Linux backend (Wayland/X11/zbus/libpulse via libloading/proc/inotify/statx)
│   ├── Cargo.toml
│   └── src/
├── holm-platform-windows/          # Windows backend (Win32/COM/WinRT/DPAPI/CoreAudio/winsqlite3; cfg(windows) + pure-logic cross-OS tests)
│   ├── Cargo.toml
│   └── src/
├── holm-ui/                        # Custom GPU-accelerated (wgpu) + tiny-skia CPU fallback retained 2D UI engine
│   ├── Cargo.toml
│   └── src/                        # scene, display_list, taffy layout, unhinted text/icons, wgpu_renderer, cpu_renderer, media_service, controls, theme
├── holm-app/                       # Binary entry, single-instance lock, 5 windows, 15 states, 8 tools, HOLM_SELFTEST, build.rs PE metadata
│   ├── Cargo.toml
│   ├── build.rs
│   └── src/
└── holm-tests/                     # Integration tests, golden C#-interop vectors, headless UI & SelfTest invariants, E2E suites
    ├── Cargo.toml
    ├── vectors/
    └── tests/
tools/
└── measure-footprint.sh            # Linux footprint & cold-startup benchmark script
.github/workflows/                  # Updated CI workflows for Rust + C# dual-OS Windows & Linux
```

## Feature Inventory
Every Survey feature is assigned a Milestone (`M1`–`M6`, plus E2E Testing Track `E2E`):

| # | Feature | Description | Milestone | Source |
|---|---------|-------------|-----------|--------|
| 1 | Git Fork/Branch & Coexistence | Create `feature/rust-rewrite` branch (fork if `gh` authed, else local); keep C# intact | M1 | Survey 1 |
| 2 | Multi-Crate Workspace & Dep Audit | Root `Cargo.toml`, 8 workspace crates, clean non-deprecated dependency policy | M1 | Survey 1, 2 |
| 3 | Core Paths, Security & Migration | `Diag.Folder`, `HOLM_DATA`, `FormerName` WinNotch migration, `0700`/`0600` dirs/files, `$XDG_RUNTIME_DIR/holm`, SSRF guards, P-256 SPKI validation, `SafeFileName` | M1 | Survey 1 |
| 4 | `AppSettings` JSON Parity | All ~80 settings fields, PascalCase + `TeamsMessages`/`AirDrop`/`Scale` legacy aliases | M1 | Survey 1 |
| 5 | Designs & JSON Theme Engine | All 24 built-in designs (`classic`..`commanddeck`), `designs/*.json` parser, contrast >= 2.5 | M1 | Survey 1, 2 |
| 6 | Motion & Audio/Cover Math | Analytical `Spring`/`SpringValue`, `Bounce`/`Jelly`, `CoverMath` 24x24 blur/accent, `LevelEnvelope` | M1 | Survey 1, 2 |
| 7 | Core Utilities & Tools Logic | `NotchPlacement`, `HomeLayout`, `Sky`, `BigClock`, `Calculator`, `Notepad`, `ReminderParser` (EN/DE), `Countdown`, `SleepTimer`, `ClipboardHistory` + `ClipboardPrivacy`, `ColorPick`, `Achievements`, `Today`, `Shelf`, `Verity`/`VerityRoam` | M1 | Survey 1 |
| 8 | System & Online Monitors | `DiskSpace`, `UsbDrives`, `VpnNames`, `Outage`, `AppVolumeList`, `Browsers`, `Calls`/`CallPause`, `CapsKey`, `FolderPack`, `QuietHours`, `SensorUse`, `Weather` (Open-Meteo), `SpeedTest` (Cloudflare), `NetworkInfo`, `AiUsage`/`ClaudeLimits`, `FocumonLink` (`127.0.0.1:47631`) | M1 | Survey 1 |
| 9 | Notifications & Updates Core | `DownloadWatcher`, `Messengers`, `NotificationBadges` (`wpndatabase.db-shm` 48B + `winsqlite3`), `UpdateService`, `UpdateInstaller` (PE validation) | M1 | Survey 1 |
| 10 | `ShareCode`, `RelayLink`, `SecureChannel` | `WN-` Base32 + HKDF, `transit.magic-wormhole.io:4001`, 4B BE + AES-256-GCM directional nonce | M2 | Survey 1 |
| 11 | `NearbyService`, `FileTransfer`, `ScreenStream` | UDP `47811` discovery + IP pinning, P-256 ECDH `DeriveKeyFromHash` (`SHA256(prefix\|\|Z_x\|\|suffix)`), 6-digit SAS, 100 GiB chunked transfer, paced JPEG streaming | M2 | Survey 1 |
| 12 | `Friends`, `FriendInvite`, `Chat`, `SendLater`, `Waves` | `WNF1.`, `wnf1 `, `ntfy.sh` + `relay.holmnotch.ch` WS, replay guard, `HOLM-` 600k PBKDF2 `hinv1 `, `chats.json` (300/conv), queued sends, waves | M2 | Survey 1 |
| 13 | `PhoneShare` LAN Server | In-house HTTP/1.1 server on LAN IPv4, 16B token, `Range` 206, inline preview, session+IP quota | M2 | Survey 1 |
| 14 | `AccountVault`, `AccountSync`, `FirebaseClient` | `account.json`, `"holm-account-v1:"` 600k PBKDF2 + HKDF, `"v1."` AES-GCM vault, Firestore optimistic sync | M2 | Survey 1 |
| 15 | `holm-gif` Hardened GIF Crate | Safe block-by-block `GifInspector`, capped `GifDecoder` (120 frames, 16 MiB), bounded `GifCache`, 25 fps `GifPlayer` + dedicated tests | M2 | Survey 1, 2 |
| 16 | `holm-platform` Traits & `UnixIdentityPlatform` | All 23+ interfaces, DTOs, capability flags, `No*` fallbacks, `secret.key` `0x01\|\|nonce[12]\|\|tag[16]\|\|ct` | M3 | Survey 2 |
| 17 | `holm-platform-linux` Backend | Wayland `zwlr_layer_shell_v1` + `wl_region`, X11/XWayland `x11rb` + `XShape`, `zbus` (MPRIS2, BlueZ, UPower, NM, `BecomeMonitor`, `Unity.LauncherEntry`, FileManager1, Portal), `libloading` `libpulse.so.0`, `/proc`/`inotify` camera, `statx`, XInput2/XFixes/XKB/XGrabKey, Wayland/X11 grabber, autostart/shell/drives/sound/dictation + unit tests | M3 | Survey 2 |
| 18 | `holm-platform-windows` Backend | DPAPI (`"WinNotch friends key"`, `"Holm account"`), Win32 overlay/hit-regions/EcoQoS/EmptyWorkingSet, CoreAudio/WASAPI/AppVolumes/PolicyConfig, GSMTC, SetupDi/IKsControl, ConsentStore/CameraActivity, `wpndatabase`/`winsqlite3`, `WH_KEYBOARD_LL`/`RegisterHotKey`/GDI/OCR/Geolocator/HandyBridge/Drives/Connectivity/Shell/Sound/Store | M3 | Survey 2 |
| 19 | `holm-ui` Layout, Text & Dual Renderer | Retained 2D tree, `taffy` layout, unhinted greyscale shaping (`Inter`, `HolmIcons.ttf`, `IBMPlexMono`, `Spectral`), `wgpu` SDF/quad/atlas GPU default + shared-display-list `tiny-skia`/`softbuffer` CPU fallback, Wayland/X11/Win32 surface integration, offscreen PNG export | M4 | Survey 2 |
| 20 | `holm-ui` Theme, MediaService & Controls | `Look`/`HubTheme` (24 designs + JSON, `Classic` & `Instrument`), `MediaService`, `BatteryGlyph`, `MiniSlider`, `NotchButton`, `PrismGlass`, `AeroScenery`, `DesignDetail`, `DotMatrix`, `VerityFace`, `VerityLane`, `UsageRing` | M4 | Survey 2 |
| 21 | `holm-app` Windows, States & Tools | `Program` single-instance lock (`holm-app.lock`), `NotchWindow` (15 `NotchState`s, `BaseWidth=560`, `MaxEar=10`, 6 `SpringValue`s, hit regions, AI wings, Home sections, 8 tools), `SettingsWindow` (232px sidebar, pages, dialogs, jelly Easter egg/wobble), `ColorPickerWindow`, `StreamViewerWindow`, `StreamBadge`, Windows PE metadata (`build.rs` + `winresource`) | M5 | Survey 2 |
| 22 | `HOLM_SELFTEST`, CI Workflows & Footprint Tools | Scale-2x `closed.png`/`open.png`/`report.txt`/invariants, `tools/measure-footprint.sh`, `.github/workflows/` updates (`cross-platform.yml`, `dev-release.yml`, `release.yml`, `footprint.yml`) | M5 | Survey 1, 2 |
| 23 | E2E Test Suite (Tiers 1–4) & Golden Vectors | Opaque-box E2E suite (`TEST_INFRA.md`, Tiers 1–4 for all features, golden C#-interop vectors, `TEST_READY.md`) | E2E | Survey 1, 2 |
| 24 | Final Verification, Parity & Tier 5 Hardening | Phase 1: 100% E2E Tiers 1–4 pass, `compare.py` parity, Linux footprint/startup benchmark, dep audit; Phase 2: Tier 5 white-box adversarial coverage hardening | M6 | Survey 1, 2 |

## Milestones
| # | Name | Scope | Dependencies | Status |
|---|------|-------|-------------|--------|
| M1 | Workspace Scaffold, Git Branch, Dep Hygiene & `holm-core` Foundation | Items 1–9 (`Cargo.toml`, stub crates, `feature/rust-rewrite`, non-sharing/account `holm-core`) | none | DONE (Gate PASS: M1a+M1b+M1c; `212` `holm-core` tests; `quinn` removed, 0 active `ring`) |
| M2 | `holm-core` Sharing, Crypto, Accounts & `holm-gif` | Items 10–15 (`ShareCode`..`FirebaseClient` + `holm-gif` crate) | M1 | DONE (Gate PASS: M2a [`29` `holm-gif` + `SafeDnsResolver`], M2b Iter 2 [`60` `sharing::`], M2c Iter 3 [`30` `account::`]; `332/332` `holm-core`+`holm-gif`, `0` clippy warnings, `0` `ring`/`quinn*`) |
| M3 | `holm-platform`, `holm-platform-linux`, `holm-platform-windows` | Items 16–18 (23+ traits, Linux pure-Rust+`libloading` backend, Windows Win32/COM/WinRT backend) | M1 | DONE (Gate PASS: M3.1 [`17/17`], M3.2 [`52/52`], M3.3 [`33/33` + `#[cfg(target_os = "windows")]` full Win32/COM/WinRT backend; live Windows compile queued for `windows-latest` CI]) |
| M4 | `holm-ui` Custom GPU/CPU 2D UI Engine | Items 19–20 (`taffy`, unhinted greyscale text, `wgpu` + `tiny-skia`/`softbuffer`, controls, `MediaService`, Wayland/X11/Win32 surfaces) | M1 | DONE (Gate PASS Iter 3: Layer 1 + Layer 2 [`18/18` tests], `holm-gif` wired, hardware `wgpu` + CPU parity verified, `0` clippy warnings) |
| M5 | `holm-app` Full App, 5 Windows, SelfTest & CI/Benchmarks | Items 21–22 (all 5 windows, 15 states, 8 tools, `HOLM_SELFTEST`, PE metadata, `.github/workflows`, `measure-footprint.sh`) | M1, M2, M3, M4 | DONE (Gate PASS: M5a-1..6 + M5b-1..5 + M5 Final Gate Iter 3 [`27` `holm-ui`, `169/169` default-parallel `holm-app` tests, `0` clippy warnings, `missing=0` PUA, `compare.py` `0.000%` diff, `0` leaks]) |
| E2E | E2E Testing Track | Item 23 (`TEST_INFRA.md`, Tiers 1–4 opaque-box tests, golden C#-interop vectors in `holm-tests`, `TEST_READY.md`) | none (specs immediately; Rust test files after M1) | DONE (Gate PASS: E2E-M1..E2E-M5, `389` `holm-tests` [158 T1 + 176 T2 + 24 T3 + 12 T4 + 15 golden + 3 lib + 1 smoke], `TEST_READY.md` published; 4 genuine `holm-app` defects escalated to M6 Phase 1) |
| M6 | Final Milestone (Phase 1 E2E Pass + Phase 2 Tier 5 Hardening) | Item 24 (Tiers 1–4 sequential pass, `compare.py`, benchmarks, dep audit, Tier 5 adversarial loop) | M5, E2E (`TEST_READY.md`) | DONE (`1,024` workspace tests + `clippy -D warnings` + `0` `ring` deps; `HOLM_SELFTEST` + `compare.py` `0.000%` diff; release `holm-app` `21.50 MB`, `29.8 MB` private / `34.4 MB` RSS, `82 ms` wall start, `147 ms/min` idle CPU; see `M6_BENCHMARKS.md`) |

## Interface Contracts

### `holm-platform` ↔ `holm-platform-linux` / `holm-platform-windows` / `holm-ui` / `holm-app`
- `PlatformServices`: root service container exposing trait objects / handles for all 23 domain interfaces (`NotchWindowPlatform`, `MediaPlatform`, `AudioPlatform`, `PowerPlatform`, `BluetoothPlatform`, `AutostartPlatform`, `ClipboardPlatform`, `ScreenPlatform`, `AppVolumePlatform`, `ShellPlatform`, `ConnectivityPlatform`, `CapsLockPlatform`, `HotKeyPlatform`, `RemovableDrivesPlatform`, `ClickAwayPlatform`, `ForegroundPlatform`, `SensorPlatform`, `NotificationsPlatform`, `IdentityPlatform`, `DictationPlatform`, `MediaKeysPlatform`, `LocationPlatform`, `SoundPlatform`) plus `UiDispatcher`.
- Explicit capability flags (`supported()`, `is_supported()`, `can_change()`, `can_read_text()`, `reports_listening()`, `retains_toasts_across_restarts()`) and `No*` default implementations so `holm-app` & `holm-ui` remain 100% OS-agnostic.
- `WindowHandle` / `RawWindowHandle` (`raw-window-handle 0.6`) abstraction so `NotchWindowPlatform::make_overlay`, `set_hit_regions(&[HitRect])`, `set_keyboard(bool)`, `keep_on_top()`, `trim_memory()`, and `ScreenPlatform::hide_from_capture(bool)` work seamlessly over Wayland (`wl_surface` + `zwlr_layer_surface_v1`), X11 (`Window`), and Win32 (`HWND`).

### `holm-core` ↔ `holm-ui` / `holm-app`
- Pure-Rust domain structs (`AppSettings`, `Design`, `SpringValue`, `CoverMath`, `LevelEnvelope`, `HomeLayout`, `MediaState`, `Friend`, `FriendMessage`, `ReminderItem`, `WeatherSnapshot`, `AiUsageSnapshot`, `FocumonState`, `AchievementState`, `AccountState`) with zero UI/OS dependencies.
- `IdentityPlatform` (`protect(&[u8], &[u8]) -> Result<Vec<u8>>`, `unprotect(&[u8], &[u8]) -> Result<Vec<u8>>`) injected into `FriendsService` (`entropy = b"WinNotch friends key"`) and `AccountService` (`entropy = b"Holm account"`).

### `holm-ui` ↔ `holm-app`
- `UiEngine`: creates surfaces (`OverlayNotch`, `HubWindow`, `ColorPickerOverlay`, `StreamViewer`, `StreamBadge`) with `RenderBackend::{AutoGpuWithCpuFallback, ForceCpu}`, dispatches input/pointer/keyboard/animation-frame events, exposes `render_offscreen_png(width, height, scale) -> Vec<u8>` for `HOLM_SELFTEST`.
- Retained `Node` / `Style` (`taffy` layout), `DrawList` / `DisplayCommand` shared identically between `wgpu` GPU backend and `tiny-skia` CPU backend, `TextEngine` (unhinted greyscale `Inter`, `HolmIcons.ttf`, `IBMPlexMono`, `Spectral`), and `MediaService` + `holm-gif::GifPlayer`.
