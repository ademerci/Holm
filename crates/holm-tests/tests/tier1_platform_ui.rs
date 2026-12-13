//! Tier 1 (Happy Path) opaque-box E2E tests for Features #16–#20
//! (`holm-platform`, `holm-platform-linux`, `holm-platform-windows`, `holm-ui`).
//!
//! Structured with per-feature submodules (`f16`..`f20`) so `E2E-M4b` can cleanly
//! append `mod f21` and `mod f22` at the bottom once `M5` lands.
// Some imports and values are used only by the Linux-only tests in this file.
#![cfg_attr(not(target_os = "linux"), allow(unused_imports, unused_variables))]

// ============================================================================
// Feature #16 — `holm-platform` Traits & `UnixIdentityPlatform` (Tier 1)
// ============================================================================
pub mod f16 {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::task::{Context, Poll, Waker};

    use holm_platform::{
        AudioOutput, BoxFuture, ClipPrivacy, ClipboardFormats, DeviceGlyphs, ForegroundWindow,
        IdentityPlatform, MediaKeysMath, NativeWindow, NotificationAccess, NotificationSnapshot,
        PlatformServices, PowerState, Subscription, UnixIdentityPlatform,
    };
    use holm_tests::TempDir;

    fn poll_ready<T>(mut fut: BoxFuture<'_, T>) -> T {
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => v,
            Poll::Pending => panic!("No* fallback future must resolve immediately"),
        }
    }

    #[test]
    fn f16_t1_01_platform_services_exposes_all_23_services_and_no_fallbacks() {
        let tmp = TempDir::new_private("f16-t1-01");
        let s = PlatformServices::none_in(tmp.path());

        // Exercise all 23 domain service fields on PlatformServices
        s.notch_window.make_overlay(NativeWindow::Headless);
        s.notch_window.set_hit_regions(NativeWindow::Headless, &[]);
        s.notch_window.set_keyboard(NativeWindow::Headless, false);
        s.notch_window.set_rounded_window_region(NativeWindow::Headless, 8);
        s.notch_window.keep_on_top(NativeWindow::Headless);
        s.notch_window.trim_memory();
        assert!(s.notch_window.begin_animation_timing().is_none());

        assert!(s.media.read_timeline().is_none());
        poll_ready(s.media.start_async());
        assert!(poll_ready(s.media.read_async()).is_none());
        assert!(poll_ready(s.media.read_cover_async()).is_none());
        s.media.play_pause();
        s.media.next();
        s.media.previous();

        assert!(s.audio.try_get_volume().is_none());
        assert!(!s.audio.meter_working());
        assert_eq!(s.audio.meter_bar(0, 8), 0.0);
        assert_eq!(s.audio.outputs(), (Vec::new(), None));
        assert!(!s.audio.set_default_output("default"));

        assert_eq!(s.power.read(), PowerState::default());

        assert!(s.bluetooth.scan_batteries().is_empty());
        assert!(s.bluetooth.paired().is_empty());
        assert!(!s.bluetooth.set_connected("dev-1", true));
        assert!(s.bluetooth.settings_link().is_none());
        assert_eq!(poll_ready(s.bluetooth.radio_async()), None);
        assert!(!poll_ready(s.bluetooth.set_radio_async(true)));

        assert!(!s.autostart.can_change());
        assert!(!s.autostart.is_enabled());

        assert!(s.clipboard.owner_process().is_none());

        assert!(!s.screen.can_read_text());
        assert!(!s.screen.hide_from_capture(NativeWindow::Headless, true));
        assert!(poll_ready(s.screen.capture_async(0, 0, 10, 10)).is_none());
        assert!(poll_ready(s.screen.read_text_async(Path::new("x.png"))).is_none());

        assert!(!s.app_volumes.supported());
        assert!(s.app_volumes.read().is_empty());

        assert_eq!(s.shell.system_drive(), "/");
        assert!(s.shell.screenshots_folder().is_none());

        assert_eq!(s.connectivity.online(), None);
        assert!(s.connectivity.current_link().is_none());

        s.caps_lock.start();
        s.caps_lock.stop();

        assert!(!s.hot_key.start());
        s.hot_key.stop();

        assert!(s.drives.present().is_empty());
        assert_eq!(s.drives.eject("E"), Some("Not supported here".to_string()));

        s.click_away.watch(true);
        s.click_away.watch(false);

        assert_eq!(s.foreground.read(0, 0, 100, 100), ForegroundWindow::default());

        assert!(s.sensors.in_use().is_empty());
        assert_eq!(s.sensors.try_get_microphone_mute(), None);

        assert_eq!(s.notifications.access(), NotificationAccess::Unavailable);
        assert!(!s.notifications.retains_toasts_across_restarts());
        assert!(s.notifications.access_hint().is_none());
        assert!(s.notifications.logo_of("app").is_none());
        poll_ready(s.notifications.start_async(false));
        assert_eq!(poll_ready(s.notifications.read_async()), NotificationSnapshot::default());

        let _acct = s.identity.account_name();

        assert!(!s.dictation.reports_listening());
        assert!(s.dictation.find_handy().is_none());
        assert!(!s.dictation.overlay_off());
        assert!(!poll_ready(
            s.dictation.install_async(Arc::new(AtomicBool::new(false)))
        ));

        assert!(!s.media_keys.is_supported());
        assert!(!s.location.is_supported());
        assert!(poll_ready(s.location.try_get_approximate_async()).is_none());

        s.sound.play_alarm();
        s.sound.play_wav(&[]);

        // Also check DeviceGlyphs / AudioOutput constants and PlatformServices::none()
        assert_eq!(DeviceGlyphs::HEADPHONES, "\u{E7F6}");
        assert_eq!(AudioOutput::SPEAKERS, "\u{E7F5}");
        let default_services = PlatformServices::none();
        assert!(!default_services.location.is_supported());
        let sub = Subscription::empty();
        drop(sub);
    }

    #[test]
    fn f16_t1_02_unix_identity_protect_unprotect_roundtrip_and_0x01_envelope() {
        let tmp = TempDir::new("f16-t1-02");
        let vault_dir = tmp.join("vault");
        let id = UnixIdentityPlatform::new(&vault_dir);
        let plaintext = b"holm-identity-roundtrip-payload";
        let entropy = b"WinNotch friends key";

        let sealed = id.protect(plaintext, entropy).expect("protect");
        assert_eq!(sealed.len(), 29 + plaintext.len());
        assert_eq!(sealed[0], 0x01);

        let recovered = id.unprotect(&sealed, entropy).expect("unprotect");
        assert_eq!(recovered, plaintext);

        assert_eq!(id.key_file(), vault_dir.join("secret.key"));
        let key_meta = std::fs::metadata(id.key_file()).expect("secret.key metadata");
        assert_eq!(key_meta.len(), 32);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let key_mode = key_meta.permissions().mode() & 0o777;
            let dir_mode = std::fs::metadata(&vault_dir)
                .expect("dir metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(key_mode, 0o600, "secret.key must be mode 0600");
            assert_eq!(dir_mode, 0o700, "vault dir must be mode 0700");
        }
    }

    #[test]
    fn f16_t1_03_clipboard_formats_judge_privacy_markers() {
        assert_eq!(
            ClipboardFormats::judge(["ExcludeClipboardContentFromMonitorProcessing"], None),
            ClipPrivacy::Private
        );
        assert_eq!(
            ClipboardFormats::judge(["x-kde-passwordManagerHint"], None),
            ClipPrivacy::Private
        );
        assert_eq!(
            ClipboardFormats::judge(["Clipboard Viewer Ignore"], None),
            ClipPrivacy::Skip
        );
        assert_eq!(
            ClipboardFormats::judge(std::iter::empty::<&str>(), Some(false)),
            ClipPrivacy::Skip
        );
        assert_eq!(
            ClipboardFormats::judge(["text/plain"], None),
            ClipPrivacy::Keep
        );
    }

    #[test]
    fn f16_t1_04_media_keys_math_two_percent_step_quantization() {
        let cases = [
            (0.0_f32, true, 0.02_f32),
            (0.50, true, 0.52),
            (0.51, true, 0.52),
            (0.51, false, 0.50),
            (1.0, true, 1.0),
            (0.0, false, 0.0),
        ];
        for (level, up, expected) in cases {
            let actual = MediaKeysMath::step(level, up);
            assert!(
                (actual - expected).abs() < 1e-5,
                "MediaKeysMath::step({level}, {up}) = {actual}, expected {expected}"
            );
        }
    }

    #[test]
    fn f16_t1_05_unix_identity_account_name_gecos_and_fallback() {
        let passwd = "\
root:x:0:0:root:/root:/bin/bash
lena:x:1000:1000:Lena Hoffmann,Room 4,555-0100,:/home/lena:/bin/bash
blankgecos:x:1001:1001:,,,:/home/blank:/bin/bash
longuser:x:1002:1002:Alexandria Maximiliana von Hohenberg-Schwarzenberg,1:/home/long:/bin/bash
";
        assert_eq!(
            UnixIdentityPlatform::parse_gecos_name(passwd, "lena").as_deref(),
            Some("Lena Hoffmann")
        );
        assert_eq!(
            UnixIdentityPlatform::parse_gecos_name(passwd, "blankgecos"),
            None
        );
        assert_eq!(
            UnixIdentityPlatform::parse_gecos_name(passwd, "missing"),
            None
        );
        let long_name = UnixIdentityPlatform::parse_gecos_name(passwd, "longuser")
            .expect("non-empty GECOS");
        assert!(long_name.starts_with("Alexandria"));

        let tmp = TempDir::new_private("f16-t1-05");
        let id = UnixIdentityPlatform::new(tmp.path());
        let name = id.account_name();
        assert!(!name.trim().is_empty() || std::env::var_os("USER").is_none());
    }
}

// ============================================================================
// Feature #17 — `holm-platform-linux` Backend (Tier 1)
// ============================================================================
#[cfg(target_os = "linux")]
pub mod f17 {
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    use holm_core::system::app_volume_list::AppVolumeList;
    use holm_platform::{
        AutostartPlatform, DeviceGlyphs, PowerPlatform, PowerState,
    };
    use holm_platform_linux::bus::Bus;
    use holm_platform_linux::{
        LinuxAppVolumePlatform, LinuxAutostartPlatform, LinuxBluetoothPlatform,
        LinuxMediaPlatform, LinuxNotificationsPlatform, LinuxPlatformServices,
        LinuxPowerPlatform, LinuxRemovableDrivesPlatform, LinuxScreenPlatform,
        LinuxShellPlatform, LinuxSoundPlatform,
    };
    use holm_tests::TempDir;
    use zbus::zvariant::Value;

    fn write_sysfs_node(root: &Path, name: &str, entries: &[(&str, &str)]) {
        let dir = root.join(name);
        fs::create_dir_all(&dir).expect("create sysfs node");
        for (k, v) in entries {
            fs::write(dir.join(k), format!("{v}\n")).expect("write sysfs entry");
        }
    }

    fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("png header");
            writer.write_image_data(rgba).expect("png data");
        }
        out
    }

    #[test]
    fn f17_t1_01_sysfs_power_supply_parsing_all_laptop_and_ac_cases() {
        // (a) AC offline + BAT0 73% Discharging
        let dir_a = TempDir::new("f17-t1-01a");
        write_sysfs_node(dir_a.path(), "AC", &[("type", "Mains"), ("online", "0")]);
        write_sysfs_node(
            dir_a.path(),
            "BAT0",
            &[("type", "Battery"), ("capacity", "73"), ("status", "Discharging")],
        );
        let p_a = LinuxPowerPlatform::with_folder(dir_a.path(), Bus::custom(None)).read();
        assert_eq!(
            p_a,
            PowerState {
                has_battery: true,
                percent: 73,
                on_ac: false,
                charging: false,
            }
        );

        // (b) ADP1 online + BAT0 40% Charging
        let dir_b = TempDir::new("f17-t1-01b");
        write_sysfs_node(dir_b.path(), "ADP1", &[("type", "Mains"), ("online", "1")]);
        write_sysfs_node(
            dir_b.path(),
            "BAT0",
            &[("type", "Battery"), ("capacity", "40"), ("status", "Charging")],
        );
        let p_b = LinuxPowerPlatform::with_folder(dir_b.path(), Bus::custom(None)).read();
        assert_eq!(
            p_b,
            PowerState {
                has_battery: true,
                percent: 40,
                on_ac: true,
                charging: true,
            }
        );

        // (c) AC online + BAT0 100% Full
        let dir_c = TempDir::new("f17-t1-01c");
        write_sysfs_node(dir_c.path(), "AC", &[("type", "Mains"), ("online", "1")]);
        write_sysfs_node(
            dir_c.path(),
            "BAT0",
            &[("type", "Battery"), ("capacity", "100"), ("status", "Full")],
        );
        let p_c = LinuxPowerPlatform::with_folder(dir_c.path(), Bus::custom(None)).read();
        assert_eq!(
            p_c,
            PowerState {
                has_battery: true,
                percent: 100,
                on_ac: true,
                charging: false,
            }
        );

        // (d) Multi-battery BAT0=100, BAT1=41 -> rounded avg 71%
        let dir_d = TempDir::new("f17-t1-01d");
        write_sysfs_node(dir_d.path(), "AC", &[("type", "Mains"), ("online", "0")]);
        write_sysfs_node(
            dir_d.path(),
            "BAT0",
            &[("type", "Battery"), ("capacity", "100"), ("status", "Discharging")],
        );
        write_sysfs_node(
            dir_d.path(),
            "BAT1",
            &[("type", "Battery"), ("capacity", "41"), ("status", "Discharging")],
        );
        let p_d = LinuxPowerPlatform::with_folder(dir_d.path(), Bus::custom(None)).read();
        assert_eq!(p_d.percent, 71);
        assert!(p_d.has_battery && !p_d.on_ac && !p_d.charging);

        // (e) No Mains entry + BAT0 "Not charging" -> on_ac = true
        let dir_e = TempDir::new("f17-t1-01e");
        write_sysfs_node(
            dir_e.path(),
            "BAT0",
            &[("type", "Battery"), ("capacity", "80"), ("status", "Not charging")],
        );
        let p_e = LinuxPowerPlatform::with_folder(dir_e.path(), Bus::custom(None)).read();
        assert_eq!(
            p_e,
            PowerState {
                has_battery: true,
                percent: 80,
                on_ac: true,
                charging: false,
            }
        );
    }

    #[test]
    fn f17_t1_02_bluetooth_glyphs_mpris_fallback_and_zvariant_helpers() {
        assert_eq!(
            LinuxBluetoothPlatform::glyph_for("audio-headset"),
            DeviceGlyphs::HEADPHONES
        );
        assert_eq!(
            LinuxBluetoothPlatform::glyph_for("input-mouse"),
            DeviceGlyphs::MOUSE
        );
        assert_eq!(
            LinuxBluetoothPlatform::glyph_for("input-keyboard"),
            DeviceGlyphs::KEYBOARD
        );
        assert_eq!(
            LinuxBluetoothPlatform::glyph_for("input-gaming"),
            DeviceGlyphs::CONTROLLER
        );
        assert_eq!(LinuxBluetoothPlatform::glyph_for("phone"), DeviceGlyphs::PHONE);
        assert_eq!(
            LinuxBluetoothPlatform::glyph_for("unknown-device"),
            DeviceGlyphs::OTHER
        );

        assert_eq!(
            LinuxMediaPlatform::fallback_name("org.mpris.MediaPlayer2.spotify"),
            "Spotify"
        );
        assert_eq!(
            LinuxMediaPlatform::fallback_name("org.mpris.MediaPlayer2.firefox.instance_1_23"),
            "Firefox"
        );

        assert_eq!(holm_platform_linux::media::number(&Value::from(42_i64)), Some(42.0));
        assert_eq!(holm_platform_linux::media::number(&Value::from(99_u64)), Some(99.0));
        assert_eq!(holm_platform_linux::media::number(&Value::from(1.25_f64)), Some(1.25));
        assert_eq!(holm_platform_linux::media::number(&Value::from(7_u8)), Some(7.0));
        assert_eq!(holm_platform_linux::media::number(&Value::from("nope")), None);

        let arr_val: Value<'_> = vec!["A", "", "B"].into();
        assert_eq!(LinuxMediaPlatform::join_strings(&arr_val), "A, B");
        assert_eq!(
            LinuxMediaPlatform::join_strings(&Value::from("Solo")),
            "Solo"
        );
        assert!(
            LinuxMediaPlatform::rank_player("Playing", true, true)
                > LinuxMediaPlatform::rank_player("Paused", true, false)
        );
    }

    #[test]
    fn f17_t1_03_pulseaudio_app_volume_grouping_and_hicolor_icon_lookup() {
        let sessions = vec![
            LinuxAppVolumePlatform::session(
                "Firefox",
                "/usr/lib/firefox/firefox",
                "100",
                "video",
                0.8,
                false,
                false,
            ),
            LinuxAppVolumePlatform::session(
                "Firefox",
                "/usr/lib/firefox/firefox",
                "100",
                "video",
                0.5,
                false,
                true,
            ),
            LinuxAppVolumePlatform::session(
                "Spotify",
                "/usr/bin/spotify",
                "200",
                "music",
                0.6,
                true,
                true,
            ),
            LinuxAppVolumePlatform::session(
                "GNOME Shell",
                "/usr/bin/gnome-shell",
                "300",
                "event",
                1.0,
                false,
                false,
            ),
        ];

        let grouped = AppVolumeList::build(&sessions, 999_999);
        assert_eq!(grouped.len(), 2, "event role stream must be excluded");
        let ff = grouped.iter().find(|a| a.name == "Firefox").expect("Firefox");
        assert!(ff.playing);
        assert!((ff.volume - 0.8).abs() < 1e-5);
        assert_eq!(ff.sessions.len(), 2);

        let sp = grouped.iter().find(|a| a.name == "Spotify").expect("Spotify");
        assert!(sp.muted);
        assert!(!sp.playing);

        let root = TempDir::new("f17-t1-03-icons");
        let p256 = root.join("256x256/apps");
        let p48 = root.join("48x48/apps");
        fs::create_dir_all(&p256).unwrap();
        fs::create_dir_all(&p48).unwrap();
        fs::write(p256.join("firefox.png"), b"256").unwrap();
        let expected_48 = p48.join("firefox.png");
        fs::write(&expected_48, b"48").unwrap();

        let found = LinuxAppVolumePlatform::find_icon("firefox", Some(&[root.path().to_path_buf()]));
        assert_eq!(found, Some(expected_48.to_string_lossy().into_owned()));
    }

    #[test]
    fn f17_t1_04_linux_autostart_desktop_lifecycle_and_exec_escaping() {
        let dir = TempDir::new("f17-t1-04");
        let desktop_file = dir.join("autostart/holm.desktop");
        let autostart = LinuxAutostartPlatform::with_file(desktop_file.clone());

        assert!(autostart.can_change());
        assert!(!autostart.is_enabled());

        autostart.set(true);
        assert!(autostart.is_enabled());
        let content = fs::read_to_string(&desktop_file).expect("read holm.desktop");
        assert!(content.contains("[Desktop Entry]"));
        assert!(content.contains("Exec="));

        autostart.set(false);
        assert!(!autostart.is_enabled());
        assert!(!desktop_file.exists());

        let escaped = LinuxAutostartPlatform::exec_line(&[
            "/opt/my apps/Holm".to_string(),
            "a\"b$c".to_string(),
        ]);
        assert_eq!(escaped.as_deref(), Some("\"/opt/my apps/Holm\" \"a\\\"b\\$c\""));
    }

    #[test]
    fn f17_t1_05_shell_user_dirs_mounts_sound_wav_and_screenshot_crop() {
        assert_eq!(
            LinuxShellPlatform::download_dir(
                &["XDG_DOWNLOAD_DIR=\"$HOME/Downloads\""],
                "/home/me"
            ),
            Some("/home/me/Downloads".to_string())
        );
        assert_eq!(
            LinuxShellPlatform::download_dir(
                &["XDG_DOWNLOAD_DIR=\"/data/Herunterladen/\""],
                "/home/me"
            ),
            Some("/data/Herunterladen".to_string())
        );

        let tmp = TempDir::new("f17-t1-05");
        let mounts = tmp.join("mounts");
        fs::write(
            &mounts,
            "/dev/sda1 / ext4 rw,relatime 0 0\n/dev/sdb1 /run/media/me/MY\\040STICK vfat rw 0 0\n",
        )
        .unwrap();
        assert!(LinuxRemovableDrivesPlatform::is_mount_point(
            "/run/media/me/MY STICK",
            mounts.to_str().unwrap()
        ));

        let wav = LinuxSoundPlatform::tone(880.0, 0.12, 0.10, 3);
        assert!(wav.len() > 44);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        let riff_size = u32::from_le_bytes(wav[4..8].try_into().unwrap()) as usize;
        assert_eq!(riff_size, wav.len() - 8);
        let rate = u32::from_le_bytes(wav[24..28].try_into().unwrap());
        assert_eq!(rate, 22_050);
        let data_size = u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize;
        assert_eq!(data_size, wav.len() - 44);
        assert!(wav[44..].iter().any(|&b| b != 0));

        // 200x100 PNG: left half blue, right half coral [R=240, G=80, B=40, A=255]
        let mut rgba = vec![0u8; 200 * 100 * 4];
        for y in 0..100usize {
            for x in 0..200usize {
                let idx = (y * 200 + x) * 4;
                if x < 100 {
                    rgba[idx..idx + 4].copy_from_slice(&[10, 20, 200, 255]);
                } else {
                    rgba[idx..idx + 4].copy_from_slice(&[240, 80, 40, 255]);
                }
            }
        }
        let encoded = encode_rgba_png(200, 100, &rgba);
        let cropped = LinuxScreenPlatform::decode_image(&encoded, 100, 0, 100, 100, true)
            .expect("decode cropped 100x100");
        assert_eq!((cropped.width, cropped.height), (100, 100));
        assert_eq!(cropped.bgra.len(), 100 * 100 * 4);
        // BGRA pixel order with alpha forced to 0xFF
        assert_eq!(&cropped.bgra[0..4], &[40, 80, 240, 0xFF]);
    }

    #[test]
    fn f17_t1_06_notifications_parse_notify_and_linux_platform_services_wiring() {
        let lines = [
            "   string \"discord\"",
            "   uint32 0",
            "   string \"/tmp/discord.png\"",
            "   string \"Alice \"Al\"\"",
            "   string \"hey there",
            "second \"line\"\"",
            "   array [",
            "      dict entry(",
            "         string \"desktop-entry\"",
            "         variant             string \"discord\"",
            "      )",
            "   ]",
            "   int32 -1",
        ];
        for end in 1..lines.len() {
            assert!(!LinuxNotificationsPlatform::is_last_argument(&lines[..end]));
        }
        assert!(LinuxNotificationsPlatform::is_last_argument(&lines));

        let parsed = LinuxNotificationsPlatform::parse_notify(&lines).expect("parse Notify");
        assert_eq!(parsed.app, "discord");
        assert_eq!(parsed.icon, "/tmp/discord.png");
        assert_eq!(parsed.summary, "Alice \"Al\"");
        assert_eq!(parsed.body, "hey there\nsecond \"line\"");
        assert_eq!(parsed.desktop_entry.as_deref(), Some("discord"));

        let tmp = TempDir::new_private("f17-t1-06");
        let linux_services = LinuxPlatformServices::build_in(tmp.path());
        let services = linux_services.into_platform_services();
        assert!(!services.media_keys.is_supported());
        assert!(!services.location.is_supported());
        assert!(Arc::strong_count(&services.identity) >= 1);
    }
}

// ============================================================================
// Feature #18 — `holm-platform-windows` Backend & Cross-Compile (Tier 1)
// ============================================================================
pub mod f18 {
    use std::fs;
    use std::process::Command;

    use holm_core::notify::NotificationBadges;
    use holm_core::updates::pe_check::{self, VersionTuple};
    use holm_platform::NotificationAccess;
    use holm_platform_windows::logic::identity::{
        ACCOUNT_ENTROPY, CRYPTPROTECT_UI_FORBIDDEN, FRIENDS_KEY_ENTROPY, truncate_display_name,
    };
    use holm_platform_windows::logic::notifications::{
        BadgeRow, ToastRow, access_hint, build_snapshot_from_rows, should_query_toasts,
        stamp_changed,
    };
    use holm_platform_windows::logic::store::{
        STORE_PACKAGE_FAMILY, is_holm_process_name, matches_store_package_family,
        should_check_store_instance,
    };
    use holm_tests::{PeFixtureBuilder, TempDir, workspace_root};

    #[test]
    fn f18_t1_01_windows_crate_cross_os_isolation_and_target_check() {
        assert_eq!(
            holm_platform_windows::is_supported(),
            cfg!(target_os = "windows")
        );

        let root = workspace_root();
        let win_cargo = fs::read_to_string(root.join("crates/holm-platform-windows/Cargo.toml"))
            .expect("read holm-platform-windows Cargo.toml");
        assert!(
            win_cargo.contains("[target.'cfg(target_os = \"windows\")'.dependencies]"),
            "Win32/COM deps must stay cfg(target_os = \"windows\") gated"
        );

        let workflow = fs::read_to_string(root.join(".github/workflows/cross-platform.yml"))
            .expect("read cross-platform.yml");
        assert!(workflow.contains("windows-latest"));
        assert!(workflow.contains("ubuntu-latest"));

        // Verify installed rustup targets cleanly; if a Windows target is installed, check it
        // in an isolated TempDir so we never contend on the shared target/ lock.
        if let Ok(out) = Command::new("rustup")
            .args(["target", "list", "--installed"])
            .current_dir(&root)
            .output()
            && out.status.success()
        {
            let installed = String::from_utf8_lossy(&out.stdout);
            for target in ["x86_64-pc-windows-msvc", "x86_64-pc-windows-gnu"] {
                if installed.lines().any(|l| l.trim() == target) {
                    let td = TempDir::new("f18-win-check");
                    let chk = Command::new("cargo")
                        .args([
                            "check",
                            "-p",
                            "holm-platform-windows",
                            "--target",
                            target,
                            "--offline",
                            "--target-dir",
                        ])
                        .arg(td.path())
                        .current_dir(&root)
                        .output()
                        .expect("cargo check windows target");
                    assert!(
                        chk.status.success(),
                        "cargo check --target {target} failed: {}",
                        String::from_utf8_lossy(&chk.stderr)
                    );
                }
            }
        }
    }

    #[test]
    fn f18_t1_02_windows_pe_metadata_product_name_and_file_version_contract() {
        let root = workspace_root();
        let workspace_toml = fs::read_to_string(root.join("Cargo.toml")).expect("read Cargo.toml");
        let version_str = workspace_toml
            .lines()
            .find_map(|l| l.trim().strip_prefix("version = "))
            .map(|v| v.trim().trim_matches('"'))
            .expect("workspace version");
        let parsed = VersionTuple::parse(version_str).expect("parse workspace version");

        let build_rs =
            fs::read_to_string(root.join("crates/holm-app/build.rs")).expect("read build.rs");
        assert!(build_rs.contains("ProductName") && build_rs.contains("\"Holm\""));
        assert!(build_rs.contains("FileVersion"));

        let fixture = PeFixtureBuilder::for_holm(parsed).build();
        let info = pe_check::inspect_pe_bytes(&fixture).expect("inspect PE fixture");
        assert_eq!(info.product_name.as_deref(), Some("Holm"));
        assert_eq!(info.file_version, parsed);

        let dir = TempDir::new("f18-t1-02");
        let exe_path = dir.join("Holm.exe");
        fs::write(&exe_path, &fixture).unwrap();
        pe_check::validate_holm_executable(&exe_path, &parsed).expect("validate PE exe");

        // If a real Windows holm-app.exe artifact already exists on disk, validate it too.
        for rel in ["target/release/holm-app.exe", "target/debug/holm-app.exe"] {
            let bin = root.join(rel);
            if bin.is_file() {
                pe_check::validate_holm_executable(&bin, &parsed)
                    .unwrap_or_else(|e| panic!("real {rel} failed PE check: {e}"));
            }
        }
    }

    #[test]
    fn f18_t1_03_windows_dpapi_entropy_contract_and_display_name_truncation() {
        assert_eq!(FRIENDS_KEY_ENTROPY, b"WinNotch friends key");
        assert_eq!(FRIENDS_KEY_ENTROPY.len(), 20);
        assert_eq!(ACCOUNT_ENTROPY, b"Holm account");
        assert_eq!(ACCOUNT_ENTROPY.len(), 12);
        assert_eq!(CRYPTPROTECT_UI_FORBIDDEN, 0x1);

        assert_eq!(truncate_display_name("  Alice  ", "alice"), "Alice");
        assert_eq!(truncate_display_name("   ", "fallback_user"), "fallback_user");
        let over_40 = "A".repeat(60);
        assert_eq!(truncate_display_name(&over_40, "u").chars().count(), 40);

        #[cfg(target_os = "windows")]
        {
            use holm_platform::IdentityPlatform;
            use holm_platform_windows::WindowsIdentityPlatform;
            let id = WindowsIdentityPlatform::new();
            let sealed = id.protect(b"hello-dpapi", FRIENDS_KEY_ENTROPY).expect("DPAPI protect");
            let plain = id.unprotect(&sealed, FRIENDS_KEY_ENTROPY).expect("DPAPI unprotect");
            assert_eq!(plain, b"hello-dpapi");
            assert!(!id.account_name().is_empty());
        }
    }

