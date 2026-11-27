# Opaque-Box E2E Specification — Core, Config, Designs, Tools, Monitors, Notifications & Updates (Features #3–#9)

**Derived from**: `ORIGINAL_REQUEST.md`, `PROJECT.md § Feature Inventory`, `Holm.Core/*.cs`, and `Holm.Tests/*.cs`.  
**Scope**: Feature Areas #3 through #9 (E2E Milestone `E2E-M2`).  
**Philosophy**: 100% opaque-box, requirement-driven specifications testing public APIs, file-system state (`HOLM_DATA` / `Diag.Folder`), local HTTP/TCP loopback protocols, and JSON/binary formats. Zero coupling to internal Rust implementation details.

---

## Summary Coverage Matrix

| # | Feature Area | Tier 1 Cases | Tier 2 Cases | `Holm.Tests` Source Parity |
|---|---|---:|---:|---|
| 3 | Core Paths, Security & Legacy Migration | 8 | 10 | `SecurityRemediationTests.cs`, `FileTransferTests.cs` (`SafeFileName`), `Settings.cs` |
| 4 | `AppSettings` JSON Parity | 8 | 8 | `SettingsTests.cs`, `LookDefaultTests`, `SecurityRemediationTests.cs` (`Legacy_settings`), `AccountSync.cs` |
| 5 | Designs & JSON Theme Engine | 8 | 9 | `DesignTests.cs` (all 24 built-in designs + JSON parser + color/contrast math) |
| 6 | Motion & Audio/Cover Math | 8 | 8 | `JellyTests.cs`, `AppVolumeTests.cs`, `Spring.cs`, `CoverMath.cs`, `LevelEnvelope.cs` |
| 7 | Core Utilities & Productivity Tools | 16 | 16 | `NotchPlacementTests`, `HomeLayoutTests`, `CalculatorTests`, `NotepadTests`, `ReminderTests`, `CountdownTests`, `SleepTimerTests`, `ClipboardFormatsTests`, `ClipboardHistoryTests`, `ColorPickTests`, `TodayTests`, `ShelfTests`, `VerityTests`, `Achievements.cs`, `Sky.cs`, `BigClock.cs` |
| 8 | System & Online Monitors | 16 | 16 | `DiskSpaceTests`, `VpnWatcherTests`, `VpnUnixTests`, `OutageTests`, `BrowsersTests`, `CallsTests`, `CallPauseTests`, `CapsLockTests`, `FolderPackTests`, `QuietHoursTests`, `AiUsageTests`, `FocumonTests`, `UsbDrives.cs`, `SensorUse.cs`, `Weather.cs`, `SpeedTest.cs`, `NetworkInfo.cs`, `ClaudeLimits.cs` |
| 9 | Notifications & Updates Core | 8 | 9 | `DownloadWatcherTests`, `MessengersTests`, `UpdateInstallerTests`, `NotificationBadges.cs`, `UpdateService.cs` |
| **Total** | **Features #3–#9** | **72** | **76** | **Total 148 E2E cases (>= 35 T1 + >= 35 T2 required)** |

---

## Feature #3: Core Paths, Security & Legacy Migration

**Authoritative Sources**: `Holm.Core/Settings.cs` (`Diag`, `FormerName`, `Autostart`), `Holm.Core/SecurityGuards.cs`, `Holm.Core/Sharing/FileTransfer.cs` (`SafeFileName`, `UniquePath`), `Holm.Tests/SecurityRemediationTests.cs`, `Holm.Tests/FileTransferTests.cs`.

### Tier 1 — Happy Path

| ID | Test Name | Preconditions / Inputs | Expected Outputs & Invariants |
|---|---|---|---|
| **T1-03-01** | Data directory resolution (`Diag.Folder` & `HOLM_DATA`) | 1) Default env (no `HOLM_DATA`). 2) Dev/bench build with `HOLM_DATA=/tmp/custom-holm`. | 1) Resolves to `<ApplicationData>/Holm` (`~/.config/Holm` on Linux, `%APPDATA%\Holm` on Windows). 2) Resolves to `/tmp/custom-holm`. |
| **T1-03-02** | Legacy `WinNotch` migration (`FormerName.Migrate`) | `<AppData>/WinNotch/settings.json` exists with `{"Animations":false,"TeamsMessages":false}`; `<Diag.Folder>/settings.json` does not exist. | Copies `settings.json` (source preserved, NOT moved/deleted) to `<Diag.Folder>/settings.json` with `0600` permissions on Unix and `0700` dir mode. On Windows, migrates `HKCU\...\Run\WinNotch` -> `Holm` if absent. |
| **T1-03-03** | Private directory & atomic file permissions (Unix) | Call `EnsurePrivateDirectory(dir)` and `WritePrivateFile(path, utf8)`. | Directory created/enforced with `0700`; file written via randomized `.tmp` + atomic rename and enforced `0600`; no group/other read/write/exec bits. |
| **T1-03-04** | Private temp directory (`GetPrivateTempDirectory`) | Subfolder `"Beam"` / `"Later"`; Unix with valid owned `0700` non-symlink `$XDG_RUNTIME_DIR`. | Returns `$XDG_RUNTIME_DIR/holm/<subFolder>` (both `holm` and `<subFolder>` created as `0700`); on Windows returns `%TEMP%\Holm\<subFolder>`. |
| **T1-03-05** | `IsPublicIp` allows globally routable IPv4/IPv6 | Inputs: `1.1.1.1`, `8.8.8.8`, `93.184.216.34`, `172.15.255.255`, `172.32.0.1`, `100.63.255.255`, `100.128.0.1`, `2606:4700:4700::1111`, `::ffff:1.1.1.1`. | All return `true`. |
| **T1-03-06** | `IsSafePublicHttpsUri` & `CreateSafeHttpHandler` | URLs: `https://relay.holmnotch.ch`, `https://1.1.1.1/path`; safe DNS connect callback to public IP. | Returns `true`; HTTP handler disables auto-redirect by default, sets 15s connect timeout, resolves DNS and connects directly to verified public IP. |
| **T1-03-07** | `IsP256Spki` / `ImportP256PublicKey` | Valid DER-encoded NIST P-256 (`1.2.840.10045.3.1.7`) SubjectPublicKeyInfo bytes. | `IsP256Spki` returns `true`; `ImportP256PublicKey` returns 256-bit ECDH key with exact curve OID `1.2.840.10045.3.1.7`. |
| **T1-03-08** | `SafeFileName` & `UniquePath` normal files | Inputs: `"report.pdf"`, `"a/b/c.txt"`, `"C:\\Windows\\System32\\drivers\\etc\\hosts"`, `"  spaced.txt  "`, `"trailing.dot."`; `UniquePath` when `photo.png` exists. | Outputs: `"report.pdf"`, `"c.txt"`, `"hosts"`, `"spaced.txt"`, `"trailing.dot"`; `UniquePath` returns `"photo (1).png"`, then `"photo (2).png"`. |

### Tier 2 — Boundary / Corner / Negative

