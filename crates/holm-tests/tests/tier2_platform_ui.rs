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
                verbatim: false,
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
// Feature #21 — `holm-app` 5 Windows, 15 States & Tools (Tier 2)
// ============================================================================
pub mod f21 {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    use holm_app::host::headless::HeadlessHostDriver;
    use holm_app::host::{HostEvent, HostEventLoop, HostSession};
    use holm_app::program::SingleInstanceLock;
    use holm_app::state::{EXPANDED_WIDTH, MAX_EAR};
    use holm_app::windows::overlays::{
        ColorPickerAction, ColorPickerWindow, DEFAULT_MAX_STREAM_PIXELS, MAX_STREAM_SIDE,
        decode_bounded_jpeg,
    };
    use holm_app::windows::settings::DialogKind;
    use holm_app::windows::settings::switches::SettingKey;
    use holm_app::windows::{AppUiDispatcher, WindowRegistry};
    use holm_core::layout::NotchPlacement;
    use holm_core::settings::AppSettings;
    use holm_platform::{NativeWindow, PlatformServices, ScreenImage, UiDispatcher};
    use holm_ui::{
        KeyCode, Modifiers, NodeId, NodeKind, PointerButton, RenderBackend, Scene, SurfaceRole,
        UiEngine,
    };

    use holm_tests::{
        ChildProcessGuard, IsolatedHolmEnv, ReadOnlyGuard, SpringGlobalGuard, holm_app_binary,
        jpeg_with_sof0_dimensions, valid_1x1_jpeg,
    };
    #[cfg(target_os = "linux")]
    use holm_tests::XvfbDisplay;

    fn make_headless_registry(settings: AppSettings) -> (HostEventLoop, WindowRegistry) {
        let ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
        let dispatcher = Arc::new(AppUiDispatcher::new(
            std::thread::current().id(),
            ev_loop.wake_queue(),
            ev_loop.waker(),
        ));
        let reg = WindowRegistry::new(
            RenderBackend::ForceCpu,
            PlatformServices::none(),
            dispatcher,
            settings,
            0,
        );
        (ev_loop, reg)
    }

    fn find_visible_text(scene: &Scene, root: NodeId, needle: &str) -> Option<NodeId> {
        let node = scene.nodes.get(root)?;
        if !node.visible {
            return None;
        }
        if let NodeKind::Text(ref td) = node.kind
            && td.text.contains(needle)
        {
            return Some(root);
        }
        for &ch in &node.children {
            if let Some(found) = find_visible_text(scene, ch, needle) {
                return Some(found);
            }
        }
        None
    }

    fn find_visible_text_input(scene: &Scene, root: NodeId) -> Option<NodeId> {
        let node = scene.nodes.get(root)?;
        if !node.visible {
            return None;
        }
        if matches!(node.kind, NodeKind::TextInput(_)) {
            return Some(root);
        }
        for &ch in &node.children {
            if let Some(found) = find_visible_text_input(scene, ch) {
                return Some(found);
            }
        }
        None
    }

    fn click_node(
        reg: &mut WindowRegistry,
        session: &mut dyn HostSession,
        role: SurfaceRole,
        target: NodeId,
        now_s: f64,
    ) {
        let _ = reg.engine.render_surface(role);
        let (cx, cy) = {
            let scene = reg.engine.scene(role).expect("scene exists");
            let mut cur = Some(target);
            let mut clickable = None;
            while let Some(id) = cur {
                if let Some(n) = scene.nodes.get(id) {
                    if n.handlers.on_click.is_some() || matches!(n.kind, NodeKind::TextInput(_)) {
                        clickable = Some(id);
                        break;
                    }
                    cur = n.parent;
                } else {
                    break;
                }
            }
            let nid = clickable.unwrap_or(target);
            let r = scene.nodes.get(nid).expect("node exists").window_rect;
            (f64::from(r.x + r.width * 0.5), f64::from(r.y + r.height * 0.5))
        };
        reg.handle_event(
            session,
            HostEvent::PointerDown {
                role,
                x: cx,
                y: cy,
                button: PointerButton::Left,
                click_count: 1,
            },
            now_s,
        );
        reg.handle_event(
            session,
            HostEvent::PointerUp {
                role,
                x: cx,
                y: cy,
                button: PointerButton::Left,
            },
            now_s + 0.01,
        );
    }