    #[test]
    fn f18_t1_04_notification_badges_48b_shm_stamp_and_sqlite_row_folding() {
        assert_eq!(NotificationBadges::DATABASE, "wpndatabase.db");
        assert_eq!(NotificationBadges::SHM_HEADER_LEN, 48);
        assert!(NotificationBadges::BADGE_QUERY.contains("Type = 'badge'"));
        assert!(NotificationBadges::TOAST_QUERY.contains("Type = 'toast'"));

        let dir = TempDir::new("f18-t1-04");
        fs::write(dir.join("wpndatabase.db"), b"sqlite-db-v1").unwrap();
        fs::write(dir.join("wpndatabase.db-wal"), b"wal-v1").unwrap();
        let mut shm = vec![0x11u8; 48];
        shm.extend_from_slice(b"tail-ignored-past-48");
        fs::write(dir.join("wpndatabase.db-shm"), &shm).unwrap();

        let stamp1 = NotificationBadges::stamp(Some(dir.path())).expect("stamp1");
        assert!(!stamp_changed(Some(&stamp1), Some(&stamp1)));

        // Mutating byte within first 48 bytes changes stamp
        shm[47] ^= 0xFF;
        fs::write(dir.join("wpndatabase.db-shm"), &shm).unwrap();
        let stamp2 = NotificationBadges::stamp(Some(dir.path())).expect("stamp2");
        assert!(stamp_changed(Some(&stamp1), Some(&stamp2)));

        // Mutating bytes at offset >= 48 does NOT change stamp (only 48-byte header is hashed)
        shm[48] ^= 0xFF;
        shm[55] ^= 0x5A;
        fs::write(dir.join("wpndatabase.db-shm"), &shm).unwrap();
        let stamp3 = NotificationBadges::stamp(Some(dir.path())).expect("stamp3");
        assert!(!stamp_changed(Some(&stamp2), Some(&stamp3)));
        assert_eq!(stamp2, stamp3);

        let badge_rows = vec![
            BadgeRow {
                primary_id: "Discord.App".into(),
                payload: r#"<badge value="2"/>"#.into(),
                id: "1".into(),
                arrival_time: "100".into(),
            },
            BadgeRow {
                primary_id: "discord.app".into(),
                payload: r#"<badge value="7"/>"#.into(),
                id: "2".into(),
                arrival_time: "200".into(),
            },
        ];
        let toast_rows = vec![ToastRow {
            rowid: "1".into(),
            id: "10".into(),
            arrival_time: "300".into(),
            payload: b"<toast><text>Ping</text></toast>".to_vec(),
        }];
        let (snap, fp1) = build_snapshot_from_rows(&badge_rows, &toast_rows, None);
        let badges = snap.badges.expect("badges");
        assert_eq!(badges.len(), 1);
        assert_eq!(badges.get("discord.app").map(String::as_str), Some("7"));
        assert!(!should_query_toasts(Some(&fp1), Some(&fp1)));
        assert!(should_query_toasts(Some("new-fp"), Some(&fp1)));
        assert!(access_hint(NotificationAccess::Denied).is_some());
        assert!(access_hint(NotificationAccess::Unavailable).is_some());
    }

    #[test]
    fn f18_t1_05_store_package_family_and_system32_dll_search_hygiene() {
        assert_eq!(
            STORE_PACKAGE_FAMILY,
            "HolmTeam.HolmforWindows_2jmhnt2pkv2gj"
        );
        assert!(matches_store_package_family(
            "holmteam.holmforwindows_2JMHNT2PKV2GJ"
        ));
        assert!(!matches_store_package_family("Other.App_123"));
        assert!(should_check_store_instance(None));
        assert!(!should_check_store_instance(Some("/tmp/holm_data")));
        assert!(is_holm_process_name("Holm.exe"));
        assert!(is_holm_process_name("holm.EXE"));
        assert!(is_holm_process_name("Holm"));
        assert!(!is_holm_process_name("Other.exe"));

        let root = workspace_root();
        let dll_sec = fs::read_to_string(
            root.join("crates/holm-platform-windows/src/win32/dll_security.rs"),
        )
        .expect("read dll_security.rs");
        assert!(dll_sec.contains("LOAD_LIBRARY_SEARCH_DEFAULT_DIRS"));
        assert!(dll_sec.contains("LOAD_LIBRARY_SEARCH_SYSTEM32"));

        let win_sqlite =
            fs::read_to_string(root.join("crates/holm-platform-windows/src/win32/win_sqlite.rs"))
                .expect("read win_sqlite.rs");
        assert!(win_sqlite.contains("winsqlite3.dll"));
        assert!(win_sqlite.contains("load_system32_dll"));

        let cam_act = fs::read_to_string(
            root.join("crates/holm-platform-windows/src/win32/camera_activity.rs"),
        )
        .expect("read camera_activity.rs");
        assert!(cam_act.contains("mfsensorgroup.dll"));
        assert!(cam_act.contains("load_system32_dll"));
    }
}

// ============================================================================
// Feature #19 — `holm-ui` Layout, Text & Dual Renderer (Tier 1)
// ============================================================================
pub mod f19 {
    use std::collections::BTreeSet;
    use std::fs;
    use std::io::Cursor;
    use std::sync::{Arc, Mutex};

    use holm_platform::{HitRect, NativeWindow};
    use holm_tests::{EnvVarGuard, TempDir, workspace_root};
    use holm_ui::{
        Affine2D, BUNDLED_FONT_BLOBS, Brush, ClipShape, ClipboardBridge, Color32, CpuRenderer,
        CursorKind, DisplayCommand, DisplayList, FontRegistry, GradientStop, KeyCode, LineCap,
        LineJoin, Modifiers, NoClipboardBridge, NodeKind, NodeTransform, PatternKey,
        PointerButton, Rect, RenderBackend, RenderError, RwhPlatformWindow, Scene, ScrollData,
        SurfaceRole, TextEngine, TextInputState, TextStyle, TextureStore, UiEngine,
        VectorPathBuilder, WgpuRenderer, native_win32_window, native_window_from_rwh,
        parse_font_metadata,
    };
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
    use taffy::prelude::*;