| ID | Test Name | Preconditions / Inputs | Expected Outputs & Invariants |
|---|---|---|---|
| **T2-03-01** | `FormerName.Migrate` does not overwrite existing Holm settings | Both `<AppData>/WinNotch/settings.json` and `<Diag.Folder>/settings.json` exist. | `<Diag.Folder>/settings.json` remains untouched (original content preserved). |
| **T2-03-02** | Symlinked private directory rejected | Create symlink at target path on Unix; call `EnsurePrivateDirectory(symlinkPath)`. | Throws `IOException` ("Refusing to use symlinked private directory."). |
| **T2-03-03** | Unsafe `$XDG_RUNTIME_DIR` falls back to `Diag.Folder/tmp` | `$XDG_RUNTIME_DIR` is relative, symlinked, or mode `0755` (group/other bits set). | `GetPrivateTempDirectory("Beam")` ignores `$XDG_RUNTIME_DIR` and returns `<Diag.Folder>/tmp/Beam` with `0700`. |
| **T2-03-04** | `IsPublicIp` rejects all private/special ranges | Loopback (`127.0.0.1`, `::1`, `::ffff:127.0.0.1`), RFC1918 (`10.*`, `172.16-31.*`, `192.168.*` & IPv4-mapped), link-local (`169.254.169.254`, `fe80::1`), CGNAT (`100.64.0.1`..`100.127.255.254`), ULA (`fc00::/7`, `fd12::1`), unspecified (`0.0.0.0`, `::`), multicast (`224.0.0.1`, `ff02::1`, `255.255.255.255`), docs/bench (`192.0.2.1`, `198.18.0.1`, `198.51.100.1`, `203.0.113.1`, `2001:db8::1`), Teredo (`2001::1`), 6to4 (`2002:0a00:0001::1`), `null`. | All return `false`. |
| **T2-03-05** | `IsSafePublicHttpsUri` rejects unsafe URLs & DNS rebinding | `http://relay.holmnotch.ch`, `ftp://...`, `https://user:pass@relay.holmnotch.ch`, `https://relay.holmnotch.ch?a=1`, `https://relay.holmnotch.ch#f`, `https://192.168.1.5`, `https://169.254.169.254`, `https://mybox.local`, `https://svc.internal`, `https://intranet`, `https://localhost`, `http://127.0.0.1:8080` (with `allowLoopbackWhenTesting=false`). | All return `false`. Safe HTTP handler rejects DNS resolution returning `127.0.0.1` or `169.254.169.254`. |
| **T2-03-06** | `IsDangerousOpenExtension` blocks executables & obfuscation | `.exe`, `.EXE`, `.dll`, `.bat`, `.cmd`, `.ps1`, `.vbs`, `.js`, `.jse`, `.wsf`, `.wsh`, `.hta`, `.lnk`, `.url`, `.desktop`, `.sh`, `.AppImage`, `.jar`, `.py`, `.iso`, `"evil.exe. "` (trailing dot/space), `""`, `"   "`, `null`. Allows `.png`, `.jpg`, `.pdf`, `.txt`, `.mp4`, `.zip`, `"README"`. | Dangerous inputs return `true`; safe inputs return `false`. |
| **T2-03-07** | Strict P-256 SPKI rejects other curves & trailing bytes | P-384 SPKI, P-521 SPKI, `secp256k1` SPKI (`1.3.132.0.10`), RSA-2048 SPKI, valid P-256 SPKI + 1 trailing `0x00` byte, truncated `{1,2,3}`, empty span. | `IsP256Spki` returns `false`; `ImportP256PublicKey` throws cryptographic error without crashing or accepting trailing bytes. |
| **T2-03-08** | `SafeFileName` traversal, reserved names, bidi & length cap | `"..\\..\\evil.txt"` -> `"evil.txt"`; `"CON"` -> `"_CON"`; `"nul.txt"` -> `"_nul.txt"`; `"x:y?.txt"` -> `"x_y_.txt"`; `"..."`/`""`/`null` -> `"file"`; `"holiday\u202Egpj.exe"` -> `"holiday_gpj.exe"`; 400 `'a'` + `".pdf"` -> 150 chars ending in `".pdf"`. | All sanitized deterministically; bidi marks (`U+200E..U+200F`, `U+061C`, `U+202A..U+202E`, `U+2066..U+2069`) replaced with `_`. |
| **T2-03-09** | `SafeFileName` with oversized extension (> 20 chars) | Name with 160 `'a'` + `"."` + 25 `'b'`. | Extension > 20 chars is dropped (`ext = ""`), name truncated to 150 chars. |
| **T2-03-10** | `Diag.Log` gated by `Diag.Enabled`, `Diag.Error` always logs | `Diag.Enabled = false` -> call `Diag.Log("x")`; then call `Diag.Error(ex)`. | `diag.log` not created while `Enabled == false`; `error.log` is created with `0600` permissions. |

---

## Feature #4: `AppSettings` JSON Parity

**Authoritative Sources**: `Holm.Core/Settings.cs` (`AppSettings`), `Holm.Tests/SettingsTests.cs`, `Holm.Tests/SecurityRemediationTests.cs`, `Holm.Core/Account/AccountSync.cs` (`SettingsSync.Names`).

### Tier 1 — Happy Path

| ID | Test Name | Preconditions / Inputs | Expected Outputs & Invariants |
|---|---|---|---|
| **T1-04-01** | Empty `{}` deserializes to exact defaults for all 107 properties | JSON `"{}"`. | Every field matches C# `AppSettings` defaults (`Animations=true`, `Bounce=true`, `BounceLevel=1`, `Jelly=false`, `ShowVerity=false`, `Ai="claude"`, `Messages=true`, `QuietFrom="22:00"`, `QuietUntil="07:00"`, `ClockStyle="light"`, `ClockColor="white"`, `Beam=true`, `CollapsedScale=1`, `ExpandedScale=1`, `QuickReactions=["❤️","😂","😮","😢","😡","👍"]`, etc.). |
| **T1-04-02** | Full modern `settings.json` round-trip | Canonical modern `AppSettings` JSON with all 107 fields populated (non-default booleans, numbers, strings, `ReadToast`, `Reminder`, `Friend`, `OwnInvite`, `PendingFriendRequest`, `QueuedSend`). | `Save()` -> `Load()` preserves every field identically with PascalCase JSON keys (`TeamsMessages` for `Messages`, `AirDrop` for `Beam`). |
| **T1-04-03** | Legacy alias `TeamsMessages` -> `Messages` | JSON `{"TeamsMessages": false}`. | Deserializes `Messages == false`; re-serialization writes `"TeamsMessages": false` (not `"Messages"`). |
| **T1-04-04** | Legacy alias `AirDrop` -> `Beam` | JSON `{"AirDrop": false}`. | Deserializes `Beam == false`; re-serialization writes `"AirDrop": false` (not `"Beam"`). |
| **T1-04-05** | Legacy `Scale` migrates to both `CollapsedScale` & `ExpandedScale` | JSON `{"Scale": 0.85}`, `{"Scale": 1}`, `{"Scale": 1.15}`, `{"Scale": 1.3}`. | Both `CollapsedScale` and `ExpandedScale` equal `scale`; on re-serialization `"Scale"` is OMITTED while `"CollapsedScale"` and `"ExpandedScale"` are written. |
| **T1-04-06** | Independent scale updates after `Scale` migration | Load `{"Scale": 1.15}`, set `CollapsedScale = 0.85`, save, reload. | `ExpandedScale` stays `1.15`, `CollapsedScale` is `0.85`; saved JSON has no `"Scale"` property. |
| **T1-04-07** | `ReadOnly` mode prevents disk writes | `AppSettings.ReadOnly = true`; call `Save()`. | `settings.json` is not created/modified and `Saved` event is not fired. |
| **T1-04-08** | `SettingsSync.Names` covers all 66 synced settings and excludes local-only ones | Inspect `SettingsSync.Names`. | Contains all 66 synced fields (`HomeSections`..`VerityInClosedNotch`); excludes `Monitor`, `NotchPosition`, `CollapsedScale`, `ExpandedScale`, `AiPath`, `Shelf`, `NoteText`, `ReminderList`, `WeatherPlace`, `WeatherLatitude`, `WeatherLongitude`, `Relay`, `GifSearchKey`, `RecentGifs`, `SendQueue`, `Friends*`, `DeviceId`, `AccountOffered`, `AccountHidden`, `ReadToasts`, `DiskWarned`, `MutePopOuts`, `Jelly`, `VerityFedAt`, `Design`, `AccentColor`, `Profile*`. |

### Tier 2 — Boundary / Corner / Negative

| ID | Test Name | Preconditions / Inputs | Expected Outputs & Invariants |
|---|---|---|---|
| **T2-04-01** | Explicit sizes override legacy `Scale` regardless of JSON key order | `{"Scale":1.15,"CollapsedScale":0.85}`, `{"CollapsedScale":0.85,"Scale":1.15}`, `{"Scale":1.15,"ExpandedScale":1.3}`, `{"ExpandedScale":1.3,"Scale":1.15}`, `{"CollapsedScale":0.85,"ExpandedScale":1.3,"Scale":1.15}`. | Explicit property overrides `Scale`; missing sibling falls back to `Scale`. |
| **T2-04-02** | Single explicit size leaves sibling at `1.0` | `{"CollapsedScale":0.85}`, `{"ExpandedScale":1.3}`. | Sibling defaults to `1.0` (not `0.0`). |
| **T2-04-03** | Unknown legacy fields ignored (`Verity`, `PhoneDeviceId`, `UnknownLegacyPhoneSetting`) | `{"Verity":true,"UnknownLegacyPhoneSetting":true,"PhoneDeviceId":"old-android-123","HomeTools":["phone","notes","beam"]}`. | Deserializes cleanly without error; `ShowVerity` remains `false`; `HomeLayout.Read` drops `"phone"`. |
| **T2-04-04** | Corrupt / truncated / non-object JSON on `AppSettings.Load()` | `settings.json` contains `"{broken"` or `"[]"`. | `Load()` does not throw; returns fresh default `AppSettings`. |
| **T2-04-05** | Missing `settings.json` on `Load()` | Empty `Diag.Folder`. | `Load()` returns fresh default `AppSettings` without creating file. |
| **T2-04-06** | `Scale: null` in JSON | `{"Scale": null}`. | Treated as fallback `1.0` for both `CollapsedScale` and `ExpandedScale`. |
| **T2-04-07** | `Saved` event fires on successful write only | Subscribe to `AppSettings.Saved`; call `Save()` to valid dir vs unwritable path / `ReadOnly=true`. | Fires once on valid write; does not fire on `ReadOnly=true` or I/O error. |
| **T2-04-08** | Forward-compat: JSON from older version missing newly added features | `{"Animations":false,"TeamsMessages":true,"Scale":1.15}` or `{"Weather":false}` or `{"ClearPasswords":false}` or `{"CapsLock":false}`. | Existing fields preserved (`Animations=false`, `Weather=false`), new fields take defaults (`Notes=true`, `AppVolume=true`, `ColorPicker=true`, `DiskWarning=true`, `DiskWarned=false`). |

