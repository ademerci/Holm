# M6 Final Benchmarks & Verification Report

Measured on `feature/rust-rewrite` after configuring `[profile.release]` (`opt-level = "s"`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`, with `opt-level = 3` for `tiny-skia`, `tiny-skia-path`, and `holm-core`).

## 1. Linux Release Footprint (`tools/measure-footprint.sh`)

Command:
```bash
bash tools/measure-footprint.sh --bin target/release/holm-app --json /tmp/holm-m6-footprint.json --markdown /tmp/holm-m6-footprint.md
```
Parameters: `warmup = 25s`, `sample = 45s`, `rounds = 1`, `throwaway_warmup = false` (isolated Xvfb session).

| Metric | Rust `holm-app` (Observed) | C#/.NET Baseline (`PROJECT.md`) |
| --- | ---: | ---: |
| **Binary Size** | **21.50 MB** (`22M` `ls -lh`) | ~85–110 MB |
| **Idle Private Memory** | **29.8 MB** | 132 MB |
| **Idle PSS** | **29.9 MB** | — |
| **Idle RSS** | **34.4 MB** | 158 MB |
| **VmPeak** | **296.9 MB** | — |
| **Cold Startup (Wall / CPU)** | **82.0 ms** / **570.0 ms** | — |
| **Idle CPU** | **147.0 ms/min** | — |
| **Threads** | **4.0** | — |

## 2. Workspace Test & Lint Verification

All commands executed with `--locked --offline` on `x86_64-unknown-linux-gnu`:

- `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: **PASS** (`0` warnings)
- `cargo tree -i ring --target all --offline`: **PASS** (`0` `ring` dependencies)
- `git diff --name-only main -- Holm.slnx Holm.App Holm.Core Holm.Platform Holm.Platform.Linux Holm.Platform.Windows Holm.Tests`: **PASS** (empty — `0` C#/.NET files modified)
- `cargo test --workspace --locked --offline`: **1,024 passed, 0 failed, 0 ignored**
  - `holm-core` (unit): 303
  - `holm-gif` (unit 25 + golden/adversarial 4): 29
  - `holm-platform` (unit): 17
  - `holm-platform-linux` (unit): 52
  - `holm-platform-windows` (unit): 33
  - `holm-ui` (unit 1 + layer1 9 + layer2 9 + scene_input 8): 27
  - `holm-app` (unit 31 + `m5a_2..m5b` integration 143): 174
  - `holm-tests` (unit 3 + golden 15 + T1 158 + T2 176 + T3 24 + T4 12 + smoke 1): 389

## 3. Visual Self-Test (`HOLM_SELFTEST` + `compare.py`)

Executed two consecutive release runs under `xvfb-run -a -s "-screen 0 1920x1080x24"` with isolated `HOLM_DATA` and compared via `python3 tools/selftest/compare.py`:

- `closed.png`: `RunA vs RunB: 0.000% of pixels noticeably different, largest difference 0`
- `open.png`: `RunA vs RunB: 0.000% of pixels noticeably different, largest difference 0`
- All 10 self-test PNGs (`account.png`, `ai-launcher-icons.png`, `beam.png`, `closed.png`, `notification-badges.png`, `open.png`, `verity-moves.png`, `verity-open-music.png`, `verity-open.png`, `verity.png`) + `report.txt` generated cleanly with exit code `0`.