    fn decode_png_rgba(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND);
        let mut reader = decoder.read_info().expect("png header");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("buf size")];
        let info = reader.next_frame(&mut buf).expect("png frame");
        assert_eq!(info.color_type, png::ColorType::Rgba);
        buf.truncate(info.buffer_size());
        (info.width, info.height, buf)
    }

    fn px_at(buf: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let idx = ((y * width + x) * 4) as usize;
        [buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3]]
    }

    fn parse_icons_txt_codepoints() -> BTreeSet<char> {
        let path = workspace_root().join("tools/icon-font/icons.txt");
        let content = fs::read_to_string(&path).expect("read tools/icon-font/icons.txt");
        let mut out = BTreeSet::new();
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(hex) = trimmed.split_whitespace().next()
                && let Ok(cp) = u32::from_str_radix(hex, 16)
                && let Some(ch) = char::from_u32(cp)
            {
                out.insert(ch);
            }
        }
        out
    }

    #[test]
    fn f19_t1_01_bundled_fonts_and_91_holm_icons_glyph_coverage() {
        let mut inter_weights = BTreeSet::new();
        let mut saw_icons = false;
        let mut saw_plex = false;
        let mut saw_spectral = false;
        let mut icons_blob: Option<&[u8]> = None;

        for &(name, bytes) in BUNDLED_FONT_BLOBS {
            let meta = parse_font_metadata(bytes)
                .unwrap_or_else(|| panic!("failed to parse font metadata for {name}"));
            if meta.family == "Inter" {
                inter_weights.insert(meta.weight);
            } else if meta.family == "Holm Icons" {
                saw_icons = true;
                icons_blob = Some(bytes);
            } else if meta.family == "IBM Plex Mono" {
                saw_plex = true;
            } else if meta.family == "Spectral" {
                saw_spectral = true;
            }
        }

        assert_eq!(
            inter_weights.into_iter().collect::<Vec<_>>(),
            vec![250, 300, 400, 500, 600, 700]
        );
        assert!(saw_icons && saw_plex && saw_spectral);

        let icons_bytes = icons_blob.expect("Holm Icons blob");
        let codepoints = parse_icons_txt_codepoints();
        assert_eq!(codepoints.len(), 91, "icons.txt defines 91 icon codepoints");
        for ch in &codepoints {
            assert!(
                FontRegistry::bundled_has_glyph(icons_bytes, *ch),
                "HolmIcons.ttf missing U+{:04X}",
                *ch as u32
            );
            assert!(FontRegistry::bundled_glyph_id(icons_bytes, *ch).is_some());
        }

        let mut engine = TextEngine::new(false);
        for (family, sample) in [
            ("sans", "09:41 Monday"),
            ("plex", "cargo test"),
            ("spectral", "Skokholm"),
            ("icons", "\u{E7F6}\u{E768}"),
        ] {
            let style = TextStyle {
                font_family: family.into(),
                font_size: 14.0,
                ..Default::default()
            };
            let layout = engine.layout_text(sample, &style, None);
            assert!(layout.width > 0.0 && layout.height > 0.0);
            assert!(!layout.runs.is_empty());
        }
    }

    #[test]
    fn f19_t1_02_unhinted_greyscale_text_shaping_consistency() {
        let mut engine_a = TextEngine::new(false);
        let mut engine_b = TextEngine::new(false);
        let style = TextStyle {
            font_family: "sans".into(),
            font_size: 16.0,
            color: Color32::WHITE,
            ..Default::default()
        };
        let text = "09:41 Monday, November 16";
        let layout_a = engine_a.layout_text(text, &style, None);
        let layout_b = engine_b.layout_text(text, &style, None);
        assert!((layout_a.width - layout_b.width).abs() < 1e-4);
        assert!((layout_a.height - layout_b.height).abs() < 1e-4);

        let mut list = DisplayList::new();
        list.push(DisplayCommand::FillRoundedRect {
            rect: Rect::new(0.0, 0.0, 280.0, 40.0),
            radii: [0.0; 4],
            brush: Brush::Solid(Color32::BLACK),
            shadow: None,
        });
        let glyphs: Vec<_> = layout_a
            .runs
            .iter()
            .flat_map(|r| r.glyphs.iter().copied())
            .map(|mut g| {
                g.x += 10.0;
                g.y += 8.0;
                g
            })
            .collect();
        list.push(DisplayCommand::DrawGlyphRun {
            color: Color32::WHITE,
            glyphs,
        });

        let textures = TextureStore::new();
        let png = CpuRenderer::render_offscreen_png(&list, &engine_a.atlas, &textures, 280, 40, 2.0)
            .expect("render greyscale text png");
        let (w, h, rgba) = decode_png_rgba(&png);
        assert_eq!((w, h), (560, 80));

        let mut saw_antialiased_grey = false;
        for chunk in rgba.as_chunks::<4>().0 {
            assert_eq!(chunk[0], chunk[1], "zero subpixel RGB fringing (R==G)");
            assert_eq!(chunk[1], chunk[2], "zero subpixel RGB fringing (G==B)");
            if chunk[0] > 0 && chunk[0] < 255 {
                saw_antialiased_grey = true;
            }
        }
        assert!(saw_antialiased_grey, "expected greyscale A8 antialiasing");
    }

    #[test]
    fn f19_t1_03_dual_renderer_wgpu_gpu_vs_cpu_parity() {
        WgpuRenderer::validate_wgsl_shaders().expect("WGSL shaders valid");

        let mut text = TextEngine::new(false);
        let textures = TextureStore::new();
        let mut list = DisplayList::new();

        // Shared notch closed + gradient + stroke + path + text DisplayList
        let notch_clip = ClipShape::NotchOutline {
            x: 10.0,
            y: 0.0,
            w: 150.0,
            h: 30.0,
            r: 12.0,
            ear: 8.0,
        };
        list.push(DisplayCommand::PushClip(notch_clip));
        list.push(DisplayCommand::FillRoundedRect {
            rect: Rect::new(0.0, 0.0, 170.0, 32.0),
            radii: [0.0; 4],
            brush: Brush::LinearGradient {
                start: [0.0, 0.0],
                end: [0.0, 1.0],
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: Color32::from_argb(255, 24, 30, 48),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: Color32::from_argb(255, 10, 14, 24),
                    },
                ],
            },
            shadow: None,
        });
        list.push(DisplayCommand::FillEllipse {
            center: [32.0, 15.0],
            rx: 6.0,
            ry: 6.0,
            brush: Brush::Solid(Color32::from_argb(255, 48, 209, 88)),
        });
        let mut pb = VectorPathBuilder::new();
        pb.move_to([130.0, 10.0]).line_to([146.0, 20.0]);
        list.push(DisplayCommand::StrokePath {
            path: pb.build(),
            brush: Brush::Solid(Color32::WHITE),
            width: 2.0,
            cap: LineCap::Round,
            join: LineJoin::Round,
            glow: None,
        });
        let style = TextStyle {
            font_size: 12.0,
            color: Color32::WHITE,
            ..Default::default()
        };
        let layout = text.layout_text("Holm", &style, None);
        let glyphs = layout
            .runs
            .into_iter()
            .flat_map(|r| r.glyphs)
            .map(|mut g| {
                g.x += 46.0;
                g.y += 8.0;
                g
            })
            .collect();
        list.push(DisplayCommand::DrawGlyphRun {
            color: Color32::WHITE,
            glyphs,
        });
        list.push(DisplayCommand::PopClip);

        // PatternTile check inside DisplayList
        list.push(DisplayCommand::FillRoundedRect {
            rect: Rect::new(200.0, 2.0, 64.0, 28.0),
            radii: [4.0; 4],
            brush: Brush::PatternTile {
                key: PatternKey::BlueprintGrid,
                width: 32.0,
                height: 32.0,
                color: Color32::from_argb(120, 80, 170, 255),
            },
            shadow: None,
        });

        let mut cpu = CpuRenderer::new(NativeWindow::Headless, 560, 32, 2.0);
        cpu.render_to_pixmap(&list, &text.atlas, &textures);
        let cpu_w = cpu.pixmap().width();
        let cpu_h = cpu.pixmap().height();
        assert_eq!((cpu_w, cpu_h), (1120, 64));
        let cpu_premul = cpu.pixmap().data();
        assert!(
            cpu_premul.iter().any(|&b| b != 0),
            "CpuRenderer Pixmap must contain non-zero rendered pixels"
        );

        assert!(holm_ui::is_software_adapter_info(
            wgpu::DeviceType::Cpu,
            "llvmpipe",
            ""
        ));

        match WgpuRenderer::new_offscreen(560, 32, 2.0) {
            Ok(mut gpu) => {
                let (gw, gh, gpu_premul) = gpu
                    .render_offscreen_to_rgba(&list, &text.atlas, &textures)
                    .expect("GPU offscreen render");
                assert_eq!((gw, gh), (cpu_w, cpu_h));
                assert_eq!(gpu_premul.len(), cpu_premul.len());

                // Apply compare.py NOTICEABLE=24 / MAX_SHARE<=0.01 metric on premultiplied pixels
                let total = (gw * gh) as usize;
                let mut bad = 0usize;
                for (gp, cp) in gpu_premul
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(cpu_premul.as_chunks::<4>().0.iter())
                {
                    let dr = (gp[0] as i32 - cp[0] as i32).abs();
                    let dg = (gp[1] as i32 - cp[1] as i32).abs();
                    let db = (gp[2] as i32 - cp[2] as i32).abs();
                    let da = (gp[3] as i32 - cp[3] as i32).abs();
                    if dr.max(dg).max(db).max(da) >= 24 {
                        bad += 1;
                    }
                }
                let share = bad as f64 / total as f64;
                assert!(
                    share <= 0.01,
                    "GPU vs CPU parity diff share {share:.5} exceeded 0.01"
                );
            }
            Err(RenderError::NoHardwareAdapter) => {
                // Headless CI without hardware ICD: verify AutoGpuWithCpuFallback picks Cpu cleanly.
                let active = holm_ui::ActiveRenderer::new_for_window(
                    RenderBackend::AutoGpuWithCpuFallback,
                    NativeWindow::Headless,
                    560,
                    32,
                    2.0,
                )
                .expect("CPU fallback succeeds");
                assert!(!active.is_gpu());
            }
            Err(other) => panic!("unexpected WgpuRenderer error: {other}"),
        }
    }

    #[test]
    fn f19_t1_04_holm_cpu_and_selftest_force_cpu_fallback_cleanly() {
        assert_eq!(
            RenderBackend::resolve(None, Some("1"), None),
            RenderBackend::ForceCpu
        );
        assert_eq!(
            RenderBackend::resolve(None, None, Some("selftest")),
            RenderBackend::ForceCpu
        );
        assert_eq!(
            RenderBackend::resolve(Some("1"), Some("1"), Some("selftest")),
            RenderBackend::AutoGpuWithCpuFallback
        );

        let dir = TempDir::new("f19-t1-04");
        {
            let mut env = EnvVarGuard::new();
            env.remove("HOLM_GPU");
            env.set("HOLM_CPU", "1");
            env.remove("HOLM_SELFTEST");
            assert_eq!(RenderBackend::from_env(), RenderBackend::ForceCpu);

            env.remove("HOLM_CPU");
            env.set("HOLM_SELFTEST", dir.path());
            assert_eq!(RenderBackend::from_env(), RenderBackend::ForceCpu);
        }

        let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
        let mut scene = Scene::new();
        scene.set_style(
            scene.root,
            Style {
                size: Size {
                    width: length(560.0),
                    height: length(32.0),
                },
                ..Default::default()
            },
        );
        scene.nodes[scene.root].custom_clip = Some(ClipShape::NotchOutline {
            x: 205.0,
            y: 0.0,
            w: 150.0,
            h: 30.0,
            r: 12.0,
            ear: 8.0,
        });
        scene.add_node(
            scene.root,
            Style {
                size: Size {
                    width: length(560.0),
                    height: length(32.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32::BLACK)),
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );

        let png = engine
            .render_offscreen_png(&mut scene, 560, 32, 2.0)
            .expect("ForceCpu offscreen png");
        let (w, h, rgba) = decode_png_rgba(&png);
        assert_eq!((w, h), (1120, 64));
        assert_eq!(px_at(&rgba, w, 5, h / 2)[3], 0);
        assert_eq!(px_at(&rgba, w, w / 2, h / 2)[3], 255);
    }

    #[test]
    fn f19_t1_05_native_surface_contracts_all_5_roles_and_offscreen_png() {
        let win32 = native_win32_window(0x1234, Some(0x5678)).expect("valid win32 window");
        assert!(matches!(win32, NativeWindow::Win32 { .. }));

        let rwh_win = RwhPlatformWindow::new(win32);
        assert!(rwh_win.window_handle().is_ok());
        assert!(rwh_win.display_handle().is_ok());
        assert_eq!(native_window_from_rwh(&rwh_win, Some(&rwh_win)), Some(win32));

        let rwh_headless = RwhPlatformWindow::new(NativeWindow::Headless);
        assert!(rwh_headless.window_handle().is_err());

        let x11 = NativeWindow::x11(42, None).expect("valid x11 window");
        let rwh_x11 = RwhPlatformWindow::new(x11);
        assert_eq!(native_window_from_rwh(&rwh_x11, Some(&rwh_x11)), Some(x11));

        let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
        for (role, w, h) in [
            (SurfaceRole::OverlayNotch, 560, 32),
            (SurfaceRole::HubWindow, 980, 740),
            (SurfaceRole::ColorPickerOverlay, 320, 240),
            (SurfaceRole::StreamViewer, 1100, 700),
            (SurfaceRole::StreamBadge, 120, 32),
        ] {
            engine.attach_headless_surface(role, w, h, 1.0);
            engine.set_hit_regions(role, &[HitRect::new(0, 0, w as i32, h as i32)]);
            engine.set_keyboard(role, false);
            engine.keep_on_top(role);
            engine.render_surface(role).expect("render surface");
            assert!(engine.scene(role).is_some());
        }

        // Closed notch transparent shoulder verification at scale 2.0 -> 1120x64
        let mut notch_scene = Scene::new();
        notch_scene.set_style(
            notch_scene.root,
            Style {
                size: Size {
                    width: length(560.0),
                    height: length(32.0),
                },
                ..Default::default()
            },
        );
        notch_scene.nodes[notch_scene.root].custom_clip = Some(ClipShape::NotchOutline {
            x: 205.0,
            y: 0.0,
            w: 150.0,
            h: 30.0,
            r: 12.0,
            ear: 8.0,
        });
        notch_scene.add_node(
            notch_scene.root,
            Style {
                size: Size {
                    width: length(560.0),
                    height: length(32.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32::BLACK)),
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let png = engine
            .render_offscreen_png(&mut notch_scene, 560, 32, 2.0)
            .expect("closed notch png");
        let (w, h, rgba) = decode_png_rgba(&png);
        assert_eq!((w, h), (1120, 64));
        assert_eq!(px_at(&rgba, w, 5, h / 2)[3], 0);
        assert_eq!(px_at(&rgba, w, w - 6, h / 2)[3], 0);
        assert_eq!(px_at(&rgba, w, 5, 2)[3], 0);
        assert_eq!(px_at(&rgba, w, w / 2, h / 2)[3], 255);
    }

    struct VecClipboard(Option<String>);
    impl ClipboardBridge for VecClipboard {
        fn get_text(&mut self) -> Option<String> {
            self.0.clone()
        }
        fn set_text(&mut self, text: &str) {
            self.0 = Some(text.to_string());
        }
    }

    #[test]
    fn f19_t1_06_scene_wheel_key_text_input_and_cursor_dispatch() {
        let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
        engine.attach_headless_surface(SurfaceRole::HubWindow, 400, 300, 1.0);

        let text_node;
        let scroll_node;
        let btn_node;
        {
            let scene = engine.scene_mut(SurfaceRole::HubWindow).unwrap();
            scene.set_style(
                scene.root,
                Style {
                    size: Size {
                        width: length(400.0),
                        height: length(300.0),
                    },
                    flex_direction: FlexDirection::Column,
                    ..Default::default()
                },
            );
            scroll_node = scene.add_node(
                scene.root,
                Style {
                    size: Size {
                        width: length(200.0),
                        height: length(100.0),
                    },
                    ..Default::default()
                },
                NodeKind::ScrollView(ScrollData {
                    offset_x: 0.0,
                    offset_y: 0.0,
                    content_width: 200.0,
                    content_height: 260.0,
                }),
            );
            text_node = scene.add_node(
                scene.root,
                Style {
                    size: Size {
                        width: length(200.0),
                        height: length(32.0),
                    },
                    ..Default::default()
                },
                NodeKind::TextInput(TextInputState {
                    style: TextStyle::default(),
                    ..Default::default()
                }),
            );
            scene.nodes[text_node].cursor = CursorKind::Text;
            scene.nodes[text_node].focusable = true;

            btn_node = scene.add_node(
                scene.root,
                Style {
                    size: Size {
                        width: length(100.0),
                        height: length(32.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32::WHITE)),
                    border: None,
                    radii: [4.0; 4],
                    shadow: None,
                },
            );
            scene.nodes[btn_node].cursor = CursorKind::Pointer;
            scene.set_transform(
                btn_node,
                NodeTransform {
                    translate: [10.0, 0.0],
                    ..Default::default()
                },
            );
        }

        engine.render_surface(SurfaceRole::HubWindow).unwrap();

        // Wheel scroll + clamping
        assert!(engine.dispatch_wheel(SurfaceRole::HubWindow, 50.0, 50.0, 0.0, 40.0));
        assert!(!engine.dispatch_wheel(SurfaceRole::HubWindow, 50.0, 50.0, 0.0, 9e-6));
        if let NodeKind::ScrollView(ref sv) = engine.scene(SurfaceRole::HubWindow).unwrap().nodes[scroll_node].kind {
            assert!((sv.offset_y - 40.0).abs() < 1e-4);
        } else {
            panic!("expected ScrollView");
        }

        // Cursor resolution across TextInput and translated Pointer node
        assert_eq!(
            engine.resolve_cursor(SurfaceRole::HubWindow, 20.0, 110.0),
            CursorKind::Text
        );
        assert_eq!(
            engine.resolve_cursor(SurfaceRole::HubWindow, 20.0, 145.0),
            CursorKind::Pointer
        );

        // Focus + text input + key dispatch + clipboard copy/paste
        let clicks = Arc::new(Mutex::new(0usize));
        let clicks_cb = Arc::clone(&clicks);
        engine.scene_mut(SurfaceRole::HubWindow).unwrap().nodes[btn_node]
            .handlers
            .on_click = Some(Arc::new(move |_, _| {
            *clicks_cb.lock().unwrap() += 1;
        }));
        engine.dispatch_pointer_down(SurfaceRole::HubWindow, 20.0, 145.0, PointerButton::Left);
        engine.dispatch_pointer_up(SurfaceRole::HubWindow, 20.0, 145.0, PointerButton::Left);
        assert_eq!(*clicks.lock().unwrap(), 1);

        assert!(engine.set_focus(SurfaceRole::HubWindow, Some(text_node)));
        assert!(engine.dispatch_text_input(SurfaceRole::HubWindow, "Holm 🌍"));
        let mut cb = VecClipboard(None);
        let res_all = engine.dispatch_key_down(
            SurfaceRole::HubWindow,
            KeyCode::A,
            Modifiers::CTRL,
            &mut cb,
        );
        assert!(res_all.handled);
        let res_copy = engine.dispatch_key_down(
            SurfaceRole::HubWindow,
            KeyCode::C,
            Modifiers::CTRL,
            &mut cb,
        );
        assert!(res_copy.handled);
        assert_eq!(cb.get_text().as_deref(), Some("Holm 🌍"));
        let _ = NoClipboardBridge;
        let _ = Affine2D::IDENTITY;
    }
}

// ============================================================================
// Feature #20 — `holm-ui` Theme, `MediaService` & Controls (Tier 1)
// ============================================================================
pub mod f20 {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use holm_core::cover_math::CoverMath;
    use holm_core::design::Designs;
    use holm_core::layout::{SkyColor, SkyLook};
    use holm_core::settings::AppSettings;
    use holm_core::system::ai_usage::{AiSession, AiTool, AiUsageSnapshot};
    use holm_core::tools::verity::VerityMood;
    use holm_gif::{GifAnimation, GifCache, GifFrame, PixelFormat};
    use holm_platform::{
        BoxFuture, MediaPlatform, MediaState, MediaTimeline, Subscription,
    };
    use holm_tests::{TempDir, load_golden_core};
    use holm_ui::{
        AMPLE_COLOR, AeroScenery, BatteryGlyph, Brush, CRITICAL_COLOR, ClipShape, Color32,
        CpuRenderer, DesignDetail, DisplayCommand, DisplayList, DotMatrix, DotTextBlock,
        GifPlayer, HubTheme, Look, MediaService, MiniSlider, NotchButton, NotchButtonContent,
        PlayBrush, PrismGlass, QueueUiDispatcher, Rect, SkyLayer, TextEngine, TextStyle,
        TextureStore, ToggleSwitch, UpdateBadge, UsageRing, VerityCue, VerityFace, VerityLane,
        WATCH_COLOR, effective_frame_delay_ms, fit_gif_height,
    };

    fn encode_test_png(width: u32, height: u32) -> Vec<u8> {
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        for y in 0..height {
            for x in 0..width {
                let idx = ((y * width + x) * 4) as usize;
                rgba[idx] = ((x * 255) / width.max(1)) as u8;
                rgba[idx + 1] = ((y * 255) / height.max(1)) as u8;
                rgba[idx + 2] = 220;
                rgba[idx + 3] = 255;
            }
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

    fn build_two_frame_gif(delay_cs_0: u16, delay_cs_1: u16) -> Vec<u8> {
        let mut g = Vec::new();
        g.extend_from_slice(b"GIF89a");
        g.extend_from_slice(&1u16.to_le_bytes());
        g.extend_from_slice(&1u16.to_le_bytes());
        g.push(0x80);
        g.push(0);
        g.push(0);
        g.extend_from_slice(&[255, 0, 0, 0, 0, 255]);
        for (idx, delay) in [delay_cs_0, delay_cs_1].into_iter().enumerate() {
            g.extend_from_slice(&[0x21, 0xF9, 0x04, 0x04]);
            g.extend_from_slice(&delay.to_le_bytes());
            g.extend_from_slice(&[0x00, 0x00]);
            g.push(0x2C);
            g.extend_from_slice(&0u16.to_le_bytes());
            g.extend_from_slice(&0u16.to_le_bytes());
            g.extend_from_slice(&1u16.to_le_bytes());
            g.extend_from_slice(&1u16.to_le_bytes());
            g.push(0x00);
            g.push(0x02);
            let pix = if idx == 0 { 0x44 } else { 0x4C };
            g.extend_from_slice(&[0x02, pix, 0x01, 0x00]);
        }
        g.push(0x3B);
        g
    }

    #[test]
    fn f20_t1_01_all_25_designs_classic_and_instrument_contrast_and_hub_theme() {
        let built_in = Designs::built_in();
        assert_eq!(built_in.len(), 25);
        let golden = load_golden_core();
        assert!(golden.get("designs").is_some());

        let text = TextEngine::new(false);
        let textures = TextureStore::new();

        for d in built_in {
            let look = Look::from_design(d.clone());
            let hub = HubTheme::from_look(look.clone());
            assert!(
                Designs::contrast(hub.on_accent.argb(), hub.accent.argb()) >= 2.5,
                "on_accent contrast failed for {}",
                d.id
            );
            if !d.glass {
                assert!(
                    Designs::contrast(d.ink, d.panel | 0xFF00_0000) >= 2.5,
                    "panel ink contrast failed for {}",
                    d.id
                );
            }
            if d.caps {
                assert_eq!(look.heading("Notch"), "NOTCH");
            } else {
                assert_eq!(look.heading("Notch"), "Notch");
            }

            let tile = hub.icon_tile_tokens(look.accent, 28.0);
            if look.instrument {
                assert!((tile.radius - 3.0).abs() < 1e-4);
                assert!(tile.bg.is_none());
            } else if !look.aero {
                assert!(tile.bg.is_some());
            }

            let geom = hub.settings_shell_geometry(900.0);
            assert!((geom.sidebar_width - 232.0).abs() < 1e-4);

            let mut list = DisplayList::new();
            list.push(DisplayCommand::FillRoundedRect {
                rect: Rect::new(0.0, 0.0, 200.0, 40.0),
                radii: [d.corners as f32; 4],
                brush: look.notch_fill(),
                shadow: None,
            });
            let png = CpuRenderer::render_offscreen_png(&list, &text.atlas, &textures, 200, 40, 1.0)
                .expect("render design notch fill");
            assert!(png.starts_with(b"\x89PNG"));
        }

        // JSON custom design roundtrip + AppSettings wiring
        let json = r##"{"id":"custom-skokholm","name":"Skokholm","fill":["#101820","#18222D"],"edge":"#3A506B","ink":"#F5F7FA","accent":"#5BC0BE","panel":"#121A24","sidebar":"#0D141C"}"##;
        let parsed = Designs::parse(json).expect("parse custom design");
        let look = Look::from_design(parsed);
        assert_eq!(look.current.id, "custom-skokholm");
        let _from_settings = Look::from_settings(&AppSettings::default());
    }

    #[test]
    fn f20_t1_02_special_design_controls_prism_aero_detail_dotmatrix() {
        let mut text = TextEngine::new(false);
        let textures = TextureStore::new();

        // PrismGlass: rounded-surface branch first, then notch-outline + pointer-tracking light branch
        let prism = PrismGlass::new(14.0);
        let mut surface_list = DisplayList::new();
        prism.paint(Rect::new(0.0, 0.0, 240.0, 60.0), &mut surface_list);
        assert_eq!(
            surface_list
                .commands
                .iter()
                .filter(|c| matches!(c, DisplayCommand::StrokeRoundedRect { .. }))
                .count(),
            3,
            "rounded surface mode must emit 3 rim strokes"
        );

        prism.apply_outline(
            ClipShape::notch_outline_path(10.0, 0.0, 220.0, 60.0, 14.0, 8.0),
            60.0,
        );
        prism.aim_light(120.0, 240.0);
        assert_eq!(prism.light_center(), Some(0.5));
        let mut list = DisplayList::new();
        prism.paint(Rect::new(0.0, 0.0, 240.0, 60.0), &mut list);
        let stroke_paths: Vec<_> = list
            .commands
            .iter()
            .filter_map(|c| match c {
                DisplayCommand::StrokePath { brush, width, .. } => Some((brush, *width)),
                _ => None,
            })
            .collect();
        assert_eq!(
            stroke_paths.len(),
            5,
            "outline + aim_light must emit 4 rim StrokePath layers plus 1 pointer light highlight"
        );
        assert!(
            matches!(
                stroke_paths[4],
                (Brush::LinearGradient { start, end, .. }, w)
                    if (start[0] - 0.32).abs() < 1e-4
                        && (end[0] - 0.68).abs() < 1e-4
                        && (w - 2.5).abs() < 1e-4
            ),
            "5th StrokePath must be the pointer-tracking light highlight centered at 0.5"
        );
        PrismGlass::draw_lens(
            &mut list,
            Rect::new(40.0, 20.0, 24.0, 14.0),
            Rect::new(10.0, 25.0, 100.0, 4.0),
            Brush::Solid(Color32::WHITE),
        );
        assert!(!list.commands.is_empty());

        // AeroScenery
        let aero_scenery = AeroScenery::new(false);
        let mut aero_list = DisplayList::new();
        aero_scenery.paint(Rect::new(0.0, 0.0, 300.0, 140.0), &mut aero_list);
        assert!(
            aero_list
                .commands
                .iter()
                .any(|c| matches!(c, DisplayCommand::FillPath { .. }))
        );
        assert!(
            aero_list
                .commands
                .iter()
                .any(|c| matches!(c, DisplayCommand::FillEllipse { .. }))
        );

        // DesignDetail for blueprint, marginnotes, commanddeck, classic
        assert!(DesignDetail::from_design(&Designs::find(Some("classic"), &[]), false).is_none());
        for id in ["blueprint", "marginnotes", "commanddeck"] {
            let detail = DesignDetail::from_design(&Designs::find(Some(id), &[]), false)
                .expect("DesignDetail supported");
            let mut dlist = DisplayList::new();
            detail.paint(Rect::new(0.0, 0.0, 220.0, 80.0), &mut dlist);
            assert!(!dlist.commands.is_empty(), "{id} must emit detail commands");
        }

        // DotMatrix + DotTextBlock
        assert_eq!(DotMatrix::ALL_SUPPORTED_CHARS.len(), DotMatrix::GLYPH_COUNT);
        let dot_block = DotTextBlock::new("09:41", TextStyle::default(), DotMatrix::DESIGN_ID);
        assert!(dot_block.uses_dots().is_some());
        let mut dot_list = DisplayList::new();
        dot_list.push(DisplayCommand::FillRoundedRect {
            rect: Rect::new(0.0, 0.0, 160.0, 40.0),
            radii: [6.0; 4],
            brush: DotMatrix::grid(0xFFFF_FFFF, 0x30, 6.0),
            shadow: None,
        });
        dot_block.paint(Rect::new(10.0, 8.0, 120.0, 28.0), &mut dot_list, &mut text);
        assert!(
            dot_list
                .commands
                .iter()
                .any(|c| matches!(c, DisplayCommand::FillEllipse { .. }))
        );

        let png = CpuRenderer::render_offscreen_png(&dot_list, &text.atlas, &textures, 160, 40, 2.0)
            .expect("render 2x dotmatrix png");
        assert!(png.starts_with(b"\x89PNG"));
    }

    #[tokio::test]
    async fn f20_t1_03_media_service_debounce_dedup_and_cover_math_wash() {
        type ChangedCb = Arc<dyn Fn(bool) + Send + Sync>;
        struct MockMedia {
            cb: Mutex<Option<ChangedCb>>,
            state: Mutex<Option<MediaState>>,
            timeline: Mutex<Option<MediaTimeline>>,
            cover: Mutex<Option<Vec<u8>>>,
            read_calls: AtomicUsize,
            timeline_calls: AtomicUsize,
            cover_calls: AtomicUsize,
            read_notify: Arc<tokio::sync::Notify>,
            timeline_notify: Arc<tokio::sync::Notify>,
        }

        impl MediaPlatform for MockMedia {
            fn start_async(&self) -> BoxFuture<'_, ()> {
                Box::pin(std::future::ready(()))
            }
            fn subscribe_changed(&self, cb: ChangedCb) -> Subscription {
                *self.cb.lock().unwrap() = Some(cb);
                Subscription::empty()
            }
            fn read_async(&self) -> BoxFuture<'_, Option<MediaState>> {
                self.read_calls.fetch_add(1, Ordering::SeqCst);
                self.read_notify.notify_waiters();
                let s = self.state.lock().unwrap().clone();
                Box::pin(async move { s })
            }
            fn read_timeline(&self) -> Option<MediaTimeline> {
                self.timeline_calls.fetch_add(1, Ordering::SeqCst);
                self.timeline_notify.notify_waiters();
                *self.timeline.lock().unwrap()
            }
            fn read_cover_async(&self) -> BoxFuture<'_, Option<Vec<u8>>> {
                self.cover_calls.fetch_add(1, Ordering::SeqCst);
                let c = self.cover.lock().unwrap().clone();
                Box::pin(async move { c })
            }
            fn play_pause(&self) {}
            fn play(&self) {}
            fn pause(&self) {}
            fn next(&self) {}
            fn previous(&self) {}
            fn seek(&self, _position: jiff::SignedDuration) {}
            fn set_shuffle(&self, _on: bool) {}
            fn set_repeat(&self, _mode: i32) {}
        }

        let now = jiff::Timestamp::now();
        let timeline = MediaTimeline {
            position: jiff::SignedDuration::from_secs(10),
            duration: jiff::SignedDuration::from_secs(180),
            stamp: now,
        };
        let initial_state = MediaState {
            title: "Island Song".into(),
            artist: "Skokholm".into(),
            album: "West".into(),
            app: "Spotify".into(),
            app_id: "spotify".into(),
            is_playing: true,
            rate: 1.0,
            timeline: Some(timeline),
            ..Default::default()
        };
        let platform = Arc::new(MockMedia {
            cb: Mutex::new(None),
            state: Mutex::new(Some(initial_state.clone())),
            timeline: Mutex::new(Some(timeline)),
            cover: Mutex::new(Some(encode_test_png(200, 200))),
            read_calls: AtomicUsize::new(0),
            timeline_calls: AtomicUsize::new(0),
            cover_calls: AtomicUsize::new(0),
            read_notify: Arc::new(tokio::sync::Notify::new()),
            timeline_notify: Arc::new(tokio::sync::Notify::new()),
        });

        let dispatcher = Arc::new(QueueUiDispatcher::new());
        let service = MediaService::new(platform.clone(), dispatcher.clone());
        let ui_callbacks = Arc::new(AtomicUsize::new(0));
        let cb_count = Arc::clone(&ui_callbacks);
        let cb_notify = Arc::new(tokio::sync::Notify::new());
        let cb_notify_tx = Arc::clone(&cb_notify);
        service.on_changed(Arc::new(move |_, _| {
            cb_count.fetch_add(1, Ordering::SeqCst);
            cb_notify_tx.notify_waiters();
        }));
        service.start().await;
        for _ in 0..5 {
            service.poke(true);
        }
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                dispatcher.drain();
                if ui_callbacks.load(Ordering::SeqCst) >= 1 {
                    break;
                }
                tokio::select! {
                    _ = cb_notify.notified() => {}
                    _ = tokio::time::sleep(Duration::from_millis(10)) => {}
                }
            }
        })
        .await
        .expect("MediaService debounced publish must complete within 3s");
        assert_eq!(platform.read_calls.load(Ordering::SeqCst), 1);
        assert_eq!(platform.cover_calls.load(Ordering::SeqCst), 1);
        let initial_callbacks = ui_callbacks.load(Ordering::SeqCst);
        assert_eq!(initial_callbacks, 1);

        let shown = service.shown().expect("MediaInfo shown");
        let art = shown.art.as_ref().expect("art");
        assert!(art.width <= 160 && art.height <= 320);
        let backdrop = shown.backdrop.as_ref().expect("backdrop");
        assert_eq!(
            (backdrop.width, backdrop.height),
            (CoverMath::BACKDROP_SIZE as u32, CoverMath::BACKDROP_SIZE as u32)
        );
        assert!((0.25..=0.8).contains(&shown.backdrop_shade));

        // Advance timeline by +200ms (< TIMELINE_TOLERANCE_MS = 500ms) before 5 rapid timeline pokes
        // so the same_timeline tolerance fast-path is genuinely exercised with 0 UI callbacks.
        {
            let mut tl = platform.timeline.lock().unwrap();
            if let Some(ref mut t) = *tl {
                t.position += jiff::SignedDuration::from_millis(200);
            }
        }
        let tl_before = platform.timeline_calls.load(Ordering::SeqCst);
        for _ in 0..5 {
            service.poke(false);
        }
        tokio::time::timeout(Duration::from_secs(3), async {
            while platform.timeline_calls.load(Ordering::SeqCst) == tl_before {
                platform.timeline_notify.notified().await;
            }
        })
        .await
        .expect("debounced timeline check must run within 3s");
        service.refresh_now().await;
        dispatcher.drain();
        assert_eq!(platform.read_calls.load(Ordering::SeqCst), 1);
        assert_eq!(ui_callbacks.load(Ordering::SeqCst), initial_callbacks);

        // Full poke with identical state is deduplicated by same_as (0 extra UI callbacks)
        let reads_before = platform.read_calls.load(Ordering::SeqCst);
        service.poke(true);
        tokio::time::timeout(Duration::from_secs(3), async {
            while platform.read_calls.load(Ordering::SeqCst) == reads_before {
                platform.read_notify.notified().await;
            }
        })
        .await
        .expect("debounced full poke must invoke read_async within 3s");
        service.refresh_now().await;
        dispatcher.drain();
        assert_eq!(ui_callbacks.load(Ordering::SeqCst), initial_callbacks);
    }

    #[tokio::test]
    async fn f20_t1_04_controls_battery_slider_button_usage_ring_toggle_sky_badge_and_gif() {
        let mut text = TextEngine::new(false);
        let mut textures = TextureStore::new();
        let classic = Look::from_design(Designs::find(Some("classic"), &[]));
        let instrument = Look::from_design(Designs::find(Some("instrument"), &[]));

        // BatteryGlyph
        assert_eq!(BatteryGlyph::from_look(15.0, false, &classic).fill_color(), BatteryGlyph::RED);
        assert_eq!(BatteryGlyph::from_look(65.0, false, &classic).fill_color(), classic.ink);
        let bat_chg = BatteryGlyph::from_look(50.0, true, &classic);
        assert_eq!(bat_chg.fill_color(), BatteryGlyph::GREEN);
        let mut list = DisplayList::new();
        bat_chg.paint(Rect::new(0.0, 0.0, 25.0, 12.0), &mut list);
        assert!(list.commands.iter().any(|c| matches!(c, DisplayCommand::FillPath { .. })));

        // MiniSlider drag 0.0 -> 0.75
        let slider = MiniSlider::new(&classic);
        assert_eq!(slider.bar_thickness(), 4.0);
        slider.pointer_enter();
        assert_eq!(slider.bar_thickness(), 7.0);
        let changing = Arc::new(Mutex::new(Vec::new()));
        let committed = Arc::new(Mutex::new(Vec::new()));
        let ch = Arc::clone(&changing);
        let co = Arc::clone(&committed);
        slider.set_on_changing(Some(Arc::new(move |v| ch.lock().unwrap().push(v))));
        slider.set_on_committed(Some(Arc::new(move |v| co.lock().unwrap().push(v))));
        assert!(slider.pointer_down(0.0, 100.0));
        slider.pointer_move(75.0, 100.0);
        slider.pointer_up();
        assert!((slider.value() - 0.75).abs() < 1e-5);
        assert!(!committed.lock().unwrap().is_empty());

        // NotchButton kinds & opacity
        let btn_def = NotchButton::default_round(&classic, NotchButtonContent::Icon('\u{E768}', 14.0));
        let btn_row = NotchButton::row(&instrument, NotchButtonContent::Label("Row".into()));
        let btn_pill = NotchButton::pill(&classic, "Pill", None);
        assert!((btn_def.state_snapshot().2 - 0.86).abs() < 1e-4);
        assert!((btn_row.state_snapshot().2 - 0.98).abs() < 1e-4);
        assert!((btn_pill.state_snapshot().2 - 0.94).abs() < 1e-4);
        btn_pill.pointer_enter();
        assert!((btn_pill.state_snapshot().3 - 0.82).abs() < 1e-4);
        btn_def.set_enabled(false);
        let mut blist = DisplayList::new();
        btn_def.paint(Rect::new(0.0, 0.0, 28.0, 28.0), &mut blist, &mut text);
        assert!(blist.commands.iter().any(|c| matches!(c, DisplayCommand::PushLayer { opacity, .. } if (*opacity - 0.3).abs() < 0.01)));

        // UsageRing colors, spin & stale opacity
        assert_eq!(UsageRing::color_of(Some(25.0)), AMPLE_COLOR);
        assert_eq!(UsageRing::color_of(Some(55.0)), WATCH_COLOR);
        assert_eq!(UsageRing::color_of(Some(85.0)), CRITICAL_COLOR);
        let ring = UsageRing::new(28.0, Color32::WHITE);
        ring.update(
            &AiUsageSnapshot {
                tool: AiTool::ClaudeCode,
                percent: Some(55.0),
                label: String::new(),
                resets_at: None,
                tokens_in_window: 0,
                active: vec![AiSession {
                    tool: AiTool::ClaudeCode,
                    project: "holm".into(),
                    step: None,
                    last_active: jiff::Timestamp::now(),
                }],
                is_limit: false,
                limits: Vec::new(),
                reported_at: None,
                is_stale: true,
                week_percent: None,
                busiest_tokens: 0,
            },
            true,
        );
        assert!(ring.is_spinning());
        assert!(ring.step(0.35));
        let mut rlist = DisplayList::new();
        ring.paint(Rect::new(0.0, 0.0, 28.0, 28.0), &mut rlist);
        assert!(rlist.commands.iter().any(|c| matches!(c, DisplayCommand::PushLayer { opacity, .. } if (*opacity - 0.45).abs() < 0.01)));

        // ToggleSwitch
        let toggle = ToggleSwitch::new(&classic, false);
        toggle.set(true, true, 0.0);
        assert!(toggle.is_animating());
        while toggle.step(0.25) {}
        assert!((toggle.position() - 1.0).abs() < 1e-5);

        // SkyLayer + UpdateBadge
        let sky = SkyLayer::new(Some(SkyLook {
            left: SkyColor::new(0x10, 0x20, 0x40),
            right: SkyColor::new(0x20, 0x30, 0x60),
            stars: true,
            name: "night",
        }));
        let mut slist = DisplayList::new();
        sky.paint(Rect::new(0.0, 0.0, SkyLayer::WIDTH, SkyLayer::HEIGHT), &mut slist);
        assert!(slist.commands.len() >= 18);

        let mut badge = UpdateBadge::new(20.0);
        badge.set_progress(65.0);
        let mut ulist = DisplayList::new();
        badge.paint(Rect::new(0.0, 0.0, 20.0, 20.0), &mut ulist);
        assert!(!ulist.commands.is_empty());

        // GifPlayer + PlayBrush
        assert_eq!(effective_frame_delay_ms(10), 40);
        assert!(fit_gif_height(150.0, 100, 300) > 0.0);
        let dir = TempDir::new("f20-t1-04-gif");
        let cache = GifCache::with_folder(dir.path().to_path_buf());
        let url = "https://media.giphy.com/media/abc/giphy.gif";
        std::fs::write(cache.file_for(url), build_two_frame_gif(2, 8)).unwrap();
        let player = GifPlayer::new(100.0, 100.0, 8.0, Color32::BLACK, Color32::WHITE);
        player.load_from_cache(&cache, url, 320, 120, 1000).await;
        player.set_attached(true, 1000);
        assert_eq!(player.current_delay_ms(), Some(40));
        assert!(player.tick(1040, &mut textures));
        assert_eq!(player.current_frame_index(), 1);
        let bgra_anim = Arc::new(GifAnimation {
            width: 1,
            height: 1,
            format: PixelFormat::Bgra8Premul,
            frames: vec![
                GifFrame {
                    width: 1,
                    height: 1,
                    pixels: vec![1, 2, 3, 255],
                },
                GifFrame {
                    width: 1,
                    height: 1,
                    pixels: vec![3, 2, 1, 255],
                },
            ],
            delays_ms: vec![40, 40],
            total_duration_ms: 80,
            bytes: 8,
        });
        let (mut brush, stop) = PlayBrush::start(bgra_anim, 0);
        assert!(brush.tick(0, &mut textures).is_some());
        assert!(brush.tick(40, &mut textures).is_some());
        assert_eq!(brush.current_index(), 1);
        stop.stop();
        assert!(!brush.is_running());
    }

    #[test]
    fn f20_t1_05_verity_face_and_lane_placement_moods_cues_and_feeding() {
        let lane = VerityLane::new(Color32::WHITE, 7);
        let ate_count = Arc::new(AtomicUsize::new(0));
        let ate_cb = Arc::clone(&ate_count);
        lane.set_on_ate(Some(Arc::new(move || {
            ate_cb.fetch_add(1, Ordering::SeqCst);
        })));

        let lane_bounds = Rect::new(0.0, 0.0, 480.0, 38.0);
        let siblings = vec![
            Rect::new(0.0, 4.0, 110.0, 30.0),
            Rect::new(350.0, 4.0, 130.0, 30.0),
        ];
        let free = VerityLane::free_stretches(lane_bounds, &siblings);
        assert!(!free.is_empty());

        lane.set_active(true, 0.0);
        lane.set_animate(true, 0.0);
        for step in 1..=600 {
            let t = step as f64 / 30.0;
            lane.tick(1.0 / 30.0, t, lane_bounds, &siblings);
            if step >= 90 {
                let (x, _, _, _) = lane.position();
                let left = x - VerityLane::SIZE * 0.5;
                let right = x + VerityLane::SIZE * 0.5;
                for sib in &siblings {
                    assert!(
                        right <= sib.x as f64 + 1.0 || left >= sib.right() as f64 - 1.0,
                        "VerityFace [{left}, {right}] intersected sibling {sib:?} at step {step}"
                    );
                }
            }
        }

        // Moods, cues, chewing & treat feeding
        let face = VerityFace::new(Color32::WHITE);
        for mood in [
            VerityMood::Awake,
            VerityMood::Asleep,
            VerityMood::Hungry,
            VerityMood::Dancing,
        ] {
            face.set_mood(mood, 21.0);
        }
        for cue in [VerityCue::Surprised, VerityCue::Cheer, VerityCue::Yawn] {
            lane.react(cue, 22.0);
        }
        face.set_chewing(true);
        let mut flist = DisplayList::new();
        let mut text = TextEngine::new(false);
        face.paint(Rect::new(0.0, 0.0, 30.0, 30.0), &mut flist, &mut text);
        assert!(!flist.commands.is_empty());

        lane.feed(480.0);
        assert!(lane.position().3, "treat should be active immediately after feed()");
        let mut lane_list = DisplayList::new();
        lane.paint(lane_bounds, &mut lane_list, &mut text);
        assert!(
            !lane_list.commands.is_empty(),
            "VerityLane::paint must emit display commands"
        );
        let active_treat_ellipses = lane_list
            .commands
            .iter()
            .filter(|c| matches!(c, DisplayCommand::FillEllipse { .. }))
            .count();
        assert!(
            active_treat_ellipses >= 4,
            "VerityLane::paint with active treat must render TreatView cookie + chips (got {active_treat_ellipses})"
        );
        for step in 1..=900 {
            let t = 25.0 + step as f64 / 30.0;
            lane.tick(1.0 / 30.0, t, lane_bounds, &siblings);
            if ate_count.load(Ordering::SeqCst) > 0 {
                break;
            }
        }
        assert_eq!(ate_count.load(Ordering::SeqCst), 1, "on_ate must fire after eating treat");
    }
}

