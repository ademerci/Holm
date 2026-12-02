//! Tier 2 (Boundary / Corner / Negative) opaque-box E2E tests for Features #16–#20
//! (`holm-platform`, `holm-platform-linux`, `holm-platform-windows`, `holm-ui`).
//!
//! Structured with per-feature submodules (`f16`..`f20`) so `E2E-M4b` can cleanly
//! append `mod f21` and `mod f22` at the bottom once `M5` lands.

// ============================================================================
// Feature #16 — `holm-platform` Traits & `UnixIdentityPlatform` (Tier 2)
// ============================================================================
pub mod f16 {
    use std::fs;
    use std::sync::Arc;

    use holm_platform::{IdentityError, IdentityPlatform, UnixIdentityPlatform};
    use holm_tests::TempDir;

    #[test]
    fn f16_t2_01_wrong_aad_entropy_tampered_tag_bad_version_and_short_blob_rejected() {
        let tmp = TempDir::new_private("f16-t2-01");
        let id = UnixIdentityPlatform::new(tmp.join("vault"));
        let sealed = id
            .protect(b"sensitive-session-secret", b"WinNotch friends key")
            .expect("protect");

        // 1. Wrong AAD entropy
        assert!(matches!(
            id.unprotect(&sealed, b"Holm account"),
            Err(IdentityError::Crypto(_))
        ));

        // 2. Flip 1 bit in tag (bytes 13..29)
        let mut bad_tag = sealed.clone();
        bad_tag[15] ^= 0x80;
        assert!(matches!(
            id.unprotect(&bad_tag, b"WinNotch friends key"),
            Err(IdentityError::Crypto(_))
        ));

        // 3. Flip 1 bit in ciphertext
        let mut bad_ct = sealed.clone();
        bad_ct[29] ^= 0x01;
        assert!(matches!(
            id.unprotect(&bad_ct, b"WinNotch friends key"),
            Err(IdentityError::Crypto(_))
        ));

        // 4. Unsupported envelope version byte
        let mut bad_ver = sealed.clone();
        bad_ver[0] = 0x02;
        assert!(matches!(
            id.unprotect(&bad_ver, b"WinNotch friends key"),
            Err(IdentityError::Crypto(_))
        ));

        // 5. Truncated envelope (< 29 bytes)
        assert!(matches!(
            id.unprotect(&sealed[..28], b"WinNotch friends key"),
            Err(IdentityError::Crypto(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn f16_t2_02_unix_identity_rejects_symlink_key_file_and_symlink_dir() {
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::fs::symlink;

        // (a) Symlink secret.key -> other_file
        let tmp_a = TempDir::new_private("f16-t2-02a");
        let vault_a = tmp_a.join("vault");
        fs::create_dir_all(&vault_a).unwrap();
        fs::set_permissions(&vault_a, fs::Permissions::from_mode(0o700)).unwrap();
        let target_key = tmp_a.join("other.key");
        fs::write(&target_key, [0x42u8; 32]).unwrap();
        fs::set_permissions(&target_key, fs::Permissions::from_mode(0o600)).unwrap();
        symlink(&target_key, vault_a.join("secret.key")).expect("symlink secret.key");

        let id_a = UnixIdentityPlatform::new(&vault_a);
        let err_p = id_a.protect(b"abc", b"e").unwrap_err().to_string().to_lowercase();
        assert!(err_p.contains("symlink"), "unexpected error: {err_p}");
        let err_u = id_a
            .unprotect(&[0x01u8; 32], b"e")
            .unwrap_err()
            .to_string()
            .to_lowercase();
        assert!(err_u.contains("symlink"), "unexpected error: {err_u}");

        // (b) Symlink parent dir
        let tmp_b = TempDir::new_private("f16-t2-02b");
        let real_dir = tmp_b.join("real");
        fs::create_dir_all(&real_dir).unwrap();
        let link_dir = tmp_b.join("link");
        symlink(&real_dir, &link_dir).expect("symlink dir");

        let id_b = UnixIdentityPlatform::new(&link_dir);
        let err_dir = id_b.protect(b"abc", b"e").unwrap_err().to_string().to_lowercase();
        assert!(err_dir.contains("symlink"), "unexpected error: {err_dir}");
    }

    #[cfg(unix)]
    #[test]
    fn f16_t2_03_unix_identity_rejects_broad_permissions_on_secret_key() {
        use std::os::unix::fs::PermissionsExt;

        for bad_mode in [0o644u32, 0o640u32] {
            let tmp = TempDir::new_private("f16-t2-03");
            let vault = tmp.join("vault");
            fs::create_dir_all(&vault).unwrap();
            fs::set_permissions(&vault, fs::Permissions::from_mode(0o700)).unwrap();
            let key_path = vault.join("secret.key");
            fs::write(&key_path, [0x7Au8; 32]).unwrap();
            fs::set_permissions(&key_path, fs::Permissions::from_mode(bad_mode)).unwrap();

            let id = UnixIdentityPlatform::new(&vault);
            let err_p = id.protect(b"abc", b"e").unwrap_err().to_string().to_lowercase();
            assert!(
                err_p.contains("permissions"),
                "mode {bad_mode:o} protect err: {err_p}"
            );
            let err_u = id
                .unprotect(&[0x01u8; 32], b"e")
                .unwrap_err()
                .to_string()
                .to_lowercase();
            assert!(
                err_u.contains("permissions"),
                "mode {bad_mode:o} unprotect err: {err_u}"
            );
        }
    }

    #[test]
    fn f16_t2_04_unix_identity_rejects_missing_key_on_unprotect_and_invalid_key_lengths() {
        // (a) Empty folder: unprotect fails and does NOT create secret.key
        let tmp_empty = TempDir::new_private("f16-t2-04a");
        let vault_empty = tmp_empty.join("vault");
        let id_empty = UnixIdentityPlatform::new(&vault_empty);
        assert!(id_empty.unprotect(&[0x01u8; 32], b"e").is_err());
        assert!(!vault_empty.join("secret.key").exists());

        // (b) 31-byte and 33-byte secret.key
        for bad_len in [31usize, 33usize] {
            let tmp = TempDir::new_private("f16-t2-04b");
            let vault = tmp.join("vault");
            fs::create_dir_all(&vault).unwrap();
            let key_path = vault.join("secret.key");
            fs::write(&key_path, vec![0x33u8; bad_len]).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&vault, fs::Permissions::from_mode(0o700)).unwrap();
                fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600)).unwrap();
            }
            let id = UnixIdentityPlatform::new(&vault);
            assert!(id.protect(b"hello", b"e").is_err());
            assert!(id.unprotect(&[0x01u8; 32], b"e").is_err());
        }
    }

    #[test]
    fn f16_t2_05_unix_identity_concurrent_protect_key_creation_race() {
        let tmp = TempDir::new_private("f16-t2-05");
        let vault = tmp.join("vault");
        let id = Arc::new(UnixIdentityPlatform::new(&vault));
        let barrier = Arc::new(std::sync::Barrier::new(8));

        let mut handles = Vec::with_capacity(8);
        for i in 0..8usize {
            let id_c = Arc::clone(&id);
            let bar = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                bar.wait();
                let msg = format!("worker-msg-{i}");
                let sealed = id_c
                    .protect(msg.as_bytes(), b"WinNotch friends key")
                    .expect("concurrent protect");
                (msg, sealed)
            }));
        }

        let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        for (msg, sealed) in results {
            let plain = id
                .unprotect(&sealed, b"WinNotch friends key")
                .expect("decrypt concurrent ciphertext");
            assert_eq!(plain, msg.as_bytes());
        }

        let files: Vec<_> = fs::read_dir(&vault)
            .expect("read vault dir")
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(files, vec!["secret.key".to_string()]);
    }

    #[test]
    fn f16_t2_06_unix_identity_empty_plaintext_29_byte_envelope() {
        let tmp = TempDir::new_private("f16-t2-06");
        let id = UnixIdentityPlatform::new(tmp.join("vault"));
        let sealed = id.protect(&[], b"WinNotch friends key").expect("protect empty");
        assert_eq!(sealed.len(), 29);
        assert_eq!(sealed[0], 0x01);
        let recovered = id
            .unprotect(&sealed, b"WinNotch friends key")
            .expect("unprotect empty");
        assert!(recovered.is_empty());
    }
}

