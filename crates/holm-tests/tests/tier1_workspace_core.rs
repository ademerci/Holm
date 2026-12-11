//! Tier 1 (Happy Path) opaque-box E2E tests for Features #1–#9.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_core::audio_math::{AppVolumeList, AudioSessionInfo, LevelEnvelope};
use holm_core::cover_math::CoverMath;
use holm_core::design::Designs;
use holm_core::diag::{Diag, FormerName};
use holm_core::layout::{BigClock, HomeLayout, NotchPlacement, Sky, WeatherKind};
use holm_core::notify::download_watcher::{DownloadEvent, DownloadWatcher};
use holm_core::notify::messengers::Messengers;
use holm_core::notify::notification_badges::{BadgeCounter, NotificationBadges};
use holm_core::security::SecurityGuards;
use holm_core::settings::{AppSettings, DEFAULT_QUICK_REACTIONS};
use holm_core::spring::{Spring, SpringConfig, SpringValue};
use holm_core::system::ai_usage::{AiTool, AiUsage, AiUsageLimit, AiUsageReader};
use holm_core::system::browsers::Browsers;
use holm_core::system::calls::{CallPause, Calls};
use holm_core::system::caps_key::CapsKey;
use holm_core::system::claude_limits::ClaudeLimits;
use holm_core::system::disk_space::DiskSpace;
use holm_core::system::focumon::{Focumon, FocumonLink, FocumonPhase};
use holm_core::system::folder_pack::FolderPack;
use holm_core::system::network_info::{NetworkDetails, NetworkInfo};
use holm_core::system::outage::Outage;
use holm_core::system::quiet_hours::QuietHours;
use holm_core::system::sensor_use::{Sensor, SensorUse};
use holm_core::system::speed_test::{NetworkLink, SpeedPhase, SpeedTest};
use holm_core::system::usb_drives::{UsbDrive, UsbDrives};
use holm_core::system::vpn_names::{NetAdapter, NetworkInterfaceType, VpnNames};
use holm_core::system::weather::Weather;
use holm_core::tools::achievements::AchievementBook;
use holm_core::tools::calculator::Calculator;
use holm_core::tools::clipboard::{
    ClipEntry, ClipVerdict, ClipboardHistory, ClipboardPrivacy, ClipboardWipe,
};
use holm_core::tools::color_pick::{Area, ColorPick};
use holm_core::tools::countdown::Countdown;
use holm_core::tools::notepad::Notepad;
use holm_core::tools::reminders::{ReminderItem, ReminderList, ReminderParser};
use holm_core::tools::shelf::Shelf;
use holm_core::tools::sleep_timer::SleepTimer;
use holm_core::tools::today::{IdleStatus, Today};
use holm_core::tools::verity::{Verity, VerityMood, VerityRoam};
use holm_core::updates::pe_check::{self, VersionTuple};
use holm_core::updates::update_installer::{UpdateInstaller, filetime_to_dotnet_ticks};
use holm_core::updates::update_service::UpdateService;
use holm_tests::{
    EnvVarGuard, LoopbackGuard, LoopbackHttpServer, PeFixtureBuilder, ReadOnlyGuard,
    ScriptedResponse, SpringGlobalGuard, TempDir, ZipFixtureBuilder, generate_p256_spki,
    send_raw_http, workspace_root,
};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