// ============================================================================
// Feature #21 — `holm-app` 5 Windows, 15 States & Tools (Tier 1)
// ============================================================================
pub mod f21 {
    use std::fs::{self, OpenOptions};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use holm_app::host::headless::HeadlessHostDriver;
    use holm_app::host::{HostEvent, HostEventLoop, HostSession};
    use holm_app::program::SingleInstanceLock;
    use holm_app::selftest::invariants;
    use holm_app::state::{
        AI_WING_WIDTH, ActiveTool, BASE_WIDTH, EXPANDED_WIDTH, MAX_EAR, NotchState, StateInputs,
        VERITY_CLOSED_ROOM, resolve_notch_state,
    };
    use holm_app::windows::settings::DialogKind;
    use holm_app::windows::settings::switches::SettingKey;
    use holm_app::windows::{AppUiDispatcher, WindowRegistry};
    use holm_core::settings::AppSettings;
    use holm_platform::{ClipPrivacy, PlatformServices, ScreenImage};
    use holm_ui::{
        HubTheme, KeyCode, Look, Modifiers, NodeId, NodeKind, PointerButton, RenderBackend,
        Scene, SurfaceRole,
    };
    use jiff::Timestamp;

    use holm_tests::{
        ChildProcessGuard, IsolatedHolmEnv, ReadOnlyGuard, SpringGlobalGuard, TempDir,
        holm_app_binary, valid_1x1_jpeg,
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

    fn scene_has_visible_text(scene: &Scene, root: NodeId, needle: &str) -> bool {
        let Some(node) = scene.nodes.get(root) else {
            return false;
        };
        if !node.visible {
            return false;
        }
        if let NodeKind::Text(ref td) = node.kind
            && td.text.contains(needle)
        {
            return true;
        }
        node.children
            .iter()
            .any(|&ch| scene_has_visible_text(scene, ch, needle))
    }

    #[test]
    fn f21_t1_01_single_instance_lock_holm_data_and_diag_logging() {
        let env = IsolatedHolmEnv::new("f21-t1-01");
        let bin = holm_app_binary();

        // Hold first single-instance lock via a real X11 `holm-app` child if Xvfb is available,
        // otherwise via `SingleInstanceLock::acquire_in`.
        #[cfg(target_os = "linux")]
        let mut _xvfb_guard: Option<XvfbDisplay> = None;
        let mut _first_child: Option<ChildProcessGuard> = None;
        let mut _fallback_lock: Option<SingleInstanceLock> = None;

        #[cfg(target_os = "linux")]
        if let Some(xvfb) = XvfbDisplay::start() {
            let mut cmd1 = env.command(bin);
            cmd1.arg("--diag")
                .env("DISPLAY", xvfb.display())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let child1 = ChildProcessGuard::spawn(&mut cmd1);
            let deadline = Instant::now() + Duration::from_secs(4);
            let mut locked = false;
            while Instant::now() < deadline {
                if let Ok(f) = OpenOptions::new().read(true).write(true).open(env.lock_path())
                    && matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock))
                {
                    locked = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            if locked {
                _first_child = Some(child1);
                _xvfb_guard = Some(xvfb);
            } else {
                drop(child1);
                drop(xvfb);
            }
        }

        if _first_child.is_none() {
            _fallback_lock = Some(
                SingleInstanceLock::acquire_in(&env.data_dir, false)
                    .expect("acquire first lock in isolated HOLM_DATA"),
            );
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = fs::metadata(&env.data_dir).unwrap().permissions().mode() & 0o777;
            let lock_mode = fs::metadata(env.lock_path()).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700, "HOLM_DATA dir must be 0700");
            assert_eq!(lock_mode, 0o600, "holm-app.lock must be 0600");
        }

        // Second `holm-app --diag` with same HOLM_DATA must exit 0 immediately and log to diag.log
        let mut cmd2 = env.command_headless(bin);
        cmd2.arg("--diag")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let mut child2 = ChildProcessGuard::spawn(&mut cmd2);
        let status2 = child2.wait_with_timeout(Duration::from_secs(5));
        assert!(status2.success(), "second instance should exit 0 cleanly");

        let diag_log = fs::read_to_string(env.diag_log_path())
            .expect("diag.log must exist after --diag lock contention");
        assert!(
            diag_log.contains("Another Holm instance already holds holm-app.lock;")
                && diag_log.contains("exiting."),
            "unexpected diag.log: {diag_log}"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let diag_mode =
                fs::metadata(env.diag_log_path()).unwrap().permissions().mode() & 0o777;
            assert_eq!(diag_mode, 0o600, "diag.log must be 0600");
        }

        assert_eq!(
            fs::read_dir(&env.config_dir).unwrap().count(),
            0,
            "isolated XDG_CONFIG_HOME must remain empty"
        );
    }