// ============================================================================
// Feature #17 — `holm-platform-linux` Backend (Tier 2)
// ============================================================================
#[cfg(target_os = "linux")]
pub mod f17 {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::Path;
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::time::Duration;

    use holm_platform::{
        NativeWindow, NotificationAccess, NotificationsPlatform, PowerPlatform, ScreenPlatform,
    };
    use holm_platform_linux::bus::Bus;
    use holm_platform_linux::media::Clock;
    use holm_platform_linux::{
        LinuxAppVolumePlatform, LinuxMediaPlatform, LinuxNotchWindowPlatform,
        LinuxNotificationsPlatform, LinuxPlatformServices, LinuxPowerPlatform,
        LinuxRemovableDrivesPlatform, LinuxScreenPlatform, LinuxShellPlatform,
    };
    use holm_tests::{EnvVarGuard, TempDir};

    fn write_sysfs_node(root: &Path, name: &str, entries: &[(&str, &str)]) {
        let dir = root.join(name);
        fs::create_dir_all(&dir).expect("create sysfs node");
        for (k, v) in entries {
            fs::write(dir.join(k), format!("{v}\n")).expect("write sysfs entry");
        }
    }

    #[test]
    fn f17_t2_01_device_scoped_batteries_and_mains_only_desktop_ignored() {
        let dir = TempDir::new("f17-t2-01");
        write_sysfs_node(dir.path(), "AC", &[("type", "Mains"), ("online", "1")]);
        write_sysfs_node(
            dir.path(),
            "hidpp_battery_0",
            &[("type", "Battery"), ("scope", "Device"), ("capacity", "12")],
        );

        let p1 = LinuxPowerPlatform::with_folder(dir.path(), Bus::custom(None)).read();
        assert!(!p1.has_battery, "Device-scoped mouse battery must be ignored");

        write_sysfs_node(
            dir.path(),
            "BAT0",
            &[
                ("type", "Battery"),
                ("scope", "System"),
                ("capacity", "80"),
                ("status", "Discharging"),
            ],
        );
        let p2 = LinuxPowerPlatform::with_folder(dir.path(), Bus::custom(None)).read();
        assert!(p2.has_battery);
        assert_eq!(p2.percent, 80);
    }

    #[tokio::test]
    async fn f17_t2_02_mpris_cover_art_security_and_3s_retry_cooldown() {
        struct MockClock(AtomicI64);
        impl Clock for MockClock {
            fn now_millis(&self) -> i64 {
                self.0.load(Ordering::SeqCst)
            }
        }

        let dir = TempDir::new("f17-t2-02");
        let real = dir.join("real.png");
        fs::write(&real, b"png-bytes").unwrap();
        let sym = dir.join("sym.png");
        symlink(&real, &sym).unwrap();
        let sym_url = format!("file://{}", sym.display());
        assert!(LinuxMediaPlatform::load_cover_async(&sym_url).await.is_none());

        // FIFO pipe (non-regular file) must be rejected without hanging
        let fifo = dir.join("cover.fifo");
        let mk = Command::new("mkfifo").arg(&fifo).status();
        if let Ok(st) = mk
            && st.success()
        {
            let fifo_url = format!("file://{}", fifo.display());
            assert!(LinuxMediaPlatform::load_cover_async(&fifo_url).await.is_none());
        }

        // Missing file, disallowed schemes, userinfo, loopback SSRF, non-base64 data URL
        let missing_url = format!("file://{}", dir.join("does-not-exist.png").display());
        for bad in [
            missing_url.as_str(),
            "ftp://example.com/cover.jpg",
            "http://example.com/cover.jpg",
            "https://user:pass@example.com/cover.jpg",
            "https://127.0.0.1/cover.jpg",
            "data:image/png,plain-not-base64",
        ] {
            assert!(
                LinuxMediaPlatform::load_cover_async(bad).await.is_none(),
                "expected None for {bad}"
            );
        }

        // 3-second failure cooldown & positive caching via MockClock
        let clock = Arc::new(MockClock(AtomicI64::new(10_000)));
        let media = LinuxMediaPlatform::with_bus_and_clock(Bus::custom(None), clock.clone());
        let cover_path = dir.join("late.png");
        let cover_url = format!("file://{}", cover_path.display());

        // First attempt fails (missing file)
        assert!(media.read_cover_for_url(&cover_url).await.is_none());

        // Create file while inside 3000 ms cooldown -> still returns None
        fs::write(&cover_path, b"valid-cover-bytes").unwrap();
        clock.0.store(12_500, Ordering::SeqCst);
        assert!(media.read_cover_for_url(&cover_url).await.is_none());

        // At +3000 ms cooldown expiry -> retries and succeeds
        clock.0.store(13_000, Ordering::SeqCst);
        let bytes = media.read_cover_for_url(&cover_url).await.expect("cover loads after cooldown");
        assert_eq!(bytes, b"valid-cover-bytes");

        // Cached bytes persist even if underlying file is removed
        fs::remove_file(&cover_path).unwrap();
        assert_eq!(
            media.read_cover_for_url(&cover_url).await.as_deref(),
            Some(b"valid-cover-bytes".as_slice())
        );
    }