---

## Feature #5: Designs & JSON Theme Engine

**Authoritative Sources**: `Holm.Core/Design.cs`, `Holm.Tests/DesignTests.cs`.

### Tier 1 — Happy Path

| ID | Test Name | Preconditions / Inputs | Expected Outputs & Invariants |
|---|---|---|---|
| **T1-05-01** | All 24 built-in designs exist with unique IDs and WCAG contrast invariants | Enumerate `Designs.BuiltIn`. | Exactly 24 designs (`classic`, `instrument`, `frosted`, `neon`, `paper`, `terminal`, `brutalist`, `aurora`, `liquid`, `material`, `mica`, `dotmatrix`, `hardware`, `aero`, `retro98`, `pocket`, `album`, `blueprint`, `matcha`, `kiln`, `nocturne`, `signalbox`, `marginnotes`, `commanddeck`), 24 distinct IDs; for every built-in: `Contrast(Ink, Panel) >= 4.5`, `Contrast(Ink, Fill[0]) >= 3.0`, opaque `SelectedColor` >= `3.0`, opaque `CardColor` >= `4.5`. |
| **T1-05-02** | `TryColor` parses `#RGB`, `#RRGGBB`, `#AARRGGBB` | `"#FFF"`, `"#0A84FF"`, `"#800A84FF"`, `"#1a2b3c"`. | `0xFFFFFFFF`, `0xFF0A84FF`, `0x800A84FF`, `0xFF1A2B3C`. |
| **T1-05-03** | Custom JSON design inherits from `base` and clamps numeric bounds | JSON with `"name": "Ocean Night!"`, `"base": "instrument"`, `"fill": ["#02060A", "#0B1620"]`, `"fillKind": "diagonal"`, `"accent": "#32ADE6"`, `"corners": 99`, `"edgeWidth": -3`, `"font": "mono"`, `"unknown": 1,` (trailing comma + comment allowed). | `Id == "custom-ocean-night"`, `Instrument == true`, `Fill == [0xFF02060A, 0xFF0B1620]`, `FillKind == "diagonal"`, `Corners == 30`, `EdgeWidth == 0`, `Font == "mono"`, `Description == "Imported"`. |
| **T1-05-04** | `Designs.Current` resolves `Design`, `InstrumentLook`, and `AccentColor` | Test combinations: default `{}` -> `"classic"`; `{InstrumentLook: true}` -> `"instrument"`; `{InstrumentLook: true, Design: "neon"}` -> `"neon"`; `{Design: "classic", AccentColor: "#FF9F0A"}` -> `Accent=0xFFFF9F0A`, `Toggle=null` (`ToggleColor=0xFFFF9F0A`). | Matches expected design ID and accent override (forced opaque `\| 0xFF000000`, clearing `Toggle` so switches follow accent). |
| **T1-05-05** | `Designs.Import` and `Designs.LoadImported` | Import valid JSON file from temp path. | Copies JSON to `<Diag.Folder>/designs/<id>.json`, returns `Design` with `Source == target`; `LoadImported()` loads `*.json` sorted case-insensitively. |
| **T1-05-06** | `Prism Glass` (`liquid`) alpha-blended contrast over black and white | `Designs.Current({Design: "liquid"})`. | `Glass == true`; all `Fill` and `Panel` alphas in `1..=254`; composited over `0x000000` and `0xFFFFFF`, `Ink`, `DimColor`, `FaintColor` all have `Contrast >= 4.5`. |
| **T1-05-07** | `OnColor` readability helper | `0xFF0A84FF` (Classic blue), `0xFFF2F2F2` (light), `0xFFFFD60A` (yellow). | Returns `0xFFFFFFFF` when `Contrast(argb, 0xFFFFFFFF) >= 3.0`, else `0xFF0B0B0C`. |
| **T1-05-08** | Derived color defaults & `coverShade` clamping | Minimal design `{ "name": "Test" }` with `"coverShade": 0.05` and `"coverShade": 5.0`. | `CardColor == WithAlpha(Ink, 0x14)`, `CardStrongColor == WithAlpha(Ink, 0x1F)`, `HoverColor == WithAlpha(Ink, 0x10)`, `SelectedColor == WithAlpha(Ink, 0x26)`, `LineColor == WithAlpha(Ink, 0x14)`, `DimColor == WithAlpha(Ink, 0x99)`, `FaintColor == WithAlpha(Ink, 0x66)`, `Shade` clamped to `[0.2, 1.5]`. |

### Tier 2 — Boundary / Corner / Negative

| ID | Test Name | Preconditions / Inputs | Expected Outputs & Invariants |
|---|---|---|---|
| **T2-05-01** | Missing or whitespace `name` rejected | `{ "fill": "#000" }` or `{ "name": "   " }`. | Returns `false`, `design == null`, error mentions `"name"`. |
| **T2-05-02** | Low ink/panel contrast (< 2.5) rejected | `{ "name": "Low", "ink": "#1E1E20", "panel": "#1E1E20" }` (contrast 1.0) and pair with contrast `2.49`. | Returns `false`, `design == null`, error mentions `"read"` (`"ink" and "panel" are too alike to read.`). |
| **T2-05-03** | Invalid color syntax, non-string color, or invalid enum values | `{"name":"x","accent":"blue"}`, `{"name":"x","accent":123}`, `{"name":"x","font":"Comic Sans"}`, `{"name":"x","fillKind":"radial"}`, `{"name":"x","layout":"grid"}`, `{"name":"x","base":"nope"}`. | All return `false`, `design == null`, error names offending key (`"accent"`, `"font"`, `"base"`, etc.). |
| **T2-05-04** | Non-object root or malformed JSON | `[1, 2]`, `"{ \"name\": "`, `"null"`. | Returns `false`, error mentions `"object"` or `"JSON"`. |
| **T2-05-05** | JSON nesting depth > 8 rejected | Design JSON with `{"name":"deep","x":[[[[[[[[[1]]]]]]]]]} ` (depth > 8). | `MaxDepth=8` triggers `JsonException` -> returns `false`. |
| **T2-05-06** | File > 64 KB rejected on `Import` and skipped on `LoadImported` | 65,537-byte `.json` file. | `Import` returns `(null, "...64 KB at most.")`; `LoadImported` skips oversized files without error. |
| **T2-05-07** | Name > 40 chars, description > 80 chars, > 8 fill colors, symbol-only name | Name = 60 `'A'`s; Description = 120 `'B'`s; `fill` array of 12 colors; Name = `"!!!"`. | Name clipped to 40 chars; Description clipped to 80 chars; `fill` takes first 8 entries only; symbol-only name slugifies to `"custom-design"`. |
| **T2-05-08** | Invalid `AccentColor` in `AppSettings` or unknown `Design` ID | `AppSettings { Design = "gone", AccentColor = "nonsense" }`. | Falls back to `"classic"` with its own `Accent` (`0xFF0A84FF`) and `ToggleColor` (`0xFF30D158`). |
| **T2-05-09** | `Accent` alpha stripped/forced opaque (`\| 0xFF000000`) | JSON `{"name":"AlphaAccent","accent":"#40FF0000"}`. | `design.Accent == 0xFFFF0000` (alpha forced to `0xFF`). |

---