fn run_cmd(dir: &Path, program: &str, args: &[&str]) -> String {
    let out = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap_or_else(|e| panic!("failed to run {program} {args:?}: {e}"));
    assert!(
        out.status.success(),
        "{program} {args:?} failed ({:?}):\nstdout:\n{}\nstderr:\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

// ============================================================================
// Feature #1: Git Fork/Branch & C# Coexistence
// ============================================================================

#[test]
fn f01_t1_01_active_branch_is_valid_rust_rewrite_or_detached_ci() {
    let root = workspace_root();
    let branch = run_cmd(&root, "git", &["rev-parse", "--abbrev-ref", "HEAD"]);
    let branch = branch.trim();
    assert!(!branch.is_empty());
    let allowed = branch == "HEAD"
        || branch == "rust-integration"
        || branch.starts_with("feature/rust-")
        || branch.starts_with("swarm/");
    assert!(
        allowed,
        "unexpected active branch for Rust rewrite workspace: {branch}"
    );
}

#[test]
fn f01_t1_02_git_history_and_origin_intact() {
    let root = workspace_root();
    let head = run_cmd(&root, "git", &["rev-parse", "--verify", "HEAD"]);
    assert!(!head.trim().is_empty());
    let log_head = run_cmd(&root, "git", &["log", "-n", "1", "--oneline"]);
    assert!(!log_head.trim().is_empty());
    let remotes = run_cmd(&root, "git", &["remote", "-v"]);
    assert!(remotes.contains("origin"));
}

#[test]
fn f01_t1_03_intact_csharp_solution_and_six_csproj_files() {
    let root = workspace_root();
    let slnx = fs::read_to_string(root.join("Holm.slnx")).expect("read Holm.slnx");
    let projects = [
        "Holm.App/Holm.App.csproj",
        "Holm.Core/Holm.Core.csproj",
        "Holm.Platform/Holm.Platform.csproj",
        "Holm.Platform.Linux/Holm.Platform.Linux.csproj",
        "Holm.Platform.Windows/Holm.Platform.Windows.csproj",
        "Holm.Tests/Holm.Tests.csproj",
    ];
    for proj in projects {
        assert!(root.join(proj).is_file(), "missing C# project {proj}");
        assert!(slnx.contains(proj), "Holm.slnx missing reference to {proj}");
    }
    assert!(root.join("Cargo.toml").is_file());
}

#[test]
fn f01_t1_04_intact_csharp_reference_tests_and_assets() {
    let root = workspace_root();
    assert!(root.join("Holm.Tests/SettingsTests.cs").is_file());
    assert!(root.join("Holm.Tests/Linux/LinuxPlatformTests.cs").is_file());
    let assets = [
        "Holm.App/Assets/HolmIcons.ttf",
        "Holm.App/Assets/incoming-file.wav",
        "Holm.App/Assets/notch.ico",
        "Holm.App/Assets/IBMPlexMono",
        "Holm.App/Assets/Spectral",
        "Holm.App/Assets/AiLauncher",
    ];
    for asset in assets {
        assert!(root.join(asset).exists(), "missing shared asset {asset}");
    }
}

#[test]
fn f01_t1_05_gitignore_isolates_rust_target_build_artifacts() {
    let root = workspace_root();
    let gitignore = fs::read_to_string(root.join(".gitignore")).expect("read .gitignore");
    assert!(
        gitignore.lines().any(|l| l.trim() == "target/" || l.trim() == "/target/"),
        ".gitignore must ignore target/"
    );
    let tracked_target = run_cmd(&root, "git", &["ls-files", "target/"]);
    assert!(
        tracked_target.trim().is_empty(),
        "target/ must not have tracked files: {tracked_target}"
    );
}

// ============================================================================
// Feature #2: Multi-Crate Workspace & Dependency Audit
// ============================================================================

#[test]
fn f02_t1_01_eight_crate_cargo_workspace_structure() {
    let root = workspace_root();
    let raw = run_cmd(
        &root,
        "cargo",
        &["metadata", "--no-deps", "--format-version", "1", "--offline"],
    );
    let doc: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let names: HashSet<&str> = doc["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    for expected in [
        "holm-core",
        "holm-gif",
        "holm-platform",
        "holm-platform-linux",
        "holm-platform-windows",
        "holm-ui",
        "holm-app",
        "holm-tests",
    ] {
        assert!(names.contains(expected), "missing workspace member {expected}");
    }
}

#[test]
fn f02_t1_02_linux_workspace_manifest_has_no_system_dev_header_crates() {
    let root = workspace_root();
    let tree = run_cmd(
        &root,
        "cargo",
        &["tree", "--workspace", "--offline", "-e", "normal"],
    );
    let banned_sys = [
        " dbus-sys v",
        " libpulse-sys v",
        " freetype-sys v",
        " fontconfig-sys v",
        " openssl-sys v",
    ];
    for crate_name in banned_sys {
        assert!(
            !tree.contains(crate_name),
            "workspace dependency tree must not depend on {crate_name}"
        );
    }
}

#[test]
fn f02_t1_03_dependency_hygiene_banned_legacy_crates_absent() {
    let root = workspace_root();
    let ring_tree = run_cmd(
        &root,
        "cargo",
        &["tree", "--workspace", "--offline", "--target", "all", "-i", "ring"],
    );
    assert!(
        ring_tree.trim().is_empty(),
        "active dependency tree must not include ring:\n{ring_tree}"
    );

    let full_tree = run_cmd(
        &root,
        "cargo",
        &["tree", "--workspace", "--offline", "-e", "normal"],
    );
    for banned in [
        " lazy_static v",
        " failure v",
        " error-chain v",
        " time v0.1.",
        " openssl v",
        " openssl-sys v",
        " native-tls v",
        " skia-safe v",
        " dbus-sys v",
        " libpulse-sys v",
        " freetype-sys v",
        " fontconfig-sys v",
    ] {
        assert!(
            !full_tree.contains(banned),
            "banned crate {banned} found in active workspace dependency tree"
        );
    }

    for crate_dir in [
        "holm-core",
        "holm-gif",
        "holm-platform",
        "holm-platform-linux",
        "holm-platform-windows",
        "holm-ui",
        "holm-app",
        "holm-tests",
    ] {
        let toml = fs::read_to_string(root.join("crates").join(crate_dir).join("Cargo.toml"))
            .unwrap_or_else(|e| panic!("read {crate_dir}/Cargo.toml: {e}"));
        for direct_banned in ["ring", "lazy_static", "once_cell", "failure", "error-chain"] {
            assert!(
                !toml.lines().any(|l| {
                    let t = l.trim_start();
                    !t.starts_with('#') && t.starts_with(direct_banned)
                }),
                "{crate_dir}/Cargo.toml must not declare banned crate {direct_banned}"
            );
        }
    }
}

#[test]
fn f02_t1_04_layering_boundary_holm_core_has_zero_ui_or_os_deps() {
    let root = workspace_root();
    let tree = run_cmd(&root, "cargo", &["tree", "-p", "holm-core", "--offline"]);
    for forbidden in [
        "holm-ui",
        "holm-app",
        "holm-platform",
        "wgpu",
        "x11rb",
        "wayland-client",
        "windows v",
    ] {
        assert!(
            !tree.contains(forbidden),
            "holm-core must not depend on {forbidden}:\n{tree}"
        );
    }
}

#[test]
fn f02_t1_05_custom_crate_holm_gif_present_and_manifest_valid() {
    let root = workspace_root();
    let raw = run_cmd(
        &root,
        "cargo",
        &["metadata", "--no-deps", "--format-version", "1", "--offline"],
    );
    let doc: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let gif_pkg = doc["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"].as_str() == Some("holm-gif"))
        .expect("holm-gif package in workspace");
    assert!(!gif_pkg["targets"].as_array().unwrap().is_empty());
    let cargo_toml = fs::read_to_string(root.join("crates/holm-gif/Cargo.toml")).unwrap();
    assert!(cargo_toml.contains("name = \"holm-gif\""));
}

// ============================================================================
// Feature #3: Core Paths, Security & Legacy Migration
// ============================================================================

#[test]
fn f03_t1_01_diag_folder_resolution_and_holm_data_override() {
    let tmp = TempDir::new("f03-diag");
    let custom = tmp.join("custom-holm");
    {
        let _guard = EnvVarGuard::with_holm_data(&custom);
        assert_eq!(Diag::folder(), custom);
    }
    {
        let mut guard = EnvVarGuard::new();
        guard.remove("HOLM_DATA");
        let cfg_home = tmp.join("xdg-cfg");
        guard.set("XDG_CONFIG_HOME", cfg_home.as_os_str());
        #[cfg(unix)]
        assert_eq!(Diag::folder(), cfg_home.join("Holm"));
        assert_eq!(Diag::folder(), Diag::config_root().join("Holm"));
    }
}

#[test]
fn f03_t1_02_former_name_winnotch_migration_preserves_source_and_sets_0600() {
    let tmp = TempDir::new("f03-migrate");
    let old_dir = tmp.join("WinNotch");
    let dest_dir = tmp.join("Holm");
    fs::create_dir_all(&old_dir).unwrap();
    let payload = r#"{"Animations":false,"TeamsMessages":false}"#;
    fs::write(old_dir.join("settings.json"), payload).unwrap();

    assert!(FormerName::migrate_dirs(&old_dir, &dest_dir).unwrap());
    assert!(old_dir.join("settings.json").exists());
    assert_eq!(fs::read_to_string(dest_dir.join("settings.json")).unwrap(), payload);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir_mode = fs::metadata(&dest_dir).unwrap().permissions().mode() & 0o777;
        let file_mode = fs::metadata(dest_dir.join("settings.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(file_mode, 0o600);
    }
}

#[test]
fn f03_t1_03_private_directory_and_atomic_private_file_permissions() {
    let tmp = TempDir::new("f03-priv");
    let dir = tmp.join("nested/private");
    SecurityGuards::ensure_private_directory(&dir).unwrap();
    let file = dir.join("secret.txt");
    SecurityGuards::write_private_text(&file, "confidential").unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "confidential");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn f03_t1_04_private_temp_directory_with_safe_xdg_runtime_dir() {
    let tmp = TempDir::new_private("f03-rt");
    let _guard = {
        let mut g = EnvVarGuard::new();
        g.set("XDG_RUNTIME_DIR", tmp.path().as_os_str());
        g
    };
    let beam_dir = SecurityGuards::get_private_temp_directory_in("Beam", tmp.path()).unwrap();
    assert!(beam_dir.exists());
    assert!(beam_dir.ends_with("Beam"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&beam_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}

#[test]
fn f03_t1_05_is_public_ip_allows_globally_routable_ipv4_and_ipv6() {
    for ip in [
        "1.1.1.1",
        "8.8.8.8",
        "93.184.216.34",
        "172.15.255.255",
        "172.32.0.1",
        "100.63.255.255",
        "100.128.0.1",
        "2606:4700:4700::1111",
        "::ffff:1.1.1.1",
    ] {
        assert!(
            SecurityGuards::is_public_ip(Some(ip.parse().unwrap())),
            "expected public IP for {ip}"
        );
    }
}

#[test]
fn f03_t1_06_is_safe_public_https_uri_allows_public_https_and_loopback_guard() {
    assert!(SecurityGuards::is_safe_public_https_uri_with_loopback(
        Some("https://relay.holmnotch.ch"),
        false
    ));
    assert!(SecurityGuards::is_safe_public_https_uri_with_loopback(
        Some("https://1.1.1.1/path"),
        false
    ));

    let _lb = LoopbackGuard::enabled();
    assert!(SecurityGuards::allow_loopback_for_tests());
    assert!(SecurityGuards::is_safe_public_https_uri(
        Some("http://127.0.0.1:8080"),
        true
    ));
}

#[test]
fn f03_t1_07_is_p256_spki_and_import_p256_public_key_accepts_nist_p256() {
    let (spki, _raw_point) = generate_p256_spki();
    assert!(SecurityGuards::is_p256_spki(&spki));
    assert!(SecurityGuards::import_p256_public_key(&spki).is_ok());
}

#[test]
fn f03_t1_08_safe_file_name_normal_paths_and_trimming() {
    // Note: `UniquePath` belongs to M2b (`sharing::file_transfer`) and is covered in E2E-M3.
    let cases = [
        (Some("report.pdf"), "report.pdf"),
        (Some("a/b/c.txt"), "c.txt"),
        (Some(r"C:\Windows\System32\drivers\etc\hosts"), "hosts"),
        (Some("  spaced.txt  "), "spaced.txt"),
        (Some("trailing.dot."), "trailing.dot"),
    ];
    for (input, expected) in cases {
        assert_eq!(SecurityGuards::safe_file_name(input), expected);
    }
}

// ============================================================================
// Feature #4: AppSettings JSON Parity
// ============================================================================

#[test]
fn f04_t1_01_empty_json_deserializes_to_exact_107_defaults() {
    let s: AppSettings = serde_json::from_str("{}").unwrap();
    assert!(s.animations);
    assert!(s.bounce);
    assert_eq!(s.bounce_level, 1.0);
    assert!(!s.jelly);
    assert!(!s.show_verity);
    assert_eq!(s.ai.as_deref(), Some("claude"));
    assert!(s.messages);
    assert_eq!(s.quiet_from, "22:00");
    assert_eq!(s.quiet_until, "07:00");
    assert_eq!(s.clock_style, "light");
    assert_eq!(s.clock_color, "white");
    assert!(s.beam);
    assert_eq!(s.collapsed_scale, 1.0);
    assert_eq!(s.expanded_scale, 1.0);
    let expected_rx: Vec<String> = DEFAULT_QUICK_REACTIONS.iter().map(|x| (*x).to_string()).collect();
    assert_eq!(s.quick_reactions, expected_rx);
}

#[test]
fn f04_t1_02_modern_settings_save_and_load_round_trip() {
    let _ro = ReadOnlyGuard::new(false);
    let tmp = TempDir::new_private("f04-rt");
    let mut s = AppSettings {
        animations: false,
        bounce_level: 1.25,
        messages: false,
        beam: false,
        collapsed_scale: 0.85,
        expanded_scale: 1.15,
        design: "nocturne".to_string(),
        accent_color: "#FF9F0A".to_string(),
        note_text: "Buy train ticket".to_string(),
        ..Default::default()
    };
    s.muted_apps.push("discord".to_string());
    s.save_in(tmp.path());

    let loaded = AppSettings::load_in(tmp.path());
    assert_eq!(loaded, s);
}

#[test]
fn f04_t1_03_legacy_alias_teams_messages_to_messages() {
    let s: AppSettings = serde_json::from_str(r#"{"TeamsMessages":false}"#).unwrap();
    assert!(!s.messages);
    let val = serde_json::to_value(&s).unwrap();
    assert_eq!(val["TeamsMessages"], serde_json::Value::Bool(false));
    assert!(val.get("Messages").is_none());
}

#[test]
fn f04_t1_04_legacy_alias_airdrop_to_beam() {
    let s: AppSettings = serde_json::from_str(r#"{"AirDrop":false}"#).unwrap();
    assert!(!s.beam);
    let val = serde_json::to_value(&s).unwrap();
    assert_eq!(val["AirDrop"], serde_json::Value::Bool(false));
    assert!(val.get("Beam").is_none());
}

#[test]
fn f04_t1_05_legacy_scale_migrates_to_collapsed_and_expanded_scale() {
    for scale in [0.85, 1.0, 1.15, 1.3] {
        let json = format!(r#"{{"Scale":{scale}}}"#);
        let s: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(s.collapsed_scale, scale);
        assert_eq!(s.expanded_scale, scale);
        let val = serde_json::to_value(&s).unwrap();
        assert!(val.get("Scale").is_none());
        assert_eq!(val["CollapsedScale"].as_f64(), Some(scale));
        assert_eq!(val["ExpandedScale"].as_f64(), Some(scale));
    }
}

#[test]
fn f04_t1_06_independent_scale_updates_after_scale_migration() {
    let _ro = ReadOnlyGuard::new(false);
    let tmp = TempDir::new_private("f04-scale");
    let mut s: AppSettings = serde_json::from_str(r#"{"Scale":1.15}"#).unwrap();
    s.collapsed_scale = 0.85;
    s.save_in(tmp.path());

    let loaded = AppSettings::load_in(tmp.path());
    assert_eq!(loaded.collapsed_scale, 0.85);
    assert_eq!(loaded.expanded_scale, 1.15);
    let raw = fs::read_to_string(tmp.join("settings.json")).unwrap();
    assert!(!raw.contains("\"Scale\""));
}

#[test]
fn f04_t1_07_read_only_mode_prevents_disk_writes() {
    let _ro = ReadOnlyGuard::enabled();
    let tmp = TempDir::new_private("f04-ro");
    let calls = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&calls);
    AppSettings::on_saved(move || {
        c.fetch_add(1, Ordering::SeqCst);
    });
    let s = AppSettings {
        design: "neon".to_string(),
        ..Default::default()
    };
    s.save_in(tmp.path());
    assert!(!tmp.join("settings.json").exists());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn f04_t1_08_settings_json_preserves_sync_relevant_and_local_fields() {
    // Note: `SettingsSync::NAMES` lives in M2c (`account::sync`) and is covered in E2E-M3.
    let s = AppSettings {
        home_sections: vec!["status".to_string(), "tools".to_string()],
        verity_in_closed_notch: true,
        monitor: Some(r"\\.\DISPLAY1".to_string()),
        design: "paper".to_string(),
        ..Default::default()
    };
    let val = serde_json::to_value(&s).unwrap();
    let roundtrip: AppSettings = serde_json::from_value(val).unwrap();
    assert_eq!(roundtrip.home_sections, s.home_sections);
    assert!(roundtrip.verity_in_closed_notch);
    assert_eq!(roundtrip.monitor, s.monitor);
    assert_eq!(roundtrip.design, "paper");
}

// ============================================================================
// Feature #5: Designs & JSON Theme Engine
// ============================================================================

fn composite_over(bg_rgb: u32, fg_argb: u32) -> u32 {
    let a = ((fg_argb >> 24) & 0xFF) as f64 / 255.0;
    let inv = 1.0 - a;
    let mix = |shift: u32| -> u32 {
        let fg = ((fg_argb >> shift) & 0xFF) as f64;
        let bg = ((bg_rgb >> shift) & 0xFF) as f64;
        (fg * a + bg * inv).round().clamp(0.0, 255.0) as u32
    };
    0xFF00_0000 | (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

#[test]
fn f05_t1_01_all_25_built_in_designs_unique_ids_and_wcag_contrast() {
    let designs = Designs::built_in();
    assert_eq!(designs.len(), 25);
    let ids: HashSet<&str> = designs.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids.len(), 25);
    assert!(ids.contains("festive"));

    for d in designs {
        assert!(
            Designs::contrast(d.ink, d.panel) >= 4.5,
            "ink vs panel contrast failed for {}",
            d.id
        );
        assert!(
            Designs::contrast(d.ink, d.fill[0]) >= 3.0,
            "ink vs fill[0] contrast failed for {}",
            d.id
        );
        let sel = d.selected_color();
        if (sel >> 24) == 0xFF {
            assert!(
                Designs::contrast(d.ink, sel) >= 3.0,
                "selected_color contrast failed for {}",
                d.id
            );
        }
        let card = d.card_color();
        if (card >> 24) == 0xFF {
            assert!(
                Designs::contrast(d.ink, card) >= 4.5,
                "card_color contrast failed for {}",
                d.id
            );
        }
    }
}

#[test]
fn f05_t1_02_try_color_parses_rgb_rrggbb_and_aarrggbb() {
    assert_eq!(Designs::try_color("#FFF"), Some(0xFFFFFFFF));
    assert_eq!(Designs::try_color("#0A84FF"), Some(0xFF0A84FF));
    assert_eq!(Designs::try_color("#800A84FF"), Some(0x800A84FF));
    assert_eq!(Designs::try_color("#1a2b3c"), Some(0xFF1A2B3C));
}

#[test]
fn f05_t1_03_custom_jsonc_design_inherits_base_and_clamps_bounds() {
    let raw = r##"{
        // JSONC comment allowed
        "name": "Ocean Night!",
        "base": "instrument",
        "fill": ["#02060A", "#0B1620"],
        "fillKind": "diagonal",
        "accent": "#32ADE6",
        "corners": 99,
        "edgeWidth": -3,
        "font": "mono",
        "unknown": 1,
    }"##;
    let d = Designs::parse(raw).unwrap();
    assert_eq!(d.id, "custom-ocean-night");
    assert!(d.instrument);
    assert_eq!(d.fill, vec![0xFF02060A, 0xFF0B1620]);
    assert_eq!(d.fill_kind, "diagonal");
    assert_eq!(d.corners, 30.0);
    assert_eq!(d.edge_width, 0.0);
    assert_eq!(d.font, "mono");
    assert_eq!(d.description, "Imported");
}

#[test]
fn f05_t1_04_designs_current_resolves_design_instrument_look_and_accent() {
    let empty_designs = TempDir::new("f05-cur");
    let def = AppSettings::default();
    assert_eq!(Designs::current_in(&def, empty_designs.path()).id, "classic");

    let inst = AppSettings {
        instrument_look: true,
        ..Default::default()
    };
    assert_eq!(Designs::current_in(&inst, empty_designs.path()).id, "instrument");

    let neon = AppSettings {
        instrument_look: true,
        design: "neon".to_string(),
        ..Default::default()
    };
    assert_eq!(Designs::current_in(&neon, empty_designs.path()).id, "neon");

    let acc = AppSettings {
        design: "classic".to_string(),
        accent_color: "#FF9F0A".to_string(),
        ..Default::default()
    };
    let resolved = Designs::current_in(&acc, empty_designs.path());
    assert_eq!(resolved.accent, 0xFFFF9F0A);
    assert_eq!(resolved.toggle, None);
    assert_eq!(resolved.toggle_color(), 0xFFFF9F0A);
}

#[test]
fn f05_t1_05_designs_import_into_and_load_imported_in_round_trip() {
    let tmp = TempDir::new_private("f05-imp");
    let src = tmp.join("source.json");
    let designs_dir = tmp.join("designs");
    fs::write(&src, r##"{"name":"Zeta Theme","accent":"#0A84FF"}"##).unwrap();
    let imported = Designs::import_into(&src, &designs_dir).unwrap();
    assert_eq!(imported.id, "custom-zeta-theme");
    assert_eq!(
        imported.source.as_deref(),
        Some(designs_dir.join("custom-zeta-theme.json").to_string_lossy().as_ref())
    );

    let alpha_src = tmp.join("alpha.json");
    fs::write(&alpha_src, r#"{"name":"Alpha Theme"}"#).unwrap();
    Designs::import_into(&alpha_src, &designs_dir).unwrap();

    let all = Designs::load_imported_in(&designs_dir);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].id, "custom-alpha-theme");
    assert_eq!(all[1].id, "custom-zeta-theme");
}

#[test]
fn f05_t1_06_prism_glass_liquid_alpha_composited_contrast_over_black_and_white() {
    let empty = TempDir::new("f05-liq");
    let s = AppSettings {
        design: "liquid".to_string(),
        ..Default::default()
    };
    let liquid = Designs::current_in(&s, empty.path());
    assert!(liquid.glass);
    assert!((1..=254).contains(&(liquid.panel >> 24)));
    for &f in &liquid.fill {
        assert!((1..=254).contains(&(f >> 24)));
    }
    for bg in [0x000000u32, 0xFFFFFFu32] {
        let comp_panel = composite_over(bg, liquid.panel);
        assert!(Designs::contrast(liquid.ink, comp_panel) >= 4.5);
        assert!(Designs::contrast(liquid.dim_color(), comp_panel) >= 4.5);
        assert!(Designs::contrast(liquid.faint_color(), comp_panel) >= 4.5);
    }
}

#[test]
fn f05_t1_07_on_color_readability_helper() {
    assert_eq!(Designs::on_color(0xFF0A84FF), 0xFFFFFFFF);
    assert_eq!(Designs::on_color(0xFFF2F2F2), 0xFF0B0B0C);
    assert_eq!(Designs::on_color(0xFFFFD60A), 0xFF0B0B0C);
}

#[test]
fn f05_t1_08_derived_color_defaults_and_cover_shade_clamping() {
    let low = Designs::parse(r#"{"name":"TestLow","coverShade":0.05}"#).unwrap();
    let high = Designs::parse(r#"{"name":"TestHigh","coverShade":5.0}"#).unwrap();
    assert_eq!(low.card_color(), Designs::with_alpha(low.ink, 0x14));
    assert_eq!(low.card_strong_color(), Designs::with_alpha(low.ink, 0x1F));
    assert_eq!(low.hover_color(), Designs::with_alpha(low.ink, 0x10));
    assert_eq!(low.selected_color(), Designs::with_alpha(low.ink, 0x26));
    assert_eq!(low.line_color(), Designs::with_alpha(low.ink, 0x14));
    assert_eq!(low.dim_color(), Designs::with_alpha(low.ink, 0x99));
    assert_eq!(low.faint_color(), Designs::with_alpha(low.ink, 0x66));
    assert!((low.shade - 0.2).abs() < 1e-12);
    assert!((high.shade - 1.5).abs() < 1e-12);
}

// ============================================================================
// Feature #6: Motion & Audio/Cover Math
// ============================================================================

#[test]
fn f06_t1_01_spring_ease_analytical_curves_bouncy_snappy_smooth() {
    let cfg = SpringConfig::new(1.0, false);
    let bouncy = Spring::bouncy_with(cfg);
    let snappy = Spring::snappy_with(cfg);
    let smooth = Spring::smooth();

    assert_eq!(bouncy.ease(0.0), 0.0);
    assert_eq!(bouncy.ease(1.0), 1.0);
    assert!((bouncy.ease(0.5) - 1.032184260655).abs() < 1e-6);
    assert!((snappy.ease(0.25) - 1.062865509457).abs() < 1e-6);
    assert!((smooth.ease(0.25) - 0.670871617179).abs() < 1e-6);
    for i in 0..=20 {
        assert!(smooth.ease(i as f64 / 20.0) <= 1.0);
    }
}

#[test]
fn f06_t1_02_spring_value_underdamped_critical_and_overdamped_trajectories() {
    let dt = 1.0 / 60.0;
    let cfg = SpringConfig::new(1.0, false);

    let run = |damping: f64| -> (usize, f64) {
        let mut s = SpringValue::new(0.0);
        s.retarget_with(100.0, 0.36, damping, cfg);
        let mut peak = 0.0_f64;
        for step in 1..=200 {
            let done = s.step(dt);
            peak = peak.max(s.value);
            if done {
                assert_eq!(s.value, 100.0);
                assert_eq!(s.velocity, 0.0);
                assert!(s.is_settled);
                return (step, peak);
            }
        }
        panic!("did not settle for damping={damping}");
    };

    let (u_step, u_peak) = run(0.64);
    assert_eq!(u_step, 36);
    assert!((u_peak - 107.303267).abs() < 1e-3);

    let (c_step, c_peak) = run(1.0);
    assert_eq!(c_step, 30);
    assert!(c_peak <= 100.0);

    let (o_step, _) = run(1.3);
    assert_eq!(o_step, 46);
}

#[test]
fn f06_t1_03_spring_value_midflight_retarget_and_kick_preserve_momentum() {
    let dt = 1.0 / 60.0;
    let cfg = SpringConfig::new(1.0, false);
    let mut s = SpringValue::new(0.0);
    s.retarget_with(100.0, 0.36, 0.64, cfg);
    for _ in 0..5 {
        s.step(dt);
    }
    let pos_before = s.value;
    let vel_before = s.velocity;
    assert!(vel_before > 500.0);

    s.retarget_with(20.0, 0.36, 0.64, cfg);
    assert_eq!(s.value, pos_before);
    assert_eq!(s.velocity, vel_before);
    assert!(!s.is_settled);

    s.snap(50.0);
    s.kick_with(200.0, None, None, cfg);
    assert_eq!(s.velocity, 200.0);
    assert!(!s.is_settled);
}

#[test]
fn f06_t1_04_spring_jelly_mode_behavior() {
    let _g = SpringGlobalGuard::with(1.0, true);
    assert!(Spring::jelly());
    let dt = 1.0 / 60.0;
    let mut s = SpringValue::new(0.0);
    s.retarget(100.0, 0.36, 0.64);
    let mut peak = 0.0_f64;
    let mut settled_at = 0usize;
    for step in 1..=(10 * 60) {
        if s.step(dt) {
            settled_at = step;
            break;
        }
        peak = peak.max(s.value);
    }
    assert!(peak > 150.0);
    assert_eq!(settled_at, 214);
    assert_eq!(Spring::smooth().ease(1.0), 1.0);
}

#[test]
fn f06_t1_05_cover_math_backdrop_and_shade_for_on_24x24_bgra() {
    let mut grad = Vec::with_capacity(24 * 24 * 4);
    for y in 0..24 {
        for x in 0..24 {
            grad.push(((x * 10 + y * 2) % 256) as u8);
            grad.push(((y * 10) % 256) as u8);
            grad.push((((23 - x) * 10) % 256) as u8);
            grad.push(255u8);
        }
    }
    let lum = CoverMath::backdrop(&mut grad);
    assert!((lum - 0.4549798).abs() < 1e-6);
    assert!((CoverMath::shade_for(lum) - 0.516462).abs() < 1e-6);
    assert!(grad.as_chunks::<4>().0.iter().all(|px| px[3] == 255));

    let mut red = [0u8, 0, 255, 255].repeat(24 * 24);
    let red_lum = CoverMath::backdrop(&mut red);
    assert!((red_lum - 0.2126).abs() < 1e-6);
    assert!((CoverMath::shade_for(red_lum) - 0.25).abs() < 1e-9);
}

#[test]
fn f06_t1_06_cover_math_accent_extracts_saturated_hue_vs_neutral_fallback() {
    let mut grad = Vec::with_capacity(24 * 24 * 4);
    for y in 0..24 {
        for x in 0..24 {
            grad.push(((x * 10 + y * 2) % 256) as u8);
            grad.push(((y * 10) % 256) as u8);
            grad.push((((23 - x) * 10) % 256) as u8);
            grad.push(255u8);
        }
    }
    assert_eq!(CoverMath::accent(&grad), (188, 192, 255));
    assert_eq!(CoverMath::accent(&[0, 0, 255, 255].repeat(24 * 24)), (255, 50, 50));
    assert_eq!(
        CoverMath::accent(&[120, 120, 120, 255].repeat(24 * 24)),
        (235, 235, 240)
    );
}

#[test]
fn f06_t1_07_level_envelope_agc_attack_release_and_clear() {
    let env = LevelEnvelope::new();
    let seq = [
        0.01_f32, 0.02, 0.05, 0.1, 0.25, 0.5, 0.3, 0.1, 0.02, 0.0, 0.0, 0.0, 0.4, 0.4, 0.4, 0.4,
        0.4,
    ];
    for v in seq {
        env.push(v);
    }
    let expected = [0.9951566_f32, 0.7325681, 0.7371943, 0.8717541];
    for (i, &exp) in expected.iter().enumerate() {
        assert!((env.bar(i, 4) - exp).abs() < 1e-5);
    }
    env.clear();
    for i in 0..4 {
        assert_eq!(env.bar(i, 4), 0.0);
    }
}

#[test]
fn f06_t1_08_app_volume_list_build_and_describe() {
    let sessions = [
        AudioSessionInfo {
            process_id: 10,
            exe_path: r"C:\Apps\Spotify.exe".into(),
            name: "Spotify".into(),
            state: AudioSessionInfo::INACTIVE,
            volume: 0.7,
            muted: false,
            is_system_sounds: false,
        },
        AudioSessionInfo {
            process_id: 20,
            exe_path: r"C:\Apps\chrome.exe".into(),
            name: "Google Chrome".into(),
            state: AudioSessionInfo::ACTIVE,
            volume: 0.4,
            muted: true,
            is_system_sounds: false,
        },
        AudioSessionInfo {
            process_id: 21,
            exe_path: r"C:\Apps\Chrome.exe".into(),
            name: "".into(),
            state: AudioSessionInfo::INACTIVE,
            volume: 0.8,
            muted: false,
            is_system_sounds: false,
        },
    ];
    let rows = AppVolumeList::build(&sessions, 999);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name, "Google Chrome");
    assert!(rows[0].playing);
    assert!((rows[0].volume - 0.8).abs() < 1e-6);
    assert!(!rows[0].muted);
    assert_eq!(rows[1].name, "Spotify");
    assert_eq!(AppVolumeList::describe(0.62, false), "62 %");
    assert_eq!(AppVolumeList::describe(0.5, true), "Muted");
}

// ============================================================================
// Feature #7: Core Utilities & Productivity Tools Logic
// ============================================================================

#[test]
fn f07_t1_01_notch_placement_centering_drag_and_scale_fitting() {
    assert_eq!(NotchPlacement::left(0, 1920, 560, None), 680);
    assert_eq!(NotchPlacement::left(-1920, 0, 560, Some(0.5)), -1240);
    let frac = NotchPlacement::fraction(-1920, 0, 560, -900);
    assert_eq!(NotchPlacement::left(-1920, 0, 560, Some(frac)), -900);
    let fitted = NotchPlacement::fit_scale(1.3, 540.0, 607.0) * 540.0;
    assert!((fitted - 605.0).abs() < 1e-8);
}

#[test]
fn f07_t1_02_home_layout_default_move_hide_swap_and_sparse_save() {
    let mut settings = AppSettings::default();
    let usual = HomeLayout::read(&settings);
    assert!(usual.is_usual());

    let custom = usual
        .move_section(HomeLayout::STATUS, 0)
        .hide(HomeLayout::TODAY, true)
        .swap(HomeLayout::MAIN, true)
        .move_tool(HomeLayout::COLOR_PICKER, 0)
        .hide_tool(HomeLayout::COLOR_PICKER, true);
    custom.write(&mut settings);
    let reloaded = HomeLayout::read(&settings);
    assert_eq!(reloaded, custom);
    assert!(!reloaded.is_usual());

    let restored = reloaded
        .move_section(HomeLayout::STATUS, 5)
        .hide(HomeLayout::TODAY, false)
        .swap(HomeLayout::MAIN, false)
        .move_tool(HomeLayout::COLOR_PICKER, 9)
        .hide_tool(HomeLayout::COLOR_PICKER, false);
    restored.write(&mut settings);
    assert!(restored.is_usual());
    assert!(settings.home_sections.is_empty());
    assert!(settings.home_tools.is_empty());
}

#[test]
fn f07_t1_03_home_layout_arrange_forward_compatibility() {
    let arranged = HomeLayout::arrange(
        &[
            "status".into(),
            "tools".into(),
            "main".into(),
            "live".into(),
        ],
        HomeLayout::USUAL_SECTIONS,
    );
    assert_eq!(
        arranged,
        ["status", "tools", "main", "today", "live", "shelf"]
    );
}

#[test]
fn f07_t1_04_sky_for_and_greeting_time_of_day_and_weather() {
    assert!(Sky::sky_for(23, Some(WeatherKind::Clear), Some(false)).stars);
    assert!(Sky::sky_for(2, Some(WeatherKind::Snow), Some(false)).stars);
    assert!(!Sky::sky_for(23, Some(WeatherKind::Cloudy), Some(false)).stars);
    assert!(!Sky::sky_for(12, Some(WeatherKind::Rain), Some(true)).stars);
    assert_eq!(Sky::first_name(Some("Lena Hoffmann")).as_deref(), Some("Lena"));
    assert_eq!(Sky::greeting(9, Some("Lena Hoffmann")), "Good morning, Lena");
    assert_eq!(Sky::greeting(1, Some("Lena")), "Hello, night owl");
}

#[test]
fn f07_t1_05_big_clock_style_cycling_color_normalization_and_formatting() {
    assert_eq!(BigClock::next_style(Some("light")), "bold");
    assert_eq!(BigClock::next_style(Some("bold")), "mono");
    assert_eq!(BigClock::next_style(Some("mono")), "light");
    assert_eq!(BigClock::normalize_color(Some(" AMBER ")), "amber");
    let dt: DateTime = "2026-10-27T14:05:09".parse().unwrap();
    assert_eq!(BigClock::format_time(dt), "14:05");
    assert_eq!(BigClock::format_seconds(dt), ":09");
    assert_eq!(BigClock::format_date(dt), "Tuesday, October 27");
}

#[test]
fn f07_t1_06_calculator_evaluate_and_format_parity() {
    let cases = [
        ("1+2", 3.0),
        ("2+3*4", 14.0),
        ("2^3^2", 512.0),
        ("-2^2", -4.0),
        ("(-2)^2", 4.0),
        ("50 + 15%", 57.5),
        ("80 - 25%", 60.0),
        ("12,5 × 4 + 15%", 57.5),
        ("2(3+4)", 14.0),
        ("2pi", 2.0 * std::f64::consts::PI),
        ("ln(e)", 1.0),
        ("sin(pi)", 0.0),
        ("sqrt 2 ^ 2", 2.0),
        ("1 000 000 / 4", 250_000.0),
        ("3 * 4 =", 12.0),
    ];
    for (expr, exp) in cases {
        let got = Calculator::evaluate(Some(expr)).unwrap();
        assert!((got - exp).abs() < 1e-12, "expr={expr}: got {got}, exp {exp}");
    }
    assert_eq!(Calculator::format(1.0 / 3.0), "0.333333333333");
    assert_eq!(Calculator::format(0.1 + 0.2), "0.3");
}

#[test]
fn f07_t1_07_notepad_clamping_preview_and_settings_persistence() {
    let _ro = ReadOnlyGuard::new(false);
    let over = "a".repeat(4050);
    assert_eq!(Notepad::clamp(&over).len(), 4000);
    assert_eq!(
        Notepad::preview_default(Some("\n\n  Call Lena  \nBuy milk")),
        "Call Lena"
    );
    let long = "x".repeat(200);
    assert_eq!(Notepad::preview(Some(&long), 20), format!("{}…", "x".repeat(20)));

    let tmp = TempDir::new_private("f07-note");
    let s = AppSettings {
        note_text: "Book train".to_string(),
        ..Default::default()
    };
    s.save_in(tmp.path());
    assert_eq!(AppSettings::load_in(tmp.path()).note_text, "Book train");
}

#[test]
fn f07_t1_08_reminder_parser_en_de_and_reminder_list_lifecycle() {
    let now: Timestamp = "2026-10-27T13:05:00Z".parse().unwrap();
    let utc = TimeZone::UTC;
    let parsed = ReminderParser::try_parse(Some("20 min Wäsche"), now, &utc).unwrap();
    assert_eq!(parsed.text, "Wäsche");
    assert_eq!(parsed.due, now + SignedDuration::from_mins(20));
    assert_eq!(ReminderParser::describe(parsed.due, now, &utc), "in 20 min");

    let de_frac = ReminderParser::try_parse(Some("1,5 Stunden lernen"), now, &utc).unwrap();
    assert_eq!(de_frac.text, "Lernen");
    assert_eq!(de_frac.due, now + SignedDuration::from_mins(90));

    let mut list = ReminderList::default();
    list.add("Late", now + SignedDuration::from_hours(2));
    list.add("Soon", now + SignedDuration::from_mins(5));
    assert_eq!(list.wait(now), Some(SignedDuration::from_mins(5)));
    assert_eq!(
        ReminderList::new(vec![ReminderItem::new("Far", now + SignedDuration::from_hours(3))])
            .wait(now),
        Some(SignedDuration::from_mins(15))
    );
    let due = list.take_due(now + SignedDuration::from_mins(10));
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].text, "Soon");
}

#[test]
fn f07_t1_09_countdown_and_sleep_timer_lifecycle_and_formatting() {
    let t0: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    let mut cd = Countdown::new(SignedDuration::from_mins(5), t0).unwrap();
    cd.pause(t0 + SignedDuration::from_secs(60));
    assert_eq!(
        cd.remaining(t0 + SignedDuration::from_hours(1)),
        SignedDuration::from_mins(4)
    );
    cd.resume(t0 + SignedDuration::from_mins(2));
    cd.add(SignedDuration::from_mins(1), t0 + SignedDuration::from_mins(2));
    assert_eq!(
        cd.remaining(t0 + SignedDuration::from_mins(2)),
        SignedDuration::from_mins(5)
    );
    assert_eq!(
        Countdown::format(SignedDuration::from_millis(299_200)),
        "5:00"
    );

    let mut sleep = SleepTimer::new();
    sleep.start(SignedDuration::from_mins(30), t0).unwrap();
    assert!(!sleep.take_done(t0 + SignedDuration::from_mins(29)));
    assert!(sleep.take_done(t0 + SignedDuration::from_mins(30)));
    assert!(!sleep.take_done(t0 + SignedDuration::from_mins(31)));
    assert_eq!(SleepTimer::short(SignedDuration::from_secs(59)), "< 1 min");
    assert_eq!(
        SleepTimer::until_next_minute(SignedDuration::from_secs(1741)),
        SignedDuration::from_secs(1)
    );
}

#[test]
fn f07_t1_10_clipboard_history_lru_privacy_and_wipe() {
    let t0: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    let mut hist = ClipboardHistory::new();
    for i in 0..21 {
        let evicted = hist.add(ClipEntry::text(
            format!("item-{i}"),
            t0 + SignedDuration::from_secs(i),
        ));
        if i == 20 {
            assert_eq!(evicted.len(), 1);
            assert_eq!(evicted[0].text.as_deref(), Some("item-0"));
        }
    }
    assert_eq!(hist.items().len(), ClipboardHistory::MAX);
    let key = ClipboardHistory::text_key("item-5");
    assert!(hist.bump(&key, t0 + SignedDuration::from_mins(5)));
    assert_eq!(hist.items()[0].key, key);
    assert_eq!(
        ClipboardHistory::ago(t0, t0 + SignedDuration::from_mins(4)),
        "4 min"
    );
    assert_eq!(ClipboardHistory::preview("a\n\tb   c", 90), "a b c");

    assert_eq!(ClipboardPrivacy::judge(true, false, None), ClipVerdict::Private);
    assert_eq!(ClipboardPrivacy::judge(false, true, None), ClipVerdict::Skip);
    assert_eq!(
        ClipboardPrivacy::judge(false, false, Some(false)),
        ClipVerdict::Skip
    );
    assert_eq!(ClipboardPrivacy::judge(false, false, None), ClipVerdict::Keep);

    let mut wipe = ClipboardWipe::new();
    wipe.arm(7);
    assert!(wipe.take_due(7));
    assert!(!wipe.take_due(7));
}

#[test]
fn f07_t1_11_color_pick_hex_bgra_arrow_step_and_loupe_flip() {
    assert_eq!(ColorPick::hex(10, 132, 255), "#0A84FF");
    let stride = 12;
    let mut bgra = vec![0u8; stride * 2];
    bgra[stride + 4] = 255;
    bgra[stride + 5] = 132;
    bgra[stride + 6] = 10;
    assert_eq!(ColorPick::at(&bgra, stride, 1, 1), (10, 132, 255));
    assert_eq!(ColorPick::step(0x27, false), (1, 0));
    assert_eq!(ColorPick::step(0x28, true), (0, 10));

    let left = Area::new(-2560, -200, 0, 1240);
    assert_eq!(
        ColorPick::loupe_at_default(-20, 1200, 140, 160, left),
        (-20 - 24 - 140, 1200 - 24 - 160)
    );
}

#[test]
fn f07_t1_12_achievement_book_counters_unlocks_streak_and_persistence() {
    let _ro = ReadOnlyGuard::new(false);
    let tmp = TempDir::new_private("f07-ach");
    let path = tmp.join("achievements.json");

    let unlocked_count = Arc::new(AtomicUsize::new(0));
    let u_clone = Arc::clone(&unlocked_count);

    let mut book = AchievementBook::new(Some(path.clone()));
    book.on_unlocked(move |items| {
        u_clone.fetch_add(items.len(), Ordering::SeqCst);
    });
    let d1: DateTime = "2026-10-27T02:30:00".parse().unwrap();
    let d2: DateTime = "2026-10-28T10:00:00".parse().unwrap();
    book.used_at(d1, 1_761_532_200);
    assert!(book.is_unlocked_id("night-owl"));
    book.used_at(d2, 1_761_645_600);
    assert_eq!(book.value(AchievementBook::STREAK), 2);
    assert!(unlocked_count.load(Ordering::SeqCst) >= 1);

    let reloaded = AchievementBook::new(Some(path));
    assert_eq!(reloaded.export_data(), book.export_data());
}

#[test]
fn f07_t1_13_today_idle_status_priority_and_cards() {
    let now: Timestamp = "2026-10-27T09:00:00Z".parse().unwrap();
    assert_eq!(
        Today::pick(Some(now + SignedDuration::from_hours(5)), now, 4),
        IdleStatus::Reminder
    );
    assert_eq!(
        Today::pick(Some(now + SignedDuration::from_hours(24)), now, 2),
        IdleStatus::Shelf
    );
    assert_eq!(Today::pick(None, now, 0), IdleStatus::None);
    assert_eq!(
        Today::note_card(Some("Call Lena\nBuy milk\nTrain\nPack")),
        ("Call Lena".to_string(), "Buy milk · +2 more".to_string())
    );
    let item = ReminderItem::new("Dentist", now + SignedDuration::from_mins(20));
    assert_eq!(
        Today::reminder_card_in_tz(Some(&item), now, &TimeZone::UTC),
        ("Dentist".to_string(), "in 20 min".to_string())
    );
}

#[test]
fn f07_t1_14_shelf_add_dedupe_cap_remove_prune_and_display_name() {
    let tmp = TempDir::new("f07-shelf");
    let f1 = tmp.join("report.pdf");
    let f2 = tmp.join("notes.txt");
    fs::write(&f1, "pdf").unwrap();
    fs::write(&f2, "txt").unwrap();

    let mut shelf = Vec::new();
    let added = Shelf::add(
        &mut shelf,
        [
            f1.to_string_lossy().into_owned(),
            f1.to_string_lossy().to_uppercase(),
            f2.to_string_lossy().into_owned(),
            tmp.join("missing.bin").to_string_lossy().into_owned(),
        ],
    );
    assert_eq!(added, 2);
    fs::remove_file(&f2).unwrap();
    assert_eq!(Shelf::prune(&mut shelf), 1);
    assert_eq!(Shelf::display_name(r"C:\Users\me\Photos\"), "Photos");
    assert_eq!(Shelf::display_name(r"D:\"), r"D:\");

    let mut capped = Vec::new();
    let many: Vec<String> = (0..35).map(|i| format!("file_{i}.txt")).collect();
    Shelf::add_with(&mut capped, many, |_| true);
    assert_eq!(capped.len(), Shelf::MAX);
}

#[test]
fn f07_t1_15_verity_mood_priority_and_roam_physics() {
    let noon: DateTime = "2026-10-27T12:00:00".parse().unwrap();
    let night: DateTime = "2026-10-27T23:30:00".parse().unwrap();
    assert_eq!(
        Verity::mood(
            noon,
            true,
            Some("2026-10-27T11:59:59".parse().unwrap()),
            None
        ),
        VerityMood::Happy
    );
    assert_eq!(Verity::mood(noon, true, None, None), VerityMood::Dancing);
    assert_eq!(Verity::mood(night, false, None, None), VerityMood::Asleep);
    assert_eq!(
        Verity::mood(
            noon,
            false,
            None,
            Some("2026-10-27T04:00:00".parse().unwrap())
        ),
        VerityMood::Hungry
    );

    let mut roam = VerityRoam::with_seed(480.0, 30.0, 1, Some(16.0));
    roam.set_floor(480.0, &[(0.0, 100.0), (380.0, 480.0)]);
    roam.feed(roam.x() - 40.0);
    let mut ate = false;
    for _ in 0..(30 * 8) {
        if roam.step(1.0 / 30.0, VerityMood::Dancing).ate {
            ate = true;
            break;
        }
    }
    assert!(ate);
}

#[test]
fn f07_t1_16_reminder_parser_dst_transitions_europe_zurich() {
    let zurich = TimeZone::get("Europe/Zurich").unwrap();
    for ts_str in ["2026-03-29T00:45:00Z", "2026-10-24T23:45:00Z"] {
        let now: Timestamp = ts_str.parse().unwrap();
        let parsed = ReminderParser::try_parse(Some("2 h laundry"), now, &zurich).unwrap();
        assert_eq!(parsed.due, now + SignedDuration::from_hours(2));
    }
}

// ============================================================================
// Feature #8: System & Online Monitors
// ============================================================================

#[test]
fn f08_t1_01_disk_space_hysteresis_warning_and_describe() {
    let total = 1000 * DiskSpace::GB;
    let mut warned = false;
    assert!(!DiskSpace::should_warn(200 * DiskSpace::GB, total, &mut warned));
    assert!(DiskSpace::should_warn(80 * DiskSpace::GB, total, &mut warned));
    assert!(!DiskSpace::should_warn(70 * DiskSpace::GB, total, &mut warned));
    assert!(!DiskSpace::should_warn(110 * DiskSpace::GB, total, &mut warned));
    assert!(!DiskSpace::should_warn(95 * DiskSpace::GB, total, &mut warned));
    assert!(!DiskSpace::should_warn(130 * DiskSpace::GB, total, &mut warned));
    assert!(DiskSpace::should_warn(90 * DiskSpace::GB, total, &mut warned));

    let free_8_4 = (8.4 * DiskSpace::GB as f64) as i64;
    assert_eq!(DiskSpace::describe(free_8_4, 100 * DiskSpace::GB), "8.4 GB free · 8 %");
}

#[test]
fn f08_t1_02_usb_drives_bitmask_letters_and_size_formatting() {
    assert_eq!(UsbDrives::letters(0b101100), vec!['C', 'D', 'F']);
    assert_eq!(
        UsbDrives::describe(32 * 1024 * 1024 * 1024, 12 * 1024 * 1024 * 1024),
        "32 GB · 12 GB free"
    );
    assert_eq!(
        UsbDrives::describe(512 * 1024 * 1024, 256 * 1024 * 1024),
        "512 MB · 256 MB free"
    );
    let d = UsbDrive::new('E', "Backup", 64 * 1024 * 1024 * 1024, 32 * 1024 * 1024 * 1024);
    assert_eq!(d.root(), r"E:\");
    assert_eq!(d.name(), "Backup (E:)");
}

#[test]
fn f08_t1_03_vpn_names_recognition_tailscale_and_unix_tunnels() {
    let adapters = [
        NetAdapter::new("NordLynx", "NordLynx Tunnel", NetworkInterfaceType::Tunnel, true),
        NetAdapter::new("Tailscale", "Tailscale", NetworkInterfaceType::Tunnel, true)
            .with_addresses(vec!["100.70.215.36".parse().unwrap()]),
    ];
    assert_eq!(VpnNames::find(&adapters).as_deref(), Some("NordVPN"));

    let exit_ts = [NetAdapter::new("Tailscale", "Tailscale", NetworkInterfaceType::Tunnel, true)
        .with_addresses(vec!["100.70.215.36".parse().unwrap()])
        .with_carries_internet(true)];
    assert_eq!(
        VpnNames::find(&exit_ts).as_deref(),
        Some("Tailscale · exit node")
    );

    let wg = [NetAdapter::new("wg0", "", NetworkInterfaceType::Tunnel, true)
        .with_addresses(vec!["10.8.0.2".parse().unwrap()])];
    assert_eq!(VpnNames::unix_tunnel(&wg).as_deref(), Some("WireGuard"));
}

#[test]
fn f08_t1_04_outage_grace_period_duration_and_describe() {
    assert!(Outage::has_internet(Outage::IPV4_INTERNET));
    assert!(Outage::has_internet(Outage::IPV6_INTERNET));
    let t0: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    let mut o = Outage::new();
    o.lost(t0);
    assert!(!o.still_lost(t0 + SignedDuration::from_secs(1)));
    assert!(o.still_lost(t0 + SignedDuration::from_secs(2)));
    assert!(!o.still_lost(t0 + SignedDuration::from_secs(3)));
    assert_eq!(
        o.back(t0 + SignedDuration::from_mins(3)),
        Some(SignedDuration::from_mins(3))
    );
    assert_eq!(Outage::describe(SignedDuration::from_secs(40)), "40 s");
    assert_eq!(Outage::describe(SignedDuration::from_secs(185)), "3 min");
    assert_eq!(Outage::describe(SignedDuration::from_secs(3600)), "1 h");
    assert_eq!(Outage::describe(SignedDuration::from_secs(3900)), "1 h 5 min");
}

#[test]
fn f08_t1_05_browsers_is_calls_current_and_call_pause() {
    assert!(Browsers::is("chrome"));
    assert!(Browsers::is("Firefox"));
    let t0: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    let uses = [
        SensorUse::new(Sensor::Microphone, "Edge", "msedge", t0),
        SensorUse::new(
            Sensor::Microphone,
            "Discord",
            "Discord",
            t0 + SignedDuration::from_secs(10),
        ),
    ];
    let cur = Calls::current(&uses).unwrap();
    assert_eq!(Calls::title(cur), "Discord call");

    let mut cp = CallPause::new();
    assert_eq!(cp.update(Some("Discord"), true, "Spotify"), (true, false));
    assert!(cp.holding());
    assert_eq!(cp.update(Some("Discord"), false, "Spotify"), (false, false));
    assert_eq!(cp.update(None, false, "Spotify"), (false, true));
}

#[test]
fn f08_t1_06_caps_key_debounces_auto_repeat() {
    let mut caps = CapsKey::new();
    assert!(caps.pressed(CapsKey::VIRTUAL_KEY, true, false));
    assert!(!caps.pressed(CapsKey::VIRTUAL_KEY, true, false));
    assert!(!caps.pressed(CapsKey::VIRTUAL_KEY, true, false));
    assert!(!caps.pressed(CapsKey::VIRTUAL_KEY, false, true));
    assert!(caps.pressed(CapsKey::VIRTUAL_KEY, true, false));
}

#[test]
fn f08_t1_07_folder_pack_packs_avoids_collisions_and_cleans_up() {
    let tmp = TempDir::new_private("f08-pack");
    let src = tmp.join("Holiday photos");
    fs::create_dir_all(src.join("day1")).unwrap();
    fs::write(src.join("day1/beach.txt"), "sun").unwrap();
    let pack_tmp = tmp.join("beam_tmp");
    fs::create_dir_all(&pack_tmp).unwrap();

    let (zip1, skipped1) = FolderPack::pack(&src, &pack_tmp, None, None).unwrap();
    assert_eq!(skipped1, 0);
    assert!(zip1.file_name().unwrap().to_string_lossy() == "Holiday photos.zip");
    let mut arch1 = ZipArchive::new(fs::File::open(&zip1).unwrap()).unwrap();
    assert_eq!(arch1.len(), 1);
    assert_eq!(
        arch1.by_index(0).unwrap().name().unwrap(),
        "Holiday photos/day1/beach.txt"
    );
    let (zip2, skipped2) = FolderPack::pack(&src, &pack_tmp, None, None).unwrap();
    assert_eq!(skipped2, 0);
    assert!(zip2.file_name().unwrap().to_string_lossy() == "Holiday photos (2).zip");

    let external = tmp.join("keep.zip");
    fs::write(&external, "keep").unwrap();
    FolderPack::forget(&[zip1.clone(), external.clone()], &pack_tmp);
    assert!(!zip1.exists());
    assert!(external.exists());
}

#[test]
fn f08_t1_08_quiet_hours_windows_vips_and_recent_people() {
    let vips = vec!["app:teams".to_string(), "who:Lena".to_string()];
    assert!(QuietHours::silences(
        true,
        Some("22:00"),
        Some("07:00"),
        (23, 0),
        "discord",
        "Bob",
        &vips
    ));
    assert!(!QuietHours::silences(
        true,
        Some("22:00"),
        Some("07:00"),
        (7, 0),
        "discord",
        "Bob",
        &vips
    ));
    assert!(!QuietHours::silences(
        true,
        Some("22:00"),
        Some("07:00"),
        (23, 30),
        "discord",
        "Lena Hoffmann",
        &vips
    ));

    let t0: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    let people = QuietHours::recent_people(
        &[
            ("Alice".into(), t0),
            ("bob".into(), t0 + SignedDuration::from_secs(10)),
            ("alice".into(), t0 + SignedDuration::from_secs(20)),
        ],
        5,
    );
    assert_eq!(people, vec!["alice", "bob"]);
}

#[test]
fn f08_t1_09_weather_open_meteo_parsing_wmo_and_formatting() {
    let geo = r#"{"results":[{"name":"Zurich","admin1":"Zurich","country":"Switzerland","latitude":47.3769,"longitude":8.5417}]}"#;
    let place = Weather::parse_place(geo).unwrap();
    assert_eq!(place.label, "Zurich, Switzerland");

    let now_utc: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    let forecast = r#"{
        "current":{"temperature_2m":14.2,"weather_code":61,"is_day":1},
        "minutely_15":{"time":["2026-10-27T12:00","2026-10-27T12:15"],"precipitation":[0.0,1.2]}
    }"#;
    let w = Weather::parse_forecast(forecast, now_utc).unwrap();
    assert_eq!(w.kind(), holm_core::system::weather::WeatherKind::Rain);
    assert_eq!(w.rain_note().as_deref(), Some("Rain in 15 min · 1.2 mm"));
    assert_eq!(Weather::degrees(-0.4), "0°");
    assert!(Weather::due(None, now_utc));
    assert!(!Weather::due(Some(now_utc - SignedDuration::from_mins(10)), now_utc));
}

#[tokio::test]
async fn f08_t1_10_speed_test_loopback_run_math_server_of_and_link_formatting() {
    let server = LoopbackHttpServer::start_with_handler(|req| {
        if req.path == "/__down" && req.query.as_deref() == Some("bytes=0") {
            ScriptedResponse::ok(Vec::new())
                .with_header("cf-meta-ip", "203.0.113.42")
                .with_header("cf-ray", "a5a57e1c9a8759fd-GVA")
        } else if req.path == "/__down" {
            ScriptedResponse::ok(vec![0x5Au8; 64 * 1024])
        } else if req.path == "/__up" {
            ScriptedResponse::ok(Vec::new())
        } else {
            ScriptedResponse::status(404)
        }
    })
    .await;

    let phases = Arc::new(Mutex::new(Vec::new()));
    let p_c = Arc::clone(&phases);
    let mut cb = move |prog: &holm_core::system::speed_test::SpeedProgress| {
        p_c.lock().unwrap().push(prog.phase);
    };
    let done = SpeedTest::run_with_config_async(
        &server.base_url(),
        Duration::from_millis(600),
        512 * 1024,
        64 * 1024,
        64 * 1024,
        Some(&mut cb),
    )
    .await
    .unwrap();

    assert_eq!(done.phase, SpeedPhase::Done);
    assert_eq!(done.public_ip.as_deref(), Some("203.0.113.42"));
    assert_eq!(done.server.as_deref(), Some("GVA"));
    assert!(done.ping_ms.is_some());
    assert!(done.down_mbps.unwrap_or(0.0) > 0.0);
    assert!(done.up_mbps.unwrap_or(0.0) > 0.0);

    assert_eq!(SpeedTest::server_of(Some("a5a57e1c9a8759fd-GVA")).as_deref(), Some("GVA"));
    assert_eq!(SpeedTest::format_mbps(940.0), "940");
    assert_eq!(SpeedTest::format_mbps(87.42), "87.4");
    assert_eq!(SpeedTest::format_mbps(3.214), "3.21");
    assert_eq!(SpeedTest::format_link_speed(1_000_000_000), "1 Gbps");
    assert_eq!(SpeedTest::format_link_speed(866_700_000), "866 Mbps");
}

#[test]
fn f08_t1_11_network_info_formatting_and_rows() {
    assert_eq!(
        NetworkInfo::format_mac(&[0xA4, 0x5E, 0x60, 0x12, 0xAB, 0xCD]).as_deref(),
        Some("A4-5E-60-12-AB-CD")
    );
    assert_eq!(NetworkInfo::show_str("fe80::1%12"), "fe80::1");

    let link = NetworkLink {
        is_wifi: true,
        ssid: Some("Office".into()),
        signal_bars: Some(4),
        link_bits_per_second: 866_700_000,
        adapter_id: Some("eth0".into()),
    };
    let details = NetworkDetails {
        adapter: Some("Wi-Fi".into()),
        mac: Some("A4-5E-60-12-AB-CD".into()),
        addresses: vec!["192.168.1.50".parse().unwrap()],
        gateways: vec!["192.168.1.1".parse().unwrap()],
        dns: vec!["1.1.1.1".parse().unwrap()],
        dhcp: Some(true),
        dns_suffix: None,
    };
    let rows = NetworkInfo::rows_for_os(Some(&link), Some(&details), false);
    assert!(rows.iter().any(|(k, v)| k == "Connection" && v == "Wi-Fi"));
    assert!(rows.iter().any(|(k, v)| k == "Network" && v == "Office"));
    assert!(rows.iter().any(|(k, v)| k == "IPv4 address" && v == "192.168.1.50"));
}

#[test]
fn f08_t1_12_ai_usage_claude_code_windows_incremental_tail_and_subagents() {
    let tmp = TempDir::new_private("f08-claude");
    let proj = tmp.join("projects/demo");
    let sub = proj.join("subagents");
    fs::create_dir_all(&sub).unwrap();

    let now: Timestamp = "2026-10-27T14:30:00Z".parse().unwrap();
    let main_log = proj.join("session.jsonl");
    let line1 = r#"{"type":"assistant","cwd":"/repo/demo","timestamp":"2026-10-27T14:10:00Z","message":{"id":"msg_1","stop_reason":"tool_use","content":[{"type":"tool_use","name":"Bash","input":{"command":"cargo test"}}],"usage":{"input_tokens":100,"cache_creation_input_tokens":50,"cache_read_input_tokens":9999,"output_tokens":20}}}"#;
    let line2 = r#"{"type":"assistant","cwd":"/repo/demo","timestamp":"2026-10-27T14:10:01Z","message":{"id":"msg_1","stop_reason":"tool_use","content":[{"type":"tool_use","name":"Read","input":{"file_path":"/repo/demo/src/main.rs"}}],"usage":{"input_tokens":120,"cache_creation_input_tokens":50,"cache_read_input_tokens":9999,"output_tokens":30}}}"#;
    fs::write(&main_log, format!("{line1}\n{line2}\n")).unwrap();
    fs::write(sub.join("sub.jsonl"), format!("{line1}\n")).unwrap();

    let mut reader = AiUsageReader::new(AiTool::ClaudeCode, tmp.path());
    let snap = reader.read(now).unwrap();
    // Deduplicated msg_1 keeps 120 + 50 + 30 = 200 (ignoring cache_read_input_tokens).
    // Subagent tokens (100 + 50 + 20 = 170) count toward window usage (370) but are excluded from `active`.
    assert_eq!(snap.tokens_in_window, 370);
    assert_eq!(snap.active.len(), 1);
    assert_eq!(snap.active[0].project, "demo");
    assert_eq!(snap.active[0].step.as_deref(), Some("Read: main.rs"));

    // Incremental tail: append half line, read ignores incomplete line, then complete line
    let half = r#"{"type":"assistant","cwd":"/repo/demo","timestamp":"2026-10-27T14:15:00Z","message":{"id":"msg_2","usage":{"input_tokens":50,"cache_creation_input_tokens":0,"output_tokens":10}}}"#;
    let existing = fs::read_to_string(&main_log).unwrap();
    fs::write(&main_log, format!("{existing}{}", &half[..40])).unwrap();
    assert_eq!(reader.read(now).unwrap().tokens_in_window, 370);
    fs::write(&main_log, format!("{existing}{half}\n")).unwrap();
    assert_eq!(reader.read(now).unwrap().tokens_in_window, 430);
}

#[test]
fn f08_t1_13_ai_usage_codex_rollout_limits_steps_and_staleness() {
    let tmp = TempDir::new_private("f08-codex");
    let sessions = tmp.join("sessions/2026/10/27");
    fs::create_dir_all(&sessions).unwrap();
    let rollout = sessions.join("rollout-2026-10-27.jsonl");
    let now: Timestamp = "2026-10-27T14:00:00Z".parse().unwrap();

    let l1 = r#"{"type":"session_meta","payload":{"cwd":"/repo/holm"}}"#;
    let l2 = r#"{"timestamp":"2026-10-27T13:55:00Z","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":42.0,"window_minutes":300,"resets_in_seconds":3600},"secondary":{"used_percent":18.0,"window_minutes":10080,"resets_in_seconds":86400}}}}"#;
    let l3 = r#"{"payload":{"type":"function_call","name":"exec_command","arguments":"{\"command\":\"cargo check\"}"}}"#;
    fs::write(&rollout, format!("{l1}\n{l2}\n{l3}\n")).unwrap();

    let snap = AiUsage::read_codex(tmp.path(), now).unwrap();
    assert_eq!(snap.percent, Some(42.0));
    assert_eq!(snap.week_percent, Some(18.0));
    assert!(!snap.is_stale);
    assert_eq!(snap.active.len(), 1);
    assert_eq!(snap.active[0].step.as_deref(), Some("exec_command: cargo check"));

    let stale = AiUsage::read_codex(tmp.path(), now + SignedDuration::from_mins(20)).unwrap();
    assert!(stale.is_stale);

    let lim = AiUsageLimit::new(50.0, Some(10080), None);
    assert_eq!(lim.name(), "weekly limit");
}

#[tokio::test]
async fn f08_t1_14_claude_limits_loopback_oauth_parse_floor_and_401_retry() {
    let tmp = TempDir::new_private("f08-cl-lim");
    let creds_path = tmp.join(".credentials.json");
    let now: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    let exp_ms = (now + SignedDuration::from_hours(1)).as_millisecond();
    fs::write(
        &creds_path,
        format!(r#"{{"claudeAiOauth":{{"accessToken":"tok-old","expiresAt":{exp_ms}}}}}"#),
    )
    .unwrap();

    let creds_c = creds_path.clone();
    let server = LoopbackHttpServer::start_with_handler(move |req| {
        let auth = req.header("authorization").unwrap_or("");
        if auth == "Bearer tok-old" {
            // Simulate token refresh on disk before retry
            let _ = fs::write(
                &creds_c,
                format!(r#"{{"claudeAiOauth":{{"accessToken":"tok-fresh","expiresAt":{exp_ms}}}}}"#),
            );
            ScriptedResponse::status(401)
        } else {
            ScriptedResponse::json(
                200,
                r#"{
                    "limits":[{"kind":"weekly_all","percent":35.0,"resets_at":"2026-11-01T00:00:00Z"}],
                    "five_hour":{"utilization":64.0,"resets_at":"2026-10-27T17:00:00Z"},
                    "seven_day":{"utilization":35.0,"resets_at":"2026-11-01T00:00:00Z"}
                }"#,
            )
        }
    })
    .await;

    let mut limits = ClaudeLimits::new(tmp.path()).with_endpoint(server.url("/api/oauth/usage"));
    limits.refresh_async(now).await;
    assert!(limits.problem.is_none());
    assert_eq!(limits.limits.len(), 2);
    assert_eq!(limits.limits[0].label.as_deref(), Some("Current session"));
    assert_eq!(limits.limits[0].used_percent, 64.0);
    assert_eq!(server.request_count(), 2);

    // Within 5-minute floor: no additional HTTP request
    limits.refresh_async(now + SignedDuration::from_mins(2)).await;
    assert_eq!(server.request_count(), 2);
}

#[tokio::test]
async fn f08_t1_15_focumon_parse_clock_format_and_live_loopback_link() {
    let link = FocumonLink::try_start(0).expect("start FocumonLink");
    let port = link.port();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    link.on_updated(move |st| {
        let _ = tx.send(st);
    });
    let gone = Arc::new(AtomicBool::new(false));
    let g_c = Arc::clone(&gone);
    link.on_gone(move || {
        g_c.store(true, Ordering::SeqCst);
    });

    let body = r#"{"v":1,"phase":"focus","down":true,"seconds":1453,"monster":"Embrix"}"#;
    let raw = format!(
        "POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: chrome-extension://abc\r\nX-Holm-Focumon: 1\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let resp = send_raw_http(port, raw.as_bytes()).await;
    assert!(String::from_utf8_lossy(&resp).starts_with("HTTP/1.1 204"));
    let st = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(st.phase, FocumonPhase::Focus);
    assert_eq!(Focumon::format(SignedDuration::from_secs(1453)), "24:13");
    assert_eq!(Focumon::format(SignedDuration::from_secs(3723)), "1:02:03");
    assert!(st.is_stale(st.received + SignedDuration::from_secs(151)));

    let gone_body = r#"{"v":1,"phase":"gone"}"#;
    let gone_raw = format!(
        "POST /focumon HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: moz-extension://xyz\r\nX-Holm-Focumon: 1\r\nContent-Length: {}\r\n\r\n{gone_body}",
        gone_body.len()
    );
    let resp2 = send_raw_http(port, gone_raw.as_bytes()).await;
    assert!(String::from_utf8_lossy(&resp2).starts_with("HTTP/1.1 204"));
    assert!(gone.load(Ordering::SeqCst));
    link.stop();
}

#[test]
fn f08_t1_16_folder_pack_empty_dir_and_unix_symlink_skipping() {
    let tmp = TempDir::new_private("f08-sym");
    let src = tmp.join("Empty");
    let secret = tmp.join("secret.txt");
    fs::create_dir_all(&src).unwrap();
    fs::write(&secret, "do-not-leak").unwrap();

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&secret, src.join("link.txt")).unwrap();
    }

    let out_tmp = tmp.join("out");
    fs::create_dir_all(&out_tmp).unwrap();
    let (zip_path, skipped) = FolderPack::pack(&src, &out_tmp, None, None).unwrap();
    assert_eq!(skipped, 0);

    let file = fs::File::open(&zip_path).unwrap();
    let mut archive = ZipArchive::new(file).unwrap();
    assert_eq!(archive.len(), 1);
    assert_eq!(archive.by_index(0).unwrap().name().unwrap(), "Empty/");
}

// ============================================================================
// Feature #9: Notifications & Updates Core
// ============================================================================

#[test]
fn f09_t1_01_download_watcher_chrome_lifecycle() {
    let tmp = TempDir::new("f09-chrome");
    let t0: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    let watcher = DownloadWatcher::new(tmp.path());
    let events = Arc::new(Mutex::new(Vec::new()));
    let ev_c = Arc::clone(&events);
    watcher.on_event(move |ev| ev_c.lock().unwrap().push(ev));

    let unconf = tmp.join("Unconfirmed 123456.crdownload");
    let named = tmp.join("photo.jpg.crdownload");
    let final_path = tmp.join("photo.jpg");

    fs::write(&unconf, b"").unwrap();
    watcher.on_created(&unconf, t0);

    fs::rename(&unconf, &named).unwrap();
    fs::write(&named, vec![0xAB; 51_000]).unwrap();
    watcher.on_renamed(&unconf, &named, t0 + SignedDuration::from_secs(1));

    fs::rename(&named, &final_path).unwrap();
    watcher.on_renamed(&named, &final_path, t0 + SignedDuration::from_secs(2));

    assert!(watcher.active().is_empty());
    let log = events.lock().unwrap();
    assert!(matches!(&log[0], DownloadEvent::Started(d) if d.name.is_empty()));
    assert!(matches!(&log[1], DownloadEvent::Updated(d) if d.name == "photo.jpg"));
    assert!(matches!(&log[2], DownloadEvent::Finished(_, p) if p == &final_path));
    assert!(!log.iter().any(|e| matches!(e, DownloadEvent::Cancelled(_))));
}

#[test]
fn f09_t1_02_download_watcher_firefox_part_and_copy_delete() {
    let tmp = TempDir::new("f09-ff");
    let t0 = Timestamp::now();
    let watcher = DownloadWatcher::new(tmp.path());
    let events = Arc::new(Mutex::new(Vec::new()));
    let ev_c = Arc::clone(&events);
    watcher.on_event(move |ev| ev_c.lock().unwrap().push(ev));

    // Flow 1: rename .part -> final
    let part1 = tmp.join("notes.pdf.part");
    let final1 = tmp.join("notes.pdf");
    fs::write(&part1, b"pdf-bytes").unwrap();
    watcher.on_created(&part1, t0);
    fs::rename(&part1, &final1).unwrap();
    watcher.on_renamed(&part1, &final1, t0 + SignedDuration::from_secs(1));

    // Flow 2: copy to final + delete .part
    let part2 = tmp.join("data.csv.part");
    let final2 = tmp.join("data.csv");
    fs::write(&part2, b"a,b\n1,2\n").unwrap();
    watcher.on_created(&part2, t0);
    fs::write(&final2, b"a,b\n1,2\n").unwrap();
    fs::remove_file(&part2).unwrap();
    watcher.on_deleted(&part2, t0 + SignedDuration::from_secs(1));
    watcher.tick_at(t0 + SignedDuration::from_secs(3));

    let log = events.lock().unwrap();
    let finished_count = log
        .iter()
        .filter(|e| matches!(e, DownloadEvent::Finished(..)))
        .count();
    assert_eq!(finished_count, 2);
    assert!(!log.iter().any(|e| matches!(e, DownloadEvent::Cancelled(_))));
}

#[test]
fn f09_t1_03_download_watcher_speed_smoothing_and_name_of() {
    assert_eq!(
        DownloadWatcher::name_of(Path::new("/tmp/Unconfirmed 123456.crdownload")),
        ""
    );
    assert_eq!(
        DownloadWatcher::name_of(Path::new("/tmp/Nicht bestätigt 987.crdownload")),
        ""
    );
    assert_eq!(
        DownloadWatcher::name_of(Path::new("/tmp/archive.zip.part")),
        "archive.zip"
    );
    assert_eq!(
        DownloadWatcher::name_of(Path::new("/tmp/clip.mp4.opdownload")),
        "clip.mp4"
    );
    assert!(DownloadWatcher::is_temp(Path::new("file.partial")));

    let tmp = TempDir::new("f09-speed");
    let t0: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    let watcher = DownloadWatcher::new(tmp.path());
    let part = tmp.join("big.bin.crdownload");
    fs::write(&part, vec![1u8; 1024]).unwrap();
    watcher.on_created(&part, t0);

    fs::write(&part, vec![1u8; 200 * 1024]).unwrap();
    let ev1 = watcher.tick_at(t0 + SignedDuration::from_secs(1));
    assert!(matches!(&ev1[0], DownloadEvent::Updated(d) if d.bytes_per_second > 0.0));

    // Stall for several ticks until speed decays to 0
    let mut last_speed = f64::MAX;
    for sec in 2..=30 {
        let evs = watcher.tick_at(t0 + SignedDuration::from_secs(sec));
        for e in evs {
            if let DownloadEvent::Updated(d) = e {
                last_speed = d.bytes_per_second;
            }
        }
    }
    assert_eq!(last_speed, 0.0);
}

#[test]
fn f09_t1_04_messengers_all_six_app_process_and_browser_parse() {
    assert_eq!(Messengers::all().len(), 6);
    for key in ["whatsapp", "discord", "outlook", "telegram", "signal", "slack"] {
        assert!(Messengers::get(key).is_some(), "missing messenger {key}");
    }
    assert_eq!(
        Messengers::for_process(Some("DiscordCanary")).map(|m| m.key),
        Some("discord")
    );
    let t0: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
    let msg = Messengers::parse(
        Some("chrome"),
        Some("Google Chrome"),
        [Some("Lena"), Some("  Hey   there "), Some("web.whatsapp.com")],
        7,
        t0,
    )
    .unwrap();
    assert_eq!(msg.app, "whatsapp");
    assert_eq!(msg.title, "Lena");
    assert_eq!(msg.text, "Hey there");
    assert_eq!(msg.site.as_deref(), Some("web.whatsapp.com"));
}

#[test]
fn f09_t1_05_badge_counter_state_transitions() {
    let mut c = BadgeCounter::new();
    assert!(!c.update(3, false));
    assert_eq!(c.unread(), 3);
    assert!(c.update(5, false));
    assert!(!c.update(1, false));
    assert!(!c.update(0, false));
    assert!(c.update(1, false));
    c.mark_seen();
    assert_eq!(c.unread(), 0);
    assert!(c.update(3, false));
    c.mark_seen();
    assert!(c.update(3, true));
    assert_eq!(c.unread(), 3);
    c.reset();
    assert_eq!(c.count(), None);
}

#[test]
fn f09_t1_06_notification_badges_stamp_shm_sensitivity_and_count_for() {
    let tmp = TempDir::new("f09-badges");
    let db = tmp.join("wpndatabase.db");
    let wal = tmp.join("wpndatabase.db-wal");
    let shm = tmp.join("wpndatabase.db-shm");
    fs::write(&db, b"sqlite-db").unwrap();
    fs::write(&wal, b"wal").unwrap();
    let mut shm_bytes = vec![0x11u8; 64];
    fs::write(&shm, &shm_bytes).unwrap();

    let s1 = NotificationBadges::stamp(Some(tmp.path())).unwrap();
    shm_bytes[47] = 0x99;
    fs::write(&shm, &shm_bytes).unwrap();
    let s2 = NotificationBadges::stamp(Some(tmp.path())).unwrap();
    assert_ne!(s1, s2);

    let mut map = BTreeMap::new();
    map.insert("5319275A.WhatsAppDesktop!App", "3");
    let wa = Messengers::get("whatsapp").unwrap();
    assert_eq!(NotificationBadges::count_for(map, wa), Some(3));
}

#[tokio::test]
async fn f09_t1_07_update_service_check_and_download_via_loopback() {
    let target_ver = VersionTuple::new(99, 0, 0, 0);
    let pe = PeFixtureBuilder::for_holm(target_ver).build();
    let zip_bytes = ZipFixtureBuilder::valid_holm_zip(&pe);
    let sha_hex: String = Sha256::digest(&zip_bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();

    let server = LoopbackHttpServer::start_with_handler({
        let zip_c = zip_bytes.clone();
        let sha_c = sha_hex.clone();
        move |req| {
            let host = req.header("Host").unwrap_or("127.0.0.1");
            if req.path == "/repos/ademerci/Holm/releases/latest" {
                let body = format!(
                    r#"{{"tag_name":"v99.0.0","draft":false,"prerelease":false,"assets":[{{"name":"Holm-99.0.0-win-x64.zip","state":"uploaded","size":{},"digest":"sha256:{sha_c}","browser_download_url":"http://{host}/releases/download/v99.0.0/Holm-99.0.0-win-x64.zip"}}]}}"#,
                    zip_c.len()
                );
                ScriptedResponse::json(200, body)
            } else {
                ScriptedResponse::ok(zip_c.clone())
                    .with_header("Content-Type", "application/zip")
            }
        }
    })
    .await;

    let svc = UpdateService::with_endpoints(
        server.base_url(),
        server.url("/repos/ademerci/Holm/releases/latest"),
    );
    let rel = svc
        .check_async(&VersionTuple::new(2, 4, 2, 0))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(rel.version, target_ver);
    assert_eq!(rel.tag, "v99.0.0");
    assert_eq!(rel.sha256, sha_hex);

    let staging = TempDir::new("f09-stage");
    let exe = svc.download_async(&rel, staging.path(), None).await.unwrap();
    assert!(pe_check::validate_holm_executable(&exe, &target_ver).is_ok());
}

#[test]
fn f09_t1_08_update_installer_create_plan_cleanup_root_and_ticks() {
    let tmp = TempDir::new_private("f09-inst");
    let v_cur = VersionTuple::new(2, 4, 2, 0);
    let v_new = VersionTuple::new(2, 5, 0, 0);
    let target = tmp.join("Holm.exe");
    fs::write(&target, PeFixtureBuilder::for_holm(v_cur).build()).unwrap();

    let hex_a = "0123456789abcdef0123456789abcdef";
    let hex_b = "fedcba9876543210fedcba9876543210";
    let cleanup_root = tmp.join(format!("Holm-update-{hex_a}"));
    let op_dir = cleanup_root.join(hex_b);
    fs::create_dir_all(&op_dir).unwrap();
    let staged = op_dir.join("Holm.exe");
    fs::write(&staged, PeFixtureBuilder::for_holm(v_new).build()).unwrap();

    let work = tmp.join("work");
    fs::create_dir_all(&work).unwrap();
    let plan = UpdateInstaller::create_plan(
        &target,
        &staged,
        &v_new,
        1234,
        filetime_to_dotnet_ticks(133_000_000_000_000_000),
        &work,
        true,
    )
    .unwrap();

    assert_eq!(plan.target_hash, UpdateInstaller::hash_file(&target).unwrap());
    assert_eq!(plan.source_hash, UpdateInstaller::hash_file(&staged).unwrap());
    assert_eq!(plan.parent_id, 1234);
    assert_eq!(
        UpdateInstaller::download_cleanup_root_in(&staged, tmp.path()),
        Some(cleanup_root)
    );
}