    #[test]
    fn f17_t2_03_icon_and_user_dirs_path_traversal_and_relative_path_rejected() {
        let root = TempDir::new("f17-t2-03");
        let p48 = root.join("48x48/apps");
        fs::create_dir_all(&p48).unwrap();
        fs::write(p48.join("firefox.png"), b"48").unwrap();
        let roots = [root.path().to_path_buf()];

        assert_eq!(
            LinuxAppVolumePlatform::find_icon("../48x48/apps/firefox", Some(&roots)),
            None
        );
        assert_eq!(
            LinuxAppVolumePlatform::find_icon("apps/firefox", Some(&roots)),
            None
        );
        assert_eq!(LinuxAppVolumePlatform::find_icon("", Some(&roots)), None);

        assert_eq!(
            LinuxShellPlatform::download_dir(&["XDG_DOWNLOAD_DIR=\"relative\""], "/home/me"),
            None
        );
    }

    #[tokio::test]
    async fn f17_t2_04_removable_drive_command_timeout_kills_process_holding_pipes() {
        let res = tokio::time::timeout(
            Duration::from_secs(5),
            LinuxRemovableDrivesPlatform::run_async(
                "sh",
                &["-c", "sleep 20"],
                Some(Duration::from_secs(1)),
            ),
        )
        .await
        .expect("outer 5s watchdog must not fire");
        assert_eq!(res.as_deref(), Some("sh timed out"));
    }

    #[tokio::test]
    async fn f17_t2_05_corrupt_screenshot_and_headless_missing_x11_dbus_pulse_degrade_gracefully() {
        assert!(LinuxScreenPlatform::decode_image(&[1, 2, 3, 4], 0, 0, 10, 10, true).is_none());
        assert!(LinuxScreenPlatform::decode_image(&[], 0, 0, 10, 10, true).is_none());

        let tmp = TempDir::new_private("f17-t2-05");
        let mut env = EnvVarGuard::new();
        env.remove("DISPLAY");
        env.remove("WAYLAND_DISPLAY");
        env.remove("XDG_SESSION_TYPE");
        env.set("DBUS_SESSION_BUS_ADDRESS", "");
        env.set("DBUS_SYSTEM_BUS_ADDRESS", "");
        env.set("PULSE_SERVER", "");

        let win = LinuxNotchWindowPlatform::new();
        use holm_platform::{HitRect, NotchWindowPlatform};
        win.make_overlay(NativeWindow::Headless);
        win.set_hit_regions(NativeWindow::Headless, &[]);
        win.set_keyboard(NativeWindow::Headless, false);
        let x11_win = NativeWindow::x11(1, None).expect("nonzero X11 window id");
        win.make_overlay(x11_win);
        win.set_hit_regions(x11_win, &[HitRect::new(0, 0, 100, 40)]);
        win.set_keyboard(x11_win, true);
        win.set_keyboard(x11_win, false);
        win.trim_memory();

        let notifs = LinuxNotificationsPlatform::with_bus(Bus::custom(None));
        notifs.start_async(false).await;
        assert_eq!(notifs.access(), NotificationAccess::Unavailable);
        notifs.stop();

        let screen = LinuxScreenPlatform::new();
        assert!(!screen.hide_from_capture(NativeWindow::Headless, true));

        let services = LinuxPlatformServices::build_in(tmp.path());
        let ps = services.into_platform_services();
        let _ = ps.audio.outputs();
        let _ = ps.app_volumes.read();
        let _ = ps.power.read();
        let _ = ps.media.read_async().await;
        ps.caps_lock.start();
        ps.caps_lock.stop();
        ps.click_away.watch(true);
        ps.click_away.watch(false);
    }
}

// ============================================================================
// Feature #18 — `holm-platform-windows` Backend & Cross-Compile (Tier 2)
// ============================================================================
pub mod f18 {
    use std::fs;

    use holm_core::notify::NotificationBadges;
    use holm_core::updates::pe_check::{self, PeError, VersionTuple};
    use holm_core::updates::update_installer::UpdateInstaller;
    use holm_core::updates::update_service::UpdateError;
    use holm_platform_windows::logic::bluetooth::{
        DEVPROP_TYPE_BOOLEAN, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_GUID, DEVPROP_TYPE_STRING,
        DEVPROP_TYPE_UINT32, clean_noise_suffix, decode_devprop_bool, decode_devprop_guid,
        decode_devprop_string, decode_devprop_u8, decode_devprop_u32,
        extract_address_from_instance_id,
    };
    use holm_platform_windows::logic::handy::{
        is_trusted_download, is_valid_sha256, pick_digest, sha256_hex,
    };
    use holm_platform_windows::logic::notifications::{should_query_toasts, stamp_changed};
    use holm_platform_windows::logic::sensors::{
        STALE_AFTER, Sensor, SensorEntry, active_sensor_entries, decode_reg_filetime,
        filetime_to_timestamp, matches_recording,
    };
    use holm_platform_windows::logic::window::{
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, pointer_draw_params, round_rect_diameter,
        toggle_noactivate_exstyle,
    };
    use holm_tests::{PeFixtureBuilder, TempDir, workspace_root};
    use jiff::{SignedDuration, Timestamp};

    fn ts_to_filetime(ts: Timestamp) -> i64 {
        let secs = ts.as_second() + 11_644_473_600;
        secs * 10_000_000 + (ts.subsec_nanosecond() as i64) / 100
    }

