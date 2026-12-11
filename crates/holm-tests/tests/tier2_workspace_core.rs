//! Opaque-box Tier 2 (boundary / corner / negative) E2E test suite for Features #1–#9.
//!
//! Covers:
//! - Feature #1 (`F01-T2-01`..`F01-T2-05`): Git fork/branch & C# coexistence boundaries
//! - Feature #2 (`F02-T2-01`..`F02-T2-05`): Workspace isolation, lock reproducibility, dep hygiene
//! - Feature #3 (`T2-03-01`..`T2-03-10`): Core paths, security guards & legacy migration
//! - Feature #4 (`T2-04-01`..`T2-04-08`): `AppSettings` JSON parity & error resilience
//! - Feature #5 (`T2-05-01`..`T2-05-09`): Designs & JSON theme engine validation
//! - Feature #6 (`T2-06-01`..`T2-06-08`): Motion & audio/cover math boundaries
//! - Feature #7 (`T2-07-01`..`T2-07-16`): Core utilities & productivity tools boundaries
//! - Feature #8 (`T2-08-01`..`T2-08-16`): System & online monitors boundaries
//! - Feature #9 (`T2-09-01`..`T2-09-09`): Notifications & updates core boundaries

use std::fs::{self, File};
use std::io::{self, Cursor};
use std::net::{IpAddr, TcpListener};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use holm_core::audio_math::LevelEnvelope;
use holm_core::cover_math::CoverMath;
use holm_core::design::Designs;
use holm_core::diag::{Diag, FormerName};
use holm_core::layout::{BigClock, HomeLayout, NotchPlacement, Sky};
use holm_core::notify::{BadgeCounter, DownloadEvent, DownloadWatcher, Messengers, NotificationBadges};
use holm_core::security::{SafeDnsResolver, SecurityGuards};
use holm_core::settings::AppSettings;
use holm_core::spring::{Spring, SpringConfig, SpringValue};
use holm_core::system::{
    AiTool, AiUsage, AiUsageReader, AppVolumeList, AudioSessionInfo, Browsers, CallPause, Calls,
    CapsKey, ClaudeLimits, DiskSpace, Focumon, FocumonLink, FocumonPhase, FocumonRequest,
    FolderPack, NetAdapter, NetworkInfo, NetworkInterfaceType, Outage, QuietHours, Sensor,
    SensorUse, SpeedTest, SpeedTestError, Verdict, VpnNames, Weather,
};
use holm_core::tools::{
    AchievementBook, Area, Calculator, ClipboardHistory, ClipboardWipe, ColorPick, Countdown,
    CountdownError, IdleStatus, Notepad, ReminderParser, Shelf, Today, Verity, VerityMood,
    VerityRoam,
};
use holm_core::updates::{
    PeError, UpdateError, UpdateInstaller, UpdateRelease, UpdateService, VersionTuple, pe_check,
};
use holm_tests::{
    DiagLogGuard, EnvVarGuard, LoopbackGuard, LoopbackHttpServer, PeFixtureBuilder, ReadOnlyGuard,
    RecordedRequest, ScriptedResponse, SpringGlobalGuard, TempDir, ZipFixtureBuilder,
    generate_p256_spki, generate_p384_spki, load_golden_core, make_ec_spki, secp256k1_sample_spki,
    send_raw_http, workspace_root,
};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

// ============================================================================
// Feature #1 — Git Fork/Branch & C# Coexistence (F01-T2-01 .. F01-T2-05)
// ============================================================================

#[test]
fn f01_t2_01_branch_naming_compliance() {
    let root = workspace_root();
    let out = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(&root)
        .output()
        .expect("run git rev-parse");
    assert!(out.status.success(), "git rev-parse failed");
    let branch = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert!(!branch.is_empty());

    // CI checkouts run detached (`HEAD`), and temporary integration/swarm worktrees use
    // `rust-integration` or `swarm/*`; feature/fix PR branches must obey `<type>/<topic>`.
    if branch == "HEAD" || branch == "rust-integration" || branch.starts_with("swarm/") {
        return;
    }

    let parts: Vec<&str> = branch.split('/').collect();
    assert_eq!(parts.len(), 2, "branch must have single slash: {branch}");
    assert!(!parts[0].is_empty() && !parts[1].is_empty());
    assert!(
        parts
            .iter()
            .all(|p| p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')),
        "branch must be ASCII lowercase/digits/hyphens: {branch}"
    );
    let words: Vec<&str> = parts[1].split('-').filter(|w| !w.is_empty()).collect();
    assert!(words.len() <= 5, "topic should be <= 5 words: {branch}");
}

#[test]
fn f01_t2_02_zero_accidental_deletion_or_edits_to_csharp_sources() {
    let root = workspace_root();
    let main_ref = ["origin/main", "main"]
        .into_iter()
        .find(|cand| {
            Command::new("git")
                .args(["rev-parse", "--verify", cand])
                .current_dir(&root)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        })
        .expect("expected origin/main or main ref to compare C# sources");

    let out = Command::new("git")
        .args([
            "diff",
            "--name-status",
            main_ref,
            "--",
            "Holm.slnx",
            "Holm.Core",
            "Holm.Platform",
            "Holm.Platform.Linux",
            "Holm.Platform.Windows",
            "Holm.App",
            "Holm.Tests",
        ])
        .current_dir(&root)
        .output()
        .expect("run git diff vs main");
    assert!(out.status.success(), "git diff failed");
    let diff = String::from_utf8_lossy(&out.stdout);
    assert!(
        diff.trim().is_empty(),
        "C# solution/sources must remain unmodified vs {main_ref}, found:\n{diff}"
    );
}

#[test]
fn f01_t2_03_no_hardcoded_giphy_key_or_secrets_committed() {
    let root = workspace_root();
    let gitignore = fs::read_to_string(root.join(".gitignore")).expect("read .gitignore");
    assert!(
        gitignore.lines().any(|l| l.trim() == "giphy.key"),
        ".gitignore must ignore giphy.key"
    );

    let tracked_key = Command::new("git")
        .args(["ls-files", "giphy.key"])
        .current_dir(&root)
        .output()
        .expect("git ls-files giphy.key");
    assert!(tracked_key.status.success());
    assert!(
        String::from_utf8_lossy(&tracked_key.stdout).trim().is_empty(),
        "giphy.key must never be tracked in git"
    );

    // Ensure no Anthropic API keys or real Firebase private keys are committed in Rust crates.
    // Build the regex dynamically so git grep does not self-match this test file.
    let secret_pattern = concat!(
        "sk-ant-",
        "api[A-Za-z0-9_-]{10,}|BEGIN ",
        "PRIVATE KEY"
    );
    let grep_out = Command::new("git")
        .args([
            "grep",
            "-n",
            "-E",
            secret_pattern,
            "--",
            "crates/",
        ])
        .current_dir(&root)
        .output()
        .expect("git grep crates");
    assert!(
        grep_out.stdout.is_empty(),
        "unexpected secret-like material in crates/: {}",
        String::from_utf8_lossy(&grep_out.stdout)
    );
}

#[test]
fn f01_t2_04_offline_local_branch_works_without_gh_auth() {
    let root = workspace_root();
    let head_check = Command::new("git")
        .args(["rev-parse", "--verify", "HEAD"])
        .current_dir(&root)
        .output()
        .expect("git rev-parse --verify HEAD");
    assert!(
        head_check.status.success(),
        "local git HEAD must resolve independently of remote fork"
    );

    // Cargo offline metadata resolution works with zero network / GitHub auth
    let meta = Command::new("cargo")
        .args(["metadata", "--no-deps", "--offline", "--format-version", "1"])
        .current_dir(&root)
        .output()
        .expect("cargo metadata --offline");
    assert!(
        meta.status.success(),
        "cargo metadata --offline failed: {}",
        String::from_utf8_lossy(&meta.stderr)
    );
}

#[test]
fn f01_t2_05_shared_tools_scripts_preserved_for_dual_stack_comparison() {
    let root = workspace_root();
    let compare_py = root.join("tools/selftest/compare.py");
    let measure_ps1 = root.join("tools/Measure-Footprint.ps1");
    let icons_txt = root.join("tools/icon-font/icons.txt");
    let icon_build_py = root.join("tools/icon-font/build.py");

    assert!(compare_py.is_file(), "missing tools/selftest/compare.py");
    assert!(measure_ps1.is_file(), "missing tools/Measure-Footprint.ps1");
    assert!(icons_txt.is_file(), "missing tools/icon-font/icons.txt");
    assert!(icon_build_py.is_file(), "missing tools/icon-font/build.py");

    let pycache_dir = TempDir::new("f01-t2-05-pycache");
    let selftest_pycache = root.join("tools/selftest/__pycache__");
    let icon_pycache = root.join("tools/icon-font/__pycache__");
    let selftest_before = fs::metadata(&selftest_pycache).and_then(|m| m.modified()).ok();
    let icon_before = fs::metadata(&icon_pycache).and_then(|m| m.modified()).ok();

    let py_compile = Command::new("python3")
        .env("PYTHONPYCACHEPREFIX", pycache_dir.path())
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .args([
            "-B",
            "-m",
            "py_compile",
            compare_py.to_str().unwrap(),
            icon_build_py.to_str().unwrap(),
        ])
        .current_dir(&root)
        .output()
        .expect("python3 -m py_compile");
    assert!(
        py_compile.status.success(),
        "py_compile failed: {}",
        String::from_utf8_lossy(&py_compile.stderr)
    );
    assert_eq!(
        fs::metadata(&selftest_pycache).and_then(|m| m.modified()).ok(),
        selftest_before,
        "py_compile must not create or touch tools/selftest/__pycache__"
    );
    assert_eq!(
        fs::metadata(&icon_pycache).and_then(|m| m.modified()).ok(),
        icon_before,
        "py_compile must not create or touch tools/icon-font/__pycache__"
    );

    let icons = fs::read_to_string(&icons_txt).expect("read icons.txt");
    let count = icons
        .lines()
        .filter(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with('#')
        })
        .count();
    assert!(count >= 90, "expected >= 90 icons in icons.txt, got {count}");

    let ps1 = fs::read_to_string(&measure_ps1).expect("read Measure-Footprint.ps1");
    assert!(ps1.contains("PrivateMemorySize64") && ps1.contains("TotalProcessorTime"));
}

// ============================================================================
// Feature #2 — Multi-Crate Workspace & Dependency Audit (F02-T2-01 .. F02-T2-05)
// ============================================================================

#[test]
fn f02_t2_01_windows_only_crate_isolation_in_workspace() {
    let root = workspace_root();
    let meta_out = Command::new("cargo")
        .args(["metadata", "--no-deps", "--offline", "--format-version", "1"])
        .current_dir(&root)
        .output()
        .expect("cargo metadata");
    assert!(meta_out.status.success());
    let meta: Value = serde_json::from_slice(&meta_out.stdout).expect("parse cargo metadata");
    let packages = meta["packages"].as_array().expect("packages array");
    assert!(
        packages
            .iter()
            .any(|p| p["name"].as_str() == Some("holm-platform-windows")),
        "holm-platform-windows must be present as a workspace member"
    );

    let win_toml = fs::read_to_string(root.join("crates/holm-platform-windows/Cargo.toml"))
        .expect("read holm-platform-windows Cargo.toml");
    assert!(win_toml.contains("holm-platform"));
    // Verify it does not unconditionally pull Linux-only crates
    assert!(!win_toml.contains("holm-platform-linux"));
    assert!(!win_toml.contains("x11rb"));
    assert!(!win_toml.contains("wayland"));
}