    #[test]
    fn f21_t2_01_restart_timeout_when_lock_never_released() {
        let env = IsolatedHolmEnv::new("f21-t2-01");
        let bin = holm_app_binary();

        let lock1 = SingleInstanceLock::acquire_in(&env.data_dir, false)
            .expect("first instance holds lock");

        let mut cmd = env.command_headless(bin);
        cmd.args(["--restart", "--diag"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let start = Instant::now();
        let mut child = ChildProcessGuard::spawn(&mut cmd);

        // Must keep polling during the 50 * 200ms = 10s budget (still running at 8s)
        std::thread::sleep(Duration::from_secs(8));
        assert!(
            child.try_wait().expect("try_wait at 8s").is_none(),
            "--restart gave up prematurely before 10s budget (elapsed {:?})",
            start.elapsed()
        );

        let status = child.wait_with_timeout(Duration::from_secs(8));
        assert!(status.success(), "--restart timeout must exit 0 cleanly");
        assert!(
            start.elapsed() >= Duration::from_secs(9),
            "timeout elapsed too quickly: {:?}",
            start.elapsed()
        );

        let diag = std::fs::read_to_string(env.diag_log_path()).expect("diag.log");
        assert!(
            diag.contains("Another Holm instance already holds holm-app.lock;")
                && diag.contains("exiting."),
            "unexpected diag.log: {diag}"
        );

        // Original lock remains exclusively held & uncorrupted
        assert!(SingleInstanceLock::acquire_in(&env.data_dir, false).is_none());
        drop(lock1);
    }

    #[test]
    fn f21_t2_02_narrow_display_400px_clamping_and_fit_scale() {
        let _ro = ReadOnlyGuard::enabled();
        let _spring = SpringGlobalGuard::new();

        let (mut ev_loop, mut reg) = make_headless_registry(AppSettings::default());
        reg.open_notch(ev_loop.session_mut()).expect("open_notch");
        let resting_width = reg.notch.as_ref().unwrap().shape.window_width;

        {
            let notch = reg.notch.as_mut().unwrap();
            notch.hovered = true;
            notch.screen_width_override = Some(400.0);
        }
        reg.apply_notch_state(Some(ev_loop.session_mut()), false, 1.0);

        {
            let notch = reg.notch.as_ref().unwrap();
            assert!(
                notch.shape.window_width <= 400.0,
                "narrow display width {} exceeded 400px",
                notch.shape.window_width
            );
            let expected_scale = NotchPlacement::fit_scale(1.0, EXPANDED_WIDTH + 2.0 * MAX_EAR, 400.0);
            assert!(expected_scale < 1.0);
            assert!((notch.last_resolved.scale - expected_scale).abs() < 1e-6);
        }

        // Restoring display width restores resting window width
        {
            let notch = reg.notch.as_mut().unwrap();
            notch.hovered = false;
            notch.screen_width_override = None;
        }
        reg.apply_notch_state(Some(ev_loop.session_mut()), false, 2.0);
        let restored = reg.notch.as_ref().unwrap().shape.window_width;
        assert!(
            (restored - resting_width).abs() < 0.5,
            "restored width {restored} != resting {resting_width}"
        );

        // Live 400x800 Xvfb probe on Linux: app runs without crashing on narrow screen
        #[cfg(target_os = "linux")]
        if let Some(xvfb) = XvfbDisplay::start_with_geometry(400, 800) {
            let env = IsolatedHolmEnv::new("f21-t2-02-xvfb");
            let mut cmd = env.command(holm_app_binary());
            cmd.arg("--diag")
                .env("DISPLAY", xvfb.display())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let mut child = ChildProcessGuard::spawn(&mut cmd);
            std::thread::sleep(Duration::from_millis(500));
            assert!(
                child.try_wait().expect("try_wait narrow Xvfb").is_none(),
                "holm-app exited prematurely on 400x800 Xvfb"
            );
            child.terminate();
            assert!(!env.error_log_path().exists(), "unexpected error.log on 400x800 Xvfb");
        }
    }

    #[test]
    fn f21_t2_03_jelly_secret_not_triggered_on_wrong_page_mods_dialog_or_textbox() {
        let _ro = ReadOnlyGuard::enabled();
        let _spring = SpringGlobalGuard::new();

        let (mut ev_loop, mut reg) = make_headless_registry(AppSettings::default());
        reg.open_settings(ev_loop.session_mut(), Some("general"))
            .expect("open_settings");

        // (a) Wrong page ("design")
        reg.open_settings(ev_loop.session_mut(), Some("design"))
            .expect("navigate design");
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::TextInput {
                role: SurfaceRole::HubWindow,
                text: "jelly".to_string(),
            },
            1.0,
        );
        reg.open_settings(ev_loop.session_mut(), Some("general"))
            .expect("navigate general");
        assert!(
            reg.hub
                .as_ref()
                .unwrap()
                .switches
                .has_hidden_secret(reg.engine.scene(SurfaceRole::HubWindow).unwrap(), "general"),
            "(a) wrong page must not reveal jelly"
        );

        // (b) Modifier chord clears typed_secret
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::TextInput {
                role: SurfaceRole::HubWindow,
                text: "jel".to_string(),
            },
            1.1,
        );
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::KeyDown {
                role: SurfaceRole::HubWindow,
                key: KeyCode::Char('l'),
                modifiers: Modifiers::CTRL,
            },
            1.15,
        );
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::TextInput {
                role: SurfaceRole::HubWindow,
                text: "ly".to_string(),
            },
            1.2,
        );
        assert!(
            reg.hub
                .as_ref()
                .unwrap()
                .switches
                .has_hidden_secret(reg.engine.scene(SurfaceRole::HubWindow).unwrap(), "general"),
            "(b) modifier chord must reset jelly secret buffer"
        );

        // (c) Modal dialog open blocks secret input
        {
            let mut hub = reg.hub.take().unwrap();
            hub.show_reset_dialog(&mut reg.engine);
            reg.hub = Some(hub);
        }
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::TextInput {
                role: SurfaceRole::HubWindow,
                text: "jelly".to_string(),
            },
            1.3,
        );
        {
            let mut hub = reg.hub.take().unwrap();
            hub.hide_dialog(&mut reg.engine);
            reg.hub = Some(hub);
        }
        assert!(
            reg.hub
                .as_ref()
                .unwrap()
                .switches
                .has_hidden_secret(reg.engine.scene(SurfaceRole::HubWindow).unwrap(), "general"),
            "(c) open modal dialog must block jelly secret"
        );

        // (d) Typing into TextBox on "profile" page does not leak into typed_secret
        reg.open_settings(ev_loop.session_mut(), Some("profile"))
            .expect("navigate profile");
        let input_node = {
            let scene = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
            find_visible_text_input(scene, scene.root).expect("profile page has TextInput")
        };
        click_node(
            &mut reg,
            ev_loop.session_mut(),
            SurfaceRole::HubWindow,
            input_node,
            1.4,
        );
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::TextInput {
                role: SurfaceRole::HubWindow,
                text: "jelly".to_string(),
            },
            1.45,
        );
        assert!(reg.hub.as_ref().unwrap().typed_secret.is_empty());
        reg.open_settings(ev_loop.session_mut(), Some("general"))
            .expect("navigate back to general");
        assert!(
            reg.hub
                .as_ref()
                .unwrap()
                .switches
                .has_hidden_secret(reg.engine.scene(SurfaceRole::HubWindow).unwrap(), "general"),
            "(d) TextBox typing on another page must not leak into jelly secret"
        );
    }

    #[test]
    fn f21_t2_04_settings_window_unsaved_close_guard_and_esc_priority() {
        let _ro = ReadOnlyGuard::enabled();
        let _spring = SpringGlobalGuard::new();

        let (mut ev_loop, mut reg) = make_headless_registry(AppSettings::default());
        let orig_bounce = reg.state.settings.bounce;
        reg.open_settings(ev_loop.session_mut(), Some("general"))
            .expect("open_settings");

        {
            let hub = reg.hub.as_mut().unwrap();
            hub.switches.toggle_key(SettingKey::Bounce, false, 1.0);
            assert!(hub.has_unsaved_changes(&reg.state.settings, &reg.platform));
        }

        // CloseRequested opens UnappliedClose modal with 3 buttons
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::CloseRequested(SurfaceRole::HubWindow),
            1.1,
        );
        assert!(reg.open_surfaces.contains_key(&SurfaceRole::HubWindow));
        assert_eq!(
            reg.hub.as_ref().unwrap().dialog_open,
            Some(DialogKind::UnappliedClose)
        );
        {
            let scene = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
            for label in ["Keep editing", "Discard", "Apply and close"] {
                assert!(
                    find_visible_text(scene, scene.root, label).is_some(),
                    "missing modal choice '{label}'"
                );
            }
        }

        // Esc closes dialog first, NOT the Hub window
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::KeyDown {
                role: SurfaceRole::HubWindow,
                key: KeyCode::Escape,
                modifiers: Modifiers::default(),
            },
            1.2,
        );
        assert!(reg.open_surfaces.contains_key(&SurfaceRole::HubWindow));
        assert_eq!(reg.hub.as_ref().unwrap().dialog_open, None);

        // Re-trigger close guard and click "Discard" -> closes Hub without saving
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::CloseRequested(SurfaceRole::HubWindow),
            1.3,
        );
        let discard_node = {
            let scene = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
            find_visible_text(scene, scene.root, "Discard").expect("Discard button")
        };
        click_node(
            &mut reg,
            ev_loop.session_mut(),
            SurfaceRole::HubWindow,
            discard_node,
            1.4,
        );
        assert!(!reg.open_surfaces.contains_key(&SurfaceRole::HubWindow));
        assert!(reg.hub.is_none());
        assert_eq!(reg.state.settings.bounce, orig_bounce);
    }

    #[test]
    fn f21_t2_05_stream_viewer_pixel_bomb_and_concurrent_frame_drop_safety() {
        let _ro = ReadOnlyGuard::enabled();

        // (a) Oversized & corrupt JPEG rejection
        assert!(decode_bounded_jpeg(&[]).is_err());
        assert!(decode_bounded_jpeg(b"not-a-jpeg").is_err());

        let over_side = jpeg_with_sof0_dimensions(MAX_STREAM_SIDE as u16 + 1, 1);
        let err_side = decode_bounded_jpeg(&over_side).unwrap_err();
        assert!(err_side.contains("exceed max side"), "unexpected: {err_side}");

        // 2500 * 2500 = 6_250_000 > DEFAULT_MAX_STREAM_PIXELS (4_194_304), each side within MAX_STREAM_SIDE
        let over_pixels = jpeg_with_sof0_dimensions(2500, 2500);
        assert!(u64::from(2500u32) * u64::from(2500u32) > DEFAULT_MAX_STREAM_PIXELS);
        let err_px = decode_bounded_jpeg(&over_pixels).unwrap_err();
        assert!(err_px.contains("exceeds cap"), "unexpected: {err_px}");

        // (b) Busy decoder drops all 100 concurrent frames without OOM, then accepts next valid frame
        let (mut ev_loop, mut reg) = make_headless_registry(AppSettings::default());
        reg.open_stream_viewer(ev_loop.session_mut(), "Bob")
            .expect("open_stream_viewer");
        let valid = valid_1x1_jpeg();
        let disp: Arc<dyn UiDispatcher> = Arc::clone(&reg.dispatcher) as Arc<dyn UiDispatcher>;

        let mut sv = reg.stream_viewer.take().unwrap();
        sv.decoding.store(true, Ordering::SeqCst);
        for _ in 0..100 {
            assert!(!sv.submit_frame_async(valid.clone(), None, Arc::clone(&disp)));
        }
        assert_eq!(sv.dropped_frames, 100);
        assert!(!sv.got_frame);

        sv.decoding.store(false, Ordering::SeqCst);
        sv.submit_frame_sync(&valid, &mut reg.engine, 1.0)
            .expect("valid 1x1 JPEG succeeds once decoder is idle");
        assert!(sv.got_frame);
        assert_eq!(sv.frame_size, Some((1, 1)));
        reg.stream_viewer = Some(sv);
    }

    #[test]
    fn f21_t2_06_color_picker_boundary_pixel_and_shift_nudge_clamping() {
        let _ro = ReadOnlyGuard::enabled();

        let (w, h) = (100u32, 50u32);
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        // Bottom-left pixel (0, 49) = RGB(18, 52, 86) = #123456 -> BGRA [86, 52, 18, 255]
        let idx = (49 * w * 4) as usize;
        bgra[idx] = 86;
        bgra[idx + 1] = 52;
        bgra[idx + 2] = 18;
        bgra[idx + 3] = 255;
        let shot = ScreenImage {
            width: w as i32,
            height: h as i32,
            bgra,
        };

        let ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
        let dispatcher: Arc<dyn UiDispatcher> = Arc::new(AppUiDispatcher::new(
            std::thread::current().id(),
            ev_loop.wake_queue(),
            ev_loop.waker(),
        ));
        let platform = PlatformServices::none();
        let mut engine = UiEngine::new(
            RenderBackend::ForceCpu,
            Arc::clone(&platform.notch_window),
            dispatcher,
        );
        engine
            .attach_surface(SurfaceRole::ColorPickerOverlay, NativeWindow::Headless, w, h, 1.0)
            .expect("attach ColorPickerOverlay");

        let mut cp = ColorPickerWindow::build(&mut engine, shot, w, h, 1.0, false);
        assert_eq!((cp.x, cp.y), (50, 25));

        for _ in 0..20 {
            cp.on_key_down(&mut engine, KeyCode::Left, Modifiers::SHIFT);
        }
        for _ in 0..20 {
            cp.on_key_down(&mut engine, KeyCode::Down, Modifiers::SHIFT);
        }
        assert_eq!((cp.x, cp.y), (0, 49), "coordinates must clamp to [0..99, 0..49]");

        let (lx, ly) = cp.loupe_position();
        assert!(
            (0..w as i32).contains(&lx) && (0..h as i32).contains(&ly),
            "loupe position ({lx}, {ly}) escaped 100x50 screen bounds"
        );

        cp.on_key_down(&mut engine, KeyCode::Enter, Modifiers::default());
        assert!(cp.done);
        assert_eq!(
            cp.take_actions(),
            vec![ColorPickerAction::Picked {
                hex: "#123456".to_string(),
                r: 18,
                g: 52,
                b: 86,
                for_design_page: false,
            }]
        );
    }
}