## Feature #6: Motion & Audio/Cover Math

**Authoritative Sources**: `Holm.Core/Spring.cs`, `Holm.Core/CoverMath.cs`, `Holm.Core/LevelEnvelope.cs`, `Holm.Core/AppVolumeList.cs`, `Holm.Tests/JellyTests.cs`, `Holm.Tests/AppVolumeTests.cs`.

### Tier 1 — Happy Path

| ID | Test Name | Preconditions / Inputs | Expected Outputs & Invariants |
|---|---|---|---|
| **T1-06-01** | `Spring.Ease` analytical curves (`Bouncy`, `Snappy`, `Smooth`) | Evaluate `Ease(t)` at `t = 0.0, 0.25, 0.5, 0.75, 1.0` with `Bounce = 1.0, Jelly = false`. | `Ease(0)==0`, `Ease(1)==1`; `Bouncy(0.5) ≈ 1.032184` (overshoots > 1); `Snappy(0.25) ≈ 1.062866`; `Smooth(0.25) ≈ 0.670872`, `Smooth` monotonically <= 1.0. |
| **T1-06-02** | `SpringValue` underdamped, critically damped, and overdamped trajectories | `SpringValue(0)` -> `Retarget(100, 0.36, d)` with `d = 0.64`, `d = 1.0`, `d = 1.3`, stepped at `dt = 1/60`. | Underdamped (`0.64`) overshoots to peak `≈ 107.303`, settles at step 36 (`0.6s`) to exact `100.0, v=0, IsSettled=true`; critically damped (`1.0`) never overshoots, settles at step 30 (`0.5s`); overdamped (`1.3`) settles at step 46 (`0.767s`). |
| **T1-06-03** | `SpringValue` mid-flight `Retarget` and `Kick` preserve momentum | Step `SpringValue(0 -> 100)` for 5 frames (`v ≈ 805`), then `Retarget(20, 0.36, 0.64)` or `Kick(200)`. | Velocity is preserved on `Retarget` (continuous position, no snap); `Kick` adds `deltaVelocity` and clears `IsSettled`. |
| **T1-06-04** | `Spring.Jelly` mode behavior | `Spring.Jelly = true`: run `SpringValue(0 -> 100, 0.36, 0.64)` at `dt=1/60`; also check `Spring.Smooth.Ease(1)`. | Peak > 150 (`≈ 161.85`), peak > normal peak + 30, settles in < 10s (`≈ 3.57s`, frame 214); `Smooth` (`d >= 1`) still glides without overshoot. |
| **T1-06-05** | `CoverMath.Backdrop` & `ShadeFor` on 24×24 BGRA image | Deterministic 24×24 BGRA gradient image and solid red `(0,0,255,255)` image. | Returns exact average luminance (`≈ 0.454980` for gradient, `0.2126` for solid red), mutates BGRA in-place with 3-pass radius-2 box blur + `1.35x` saturation boost + alpha `255`; `ShadeFor` returns `0.516462` (gradient) and `0.25` (red). |
| **T1-06-06** | `CoverMath.Accent` extracts saturated hue vs neutral fallback | 24×24 gradient BGRA, solid red BGRA, neutral grey `(120,120,120,255)` BGRA. | Gradient -> `(188, 192, 255)`; solid red -> `(255, 50, 50)`; grey (`sat < 0.18`) -> `(235, 235, 240)`. |
| **T1-06-07** | `LevelEnvelope` AGC, attack/release & 64-slot ring bar indexing | Push 17 RMS values `[0.01, 0.02, ..., 0.4]` and read `Bar(0..3, 4)`. | `Bar(3, 4)` reads newest (`_write - 1`), `Bar(0, 4)` reads 12 slots earlier (`Step=4`); values match `[0.995157, 0.732568, 0.737194, 0.871754]`, `peak ≈ 0.473177`; `Clear()` zeroes history and resets `_peak = 0.02`. |
| **T1-06-08** | `AppVolumeList.Build` & `Describe` | Multi-session browser + Spotify + Zoom + Discord; `Describe(0.62, false)` / `Describe(0.5, true)`. | Groups case-insensitively by `ExePath` (`max` volume, `All` muted, `Any` active); playing apps first, then alphabetical; `Describe` -> `"62 %"`, `"Muted"`. |

### Tier 2 — Boundary / Corner / Negative

| ID | Test Name | Preconditions / Inputs | Expected Outputs & Invariants |
|---|---|---|---|
| **T2-06-01** | `Spring.Bounce` clamping `[0, 1.5]` | Set `Spring.Bounce = -1.0` and `Spring.Bounce = 3.0`. | Clamped to `0.0` (behaves like `Smooth`, `Damping == 1.0`) and `1.5`. |
| **T2-06-02** | `SpringValue` `dt <= 0`, already settled, and `Response < 0.05` | `Step(0)`, `Step(-0.1)`, `Retarget(100, 0.001, 0.01)`. | `Step(<=0)` is a no-op; `Response` clamped to `>= 0.05 * ResponseScale`; `Damping` clamped to `[MinDamping, 1.5]`. |
| **T2-06-03** | `SpringValue` `Snap` & within-tolerance `Retarget` | `SpringValue(100)`, `Retarget(100.1, 0.36, 0.64)` (within `posTol=0.25`, `velTol=3.0`). | `Snap` sets `Value=Target`, `Velocity=0`, `IsSettled=true`; within-tolerance `Retarget` snaps directly to `Target` with `IsSettled=true`. |
| **T2-06-04** | `CoverMath.ShadeFor` boundary clamping | `luminance = 0.0`, `0.01`, `1.0`, `2.0`. | Clamped to `[0.25, 0.8]`: `0.0` -> `0.25` (wait: `1 - 0.22/0.01 = -21` -> `0.25`), `1.0` -> `0.78`, `2.0` -> `0.8`. |
| **T2-06-05** | `CoverMath.Accent` all-black image (`total > 0` without NaN) | 24×24 all-zeros `(0,0,0,255)`. | `weight = 0.02` avoids div-by-zero; `s = 0 < 0.18` -> returns `(235, 235, 240)`. |
| **T2-06-06** | `LevelEnvelope.Push` NaN, Infinity, negative, >1, and noise floor | Push `NaN`, `+Inf`, `-0.5`, `5.0`, `0.0004`. | `NaN`/`Inf`/`-0.5` treated as `0`; `5.0` clamped to `1.0`; `< 0.0005` maps to `level=0` (decays via `Release=0.15`). |
| **T2-06-07** | `LevelEnvelope.Bar` out-of-range bar indices | `Bar(-5, 4)` and `Bar(99, 4)`. | Clamped to `bar=0` and `bar=3`; no index out of bounds. |
| **T2-06-08** | `AppVolumeList.Build` filtering & 6-row cap | SystemSounds (`system:true`), `Expired`, `pid:0`, `ownProcessId`, empty `ExePath` (different PIDs), 10 distinct apps. | Leaves out system sounds, expired, pid 0, own PID; empty `ExePath` uses `"pid:<pid>"` (stays separate); caps output at `MaxRows = 6`. |

---

## Feature #7: Core Utilities & Productivity Tools Logic

**Authoritative Sources**: `NotchPlacement.cs`, `HomeLayout.cs`, `Sky.cs`, `BigClock.cs`, `Calculator.cs`, `Notepad.cs`, `Reminders.cs`, `Countdown.cs`, `SleepTimer.cs`, `ClipboardHistory.cs`, `ColorPick.cs`, `Achievements.cs`, `Today.cs`, `Shelf.cs`, `Verity.cs`, and their corresponding `Holm.Tests/*.cs` files.

### Tier 1 — Happy Path