#[test]
fn f02_t2_02_cargo_lock_reproducibility_locked_offline() {
    let root = workspace_root();
    let lock_path = root.join("Cargo.lock");
    assert!(lock_path.is_file(), "Cargo.lock must exist at workspace root");
    let lock_before = fs::read(&lock_path).expect("read Cargo.lock");

    // Note: use `cargo metadata --locked --offline` rather than nested `cargo check`
    // to avoid deadlocking on the shared `target/` build lock inside `cargo test`.
    let out = Command::new("cargo")
        .args(["metadata", "--locked", "--offline", "--format-version", "1"])
        .current_dir(&root)
        .output()
        .expect("cargo metadata --locked --offline");
    assert!(
        out.status.success(),
        "cargo metadata --locked --offline failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let lock_after = fs::read(&lock_path).expect("re-read Cargo.lock");
    assert_eq!(lock_before, lock_after, "Cargo.lock must not be mutated");
}

#[test]
fn f02_t2_03_clippy_cleanliness_first_party_crates() {
    let root = workspace_root();
    // Use an isolated RAII TempDir (`Drop` cleans it up even on panic) so parallel
    // `cargo test` never blocks on `target/.cargo-lock` or touches sibling WIP crates.
    let clippy_target = TempDir::new("f02-t2-03-clippy");
    let out = Command::new("cargo")
        .args([
            "clippy",
            "-p",
            "holm-core",
            "-p",
            "holm-gif",
            "-p",
            "holm-tests",
            "--all-targets",
            "--offline",
            "--target-dir",
        ])
        .arg(clippy_target.path())
        .args(["--", "-D", "warnings"])
        .current_dir(&root)
        .output()
        .expect("run scoped cargo clippy");
    assert!(
        out.status.success(),
        "scoped cargo clippy -D warnings failed (exit {:?}):\nstdout:\n{}\nstderr:\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn f02_t2_04_no_runtime_c_library_hard_link_in_app_or_linux_manifests() {
    let root = workspace_root();
    let app_toml = fs::read_to_string(root.join("crates/holm-app/Cargo.toml"))
        .expect("read holm-app/Cargo.toml");
    let linux_toml = fs::read_to_string(root.join("crates/holm-platform-linux/Cargo.toml"))
        .expect("read holm-platform-linux/Cargo.toml");
    let ui_toml = fs::read_to_string(root.join("crates/holm-ui/Cargo.toml"))
        .expect("read holm-ui/Cargo.toml");

    let forbidden_c_wrappers = [
        "libpulse-sys",
        "dbus-sys",
        "x11-dl",
        "x11",
        "wayland-sys",
        "freetype-sys",
        "fontconfig-sys",
        "openssl-sys",
        "skia-safe",
    ];
    for (name, content) in [
        ("holm-app", &app_toml),
        ("holm-platform-linux", &linux_toml),
        ("holm-ui", &ui_toml),
    ] {
        for dep in forbidden_c_wrappers {
            let uses = content.lines().any(|line| {
                let t = line.trim();
                !t.starts_with('#')
                    && (t.starts_with(&format!("{dep} ")) || t.starts_with(&format!("{dep}=")))
            });
            assert!(!uses, "{name} must not depend on C -sys wrapper {dep}");
        }
    }

    // If a compiled `holm-app` binary already exists on disk, also verify its ELF DT_NEEDED entries
    // do not hard-link libpulse.so.0 or libXext.so.6.
    for rel in ["target/release/holm-app", "target/debug/holm-app"] {
        let bin = root.join(rel);
        if bin.is_file()
            && let Ok(out) = Command::new("readelf").args(["-d", bin.to_str().unwrap()]).output()
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(
                !text.contains("libpulse.so.0") && !text.contains("libXext.so.6"),
                "{rel} must not hard-link optional .so libs:\n{text}"
            );
        }
    }
}

#[test]
fn f02_t2_05_holm_tests_opaque_box_boundary_check() {
    let root = workspace_root();
    let tests_crate = root.join("crates/holm-tests");
    let cargo_toml = fs::read_to_string(tests_crate.join("Cargo.toml"))
        .expect("read crates/holm-tests/Cargo.toml");
    assert!(!cargo_toml.contains("tempfile"), "tempfile is not in Cargo.lock");

    // Construct needles dynamically so this assertion never self-matches its own source text.
    let attr_needle_1 = concat!("#[", "path =");
    let attr_needle_2 = concat!("#[", "path=");

    for dir_name in ["src", "tests"] {
        let dir = tests_crate.join(dir_name);
        if !dir.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&dir).expect("read holm-tests dir") {
            let path = entry.expect("dir entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let text = fs::read_to_string(&path).expect("read .rs file");
            assert!(
                !text.contains(attr_needle_1) && !text.contains(attr_needle_2),
                "opaque-box violation: private module include found in {}",
                path.display()
            );
        }
    }
}

// ============================================================================
// Feature #3 — Core Paths, Security & Legacy Migration (T2-03-01 .. T2-03-10)
// ============================================================================

#[test]
fn t2_03_01_former_name_migrate_never_overwrites_existing_settings() {
    let root = TempDir::new("t2_03_01");
    let old_dir = root.join("WinNotch");
    let new_dir = root.join("Holm");
    fs::create_dir_all(&old_dir).unwrap();
    fs::create_dir_all(&new_dir).unwrap();
    fs::write(old_dir.join("settings.json"), r#"{"Animations":false}"#).unwrap();
    let existing = r#"{"Animations":true,"Bounce":false}"#;
    fs::write(new_dir.join("settings.json"), existing).unwrap();

    let migrated = FormerName::migrate_dirs(&old_dir, &new_dir).unwrap();
    assert!(!migrated);
    assert_eq!(fs::read_to_string(new_dir.join("settings.json")).unwrap(), existing);
}

#[cfg(unix)]
#[test]
fn t2_03_02_symlinked_or_non_dir_private_directory_rejected() {
    use std::os::unix::fs::symlink;

    let root = TempDir::new("t2_03_02");
    let real = root.join("real");
    fs::create_dir_all(&real).unwrap();
    let link = root.join("link");
    symlink(&real, &link).unwrap();

    let err = SecurityGuards::ensure_private_directory(&link).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    assert!(
        err.to_string().to_lowercase().contains("symlink"),
        "unexpected error: {err}"
    );

    let file_path = root.join("regular_file");
    fs::write(&file_path, b"not a dir").unwrap();
    let file_err = SecurityGuards::ensure_private_directory(&file_path).unwrap_err();
    assert_eq!(file_err.kind(), io::ErrorKind::AlreadyExists);
}

#[cfg(unix)]
#[test]
fn t2_03_03_unsafe_xdg_runtime_dir_falls_back_to_diag_tmp() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let root = TempDir::new("t2_03_03");
    let diag_dir = root.join("diag");
    let real_dir = root.join("real_xdg");
    fs::create_dir_all(&real_dir).unwrap();

    // 1. Relative XDG_RUNTIME_DIR -> fallback
    {
        let mut env = EnvVarGuard::new();
        env.set("XDG_RUNTIME_DIR", "relative/runtime");
        let got = SecurityGuards::get_private_temp_directory_in("Beam", &diag_dir).unwrap();
        assert_eq!(got, diag_dir.join("tmp").join("Beam"));
        assert_eq!(fs::metadata(&got).unwrap().permissions().mode() & 0o777, 0o700);
    }

    // 2. Symlinked XDG_RUNTIME_DIR -> fallback
    {
        let link = root.join("xdg_symlink");
        symlink(&real_dir, &link).unwrap();
        let mut env = EnvVarGuard::new();
        env.set("XDG_RUNTIME_DIR", link.as_os_str());
        let got = SecurityGuards::get_private_temp_directory_in("Beam", &diag_dir).unwrap();
        assert_eq!(got, diag_dir.join("tmp").join("Beam"));
    }

    // 3. Overly broad 0755 XDG_RUNTIME_DIR -> fallback
    {
        let broad = root.join("xdg_broad");
        fs::create_dir_all(&broad).unwrap();
        fs::set_permissions(&broad, fs::Permissions::from_mode(0o755)).unwrap();
        let mut env = EnvVarGuard::new();
        env.set("XDG_RUNTIME_DIR", broad.as_os_str());
        let got = SecurityGuards::get_private_temp_directory_in("Beam", &diag_dir).unwrap();
        assert_eq!(got, diag_dir.join("tmp").join("Beam"));
        assert_eq!(fs::metadata(&got).unwrap().permissions().mode() & 0o777, 0o700);
    }
}

#[test]
fn t2_03_04_is_public_ip_rejects_all_private_and_special_ranges() {
    let rejected = [
        "127.0.0.1",
        "127.255.255.254",
        "::1",
        "::ffff:127.0.0.1",
        "10.0.0.1",
        "10.255.255.255",
        "172.16.0.1",
        "172.31.255.254",
        "192.168.0.1",
        "192.168.255.254",
        "::ffff:10.0.0.1",
        "::ffff:172.16.0.1",
        "::ffff:192.168.1.1",
        "169.254.169.254",
        "169.254.0.1",
        "fe80::1",
        "::ffff:169.254.169.254",
        "100.64.0.1",
        "100.100.100.100",
        "100.127.255.254",
        "fc00::1",
        "fd12:3456:789a::1",
        "0.0.0.0",
        "::",
        "224.0.0.1",
        "255.255.255.255",
        "ff02::1",
        "192.0.0.1",
        "192.0.2.1",
        "198.18.0.1",
        "198.19.255.255",
        "198.51.100.1",
        "203.0.113.1",
        "2001:db8::1",
        "2001::1",
        "2002:0a00:0001::1",
    ];
    for ip_str in rejected {
        let ip: IpAddr = ip_str.parse().unwrap();
        assert!(
            !SecurityGuards::is_public_ip(Some(ip)),
            "expected {ip_str} to be rejected as non-public"
        );
    }
    assert!(!SecurityGuards::is_public_ip(None));
}

#[tokio::test]
async fn t2_03_05_safe_https_uri_and_dns_resolver_reject_unsafe_targets() {
    let unsafe_urls = [
        None,
        Some(""),
        Some("   "),
        Some("http://relay.holmnotch.ch"),
        Some("ftp://relay.holmnotch.ch"),
        Some("https://user:pass@relay.holmnotch.ch"),
        Some("https://relay.holmnotch.ch?a=1"),
        Some("https://relay.holmnotch.ch#f"),
        Some("https://192.168.1.5"),
        Some("https://169.254.169.254"),
        Some("https://mybox.local"),
        Some("https://svc.internal"),
        Some("https://nas.lan"),
        Some("https://app.localhost"),
        Some("https://intranet"),
        Some("https://localhost"),
        Some("http://127.0.0.1:8080"),
        Some("https://[::1]:8443"),
    ];
    for u in unsafe_urls {
        assert!(
            !SecurityGuards::is_safe_public_https_uri_with_loopback(u, false),
            "expected unsafe URI rejected: {u:?}"
        );
    }

    // Even when allow_loopback_when_testing = true, if global hook is false, loopback is rejected.
    {
        let _guard = LoopbackGuard::new(false);
        assert!(!SecurityGuards::is_safe_public_https_uri(
            Some("http://127.0.0.1:8080"),
            true
        ));
    }

    // DNS resolver rejects loopback & link-local IMDS when loopback_allowed=false
    let resolver = SafeDnsResolver::with_loopback_allowed(false);
    for host in ["127.0.0.1", "169.254.169.254", "::1", "localhost", ""] {
        let res = resolver.resolve_and_validate(host).await;
        assert!(res.is_err(), "SafeDnsResolver must reject {host:?}");
    }
    // Still rejects 169.254.169.254 even when loopback is enabled
    let lb_resolver = SafeDnsResolver::with_loopback_allowed(true);
    assert_eq!(
        lb_resolver
            .resolve_and_validate("169.254.169.254")
            .await
            .unwrap_err()
            .kind(),
        io::ErrorKind::PermissionDenied
    );
}

#[test]
fn t2_03_06_dangerous_open_extension_blocks_executables_and_obfuscation() {
    let blocked = [
        Some(".exe"),
        Some("payload.exe"),
        Some("PAYLOAD.EXE"),
        Some("lib.dll"),
        Some("run.bat"),
        Some("run.cmd"),
        Some("script.ps1"),
        Some("a.vbs"),
        Some("a.js"),
        Some("a.jse"),
        Some("a.wsf"),
        Some("a.wsh"),
        Some("a.hta"),
        Some("a.lnk"),
        Some("a.url"),
        Some("a.desktop"),
        Some("a.sh"),
        Some("app.AppImage"),
        Some("app.jar"),
        Some("tool.py"),
        Some("disk.iso"),
        Some("evil.exe. "),
        Some("dir/evil.ps1."),
        Some(""),
        Some("   "),
        None,
    ];
    for item in blocked {
        assert!(
            SecurityGuards::is_dangerous_open_extension(item),
            "expected dangerous=true for {item:?}"
        );
    }

    let allowed = [
        "photo.png",
        "photo.jpg",
        "report.pdf",
        "notes.txt",
        "clip.mp4",
        "archive.zip",
        "README",
    ];
    for item in allowed {
        assert!(
            !SecurityGuards::is_dangerous_open_extension(Some(item)),
            "expected dangerous=false for {item:?}"
        );
    }
}

#[test]
fn t2_03_07_strict_p256_spki_rejects_other_curves_and_trailing_bytes() {
    let (valid_p256, raw_point) = generate_p256_spki();
    assert!(SecurityGuards::is_p256_spki(&valid_p256));

    // P-384 SPKI
    let p384 = generate_p384_spki();
    assert!(!SecurityGuards::is_p256_spki(&p384));
    assert!(SecurityGuards::import_p256_public_key(&p384).is_err());

    // secp256k1 SPKI
    let k1 = secp256k1_sample_spki();
    assert!(!SecurityGuards::is_p256_spki(&k1));
    assert!(SecurityGuards::import_p256_public_key(&k1).is_err());

    // Valid P-256 SPKI with wrong curve OID (P-384 OID + P-256 point)
    let mismatched = make_ec_spki("1.3.132.0.34", &raw_point);
    assert!(!SecurityGuards::is_p256_spki(&mismatched));

    // Trailing 0x00 byte appended to valid SPKI
    let mut with_trailing = valid_p256.clone();
    with_trailing.push(0x00);
    assert!(!SecurityGuards::is_p256_spki(&with_trailing));
    assert!(SecurityGuards::import_p256_public_key(&with_trailing).is_err());

    // Raw point, truncated, empty
    assert!(!SecurityGuards::is_p256_spki(&raw_point));
    assert!(!SecurityGuards::is_p256_spki(&[1, 2, 3]));
    assert!(!SecurityGuards::is_p256_spki(&[]));
}

#[test]
fn t2_03_08_safe_file_name_traversal_reserved_bidi_and_length_cap() {
    assert_eq!(SecurityGuards::safe_file_name(Some(r"..\..\evil.txt")), "evil.txt");
    assert_eq!(SecurityGuards::safe_file_name(Some("../../../etc/passwd")), "passwd");
    assert_eq!(SecurityGuards::safe_file_name(Some("CON")), "_CON");
    assert_eq!(SecurityGuards::safe_file_name(Some("nul.txt")), "_nul.txt");
    assert_eq!(SecurityGuards::safe_file_name(Some("LPT1.log")), "_LPT1.log");
    assert_eq!(SecurityGuards::safe_file_name(Some("x:y?.txt")), "x_y_.txt");
    assert_eq!(SecurityGuards::safe_file_name(Some("...")), "file");
    assert_eq!(SecurityGuards::safe_file_name(Some("")), "file");
    assert_eq!(SecurityGuards::safe_file_name(None), "file");

    // Bidi override U+202E and other direction marks replaced with '_'
    assert_eq!(
        SecurityGuards::safe_file_name(Some("holiday\u{202E}gpj.exe")),
        "holiday_gpj.exe"
    );
    for ch in ['\u{200E}', '\u{200F}', '\u{061C}', '\u{202A}', '\u{2066}', '\u{2069}'] {
        let s = format!("a{ch}b.txt");
        assert_eq!(SecurityGuards::safe_file_name(Some(&s)), "a_b.txt");
    }

    let long_pdf = format!("{}.pdf", "a".repeat(400));
    let sanitized = SecurityGuards::safe_file_name(Some(&long_pdf));
    assert_eq!(sanitized.chars().count(), 150);
    assert!(sanitized.ends_with(".pdf"));
}

#[test]
fn t2_03_09_safe_file_name_drops_oversized_extension() {
    let name = format!("{}.{}", "a".repeat(160), "b".repeat(25));
    let sanitized = SecurityGuards::safe_file_name(Some(&name));
    assert_eq!(sanitized.chars().count(), 150);
    assert_eq!(sanitized, "a".repeat(150));
}

#[test]
fn t2_03_10_diag_log_gated_by_enabled_and_error_always_logs() {
    let dir = TempDir::new("t2_03_10");
    {
        let _diag = DiagLogGuard::new(false);
        assert!(!Diag::is_enabled());
        Diag::log_in(dir.path(), "should not appear");
        assert!(!dir.join("diag.log").exists());

        Diag::error_in(dir.path(), "fatal failure");
        let err_path = dir.join("error.log");
        assert!(err_path.is_file());
        let text = fs::read_to_string(&err_path).unwrap();
        assert!(text.contains("fatal failure"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&err_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }
}

// ============================================================================
// Feature #4 — AppSettings JSON Parity (T2-04-01 .. T2-04-08)
// ============================================================================

#[test]
fn t2_04_01_explicit_sizes_override_legacy_scale_regardless_of_key_order() {
    let cases = [
        (r#"{"Scale":1.15,"CollapsedScale":0.85}"#, 0.85, 1.15),
        (r#"{"CollapsedScale":0.85,"Scale":1.15}"#, 0.85, 1.15),
        (r#"{"Scale":1.15,"ExpandedScale":1.3}"#, 1.15, 1.3),
        (r#"{"ExpandedScale":1.3,"Scale":1.15}"#, 1.15, 1.3),
        (r#"{"CollapsedScale":0.85,"ExpandedScale":1.3,"Scale":1.15}"#, 0.85, 1.3),
    ];
    for (json, exp_c, exp_e) in cases {
        let s: AppSettings = serde_json::from_str(json).unwrap();
        assert!((s.collapsed_scale - exp_c).abs() < 1e-12, "json={json}");
        assert!((s.expanded_scale - exp_e).abs() < 1e-12, "json={json}");
    }
}

#[test]
fn t2_04_02_single_explicit_size_leaves_sibling_at_one() {
    let s1: AppSettings = serde_json::from_str(r#"{"CollapsedScale":0.85}"#).unwrap();
    assert!((s1.collapsed_scale - 0.85).abs() < 1e-12);
    assert!((s1.expanded_scale - 1.0).abs() < 1e-12);

    let s2: AppSettings = serde_json::from_str(r#"{"ExpandedScale":1.3}"#).unwrap();
    assert!((s2.collapsed_scale - 1.0).abs() < 1e-12);
    assert!((s2.expanded_scale - 1.3).abs() < 1e-12);
}

#[test]
fn t2_04_03_unknown_legacy_fields_ignored_cleanly() {
    let json = r#"{"Verity":true,"UnknownLegacyPhoneSetting":true,"PhoneDeviceId":"old-android-123","HomeTools":["phone","notes","beam"]}"#;
    let s: AppSettings = serde_json::from_str(json).unwrap();
    assert!(!s.show_verity);
    assert_eq!(
        s.extra_fields.get("UnknownLegacyPhoneSetting"),
        Some(&serde_json::json!(true))
    );
    assert_eq!(
        s.extra_fields.get("PhoneDeviceId"),
        Some(&serde_json::json!("old-android-123"))
    );
    let layout = HomeLayout::read(&s);
    assert!(!layout.tool_order.contains(&"phone".to_string()));
    assert_eq!(layout.tool_order.len(), 12);
    assert_eq!(layout.tool_order[0], "notes");
    assert_eq!(layout.tool_order[10], "beam");
    assert_eq!(layout.tool_order[11], "settings");
}

#[test]
fn t2_04_04_corrupt_truncated_or_non_object_json_falls_back_to_defaults() {
    for bad in ["{broken", "[]", "null", "\"hello\"", "42"] {
        let dir = TempDir::new("t2_04_04");
        fs::write(dir.join("settings.json"), bad).unwrap();
        let loaded = AppSettings::load_in(dir.path());
        assert_eq!(loaded, AppSettings::default(), "bad={bad}");
    }
}

#[test]
fn t2_04_05_missing_settings_file_returns_defaults_without_creating_file() {
    let dir = TempDir::new_private("t2_04_05");
    let loaded = AppSettings::load_in(dir.path());
    assert_eq!(loaded, AppSettings::default());
    assert!(!dir.join("settings.json").exists());
}

#[test]
fn t2_04_06_null_scale_falls_back_to_one() {
    let s: AppSettings = serde_json::from_str(r#"{"Scale": null}"#).unwrap();
    assert!((s.collapsed_scale - 1.0).abs() < 1e-12);
    assert!((s.expanded_scale - 1.0).abs() < 1e-12);
}

#[test]
fn t2_04_07_saved_callback_fires_only_on_successful_write() {
    let calls = Arc::new(AtomicUsize::new(0));
    let cb_calls = Arc::clone(&calls);
    AppSettings::on_saved(move || {
        cb_calls.fetch_add(1, Ordering::SeqCst);
    });

    // 1. Valid write fires callback
    {
        let _ro = ReadOnlyGuard::new(false);
        let dir = TempDir::new("t2_04_07");
        let before_ok = calls.load(Ordering::SeqCst);
        AppSettings::default().save_in(dir.path());
        assert!(dir.join("settings.json").is_file());
        assert_eq!(calls.load(Ordering::SeqCst), before_ok + 1);
    }

    // 2. ReadOnly=true suppresses write and callback
    {
        let _ro = ReadOnlyGuard::enabled();
        let ro_dir = TempDir::new("t2_04_07_ro");
        let before_ro = calls.load(Ordering::SeqCst);
        AppSettings::default().save_in(ro_dir.path());
        assert!(!ro_dir.join("settings.json").exists());
        assert_eq!(calls.load(Ordering::SeqCst), before_ro);
    }

    // 3. I/O failure (e.g. target folder is an existing regular file / symlink) suppresses callback
    {
        let _ro = ReadOnlyGuard::new(false);
        let bad_root = TempDir::new("t2_04_07_io");
        let not_a_dir = bad_root.join("file_not_dir");
        fs::write(&not_a_dir, b"x").unwrap();
        let before_err = calls.load(Ordering::SeqCst);
        AppSettings::default().save_in(&not_a_dir);
        assert_eq!(calls.load(Ordering::SeqCst), before_err);
    }
}

#[test]
fn t2_04_08_forward_compat_partial_json_preserves_present_and_defaults_missing() {
    let s1: AppSettings =
        serde_json::from_str(r#"{"Animations":false,"TeamsMessages":true,"Scale":1.15}"#).unwrap();
    assert!(!s1.animations);
    assert!(s1.messages);
    assert!((s1.collapsed_scale - 1.15).abs() < 1e-12);
    assert!(s1.notes);
    assert!(s1.app_volume);
    assert!(s1.color_picker);
    assert!(s1.disk_warning);
    assert!(!s1.disk_warned);

    let s2: AppSettings = serde_json::from_str(r#"{"Weather":false}"#).unwrap();
    assert!(!s2.weather);
    assert!(s2.sky_colors);

    let s3: AppSettings = serde_json::from_str(r#"{"ClearPasswords":false}"#).unwrap();
    assert!(!s3.clear_passwords);
    assert!(s3.color_picker);

    let s4: AppSettings = serde_json::from_str(r#"{"CapsLock":false}"#).unwrap();
    assert!(!s4.caps_lock);
    assert!(s4.disk_warning);
    assert!(!s4.disk_warned);
}

// ============================================================================
// Feature #5 — Designs & JSON Theme Engine (T2-05-01 .. T2-05-09)
// ============================================================================

#[test]
fn t2_05_01_missing_or_whitespace_name_rejected() {
    for raw in [r##"{"fill":"#000"}"##, r#"{"name":"   "}"#, r#"{"name":123}"#] {
        let err = Designs::parse(raw).unwrap_err();
        assert!(err.contains("name"), "expected 'name' in error: {err}");
    }
}

#[test]
fn t2_05_02_low_ink_panel_contrast_rejected() {
    let err1 = Designs::parse(r##"{"name":"Low","ink":"#1E1E20","panel":"#1E1E20"}"##).unwrap_err();
    assert!(err1.contains("read"), "unexpected error: {err1}");

    // #A4A4A4 on #FFFFFF has contrast ~2.4927 < 2.5
    let c = Designs::contrast(0xFFA4_A4A4, 0xFFFF_FFFF);
    assert!(c > 2.4 && c < 2.5, "unexpected contrast {c}");
    let err2 = Designs::parse(r##"{"name":"Almost","ink":"#A4A4A4","panel":"#FFFFFF"}"##).unwrap_err();
    assert!(err2.contains("read"), "unexpected error: {err2}");
}

#[test]
fn t2_05_03_invalid_color_syntax_non_string_or_enum_rejected_with_key() {
    let cases = [
        (r#"{"name":"x","accent":"blue"}"#, "accent"),
        (r#"{"name":"x","accent":123}"#, "accent"),
        (r#"{"name":"x","font":"Comic Sans"}"#, "font"),
        (r#"{"name":"x","fillKind":"radial"}"#, "fillKind"),
        (r#"{"name":"x","layout":"grid"}"#, "layout"),
        (r#"{"name":"x","base":"nope"}"#, "base"),
        (r#"{"name":"x","toggle":42}"#, "toggle"),
        (r#"{"name":"x","fill":["bad"]}"#, "fill"),
    ];
    for (json, key) in cases {
        let err = Designs::parse(json).unwrap_err();
        assert!(err.contains(key), "expected key {key:?} in error {err:?} for {json}");
    }
}

#[test]
fn t2_05_04_non_object_root_or_malformed_json_rejected() {
    let err_arr = Designs::parse("[1, 2]").unwrap_err();
    assert!(err_arr.contains("object"), "unexpected: {err_arr}");

    let err_null = Designs::parse("null").unwrap_err();
    assert!(err_null.contains("object"), "unexpected: {err_null}");

    let err_trunc = Designs::parse(r#"{ "name": "#).unwrap_err();
    assert!(err_trunc.contains("JSON"), "unexpected: {err_trunc}");
}

#[test]
fn t2_05_05_json_nesting_depth_over_8_rejected() {
    // Depth 8 succeeds: root(1) -> x[2..=8]
    let ok_depth_8 = r#"{"name":"depth8","x":[[[[[[[1]]]]]]]}"#;
    assert!(Designs::parse(ok_depth_8).is_ok());

    // Depth 9+ rejected
    let too_deep = r#"{"name":"deep","x":[[[[[[[[[1]]]]]]]]]}"#;
    assert!(Designs::parse(too_deep).is_err());
}

#[test]
fn t2_05_06_oversized_design_file_rejected_on_import_and_skipped_on_load() {
    let dir = TempDir::new("t2_05_06");
    let designs_dir = dir.join("designs");
    fs::create_dir_all(&designs_dir).unwrap();

    let mut big = String::from(r#"{"name":"Big","description":""#);
    while big.len() < Designs::MAX_FILE_BYTES + 1 {
        big.push('x');
    }
    big.push_str(r#""}"#);
    assert!(big.len() > Designs::MAX_FILE_BYTES);

    let big_src = dir.join("big.json");
    fs::write(&big_src, &big).unwrap();
    let err = Designs::import_into(&big_src, &designs_dir).unwrap_err();
    assert!(err.contains("64 KB"), "unexpected error: {err}");

    // Oversized file inside designs_dir is skipped gracefully while valid ones load
    fs::write(designs_dir.join("oversized.json"), &big).unwrap();
    fs::write(designs_dir.join("valid.json"), r#"{"name":"Valid"}"#).unwrap();
    let loaded = Designs::load_imported_in(&designs_dir);
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].id, "custom-valid");
}

#[test]
fn t2_05_07_name_description_fill_capping_and_symbol_slug_fallback() {
    let long_name = "A".repeat(60);
    let long_desc = "B".repeat(120);
    let fills: Vec<String> = (0..12).map(|i| format!("\"#0000{i:02}\"")).collect();
    let json = format!(
        r#"{{"name":"{long_name}","description":"{long_desc}","fill":[{}]}}"#,
        fills.join(",")
    );
    let d = Designs::parse(&json).unwrap();
    assert_eq!(d.name.chars().count(), 40);
    assert_eq!(d.description.chars().count(), 80);
    assert_eq!(d.fill.len(), 8);

    let sym = Designs::parse(r#"{"name":"!!!"}"#).unwrap();
    assert_eq!(sym.id, "custom-design");
}

#[test]
fn t2_05_08_invalid_accent_or_unknown_design_id_falls_back_to_classic() {
    let dir = TempDir::new("t2_05_08");
    let settings = AppSettings {
        design: "gone".to_string(),
        accent_color: "nonsense".to_string(),
        ..Default::default()
    };
    let d = Designs::current_in(&settings, dir.path());
    assert_eq!(d.id, "classic");
    assert_eq!(d.accent, 0xFF0A_84FF);
    assert_eq!(d.toggle_color(), 0xFF30_D158);
}

#[test]
fn t2_05_09_accent_alpha_forced_opaque() {
    let d = Designs::parse(r##"{"name":"AlphaAccent","accent":"#40FF0000"}"##).unwrap();
    assert_eq!(d.accent, 0xFFFF_0000);
}

// ============================================================================
// Feature #6 — Motion & Audio/Cover Math (T2-06-01 .. T2-06-08)
// ============================================================================

#[test]
fn t2_06_01_spring_bounce_clamping() {
    let _guard = SpringGlobalGuard::new();

    Spring::set_bounce(-1.0);
    assert_eq!(Spring::bounce(), 0.0);
    assert_eq!(Spring::bouncy().damping(), 1.0);
    assert!((Spring::bouncy().ease(0.5) - Spring::smooth().ease(0.5)).abs() < 1e-12);

    Spring::set_bounce(3.0);
    assert_eq!(Spring::bounce(), Spring::MAX_BOUNCE);
    assert!((Spring::bouncy().damping() - 0.46).abs() < 1e-12);
}

#[test]
fn t2_06_02_spring_value_dt_non_positive_settled_and_clamped_params() {
    let mut s = SpringValue::new(0.0);
    let cfg = SpringConfig::new(1.0, false);
    s.retarget_with(100.0, 0.001, 0.01, cfg);
    assert!((s.response - 0.05).abs() < 1e-12);
    assert!((s.damping - cfg.min_damping()).abs() < 1e-12);

    // dt <= 0 is a no-op
    assert!(!s.step(0.0));
    assert_eq!(s.value, 0.0);
    assert_eq!(s.velocity, 0.0);
    assert!(!s.step(-0.1));
    assert_eq!(s.value, 0.0);

    // Damping > 1.5 clamps to 1.5
    let mut over = SpringValue::new(0.0);
    over.retarget_with(100.0, 0.36, 5.0, cfg);
    assert_eq!(over.damping, 1.5);

    // Already settled is a no-op
    let mut settled = SpringValue::new(50.0);
    assert!(settled.is_settled);
    assert!(settled.step(1.0 / 60.0));
    assert_eq!(settled.value, 50.0);
    assert_eq!(settled.velocity, 0.0);
}

#[test]
fn t2_06_03_spring_value_snap_and_within_tolerance_retarget() {
    let mut s = SpringValue::new(100.0);
    s.retarget_with(100.1, 0.36, 0.64, SpringConfig::default());
    assert!(s.is_settled);
    assert_eq!(s.value, 100.1);
    assert_eq!(s.velocity, 0.0);

    s.retarget_with(200.0, 0.36, 0.64, SpringConfig::default());
    s.step(1.0 / 60.0);
    assert!(!s.is_settled);

    s.snap(42.0);
    assert!(s.is_settled);
    assert_eq!(s.value, 42.0);
    assert_eq!(s.target, 42.0);
    assert_eq!(s.velocity, 0.0);
}

#[test]
fn t2_06_04_cover_math_shade_for_clamping() {
    assert!((CoverMath::shade_for(0.0) - 0.25).abs() < 1e-12);
    assert!((CoverMath::shade_for(0.01) - 0.25).abs() < 1e-12);
    assert!((CoverMath::shade_for(1.0) - 0.78).abs() < 1e-12);
    assert!((CoverMath::shade_for(2.0) - 0.8).abs() < 1e-12);
    assert!((CoverMath::shade_for(f64::INFINITY) - 0.8).abs() < 1e-12);
}

#[test]
fn t2_06_05_cover_math_accent_all_black_and_empty_no_nan() {
    let black = [0u8, 0, 0, 255].repeat(24 * 24);
    assert_eq!(CoverMath::accent(&black), (235, 235, 240));
    assert_eq!(CoverMath::accent(&[]), (235, 235, 240));
    assert_eq!(CoverMath::accent(&[10, 20, 30]), (235, 235, 240));
}

#[test]
fn t2_06_06_level_envelope_push_nan_inf_negative_over_one_and_noise_floor() {
    let env = LevelEnvelope::new();
    env.push(f32::NAN);
    assert_eq!(env.bar(3, 4), 0.0);
    env.push(f32::INFINITY);
    assert_eq!(env.bar(3, 4), 0.0);
    env.push(f32::NEG_INFINITY);
    assert_eq!(env.bar(3, 4), 0.0);
    env.push(-0.5);
    assert_eq!(env.bar(3, 4), 0.0);

    // > 1.0 clamped to 1.0 -> attack 0.7
    env.push(5.0);
    assert!((env.bar(3, 4) - 0.7).abs() < 1e-6);

    // Below noise floor 0.0005 maps to level=0 -> decays by (1 - 0.15)
    env.push(0.0004);
    assert!((env.bar(3, 4) - 0.7 * 0.85).abs() < 1e-6);
}

#[test]
fn t2_06_07_level_envelope_bar_out_of_range_and_zero_bars() {
    let env = LevelEnvelope::new();
    env.push(0.5);
    assert_eq!(env.bar(99, 4), env.bar(3, 4));
    assert_eq!(env.bar(0, 0), 0.0);
    assert_eq!(env.bar(5, 0), 0.0);
}

#[test]
fn t2_06_08_app_volume_list_filtering_empty_exe_and_six_row_cap() {
    let sess = |pid, exe: &str, name: &str, state, sys| AudioSessionInfo {
        process_id: pid,
        exe_path: exe.to_string(),
        name: name.to_string(),
        state,
        volume: 0.5,
        muted: false,
        is_system_sounds: sys,
    };

    let mut sessions = vec![
        sess(1, "", "System", AudioSessionInfo::ACTIVE, true),
        sess(2, r"C:\Zoom.exe", "Zoom", AudioSessionInfo::EXPIRED, false),
        sess(0, r"C:\Idle.exe", "Idle", AudioSessionInfo::ACTIVE, false),
        sess(99, r"C:\Holm.exe", "Holm", AudioSessionInfo::ACTIVE, false),
    ];
    let filtered = AppVolumeList::build(&sessions, 99);
    assert!(filtered.is_empty());

    // Empty exe_path uses "pid:<pid>" so distinct PIDs stay separate; capped at MAX_ROWS = 6
    sessions.clear();
    for i in 1..=10 {
        sessions.push(sess(i, "", &format!("App {i:02}"), AudioSessionInfo::ACTIVE, false));
    }
    let capped = AppVolumeList::build(&sessions, 999);
    assert_eq!(capped.len(), AppVolumeList::MAX_ROWS);
    assert_eq!(capped[0].key, "pid:1");
    assert_eq!(capped[5].key, "pid:6");
}

// ============================================================================
// Feature #7 — Core Utilities & Productivity Tools (T2-07-01 .. T2-07-16)
// ============================================================================

#[test]
fn t2_07_01_notch_placement_nan_inf_and_tiny_display() {
    assert_eq!(NotchPlacement::left(0, 1920, 560, Some(f64::NAN)), 680);
    assert_eq!(NotchPlacement::left(0, 1920, 560, Some(f64::INFINITY)), 680);
    assert_eq!(NotchPlacement::left(0, 1920, 560, Some(f64::NEG_INFINITY)), 680);
    assert_eq!(NotchPlacement::left(0, 400, 560, Some(0.9)), 0);
    let fitted = NotchPlacement::fit_scale(1.5, 700.0, 400.0) * 700.0;
    assert!((fitted - 398.0).abs() < 1e-8);
}

#[test]
fn t2_07_02_home_layout_unknown_duplicates_and_non_hideable_sections() {
    let s: AppSettings = serde_json::from_str(
        r#"{"HomeSections":["status","bogus","main","status","tools"],"HomeHidden":["main","shelf","live"]}"#,
    )
    .unwrap();
    let layout = HomeLayout::read(&s);
    assert_eq!(
        layout.sections,
        ["status", "main", "today", "live", "shelf", "tools"]
    );
    assert!(layout.hidden.is_empty());

    let usual = HomeLayout::usual();
    assert_eq!(usual.move_section("nothing", 0).sections, usual.sections);
    assert_eq!(
        usual.move_section("tools", 99).sections,
        ["main", "today", "live", "shelf", "status", "tools"]
    );
    assert_eq!(
        usual.move_section("status", -3).sections,
        ["status", "tools", "main", "today", "live", "shelf"]
    );
}

#[test]
fn t2_07_03_sky_first_name_rejects_digits_symbols_overlong_and_blank() {
    let over = "a".repeat(21);
    for bad in [
        Some("user123"),
        Some("@alice"),
        Some(over.as_str()),
        Some("   "),
        None,
    ] {
        assert_eq!(Sky::first_name(bad), None, "bad={bad:?}");
        assert_eq!(Sky::greeting(9, bad), "Good morning");
    }
}

#[test]
fn t2_07_04_calculator_rejects_invalid_over_300_and_domain_errors() {
    let over = "1".repeat(301);
    for bad in [
        None,
        Some(""),
        Some("   "),
        Some("1+"),
        Some("(1+2"),
        Some("1/0"),
        Some("2*/3"),
        Some("hello"),
        Some(r#"Process.Start("calc")"#),
        Some("sqrt(-1)"),
        Some("10^400"),
        Some(over.as_str()),
    ] {
        assert_eq!(Calculator::evaluate(bad), None, "bad={bad:?}");
    }
    assert_eq!(Calculator::format(-0.0), "0");
    assert_eq!(Calculator::format(1e-17), "0");
}

#[test]
fn t2_07_05_notepad_empty_preview_and_4000_utf16_clamp() {
    assert_eq!(Notepad::preview_default(None), "");
    assert_eq!(Notepad::preview_default(Some("\n  \r\n")), "");

    let over = "a".repeat(4001);
    assert_eq!(Notepad::clamp(&over).len(), 4000);

    // Surrogate pair boundary: 3999 ASCII + 1 emoji (2 UTF-16 units) -> drops emoji cleanly
    let mut boundary = "a".repeat(3999);
    boundary.push('😀');
    assert_eq!(Notepad::clamp(&boundary).len(), 3999);
}

#[test]
fn t2_07_06_reminder_parser_rejects_invalid_times_over_7d_non_ascii_and_dst_gap() {
    let now: Timestamp = "2026-10-27T13:05:00Z".parse().unwrap();
    let too_long = "a".repeat(201);
    for bad in [
        None,
        Some(""),
        Some("laundry"),
        Some("buy 3 apples"),
        Some("25:00 nope"),
        Some("today 09:00 dentist"),
        Some("13pm nope"),
        Some("0 min nothing"),
        Some("30 days holiday"),
        Some("200 h too far"),
        Some("99999999999999999 hours laundry"),
        Some("100 h 100 h too far in total"),
        Some("١٤:٣٠ dentist"),
        Some(too_long.as_str()),
    ] {
        assert_eq!(
            ReminderParser::try_parse(bad, now, &TimeZone::UTC),
            None,
            "bad={bad:?}"
        );
    }

    // DST spring-forward gap in Europe/Zurich (2026-03-29 02:00..03:00 skipped)
    let zurich = TimeZone::get("Europe/Zurich").expect("Europe/Zurich tzdb");
    let before_gap: Timestamp = "2026-03-29T00:30:00Z".parse().unwrap(); // 01:30 CET
    assert_eq!(
        ReminderParser::try_parse(Some("02:30 dentist"), before_gap, &zurich),
        None
    );
}

#[test]
fn t2_07_07_countdown_non_positive_length_and_negative_format() {
    let t0: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    assert_eq!(
        Countdown::new(SignedDuration::ZERO, t0),
        Err(CountdownError::NonPositiveLength)
    );
    assert_eq!(
        Countdown::new(SignedDuration::from_secs(-5), t0),
        Err(CountdownError::NonPositiveLength)
    );
    assert_eq!(Countdown::format(SignedDuration::from_secs(-3)), "0:00");
}

#[test]
fn t2_07_08_clipboard_worth_and_wipe_sequence_mismatch() {
    assert!(!ClipboardHistory::worth(None));
    assert!(!ClipboardHistory::worth(Some("")));
    assert!(!ClipboardHistory::worth(Some(" \r\n ")));
    assert!(!ClipboardHistory::worth(Some(
        &"x".repeat(ClipboardHistory::MAX_TEXT_LENGTH + 1)
    )));

    let mut wipe = ClipboardWipe::new();
    wipe.arm(41);
    assert!(wipe.armed());
    assert!(!wipe.take_due(42));
    assert!(!wipe.armed());
}

#[test]
fn t2_07_09_achievement_book_corrupt_json_recovery_and_unchanged_set_noop() {
    let dir = TempDir::new("t2_07_09");
    let path = dir.join("achievements.json");

    fs::write(&path, "{bad json").unwrap();
    let book1 = AchievementBook::new(Some(path.clone()));
    assert_eq!(book1.unlocked_count(), 0);

    fs::write(&path, "null").unwrap();
    let mut book2 = AchievementBook::new(Some(path));
    assert_eq!(book2.unlocked_count(), 0);

    let unlocked_calls = Arc::new(AtomicUsize::new(0));
    let uc = Arc::clone(&unlocked_calls);
    book2.on_unlocked(move |_| {
        uc.fetch_add(1, Ordering::SeqCst);
    });
    let changed_calls = Arc::new(AtomicUsize::new(0));
    let cc = Arc::clone(&changed_calls);
    book2.on_changed(move || {
        cc.fetch_add(1, Ordering::SeqCst);
    });

    {
        let _ro = ReadOnlyGuard::new(false);
        assert!(book2.set_at(AchievementBook::SONGS, 0, 1000).is_empty());
    }
    assert_eq!(unlocked_calls.load(Ordering::SeqCst), 0);
    assert_eq!(changed_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn t2_07_10_achievement_book_read_only_suppresses_disk_save() {
    let _ro = ReadOnlyGuard::enabled();
    let dir = TempDir::new("t2_07_10");
    let path = dir.join("achievements.json");

    let mut book = AchievementBook::new(Some(path.clone()));
    book.add(AchievementBook::SONGS, 1);
    assert_eq!(book.value(AchievementBook::SONGS), 1);
    assert!(!path.exists(), "achievements.json must not be written in ReadOnly mode");
}

#[test]
fn t2_07_11_shelf_ignores_whitespace_missing_and_case_duplicates() {
    let dir = TempDir::new("t2_07_11");
    let real_file = dir.join("Alpha.txt");
    fs::write(&real_file, b"hi").unwrap();
    let real_str = real_file.to_string_lossy().into_owned();
    let missing_str = dir.join("missing.txt").to_string_lossy().into_owned();

    let mut shelf = vec![real_str.clone()];
    let added = Shelf::add(
        &mut shelf,
        [
            " ".to_string(),
            String::new(),
            missing_str,
            real_str.to_uppercase(),
        ],
    );
    assert_eq!(added, 0);
    assert_eq!(shelf, vec![real_str]);
}

#[test]
fn t2_07_12_verity_future_pet_and_cramped_44px_seat() {
    let noon: jiff::civil::DateTime = "2026-11-19T12:00:00".parse().unwrap();
    let future_pet: jiff::civil::DateTime = "2026-11-19T12:00:05".parse().unwrap();
    assert_eq!(
        Verity::mood(noon, false, Some(future_pet), None),
        VerityMood::Awake
    );

    let mut roam = VerityRoam::with_seed(480.0, 30.0, 7, Some(16.0));
    roam.set_floor(44.0, &[(4.0, 44.0)]);
    let x = roam.x();
    for frame in 0..(30 * 60) {
        roam.set_floor(44.0, &[(4.0, 44.0)]);
        roam.notice(Some((frame % 90) as f64 * 0.5));
        roam.step(1.0 / 30.0, VerityMood::Awake);
        assert_eq!(roam.x(), x);
    }
}

#[test]
fn t2_07_13_verity_roam_huge_dt_and_out_of_bounds_throw_clamped() {
    let mut roam = VerityRoam::with_seed(480.0, 30.0, 1, Some(16.0));
    roam.grab();
    roam.hold_at(240.0, 10.0);
    roam.throw(5000.0, 5000.0);
    for _ in 0..200 {
        roam.step(10.0, VerityMood::Awake);
        assert!((15.0..=465.0).contains(&roam.x()), "x={}", roam.x());
        assert!((0.0..=16.0).contains(&roam.lift()), "lift={}", roam.lift());
    }
}

#[test]
fn t2_07_14_big_clock_unknown_or_null_style_and_color_fallback() {
    assert_eq!(BigClock::normalize_style(Some("unknown")), "light");
    assert_eq!(BigClock::normalize_style(Some(" bold ")), "light");
    assert_eq!(BigClock::normalize_style(None), "light");
    assert_eq!(BigClock::normalize_color(Some("purple")), "white");
    assert_eq!(BigClock::normalize_color(None), "white");
}

#[test]
fn t2_07_15_color_pick_non_arrow_keys_and_small_display_loupe_clamp() {
    assert_eq!(ColorPick::step(0x0D, false), (0, 0));
    assert_eq!(ColorPick::step(0x0D, true), (0, 0));
    assert_eq!(ColorPick::step(0x41, false), (0, 0));

    let tiny = Area::new(100, 50, 150, 80);
    assert_eq!(ColorPick::loupe_at(110, 60, 200, 200, tiny, 24), (100, 50));

    let display = Area::new(0, 0, 1920, 1080);
    let (lx, ly) = ColorPick::loupe_at_default(1915, 1075, 140, 160, display);
    assert!(lx >= 0 && lx + 140 <= 1920);
    assert!(ly >= 0 && ly + 160 <= 1080);
}

#[test]
fn t2_07_16_today_pick_boundary_at_12h_vs_12h_plus_1s() {
    let now: Timestamp = "2026-10-27T09:00:00Z".parse().unwrap();
    let exact_12h = now + SignedDuration::from_hours(12);
    let past_12h = exact_12h + SignedDuration::from_secs(1);

    assert_eq!(Today::pick(Some(exact_12h), now, 0), IdleStatus::Reminder);
    assert_eq!(Today::pick(Some(past_12h), now, 0), IdleStatus::None);
    assert_eq!(Today::pick(Some(past_12h), now, 2), IdleStatus::Shelf);
}

// ============================================================================
// Feature #8 — System & Online Monitors (T2-08-01 .. T2-08-16)
// ============================================================================

#[test]
fn t2_08_01_disk_space_unknown_total_and_threshold_boundaries() {
    assert!(!DiskSpace::is_low(0, 0));
    assert!(!DiskSpace::is_roomy(0, 0));
    assert!(!DiskSpace::is_low(100 * DiskSpace::GB, 1000 * DiskSpace::GB));
    assert!(!DiskSpace::is_low(10 * DiskSpace::GB, 64 * DiskSpace::GB));
    assert!(DiskSpace::is_low(9 * DiskSpace::GB, 64 * DiskSpace::GB));
}

#[test]
fn t2_08_02_vpn_names_ignores_virtual_disconnected_and_non_tailnet() {
    let ignored = [
        NetAdapter::new(
            "vEthernet (WSL)",
            "Hyper-V Virtual Ethernet Adapter",
            NetworkInterfaceType::Ethernet,
            true,
        ),
        NetAdapter::new(
            "vEthernet (DockerNAT)",
            "Hyper-V Virtual Ethernet Adapter",
            NetworkInterfaceType::Ethernet,
            true,
        ),
        NetAdapter::new("VirtualBox Host-Only", "", NetworkInterfaceType::Ethernet, true),
        NetAdapter::new(
            "Teredo Tunneling Pseudo-Interface",
            "",
            NetworkInterfaceType::Tunnel,
            true,
        ),
        NetAdapter::new(
            "Bluetooth Network Connection",
            "",
            NetworkInterfaceType::Ethernet,
            true,
        ),
        NetAdapter::new(
            "OpenVPN",
            "TAP-Windows Adapter V9",
            NetworkInterfaceType::Ethernet,
            false,
        ),
        NetAdapter::new(
            "Tailscale",
            "Tailscale Tunnel",
            NetworkInterfaceType::Other(53),
            true,
        )
        .with_addresses(vec![
            "fe80::1".parse().unwrap(),
            "169.254.12.3".parse().unwrap(),
        ]),
    ];
    for a in ignored {
        assert_eq!(VpnNames::find(&[a]), None);
    }

    let utun_v6 = NetAdapter::new("utun0", "", NetworkInterfaceType::Unknown, true)
        .with_addresses(vec!["fe80::1".parse().unwrap()]);
    assert_eq!(VpnNames::unix_tunnel(&[utun_v6]), None);
}

#[test]
fn t2_08_03_outage_short_drop_hush_and_captive_portal() {
    let t0: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    let mut o = Outage::new();

    o.lost(t0);
    assert!(!o.still_lost(t0 + SignedDuration::from_secs(1)));
    assert_eq!(o.back(t0 + SignedDuration::from_secs(1)), None);

    o.hush(t0 + SignedDuration::from_secs(30));
    o.lost(t0 + SignedDuration::from_secs(5));
    assert!(!o.still_lost(t0 + SignedDuration::from_secs(35)));
    assert_eq!(o.back(t0 + SignedDuration::from_secs(40)), None);

    assert!(!Outage::has_internet(0x20));
    assert!(!Outage::has_internet(0));
}

#[test]
fn t2_08_04_call_pause_user_override_player_switch_late_playing_and_reset() {
    let mut cp = CallPause::new();
    assert_eq!(cp.update(Some("Discord"), true, "Spotify"), (true, false));
    assert!(cp.holding());
    // Late playing=true before paused report still holds
    assert_eq!(cp.update(Some("Discord"), true, "Spotify"), (false, false));
    assert!(cp.holding());
    // Sees paused
    assert_eq!(cp.update(Some("Discord"), false, "Spotify"), (false, false));
    assert!(cp.holding());
    // User resumes manually mid-call -> drops hold
    assert_eq!(cp.update(Some("Discord"), true, "Spotify"), (false, false));
    assert!(!cp.holding());
    assert_eq!(cp.update(None, false, "Spotify"), (false, false));

    // Player switch releases hold
    assert_eq!(cp.update(Some("Discord"), true, "Spotify"), (true, false));
    assert_eq!(cp.update(Some("Discord"), true, "Chrome"), (false, false));
    assert!(!cp.holding());
    assert_eq!(cp.update(None, false, "Chrome"), (false, false));

    // Reset clears everything
    assert_eq!(cp.update(Some("Zoom"), true, "Spotify"), (true, false));
    cp.reset();
    assert!(!cp.holding());
}

#[test]
fn t2_08_05_caps_key_ignores_other_keys_and_non_caps_releases() {
    let mut caps = CapsKey::new();
    assert!(!caps.pressed(0x41, true, false));
    assert!(!caps.pressed(0x10, true, false));
    assert!(!caps.pressed(0x90, true, false));

    assert!(caps.pressed(CapsKey::VIRTUAL_KEY, true, false));
    // Releasing 'A' must not clear held Caps state
    assert!(!caps.pressed(0x41, false, true));
    assert!(!caps.pressed(CapsKey::VIRTUAL_KEY, true, false));
}

#[test]
fn t2_08_06_folder_pack_cancellation_and_external_forget_protection() {
    let root = TempDir::new("t2_08_06");
    let temp = root.join("temp");
    let src = root.join("Big");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.bin"), vec![1u8; 4096]).unwrap();

    let cancel = AtomicBool::new(true);
    let err = FolderPack::pack(&src, &temp, None, Some(&cancel)).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Interrupted);
    assert!(!temp.join("Big.zip").exists());

    let outside = root.join("keep.zip");
    fs::write(&outside, b"important").unwrap();
    let traversal = temp.join("..").join("keep.zip");
    FolderPack::forget(&[outside.clone(), traversal], &temp);
    assert!(outside.is_file(), "forget must never delete files outside temp_folder");
}

#[test]
fn t2_08_07_quiet_hours_invalid_equal_substring_and_regex_char_vips() {
    for bad in [None, Some(""), Some("24:00"), Some("22"), Some("abc"), Some("12:60")] {
        assert_eq!(QuietHours::parse(bad), None, "bad={bad:?}");
    }
    assert!(!QuietHours::is_quiet((8, 0), (8, 0), (8, 0)));

    let vips = vec![
        "who:Lena".to_string(),
        "who:Team (Berlin)".to_string(),
        "who: ".to_string(),
        "app:".to_string(),
    ];
    assert!(!QuietHours::is_vip("whatsapp", "Magdalena", &vips));
    assert!(QuietHours::is_vip("slack", "Team (Berlin)", &vips));
    assert!(!QuietHours::is_vip(
        "teams",
        "Lena",
        &["who: ".to_string(), "app:".to_string(), "Lena".to_string()]
    ));
    assert!(!QuietHours::is_vip("discord", " ", &vips));
}

#[test]
fn t2_08_08_weather_missing_results_missing_minutely_and_minus_zero_degrees() {
    assert!(Weather::parse_place(r#"{"generationtime_ms":0.1}"#).is_none());

    let now: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    let no_min = r#"{"current":{"temperature_2m":-0.4,"weather_code":0,"is_day":1}}"#;
    let w = Weather::parse_forecast(no_min, now).unwrap();
    assert_eq!(w.rain_in_minutes, None);
    assert_eq!(w.rain_note(), None);
    assert_eq!(w.degrees(), "0°");
    assert_eq!(Weather::degrees(-0.4), "0°");
}

#[tokio::test]
async fn t2_08_09_speed_test_malformed_headers_zero_math_and_dropped_transfers() {
    for bad in [None, Some("abc"), Some("abc-"), Some("abc-12"), Some("abc-toolong")] {
        assert_eq!(SpeedTest::server_of(bad), None);
    }
    assert_eq!(SpeedTest::mbps(0, Duration::from_secs(1)), 0.0);
    assert_eq!(SpeedTest::mbps(100, Duration::ZERO), 0.0);
    assert_eq!(SpeedTest::mbps(-50, Duration::from_secs(1)), 0.0);

    // Loopback server: passes pings, drops download streams -> returns Err
    let server_drop_down = LoopbackHttpServer::start_with_handler(|req: &RecordedRequest| {
        if req.raw_target.starts_with("/__down?bytes=0") {
            ScriptedResponse::ok(Vec::<u8>::new())
                .with_header("cf-meta-ip", "203.0.113.7")
                .with_header("cf-ray", "abc-GVA")
        } else {
            ScriptedResponse::abrupt_drop()
        }
    })
    .await;

    let res = SpeedTest::run_with_config_async(
        &server_drop_down.base_url(),
        Duration::from_millis(300),
        1_000_000,
        64 * 1024,
        64 * 1024,
        None,
    )
    .await;
    match res {
        Err(SpeedTestError::Http(err)) => {
            assert!(
                !err.to_string().is_empty(),
                "SpeedTestError::Http must have a non-empty message"
            );
        }
        Err(SpeedTestError::Message(msg)) => {
            assert!(
                !msg.trim().is_empty(),
                "SpeedTestError::Message must be non-empty"
            );
        }
        Ok(progress) => panic!("dropped download must fail SpeedTest, got {progress:?}"),
    }
}

#[test]
fn t2_08_10_network_info_empty_zero_mac_and_none_rows() {
    assert_eq!(NetworkInfo::format_mac(&[]), None);
    assert_eq!(NetworkInfo::format_mac(&[0, 0, 0, 0, 0, 0]), None);
    assert!(NetworkInfo::rows(None, None).is_empty());
}

#[test]
fn t2_08_11_ai_usage_missing_dirs_large_log_tailing_and_corrupt_lines() {
    let now: Timestamp = "2026-11-15T12:00:00Z".parse().unwrap();
    let missing = TempDir::new("t2_08_11_missing").join("does_not_exist");
    assert!(AiUsage::read_claude_code(&missing, now).is_none());
    assert!(AiUsage::read_codex(&missing, now).is_none());

    // Large Claude log (> first_read) with corrupt JSONL lines: tails safely & skips bad lines
    let dir = TempDir::new("t2_08_11_tail");
    let proj = dir.join("projects").join("demo");
    fs::create_dir_all(&proj).unwrap();
    let log_path = proj.join("session.jsonl");

    let mut content = String::new();
    let pad_line = format!(
        "{{\"type\":\"user\",\"cwd\":\"/work/old\",\"padding\":\"{}\"}}\n",
        "x".repeat(200)
    );
    while content.len() < 16 * 1024 {
        content.push_str(&pad_line);
    }
    content.push_str("not json\n");
    content.push_str(
        r#"{"type":"assistant","cwd":"/work/myproj","timestamp":"2026-11-15T11:30:00Z","message":{"id":"msg_tail","stop_reason":"end_turn","usage":{"input_tokens":1200,"cache_creation_input_tokens":0,"output_tokens":300}}}
"#,
    );
    fs::write(&log_path, content).unwrap();

    let mut reader = AiUsageReader::new(AiTool::ClaudeCode, dir.path());
    reader.first_read = 2048;
    let snap = reader.read(now).expect("snapshot");
    assert_eq!(snap.tokens_in_window, 1500);

    // Codex large log (> first_read): preserves cwd from first 64 KiB + tail limits
    let codex_dir = TempDir::new("t2_08_11_codex");
    let sessions = codex_dir.join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    let rollout = sessions.join("rollout-1.jsonl");
    let mut c_log = String::from(
        r#"{"type":"session_meta","payload":{"cwd":"/repo/codex-app"}}
"#,
    );
    while c_log.len() < 16 * 1024 {
        c_log.push_str("not json either\n");
    }
    c_log.push_str(
        r#"{"timestamp":"2026-11-15T11:55:00Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":500}},"rate_limits":{"primary":{"used_percent":33.0,"window_minutes":300,"resets_at":"2026-11-15T16:00:00Z"}}}}
"#,
    );
    fs::write(&rollout, c_log).unwrap();

    let mut codex_reader = AiUsageReader::new(AiTool::Codex, codex_dir.path());
    codex_reader.first_read = 2048;
    let codex_snap = codex_reader.read(now).expect("codex snapshot");
    assert_eq!(codex_snap.percent, Some(33.0));
    assert_eq!(codex_snap.active[0].project, "codex-app");
}

#[tokio::test]
async fn t2_08_12_claude_limits_expired_token_and_429_exponential_backoff() {
    let dir = TempDir::new("t2_08_12");
    let now: Timestamp = "2026-11-15T12:00:00Z".parse().unwrap();

    // 1. Expired token -> zero HTTP requests
    let expired_ms = (now + SignedDuration::from_secs(30)).as_millisecond();
    fs::write(
        dir.join(".credentials.json"),
        format!(r#"{{"claudeAiOauth":{{"accessToken":"tok-exp","expiresAt":{expired_ms}}}}}"#),
    )
    .unwrap();
    let server_exp = LoopbackHttpServer::start_scripted(vec![]).await;
    let mut cl_exp = ClaudeLimits::new(dir.path()).with_endpoint(server_exp.url("/api/oauth/usage"));
    cl_exp.refresh_async(now).await;
    assert_eq!(server_exp.request_count(), 0);
    assert!(cl_exp.problem.is_some());

    // 2. Valid token: 200 -> 429 (60s) -> 429 (120s) -> 429 (240s) -> 429 (480s = 8m) -> 429 (900s cap = 15m) -> 429 (Retry-After=600) -> 200
    let valid_ms = (now + SignedDuration::from_hours(5)).as_millisecond();
    fs::write(
        dir.join(".credentials.json"),
        format!(r#"{{"claudeAiOauth":{{"accessToken":"tok-ok","expiresAt":{valid_ms}}}}}"#),
    )
    .unwrap();

    let ok_json = r#"{"five_hour":{"utilization":12.0,"resets_at":"2026-11-15T17:00:00Z"}}"#;
    let server = LoopbackHttpServer::start_scripted(vec![
        ScriptedResponse::json(200, ok_json),
        ScriptedResponse::status(429),
        ScriptedResponse::status(429),
        ScriptedResponse::status(429),
        ScriptedResponse::status(429),
        ScriptedResponse::status(429),
        ScriptedResponse::status(429).with_header("Retry-After", "600"),
        ScriptedResponse::json(200, ok_json),
    ])
    .await;

    let mut cl = ClaudeLimits::new(dir.path()).with_endpoint(server.url("/api/oauth/usage"));
    // Initial 200 populates limits
    cl.refresh_async(now).await;
    assert_eq!(server.request_count(), 1);
    assert_eq!(cl.limits.len(), 1);
    let prior_limits = cl.limits.clone();

    // 429 #1 (backoff 60s) at +5m -> preserves prior limits
    let t1 = now + SignedDuration::from_mins(5);
    cl.refresh_async(t1).await;
    assert_eq!(server.request_count(), 2);
    assert_eq!(cl.limits, prior_limits);

    // 429 #2 (backoff 120s) at +10m
    let t2 = t1 + SignedDuration::from_mins(5);
    cl.refresh_async(t2).await;
    assert_eq!(server.request_count(), 3);

    // 429 #3 (backoff 240s) at +15m
    let t3 = t2 + SignedDuration::from_mins(5);
    cl.refresh_async(t3).await;
    assert_eq!(server.request_count(), 4);

    // 429 #4 (backoff 480s = 8m) at +20m
    let t4 = t3 + SignedDuration::from_mins(5);
    cl.refresh_async(t4).await;
    assert_eq!(server.request_count(), 5);

    // At +6m after t4 (> 5m FLOOR, < 8m backoff): suppressed!
    cl.refresh_async(t4 + SignedDuration::from_mins(6)).await;
    assert_eq!(server.request_count(), 5);

    // At +8m after t4 -> 429 #5 (backoff capped at 15m = 900s)
    let t5 = t4 + SignedDuration::from_mins(8);
    cl.refresh_async(t5).await;
    assert_eq!(server.request_count(), 6);

    // At +14m after t5 (> 5m FLOOR, < 15m MAX_BACKOFF): suppressed!
    cl.refresh_async(t5 + SignedDuration::from_mins(14)).await;
    assert_eq!(server.request_count(), 6);

    // At +15m after t5 -> 429 #6 with Retry-After: 600 (10m) — note MAX_BACKOFF is 15m, wait_until takes max(15m, 10m)=15m;
    // verify Retry-After overrides smaller backoff on a fresh client:
    let t6 = t5 + SignedDuration::from_mins(15);
    cl.refresh_async(t6).await;
    assert_eq!(server.request_count(), 7);
    cl.refresh_async(t6 + SignedDuration::from_mins(15)).await;
    assert_eq!(server.request_count(), 8);
    assert!(cl.problem.is_none());

    // Verify Retry-After > 60s overrides 1st-attempt 60s backoff
    let ra_server = LoopbackHttpServer::start_scripted(vec![
        ScriptedResponse::status(429).with_header("Retry-After", "420"),
        ScriptedResponse::json(200, ok_json),
    ])
    .await;
    let mut cl_ra = ClaudeLimits::new(dir.path()).with_endpoint(ra_server.url("/api/oauth/usage"));
    cl_ra.refresh_async(now).await;
    assert_eq!(ra_server.request_count(), 1);
    // +6m (> 5m floor, < 7m Retry-After): suppressed!
    cl_ra.refresh_async(now + SignedDuration::from_mins(6)).await;
    assert_eq!(ra_server.request_count(), 1);
    // +7m: allowed!
    cl_ra.refresh_async(now + SignedDuration::from_mins(7)).await;
    assert_eq!(ra_server.request_count(), 2);

    // 401 unchanged cred, 500, and offline
    let err_server = LoopbackHttpServer::start_scripted(vec![
        ScriptedResponse::status(401),
        ScriptedResponse::status(500),
    ])
    .await;
    let mut cl_err = ClaudeLimits::new(dir.path()).with_endpoint(err_server.url("/api/oauth/usage"));
    cl_err.refresh_async(now).await;
    assert_eq!(err_server.request_count(), 1);
    assert!(cl_err.problem.as_deref().unwrap().contains("no longer valid"));

    cl_err.refresh_async(now + SignedDuration::from_mins(5)).await;
    assert_eq!(cl_err.problem.as_deref(), Some("Claude answered 500"));

    drop(err_server);
    let closed_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let closed_port = closed_listener.local_addr().unwrap().port();
    drop(closed_listener);
    let mut cl_off =
        ClaudeLimits::new(dir.path()).with_endpoint(format!("http://127.0.0.1:{closed_port}/api/oauth/usage"));
    cl_off.refresh_async(now).await;
    assert_eq!(cl_off.problem.as_deref(), Some("Offline"));
}

#[tokio::test]
async fn t2_08_13_focumon_link_rejects_bad_origin_host_header_method_path_and_size() {
    let vectors = load_golden_core();
    let rejected = vectors["focumon_link"]["rejected_cases"]
        .as_array()
        .expect("rejected_cases");

    let link = FocumonLink::try_start(0).expect("start FocumonLink");
    let port = link.port();
    let updated_hits = Arc::new(AtomicUsize::new(0));
    let uh = Arc::clone(&updated_hits);
    link.on_updated(move |_| {
        uh.fetch_add(1, Ordering::SeqCst);
    });

    for case in rejected {
        let name = case["name"].as_str().unwrap();
        let method = case["method"].as_str().unwrap();
        let target = case["target"].as_str().unwrap();
        let host = case["host"]
            .as_str()
            .unwrap()
            .replace("47631", &port.to_string());
        let expected_status = case["expected_http_status"].as_u64().unwrap();

        let mut raw = format!("{method} {target} HTTP/1.1\r\nHost: {host}\r\n");
        if let Some(origin) = case["origin"].as_str() {
            raw.push_str(&format!("Origin: {origin}\r\n"));
        }
        if let Some(mark) = case["x_holm_focumon"].as_str() {
            raw.push_str(&format!("X-Holm-Focumon: {mark}\r\n"));
        }
        if let Some(cl) = case["content_length"].as_i64() {
            raw.push_str(&format!("Content-Length: {cl}\r\n\r\n"));
        } else {
            let body = case["body"].as_str().unwrap_or("");
            raw.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
        }

        let resp_bytes = send_raw_http(port, raw.as_bytes()).await;
        let resp_line = String::from_utf8_lossy(&resp_bytes)
            .split("\r\n")
            .next()
            .unwrap_or("")
            .to_string();
        assert!(
            resp_line.starts_with(&format!("HTTP/1.1 {expected_status} ")),
            "case {name}: expected {expected_status}, got {resp_line:?}"
        );
    }

    // Additional judge/request boundary checks: OPTIONS, wrong port, Content-Length: -1
    let r_opt = FocumonRequest::parse(&format!(
        "OPTIONS /focumon HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: chrome-extension://abc\r\nX-Holm-Focumon: 1\r\nContent-Length: 0"
    ));
    assert_eq!(FocumonLink::judge(&r_opt, port), Verdict::WrongMethod);

    let r_port = FocumonRequest::parse(
        "POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:1234\r\nOrigin: chrome-extension://abc\r\nX-Holm-Focumon: 1\r\nContent-Length: 2",
    );
    assert_eq!(FocumonLink::judge(&r_port, port), Verdict::Forbidden);

    let r_neg = FocumonRequest::parse(&format!(
        "POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: chrome-extension://abc\r\nX-Holm-Focumon: 1\r\nContent-Length: -1"
    ));
    assert_eq!(FocumonLink::judge(&r_neg, port), Verdict::Malformed);

    assert_eq!(updated_hits.load(Ordering::SeqCst), 0);
    link.stop();
}

#[test]
fn t2_08_14_focumon_try_parse_safe_image_and_busy_port() {
    let now: Timestamp = "2026-10-29T16:00:00Z".parse().unwrap();

    for bad in [
        "",
        "not json",
        "[]",
        r#"{"v":2,"phase":"focus","down":true,"seconds":10}"#,
        r#"{"v":1,"phase":"sleeping"}"#,
        r#"{"v":1,"phase":"focus","down":true}"#,
        r#"{"v":1,"phase":"focus","down":true,"seconds":-5}"#,
        r#"{"v":1,"phase":"focus","down":true,"seconds":86401}"#,
        r#"{"v":1,"phase":"idle","x":[[[[]]]]}"#,
        r#"{"v":1,"phase":"idle","x":[[[[1]]]]}"#,
    ] {
        let (st, gone) = Focumon::try_parse(bad, now);
        assert!(st.is_none() && !gone, "expected None, false for {bad}");
    }

    // Golden safe_image_cases
    let vectors = load_golden_core();
    for case in vectors["focumon_link"]["safe_image_cases"].as_array().unwrap() {
        let url = case["url"].as_str().unwrap();
        let allowed = case["allowed"].as_bool().unwrap();
        assert_eq!(Focumon::safe_image(Some(url)).is_some(), allowed, "url={url}");
    }

    // Bad image dropped while valid status fields preserved
    let (st, gone) = Focumon::try_parse(
        r#"{"v":1,"phase":"focus","down":true,"seconds":120,"monster":"Embrix","image":"https://evilfocumon.com/assets/focumon/mini/1.png"}"#,
        now,
    );
    assert!(!gone);
    let st = st.unwrap();
    assert_eq!(st.phase, FocumonPhase::Focus);
    assert_eq!(st.monster, "Embrix");
    assert_eq!(st.image_url, None);

    // Busy port returns None cleanly
    let link = FocumonLink::try_start(0).unwrap();
    assert!(FocumonLink::try_start(link.port()).is_none());
    link.stop();
}

#[test]
fn t2_08_15_browsers_and_calls_reject_non_matching_apps() {
    for name in ["", "explorer", "Spotify", "chromedriver"] {
        assert!(!Browsers::is(name));
    }
    for app in ["obs64", "Resolve", "Microsoft.WindowsSoundRecorder"] {
        assert!(!Calls::is_call_app(app));
    }
    let t0: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    let uses = [
        SensorUse::new(Sensor::Microphone, "OBS", "obs64", t0),
        SensorUse::new(Sensor::Camera, "Teams", "ms-teams", t0),
    ];
    assert!(Calls::current(&uses).is_none());
}

#[test]
fn t2_08_16_network_info_filters_loopback_link_local_and_site_local_dns() {
    let unicast = NetworkInfo::filter_unicast_addresses([
        "fe80::1".parse().unwrap(),
        "127.0.0.1".parse().unwrap(),
        "192.168.1.10".parse().unwrap(),
    ]);
    assert_eq!(unicast, vec!["192.168.1.10".parse::<IpAddr>().unwrap()]);

    let gateways = NetworkInfo::filter_gateways([
        "0.0.0.0".parse().unwrap(),
        "::".parse().unwrap(),
        "192.168.1.1".parse().unwrap(),
    ]);
    assert_eq!(gateways, vec!["192.168.1.1".parse::<IpAddr>().unwrap()]);

    let dns = NetworkInfo::filter_dns([
        "fec0:0:0:ffff::1".parse().unwrap(),
        "fec0:0:0:ffff::2".parse().unwrap(),
        "1.1.1.1".parse().unwrap(),
    ]);
    assert_eq!(dns, vec!["1.1.1.1".parse::<IpAddr>().unwrap()]);
}

// ============================================================================
// Feature #9 — Notifications & Updates Core (T2-09-01 .. T2-09-09)
// ============================================================================

#[test]
fn t2_09_01_download_watcher_cancellation_leftovers_and_non_temp_files() {
    let dir = TempDir::new("t2_09_01");
    let leftover = dir.join("old.zip.crdownload");
    fs::write(&leftover, b"leftover").unwrap();

    let watcher = DownloadWatcher::with_tick(dir.path(), Duration::from_millis(50));
    let events: Arc<std::sync::Mutex<Vec<DownloadEvent>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let ev_c = Arc::clone(&events);
    watcher.on_event(move |ev| {
        ev_c.lock().unwrap().push(ev);
    });
    watcher.start();

    // Pre-existing leftover ignored even if created/modified
    assert!(watcher.on_created(&leftover, Timestamp::now()).is_empty());

    // Non-temp files ignored
    let txt1 = dir.join("notes.txt");
    let txt2 = dir.join("notes2.txt");
    assert!(watcher.on_created(&txt1, Timestamp::now()).is_empty());
    assert!(watcher.on_renamed(&txt1, &txt2, Timestamp::now()).is_empty());

    // Cancellation: big.iso.crdownload created then deleted without final file
    let t0: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    let iso = dir.join("big.iso.crdownload");
    fs::write(&iso, b"part").unwrap();
    let started = watcher.on_created(&iso, t0);
    assert!(matches!(started.as_slice(), [DownloadEvent::Started(d)] if d.name == "big.iso"));

    fs::remove_file(&iso).unwrap();
    watcher.on_deleted(&iso, t0 + SignedDuration::from_secs(1));
    let cancelled = watcher.tick_at(t0 + SignedDuration::from_secs(3));
    assert!(matches!(cancelled.as_slice(), [DownloadEvent::Cancelled(d)] if d.name == "big.iso"));
    assert!(watcher.active().is_empty());

    watcher.stop();
}

#[test]
fn t2_09_02_messengers_excludes_teams_and_long_browser_lines() {
    for app_id in [
        "MSTeams_8wekyb3d8bbwe!MSTeams",
        "MicrosoftTeams_8wekyb3d8bbwe!MicrosoftTeams",
        "com.squirrel.Teams.Teams",
    ] {
        assert!(Messengers::for_app(Some(app_id), None).is_none());
    }
    assert!(Messengers::for_app(Some(""), Some("Microsoft Teams")).is_none());
    assert!(Messengers::for_process(Some("ms-teams")).is_none());

    let now = Timestamp::now();
    assert!(
        Messengers::parse(
            Some("Chrome"),
            None,
            [Some("Jonas"), Some("Hi"), Some("teams.microsoft.com")],
            1,
            now,
        )
        .is_none()
    );
    assert!(
        Messengers::parse(
            Some("MSEdge"),
            None,
            [
                Some("News"),
                Some("Read the whole story about the outage on discord.com and what the company said about it"),
            ],
            2,
            now,
        )
        .is_none()
    );
}

#[test]
fn t2_09_03_notification_badges_missing_db_non_numeric_and_short_shm() {
    let missing = TempDir::new("t2_09_03_missing").join("nope");
    assert_eq!(NotificationBadges::stamp(Some(&missing)), None);

    let dir = TempDir::new("t2_09_03_short");
    fs::write(dir.join("wpndatabase.db"), b"db").unwrap();
    fs::write(dir.join("wpndatabase.db-shm"), [0x01u8, 0x02]).unwrap();
    let stamp = NotificationBadges::stamp(Some(dir.path())).unwrap();
    assert!(stamp.ends_with("|0102"));

    let whatsapp = Messengers::get("whatsapp").unwrap();
    let badges = [("whatsapp", "activity")];
    assert_eq!(NotificationBadges::count_for(badges, whatsapp), None);
    let _ = BadgeCounter::new();
}

#[tokio::test]
async fn t2_09_04_update_service_check_skips_and_rate_limits() {
    let cur = VersionTuple::new(2, 4, 2, 0);

    let server = LoopbackHttpServer::start_scripted(vec![
        ScriptedResponse::json(200, r#"{"tag_name":"v2.5.0","draft":true,"prerelease":false}"#),
        ScriptedResponse::json(200, r#"{"tag_name":"v2.5.0","draft":false,"prerelease":true}"#),
        ScriptedResponse::json(200, r#"{"tag_name":"v2.4.2","draft":false,"prerelease":false}"#),
        ScriptedResponse::json(200, r#"{"tag_name":"v2.4.0","draft":false,"prerelease":false}"#),
        ScriptedResponse::status(404),
        ScriptedResponse::status(403),
        ScriptedResponse::status(429),
        ScriptedResponse::ok(vec![b' '; UpdateService::MAX_METADATA_BYTES + 1]),
    ])
    .await;

    let svc = UpdateService::with_endpoints(server.base_url(), server.url("/latest"));
    for _ in 0..5 {
        assert_eq!(svc.check_async(&cur).await.unwrap(), None);
    }
    assert!(matches!(svc.check_async(&cur).await, Err(UpdateError::Http(_))));
    assert!(matches!(svc.check_async(&cur).await, Err(UpdateError::Http(_))));
    assert!(matches!(
        svc.check_async(&cur).await,
        Err(UpdateError::InvalidData(_))
    ));
}

#[test]
fn t2_09_05_update_service_rejects_tampered_url_bad_digest_oversize_and_non_object() {
    let svc = UpdateService::new();
    let cur = VersionTuple::new(2, 4, 2, 0);
    let valid = br#"{
      "tag_name": "v2.5.0",
      "draft": false,
      "prerelease": false,
      "assets": [{
        "name": "Holm-2.5.0-win-x64.zip",
        "state": "uploaded",
        "size": 12582912,
        "digest": "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "browser_download_url": "https://github.com/ademerci/Holm/releases/download/v2.5.0/Holm-2.5.0-win-x64.zip"
      }]
    }"#;
    let base_str = String::from_utf8(valid.to_vec()).unwrap();

    let tampered = base_str.replace(
        "https://github.com/ademerci/Holm/releases/download/v2.5.0/Holm-2.5.0-win-x64.zip",
        "https://evil.example/Holm.zip",
    );
    let no_digest = base_str.replace(
        "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "md5:1234",
    );
    let oversized = base_str.replace("12582912", "268435457");
    let bad_state = base_str.replace(r#""uploaded""#, r#""starter""#);

    for bad in [tampered, no_digest, oversized, bad_state] {
        assert!(matches!(
            svc.parse_release_json(bad.as_bytes(), &cur),
            Err(UpdateError::InvalidData(_))
        ));
    }

    for non_obj in ["[]", "123", "\"release\"", "null", "true"] {
        assert!(matches!(
            svc.parse_release_json(non_obj.as_bytes(), &cur),
            Err(UpdateError::InvalidData(_))
        ));
    }
}

#[tokio::test]
async fn t2_09_06_update_service_download_and_zip_security_rejections() {
    let ver = VersionTuple::new(99, 0, 0, 0);
    let pe = PeFixtureBuilder::for_holm(ver).build();
    let valid_zip = ZipFixtureBuilder::valid_holm_zip(&pe);
    let valid_sha: String = Sha256::digest(&valid_zip)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();

    // 1. Archive structural rejections
    let bad_archives = [
        ZipFixtureBuilder::zip_slip(&pe),
        ZipFixtureBuilder::symlink_zip("Holm.exe", "/etc/passwd"),
        ZipFixtureBuilder::new()
            .add_file("Holm.exe", pe.clone())
            .add_file("evil.dll", b"dll".to_vec())
            .build(),
        ZipFixtureBuilder::new()
            .add_file("Holm.exe", pe.clone())
            .add_duplicate_entry("Holm.exe", pe.clone())
            .build(),
        ZipFixtureBuilder::too_many_entries(&pe, UpdateService::MAX_ENTRIES + 1),
        ZipFixtureBuilder::new()
            .add_file("README.txt", b"no exe".to_vec())
            .build(),
        ZipFixtureBuilder::new()
            .add_file("Holm.exe", pe.clone())
            .add_file("huge.txt", vec![b'a'; UpdateService::MAX_EXTRA_ENTRY_BYTES as usize + 1])
            .build(),
    ];
    for bytes in bad_archives {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert!(matches!(
            UpdateService::validate_zip_archive(&mut archive),
            Err(UpdateError::InvalidData(_))
        ));
    }

    // 2. Download-time rejections (bad SHA-256 + Content-Length mismatch) clean up staging dir
    let server = LoopbackHttpServer::start_scripted(vec![
        ScriptedResponse::ok(vec![0xFFu8; valid_zip.len()]),
        ScriptedResponse::ok(valid_zip.clone()).with_content_length(valid_zip.len() + 64),
    ])
    .await;

    let svc = UpdateService::with_endpoints(server.base_url(), server.url("/latest"));
    let rel = UpdateRelease {
        version: ver,
        tag: "v99.0.0".to_string(),
        release_url: server.url("/releases/tag/v99.0.0"),
        download_url: server.url("/releases/download/v99.0.0/Holm-99.0.0-win-x64.zip"),
        size: valid_zip.len() as i64,
        sha256: valid_sha,
    };

    for _ in 0..2 {
        let staging = TempDir::new("t2_09_06_stage");
        assert!(matches!(
            svc.download_async(&rel, staging.path(), None).await,
            Err(UpdateError::InvalidData(_))
        ));
        assert_eq!(fs::read_dir(staging.path()).unwrap().count(), 0);
    }
}

#[test]
fn t2_09_07_pe_validation_rejects_non_win64_gui_and_metadata_mismatch() {
    let ver = VersionTuple::new(2, 5, 0, 0);
    let builder = PeFixtureBuilder::for_holm(ver);

    assert!(matches!(
        pe_check::inspect_pe_bytes(&PeFixtureBuilder::elf_stub()),
        Err(PeError::NotWin64Gui)
    ));
    assert!(matches!(
        pe_check::inspect_pe_bytes(&builder.clone().x86().build()),
        Err(PeError::NotWin64Gui)
    ));
    assert!(matches!(
        pe_check::inspect_pe_bytes(&builder.clone().dll().build()),
        Err(PeError::NotWin64Gui)
    ));
    assert!(matches!(
        pe_check::inspect_pe_bytes(&builder.clone().console().build()),
        Err(PeError::NotWin64Gui)
    ));

    let good = builder.build();
    for len in [0usize, 10, 0x3F, 0x80, 0x150] {
        assert!(matches!(
            pe_check::inspect_pe_bytes(&good[..len]),
            Err(PeError::NotWin64Gui)
        ));
    }
    assert!(matches!(
        pe_check::inspect_pe_bytes(&builder.build_bad_lfanew()),
        Err(PeError::NotWin64Gui)
    ));
    assert!(matches!(
        pe_check::inspect_pe_bytes(&builder.build_missing_rsrc()),
        Err(PeError::VersionOrProductMismatch)
    ));
    assert!(matches!(
        pe_check::inspect_pe_bytes(&builder.build_missing_rt_version()),
        Err(PeError::VersionOrProductMismatch)
    ));
    assert!(matches!(
        pe_check::inspect_pe_bytes(&builder.build_bad_ffi_signature()),
        Err(PeError::VersionOrProductMismatch)
    ));

    let dir = TempDir::new("t2_09_07");
    let wrong_prod_path = dir.join("Other.exe");
    fs::write(&wrong_prod_path, builder.clone().product_name("Other").build()).unwrap();
    assert!(matches!(
        pe_check::validate_holm_executable(&wrong_prod_path, &ver),
        Err(PeError::VersionOrProductMismatch)
    ));

    let good_path = dir.join("Holm.exe");
    fs::write(&good_path, &good).unwrap();
    assert!(matches!(
        pe_check::validate_holm_executable(&good_path, &VersionTuple::new(9, 9, 9, 0)),
        Err(PeError::VersionOrProductMismatch)
    ));
}

#[test]
fn t2_09_08_update_installer_create_plan_rejects_invalid_targets_and_symlinks() {
    #[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
    assert!(UpdateInstaller::unavailable_reason().is_some());

    let dir = TempDir::new("t2_09_08");
    let app_dir = dir.join("app");
    let stage_dir = dir.join("stage");
    let work_dir = dir.join("work");
    fs::create_dir_all(&app_dir).unwrap();
    fs::create_dir_all(&stage_dir).unwrap();
    fs::create_dir_all(&work_dir).unwrap();

    let v1 = VersionTuple::new(2, 4, 2, 0);
    let v2 = VersionTuple::new(2, 5, 0, 0);
    let target = app_dir.join("Holm.exe");
    let staged = stage_dir.join("Holm.exe");
    fs::write(&target, PeFixtureBuilder::for_holm(v1).build()).unwrap();
    fs::write(&staged, PeFixtureBuilder::for_holm(v2).build()).unwrap();

    // Version mismatch
    assert!(matches!(
        UpdateInstaller::create_plan(
            &target,
            &staged,
            &VersionTuple::new(99, 0, 0, 0),
            1,
            1,
            &work_dir,
            false
        ),
        Err(UpdateError::InvalidData(_))
    ));

    // Self-overwrite (direct and via `..`)
    assert!(matches!(
        UpdateInstaller::create_plan(&target, &target, &v1, 1, 1, &work_dir, false),
        Err(UpdateError::InvalidData(_))
    ));
    let alias = app_dir.join("..").join("app").join("Holm.exe");
    assert!(matches!(
        UpdateInstaller::create_plan(&target, &alias, &v1, 1, 1, &work_dir, false),
        Err(UpdateError::InvalidData(_))
    ));

    // Missing target or staged file
    assert!(matches!(
        UpdateInstaller::create_plan(
            &dir.join("missing.exe"),
            &staged,
            &v2,
            1,
            1,
            &work_dir,
            false
        ),
        Err(UpdateError::Io(e)) if e.kind() == io::ErrorKind::NotFound
    ));

    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};

        // Symlinked target rejected
        let sym_target = app_dir.join("HolmSym.exe");
        symlink(&target, &sym_target).unwrap();
        assert!(matches!(
            UpdateInstaller::create_plan(&sym_target, &staged, &v2, 1, 1, &work_dir, false),
            Err(UpdateError::InvalidData(_))
        ));

        // Unwritable directory (0555) rejected without leaving `.winnotch-*` probe files
        let ro_dir = dir.join("readonly_app");
        fs::create_dir_all(&ro_dir).unwrap();
        let ro_target = ro_dir.join("Holm.exe");
        fs::write(&ro_target, PeFixtureBuilder::for_holm(v1).build()).unwrap();
        fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o555)).unwrap();
        let probe = ro_dir.join(".probe");
        let is_unwritable = match File::create_new(&probe) {
            Ok(_) => {
                let _ = fs::remove_file(&probe);
                false
            }
            Err(_) => true,
        };
        if is_unwritable {
            let res = UpdateInstaller::create_plan(
                &ro_target,
                &staged,
                &v2,
                1,
                1,
                &work_dir,
                false,
            );
            assert!(matches!(
                res,
                Err(UpdateError::Io(ref e)) if e.kind() == io::ErrorKind::PermissionDenied
            ));
        }
        fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o755)).unwrap();
        for entry in fs::read_dir(&ro_dir).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(!name.starts_with(".winnotch-"), "leftover probe file: {name}");
        }
    }
}

#[test]
fn t2_09_09_update_installer_cleanup_root_normalization_and_helper_guards() {
    let tmp = TempDir::new("t2_09_09_tmp");
    let escaped = tmp
        .join("Holm-update-0123456789abcdef0123456789abcdef")
        .join("fedcba9876543210fedcba9876543210")
        .join("..")
        .join("..")
        .join("outside")
        .join("Holm.exe");
    assert_eq!(UpdateInstaller::download_cleanup_root_in(&escaped, tmp.path()), None);

    let bad_root = tmp
        .join("Holm-update-not32hex")
        .join("fedcba9876543210fedcba9876543210")
        .join("Holm.exe");
    assert_eq!(UpdateInstaller::download_cleanup_root_in(&bad_root, tmp.path()), None);

    let wrong_exe = tmp
        .join("Holm-update-0123456789abcdef0123456789abcdef")
        .join("fedcba9876543210fedcba9876543210")
        .join("Other.exe");
    assert_eq!(UpdateInstaller::download_cleanup_root_in(&wrong_exe, tmp.path()), None);

    // InstallPlan normalizes lexical `..`
    let app_dir = tmp.join("app");
    let work_dir = tmp.join("work");
    let stage_dir = tmp.join("stage");
    fs::create_dir_all(&app_dir).unwrap();
    fs::create_dir_all(&work_dir).unwrap();
    fs::create_dir_all(&stage_dir).unwrap();

    let v1 = VersionTuple::new(2, 4, 2, 0);
    let v2 = VersionTuple::new(2, 5, 0, 0);
    let target = app_dir.join("Holm.exe");
    let staged = stage_dir.join("Holm.exe");
    fs::write(&target, PeFixtureBuilder::for_holm(v1).build()).unwrap();
    fs::write(&staged, PeFixtureBuilder::for_holm(v2).build()).unwrap();

    let staged_alias = stage_dir.join("..").join("stage").join("Holm.exe");
    let work_alias = app_dir.join("..").join("work");
    let plan = UpdateInstaller::create_plan(
        &target,
        &staged_alias,
        &v2,
        1,
        1,
        &work_alias,
        false,
    )
    .unwrap();
    assert!(!plan.source_path.contains(".."));
    assert!(!plan.work_directory.contains(".."));

    // HELPER_SCRIPT safety invariants
    let script = UpdateInstaller::HELPER_SCRIPT;
    for guard in [
        "Assert-FileHash",
        "Parent-IsRunning",
        "ParentStartTicks",
        "Check-Cancel",
        "CancelPath",
        "TargetHash",
        "SourceHash",
        "PendingPath",
        "BackupPath",
        "FailedPath",
        "StartupGraceSeconds",
        "[IO.File]::Replace($plan.BackupPath, $plan.TargetPath, $plan.FailedPath",
    ] {
        assert!(script.contains(guard), "HELPER_SCRIPT missing safety guard {guard}");
    }
}
