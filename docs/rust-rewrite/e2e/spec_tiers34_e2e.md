# E2E Opaque-Box Specifications — Tier 3 (Pairwise) & Tier 4 (Real-World Scenarios)

**Scope:** Complete cross-feature opaque-box E2E test specifications covering `PROJECT.md § Feature Inventory` Items **#1–#22** across `holm-core`, `holm-gif`, `holm-platform`, `holm-platform-linux`, `holm-platform-windows`, `holm-ui`, and `holm-app`.
**Thresholds:** Tier 3 >= 22 pairwise tests; Tier 4 >= 11 real-world E2E scenarios.

---

## Tier 3 — Pairwise Cross-Feature Combination Tests (24 Tests)

| ID | Feature Pair | Preconditions / Setup | Opaque-Box Execution | Expected Combined Observable Outcome | Sources |
|---|---|---|---|---|---|
| `T3-01` | **Settings + Designs + `--restart`** (`#4 × #5 × #21`) | Clean `HOLM_DATA`; `holm-app` running with `classic` design | Change `Design` to `"instrument"` and `AccentColor` to `"#FF375F"` in `settings.json` / Hub `SettingsWindow`, trigger restart (`--restart` while old process exits) | New instance acquires `holm-app.lock` within 10s, boots with `Look.Instrument == true`, renders word tool buttons, 3–4px corners, and `#FF375F` accent | `Look.cs`; `NotchWindow.Design.cs:59-88`; `Program.cs:20-28` |
| `T3-02` | **Custom JSON Design + Contrast Guard + `HOLM_SELFTEST_HUB`** (`#5 × #20 × #22`) | `HOLM_DATA/designs/custom.json` with valid `"base":"paper"`, `"font":"spectral"`, `"caps":true`, contrast >= 2.5 | Launch `holm-app` with `HOLM_SELFTEST=<dir>` and `HOLM_SELFTEST_HUB=design` | Custom design loads as `custom-custom`, headings render uppercase in `Spectral`, `open.png` and `hub.png` render cleanly with exit 0 | `Design.cs:295-380`; `NotchWindow.SelfTest.cs:531-541` |
| `T3-03` | **Media + `CoverMath` + `Album` Design + `NotchState::Media`** (`#6 × #20 × #21`) | `Design = "album"` (`coverColors: true`), mock `IMediaPlatform` emitting track + 400×400 PNG cover | Trigger `Changed(true)` -> `MediaService` -> `NotchWindow` | `MediaService` debounces 120ms, computes 24×24 blurred `Backdrop` + `Shade` + `Accent`, `NotchWindow` transitions to `Media` (`220x32`, `r=16`) with cover wash backdrop | `MediaService.cs:100-180`; `CoverMath.cs`; `NotchWindow.cs:348-350` |
| `T3-04` | **ShareCode + RelayLink + SecureChannel + FileTransfer** (`#10 × #11`) | Local mock `MagicWormhole` relay (`127.0.0.1:<port>`) configured via `AppSettings.Relay` | Sender generates `WN-` ShareCode, derives transfer key + relay token via HKDF, connects to relay (`please relay <64hex> for side <16hex>\n`), upgrades to `SecureChannel` (dir 1/2), transfers multi-file directory via `FileTransfer` | Relay returns `"ok"`, `SecureChannel` frames encrypt/decrypt bidirectionally with directional nonces, receiver validates disk space + `SafeFileName`, sends `[0x05]` Received, files match SHA-256 | `ShareCode.cs`; `RelayLink.cs`; `SecureChannel.cs`; `FileTransfer.cs` |
| `T3-05` | **NearbyService IP Pinning + P-256 `DeriveKeyFromHash` + SAS + ScreenStream** (`#11 × #18/#19`) | Two local `NearbyService` endpoints on loopback; sender streams synthetic 640×360 JPEGs via `StreamHost` to `StreamViewerWindow` | Complete UDP discovery/IP-pinned TCP P-256 handshake (`"WinNotch LAN v1"` + transcript), verify matching 6-digit SAS, negotiate paced stream (`'W','R'` -> `'P'`), send frames `'F'` + ack `'A'` | Both sides compute identical 6-digit SAS (`ComputeSas`), spoofed UDP from alternate IP is ignored, `StreamViewerWindow` decodes frames and updates FPS/resolution readout, closing viewer sends `'N'` and stops `StreamHost` | `NearbyService.cs`; `ScreenStream.cs`; `StreamWindows.cs` |
| `T3-06` | **Friends + `UnixIdentityPlatform` (`secret.key`) + `FriendInvite` + `Chat`** (`#12 × #16`) | Two isolated `HOLM_DATA` dirs (`Alice`, `Bob`), `UnixIdentityPlatform`, local loopback inbox server (`AllowLoopbackServers=true`) | Alice creates `FriendsService` (sealing P-256 PKCS#8 key with `"WinNotch friends key"` into `settings.json` + `secret.key`), generates `HOLM-` invite (`600k PBKDF2`), Bob redeems invite, exchanges `"wnf1 "` encrypted chat message | `secret.key` is `0600` (`0x01` envelope), Bob decrypts `hinv1 ` invite and adds Alice, both exchange `wnf1 ` chat messages persisted in `chats.json` (max 300/conv) and protected against replay (`FriendsSeen`) | `IIdentityPlatform.cs`; `FriendInvite.cs`; `FriendsService.cs`; `Chat.cs` |
| `T3-07` | **Chat + `holm-gif` Hardened Decoder + `GifCache` + `Achievements`** (`#7 × #12 × #15`) | Two friends chatting; local HTTP server serving valid animated GIF + malformed truncated GIF | Send valid GIF message & malformed GIF in `Chat`; decode via `holm-gif` (`GifInspector` + `GifDecoder` + `GifCache`) and trigger `AchievementBook` | Valid GIF decodes (`<=120` frames, `<=16 MiB`), caches within 150-file/96-MiB limits, and pauses playback when inactive; malformed/pixel-bomb GIF is rejected cleanly without crashing; achievements counter increments | `Gifs.cs`; `ChatPage.cs`; `Achievements.cs` |
| `T3-08` | **QuietHours + Messengers + `NotificationBadges` + `Inbox` Restart** (`#9 × #17/#18 × #22`) | QuietHours active (`22:00`–`07:00`) with VIP `"Alice"`; `Inbox` initialized with `settings.ReadToasts` | Apply non-VIP notification + VIP notification -> mark read -> serialize `settings.json` -> reload `Inbox` | Non-VIP toast is suppressed from popping out while VIP pops out; `MarkRead` stores hash/ID (never plaintext message text) in `ReadToasts`; reloaded `Inbox` keeps read toast dismissed while new message reusing same ID pops out | `QuietHours.cs`; `Messengers.cs`; `NotchWindow.SelfTest.cs:183-213` |
| `T3-09` | **ClipboardHistory + `ClipboardFormats` Privacy + 30s Password Wipe** (`#7 × #16 × #21`) | `ClipboardHistory=true`, `ClearPasswords=true`; mock `IClipboardPlatform` | Copy normal text -> copy KeePassXC (`x-kde-passwordManagerHint`) / Windows (`ExcludeClipboardContentFromMonitorProcessing`) -> copy password-like secret with `ClearPasswords=true` | Normal text is recorded in `ClipboardHistory` (<=20 entries, SHA-256 keyed); password-manager marked item is `ClipPrivacy::Private` (never read or stored); auto-wipe clears clipboard after 30s unless user replaced it meanwhile | `IClipboardPlatform.cs:51-67`; `ClipboardHistory.cs`; `NotchWindow.Clipboard.cs` |
| `T3-10` | **PhoneShare + `DiskSpace` Guard + `SafeFileName` + `Zone.Identifier`** (`#3 × #8 × #13`) | `PhoneShare` server running on loopback/LAN; upload target dir | `POST /<tok>/ask` + `POST /<tok>/u` with filename `../../CON<script>.txt` and `Range: bytes=0-9` download on `/<tok>/f/0`; also test upload exceeding available disk room minus 50 MiB | Filename sanitized to `_CON_script_.txt` inside target dir; oversized upload rejected by disk-space guard; `Range` download returns HTTP `206 Partial Content` with exact byte range; Windows builds write `Zone.Identifier` (`ZoneId=3`) | `PhoneShare.cs`; `DiskSpace.cs`; `SecurityGuards.cs` |
| `T3-11` | **AccountSync + `AccountKeys`/`Vault` + `AppSettings` + Friends Merge** (`#4 × #12 × #14`) | Mock Firebase Auth/Firestore HTTP endpoints; two devices (`PC-A`, `PC-B`) sharing email/password | Sign up on `PC-A`, modify synced settings + friends + achievements, sign in on `PC-B` with same credentials | Both derive identical `signInSecret` and `vaultKey` (NFC + 600k PBKDF2); `PC-B` unwraps `dataKey` (`AAD="vault:"+uid`), pulls & merges 66 synced settings, achievements (max counter / min unlock), and friends list | `AccountKeys.cs`; `AccountVault.cs`; `AccountSync.cs` |
| `T3-12` | **`NotchState` Priority + `SpringValue` + `UpdateHitRegion` + `Scale`** (`#6 × #19 × #21`) | `NotchWindow` with `CollapsedScale=1.25`, `ExpandedScale=0.9`, `Bounce=true`, `BounceLevel=1.2` | Trigger `Idle -> Media -> Download -> Expanded -> Idle` while sampling spring positions, `Width`, `Height`, and `SetHitRegion` calls | State priority resolves cleanly; `UpdateHitRegion` scales device pixels accurately by `RenderScaling * notchScale`; closing settles `_motionRunning=false` and restores compact hit region without leaving stale oversized clickable area | `NotchWindow.cs:292-373,436-687` |
| `T3-13` | **`Settings` `HomeLayout` + `StartPage` + `NotchWindow.Home` + `VerityLane`** (`#7 × #20 × #21`) | `ShowVerity=true`, `MediaControls=true` | Reorder `HomeSections` (`Status` before `Main`), hide `Today`, swap `Main` sides, and hide `Calculator` in `HomeHiddenTools`; tick `VerityLane` | Sections render in custom order with adjusted divider lines and 12px gaps; `Main` swaps cover & title sides; `Calculator` disappears from toolbar; `VerityLane` relocates beside song title and stays off buttons | `HomeLayout.cs`; `NotchWindow.Home.cs:57-198`; `NotchWindow.SelfTest.cs:299-352` |
| `T3-14` | **GPU (`wgpu`) vs CPU (`tiny-skia`) Renderer + `HOLM_SELFTEST` + `compare.py`** (`#19 × #22`) | Linux host with Mesa Lavapipe/GPU ICD and `HOLM_CPU=1` | Run `HOLM_SELFTEST` once with GPU path (when adapter present) and once with `HOLM_CPU=1`; pass both folders to `tools/selftest/compare.py` | Both runs exit 0 and produce `closed.png` & `open.png`; `compare.py` exits 0 (`share <= 0.01`, exact matching dimensions) | `ORIGINAL_REQUEST.md` R3; `tools/selftest/compare.py` |
| `T3-15` | **`SingleInstanceLock` + `--diag` + `FormerName` Migration + `0700`/`0600` Hardening** (`#3 × #21`) | Pre-populated legacy `<AppData>/WinNotch/settings.json` and empty `<AppData>/Holm/` | Run `holm-app --diag` (with no `HOLM_DATA` override or simulated AppData root) | Legacy `settings.json` migrates to `Holm/settings.json`; `Holm` dir is `0700`; `holm-app.lock`, `diag.log`, `settings.json` are `0600` on Unix | `Settings.cs:291-313`; `Program.cs:43-76` |
| `T3-16` | **FocumonLink (`127.0.0.1:47631`) + `NotchState::Focumon` + `QuietHours` / `Browsers`** (`#8 × #21`) | `Focumon=true`, `HideOverBrowsers=true` | Extension sends `POST http://127.0.0.1:47631/focumon` with `Origin: chrome-extension://abc` and `X-Holm-Focumon: 1`, `phase="focus"`, `seconds=1500`; then simulate maximized browser in front | Without maximized browser, notch enters `Focumon` (`190x30`); with maximized browser in front and no active sensors/alerts, notch collapses to `MiniIdle` (`96x6`, `ear=0`) so browser tabs remain clickable; after 150s without updates Focumon goes stale | `Focumon.cs`; `NotchWindow.cs:308-321` |
| `T3-17` | **Reminders (EN/DE Parser) + `Today` + `ISoundPlatform` Alarm** (`#7 × #17/#18 × #21`) | `Reminders=true`, `NotchWindow` on `Tool::Reminders` | Enter `"in 1 sec Tee prüfen"` (DE) or `"in 1 min stretch"` (EN), add 8 more reminders, verify scrolling & due firing | `ReminderParser` parses EN & DE accurately, `ReminderRows` scrolls cleanly in `Reminders` page, and due reminder triggers `ISoundPlatform::PlayAlarm()` + notch alert | `ReminderParser.cs`; `NotchWindow.SelfTest.cs:354-376`; `LinuxSoundPlatform.cs` |
| `T3-18` | **Audio (`IAudioPlatform`) + `LevelEnvelope` Equalizer + `AppVolumeList` Mixer** (`#6 × #8 × #17/#18`) | Audio playback active (`Spotify` + `Firefox` streams) | Open `Tool::Mixer`, adjust `Firefox` volume via `MiniSlider`, mute `Spotify`, collapse to `NotchState::Media` | Mixer groups multiple sessions per app, excludes `"event"` streams, updates `SetVolume`/`SetMute` on backend, and `Media` state drives `LevelEnvelope` equalizer bars while settling cleanly on pause/motion | `AppVolumeList.cs`; `LevelEnvelope.cs`; `NotchWindow.cs:559`; `LinuxAppVolumeTests.cs` |
| `T3-19` | **Screen Grabber (`IScreenPlatform`) + `ColorPickerWindow` + `Clipboard` Copy** (`#7 × #17/#18 × #21`) | Mock/X11 `IScreenPlatform` returning known BGRA `ScreenImage` | Trigger `ColorPicker` tool -> press `Right` 1px, `Enter` -> inspect `ColorPick` callback & clipboard | `ColorPickerWindow` captures frozen 1:1 pixels, loupe magnifies `10x`, `Enter` picks exact `#RRGGBB` at `(cx+1, cy)`, writes hex to clipboard, and closes once | `ColorPickerWindow.cs`; `ColorPick.cs` |
| `T3-20` | **`UpdateService` + `UpdateInstaller` + PE Validation + `NotificationBadges`** (`#9 × #18 × #22`) | Mock GitHub `releases/latest` JSON + valid/invalid signed ZIPs containing `Holm.exe` | Run `UpdateService::CheckAsync` -> download ZIP -> verify SHA-256 -> extract & validate PE (`ProductName="Holm"`, `FileVersion`) -> trigger `AddUpdateNotification` | Valid release populates `UpdateBadge` in closed/media/open notch; invalid SHA-256, zip-slip path, or mismatched PE `ProductName`/`FileVersion` aborts cleanly without touching running executable | `UpdateService.cs`; `UpdateInstallerTests.cs`; `NotchWindow.Updates.cs` |
| `T3-21` | **Linux `SensorPlatform` (`/proc`/Pulse) + `SensorUse` + Privacy Dots (`NotchState::Badge`)** (`#8 × #17 × #21`) | `Privacy=true`, `MiniIdle=true` | Simulate active camera/mic (`SensorsInUse.Count > 0`) while `NotchState::Idle` / `Badge` / maximized browser | Active sensor overrides `MiniIdle` (`browserMini` and `mini` disabled when `SensorsInUse.Count > 0`) so privacy dots remain visible on the notch | `NotchWindow.cs:314-321`; `SensorUse.cs`; `LinuxSensorPlatform.cs` |
| `T3-22` | **`Calls` / `CallPause` + `IMediaPlatform` + `NotchState::Call`** (`#8 × #17 × #21`) | `Calls=true`, `PauseForCalls=true`, media playing | Start simulated call (`_call != null`), then end call (`_call = null`) | Notch transitions to `Call` (`190x32`, higher priority than `Media`), pauses active player via `IMediaPlatform::Pause()`, and resumes playback when call ends | `Calls.cs`; `CallPause.cs`; `NotchWindow.cs:288,303-306` |
| `T3-23` | **`AiUsage` + `ClaudeLimits` + `AiWings` + `UsageRing` + `HitRect[]`** (`#8 × #20 × #21`) | `AiUsage=true`, `AiRings=true`; temp `CLAUDE_CONFIG_DIR` & `CODEX_HOME` with JSONL logs + mock Anthropic usage API | Refresh AI usage -> transition closed notch (`Idle`) -> open `Tool::Ai` | Closed notch widens by `2 * AiWing` (`+96px`), renders Claude (left) & Codex (right) `UsageRing`s with `Ample`/`Watch`/`Critical` thresholds and spinning inner arc for active sessions; open `Tool::Ai` lists limits & resets | `AiUsage.cs`; `ClaudeLimits.cs`; `NotchWindow.AiUsage.cs` |
| `T3-24` | **`SendLater` + `FolderPack` + `FriendsService` + `PrivateTempDir`** (`#3 × #8 × #12`) | Two friends (`Alice`, `Bob`), temp dir with files (and a symlink inside) | Queue folder send while Bob offline (`SendLater`), bring Bob online (`"here"` note), transfer packed ZIP | `FolderPack` creates ZIP in private `$XDG_RUNTIME_DIR/holm/Beam` (or `0700` fallback) excluding symlinks; `SendLater` queues in `SendQueue`, wakes Bob via `"waiting"`/`"ping"`, sends encrypted ZIP upon `"here"`, cleans temp files, respects 7-day expiry | `FolderPack.cs`; `SendLater.cs`; `SecurityGuards.cs:308-337` |

---

## Tier 4 — Real-World End-to-End Application Scenarios (12 Scenarios)

Each scenario executes as a full, multi-step end-to-end user workflow via public entrypoints, compiled binaries, local servers/loopback, and real filesystem artifacts.

### `T4-01` — Headless `holm-app` Boot, Single-Instance Lock, & Full `HOLM_SELFTEST` Under Xvfb
- **Features Covered:** `#1, #2, #16, #17, #19, #20, #21, #22`
- **Setup:** Fresh `HOLM_DATA` directory; `xvfb-run -a -s "-screen 0 1920x1080x24"`.
- **Workflow:**
  1. Launch `holm-app --diag` under Xvfb; verify `holm-app.lock` is held (`0600`) and `diag.log` is created (`0600`).
  2. Launch a second `holm-app` pointing to the same `HOLM_DATA`; verify it exits immediately without disrupting the first instance.
  3. Stop the first instance while launching a replacement with `--restart`; verify the replacement waits for lock release, acquires `holm-app.lock`, and starts.
  4. Terminate and run `HOLM_SELFTEST=<out_dir> HOLM_SELFTEST_HUB=design holm-app` under Xvfb.
- **Pass Criteria:** Exit code `0`; all 11 selftest PNGs (`closed.png`, `open.png`, `notification-badges.png`, `ai-launcher-icons.png`, `verity.png`, `verity-moves.png`, `verity-open.png`, `verity-open-music.png`, `beam.png`, `account.png`, `hub.png`) and `report.txt` exist; `closed.png` is `1120x64` and `open.png` is `1120 x ceil(NeededWindowHeight*2)` with transparent outer corners (`A=0`); all internal selftest invariants pass; `settings.json` was not written (`ReadOnly=true`).

### `T4-02` — Full C# Legacy Profile, Settings, Friends, Chats, Designs & Vault Migration
- **Features Covered:** `#3, #4, #5, #12, #14, #16, #18`
- **Setup:** Pre-populate `HOLM_DATA` (or legacy `WinNotch` folder) with C#-exported golden fixtures: legacy `settings.json` (containing `TeamsMessages`, `AirDrop`, `Scale`, `ReadToasts`, `ReminderList`, `Friends`, `FriendsKey` sealed in `0x01` `secret.key` format), `chats.json`, `achievements.json`, `account.json` (sealed `RefreshToken` + `DataKey`), and `designs/legacy-custom.json`.
- **Workflow:**
  1. Boot `holm-core` / `holm-app` against the migrated directory.
  2. Read all settings, unseal `FriendsKey` (`"WinNotch friends key"`) and `account.json` secrets (`"Holm account"`) via `UnixIdentityPlatform`, load `chats.json`, `achievements.json`, and `designs/legacy-custom.json`.
  3. Modify one setting and trigger `AppSettings::Save()`, then reload.
- **Pass Criteria:** Legacy `TeamsMessages`/`AirDrop`/`Scale` map to `Messages`/`Beam`/`CollapsedScale+ExpandedScale`; `FriendsKey` decrypts to exact P-256 PKCS#8 private key; `account.json` `DataKey` decrypts to exact 32-byte key; chat history (messages, reactions, GIF URLs) and achievement counters survive intact; custom design validates and applies; atomic `.tmp` + rename preserves `0600` permissions on Linux.

### `T4-03` — End-to-End P2P Encrypted File + Folder Transfer via ShareCode, RelayLink & Nearby
- **Features Covered:** `#3, #8, #10, #11, #16, #21`
- **Setup:** Two isolated `HOLM_DATA` instances (`Sender`, `Receiver`), a local mock Wormhole relay server (`please relay ... ok`), and a folder containing nested subdirectories, regular files, a Windows-reserved filename `CON.txt`, and a symlink pointing outside the folder.
- **Workflow:**
  1. **Relay path:** `Sender` packs the folder (`FolderPack`), generates a `WN-` `ShareCode`, connects to local `RelayLink`, negotiates `SecureChannel`, and streams `FileTransfer` (`Offer` -> `Answer(Accept)` -> 64 KiB `Data` chunks -> `Done` -> `Received`).
  2. **LAN Nearby path:** Both instances run `NearbyService` on loopback; `Sender` discovers `Receiver`, performs P-256 ECDH (`"WinNotch LAN v1"`), verifies matching 6-digit SAS, and transfers a 5 MiB binary file.
- **Pass Criteria:** Symlink is excluded from the ZIP archive; `CON.txt` is sanitized (`_CON.txt`); receiver verifies `DiskSpace` headroom before accepting; both relay and LAN transfers complete with byte-for-byte SHA-256 equality and `Zone.Identifier` (`ZoneId=3`) on Windows; temp archives in private temp dir are cleaned up.

### `T4-04` — LAN PhoneShare Bidirectional Upload, Inline Preview & HTTP Range Download
- **Features Covered:** `#3, #8, #13, #21, #22`
- **Setup:** `PhoneShare` server started in both Share (download) and Receive (upload) modes on loopback/LAN with a test media pack (`.jpg`, `.mp4`, `.txt`) and a target download folder.
- **Workflow:**
  1. Attempt request with wrong 16-byte token -> expect `403`/`404`.
  2. `GET /<token>/` -> verify HTML + strict CSP headers; `GET /<token>/v/0` -> verify inline `Content-Disposition` and MIME type.
  3. `GET /<token>/f/1` with `Range: bytes=100-199` -> verify `206 Partial Content` and exact 100-byte slice.
  4. In Receive mode: `POST /<token>/ask` with `X-Session`, `X-Name`, `X-Count: 2`, `X-Size: 1024`, approve, then `POST /<token>/u` uploading 2 files (one with `../../evil.png` path traversal attempt); attempt a 3rd upload exceeding pinned quota and attempt >4 concurrent connections from same IP.
- **Pass Criteria:** Unauthorized token rejected; `Range` 206 accurate; path traversal sanitized safely inside downloads folder; quota exhaustion and >4-per-IP connection flood cleanly rejected with 4xx/429/403; `NotchState::Phone` (`420x160`) fits long filenames (`CheckPhoneActionsFit` invariant).

### `T4-05` — Complete Friend Lifecycle: Invite Redemption, Encrypted Chat, Reactions, Waves & Screen Stream
- **Features Covered:** `#11, #12, #15, #16, #21`
- **Setup:** Two friends (`Alice`, `Bob`) connected to a local loopback relay/ntfy test server (`AllowLoopbackServers=true`), plus a local mock HTTP server serving a valid animated GIF.
- **Workflow:**
  1. Alice creates a single-use `HOLM-` friend invite (`FriendInvite`, 600k PBKDF2 + HKDF); Bob redeems it, receives Alice's `WNF1.` friend card, and both complete mutual friend handshake.
  2. Attempt to replay the `hinv1 ` invite card or a `"wnf1 "` note -> must be blocked.
  3. Alice sends a text message, a reaction (`❤️`), a GIF URL, and a `Wave` (`Waves` rate limit check); Bob receives all and renders the GIF via `holm-gif` (`GifInspector` -> `GifDecoder` -> `GifPlayer`).
  4. Alice starts `StreamHost` (`ScreenStream`); Bob opens `StreamViewerWindow`, verifies `StreamBadge` (`"● LIVE"`) on Alice and live FPS/frame display on Bob, then Bob presses `Esc` to close viewer.
- **Pass Criteria:** Mutual friendship established; replay attacks rejected; `chats.json` records messages, reactions, and GIF state; `Waves` enforces 30s per-friend / 20/hr cap; `StreamViewerWindow` displays decoded JPEG frames and notifies `StreamHost` to stop cleanly on `Esc`.

### `T4-06` — Live FocumonLink Focus Session, Maximized Browser Auto-Hide & Sensor Override
- **Features Covered:** `#8, #17/#18, #21`
- **Setup:** Running `NotchWindow` with `Focumon=true`, `HideOverBrowsers=true`, `Privacy=true`.
- **Workflow:**
  1. Send invalid `POST http://127.0.0.1:47631/focumon` (missing `X-Holm-Focumon: 1` or untrusted `Origin: https://evil.com`) -> verify HTTP `403`.
  2. Send valid extension `POST` (`Origin: chrome-extension://test`, `X-Holm-Focumon: 1`, `phase="focus"`, `seconds=1200`, `monster="Pikachu"`).
  3. Simulate foreground maximized Chrome window -> verify notch shrinks to `MiniIdle` (`96x6`, `ear=0`).
  4. Simulate active camera sensor (`SensorsInUse.Count == 1`) while browser is still maximized -> verify notch restores privacy indicator space instead of staying `MiniIdle`.
  5. Advance/wait past 150s staleness -> verify `Focumon` state clears back to `Idle`.
- **Pass Criteria:** Spoofed origins rejected; valid session activates `NotchState::Focumon` (`190x30`); maximized browser yields clicks unless privacy sensor is active; 150s timeout cleanly clears stale Focumon state.

### `T4-07` — GitHub Release Check, SHA-256 Verification & Windows PE Update Validation
- **Features Covered:** `#9, #18, #22`
- **Setup:** Local mock GitHub Releases API (`releases/latest`) serving release JSON (`tag_name: "v2.5.0"`, `Holm-2.5.0-win-x64.zip` with `sha256:...` digest) and a valid/tampered ZIP containing a PE binary.
- **Workflow:**
  1. Run `UpdateService::CheckAsync` against running version `2.4.2` (skipping drafts/prereleases).
  2. Download ZIP, verify constant-time SHA-256, extract `Holm.exe` (rejecting zip-slip/symlinks), and validate PE metadata (`AMD64`, GUI subsystem, `ProductName == "Holm"`, `FileVersion == "2.5.0.0"`).
  3. Repeat with (a) corrupted SHA-256, (b) `ProductName == "Wrong"`, and (c) `FileVersion == "2.4.2.0"`.
  4. On Linux, verify `InstallsItself == false` opens release page rather than attempting Windows `.exe` swap; on Windows, verify `UpdateInstaller` staging plan and rollback safety (`UpdateInstallerTests` cases).
- **Pass Criteria:** Valid release passes all checks and populates update notification badge/row; tampered hash or invalid PE metadata fails safely before staging; Linux never attempts Windows self-replace.

### `T4-08` — Malformed GIF Storm & Image Pixel-Bomb Resilience in Chat, Media & StreamViewer
- **Features Covered:** `#15, #19, #20, #21`
- **Setup:** Collection of adversarial media payloads: (a) truncated GIF mid-LZW stream, (b) GIF with logical screen `65535x65535`, (c) GIF with 2,500 frames (>1,000 cap), (d) GIF expanding past 120M total pixels / 16 MiB decoded budget, (e) 9 MiB / `9000x9000` PNG album cover, (f) `10000x10000` JPEG stream frame.
- **Workflow:**
  1. Feed (a)–(d) to `holm-gif` (`GifInspector`, `GifDecoder`, `GifCache`, `GifPlayer`) and Chat GIF loader.
  2. Feed (e) to `MediaService` cover loader.
  3. Feed (f) to `StreamViewerWindow::ShowFrame` (`SafeBitmapDecode`).
- **Pass Criteria:** Zero panics, zero OOM aborts, zero unbounded memory spikes: truncated valid prefix frames decode up to clean boundary or fail safely; oversized dimensions/frame-counts/pixel-budgets are rejected before allocation; `GifCache` stays bounded (<=150 disk files, <=24 decoded / <=96 MiB RAM) and releases decoded frames on Hub close.

### `T4-09` — Multi-Design & Instrument-Layout Rendering Parity Across All 24 Built-In Designs
- **Features Covered:** `#5, #19, #20, #21, #22`
- **Setup:** Iterate over all 24 built-in designs (`classic`, `instrument`, `frosted`, `neon`, `paper`, `terminal`, `brutalist`, `aurora`, `liquid`, `material`, `mica`, `dotmatrix`, `hardware`, `aero`, `retro98`, `pocket`, `album`, `blueprint`, `matcha`, `kiln`, `nocturne`, `signalbox`, `marginnotes`, `commanddeck`).
- **Workflow:**
  1. For each design, verify `Designs.Contrast(Ink, Panel) >= 2.5` and `HubTheme` contrast invariants.
  2. Render both closed notch, expanded notch, and `SettingsWindow` (`HOLM_SELFTEST_HUB=design` or offscreen UI render) under both GPU (when available) and CPU fallback (`HOLM_CPU=1`).
  3. Spot-check specialized visual paths (`liquid` `PrismGlass`, `aero` `AeroScenery`, `dotmatrix` `DotMatrix`, `blueprint`/`marginnotes`/`commanddeck` `DesignDetail`).
- **Pass Criteria:** Every design renders cleanly in both `Classic` and `Instrument` layouts with zero clipped controls, zero unreadable fixed white/black ink on light designs (`paper`, `aero`, `retro98`, `matcha`), and GPU vs CPU output passes `compare.py` (`share <= 0.01`).

### `T4-10` — Cross-OS Visual Parity & Linux Footprint/Startup Benchmark Gate
- **Features Covered:** `#2, #19, #21, #22`
- **Setup:** Release-mode `holm-app` built on Linux (`x86_64-unknown-linux-gnu`), `tools/measure-footprint.sh`, `tools/selftest/compare.py`, and reference `selftest-Windows/` baseline (when present).
- **Workflow:**
  1. Run `HOLM_SELFTEST` under Xvfb and compare against reference outputs (`compare.py`), plus compare GPU vs `HOLM_CPU=1` self-test renders.
  2. Run `tools/measure-footprint.sh` on idle `holm-app` (CPU fallback and GPU if available): measure stripped binary size, cold startup time, warmup settle, idle private/RSS memory, idle CPU ms/min, and OS thread count.
- **Pass Criteria:** `compare.py` passes with exit 0 (`share <= 0.01`, matching dimensions); `tools/measure-footprint.sh` exits 0, records structured metrics, cleans up spawned processes, and demonstrates substantial reductions in binary size, cold startup, idle RAM, and idle thread count compared to the C#/.NET 10 baseline (~51 MB CPU / ~340 MB GPU idle RAM on Windows, ~40–70 MB single-file size).

### `T4-11` — Cloud Account Vault End-to-End Sign-Up, Multi-Device Sync, Conflict Resolution & Wipe
- **Features Covered:** `#4, #12, #14, #16, #21`
- **Setup:** Mock Firebase IdentityToolkit + Firestore REST endpoints implementing optimistic `updateTime` concurrency; two isolated `HOLM_DATA` clients (`Device1`, `Device2`).
- **Workflow:**
  1. `Device1` signs up (`email`, `password` with NFC normalization + spaces/mixed case), creates `account.json` with sealed `RefreshToken` and `DataKey` (`"Holm account"`), uploads encrypted `vault` + 5 `sync` sections (`identity`, `friends`, `profile`, `settings`, `achievements`).
  2. `Device2` signs in with same credentials, pulls & merges state; both devices concurrently modify `settings` and `profile` offline -> push triggers `409`/`FAILED_PRECONDITION` optimistic retry and deterministic merge.
  3. Trigger local sign-out / account deletion -> verify `account.json` secrets cleared and vault/sync cleaned.
- **Pass Criteria:** Passwords never sent in plaintext to Firebase (`signInSecret` sent instead; `vaultKey` never leaves client); Firestore `data` fields are `"v1."` AES-GCM blobs bound to `AAD="data:<uid>/<section>"`; concurrent edits resolve cleanly without data loss; sign-out leaves no dangling decrypted keys on disk.

### `T4-12` — End-to-End Productivity Suite & Notch Ergonomics (`Notes`, `Reminders`, `Calculator`, `Clipboard`, `AI Usage`, `Verity`)
- **Features Covered:** `#6, #7, #8, #19, #20, #21`
- **Setup:** Running `NotchWindow` with temp `CLAUDE_CONFIG_DIR` + `CODEX_HOME` JSONL fixtures, `Animations=true`, `ShowVerity=true`, `ClipboardHistory=true`.
- **Workflow:**
  1. Open notch -> click `Notes`, verify keyboard focus (`SetKeyboard(true)`), type note, press `Esc` -> verify notch closes, keyboard returns (`SetKeyboard(false)`), and `NoteText` persists in `settings.json`.
  2. Open `Calculator`, type `50 + 15%`, press `Enter` -> verify `= 57,5` / `57.5` copied to clipboard and appears in `Clipboard` history.
  3. Open `Reminders`, add `"in 2 hours water plants"`, verify list renders and scrolls; open `Ai` tool and verify `UsageRing` wings + session reset breakdown.
  4. Interact with `VerityLane` (click to pet, right-click to feed cookie, hover buttons) -> verify `Verity` mood/achievements update and she never overlaps toolbar buttons.
- **Pass Criteria:** Keyboard focus is strictly scoped to active typing fields and relinquished on `Esc`/deactivate; Notes/Reminders persist across restarts; Calculator `%` term math and Clipboard history sync; AI wings widen closed notch by `2 * AiWing` and open AI page displays accurate local log counts without leaking session contents to `diag.log`.