    #[test]
    fn f18_t2_01_pe_metadata_mismatch_and_dll_rejected_by_pe_check_and_installer() {
        let expected = VersionTuple::new(2, 4, 2, 0);
        let dir = TempDir::new("f18-t2-01");

        // 1. Wrong ProductName
        let bad_prod_bytes = PeFixtureBuilder::new(expected, "OtherApp").build();
        let bad_prod_path = dir.join("OtherApp.exe");
        fs::write(&bad_prod_path, &bad_prod_bytes).unwrap();
        assert!(matches!(
            pe_check::validate_holm_executable(&bad_prod_path, &expected),
            Err(PeError::VersionOrProductMismatch)
        ));

        // 2. Wrong FileVersion + UpdateInstaller::create_plan rejects
        let target_bytes = PeFixtureBuilder::for_holm(expected).build();
        let target_path = dir.join("target/Holm.exe");
        fs::create_dir_all(target_path.parent().unwrap()).unwrap();
        fs::write(&target_path, &target_bytes).unwrap();
        let work_dir = dir.join("work");
        fs::create_dir_all(&work_dir).unwrap();

        let bad_ver_bytes = PeFixtureBuilder::for_holm(VersionTuple::new(1, 0, 0, 0)).build();
        let bad_ver_path = dir.join("OldHolm.exe");
        fs::write(&bad_ver_path, &bad_ver_bytes).unwrap();
        assert!(matches!(
            pe_check::validate_holm_executable(&bad_ver_path, &expected),
            Err(PeError::VersionOrProductMismatch)
        ));
        let install_res = UpdateInstaller::create_plan(
            &target_path,
            &bad_ver_path,
            &expected,
            1234,
            5678,
            &work_dir,
            false,
        );
        assert!(matches!(install_res, Err(UpdateError::InvalidData(_))));

        // 3. DLL characteristic rejected
        let dll_bytes = PeFixtureBuilder::for_holm(expected).dll().build();
        let dll_path = dir.join("Holm.dll");
        fs::write(&dll_path, &dll_bytes).unwrap();
        assert!(matches!(
            pe_check::validate_holm_executable(&dll_path, &expected),
            Err(PeError::NotWin64Gui)
        ));
    }

    #[test]
    fn f18_t2_02_wpndatabase_shm_missing_zero_and_short_sizes_safe() {
        let dir = TempDir::new("f18-t2-02");
        assert!(NotificationBadges::stamp(Some(dir.path())).is_none());

        fs::write(dir.join("wpndatabase.db"), b"db").unwrap();
        // Missing -shm
        assert!(NotificationBadges::stamp(Some(dir.path())).is_some());

        // 0-byte -shm
        fs::write(dir.join("wpndatabase.db-shm"), b"").unwrap();
        let s0 = NotificationBadges::stamp(Some(dir.path())).expect("0B shm stamp");

        // 16-byte -shm (< 48 bytes)
        fs::write(dir.join("wpndatabase.db-shm"), [0xAAu8; 16]).unwrap();
        let s16 = NotificationBadges::stamp(Some(dir.path())).expect("16B shm stamp");
        assert!(stamp_changed(Some(&s0), Some(&s16)));
        assert!(stamp_changed(None, Some(&s16)));
        assert!(stamp_changed(Some(&s16), None));
        assert!(should_query_toasts(None, Some("fp")));
        assert!(should_query_toasts(Some("fp"), None));
    }

    #[test]
    fn f18_t2_03_sensors_stale_cutoff_and_bluetooth_malformed_devprop_safety() {
        let now: Timestamp = "2026-12-01T12:00:00Z".parse().unwrap();
        let stale_ts = now - STALE_AFTER - SignedDuration::from_secs(1);
        let fresh_ts = now - SignedDuration::from_secs(60);

        let entries = vec![
            SensorEntry::new("Contoso.StaleCam_1", false, ts_to_filetime(stale_ts), 0),
            SensorEntry::new("Contoso.FreshCam_1", false, ts_to_filetime(fresh_ts), 0),
            SensorEntry::new(r"C:#Apps#later.exe", true, ts_to_filetime(fresh_ts), 0),
        ];

        // Non-packaged process started AFTER sensor timestamp -> matches_recording returns false
        let process_later = fresh_ts + SignedDuration::from_secs(10);
        assert!(!matches_recording(
            r"C:\Apps\later.exe",
            fresh_ts,
            r"C:\Apps\later.exe",
            process_later
        ));

        let active = active_sensor_entries(
            Sensor::Camera,
            &entries,
            |path, since| matches_recording(path, since, r"C:\Apps\later.exe", process_later),
            now,
            |p| p.to_string(),
        );
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].key, "Contoso.FreshCam_1");

        assert_eq!(decode_reg_filetime(11, &[1, 2, 3]), 0);
        assert_eq!(decode_reg_filetime(99, &[0; 8]), 0);
        assert_eq!(filetime_to_timestamp(0), None);
        assert_eq!(filetime_to_timestamp(-1), None);
        assert_eq!(filetime_to_timestamp(i64::MAX), None);

        // Malformed DEVPROP buffers and UTF-8 safety
        assert_eq!(decode_devprop_string(DEVPROP_TYPE_UINT32, &[0; 4]), None);
        assert_eq!(decode_devprop_string(DEVPROP_TYPE_STRING, &[0]), None);
        assert_eq!(decode_devprop_u8(DEVPROP_TYPE_BYTE, &[]), None);
        assert_eq!(decode_devprop_bool(DEVPROP_TYPE_BOOLEAN, &[]), None);
        assert_eq!(decode_devprop_guid(DEVPROP_TYPE_GUID, &[0; 15]), None);
        assert_eq!(decode_devprop_u32(DEVPROP_TYPE_UINT32, &[0; 3]), None);
        assert_eq!(extract_address_from_instance_id("€€_not_hex_€€"), None);
        assert_eq!(clean_noise_suffix("Hörgerät Hands-Free"), "Hörgerät");
    }

    #[test]
    fn f18_t2_04_handy_bridge_rejects_untrusted_urls_and_bad_sha256() {
        let bad_urls = [
            "http://github.com/cjpais/Handy/releases/download/v1/Handy_1.0.0_x64-setup.exe",
            "https://evil.example/cjpais/Handy/releases/download/v1/Handy_1.0.0_x64-setup.exe",
            "https://github.com:8443/cjpais/Handy/releases/download/v1/Handy_1.0.0_x64-setup.exe",
            "https://user@github.com/cjpais/Handy/releases/download/v1/Handy_1.0.0_x64-setup.exe",
            "https://github.com/cjpais/Handy/releases/download/v1/Handy_1.0.0_x64-setup.exe?dl=1",
            "https://github.com/cjpais/Handy/releases/download/v1/Handy_1.0.0_x64-setup.exe#frag",
            "https://github.com/other/Handy/releases/download/v1/Handy_1.0.0_x64-setup.exe",
            "https://github.com/cjpais/Handy/releases/download/v1/Handy_1.0.0_x64.msi",
        ];
        for url in bad_urls {
            assert!(!is_trusted_download(url), "must reject {url}");
        }

        let good_url =
            "https://github.com/cjpais/Handy/releases/download/v1.0.0/Handy_1.0.0_x64-setup.exe";
        for bad_digest in [
            "md5:0123",
            "sha256:0123",
            "sha256:€€€",
            &format!("sha256:{}g", "0".repeat(63)),
        ] {
            let release = format!(
                r#"{{"assets":[{{"name":"Handy_1.0.0_x64-setup.exe","browser_download_url":"{good_url}","digest":"{bad_digest}"}}]}}"#
            );
            assert_eq!(pick_digest(&release, good_url), None);
        }

        assert!(!is_valid_sha256("not-64-chars"));
        assert_ne!(
            sha256_hex(b"tampered"),
            sha256_hex(b"expected")
        );
    }

    #[test]
    fn f18_t2_05_windows_hit_regions_zero_rect_and_animation_timing_leak_safety() {
        let base = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        assert_eq!(toggle_noactivate_exstyle(base, true), WS_EX_TOOLWINDOW);
        assert_eq!(round_rect_diameter(0, 20, 18), 0);
        assert_eq!(round_rect_diameter(40, 20, -5), 0);
        assert_eq!(pointer_draw_params(10, 20, 0, 0, 0, 0, 0.0), (0, 0, 12));
        assert_eq!(pointer_draw_params(10, 20, 0, 0, 0, 0, f64::NAN), (0, 0, 12));

        let root = workspace_root();
        let win_rs = fs::read_to_string(root.join("crates/holm-platform-windows/src/window.rs"))
            .expect("read window.rs");
        assert!(win_rs.contains("rects.is_empty()"));
        assert!(win_rs.contains("DeleteObject"));
        assert!(win_rs.contains("impl Drop for WindowsAnimationTimingLease"));
        assert!(win_rs.contains("timeEndPeriod(1)"));

        #[cfg(target_os = "windows")]
        {
            use holm_platform::{HitRect, NativeWindow, NotchWindowPlatform};
            use holm_platform_windows::WindowsNotchWindowPlatform;
            let win = WindowsNotchWindowPlatform::new();
            win.set_hit_regions(NativeWindow::Headless, &[]);
            win.set_hit_regions(NativeWindow::Headless, &[HitRect::new(0, 0, 0, 0)]);
            drop(win.begin_animation_timing());
        }
    }
}