    #[test]
    fn f21_t1_02_restart_lock_handoff_within_10s_budget() {
        let env = IsolatedHolmEnv::new("f21-t1-02");
        let selftest_out = TempDir::new("f21-t1-02-st");
        let bin = holm_app_binary();

        let lock1 = SingleInstanceLock::acquire_in(&env.data_dir, false)
            .expect("first instance acquires lock");

        let mut cmd = env.command_headless(bin);
        cmd.args(["--restart", "--diag", "--selftest"])
            .arg(selftest_out.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let mut child = ChildProcessGuard::spawn(&mut cmd);

        std::thread::sleep(Duration::from_millis(400));
        assert!(
            child.try_wait().expect("try_wait").is_none(),
            "--restart instance must wait while lock1 is still held"
        );

        std::thread::sleep(Duration::from_millis(200));
        drop(lock1);

        let status = child.wait_with_timeout(Duration::from_secs(90));
        assert!(
            status.success(),
            "--restart instance must exit 0 after handoff (status: {status:?})"
        );
        assert!(selftest_out.join("closed.png").is_file());
        assert!(selftest_out.join("report.txt").is_file());
    }

    #[test]
    fn f21_t1_03_all_15_notch_states_geometries_and_priority_precedence() {
        assert_eq!(NotchState::ALL.len(), 15);
        for pair in NotchState::ALL.windows(2) {
            assert!(pair[0].priority_rank() < pair[1].priority_rank());
        }

        let mut inp = StateInputs {
            hovered: true,
            sharing: true,
            task_visible: true,
            task_extra_visible: false,
            phone_showing: true,
            volume_peek: true,
            peek_message: true,
            peek_active: true,
            dictating: true,
            call_active: true,
            download_active: true,
            download_peek: true,
            media_playing: true,
            media_badge_logos: 4,
            timer_active: true,
            has_focumon: true,
            message_count: 3,
            expanded_desired_h: 220.0,
            share_desired_h: 150.0,
            ..Default::default()
        };

        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Expanded);
        assert_eq!((s.width, s.height, s.radius), (EXPANDED_WIDTH, 238.0, 32.0));

        inp.hovered = false;
        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Share);
        assert_eq!((s.width, s.height, s.radius), (400.0, 156.0, 28.0));

