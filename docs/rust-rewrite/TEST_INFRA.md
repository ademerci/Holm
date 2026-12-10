# E2E Test Infra: Holm Rust Rewrite

## Test Philosophy
- Opaque-box, requirement-driven verification derived from `ORIGINAL_REQUEST.md`, `PROJECT.md § Feature Inventory` (Items #1–#22), and the authoritative C# reference specifications (`Holm.Core/`, `Holm.Platform/`, `Holm.Platform.Linux/`, `Holm.Platform.Windows/`, `Holm.App/`, `Holm.Tests/`).
- Zero coupling to Rust private internals: all tests in `crates/holm-tests/` exercise only public crate APIs, CLI binary invocations (`holm-app` with `HOLM_DATA`, `HOLM_SELFTEST`, `HOLM_CPU=1`, `--diag`, `--restart`), local loopback HTTP/TCP/UDP endpoints (including `InboxEndpoints` wired to `LoopbackInboxServer` with zero external `ntfy.sh`/`relay.holmnotch.ch` egress), isolated `XDG_RUNTIME_DIR` / `EnvVarGuard` / `DiagLogGuard` RAII state, and on-disk JSON/binary schemas.
- Methodology: Category-Partition + Boundary Value Analysis (BVA) + Pairwise Combinatorial Testing + Real-World Workload Scenarios + Golden C#-Interop Vector Parity.
- Dependency Hygiene: Zero deprecated, unmaintained, or out-of-date crates (`Cargo.lock` & `cargo metadata` audited).

## Feature Inventory
Every `PROJECT.md § Feature Inventory` product feature (#1–#22) is mapped to Tiers 1–4 and Phase A specifications:

| # | Feature Area | Source (Requirement & C# Spec) | Tier 1 | Tier 2 | Tier 3 | Tier 4 | Spec File |
|---|--------------|--------------------------------|-------:|-------:|:------:|:------:|-----------|
| 1 | Git Fork/Branch & Coexistence | `ORIGINAL_REQUEST.md` R2; `Holm.slnx` | 5 | 5 | ✓ | ✓ | `spec_platform_ui_tiers12.md` |
| 2 | Multi-Crate Workspace & Dep Audit | `ORIGINAL_REQUEST.md` R1; `PROJECT.md` | 5 | 5 | ✓ | ✓ | `spec_platform_ui_tiers12.md` |
| 3 | Core Paths, Security & Legacy Migration | `Settings.cs`, `SecurityGuards.cs`, `FileTransfer.cs` | 8 | 10 | ✓ | ✓ | `spec_core_tiers.md` |
| 4 | `AppSettings` JSON Parity | `Settings.cs` (107 props + legacy aliases) | 8 | 8 | ✓ | ✓ | `spec_core_tiers.md` |
| 5 | Designs & JSON Theme Engine | `Design.cs` (24 built-in + JSON + contrast >=2.5) | 8 | 9 | ✓ | ✓ | `spec_core_tiers.md` |
| 6 | Motion & Audio/Cover Math | `Spring.cs`, `CoverMath.cs`, `LevelEnvelope.cs`, `AppVolumeList.cs` | 8 | 8 | ✓ | ✓ | `spec_core_tiers.md` |
| 7 | Core Utilities & Productivity Tools | `NotchPlacement`, `HomeLayout`, `Calculator`, `ReminderParser`, `ClipboardHistory`, `Achievements`, etc. | 16 | 16 | ✓ | ✓ | `spec_core_tiers.md` |
| 8 | System & Online Monitors | `DiskSpace`, `UsbDrives`, `VpnNames`, `Outage`, `Weather`, `SpeedTest`, `AiUsage`, `FocumonLink`, etc. | 16 | 16 | ✓ | ✓ | `spec_core_tiers.md` |
| 9 | Notifications & Updates Core | `DownloadWatcher`, `Messengers`, `NotificationBadges`, `UpdateService`, `UpdateInstaller` | 8 | 9 | ✓ | ✓ | `spec_core_tiers.md` |
| 10 | `ShareCode`, `RelayLink`, `SecureChannel` | `Sharing/ShareCode.cs`, `RelayLink.cs`, `SecureChannel.cs` | 6 | 8 | ✓ | ✓ | `spec_crypto_tiers.md` |
| 11 | `NearbyService`, `FileTransfer`, `ScreenStream` | `Sharing/NearbyService.cs`, `FileTransfer.cs`, `ScreenStream.cs` | 6 | 9 | ✓ | ✓ | `spec_crypto_tiers.md` |
| 12 | `Friends`, `FriendInvite`, `Chat`, `SendLater`, `Waves` | `Sharing/Friends.cs`, `FriendInvite.cs`, `Chat.cs`, `FriendsService.cs`, `SendLater.cs`, `Waves.cs` | 7 | 10 | ✓ | ✓ | `spec_crypto_tiers.md` |
| 13 | `PhoneShare` LAN Server | `Sharing/PhoneShare.cs`, `LanAddress` | 6 | 9 | ✓ | ✓ | `spec_crypto_tiers.md` |
| 14 | `AccountVault`, `AccountSync`, `FirebaseClient` | `Account/AccountVault.cs`, `AccountService.cs`, `AccountSync.cs`, `Firebase.cs` | 6 | 8 | ✓ | ✓ | `spec_crypto_tiers.md` |
| 15 | `holm-gif` Hardened GIF Handling | `Holm.App/Gifs.cs` (`GifInspector`, `GifDecoder`, `GifCache`, `GifPlayer`) | 6 | 9 | ✓ | ✓ | `spec_crypto_tiers.md` |
| — | *M2 Defense (`SafeDnsResolver`)* | `SafeDnsResolver` HTTP loopback verification (`tier1_sharing_crypto.rs`) | 1 | 0 | — | — | `tier1_sharing_crypto.rs` |
| 16 | `holm-platform` Traits & `UnixIdentityPlatform` | `Holm.Platform/*.cs` (23 services, `No*`, `secret.key` `0x01` envelope) | 5 | 6 | ✓ | ✓ | `spec_platform_ui_tiers12.md` |
| 17 | `holm-platform-linux` Backend | `Holm.Platform.Linux/*.cs`, `Holm.Tests/Linux/*.cs` | 6 | 5 | ✓ | ✓ | `spec_platform_ui_tiers12.md` |
| 18 | `holm-platform-windows` Backend & PE Metadata | `Holm.Platform.Windows/*.cs`, DPAPI entropies, `UpdateInstallerTests.cs` | 5 | 5 | ✓ | ✓ | `spec_platform_ui_tiers12.md` |
| 19 | `holm-ui` Layout, Text & Dual Renderer | `Fonts.cs`, `wgpu` GPU + `tiny-skia`/`softbuffer` CPU fallback, Wayland/X11/Win32 | 6 | 5 | ✓ | ✓ | `spec_platform_ui_tiers12.md` |
| 20 | `holm-ui` Theme, `MediaService` & Controls | `Look.cs`, `HubTheme.cs`, `MediaService.cs`, `Controls/*` | 5 | 5 | ✓ | ✓ | `spec_platform_ui_tiers12.md` |
| 21 | `holm-app` 5 Windows, 15 States & Tools | `Program.cs` lock/CLI, `NotchWindow`, `SettingsWindow`, `ColorPickerWindow`, `StreamViewerWindow`, `StreamBadge` | 6 | 6 | ✓ | ✓ | `spec_platform_ui_tiers12.md` |
| 22 | `HOLM_SELFTEST`, CI Workflows & Footprint | `NotchWindow.SelfTest.cs`, `tools/selftest/compare.py`, `tools/measure-footprint.sh`, `.github/workflows/` | 5 | 5 | ✓ | ✓ | `spec_platform_ui_tiers12.md` |
| **Total (Tiers 1–4)** | **22 Feature Areas** | | **158** | **176** | **24** | **12** | **370 Tier 1–4 (+19 Smoke/Golden/Lib = 389 `holm-tests`)** |

*(Note: Reconciled in `E2E-M5` against `cargo test -p holm-tests -- --list`: `158` Tier 1 (`82+38+38`), `176` Tier 2 (`86+53+37`), `24` Tier 3 (`tier3_pairwise.rs`), `12` Tier 4 (`tier4_scenarios.rs`), plus `15` Golden (`golden_interop.rs`), `1` Smoke (`workspace_smoke.rs`), and `3` harness self-checks (`src/lib.rs`), totaling `389` tests on Linux (`374` on non-Linux Unix, `370` on Windows after OS-gated `#[cfg]` targets).)*

## Test Architecture
- **Test Runner**: `cargo test -p holm-tests` (plus `cargo test --workspace` and `python3 tools/selftest/compare.py` / `xvfb-run` headless verification).
  - Pass/fail semantics: all assertions pass with exit code `0`; zero panics, zero ignored failures on Linux native capabilities; Windows-specific backend FFI checks (`cfg(windows)` vs portable logic) cleanly separated so Linux CI executes 100% of portable + Linux + headless UI tests while Windows CI executes Windows + portable + UI tests.
- **Golden C#-Interop Vectors (`crates/holm-tests/vectors/`)**:
  - `golden_core_vectors.json` (from `teamwork_spec_miner_core/golden_core_vectors.json`): 107-field `settings.json` + legacy `WinNotch` `TeamsMessages`/`AirDrop`/`Scale` migration fixtures, 24 built-in design summaries + custom design JSONs, `achievements.json`, `Calculator`/`ReminderParser` EN/DE/DST cases, `Spring`/`CoverMath`/`LevelEnvelope` numeric trajectories, `FocumonLink` HTTP cases, `UpdateService` GitHub JSON + PE checks.
  - `golden_crypto_vectors.json` (from `teamwork_spec_miner_crypto_interop/golden_crypto_vectors.json`): OpenSSL-3.5.9-verified deterministic vectors for `ShareCode`, `RelayLink`, `SecureChannel` directional frames, `NearbyService` P-256 `DeriveKeyFromHash` (`SHA256("WinNotch LAN v1" || Z_x || transcript)`) & 6-digit SAS, `Friends`/`FriendNotes` (`wnf1` + `NoteDto` null-preserving JSON + `SHA256("WinNotch friends v1" || Z_x)`), `FriendInvite` (`HOLM-` 600k PBKDF2 + HKDF-Expand `hinv1`), `AccountKeys`/`AccountVault` (`v1.`, NFC normalization, `account.json`, `chats.json`), `UnixIdentityPlatform` `secret.key` `0x01` envelope (`"WinNotch friends key"` & `"Holm account"`), `FileTransfer`, `ScreenStream`, `PhoneShare`, and valid/truncated/bomb/malformed GIF payloads.
  - **Optional C# CI Cross-Check**: Add `Holm.Tests/GoldenVectorParityTests.cs` in Phase B so GitHub Actions CI (`ubuntu-latest` and `windows-latest` with `.NET 10`) validates `crates/holm-tests/vectors/*.json` directly against the live C# classes.
- **Directory Layout** (created in `crates/holm-tests/` ONLY after M1 lands workspace scaffold and parent `5880df4e-4d92-49a8-a8d6-48e0b0d611c0` clears Phase B):
  ```text
  crates/holm-tests/
  ├── Cargo.toml
  ├── vectors/
  │   ├── golden_core_vectors.json
  │   └── golden_crypto_vectors.json
  ├── src/
  │   └── lib.rs                     # Shared loopback test servers (mock relay, ntfy/WS inbox, Firebase, GitHub release), temp HOLM_DATA harnesses, golden loader
  └── tests/
      ├── tier1_workspace_core.rs    # E2E-M2: Features #1–#9 Tier 1
      ├── tier2_workspace_core.rs    # E2E-M2: Features #1–#9 Tier 2
      ├── tier1_sharing_crypto.rs    # E2E-M3: Features #10–#15 Tier 1
      ├── tier2_sharing_crypto.rs    # E2E-M3: Features #10–#15 Tier 2
      ├── golden_interop.rs          # E2E-M2/M3: Golden C#-interop verification
      ├── tier1_platform_ui.rs       # E2E-M4: Features #16–#22 Tier 1
      ├── tier2_platform_ui.rs       # E2E-M4: Features #16–#22 Tier 2
      ├── tier3_pairwise.rs          # E2E-M5: 24 cross-feature pairwise tests
      └── tier4_scenarios.rs         # E2E-M5: 12 real-world E2E scenarios
  ```

## Real-World Application Scenarios (Tier 4 — 12 Scenarios)
| # | Scenario | Features Exercised | Complexity |
|---|----------|--------------------|------------|
| `T4-01` | Headless `holm-app` Boot, Single-Instance Lock, `--restart` & `HOLM_SELFTEST` under Xvfb | #1, #2, #16, #17, #19, #20, #21, #22 | High |
| `T4-02` | Full C# Legacy Profile, Settings, Friends, Chats, Designs & Vault Migration | #3, #4, #5, #12, #14, #16, #18 | High |
| `T4-03` | End-to-End P2P Encrypted File + Folder Transfer via `ShareCode`, `RelayLink` & `Nearby` | #3, #8, #10, #11, #16, #21 | High |
| `T4-04` | LAN `PhoneShare` Bidirectional Upload, Inline Preview & HTTP `Range` 206 Download | #3, #8, #13, #21, #22 | High |
| `T4-05` | Friend Lifecycle: `FriendInvite` Redemption, Encrypted Chat, Reactions, Waves & `ScreenStream` | #11, #12, #15, #16, #21 | High |
| `T4-06` | Live `FocumonLink` Focus Session, Maximized Browser Auto-Hide & Sensor Override | #8, #17/#18, #21 | Medium |
| `T4-07` | GitHub Release Check, SHA-256 Verification & Windows PE Update Validation | #9, #18, #22 | Medium |
| `T4-08` | Malformed GIF Storm & Image Pixel-Bomb Resilience in Chat, Media & `StreamViewer` | #15, #19, #20, #21 | High |
| `T4-09` | Multi-Design & `Instrument` Layout Rendering Parity Across All 24 Built-In Designs | #5, #19, #20, #21, #22 | High |
| `T4-10` | Cross-OS / Dual-Renderer Visual Parity (`compare.py`) & Linux Footprint/Startup Benchmark | #2, #19, #21, #22 | High |
| `T4-11` | Cloud Account Vault E2EE Sign-Up, Multi-Device Sync, Conflict Retry & Sign-Out Wipe | #4, #12, #14, #16, #21 | High |
| `T4-12` | End-to-End Productivity Suite & Notch Ergonomics (`Notes`, `Reminders`, `Calculator`, `Clipboard`, `AI Usage`, `Verity`) | #6, #7, #8, #19, #20, #21 | High |

## Coverage Thresholds (N = 22 Feature Areas)
- Tier 1: >= 5 per feature (>= 110 total; **158** verified across `tier1_*.rs`)
- Tier 2: >= 5 per feature (>= 110 total; **176** specified)
- Tier 3: >= 22 pairwise cross-feature combinations (**24** specified)
- Tier 4: >= 11 (`max(5, 22 / 2)`) realistic application scenarios (**12** specified)
- Phase A Spec Artifacts:
  - `/home/m3m0ka/.gemini/antigravity-cli/scratch/teamwork/b0ff92a6-1f6a-422b-b8a6-e2199052dd66/.agents/teamwork/teamwork_spec_miner_core/{spec_core_tiers.md,golden_core_vectors.json}`
  - `/home/m3m0ka/.gemini/antigravity-cli/scratch/teamwork/b0ff92a6-1f6a-422b-b8a6-e2199052dd66/.agents/teamwork/teamwork_spec_miner_crypto_interop/{spec_crypto_tiers.md,golden_crypto_vectors.json}`
  - `/home/m3m0ka/.gemini/antigravity-cli/scratch/teamwork/b0ff92a6-1f6a-422b-b8a6-e2199052dd66/.agents/teamwork/teamwork_spec_miner_platform_ui/{spec_platform_ui_tiers12.md,spec_tiers34_e2e.md}`
