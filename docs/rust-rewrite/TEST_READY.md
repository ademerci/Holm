# Test Ready Report: Holm Rust Rewrite (`E2E-M5`)

## Verification Commands
- **Primary E2E Suite (default parallel, offline):** `cargo test -p holm-tests --offline`
- **Stress Parallel Check:** `cargo test -p holm-tests --offline -- --test-threads=16`
- **Full Workspace Suite:** `cargo test --workspace --locked --offline`
- **Clippy Gate:** `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`
- **Dependency Hygiene Gate:** `cargo tree --workspace --locked --offline --target all -i ring` (empty; zero `ring` dependency)
- **Visual Parity Gate (Linux):** `HOLM_SELFTEST=<dir> xvfb-run -a -s "-screen 0 1920x1080x24" ./target/release/holm-app` + `PYTHONDONTWRITEBYTECODE=1 python3 -B tools/selftest/compare.py <pair_dir> <out_dir>`
- **Footprint Benchmark (Linux):** `PYTHONDONTWRITEBYTECODE=1 bash tools/measure-footprint.sh --bin target/release/holm-app --cpu --warmup 25 --sample 45 --rounds 3`

## Pass / Fail Semantics
- Clean target: exit code `0` with `0` failed and `0` ignored tests (`#[ignore]`, `#[path = ...]`, and `#[cfg(test)]` backdoors strictly forbidden).
- **Linux CI** executes 100% of portable + Linux + `#[cfg(unix)]` + `XvfbDisplay` + `compare.py` + `measure-footprint.sh` tests (**389** total in `holm-tests`).
- **Windows CI** executes 100% of portable + Windows + `Zone.Identifier` + `UpdateInstaller` Windows tests (**370** non-Linux/non-Unix portable + Windows tests in `holm-tests`).
- **GPU vs CPU Parity**: probes `WgpuRenderer::new_offscreen`; when a hardware GPU adapter is present, runs GPU vs CPU offscreen pixel parity (`share <= 0.01`, threshold `24`), and when `RenderError::NoHardwareAdapter` is returned, verifies clean `RenderBackend::AutoGpuWithCpuFallback` -> `CpuRenderer` fallback.

## Tier 1–4 Coverage Summary (`crates/holm-tests/`)
| Suite / File | Tier | Count | Scope |
|---|---|---:|---|
| `src/lib.rs` (unit self-checks) | Harness | 3 | ZIP duplicate-entry, WS token/unmasked rejection, PNG/JPEG fixture checks |
| `tests/workspace_smoke.rs` | Smoke | 1 | Workspace crate linkage |
| `tests/golden_interop.rs` | Golden | 15 | C#-exported `golden_core_vectors.json` + `golden_crypto_vectors.json` |
| `tests/tier1_workspace_core.rs` | Tier 1 | 82 | Features #1–#9 happy path & boundaries |
| `tests/tier1_sharing_crypto.rs` | Tier 1 | 38 | Features #10–#15 happy path & boundaries (+ M2 `SafeDnsResolver` check) |
| `tests/tier1_platform_ui.rs` | Tier 1 | 38 | Features #16–#22 happy path & boundaries |
| `tests/tier2_workspace_core.rs` | Tier 2 | 86 | Features #1–#9 error/invalid/adversarial |
| `tests/tier2_sharing_crypto.rs` | Tier 2 | 53 | Features #10–#15 error/invalid/adversarial |
| `tests/tier2_platform_ui.rs` | Tier 2 | 37 | Features #16–#22 error/invalid/adversarial |
| `tests/tier3_pairwise.rs` | Tier 3 | 24 | Cross-feature pairwise combinations (`T3-01`..`T3-24`) |
| `tests/tier4_scenarios.rs` | Tier 4 | 12 | Real-world end-to-end workflows (`T4-01`..`T4-12`) |
| **Total (`holm-tests`)** | **All** | **389** | **158 Tier 1 + 176 Tier 2 + 24 Tier 3 + 12 Tier 4 + 15 Golden + 4 Harness/Smoke** |