| ID | Test Name | Preconditions / Inputs | Expected Outputs & Invariants |
|---|---|---|---|
| **T1-07-01** | `NotchPlacement` centering, drag positioning & scale fitting | `Left(0, 1920, 560, null)` -> `680`; `Left(-1920, 0, 560, 0.5)` -> `-1240`; `Fraction(-1920, 0, 560, -900)` round-trip; `FitScale(1.3, 540, 607) * 540` -> `605`. | Exact pixel positions and fitted width preserved across `AppSettings` round-trip. |
| **T1-07-02** | `HomeLayout` default, move/hide/swap & sparse save | `HomeLayout.Read({})` -> `IsUsual==true`; `Move(Status, 0)`, `Hide(Today, true)`, `Swap(Main, true)`, `MoveTool(Color, 0)`, `HideTool(Color, true)`, `Write` -> `Read`. | Usual writes empty lists; customized layout survives round-trip; moving back restores `IsUsual==true` and clears `HomeSections`/`HomeTools`. |
| **T1-07-03** | `HomeLayout.Arrange` forward-compatibility | `Arrange(["status","tools","main","live"], UsualSections)` (missing `"today"`, `"shelf"`). | Inserts missing sections right after their usual predecessor: `["status","tools","main","today","live","shelf"]`. |
| **T1-07-04** | `Sky.For` & `Sky.Greeting` time-of-day & weather | Morning/afternoon/evening/night hours (`5..11`, `12..17`, `18..22`, `23..4`), `Rain`, `Snow`, `Fog`, `Cloudy`, `Clear`, `FirstName("Lena Hoffmann")`. | Exact RGB pairs & `Stars` flag (`Stars==true` only on clear night or snow at night); `"Good morning, Lena"`, `"Hello, night owl"`. |
| **T1-07-05** | `BigClock` style cycling, color normalization & formatting | `NextStyle("light" -> "bold" -> "mono" -> "light")`, `NormalizeColor(" AMBER ")`, `FormatTime`/`FormatSeconds`/`FormatDate`. | Cycles styles; normalizes to 6 keys; formats `"14:05"`, `":09"`, `"Tuesday, October 27"`. |
| **T1-07-06** | `Calculator.Evaluate` & `Format` parity (30+ cases) | `"1+2"`, `"2+3*4"`, `"2^3^2"`, `"-2^2"`, `"(-2)^2"`, `"50 + 15%"`, `"80 - 25%"`, `"12,5 × 4 + 15%"`, `"2(3+4)"`, `"2pi"`, `"ln(e)"`, `"sin(pi)"`, `"sqrt 2 ^ 2"`, `"1 000 000 / 4"`, `"3 * 4 ="`, `Format(1.0/3)`, `Format(0.1+0.2)`. | Exact double results (`512`, `-4`, `4`, `57.5`, `60`, `57.5`, `14`, `2*pi`, `1`, `0`, `2`, `250000`, `12`); `Format` outputs `"0.333333333333"`, `"0.3"`. |
| **T1-07-07** | `Notepad` clamping, preview & persistence | `Clamp(4050 'a's)`, `Preview("\n\n  Call Lena  \nBuy milk")`, `Preview(200 'x's, 20)`. | Clamped to `4000`; preview `"Call Lena"`; long preview 20 chars + `"…"`; survives `settings.json`. |
| **T1-07-08** | `ReminderParser` (EN/DE relative & wall-clock) & `ReminderList` | EN/DE inputs from `ReminderParserTests` (`"20 min Wäsche"`, `"1,5 Stunden lernen"`, `"14:30 Zahnarzt"`, `"9 Uhr Arzt"`, `"2:30pm pick up the kids"`, `"übermorgen 10:00 Termin"`), `Describe`, `TakeDue`, `Wait`. | Exact UTC due times, tidied capitalized text, `"in 20 min"`/`"today at 14:30"`/`"Fri at 13:05"`, `Wait` capped at 15 min, missed reminders returned sorted on `TakeDue`. |
| **T1-07-09** | `Countdown` & `SleepTimer` lifecycle & formatting | `Countdown(5m)`: `Remaining`, `Pause`/`Resume`, `Add` (running/paused/after expiry), `Format`/`Describe`; `SleepTimer`: `Start(30m)`, `TakeDone` once, `Short`, `UntilNextMinute`. | Exact clock-anchored remaining time unaffected by tick delays; `Countdown.Format(299.2s) == "5:00"`, `SleepTimer.Short(59s) == "< 1 min"`, `TakeDone` fires once and clears. |
| **T1-07-10** | `ClipboardHistory` LRU, `ClipboardPrivacy` & `ClipboardWipe` | Add 21 entries (`Max=20`), `Bump`, `TextKey`/`ImageKey`, `Preview`, `Ago`, `ClipboardPrivacy.Judge`, `ClipboardWipe(seq)`. | Keeps newest 20, returns evicted entry; dedupes by SHA-256 key; `ExcludeClipboardContentFromMonitorProcessing` -> `Private`, `Clipboard Viewer Ignore` -> `Skip`; `Wipe` fires once after 30s only if sequence unchanged. |
| **T1-07-11** | `ColorPick` hex, BGRA pixel read, arrow step & loupe flip | `Hex(10,132,255)`, `At(bgra, stride=12, 1, 1)`, `Step(VK, shift)`, `LoupeAt` on primary and negative-coordinate multi-monitor `Area(-2560,-200,0,1240)`. | `"#0A84FF"`, `(10, 132, 255)`, `1 px` / `10 px` with Shift, flips within display bounds. |
| **T1-07-12** | `AchievementBook` counters, unlocks, streak & `achievements.json` persistence | All 22 achievements & 18 counters; `Add`/`Set`, `Used(localNow)` consecutive days + 02:00-03:59 Night Owl; `Export`/`Import` (`AchievementsSync.Merge`); save & reload `achievements.json`. | Unlocks fire `Unlocked` event once per achievement with Unix timestamp; streak increments on consecutive day; atomic `.tmp` move persists `Counters`, `Unlocked`, `StreakDay`. |
| **T1-07-13** | `Today` idle status priority & cards | `Pick(nextReminderUtc, now, shelfCount)`, `NoteCard(note)`, `ReminderCard(next, now)`. | Reminder within `12h` -> `IdleStatus.Reminder`, else `shelfCount > 0` -> `Shelf`, else `None`; `NoteCard` formats 0/1/2/N lines (`"… · +2 more"`). |
| **T1-07-14** | `Shelf` add/dedupe/cap/remove/prune/DisplayName | Add existing + duplicate + non-existent; overflow `Max=30`; case-insensitive `Remove`; `Prune` deleted file; `DisplayName("C:\\Users\\me\\Photos\\")`, `"D:\\"`. | Caps at 30 (evicts oldest); `DisplayName` -> `"Photos"`, `"D:\\"` cross-platform. |
| **T1-07-15** | `Verity.Mood` priority & `VerityRoam` physics | `Mood` across day/night/music/pet/hungry (`8h`); `VerityRoam` free zones, `Jump`, `Feed`+`Eat`, `Grab`+`HoldAt`+`Throw`. | Priority: `Happy` (`<2.5s`) > `Dancing` > `Asleep` (`23:00..06:59`) > `Hungry` (`>=8h`) > `Awake`. Stays inside floor/headroom/free stretches, eats treat and emits `Ate`. |
| **T1-07-16** | `ReminderParser` DST transitions (`Europe/Zurich`) | `2026-03-29T00:45Z` (spring forward) and `2026-10-24T23:45Z` (fall back) with `"2 h laundry"`. | Relative durations add exact elapsed UTC (`now.AddHours(2)`), `Kind == Utc`. |

### Tier 2 — Boundary / Corner / Negative

