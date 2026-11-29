# Milestone M1 Handoff Report — COMPLETE (Gate PASS)

**Type:** Hard  
**Milestone:** M1 — Workspace Scaffold, Git Branch, Dep Hygiene & `holm-core` Foundation  
**Branch:** `feature/rust-rewrite` (cut from `main` `e070f54`; C# files 100% untouched)  
**Final Verdict:** **M1 COMPLETE (M1a Gate PASS + M1b Gate PASS + M1c Gate PASS)**

---

## Sub-Milestone Summary

| Sub-Milestone | Scope | Gate Verdict | Verified Test Count & Verifiers |
|---|---|---|---|
| **M1a** | 8-crate Cargo workspace (`Cargo.toml`, `Cargo.lock`), dep hygiene, `holm-core` (`diag`, `security`, `settings`, `design`, `spring`, `cover_math`, `audio_math`, `layout`) | **PASS (Iter 2)** | **55/55** workspace (`54` `holm-core` + `1` `holm-tests`), `0` clippy warnings; Reviewer `APPROVE`, Challenger `APPROVE`, Auditor `CLEAN` |
| **M1b** | `crates/holm-core/src/tools/` (all 11 modules: `calculator`, `notepad`, `reminders`, `countdown`, `sleep_timer`, `clipboard`, `color_pick`, `achievements`, `today`, `shelf`, `verity`); fixed `friend-1` glyph (`\u{EAFA}` -> `\u{E8FA}` + 22-glyph regression test) & `reminders.rs` unused `mut` | **PASS (Iter 2)** | **146/146** workspace (`145` `holm-core` [54 M1a + 91 M1b] + `1` `holm-tests`), `0` clippy warnings; Reviewer `APPROVE`, Challenger `APPROVE` (`144,844` assertions), Auditor `CLEAN` |
| **M1c** | `crates/holm-core/src/system/` (17 modules), `notify/` (3 modules), `updates/` (3 modules: `pe_check`, `update_service`, `update_installer`), `ensure_rustls_provider()`, `quinn*` removed from `Cargo.lock`, `cargo tree -i ring --target all` empty, M3/E2E `pub` exports | **PASS (Iter 2)** | **210/210** workspace (`209` `holm-core` + `1` `holm-tests`), `0` clippy warnings; Reviewer `APPROVE`, Challenger `APPROVE` (`20/20` isolated probes), Auditor `CLEAN` |

*(Plus M2a subsequently added `SafeDnsResolver` + 3 tests to `crates/holm-core/src/security.rs`, bringing `holm-core` to **212/212** passing tests.)*

## Notes
- **Crypto / Dependency Hygiene:** `reqwest` uses `rustls-no-provider` + explicit `rustls` (`aws_lc_rs`, `std`, `tls12`). `quinn`, `quinn-proto`, and `quinn-udp` are completely absent from `Cargo.lock`, and `cargo tree -i ring --target all --offline` is empty. (Upstream `rustls-webpki 0.103.17` declares an unactivated optional `ring?/alloc` feature so Cargo v4 retains a dormant uncompiled `ring@0.17.14` record in `Cargo.lock`.)
- **Windows-only paths:** `UpdateInstaller::windows_process_start_ticks()` (`GetCurrentProcess`/`GetProcessTimes` FFI) and Windows file-attribute fallbacks were verified via static ABI inspection and cross-OS `filetime_to_dotnet_ticks` tests on Linux.
- **Non-blocking low-severity caveats recorded:** `reminders.rs` `char::is_numeric()`/`is_alphanumeric()` vs .NET Regex `\d`/`\w` on Unicode `OtherNumber` (`½`, `²`), and `SpeedTest` building one `reqwest::Client` per phase/stream.