        inp.sharing = false;
        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Task);
        assert_eq!((s.width, s.height, s.radius), (420.0, 60.0, 26.0));
        inp.task_extra_visible = true;
        assert_eq!(resolve_notch_state(&inp).width, 490.0);

        inp.task_visible = false;
        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Phone);
        assert_eq!((s.width, s.height, s.radius), (420.0, 160.0, 28.0));

        inp.phone_showing = false;
        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Volume);
        assert_eq!((s.width, s.height, s.radius), (250.0, 34.0, 17.0));

        inp.volume_peek = false;
        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Message);
        assert_eq!((s.width, s.height, s.radius), (350.0, 54.0, 24.0));

        inp.peek_message = false;
        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Peek);
        assert_eq!((s.width, s.height, s.radius), (320.0, 38.0, 19.0));

        inp.peek_active = false;
        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Dictation);
        assert_eq!((s.width, s.height, s.radius), (190.0, 32.0, 16.0));

        inp.dictating = false;
        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Call);
        assert_eq!((s.width, s.height, s.radius), (190.0, 32.0, 16.0));

        inp.call_active = false;
        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Download);
        assert_eq!((s.width, s.height, s.radius), (330.0, 34.0, 17.0));

        // Download without peek yields to Media while media is playing
        inp.download_peek = false;
        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Media);
        assert_eq!((s.width, s.height, s.radius), (262.0, 32.0, 16.0));

        inp.media_playing = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Download);

        inp.download_active = false;
        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Timer);
        assert_eq!((s.width, s.height, s.radius), (170.0, 30.0, 15.0));

        inp.timer_active = false;
        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Focumon);
        assert_eq!((s.width, s.height, s.radius), (190.0, 30.0, 15.0));

        inp.has_focumon = false;
        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Badge);
        assert_eq!((s.width, s.height, s.radius), (170.0, 30.0, 15.0));
        inp.instrument_look = true;
        assert_eq!(resolve_notch_state(&inp).width, 110.0);
        inp.instrument_look = false;

        inp.message_count = 0;
        let s = resolve_notch_state(&inp);
        assert_eq!(s.state, NotchState::Idle);
        assert_eq!((s.width, s.height, s.radius, s.ear), (150.0, 30.0, 15.0, MAX_EAR));

        // MiniIdle
        inp.mini_idle = true;
        let mini = resolve_notch_state(&inp);
        assert!(mini.mini);
        assert_eq!((mini.width, mini.height, mini.radius, mini.ear), (96.0, 6.0, 3.0, 0.0));
        inp.mini_idle = false;

        // AI wings (+48 single / +96 dual) & Verity closed room (+24)
        inp.ai_usage = true;
        inp.ai_rings = true;
        inp.ai_has_claude = true;
        let one_wing = resolve_notch_state(&inp);
        assert!(!one_wing.ai_left && one_wing.ai_right);
        assert_eq!(one_wing.width, 150.0 + AI_WING_WIDTH);

        inp.ai_has_codex = true;
        let two_wings = resolve_notch_state(&inp);
        assert!(two_wings.ai_left && two_wings.ai_right);
        assert_eq!(two_wings.width, 150.0 + 2.0 * AI_WING_WIDTH);

        inp.verity_closed = true;
        let with_verity = resolve_notch_state(&inp);
        assert_eq!(with_verity.verity_room, VERITY_CLOSED_ROOM);
        assert_eq!(
            with_verity.width,
            150.0 + 2.0 * AI_WING_WIDTH + VERITY_CLOSED_ROOM
        );
    }

    #[test]
    fn f21_t1_04_spring_motion_settling_and_hit_region_sync() {
        let _ro = ReadOnlyGuard::enabled();
        let _spring = SpringGlobalGuard::new();

        // 1. Live binary `HOLM_SELFTEST` verifies real motion callbacks & corner invariants
        let env = IsolatedHolmEnv::new("f21-t1-04");
        let st_out = TempDir::new("f21-t1-04-st");
        let mut cmd = env.command_headless(holm_app_binary());
        cmd.env("HOLM_SELFTEST", st_out.path());
        let out = cmd.output().expect("run holm-app selftest");
        assert!(
            out.status.success(),
            "selftest failed ({:?}): stdout={} stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let report = fs::read_to_string(st_out.join("report.txt")).expect("read report.txt");
        assert!(report.contains("opening frame callbacks:"), "report: {report}");
        assert!(report.contains("state: Expanded"), "report: {report}");
        assert!(report.contains("corners:"), "report: {report}");

        // 2. In-process `WindowRegistry` spring settle + hit-region synchronization + <=0.01px drift
        let settings = AppSettings {
            animations: true,
            ..Default::default()
        };
        let (mut ev_loop, mut reg) = make_headless_registry(settings);
        reg.open_notch(ev_loop.session_mut()).expect("open_notch");

        let mut t = 1.0_f64;
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerEnter {
                role: SurfaceRole::OverlayNotch,
                x: BASE_WIDTH * 0.5,
                y: 15.0,
            },
            t,
        );
        // Advance past 140ms hover-expand delay
        t += 0.20;
        reg.handle_event(ev_loop.session_mut(), HostEvent::TimerDue, t);
        assert_eq!(reg.state.notch_state, NotchState::Expanded);

        for _ in 0..240 {
            let running = reg.notch.as_ref().is_some_and(|n| n.motion.motion_running);
            if !running && !reg.engine.motion.any_spring_active() {
                break;
            }
            t += 1.0 / 60.0;
            reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
        }

        {
            let notch = reg.notch.as_ref().unwrap();
            assert!(!notch.motion.motion_running, "opening springs must settle");
            let expected_hw =
                (notch.last_resolved.width + 2.0 * MAX_EAR) * 1.12 * notch.last_resolved.scale;
            let expected_hh =
                notch.last_resolved.height * notch.last_resolved.scale * 1.15 + 2.0;
            assert!((notch.shape.effective_hit_region_width() - expected_hw).abs() < 1e-4);
            assert!((notch.shape.effective_hit_region_height() - expected_hh).abs() < 1e-4);
        }

        invariants::check_opening_content_steady(&mut reg, ev_loop.session_mut(), t + 1.0)
            .expect("opening content X-center drift must stay <= 0.01px");

        // Close via PointerLeave + >300ms delay
        t += 2.0;
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerLeave(SurfaceRole::OverlayNotch),
            t,
        );
        t += 0.35;
        reg.handle_event(ev_loop.session_mut(), HostEvent::TimerDue, t);
        assert_ne!(reg.state.notch_state, NotchState::Expanded);

        for _ in 0..240 {
            let running = reg.notch.as_ref().is_some_and(|n| n.motion.motion_running);
            if !running && !reg.engine.motion.needs_animation_frames() {
                break;
            }
            t += 1.0 / 60.0;
            reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
        }

        let notch = reg.notch.as_ref().unwrap();
        assert!(!notch.motion.motion_running, "closing springs must settle");
        assert!(
            !reg.engine.motion.needs_animation_frames(),
            "idle motion must settle (springs={}, tweens={}, continuous={:?})",
            reg.engine.motion.any_spring_active(),
            reg.engine.motion.tweens.len(),
            reg.engine.motion.continuous
        );
        assert!(
            notch.shape.effective_hit_region_height() < notch.shape.window_height,
            "closed hit region {} must shrink below window_height {}",
            notch.shape.effective_hit_region_height(),
            notch.shape.window_height
        );
    }

    #[test]
    fn f21_t1_05_all_5_windows_and_8_expanded_tools_operational() {
        let _ro = ReadOnlyGuard::enabled();
        let _spring = SpringGlobalGuard::new();

        let (mut ev_loop, mut reg) = make_headless_registry(AppSettings::default());
        reg.open_notch(ev_loop.session_mut()).expect("open_notch");
        assert_eq!(
            ev_loop
                .session()
                .window(SurfaceRole::OverlayNotch)
                .unwrap()
                .logical_size(),
            (605, 37)
        );

        // Exercise all 10 productivity tools (Notes, Reminders, Calculator, Search, Totp, Clipboard, Mixer, Ai, Beam, ColorPicker)
        assert_eq!(ActiveTool::PRODUCTIVITY_TOOLS.len(), 10);
        let now_utc = Timestamp::now();
        let mut t = 1.0_f64;
        {
            let mut sess_opt: Option<&mut dyn HostSession> = Some(ev_loop.session_mut());
            let notch = reg.notch.as_mut().unwrap();
            notch.hovered = true;

            // 1. Notes
            notch.tools.show_tool(
                &mut reg.engine,
                &mut reg.state,
                &mut notch.motion,
                &reg.platform,
                &mut *reg.sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Notes,
                now_utc,
                t,
            );
            assert_eq!(notch.tools.active_page_node(), Some(notch.tools.notes_page));
            notch.tools.on_notes_changed(
                &mut reg.engine.motion,
                &mut reg.state.settings,
                "E2E note",
                t,
            );
            assert!(notch.tools.save_notes(&mut reg.engine.motion, &mut reg.state.settings, t));
            assert_eq!(reg.state.settings.note_text, "E2E note");

            // 2. Reminders
            t += 0.1;
            notch.tools.show_tool(
                &mut reg.engine,
                &mut reg.state,
                &mut notch.motion,
                &reg.platform,
                &mut *reg.sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Reminders,
                now_utc,
                t,
            );
            let scene = &mut reg.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap().scene;
            assert!(notch.tools.add_reminder(
                scene,
                &mut reg.state.settings,
                &reg.state.look,
                "15 min stretch",
                now_utc
            ));
            assert_eq!(notch.tools.reminders.items().len(), 1);

            // 3. Calculator
            t += 0.1;
            notch.tools.show_tool(
                &mut reg.engine,
                &mut reg.state,
                &mut notch.motion,
                &reg.platform,
                &mut *reg.sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Calculator,
                now_utc,
                t,
            );
            let scene = &mut reg.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap().scene;
            notch.tools.on_calc_input_changed(scene, &reg.state.look, "6*7");
            assert_eq!(notch.tools.calc_result.as_deref(), Some("42"));
            let clip = sess_opt.as_deref().unwrap().clipboard();
            assert!(notch.tools.copy_calc_result(scene, &reg.state.look, clip));
            assert_eq!(clip.read_text().as_deref(), Some("42"));

            // 4. Clipboard
            t += 0.1;
            notch.tools.show_tool(
                &mut reg.engine,
                &mut reg.state,
                &mut notch.motion,
                &reg.platform,
                &mut *reg.sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Clipboard,
                now_utc,
                t,
            );
            let scene = &mut reg.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap().scene;
            assert!(notch.tools.record_clipboard_text(
                scene,
                &reg.state.look,
                "clip-e2e-entry",
                ClipPrivacy::Keep,
                now_utc
            ));
            let key = notch.tools.clips.items()[0].key.clone();
            let clip = sess_opt.as_deref().unwrap().clipboard();
            assert!(notch.tools.restore_clipboard_entry(
                scene,
                &reg.state.look,
                &key,
                clip,
                now_utc
            ));
            assert_eq!(clip.read_text().as_deref(), Some("clip-e2e-entry"));
            notch.tools.clear_clipboard_history(scene, &reg.state.look, now_utc);
            assert!(notch.tools.clips.items().is_empty());

            // 5. Mixer
            t += 0.1;
            notch.tools.show_tool(
                &mut reg.engine,
                &mut reg.state,
                &mut notch.motion,
                &reg.platform,
                &mut *reg.sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Mixer,
                now_utc,
                t,
            );
            assert!(notch.tools.mixer_open);
            notch.tools.hide_mixer(&reg.platform);
            assert!(!notch.tools.mixer_open);

            // 6. Ai & 7. Beam
            notch.tools.show_tool(
                &mut reg.engine,
                &mut reg.state,
                &mut notch.motion,
                &reg.platform,
                &mut *reg.sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Ai,
                now_utc,
                t + 0.1,
            );
            assert_eq!(notch.tools.active_page_node(), Some(notch.tools.ai_page));
            notch.tools.show_tool(
                &mut reg.engine,
                &mut reg.state,
                &mut notch.motion,
                &reg.platform,
                &mut *reg.sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Beam,
                now_utc,
                t + 0.2,
            );
            assert_eq!(notch.tools.active_page_node(), Some(notch.tools.beam_page));

            // 8. Search & 9. Totp
            notch.tools.show_tool(
                &mut reg.engine,
                &mut reg.state,
                &mut notch.motion,
                &reg.platform,
                &mut *reg.sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Search,
                now_utc,
                t + 0.3,
            );
            assert_eq!(notch.tools.active_page_node(), Some(notch.tools.search.page_node));
            notch.tools.show_tool(
                &mut reg.engine,
                &mut reg.state,
                &mut notch.motion,
                &reg.platform,
                &mut *reg.sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Totp,
                now_utc,
                t + 0.4,
            );
            assert_eq!(notch.tools.active_page_node(), Some(notch.tools.totp.page_node));

            // 10. ColorPicker is non-inline
            assert!(!ActiveTool::ColorPicker.inline_page());
        }

        // Window 2: SettingsWindow (980x740, 232px sidebar, staged Apply)
        reg.open_settings(ev_loop.session_mut(), Some("general"))
            .expect("open_settings");
        assert_eq!(
            ev_loop.session().window(SurfaceRole::HubWindow).unwrap().logical_size(),
            (980, 740)
        );
        let geom = HubTheme::from_look(Look::from_settings(&reg.state.settings))
            .settings_shell_geometry(1040.0);
        assert_eq!(geom.sidebar_width, 232.0);
        {
            let mut hub = reg.hub.take().unwrap();
            let before = reg.state.settings.bounce;
            hub.switches.toggle_key(SettingKey::Bounce, false, t);
            assert!(hub.has_unsaved_changes(&reg.state.settings, &reg.platform));
            hub.request_close(&mut reg.engine, &reg.state.settings, &reg.platform);
            assert_eq!(hub.dialog_open, Some(DialogKind::UnappliedClose));
            hub.hide_dialog(&mut reg.engine);
            hub.apply_changes(&mut reg.engine, &mut reg.state.settings, &reg.platform, t);
            assert!(!hub.has_unsaved_changes(&reg.state.settings, &reg.platform));
            assert_eq!(reg.state.settings.bounce, !before);
            reg.hub = Some(hub);
        }
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.3);

        // Window 3: ColorPickerOverlay (picks #ABCDEF on Enter, cancels on Esc)
        let mut bgra = vec![0u8; 4 * 4 * 4];
        // Center pixel (2, 2) = RGB(0xAB, 0xCD, 0xEF) -> BGRA [0xEF, 0xCD, 0xAB, 0xFF]
        let idx = (2 * 4 + 2) * 4;
        bgra[idx] = 0xEF;
        bgra[idx + 1] = 0xCD;
        bgra[idx + 2] = 0xAB;
        bgra[idx + 3] = 0xFF;
        let shot = ScreenImage { width: 4, height: 4, bgra };
        reg.open_color_picker_with_image(ev_loop.session_mut(), shot.clone(), false)
            .expect("open_color_picker_with_image");
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::KeyDown {
                role: SurfaceRole::ColorPickerOverlay,
                key: KeyCode::Enter,
                modifiers: Modifiers::default(),
            },
            t + 0.4,
        );
        assert!(!reg.open_surfaces.contains_key(&SurfaceRole::ColorPickerOverlay));
        assert_eq!(ev_loop.session().clipboard().read_text().as_deref(), Some("#ABCDEF"));

        reg.open_color_picker_with_image(ev_loop.session_mut(), shot, false)
            .expect("reopen color picker");
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::KeyDown {
                role: SurfaceRole::ColorPickerOverlay,
                key: KeyCode::Escape,
                modifiers: Modifiers::default(),
            },
            t + 0.5,
        );
        assert!(!reg.open_surfaces.contains_key(&SurfaceRole::ColorPickerOverlay));

        // Window 4: StreamViewer (1100x700, F11 toggles fullscreen, decodes JPEG frames)
        reg.open_stream_viewer(ev_loop.session_mut(), "Alice")
            .expect("open_stream_viewer");
        assert_eq!(
            ev_loop.session().window(SurfaceRole::StreamViewer).unwrap().logical_size(),
            (1100, 700)
        );
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::KeyDown {
                role: SurfaceRole::StreamViewer,
                key: KeyCode::F11,
                modifiers: Modifiers::default(),
            },
            t + 0.6,
        );
        assert!(reg.stream_viewer.as_ref().unwrap().fullscreen);
        {
            let mut sv = reg.stream_viewer.take().unwrap();
            sv.submit_frame_sync(&valid_1x1_jpeg(), &mut reg.engine, t + 0.7)
                .expect("decode valid_1x1_jpeg");
            assert!(sv.got_frame);
            assert_eq!(sv.frame_size, Some((1, 1)));
            reg.stream_viewer = Some(sv);
        }

        // Window 5: StreamBadge (220x32, "● LIVE", "Waiting for viewers…")
        reg.open_stream_badge(ev_loop.session_mut())
            .expect("open_stream_badge");
        assert_eq!(
            ev_loop.session().window(SurfaceRole::StreamBadge).unwrap().logical_size(),
            (220, 32)
        );
        assert_eq!(
            reg.stream_badge.as_ref().unwrap().viewer_text,
            "Waiting for viewers…"
        );
        let badge_scene = reg.engine.scene(SurfaceRole::StreamBadge).unwrap();
        assert!(scene_has_visible_text(badge_scene, badge_scene.root, "● LIVE"));
    }

    #[test]
    fn f21_t1_06_settings_window_jelly_secret_reveal_and_wobble_physics() {
        let _ro = ReadOnlyGuard::enabled();
        let _spring = SpringGlobalGuard::new();

        let settings = AppSettings {
            animations: true,
            jelly: false,
            ..Default::default()
        };
        let (mut ev_loop, mut reg) = make_headless_registry(settings);
        reg.open_settings(ev_loop.session_mut(), Some("general"))
            .expect("open_settings");

        {
            let hub = reg.hub.as_ref().unwrap();
            let scene = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
            assert!(
                hub.switches.has_hidden_secret(scene, "general"),
                "jelly switch must start hidden"
            );
        }

        // Plain lowercase "jelly" reveals hidden switch
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::TextInput {
                role: SurfaceRole::HubWindow,
                text: "jelly".to_string(),
            },
            1.0,
        );
        {
            let hub = reg.hub.as_ref().unwrap();
            let scene = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
            assert!(
                !hub.switches.has_hidden_secret(scene, "general"),
                "typing 'jelly' on general page must reveal hidden switch"
            );
        }

        // Enable Jelly + Apply
        {
            let mut hub = reg.hub.take().unwrap();
            hub.switches.toggle_key(SettingKey::Jelly, true, 1.1);
            hub.apply_changes(&mut reg.engine, &mut reg.state.settings, &reg.platform, 1.1);
            reg.hub = Some(hub);
        }
        assert!(reg.state.settings.jelly);

        // Pointer release + window drag trigger wobble physics
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerUp {
                role: SurfaceRole::HubWindow,
                x: 80.0,
                y: 200.0,
                button: PointerButton::Left,
            },
            1.2,
        );
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::Moved {
                role: SurfaceRole::HubWindow,
                x: 100,
                y: 100,
            },
            1.21,
        );
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::Moved {
                role: SurfaceRole::HubWindow,
                x: 180,
                y: 140,
            },
            1.22,
        );
        assert!(
            reg.engine.motion.jelly_lean.velocity.abs() > 0.0
                || reg.engine.motion.jelly_squash.velocity.abs() > 0.0,
            "jelly springs must receive non-zero wobble velocity"
        );

        reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.25);
        let surface_node = reg.hub.as_ref().unwrap().surface_node;
        let tr = reg
            .engine
            .scene(SurfaceRole::HubWindow)
            .unwrap()
            .nodes
            .get(surface_node)
            .unwrap()
            .transform;
        assert!(
            tr.skew_x_deg.abs() > 0.0
                || (tr.scale[0] - 1.0).abs() > 1e-4
                || (tr.scale[1] - 1.0).abs() > 1e-4,
            "jelly wobble must apply non-identity transform to Hub surface_node (got {tr:?})"
        );
    }
}