## 22-Feature Coverage Checklist (Requirements #1–#22)
| # | Feature Area | T1 | T2 | Tier 3 Pairwise | Tier 4 Scenarios | Golden | OS Gating | Status |
|---:|---|---:|---:|---|---|---|---|---|
| 1 | Git Fork/Branch & Coexistence | 5 | 5 | — | `T4-01` | — | Cross-OS | `[x]` |
| 2 | Multi-Crate Workspace & Dep Audit | 5 | 5 | — | `T4-01`, `T4-10` | — | Cross-OS + Linux bench | `[x]` |
| 3 | Core Paths, Security & Legacy Migration | 8 | 10 | `T3-10`, `T3-15`, `T3-24` | `T4-02`, `T4-03`, `T4-04` | Core/Crypto | Cross-OS + `#[cfg(unix)]`/`#[cfg(windows)]` | `[x]` |
| 4 | `AppSettings` JSON Parity | 8 | 8 | `T3-01`, `T3-11` | `T4-02`, `T4-11` | `legacy_winnotch_payload`, 107 defaults | Cross-OS | `[x]` |
| 5 | Designs & JSON Theme Engine | 8 | 9 | `T3-01`, `T3-02` | `T4-02`, `T4-09` | 24 built-ins, `ocean_night` | Cross-OS | `[x]` |
| 6 | Motion & Audio/Cover Math | 8 | 8 | `T3-03`, `T3-12`, `T3-18` | `T4-12` | `Spring`, `CoverMath`, `LevelEnvelope` | Cross-OS | `[~]` *(see `t3_03`, `t3_18` notes below)* |
| 7 | Core Utilities & Productivity Tools | 16 | 16 | `T3-07`, `T3-09`, `T3-13`, `T3-17`, `T3-19` | `T4-12` | `Calculator`, `ReminderParser`, `Achievements` | Cross-OS | `[x]` |
| 8 | System & Online Monitors | 16 | 16 | `T3-10`, `T3-16`, `T3-18`, `T3-21`, `T3-22`, `T3-23`, `T3-24` | `T4-03`, `T4-04`, `T4-06`, `T4-12` | `FocumonLink`, `ClaudeLimits`, `AiUsage` | Cross-OS | `[~]` *(see `t3_18`, `t3_22` notes below)* |
| 9 | Notifications & Updates Core | 8 | 9 | `T3-08`, `T3-20` | `T4-07` | `UpdateService` PE/SHA-256 | Cross-OS + `#[cfg(windows)]` | `[x]` |
| 10 | `ShareCode`, `RelayLink`, `SecureChannel` | 6 | 8 | `T3-04` | `T4-03` | `ShareCode`, `SecureChannel` | Cross-OS | `[x]` |
| 11 | `NearbyService`, `FileTransfer`, `ScreenStream` | 6 | 9 | `T3-04`, `T3-05` | `T4-03`, `T4-05` | P-256 ECDH, SAS, `StreamProtocol` | Cross-OS + `#[cfg(windows)]` | `[x]` |
| 12 | `Friends`, `FriendInvite`, `Chat`, `SendLater`, `Waves` | 7 | 10 | `T3-06`, `T3-07`, `T3-11`, `T3-24` | `T4-02`, `T4-05`, `T4-11` | `FriendInvite`, `wnf1`, `chats.json` | Cross-OS | `[x]` |
| 13 | `PhoneShare` LAN Server | 6 | 9 | `T3-10` | `T4-04` | `PhoneShare` routes/CSP/Range | Cross-OS | `[x]` |
| 14 | `AccountVault`, `AccountSync`, `FirebaseClient` | 6 | 8 | `T3-11` | `T4-02`, `T4-11` | `AccountKeys`, `AccountVault`, `account.json` | Cross-OS | `[x]` |
| 15 | `holm-gif` Hardened GIF Handling | 6 | 9 | `T3-07` | `T4-05`, `T4-08` | `gif` limits/valid/trimmed/rejected | Cross-OS | `[x]` |
| — | *M2 Defense (`SafeDnsResolver`)* | 1 | 0 | — | — | — | Cross-OS | `[x]` |
| 16 | `holm-platform` Traits & `UnixIdentityPlatform` | 5 | 6 | `T3-06`, `T3-09`, `T3-24` | `T4-01`, `T4-02`, `T4-03`, `T4-05`, `T4-11` | `unix_identity_platform` `0x01` | Cross-OS + `#[cfg(unix)]` | `[x]` |
| 17 | `holm-platform-linux` Backend | 6 | 5 | `T3-08`, `T3-17`, `T3-18`, `T3-19`, `T3-21`, `T3-22` | `T4-01`, `T4-06` | — | `#[cfg(target_os = "linux")]` | `[x]` |
| 18 | `holm-platform-windows` Backend & PE Metadata | 5 | 5 | `T3-05`, `T3-08`, `T3-17`, `T3-18`, `T3-19`, `T3-20` | `T4-02`, `T4-06`, `T4-07` | PE metadata fixtures | Cross-OS PE + `#[cfg(windows)]` | `[x]` |
| 19 | `holm-ui` Layout, Text & Dual Renderer | 6 | 5 | `T3-05`, `T3-12`, `T3-14` | `T4-01`, `T4-08`, `T4-09`, `T4-10`, `T4-12` | — | Cross-OS (GPU probe + CPU fallback) | `[x]` |
| 20 | `holm-ui` Theme, `MediaService` & Controls | 5 | 5 | `T3-02`, `T3-03`, `T3-13`, `T3-23` | `T4-01`, `T4-08`, `T4-09`, `T4-12` | — | Cross-OS | `[~]` *(see `t3_03` note below)* |
| 21 | `holm-app` 5 Windows, 15 States & Tools | 6 | 6 | `T3-01`, `T3-03`, `T3-09`, `T3-12`, `T3-13`, `T3-15`, `T3-16`, `T3-17`, `T3-19`, `T3-21`, `T3-22`, `T3-23` | `T4-01`, `T4-03`–`T4-06`, `T4-08`–`T4-12` | — | Cross-OS + `XvfbDisplay` | `[~]` *(see `t3_03`, `t3_18`, `t3_22`)* |
| 22 | `HOLM_SELFTEST`, CI Workflows & Footprint | 5 | 5 | `T3-02`, `T3-08`, `T3-14`, `T3-20` | `T4-01`, `T4-04`, `T4-07`, `T4-09`, `T4-10` | — | Cross-OS + Linux `compare.py` / `measure-footprint.sh` | `[x]` |