// ============================================================================
// Feature #19 — `holm-ui` Layout, Text & Dual Renderer (Tier 2)
// ============================================================================
pub mod f19 {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use holm_core::spring::SpringConfig;
    use holm_platform::{AnimationTimingLease, NativeWindow, NotchWindowPlatform};
    use holm_ui::{
        ActiveRenderer, AeroScenery, Brush, ClipShape, Color32, CpuRenderer, DisplayList,
        EXPANDED_WIDTH, MotionScheduler, NodeKind, NotchShapeTarget, PrismGlass, QueueUiDispatcher,
        Rect, RenderBackend, RenderError, Scene, SurfaceRole, TextEngine, TextNodeData, TextStyle,
        TextTrimming, TextureStore, TweenEase, TweenSpec, UiEngine, UsageRing, WgpuRenderer,
        is_software_adapter_info,
    };
    use taffy::prelude::*;

    #[test]
    fn f19_t2_01_even_pixel_width_snapping_and_notch_outline_clamping() {
        for w in [150.3_f64, 191.3, 10.0, 220.0] {
            for dpr in [1.0_f64, 1.25, 1.5, 2.0] {
                let snapped = MotionScheduler::snap_even_width(w, dpr);
                let phys_px = (snapped * dpr).round() as i64;
                assert_eq!(
                    phys_px % 2,
                    0,
                    "snap_even_width({w}, {dpr}) -> {snapped} ({phys_px}px) must be even"
                );
                assert!(snapped + 1e-6 >= w);
            }
        }

        // Clamping when h <= r (e.g. MiniIdle h=6, r=30, ear=10) -> zero ear flare
        let clamped_shape = ClipShape::NotchOutline {
            x: 10.0,
            y: 0.0,
            w: 10.0,
            h: 6.0,
            r: 30.0,
            ear: 10.0,
        };
        // Outside left/right of body must not be marked inside when ear clamps to 0
        assert!(!clamped_shape.contains(5.0, 1.0));
        assert!(!clamped_shape.contains(25.0, 1.0));
        assert!(clamped_shape.contains(15.0, 3.0));
    }

    #[test]
    fn f19_t2_02_wgpu_software_adapter_rejection_and_headless_fallback() {
        assert!(is_software_adapter_info(wgpu::DeviceType::Cpu, "anything", ""));
        for name in [
            "llvmpipe",
            "Lavapipe",
            "softpipe",
            "swrast",
            "SwiftShader",
            "Microsoft Basic Render Driver",
            "WARP",
        ] {
            assert!(
                is_software_adapter_info(wgpu::DeviceType::Other, name, ""),
                "software adapter {name} must be rejected"
            );
        }
        assert!(!is_software_adapter_info(
            wgpu::DeviceType::DiscreteGpu,
            "NVIDIA GeForce RTX",
            "nvidia"
        ));
        assert!(!is_software_adapter_info(
            wgpu::DeviceType::IntegratedGpu,
            "Intel Iris Xe",
            "intel"
        ));

        assert!(matches!(
            WgpuRenderer::new(NativeWindow::Headless, 200, 100, 1.0),
            Err(RenderError::NoHardwareAdapter)
        ));
        let active = ActiveRenderer::new_for_window(
            RenderBackend::AutoGpuWithCpuFallback,
            NativeWindow::Headless,
            200,
            100,
            1.0,
        )
        .expect("AutoGpuWithCpuFallback on Headless must succeed via CPU");
        assert!(!active.is_gpu());
    }

    #[test]
    fn f19_t2_03_zero_and_extreme_surface_dimensions_safe() {
        let text = TextEngine::new(false);
        let textures = TextureStore::new();
        let list = DisplayList::new();

        for (w, h, scale) in [
            (0, 10, 1.0),
            (10, 0, 1.0),
            (10, 10, 0.0),
            (10, 10, f64::NAN),
            (10, 10, -1.0),
        ] {
            assert!(matches!(
                CpuRenderer::render_offscreen_png(&list, &text.atlas, &textures, w, h, scale),
                Err(RenderError::InvalidSize(_, _))
            ));
        }

        assert!(matches!(
            WgpuRenderer::new_offscreen(0, 10, 1.0),
            Err(RenderError::InvalidSize(0, 10))
        ));
        assert!(matches!(
            WgpuRenderer::new_offscreen(10, 0, 1.0),
            Err(RenderError::InvalidSize(10, 0))
        ));

        let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
        engine.attach_headless_surface(SurfaceRole::OverlayNotch, 0, 0, 0.0);
        engine.render_surface(SurfaceRole::OverlayNotch).unwrap();
        engine.attach_headless_surface(SurfaceRole::HubWindow, 10000, 1, 1.0);
        engine.render_surface(SurfaceRole::HubWindow).unwrap();

        let aero = AeroScenery::new(false);
        let prism = PrismGlass::new(14.0);
        let mut control_list = DisplayList::new();
        for rect in [
            Rect::new(0.0, 0.0, 0.0, 0.0),
            Rect::new(0.0, 0.0, 1.0, 1.0),
            Rect::new(0.0, 0.0, 10000.0, 1.0),
        ] {
            aero.paint(rect, &mut control_list);
            prism.paint(rect, &mut control_list);
        }
    }