// ============================================================================
// Feature #22 — `HOLM_SELFTEST`, CI Workflows & Footprint Tools (Tier 1)
// ============================================================================
pub mod f22 {
    use std::fs;
    #[cfg(target_os = "linux")]
    use std::process::Command;

    use holm_app::selftest::invariants;
    use holm_tests::{
        IsolatedHolmEnv, TempDir, holm_app_binary, read_png_rgba, workspace_root,
    };
    #[cfg(target_os = "linux")]
    use holm_tests::write_rgba_png;

    fn run_selftest_bin(
        env: &IsolatedHolmEnv,
        out_dir: &std::path::Path,
        hub_page: Option<&str>,
    ) -> std::process::Output {
        let mut cmd = env.command_headless(holm_app_binary());
        cmd.env("HOLM_SELFTEST", out_dir);
        if let Some(page) = hub_page {
            cmd.env("HOLM_SELFTEST_HUB", page);
        }
        cmd.output().expect("execute holm-app selftest")
    }

    #[test]
    fn f22_t1_01_holm_selftest_generates_all_artifacts_and_preserves_settings_json() {
        let env = IsolatedHolmEnv::new("f22-t1-01");
        let st_out = TempDir::new("f22-t1-01-out");

        let sentinel = br#"{"Animations":true,"ThemeDesign":"classic"}"#;
        fs::write(env.settings_path(), sentinel).expect("seed settings.json");

        let out = run_selftest_bin(&env, st_out.path(), None);
        assert!(
            out.status.success(),
            "HOLM_SELFTEST failed ({:?}): stdout={} stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );

        let expected_files = [
            "closed.png",
            "open.png",
            "notification-badges.png",
            "ai-launcher-icons.png",
            "verity.png",
            "verity-moves.png",
            "verity-open.png",
            "verity-open-music.png",
            "beam.png",
            "account.png",
            "report.txt",
        ];
        for name in expected_files {
            let p = st_out.join(name);
            assert!(p.is_file(), "missing selftest artifact {}", p.display());
            assert!(
                fs::metadata(&p).unwrap().len() > 0,
                "empty selftest artifact {}",
                p.display()
            );
        }

        let (cw, ch, _) = read_png_rgba(&st_out.join("closed.png"));
        assert_eq!((cw, ch), (1120, 74));

        let (ow, oh, _) = read_png_rgba(&st_out.join("open.png"));
        assert_eq!(ow, 1120);
        assert!(oh > 74, "open.png height {oh} must exceed closed height 74");

        for name in ["verity-open.png", "verity-open-music.png", "beam.png"] {
            let (w, h, _) = read_png_rgba(&st_out.join(name));
            assert_eq!(w, 1120, "{name} expected 1120px width");
            assert!(h > 74, "{name} expected height > 74");
        }

        let (bw, bh, _) = read_png_rgba(&st_out.join("notification-badges.png"));
        assert_eq!((bw, bh), (708, 60));
        let (aw, ah, _) = read_png_rgba(&st_out.join("ai-launcher-icons.png"));
        assert_eq!((aw, ah), (348, 60));
        let (vw, vh, _) = read_png_rgba(&st_out.join("verity.png"));
        assert_eq!((vw, vh), (2034, 288));
        let (vmw, vmh, _) = read_png_rgba(&st_out.join("verity-moves.png"));
        assert_eq!((vmw, vmh), (1836, 192));
        let (acw, ach, _) = read_png_rgba(&st_out.join("account.png"));
        assert_eq!((acw, ach), (980, 740));

        assert_eq!(
            fs::read(env.settings_path()).expect("read settings.json"),
            sentinel,
            "HOLM_SELFTEST must not mutate settings.json"
        );
    }

    #[test]
    fn f22_t1_02_holm_selftest_report_keys_and_png_corner_alphas() {
        let env = IsolatedHolmEnv::new("f22-t1-02");
        let st_out = TempDir::new("f22-t1-02-out");

        let out = run_selftest_bin(&env, st_out.path(), None);
        assert!(
            out.status.success(),
            "HOLM_SELFTEST failed ({:?}): stdout={} stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );

        let stdout = String::from_utf8_lossy(&out.stdout);
        let report = fs::read_to_string(st_out.join("report.txt")).expect("read report.txt");
        for required_key in [
            "system:",
            "backend:",
            "scaling:",
            "opening frame callbacks:",
            "volume:",
            "meter:",
            "battery:",
            "media:",
            "state: Expanded",
            "window:",
            "corners:",
        ] {
            assert!(
                report.contains(required_key) && stdout.contains(required_key),
                "missing '{required_key}' in report/stdout"
            );
        }

        let closed_path = st_out.join("closed.png");
        let open_path = st_out.join("open.png");
        let (cw, ch, c_rgba) = read_png_rgba(&closed_path);
        assert!(cw >= 16 && ch >= 16);
        let alpha_at = |rgba: &[u8], w: u32, x: u32, y: u32| -> u8 {
            rgba[((y * w + x) * 4 + 3) as usize]
        };
        assert_eq!(alpha_at(&c_rgba, cw, 0, 0), 0);
        assert_eq!(alpha_at(&c_rgba, cw, cw - 1, 0), 0);
        assert_eq!(alpha_at(&c_rgba, cw, 5, 2), 0);

        let (ow, oh, o_rgba) = read_png_rgba(&open_path);
        assert_eq!(alpha_at(&o_rgba, ow, 5, oh / 2), 0);
        assert_eq!(alpha_at(&o_rgba, ow, ow - 6, oh / 2), 0);
        assert_eq!(alpha_at(&o_rgba, ow, 5, 2), 0);
        assert_eq!(alpha_at(&o_rgba, ow, ow / 2, oh / 2), 255);

        let corners_str =
            invariants::verify_png_corners(&closed_path, &open_path).expect("verify_png_corners");
        assert!(corners_str.contains("(5,2)=0,"));

        let inv_src = fs::read_to_string(
            workspace_root().join("crates/holm-app/src/selftest/invariants.rs"),
        )
        .expect("read invariants.rs");
        for fn_name in [
            "check_closed_notch_visibility",
            "check_notification_restart",
            "check_media_button_alignment",
            "check_phone_actions_fit",
            "check_open_notch_visibility",
            "check_weather_location_while_playing",
            "check_expanded_volume_feedback",
            "check_wide_spring_frame",
            "check_opening_content_steady",
            "check_verity_placement",
            "check_reminder_list_scrolls",
        ] {
            assert!(inv_src.contains(fn_name), "missing invariant {fn_name}");
        }
    }

    #[test]
    fn f22_t1_03_holm_selftest_hub_renders_hub_png() {
        let env = IsolatedHolmEnv::new("f22-t1-03");
        let st_out = TempDir::new("f22-t1-03-out");

        let out = run_selftest_bin(&env, st_out.path(), Some("design"));
        assert!(
            out.status.success(),
            "HOLM_SELFTEST_HUB=design failed ({:?}): stdout={} stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );

        let hub_png = st_out.join("hub.png");
        assert!(hub_png.is_file(), "hub.png must be produced");
        let (w, h, rgba) = read_png_rgba(&hub_png);
        assert_eq!((w, h), (980, 740));
        assert!(
            rgba.as_chunks::<4>().0.iter().any(|px| px[3] == 255),
            "hub.png must contain opaque rendered pixels"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn f22_t1_04_compare_py_passes_identical_selftest_pairs_without_pycache() {
        let td = TempDir::new("f22-t1-04");
        let src = td.join("src");
        let out_dir = td.join("out");

        let make_notch_pair = |w: u32, h: u32| -> Vec<u8> {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                for x in (w / 4)..(w * 3 / 4) {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i] = 20;
                    rgba[i + 1] = 22;
                    rgba[i + 2] = 26;
                    rgba[i + 3] = 255;
                }
            }
            rgba
        };
        let closed = make_notch_pair(1120, 74);
        let open = make_notch_pair(1120, 200);
        for sys in ["Linux", "Windows"] {
            write_rgba_png(&src.join(format!("selftest-{sys}/closed.png")), 1120, 74, &closed);
            write_rgba_png(&src.join(format!("selftest-{sys}/open.png")), 1120, 200, &open);
        }

        let pycache = workspace_root().join("tools/selftest/__pycache__");
        let pycache_before = fs::metadata(&pycache).and_then(|m| m.modified()).ok();

        let res = Command::new("python3")
            .current_dir(workspace_root())
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .args(["-B", "tools/selftest/compare.py"])
            .arg(&src)
            .arg(&out_dir)
            .output()
            .expect("run python3 -B tools/selftest/compare.py");
        assert!(
            res.status.success(),
            "compare.py failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&res.stdout),
            String::from_utf8_lossy(&res.stderr)
        );
        let stdout = String::from_utf8_lossy(&res.stdout);
        assert!(stdout.contains("closed.png: Linux vs Windows: 0.000% of pixels noticeably different"));
        assert!(stdout.contains("open.png: Linux vs Windows: 0.000% of pixels noticeably different"));
        assert!(out_dir.join("closed-Linux-vs-Windows.png").is_file());
        assert!(out_dir.join("open-Linux-vs-Windows.png").is_file());
        assert_eq!(
            fs::metadata(&pycache).and_then(|m| m.modified()).ok(),
            pycache_before,
            "python3 -B + PYTHONDONTWRITEBYTECODE=1 must not create or touch __pycache__"
        );
    }

    #[test]
    fn f22_t1_05_footprint_tools_and_ci_dual_os_workflow_contracts() {
        let root = workspace_root();

        #[cfg(target_os = "linux")]
        {
            let env = IsolatedHolmEnv::new("f22-t1-05-fp");
            let json_out = env.tmp_dir.join("footprint.json");
            let md_out = env.tmp_dir.join("footprint.md");
            let bin = holm_app_binary();
            let out = Command::new("bash")
                .current_dir(&root)
                .env("TMPDIR", &env.tmp_dir)
                .env("PYTHONDONTWRITEBYTECODE", "1")
                .args(["tools/measure-footprint.sh", "--bin"])
                .arg(bin)
                .args(["--cpu", "--warmup", "0", "--sample", "1", "--env"])
                .arg(format!("XDG_RUNTIME_DIR={}", env.runtime_dir.display()))
                .arg("--json")
                .arg(&json_out)
                .arg("--markdown")
                .arg(&md_out)
                .output()
                .expect("run tools/measure-footprint.sh");
            assert!(
                out.status.success(),
                "measure-footprint.sh failed:\nstdout: {}\nstderr: {}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let stdout = String::from_utf8_lossy(&out.stdout);
            for col in [
                "AVERAGES",
                "Binary MB",
                "Start Wall ms",
                "Start CPU ms",
                "Private MB",
                "PSS MB",
                "RSS MB",
                "Idle CPU ms/min",
                "Threads",
            ] {
                assert!(stdout.contains(col), "missing column '{col}' in footprint output");
            }
            let json_val: serde_json::Value = serde_json::from_str(
                &fs::read_to_string(&json_out).expect("read footprint JSON"),
            )
            .expect("parse footprint JSON");
            assert_eq!(json_val["results"].as_array().map(Vec::len), Some(1));
            assert_eq!(json_val["averages"].as_array().map(Vec::len), Some(1));
            assert!(json_val["averages"][0]["rss_mb"].as_f64().is_some());
            assert!(json_val["averages"][0]["threads"].as_f64().is_some());

            let md = fs::read_to_string(&md_out).expect("read footprint markdown");
            assert!(md.contains("| Variant |") && md.contains("RSS MB"));
        }

        // Cross-OS script & CI workflow contracts
        let ps1 = fs::read_to_string(root.join("tools/Measure-Footprint.ps1")).unwrap();
        for tok in [
            "PrivateMemorySize64",
            "WorkingSet64",
            "PeakWorkingSet64",
            "TotalProcessorTime",
            "Threads.Count",
            "Stop-Process",
            "finally",
        ] {
            assert!(ps1.contains(tok), "Measure-Footprint.ps1 missing '{tok}'");
        }

        let cross = fs::read_to_string(root.join(".github/workflows/cross-platform.yml")).unwrap();
        for tok in [
            "windows-latest",
            "ubuntu-latest",
            "dotnet test Holm.Tests",
            "HOLM_SELFTEST",
            "compare.py",
            "ProductName",
            "FileVersion",
        ] {
            assert!(cross.contains(tok), "cross-platform.yml missing '{tok}'");
        }

        let rust_ci = fs::read_to_string(root.join(".github/workflows/rust-ci.yml")).unwrap();
        for tok in [
            "windows-latest",
            "ubuntu-latest",
            "cargo clippy --workspace --all-targets --locked -- -D warnings",
            "cargo test --workspace --locked",
            "HOLM_SELFTEST",
            "compare.py",
            "fetch-depth: 0",
            "xvfb-run",
        ] {
            assert!(rust_ci.contains(tok), "rust-ci.yml missing '{tok}'");
        }

        let release = fs::read_to_string(root.join(".github/workflows/release.yml")).unwrap();
        for tok in ["win-x64", "linux-x64", "dotnet test Holm.Tests", "ProductName"] {
            assert!(release.contains(tok), "release.yml missing '{tok}'");
        }

        let dev_rel = fs::read_to_string(root.join(".github/workflows/dev-release.yml")).unwrap();
        for tok in ["win-x64", "linux-x64", "dotnet test Holm.Tests", "test-build"] {
            assert!(dev_rel.contains(tok), "dev-release.yml missing '{tok}'");
        }

        let fp_yml = fs::read_to_string(root.join(".github/workflows/footprint.yml")).unwrap();
        for tok in ["windows-latest", "Measure-Footprint.ps1"] {
            assert!(fp_yml.contains(tok), "footprint.yml missing '{tok}'");
        }
        assert!(
            root.join("tools/measure-footprint.sh").is_file(),
            "tools/measure-footprint.sh missing"
        );
    }
}