| ID | Test Name | Preconditions / Inputs | Expected Outputs & Invariants |
|---|---|---|---|
| **T2-07-01** | `NotchPlacement` NaN/Infinity & tiny display width | `Left(0, 1920, 560, NaN/Inf)`, `Left(0, 400, 560, 0.9)`, `FitScale(1.5, 700, 400)`. | Falls back to center `680`; clamps `x` to `left=0`; `FitScale * 700 == 398` (`availableWidth - 2`). |
| **T2-07-02** | `HomeLayout` unknown/duplicate names & non-hideable sections | `{"HomeSections":["status","bogus","main","status","tools"],"HomeHidden":["main","shelf","live"]}`, `Move("nothing", 0)`, `Move("tools", 99)`, `Move("status", -3)`. | Unknown/duplicate dropped; `main`/`live`/`shelf` cannot be hidden (`Hidden` empty); indices clamped; unknown move is no-op. |
| **T2-07-03** | `Sky.FirstName` rejects digits, symbols, >20 chars, blank | `"user123"`, `"@alice"`, `new string('a', 21)`, `"   "`, `null`. | Returns `null`; `Greeting` omits name (`"Good morning"`). |
| **T2-07-04** | `Calculator.Evaluate` rejects invalid, incomplete, >300 chars, domain errors | `""`, `"   "`, `"1+"`, `"(1+2"`, `"1/0"`, `"2*/3"`, `"hello"`, `"Process.Start(\"calc\")"`, `"sqrt(-1)"`, `"10^400"`, `new string('1', 301)`. | All return `null`; `Format(-0.0)` and `Format(1e-17)` return `"0"`. |
| **T2-07-05** | `Notepad` null/whitespace preview & max length clamp | `Preview(null)`, `Preview("\n  \r\n")`, `Clamp(new string('a', 4001))`. | Previews return `""`; `Clamp` returns exactly 4000 chars. |
| **T2-07-06** | `ReminderParser` rejects invalid times, >7 days, >200 chars, non-ASCII digits | `""`, `"laundry"`, `"buy 3 apples"`, `"25:00 nope"`, `"today 09:00 dentist"`, `"13pm nope"`, `"0 min nothing"`, `"30 days holiday"`, `"200 h too far"`, `"99999999999999999 hours laundry"`, `"100 h 100 h too far in total"`, `"١٤:٣٠ dentist"`, 201-char string. | All return `false`. Also invalid DST spring-forward wall-clock time (e.g. `02:30` on `2026-03-29` in `Europe/Zurich`) returns `false`. |
| **T2-07-07** | `Countdown` zero/negative length & negative `Format` | `new Countdown(TimeSpan.Zero, T0)`, `Countdown.Format(TimeSpan.FromSeconds(-3))`. | Zero/negative length throws `ArgumentOutOfRangeException`; `Format(-3s)` returns `"0:00"`. |
| **T2-07-08** | `ClipboardHistory.Worth` & `ClipboardWipe` edge cases | `Worth(null)`, `Worth("")`, `Worth(" \r\n ")`, `Worth(200_001 chars)`; `Wipe.TakeDue(42)` after `Arm(41)`. | `Worth` returns `false`; `TakeDue(42)` returns `false` and disarms. |
| **T2-07-09** | `AchievementBook` corrupt JSON & negative/unchanged counter | `achievements.json` contains `"{bad json"`; `Set("songs", 0)` when already `0`. | Recovers cleanly with empty book; unchanged `Set` does not fire `Unlocked` or `Changed`. |
| **T2-07-10** | `AchievementBook` `AppSettings.ReadOnly` suppresses save | `AppSettings.ReadOnly = true`; `book.Add("songs", 1)`. | Counter updates in memory, `achievements.json` is NOT written on disk. |
| **T2-07-11** | `Shelf` ignores whitespace/missing paths & duplicates | `Add(shelf, [" ", null, missingPath, duplicateCaseVariant])`. | `added == 0`; shelf unchanged. |
| **T2-07-12** | `Verity` clock-set-back pettedAt & cramped seat (`44px`) | `Verity.Mood(Noon, false, Noon.AddSeconds(5))` (future `pettedAt`); `VerityRoam.SetFloor(44, [(4,44)])`. | Future `pettedAt` is NOT `Happy` (`Awake`); on 44px seat (`< HopStep`), `X` stays fixed instead of twitching. |
| **T2-07-13** | `VerityRoam` huge frame `dt = 10.0s` & out-of-bounds `Throw` | `Step(10.0, Awake)` (clamped to `0.1s`); `Throw(5000, 5000)` (clamped to `±900, ±600`). | Never teleports outside `[Lowest, Highest]` or `[0, _headroom]`. |
| **T2-07-14** | `BigClock` unknown/null style & color | `NormalizeStyle("unknown")`, `NormalizeStyle(null)`, `NormalizeColor("purple")`, `NormalizeColor(null)`. | Falls back to `"light"` and `"white"`. |
| **T2-07-15** | `ColorPick.Step` non-arrow keys & `LoupeAt` screen-smaller-than-loupe | `Step(0x0D, false)` (Enter); `LoupeAt` near corners. | `Step` returns `(0, 0)`; `LoupeAt` clamps within display bounds. |
| **T2-07-16** | `Today.Pick` boundary at exact 12h vs 12h+1s | `Pick(Now + 12h, Now, 0)` vs `Pick(Now + 12h + 1s, Now, 0)`. | Exact `12h` -> `IdleStatus.Reminder`; `12h+1s` -> `IdleStatus.None` (or `Shelf` if `shelfCount > 0`). |

---

## Feature #8: System & Online Monitors

**Authoritative Sources**: `DiskSpace.cs`, `UsbDrives.cs`, `VpnNames.cs`, `Outage.cs`, `Browsers.cs`, `Calls.cs`, `CallPause.cs`, `CapsKey.cs`, `FolderPack.cs`, `QuietHours.cs`, `SensorUse.cs`, `Weather.cs`, `SpeedTest.cs`, `NetworkInfo.cs`, `AiUsage.cs`, `ClaudeLimits.cs`, `Focumon.cs`, and matching `Holm.Tests/*.cs`.

### Tier 1 — Happy Path

| ID | Test Name | Preconditions / Inputs | Expected Outputs & Invariants |
|---|---|---|---|
| **T1-08-01** | `DiskSpace` hysteresis warning & formatting | `ShouldWarn` across `200GB -> 80GB -> 70GB -> 110GB -> 95GB -> 130GB -> 90GB` on 1000GB drive; `Describe(8.4GB, 100GB)`. | Warns once at `80GB`, stays suppressed at `70GB`/`110GB`/`95GB`, resets at `130GB` (`>=12GB && >=12%`), warns again at `90GB`; `Describe` -> `"8.4 GB free · 8 %"`. |
| **T1-08-02** | `UsbDrives` bitmask letters & size formatting | `Letters(0b101100)` (`C, D, F`), `Describe(32GB, 12GB)`, `Describe(512MB, 256MB)`. | Letters `['C','D','F']`; formatted strings `"32 GB · 12 GB free"`, `"512 MB · 256 MB free"`. |
| **T1-08-03** | `VpnNames` recognition, Tailscale exit node & Unix tunnels | Windows adapters (`NordLynx`, `ProtonVPN`, `wg-home`, `TAP-Windows`, `Cisco AnyConnect`, `PANGP`, `Mullvad`, `Ppp` `"Work VPN"`, `Tailscale` w/ `100.70.215.36`, `Tailscale` exit node) + Linux `UnixTunnel` (`wg0`, `tun0` w/ IPv4). | Maps to exact labels (`"NordVPN"`, `"Proton VPN"`, `"WireGuard"`, `"OpenVPN"`, `"Cisco AnyConnect"`, `"GlobalProtect"`, `"Mullvad"`, `"Work VPN"`, `"Tailscale"`, `"Tailscale · exit node"`, `"VPN"`); full VPN wins over non-exit Tailscale. |
| **T1-08-04** | `Outage` grace period, duration reporting & formatting | `HasInternet(0x40)`/`(0x400)` -> `true`; `Lost(T0)` -> `StillLost(T0+1s)==false` -> `StillLost(T0+2s)==true` -> `StillLost(T0+3s)==false` -> `Back(T0+3m)==3m`; `Describe(40s/185s/3600s/3900s)`. | Tells outage once after `2s` grace, returns elapsed duration on `Back`; `Describe` -> `"40 s"`, `"3 min"`, `"1 h"`, `"1 h 5 min"`. |
| **T1-08-05** | `Browsers.Is` & `Calls` / `CallPause` | `Browsers.Is("chrome"/"msedge"/"Firefox"/"brave")`; `Calls.Current` prefers native call app over browser, longest running first; `CallPause` pauses on call start and resumes on call end. | Exact call title (`"Discord call"`, `"Call in Edge"`); `CallPause` sets `pause=true` then `resume=true` on call end if Holm paused it. |
| **T1-08-06** | `CapsKey` debounces key auto-repeat | `Pressed(0x14, down:true, up:false)` x3 -> `up:true` -> `down:true`. | Returns `true, false, false, false, true`. |
| **T1-08-07** | `FolderPack` packs folder, avoids name collision & cleans up | Folder `"Holiday photos"` with nested subdirs & files; duplicate `"Docs"` folders; `Forget([zip, external])`. | Creates `"Holiday photos.zip"` with `"Holiday photos/..."` entries, second `"Docs"` -> `"Docs (2).zip"`, `Forget` deletes only files inside `tempFolder`. |
| **T1-08-08** | `QuietHours` overnight/daytime windows, VIP matching & recent people | `"22:00"` to `"07:00"`, `"12:00"` to `"14:00"`, VIPs `["app:teams", "who:Lena"]`, `RecentPeople`. | Overnight `[22:00, 07:00)` silences at `23:00`/`06:59`, allows at `07:00`; `"app:teams"` & `"Lena Hoffmann"` bypass quiet hours; `RecentPeople` dedupes newest first. |
| **T1-08-09** | `Weather` Open-Meteo parsing & WMO code mapping | Mock geocode & forecast JSON (`temperature_2m`, `weather_code`, `is_day`, `minutely_15` precipitation); `Due(lastUtc, nowUtc)`. | Parses `WeatherPlace` (`"Zurich, Zurich, Switzerland"`), `WeatherNow` with `RainNote` (`"Rain in 15 min · 1.2 mm"`), WMO codes `0..99`, `Degrees(-0.4) == "0°"`, `Every == 30 min`. |
| **T1-08-10** | `SpeedTest` math, `ServerOf` & link formatting | `ServerOf("a5a57e1c9a8759fd-GVA")`, `Median`, `Mbps`, `Rate` (post-warmup), `FormatMbps`, `FormatPing`, `DescribeLink`, `FormatLinkSpeed`. | `"GVA"`; `FormatMbps(940/87.42/3.214)` -> `"940"`, `"87.4"`, `"3.21"`; `FormatLinkSpeed(1_000_000_000)` -> `"1 Gbps"`, `866_700_000` -> `"866 Mbps"`. |
| **T1-08-11** | `NetworkInfo` formatting & `Rows` | `FormatMac([0xA4,0x5E,0x60,0x12,0xAB,0xCD])`, `Show("fe80::1%12")`, `Rows(wifiLink, details)`. | `"A4-5E-60-12-AB-CD"`, `"fe80::1"`, ordered label/value rows omitting empty values. |
| **T1-08-12** | `AiUsage` Claude Code 5h windowing, incremental tail & subagents | JSONL logs in `<dir>/projects/.../*.jsonl` (including duplicate message IDs, `subagents/` folder, partial trailing line, `tool_use` steps). | Deduplicates message IDs keeping last usage, ignores `cache_read_input_tokens`, aligns 5h window to full hour, excludes subagents from `Active`, reads incremental bytes only. |
| **T1-08-13** | `AiUsage` Codex rollout limits, command steps & staleness | JSONL `rollout-*.jsonl` (`session_meta`, `token_count` `rate_limits`, `function_call`, `task_complete`). | Parses `primary`/`secondary` limits & `WeekPercent` (only when `window_minutes==10080`), clears removed secondary limits, marks `IsStale` after 15m or expired `ResetsAt`. |
| **T1-08-14** | `ClaudeLimits` OAuth JSON parsing & credential expiry | Mock Anthropic `/api/oauth/usage` JSON (`limits[]` + `five_hour` / `seven_day` fallback without twins). | Parses & clamps `[0,100]`, orders `session`/`five_hour` first, deduplicates twins by alias/label/reset, respects 5-min floor & 401 single retry. |
| **T1-08-15** | `Focumon.TryParse` & `FocumonLink` valid extension POST | `POST /focumon`, `Host: 127.0.0.1:<port>` or `localhost:<port>`, `Origin: chrome-extension://abc` or `moz-extension://xyz`, `X-Holm-Focumon: 1`, valid JSON (`focus`/`break`/`idle`/`gone`). | Returns `204 No Content`, fires `Updated` (with countdown/count-up anchor) or `Gone`; `Format` outputs `"24:13"` / `"1:02:03"`; stale after `150s`. |
| **T1-08-16** | `FolderPack` symlink/reparse skipping & empty folder | Folder containing an empty dir and a symlinked dir/file. | Empty folder produces `"Empty/"` entry; symlinks/reparse points are skipped (no infinite loop / external file leak). |