## Known Deviations & Open `holm-app` Implementation Defects for M6
1. **Selftest `closed.png` dimensions**: In Rust `holm-app` (`NotchShape::needed_window_height(30.0, 1.0) = 37` @ 2x render scale), `closed.png` is `1120x74` (not `1120x64` as originally written in `spec_tiers34_e2e.md`). Both `T4-01` and `T4-10` verify `(1120, 74)`.
2. **Count reconciliation in `TEST_INFRA.md`**: Reconciled Tier 1 from `157` planned to `158` verified (`82 + 38 + 38`), bringing `holm-tests` to `389` total tests on Linux (`370` Tier 1–4 + `19` Golden/Smoke/Lib).
3. **Genuine `holm-app` `NotchWindow` unwired controller defects discovered in Tier 3 (`tier3_pairwise.rs`)**:
   - **`t3_03_media_cover_math_album_design_and_notch_state_media` (FAILING)**: `MediaEqController::update_backdrop` (`crates/holm-app/src/windows/notch/media_eq.rs:1336`) is never invoked by `NotchWindow::apply_state`, leaving `notch.shape.cover_wash.shown_backdrop == None` in `NotchState::Media`.
   - **`t3_18_audio_level_envelope_and_app_volume_mixer` (FAILING)**: `MediaEqController::update_equalizer` (`crates/holm-app/src/windows/notch/media_eq.rs:1366`) is never invoked by `NotchWindow::apply_state`, leaving `eq_running == false` and preventing `TIMER_EQ_40MS` / `LevelEnvelope` bar animation.
   - **`t3_22_calls_call_pause_media_and_notch_state_call` (FAILING)**: `NotifyCenterController::call_pause` (`crates/holm-app/src/windows/notch/notify_center.rs:751`) is never driven on `TIMER_LIVE_500MS` / `refresh_system_status` to call `platform.media.pause()` / `play_pause()` when calls start or end.
4. **Genuine `holm-app` `HOLM_SELFTEST` defect on `Design = "instrument"`**: Running `HOLM_SELFTEST` with `"Design":"instrument"` fails `invariants::check_verity_placement` (`Verity lane Rect { x: 63.0, y: 12.0, width: 480.0, height: 32.0 } is outside her floor Rect { x: 63.0, y: 14.0, width: 480.0, height: 30.0 } without music`).
5. **Footprint baseline note (`T4-10`)**: `tools/measure-footprint.sh` measures unoptimized `target/debug/holm-app` at `59.8 MB` private memory on Linux Xvfb when `target/release/holm-app` is absent; release builds (`target/release/holm-app`) are gated strictly `< 51.0 MB` against the C# CPU baseline.
6. **Windows-gated tests**: `#[cfg(target_os = "windows")]` assertions (`Zone.Identifier`, Windows `UpdateInstaller` self-replace) are verified by inspection on Linux and run live in Windows CI (`windows-latest`).
7. **Loopback & Isolation Hardening (Iteration 2)**:
   - `t3_06`, `t3_11`, `t3_24`, `t4_05`, and `t4_11` configure `InboxEndpoints { default_server, relay_server }` on ephemeral `127.0.0.1:0` `LoopbackInboxServer` instances (zero outbound `https://ntfy.sh` or `https://relay.holmnotch.ch` traffic).
   - `t3_05` and `t4_05` asynchronously poll `host.has(...) && host.any_ready()` before `StreamHost::publish`, and `t3_05`/`t4_03` bind `0.0.0.0:0` with bounded `AddrInUse` retries around `NearbyService::start()`.
   - `XvfbDisplay::start_with_geometry` probes `-displayfd 1` first and falls back to mutex-serialized `:99..:199` display probing (accepting both `/tmp/.X11-unix/X{d}` and Linux abstract `@/tmp/.X11-unix/X{d}` readiness and cleaning up via `SIGTERM`); `t3_01`'s non-Xvfb fallback verifies `--restart` `HOLM_SELFTEST` exit `0` on `"classic"` before checking `"instrument"` via `EnvVarGuard::with_holm_data`.
   - `t3_15` guards `Diag::set_enabled(true)` with `DiagLogGuard`, and `t3_24` isolates `SendLater::folder_in` with `EnvVarGuard` pointing `XDG_RUNTIME_DIR` to a `0700` temp runtime directory.