    #[test]
    fn f19_t2_04_taffy_overflow_clamping_and_text_ellipsis_truncation() {
        let mut text = TextEngine::new(false);
        let mut scene = Scene::new();
        scene.set_style(
            scene.root,
            Style {
                size: Size {
                    width: length(EXPANDED_WIDTH as f32),
                    height: length(200.0),
                },
                ..Default::default()
            },
        );
        let container = scene.add_node(
            scene.root,
            Style {
                size: Size {
                    width: length(480.0),
                    height: auto(),
                },
                max_size: Size {
                    width: length(480.0),
                    height: auto(),
                },
                flex_direction: FlexDirection::Column,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32::BLACK)),
                border: None,
                radii: [8.0; 4],
                shadow: None,
            },
        );
        scene.nodes[container].clip_to_bounds = true;

        let long_text = "VeryLongSongTitleWithoutSpacesOrBreaks_".repeat(15);
        let txt_node = scene.add_node(
            container,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                max_size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData {
                text: long_text,
                style: TextStyle {
                    font_size: 14.0,
                    max_lines: Some(1),
                    trimming: TextTrimming::CharacterEllipsis,
                    ..Default::default()
                },
                cached_layout: None,
                cached_max_width: None,
            })),
        );

        scene.layout(EXPANDED_WIDTH as f32, 200.0, &mut text);
        let _ = scene.paint(&mut text);

        let container_rect = scene.nodes[container].layout;
        assert!(container_rect.width <= EXPANDED_WIDTH as f32 + 0.5);
        assert!(container_rect.width <= 480.5);

        if let NodeKind::Text(ref data) = scene.nodes[txt_node].kind {
            let layout = data.cached_layout.as_ref().expect("cached text layout");
            assert!(layout.trimmed, "500-char line must be ellipsis-trimmed");
            assert!(layout.text.ends_with('…'));
            assert!(layout.width <= 480.5);
        } else {
            panic!("expected Text node");
        }
    }

    #[test]
    fn f19_t2_05_idle_render_loop_quiescence_releases_timing_lease() {
        struct CountingLease(Arc<AtomicUsize>);
        impl AnimationTimingLease for CountingLease {}
        impl Drop for CountingLease {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }

        struct SpyPlatform(Arc<AtomicUsize>);
        impl NotchWindowPlatform for SpyPlatform {
            fn make_overlay(&self, _: NativeWindow) {}
            fn set_hit_region(&self, _: NativeWindow, _: i32, _: i32, _: i32, _: i32) {}
            fn set_keyboard(&self, _: NativeWindow, _: bool) {}
            fn begin_animation_timing(&self) -> Option<Box<dyn AnimationTimingLease>> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Some(Box::new(CountingLease(Arc::clone(&self.0))))
            }
        }

        let active_leases = Arc::new(AtomicUsize::new(0));
        let mut engine = UiEngine::new(
            RenderBackend::ForceCpu,
            Arc::new(SpyPlatform(Arc::clone(&active_leases))),
            Arc::new(QueueUiDispatcher::new()),
        );
        engine.motion.retarget_notch(
            NotchShapeTarget {
                w: 520.0,
                h: 220.0,
                r: 22.0,
                ear: 10.0,
                scale: 1.0,
            },
            0.35,
            0.85,
            SpringConfig::default(),
        );
        engine.motion.start_tween(
            1,
            "opacity",
            TweenSpec {
                from: 0.0,
                to: 1.0,
                start_s: 0.0,
                delay_s: 0.0,
                duration_s: 0.15,
                ease: TweenEase::QuadOut,
            },
            Box::new(|_| {}),
            None,
        );

        let mut now = 0.0_f64;
        let mut settled = false;
        for _ in 0..300 {
            now += 1.0 / 60.0;
            let step = engine.step_motion(1.0 / 60.0, now);
            if step.settled_this_frame {
                settled = true;
                break;
            }
            assert!(engine.has_timing_lease());
            assert_eq!(active_leases.load(Ordering::SeqCst), 1);
        }
        assert!(settled, "springs and tween must settle within 5s");
        assert!(!engine.motion.needs_animation_frames());
        assert!(!engine.animation_frame_active);
        assert!(!engine.has_timing_lease());
        assert_eq!(active_leases.load(Ordering::SeqCst), 0);

        // UsageRing with animate=false never demands animation frames
        let ring = UsageRing::new(28.0, Color32::WHITE);
        ring.update(
            &holm_core::system::ai_usage::AiUsageSnapshot {
                tool: holm_core::system::ai_usage::AiTool::ClaudeCode,
                percent: Some(30.0),
                label: String::new(),
                resets_at: None,
                tokens_in_window: 0,
                active: vec![holm_core::system::ai_usage::AiSession {
                    tool: holm_core::system::ai_usage::AiTool::ClaudeCode,
                    project: "holm".into(),
                    step: None,
                    last_active: jiff::Timestamp::now(),
                }],
                is_limit: false,
                limits: Vec::new(),
                reported_at: None,
                is_stale: false,
                week_percent: None,
                busiest_tokens: 0,
            },
            false,
        );
        assert!(!ring.is_spinning());
        assert!(!ring.step(0.5));
    }
}

// ============================================================================
// Feature #20 — `holm-ui` Theme, `MediaService` & Controls (Tier 2)
// ============================================================================
pub mod f20 {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use holm_core::system::ai_usage::{AiTool, AiUsageSnapshot};
    use holm_platform::{BoxFuture, MediaPlatform, MediaState, MediaTimeline, Subscription};
    use holm_ui::{
        Color32, DisplayCommand, DisplayList, DotMatrix, DotTextBlock, MAX_ART_BYTES,
        MediaService, NodeKind, NotchButton, NotchButtonContent, PointerButton,
        QueueUiDispatcher, Rect, Scene, TextEngine, TextStyle, UsageRing, decode_cover,
        usage_arc_path,
    };
    use holm_ui::theme::Look;
    use holm_core::design::Designs;
    use taffy::prelude::*;

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in bytes {
            crc ^= b as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    fn push_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        let mut crc_input = Vec::with_capacity(4 + data.len());
        crc_input.extend_from_slice(tag);
        crc_input.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    }