### Tier 2 — Boundary / Corner / Negative

| ID | Test Name | Preconditions / Inputs | Expected Outputs & Invariants |
|---|---|---|---|
| **T2-08-01** | `DiskSpace` unknown drive (`total=0`) & boundary (`10%`, `10GB`) | `IsLow(0, 0)`, `IsLow(100GB, 1000GB)`, `IsLow(10GB, 64GB)`, `IsLow(9GB, 64GB)`. | `(0,0)->false`, `(100,1000)->false`, `(10,64)->false`, `(9,64)->true`. |
| **T2-08-02** | `VpnNames` ignores virtual non-VPNs, disconnected & non-tailnet Tailscale | Hyper-V `vEthernet`, WSL, Docker, Teredo, Bluetooth, disconnected `TAP-Windows`, Tailscale w/ only `fe80::1`/`169.254.12.3`; Linux `utun0` w/ only IPv6. | All return `null` (not misidentified as VPN). |
| **T2-08-03** | `Outage` short drop (<2s), sleep hush & captive portal | `Lost(T0)` -> `Back(T0+1s)`; `Hush(T0+30s)` -> `Lost(T0+5s)`; `HasInternet(0x20)` (local-only). | Short drop returns `null` & never tells; hushed drops ignored; local-only connectivity returns `false`. |
| **T2-08-04** | `CallPause` user override, player switch & late-playing report | Resume music during call -> `Holding=false`; switch to `"Chrome"` -> `Holding=false`; late `playing=true` before `playing=false` -> still holds. | Holm never overrides user's manual resume/stop or different player. |
| **T2-08-05** | `CapsKey` ignores other keys & non-Caps releases | `VK=0x41` (`A`), `0x10` (`Shift`), `0x90` (`NumLock`), release of `0x41` while Caps held. | All return `false`; held state undisturbed. |
| **T2-08-06** | `FolderPack` cancellation & external path `Forget` protection | Pre-cancelled `CancellationToken`; `Forget(["/outside/keep.zip"], tempFolder)`. | Cancelled `Pack` deletes partial `.zip` and throws; `Forget` never deletes files outside `tempFolder`. |
| **T2-08-07** | `QuietHours` invalid times, equal times, substring VIPs & regex chars | `Parse("24:00"/"22"/"abc"/null)`, `IsQuiet(08:00, 08:00, 08:00)`, `who:Lena` against `"Magdalena"`, `who:Team (Berlin)`, `who: `, `app:`. | Invalid/equal never quiet; `"Magdalena"` is NOT a VIP; regex chars escaped literally; blank entries match nothing. |
| **T2-08-08** | `Weather` empty geocode results & missing `minutely_15` | `{"generationtime_ms":0.1}` (no `results`); forecast without `minutely_15`. | `ParsePlace` returns `null`; `ParseForecast` returns `WeatherNow` with `RainInMinutes == null`. |
| **T2-08-09** | `SpeedTest.ServerOf` malformed headers & `Mbps` zero/negative | `ServerOf(null)`, `ServerOf("abc")`, `ServerOf("abc-")`, `ServerOf("abc-12")`, `ServerOf("abc-toolong")`, `Mbps(0, 1s)`, `Mbps(100, 0s)`. | All `ServerOf` return `null`; `Mbps` returns `0`. |
| **T2-08-10** | `NetworkInfo` empty/zero MAC & missing adapter | `FormatMac([])`, `FormatMac([0,0,0,0,0,0])`, `Rows(null, null)`. | `FormatMac` returns `null`; `Rows` returns empty list. |
| **T2-08-11** | `AiUsage` missing dirs, >8MB log tailing & corrupt JSONL lines | Non-existent dir; >8MB user message before assistant line; `"not json\n"`. | Missing dir returns `null`; >8MB reads last `FirstRead` (8MB) safely (plus Codex first 64KB for `cwd`); corrupt lines skipped. |
| **T2-08-12** | `ClaudeLimits` expired token & 429 exponential backoff | Credential `expiresAt <= now + 1m`; HTTP `429` with/without `Retry-After`. | Expired token is NOT sent to Anthropic (sets `Problem`); 429 backs off `60s * 2^n` up to `15m` (or `Retry-After` if larger) and preserves prior `Limits`. |
| **T2-08-13** | `FocumonLink` rejects web pages, bad Host, missing header & wrong method/path | `Origin: https://www.focumon.com` / `https://evil.example` / `null`; `Host: evil.example` / `127.0.0.1:1234`; `X-Holm-Focumon` missing; `GET` / `OPTIONS` / `/other`; `Content-Length: 4097` / `-1`. | Returns `403 Forbidden`, `405 Method Not Allowed`, `413 Payload Too Large`, or `400 Bad Request`; `Updated` never fires. |
| **T2-08-14** | `Focumon.TryParse` & `SafeImage` reject invalid payloads & non-monster URLs | `v!=1`, unknown `phase`, negative/missing/>86400s `seconds`, depth>4, `http://`, `evilfocumon.com`, `/assets/logo/...`, `:8443`, `user:pass@`. | `TryParse` returns `null, gone=false`; bad `image` dropped (`ImageUrl=null`) while valid status fields are preserved; `FocumonLink.TryStart(busyPort)` returns `null` without crashing. |
| **T2-08-15** | `Browsers.Is` & `Calls.IsCallApp` reject non-matching apps | `Browsers`: `""`, `"explorer"`, `"Spotify"`, `"chromedriver"`; `Calls`: `"obs64"`, `"Resolve"`, `"Microsoft.WindowsSoundRecorder"`. | All return `false`; `Calls.Current` returns `null` when only `obs64` (mic) and `ms-teams` (camera only) are active. |
| **T2-08-16** | `NetworkInfo` filters out Windows `fec0:0:0:ffff::` site-local DNS & link-local IPv6 | NIC with `fe80::1`, `127.0.0.1`, `fec0:0:0:ffff::1` DNS. | Link-local/loopback unicast and site-local DNS placeholders excluded. |