// ============================================================================
// Feature #22 — `HOLM_SELFTEST`, CI Workflows & Footprint Tools (Tier 2)
// ============================================================================
pub mod f22 {
    use std::fs;
    #[cfg(target_os = "linux")]
    use std::process::Command;

    use holm_tests::{IsolatedHolmEnv, TempDir, holm_app_binary, workspace_root};
    #[cfg(target_os = "linux")]
    use holm_tests::write_rgba_png;

    #[cfg(target_os = "linux")]
    fn make_solid_rgba(w: u32, h: u32, px: [u8; 4]) -> Vec<u8> {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            rgba.extend_from_slice(&px);
        }
        rgba
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn f22_t2_01_compare_py_fails_on_dimension_mismatch() {
        let td = TempDir::new("f22-t2-01");
        let src = td.join("src");
        let out = td.join("out");

        write_rgba_png(
            &src.join("selftest-Linux/closed.png"),
            1120,
            74,
            &make_solid_rgba(1120, 74, [0, 0, 0, 255]),
        );
        write_rgba_png(
            &src.join("selftest-Windows/closed.png"),
            1120,
            74,
            &make_solid_rgba(1120, 74, [0, 0, 0, 255]),
        );
        write_rgba_png(
            &src.join("selftest-Linux/open.png"),
            1120,
            600,
            &make_solid_rgba(1120, 600, [0, 0, 0, 255]),
        );
        write_rgba_png(
            &src.join("selftest-Windows/open.png"),
            1120,
            604,
            &make_solid_rgba(1120, 604, [0, 0, 0, 255]),
        );

        let pycache = workspace_root().join("tools/selftest/__pycache__");
        let pycache_before = fs::metadata(&pycache).and_then(|m| m.modified()).ok();
        let res = Command::new("python3")
            .current_dir(workspace_root())
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .args(["-B", "tools/selftest/compare.py"])
            .arg(&src)
            .arg(&out)
            .output()
            .expect("run compare.py");
        assert_eq!(res.status.code(), Some(1));
        let stdout = String::from_utf8_lossy(&res.stdout);
        assert!(stdout.contains("sizes differ"), "stdout: {stdout}");
        assert_eq!(
            fs::metadata(&pycache).and_then(|m| m.modified()).ok(),
            pycache_before
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn f22_t2_02_compare_py_threshold_24_per_channel_and_alpha_zero_rgb_ignored() {
        // (a) >1% opaque pixels differ by +30 RGB (>= NOTICEABLE=24) -> exit 1 with 40x40 cell report
        let td_a = TempDir::new("f22-t2-02a");
        let src_a = td_a.join("src");
        let out_a = td_a.join("out");
        let closed = make_solid_rgba(1120, 74, [10, 10, 10, 255]);
        let open_base = make_solid_rgba(1120, 200, [10, 10, 10, 255]);
        let mut open_diff = open_base.clone();
        // Mutate top 10 rows (~5% of pixels) by +30 on R
        for y in 0..10u32 {
            for x in 0..1120u32 {
                let i = ((y * 1120 + x) * 4) as usize;
                open_diff[i] = 40;
            }
        }
        write_rgba_png(&src_a.join("selftest-Linux/closed.png"), 1120, 74, &closed);
        write_rgba_png(&src_a.join("selftest-Windows/closed.png"), 1120, 74, &closed);
        write_rgba_png(&src_a.join("selftest-Linux/open.png"), 1120, 200, &open_base);
        write_rgba_png(&src_a.join("selftest-Windows/open.png"), 1120, 200, &open_diff);

        let res_a = Command::new("python3")
            .current_dir(workspace_root())
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .args(["-B", "tools/selftest/compare.py"])
            .arg(&src_a)
            .arg(&out_a)
            .output()
            .expect("run compare.py subcase a");
        assert_eq!(res_a.status.code(), Some(1));
        let stdout_a = String::from_utf8_lossy(&res_a.stdout);
        assert!(stdout_a.contains("px in x "), "stdout_a: {stdout_a}");

        // (b) 50% of A=0 pixels differ (0,0,0,0) vs (255,255,255,0) -> exit 0 with 0.000% diff
        let td_b = TempDir::new("f22-t2-02b");
        let src_b = td_b.join("src");
        let out_b = td_b.join("out");
        let open_zero_black = make_solid_rgba(1120, 200, [0, 0, 0, 0]);
        let mut open_zero_half_white = open_zero_black.clone();
        for y in 0..100u32 {
            for x in 0..1120u32 {
                let i = ((y * 1120 + x) * 4) as usize;
                open_zero_half_white[i] = 255;
                open_zero_half_white[i + 1] = 255;
                open_zero_half_white[i + 2] = 255;
            }
        }
        write_rgba_png(&src_b.join("selftest-Linux/closed.png"), 1120, 74, &closed);
        write_rgba_png(&src_b.join("selftest-Windows/closed.png"), 1120, 74, &closed);
        write_rgba_png(
            &src_b.join("selftest-Linux/open.png"),
            1120,
            200,
            &open_zero_black,
        );
        write_rgba_png(
            &src_b.join("selftest-Windows/open.png"),
            1120,
            200,
            &open_zero_half_white,
        );

        let pycache = workspace_root().join("tools/selftest/__pycache__");
        let pycache_before = fs::metadata(&pycache).and_then(|m| m.modified()).ok();
        let res_b = Command::new("python3")
            .current_dir(workspace_root())
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .args(["-B", "tools/selftest/compare.py"])
            .arg(&src_b)
            .arg(&out_b)
            .output()
            .expect("run compare.py subcase b");
        assert!(res_b.status.success());
        let stdout_b = String::from_utf8_lossy(&res_b.stdout);
        assert!(
            stdout_b.contains("open.png: Linux vs Windows: 0.000% of pixels noticeably different"),
            "stdout_b: {stdout_b}"
        );
        assert_eq!(
            fs::metadata(&pycache).and_then(|m| m.modified()).ok(),
            pycache_before
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn f22_t2_03_compare_py_fails_when_required_image_missing() {
        let td = TempDir::new("f22-t2-03");
        let src = td.join("src");
        let out = td.join("out");

        let closed = make_solid_rgba(1120, 74, [0, 0, 0, 255]);
        let open = make_solid_rgba(1120, 200, [0, 0, 0, 255]);
        write_rgba_png(&src.join("selftest-Linux/closed.png"), 1120, 74, &closed);
        write_rgba_png(&src.join("selftest-Linux/open.png"), 1120, 200, &open);
        write_rgba_png(&src.join("selftest-Windows/closed.png"), 1120, 74, &closed);

        let pycache = workspace_root().join("tools/selftest/__pycache__");
        let pycache_before = fs::metadata(&pycache).and_then(|m| m.modified()).ok();
        let res = Command::new("python3")
            .current_dir(workspace_root())
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .args(["-B", "tools/selftest/compare.py"])
            .arg(&src)
            .arg(&out)
            .output()
            .expect("run compare.py");
        assert_eq!(res.status.code(), Some(1));
        let stdout = String::from_utf8_lossy(&res.stdout);
        assert!(stdout.contains("open.png: missing on Windows"), "stdout: {stdout}");
        assert_eq!(
            fs::metadata(&pycache).and_then(|m| m.modified()).ok(),
            pycache_before
        );
    }

    #[test]
    fn f22_t2_04_holm_selftest_non_writable_output_exits_nonzero_cleanly() {
        let env = IsolatedHolmEnv::new("f22-t2-04");
        let td = TempDir::new("f22-t2-04-blocked");
        let blocked = td.join("blocked-out");
        fs::write(&blocked, b"not-a-dir").expect("create blocking file");

        let mut cmd = env.command_headless(holm_app_binary());
        cmd.env("HOLM_SELFTEST", &blocked);
        let out = cmd.output().expect("run holm-app with blocked selftest path");
        assert!(!out.status.success(), "must exit non-zero on non-directory output path");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("Self-test failed:"), "stderr: {stderr}");
    }

    #[test]
    fn f22_t2_05_ci_release_and_dev_release_dual_os_completeness_guards() {
        let root = workspace_root();

        let release = fs::read_to_string(root.join(".github/workflows/release.yml")).unwrap();
        for tok in [
            "rid: win-x64",
            "rid: linux-x64",
            "for f in Holm.exe \"Holm-$VERSION-win-x64.zip\" \"Holm-$VERSION-linux-x64.tar.gz\"; do",
            "test -s \"assets/$f\"",
        ] {
            assert!(release.contains(tok), "release.yml missing guard '{tok}'");
        }

        let dev_rel = fs::read_to_string(root.join(".github/workflows/dev-release.yml")).unwrap();
        for tok in [
            "rid: win-x64",
            "rid: linux-x64",
            "Holm-$version-test-build.$build.exe",
            "Holm-$version-test-build.$build-linux-x64",
            "test -s \"release/$f\"",
        ] {
            assert!(dev_rel.contains(tok), "dev-release.yml missing guard '{tok}'");
        }

        let cross = fs::read_to_string(root.join(".github/workflows/cross-platform.yml")).unwrap();
        assert!(cross.matches("os: [windows-latest, ubuntu-latest]").count() >= 1);
        assert!(cross.contains("compare:"));

        let rust_ci = fs::read_to_string(root.join(".github/workflows/rust-ci.yml")).unwrap();
        assert!(rust_ci.matches("os: [ubuntu-latest, windows-latest]").count() >= 2);
        assert!(rust_ci.contains("compare:"));
        assert!(rust_ci.contains("contents: read"));
        assert!(rust_ci.contains("cancel-in-progress: true"));

        let fp = fs::read_to_string(root.join(".github/workflows/footprint.yml")).unwrap();
        assert!(fp.contains("measure:"));
        assert!(root.join("tools/measure-footprint.sh").is_file());

        #[cfg(target_os = "linux")]
        {
            let td = TempDir::new("f22-t2-05-fp");
            let missing_bin = td.join("does-not-exist");
            let out = Command::new("bash")
                .current_dir(&root)
                .env("TMPDIR", td.path())
                .args(["tools/measure-footprint.sh", "--bin"])
                .arg(&missing_bin)
                .output()
                .expect("run measure-footprint.sh with missing bin");
            assert_eq!(out.status.code(), Some(2));
        }
    }
}