    fn minimal_png_header(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::from(b"\x89PNG\r\n\x1a\n".as_slice());
        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        push_png_chunk(&mut out, b"IHDR", &ihdr);
        push_png_chunk(&mut out, b"IEND", &[]);
        out
    }

    fn encode_solid_png(width: u32, height: u32, r: u8, g: u8, b: u8) -> Vec<u8> {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, width, height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()
                .expect("png header")
                .write_image_data(&rgba)
                .expect("png data");
        }
        out
    }

    #[tokio::test]
    async fn f20_t2_01_media_service_rejects_oversized_and_corrupt_album_art() {
        // Direct decode_cover bounds
        let oversized_blob = vec![0x89u8; MAX_ART_BYTES + 1];
        assert!(decode_cover(&oversized_blob).is_none());
        assert!(decode_cover(&minimal_png_header(8193, 1)).is_none());
        assert!(decode_cover(&minimal_png_header(6000, 6000)).is_none());
        assert!(decode_cover(&[0x89, b'P', 1, 2]).is_none());

        // Via MediaService: track metadata still publishes with art=None, accent=White
        struct BadArtMedia {
            cover: Vec<u8>,
        }
        impl MediaPlatform for BadArtMedia {
            fn start_async(&self) -> BoxFuture<'_, ()> {
                Box::pin(std::future::ready(()))
            }
            fn subscribe_changed(&self, _: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
                Subscription::empty()
            }
            fn read_async(&self) -> BoxFuture<'_, Option<MediaState>> {
                Box::pin(async {
                    Some(MediaState {
                        title: "Resilient Track".into(),
                        artist: "Artist".into(),
                        app: "Player".into(),
                        ..Default::default()
                    })
                })
            }
            fn read_timeline(&self) -> Option<MediaTimeline> {
                None
            }
            fn read_cover_async(&self) -> BoxFuture<'_, Option<Vec<u8>>> {
                let c = self.cover.clone();
                Box::pin(async move { Some(c) })
            }
            fn play_pause(&self) {}
            fn play(&self) {}
            fn pause(&self) {}
            fn next(&self) {}
            fn previous(&self) {}
            fn seek(&self, _: jiff::SignedDuration) {}
            fn set_shuffle(&self, _: bool) {}
            fn set_repeat(&self, _: i32) {}
        }

        for bad in [
            minimal_png_header(8193, 1),
            minimal_png_header(6000, 6000),
            vec![0x89, b'P', 1, 2],
        ] {
            let platform = Arc::new(BadArtMedia { cover: bad });
            let service = MediaService::new(platform, Arc::new(QueueUiDispatcher::new()));
            service.refresh_now().await;
            let shown = service.shown().expect("track metadata still publishes");
            assert_eq!(shown.title, "Resilient Track");
            assert!(shown.art.is_none());
            assert!(shown.backdrop.is_none());
            assert_eq!(shown.accent, Color32::WHITE);
        }
    }

    #[tokio::test]
    async fn f20_t2_02_media_service_stale_cover_race_across_fast_track_skips() {
        struct RaceMedia {
            track: Mutex<String>,
            cover_a: Vec<u8>,
            cover_b: Vec<u8>,
            entered_a: Arc<tokio::sync::Notify>,
            release_a: Arc<tokio::sync::Notify>,
        }
        impl MediaPlatform for RaceMedia {
            fn start_async(&self) -> BoxFuture<'_, ()> {
                Box::pin(std::future::ready(()))
            }
            fn subscribe_changed(&self, _: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
                Subscription::empty()
            }
            fn read_async(&self) -> BoxFuture<'_, Option<MediaState>> {
                let t = self.track.lock().unwrap().clone();
                Box::pin(async move {
                    Some(MediaState {
                        title: t,
                        artist: "Artist".into(),
                        app: "Player".into(),
                        ..Default::default()
                    })
                })
            }
            fn read_timeline(&self) -> Option<MediaTimeline> {
                None
            }
            fn read_cover_async(&self) -> BoxFuture<'_, Option<Vec<u8>>> {
                let t = self.track.lock().unwrap().clone();
                let cover_a = self.cover_a.clone();
                let cover_b = self.cover_b.clone();
                let entered = Arc::clone(&self.entered_a);
                let release = Arc::clone(&self.release_a);
                Box::pin(async move {
                    if t == "Track A" {
                        entered.notify_one();
                        release.notified().await;
                        Some(cover_a)
                    } else {
                        Some(cover_b)
                    }
                })
            }
            fn play_pause(&self) {}
            fn play(&self) {}
            fn pause(&self) {}
            fn next(&self) {}
            fn previous(&self) {}
            fn seek(&self, _: jiff::SignedDuration) {}
            fn set_shuffle(&self, _: bool) {}
            fn set_repeat(&self, _: i32) {}
        }

        let entered_a = Arc::new(tokio::sync::Notify::new());
        let release_a = Arc::new(tokio::sync::Notify::new());
        let platform = Arc::new(RaceMedia {
            track: Mutex::new("Track A".into()),
            cover_a: encode_solid_png(32, 32, 255, 0, 0),
            cover_b: encode_solid_png(32, 32, 0, 0, 255),
            entered_a: Arc::clone(&entered_a),
            release_a: Arc::clone(&release_a),
        });
        let dispatcher = Arc::new(QueueUiDispatcher::new());
        let service = MediaService::new(platform.clone(), dispatcher.clone());

        let s1 = service.clone();
        let h1 = tokio::spawn(async move { s1.refresh_now().await });
        entered_a.notified().await;

        // Fast skip to Track B while Track A cover read is paused
        *platform.track.lock().unwrap() = "Track B".into();
        let s2 = service.clone();
        let h2 = tokio::spawn(async move { s2.refresh_now().await });
        tokio::task::yield_now().await;

        // Release Track A's slow cover read; coalesced Track B runs afterwards and must win
        release_a.notify_one();
        h1.await.unwrap();
        h2.await.unwrap();
        dispatcher.drain();

        let shown = service.shown().expect("Track B shown");
        assert_eq!(shown.title, "Track B");
        let art = shown.art.as_ref().expect("Track B blue art");
        // Verify Track B's blue channel dominates (Track A red cover did not overwrite Track B)
        assert!(
            art.rgba_premul[2] > art.rgba_premul[0],
            "stale red Track A art leaked onto Track B: {:?}",
            &art.rgba_premul[..4]
        );
    }

    #[test]
    fn f20_t2_03_dot_text_block_falls_back_cleanly_on_unsupported_chars() {
        let mut text = TextEngine::new(false);
        let sample = "Hello 🌍 café";
        assert!(DotMatrix::try_layout(sample).is_none());

        let block = DotTextBlock::new(sample, TextStyle::default(), DotMatrix::DESIGN_ID);
        assert!(block.uses_dots().is_none());

        let mut list = DisplayList::new();
        block.paint(Rect::new(0.0, 0.0, 200.0, 30.0), &mut list, &mut text);
        assert!(
            list.commands
                .iter()
                .any(|c| matches!(c, DisplayCommand::DrawGlyphRun { .. })),
            "DotTextBlock must fall back to DrawGlyphRun on unsupported characters"
        );
        assert!(
            !list
                .commands
                .iter()
                .any(|c| matches!(c, DisplayCommand::FillEllipse { .. })),
            "fallback must not emit dot-matrix ellipses"
        );
    }

    #[test]
    fn f20_t2_04_usage_ring_arc_boundaries_and_non_animated_spin() {
        assert!(usage_arc_path(14.0, 10.0, 0.4).is_none());
        assert!(usage_arc_path(14.0, 10.0, 50.0).is_some());
        assert!(usage_arc_path(14.0, 10.0, 99.5).is_none());
        assert!(usage_arc_path(14.0, 10.0, 150.0).is_none());
        assert!(usage_arc_path(14.0, 10.0, f64::NAN).is_none());

        let ring = UsageRing::new(28.0, Color32::WHITE);

        let snap = |tool: AiTool, percent: Option<f64>, active: Vec<holm_core::system::ai_usage::AiSession>| AiUsageSnapshot {
            tool,
            percent,
            label: String::new(),
            resets_at: None,
            tokens_in_window: 0,
            active,
            is_limit: false,
            limits: Vec::new(),
            reported_at: None,
            is_stale: false,
            week_percent: None,
            busiest_tokens: 0,
        };

        // None / 0.4% -> only track StrokeEllipse (no arc StrokePath)
        for pct in [None, Some(0.4)] {
            ring.update(&snap(AiTool::Codex, pct, Vec::new()), false);
            let mut list = DisplayList::new();
            ring.paint(Rect::new(0.0, 0.0, 28.0, 28.0), &mut list);
            let ellipses = list
                .commands
                .iter()
                .filter(|c| matches!(c, DisplayCommand::StrokeEllipse { .. }))
                .count();
            assert_eq!(ellipses, 1);
            assert!(
                !list
                    .commands
                    .iter()
                    .any(|c| matches!(c, DisplayCommand::StrokePath { .. }))
            );
        }

        // >= 99.5% and 150.0% -> closed full StrokeEllipse (2 StrokeEllipses: track + full ring)
        for pct in [99.5, 150.0] {
            ring.update(&snap(AiTool::Codex, Some(pct), Vec::new()), false);
            let mut list = DisplayList::new();
            ring.paint(Rect::new(0.0, 0.0, 28.0, 28.0), &mut list);
            let ellipses = list
                .commands
                .iter()
                .filter(|c| matches!(c, DisplayCommand::StrokeEllipse { .. }))
                .count();
            assert_eq!(ellipses, 2);
        }

        // Active with animate=false -> does not spin
        ring.update(
            &snap(
                AiTool::ClaudeCode,
                Some(40.0),
                vec![holm_core::system::ai_usage::AiSession {
                    tool: AiTool::ClaudeCode,
                    project: "holm".into(),
                    step: None,
                    last_active: jiff::Timestamp::now(),
                }],
            ),
            false,
        );
        assert!(!ring.is_spinning());
        assert!(!ring.step(0.5));
    }

    #[test]
    fn f20_t2_05_notch_button_pointer_release_outside_bounds_cancels_click() {
        let classic = Look::from_design(Designs::find(Some("classic"), &[]));
        let btn = NotchButton::default_round(&classic, NotchButtonContent::Label("Tap".into()));
        let clicks = Arc::new(AtomicUsize::new(0));
        let cb_clicks = Arc::clone(&clicks);
        btn.set_on_click(Some(Arc::new(move || {
            cb_clicks.fetch_add(1, Ordering::SeqCst);
        })));

        // Direct unit interaction: press then release outside bounds -> no click, pressed=false
        btn.pointer_down();
        assert!(btn.state_snapshot().6);
        assert!(!btn.pointer_up(false));
        assert_eq!(clicks.load(Ordering::SeqCst), 0);
        assert!(!btn.state_snapshot().6);

        // Scene-level interaction: press inside, release outside
        let mut scene = Scene::new();
        scene.set_style(
            scene.root,
            Style {
                size: Size {
                    width: length(200.0),
                    height: length(100.0),
                },
                ..Default::default()
            },
        );
        let btn_scene = NotchButton::default_round(&classic, NotchButtonContent::Label("Scene".into()));
        let scene_clicks = Arc::new(AtomicUsize::new(0));
        let sc_cb = Arc::clone(&scene_clicks);
        btn_scene.set_on_click(Some(Arc::new(move || {
            sc_cb.fetch_add(1, Ordering::SeqCst);
        })));
        let node = scene.add_node(
            scene.root,
            Style {
                size: Size {
                    width: length(60.0),
                    height: length(30.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(btn_scene.clone())),
        );
        let btn_for_down = btn_scene.clone();
        scene.nodes[node].handlers.on_pointer_down = Some(Arc::new(move |_, ev| {
            btn_for_down.pointer_down();
            ev.capture = Some(true);
        }));
        let btn_for_up = btn_scene.clone();
        scene.nodes[node].handlers.on_pointer_up = Some(Arc::new(move |_, ev| {
            let inside = ev.target_rect.contains(ev.x, ev.y);
            btn_for_up.pointer_up(inside);
        }));

        let mut text = TextEngine::new(false);
        scene.layout(200.0, 100.0, &mut text);
        scene.dispatch_pointer_down(20.0, 15.0, PointerButton::Left);
        scene.dispatch_pointer_up(150.0, 80.0, PointerButton::Left);
        assert_eq!(scene_clicks.load(Ordering::SeqCst), 0);
        assert!(!btn_scene.state_snapshot().6);
    }
}

// ============================================================================
// Slot for E2E-M4b (`mod f21` and `mod f22` appended here once M5 lands)
// ============================================================================