---

## Feature #9: Notifications & Updates Core

**Authoritative Sources**: `Notify/DownloadWatcher.cs`, `Notify/Messengers.cs`, `Notify/NotificationBadges.cs`, `Updates/UpdateService.cs`, `Updates/UpdateInstaller.cs`, `Holm.Tests/DownloadWatcherTests.cs`, `Holm.Tests/MessengersTests.cs`, `Holm.Tests/UpdateInstallerTests.cs`.

### Tier 1 — Happy Path

| ID | Test Name | Preconditions / Inputs | Expected Outputs & Invariants |
|---|---|---|---|
| **T1-09-01** | `DownloadWatcher` Chrome lifecycle (`Unconfirmed -> named -> final`) | Watch temp dir; create `Unconfirmed 123456.crdownload`, rename to `photo.jpg.crdownload`, append 50KB, rename to `photo.jpg`. | Fires `Started` (`Name==""`), `Updated` (`Name=="photo.jpg"`, `Bytes==51000`), `Finished` (`photo.jpg`, `51000`), `Active` empty, no `Cancelled`. |
| **T1-09-02** | `DownloadWatcher` Firefox `.part` & copy-instead-of-rename | 1) Empty `notes.pdf` + `notes.pdf.part` -> delete empty + move `.part` -> `notes.pdf`. 2) `data.csv.part` -> write `data.csv` + delete `.part`. | Both fire `Started` once and `Finished` once (no `Cancelled`). |
| **T1-09-03** | `DownloadWatcher` speed smoothing & `NameOf` | Append 200KB chunks across ticks; test `NameOf` on `.crdownload`, `.part`, `.opdownload`, `"Unconfirmed 123456.crdownload"`, `"Nicht bestätigt 987.crdownload"`. | `BytesPerSecond > 0` during growth, decays to `0` after stall; `NameOf` strips extensions and returns `""` for Chrome placeholders. |
| **T1-09-04** | `Messengers` app ID, process, display name & web host recognition | All 6 messengers (`whatsapp`, `discord`, `outlook`, `telegram`, `signal`, `slack`), `ForApp`, `ForProcess`, `Parse` (native, email, empty lines, browser `web.whatsapp.com`/`discord.com`/`outlook.office.com`). | Exact `Key`, `Title`, `Text` (whitespace-collapsed), `Site`; browser site line stripped from `Text`. |
| **T1-09-05** | `BadgeCounter` state transitions | Initial `Update(3)` -> `Update(5)` -> `Update(1)` -> `Update(0)` -> `Update(1)` -> `MarkSeen()` -> `Update(3)` -> `Reset()`. | Initial returns `false` (`Unread=3`); increase returns `true`; decrease lowers `Unread`; `MarkSeen()` clears `Unread` until next increase; `refreshed && count>0` resets `_seen=0` and returns `true`. |
| **T1-09-06** | `NotificationBadges.Stamp` & `CountFor` | `wpndatabase.db` + `-wal` + `-shm` (48B header); `CountFor({"5319275A.WhatsAppDesktop!App": "3"}, whatsapp)`. | `Stamp` changes when first 48 bytes of `-shm` change; `CountFor` returns `3`. |
| **T1-09-07** | `UpdateService.CheckAsync` valid GitHub stable release JSON | Mock HTTP `200 OK` JSON from `/repos/ademerci/Holm/releases/latest` with `tag_name: "v99.0.0"`, `draft: false`, `prerelease: false`, exact asset `Holm-99.0.0-win-x64.zip`, `state: "uploaded"`, `digest: "sha256:<64hex>"`, matching `browser_download_url`. | Returns `UpdateRelease(99.0.0, "v99.0.0", ...)` with lowercase 64-hex `Sha256`. |
| **T1-09-08** | `UpdateInstaller.CreatePlan` & `DownloadCleanupRoot` valid staging | Valid target exe, separate staged exe matching `expectedVersion`, writable dir, `Holm-update-<32hex>/<32hex>/Holm.exe` in `%TEMP%`. | Creates `InstallPlan` with SHA-256 hashes, `ParentId`/`ParentStartTicks`, `DownloadCleanupRoot` populated; full Windows helper replaces, restarts & cleans up. |

### Tier 2 — Boundary / Corner / Negative

| ID | Test Name | Preconditions / Inputs | Expected Outputs & Invariants |
|---|---|---|---|
| **T2-09-01** | `DownloadWatcher` cancellation, leftovers & non-temp files | Delete `big.iso.crdownload` (no final file); pre-existing `old.zip.crdownload`; `notes.txt` -> `notes2.txt`. | `big.iso.crdownload` fires `Cancelled` (not `Finished`); leftovers & non-temp files produce zero events. |
| **T2-09-02** | `Messengers` excludes Microsoft Teams & unknown/long-line browser notifications | `MSTeams`, `MicrosoftTeams`, `com.squirrel.Teams.Teams`, `"Microsoft Teams"`, `"ms-teams"`, browser toast with `teams.microsoft.com` or >60-char news line mentioning `discord.com`. | All return `null`. |
| **T2-09-03** | `NotificationBadges.Stamp` missing DB & `CountFor` non-numeric glyph | Non-existent folder; `CountFor({"whatsapp":"activity"}, whatsapp)`. | `Stamp` returns `null`; `CountFor` returns `null`. |
| **T2-09-04** | `UpdateService.CheckAsync` skips drafts, prereleases, same/older version & rate limits | `draft:true`, `prerelease:true`, `tag_name:"v1.0.0"` when current `1.0.0`, HTTP `404`, HTTP `403`/`429`, metadata > 1 MB. | Draft/prerelease/older/404 return `null`; 403/429 throws `HttpRequestException`; >1MB throws `InvalidDataException`. |
| **T2-09-05** | `UpdateService.CheckAsync` rejects tampered asset URL, missing digest, >256MB or wrong state | `browser_download_url` pointing to `evil.example`, missing `sha256:` digest, `size > 256 MiB`, `state: "starter"`. | All throw `InvalidDataException`. |
| **T2-09-06** | `UpdateService.DownloadAsync` rejects checksum mismatch, length mismatch & zip-slip/symlinks | Corrupt ZIP bytes (wrong SHA-256), `Content-Length != release.Size`, ZIP with `../Holm.exe`, >20 entries, symlink (`0xA000` Unix mode), extra `.dll`/`.exe`, missing `Holm.exe`. | Throws `InvalidDataException` and deletes temporary `operationDirectory`. |
| **T2-09-07** | `UpdateService.ValidateExecutable` rejects non-Win64-GUI PE or version/ProductName mismatch | ELF binary, x86 (32-bit) PE, DLL (`Characteristics.Dll`), Console subsystem PE, PE with wrong `FileVersion` or `ProductName != "Holm"`. | Throws `InvalidDataException` / PE parse error. |
| **T2-09-08** | `UpdateInstaller` rejects version mismatch, self-overwrite, reparse points & unwritable dir | `expectedVersion = 99.0` != staged exe version; `target == stagedExecutable`; symlink/reparse target; read-only target dir. | Throws `InvalidDataException` / `InvalidOperationException` / `IOException`; leaves zero `.winnotch-*` temp files. |
| **T2-09-09** | `UpdateInstaller` helper safety guards (tampered source, reused PID, existing pending, cancel, rollback) | Mutated `Source` hash, mismatched `ParentStartTicks`, pre-existing `PendingPath`, `CancelPath` created, new exe exits immediately. | Refuses replacement or rolls back `BackupPath` -> `TargetPath`, preserving original exe hash; `DownloadCleanupRoot` returns `null` for non-matching paths. |
