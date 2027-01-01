//! Tests of `storage.md` *Tests* and the vectors of `formats-files.md` 12. Every test has its own temporary folder.

use crate::seal::SystemSeal;
use crate::*;
use std::path::{Path, PathBuf};

/// A fresh temporary data folder of this test only (S2, step 4).
fn temp(tag: &str) -> PathBuf {
    let r = holm_crypto::random_bytes::<8>().unwrap();
    let p = std::env::temp_dir().join(format!("holm-data-test-{tag}-{}", hex(&r)));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn write(p: &Path, b: &[u8]) {
    std::fs::write(p, b).unwrap();
}

// ------------------------------------------------------------------ S3 read

#[test]
fn read_missing_too_large_and_good() {
    let d = temp("read");
    let f = d.join("settings.json");
    assert_eq!(read::read_file(&f, 10), read::Read::Missing);
    write(&f, b"{\"a\":1}");
    assert_eq!(
        read::read_file(&f, 6),
        read::Read::Failed(LoadFailure::TooLarge)
    );
    match read::read_file(&f, 7) {
        read::Read::Got { bytes, sha256 } => {
            assert_eq!(bytes, b"{\"a\":1}");
            assert_eq!(sha256, holm_crypto::sha256(&[&bytes]));
        }
        r => panic!("{r:?}"),
    }
    std::fs::create_dir(d.join("chats.json")).unwrap();
    assert_eq!(
        read::read_file(&d.join("chats.json"), 99),
        read::Read::Failed(LoadFailure::Damaged)
    );
}

#[cfg(unix)]
#[test]
fn read_refuses_a_link() {
    let d = temp("readlink");
    write(&d.join("other"), b"{}");
    std::os::unix::fs::symlink(d.join("other"), d.join("settings.json")).unwrap();
    assert_eq!(
        read::read_file(&d.join("settings.json"), 99),
        read::Read::Failed(LoadFailure::Link)
    );
    std::os::unix::fs::symlink(d.join("nowhere"), d.join("chats.json")).unwrap();
    assert_eq!(
        read::read_file(&d.join("chats.json"), 99),
        read::Read::Failed(LoadFailure::Link)
    );
}

// ------------------------------------------------------------------ S5 atomic write

#[test]
fn atomic_write_replaces_and_leaves_no_helper() {
    let d = temp("write");
    let f = d.join("settings.json");
    let sha =
        write::atomic_write(&f, b"one", &write::Checks::default(), &write::std_rename).unwrap();
    assert_eq!(std::fs::read(&f).unwrap(), b"one");
    let checks = write::Checks {
        last_seen: Some(Some(sha)),
        ..Default::default()
    };
    write::atomic_write(&f, b"two", &checks, &write::std_rename).unwrap();
    assert_eq!(std::fs::read(&f).unwrap(), b"two");
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
}

#[test]
fn atomic_write_stops_when_somebody_else_wrote() {
    let d = temp("changed");
    let f = d.join("settings.json");
    let sha =
        write::atomic_write(&f, b"mine", &write::Checks::default(), &write::std_rename).unwrap();
    write(&f, b"theirs");
    let checks = write::Checks {
        last_seen: Some(Some(sha)),
        ..Default::default()
    };
    assert_eq!(
        write::atomic_write(&f, b"new", &checks, &write::std_rename),
        Err(SaveError::Changed)
    );
    assert_eq!(std::fs::read(&f).unwrap(), b"theirs");
    // A file that was missing when last read and exists now was written by somebody else.
    let checks = write::Checks {
        last_seen: Some(None),
        ..Default::default()
    };
    assert_eq!(
        write::atomic_write(&f, b"new", &checks, &write::std_rename),
        Err(SaveError::Changed)
    );
    // Only touched (same bytes): the write goes on.
    let same = holm_crypto::sha256(&[b"theirs"]);
    let checks = write::Checks {
        last_seen: Some(Some(same)),
        ..Default::default()
    };
    write(&f, b"theirs");
    write::atomic_write(&f, b"new", &checks, &write::std_rename).unwrap();
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
}

#[test]
fn atomic_write_failures_keep_the_old_file() {
    let d = temp("fail");
    let f = d.join("chats.json");
    write(&f, b"old");
    let checks = write::Checks {
        limit: Some(2),
        ..Default::default()
    };
    assert_eq!(
        write::atomic_write(&f, b"abc", &checks, &write::std_rename),
        Err(SaveError::TooLarge)
    );
    let fail = |_: &Path, _: &Path| {
        Err(std::io::Error::from_raw_os_error(if cfg!(windows) {
            112
        } else {
            28
        }))
    };
    assert_eq!(
        write::atomic_write(&f, b"new", &write::Checks::default(), &fail),
        Err(SaveError::DiskFull)
    );
    let bad = |_: &[u8]| false;
    let checks = write::Checks {
        verify: Some(&bad),
        ..Default::default()
    };
    assert_eq!(
        write::atomic_write(&f, b"new", &checks, &write::std_rename),
        Err(SaveError::Seal)
    );
    assert_eq!(std::fs::read(&f).unwrap(), b"old");
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no helper left");
}

#[cfg(unix)]
#[test]
fn atomic_write_refuses_a_link_target() {
    let d = temp("wlink");
    write(&d.join("other"), b"other");
    std::os::unix::fs::symlink(d.join("other"), d.join("settings.json")).unwrap();
    let r = write::atomic_write(
        &d.join("settings.json"),
        b"x",
        &write::Checks::default(),
        &write::std_rename,
    );
    assert_eq!(r, Err(SaveError::Link));
    assert_eq!(std::fs::read(d.join("other")).unwrap(), b"other");
}

#[cfg(unix)]
#[test]
fn written_files_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let d = temp("private");
    let f = d.join("account.json");
    write::atomic_write(&f, b"{}", &write::Checks::default(), &write::std_rename).unwrap();
    assert_eq!(
        std::fs::metadata(&f).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

// ------------------------------------------------------------------ S6 set-aside copies

#[test]
fn set_aside_names_and_never_overwrites() {
    let d = temp("aside");
    write(&d.join("settings.json"), b"damaged");
    // 2026-12-27 14:30:00 UTC
    let t = 1_798_381_800;
    assert_eq!(aside::civil(t), (2026, 12, 27, 14, 30, 0));
    let a = aside::set_aside(&d, "settings.json", t).unwrap();
    assert_eq!(a, "settings.json.unreadable-20261227-143000");
    write(&d.join("settings.json"), b"damaged again");
    let b = aside::set_aside(&d, "settings.json", t).unwrap();
    assert_eq!(b, "settings.json.unreadable-20261227-143000-2");
    assert_eq!(std::fs::read(d.join(&a)).unwrap(), b"damaged");
    assert_eq!(std::fs::read(d.join(&b)).unwrap(), b"damaged again");
    assert_eq!(
        std::fs::read(d.join("settings.json")).unwrap(),
        b"damaged again",
        "copied, never moved"
    );
    assert!(aside::has_copy(
        &d,
        "settings.json",
        &holm_crypto::sha256(&[b"damaged"])
    ));
    assert!(!aside::has_copy(
        &d,
        "settings.json",
        &holm_crypto::sha256(&[b"other"])
    ));
    write(&d.join("totp.json"), b"x");
    assert_eq!(
        aside::set_aside(&d, "totp.json", t).unwrap(),
        "totp.json.unreadable"
    );
    assert_eq!(
        aside::set_aside(&d, "totp.json", t).unwrap(),
        "totp.json.unreadable-20261227-143000"
    );
}

// ------------------------------------------------------------------ SET-032 helper files

#[test]
fn helper_patterns_exactly() {
    use helpers::{Place, is_helper};
    assert!(is_helper("settings.json.0123456789ab.tmp", Place::Data));
    assert!(is_helper("settings.json.0123456789AB.tmp", Place::Data));
    assert!(is_helper("holm3.json.0123456789ab.tmp", Place::Data));
    assert!(is_helper("achievements.json.tmp", Place::Data));
    assert!(is_helper(".secret-0123456789abcdef.tmp", Place::Data));
    assert!(!is_helper(".secret-0123456789abcdef.tmp", Place::Sub));
    assert!(
        !is_helper(".0123456789ab.tmp", Place::Data),
        "name must not be empty"
    );
    assert!(!is_helper("a.0123456789a.tmp", Place::Data));
    assert!(!is_helper("a.0123456789abg.tmp", Place::Data));
    assert!(!is_helper("a.0123456789ag.tmp", Place::Data));
    assert!(!is_helper("settings.json", Place::Data));
    assert!(is_helper("holm.desktop.0123456789ab.tmp", Place::Autostart));
    assert!(!is_helper(
        "other.desktop.0123456789ab.tmp",
        Place::Autostart
    ));
    let d = temp("sweep");
    for n in ["a.json.0123456789ab.tmp", "keep.tmp", "settings.json"] {
        write(&d.join(n), b"");
    }
    std::fs::create_dir(d.join("dir.0123456789ab.tmp")).unwrap();
    assert_eq!(helpers::sweep(&d, Place::Data), 1);
    assert!(d.join("keep.tmp").exists() && d.join("dir.0123456789ab.tmp").exists());
}

// ------------------------------------------------------------------ S9 logs (SET-022, OVL-048)

fn logger(d: &Path, diag: bool) -> log::Logger {
    log::Logger::new(
        d.to_path_buf(),
        diag,
        Box::new(|| (2026, 12, 27, 14, 30, 0)),
    )
}

#[test]
fn log_lines_whole_and_no_diag_without_switch() {
    let d = temp("log");
    assert!(!log::diag_wanted(&d, false));
    let l = std::sync::Arc::new(logger(&d, false));
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let l = l.clone();
            std::thread::spawn(move || {
                for _ in 0..40 {
                    l.error("Beam", Some(holm_base::ErrorCode::R01), "connect");
                    l.diag("Beam", "retry", 3);
                }
            })
        })
        .collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
    let text = std::fs::read_to_string(d.join("error.log")).unwrap();
    let end = if cfg!(windows) { "\r\n" } else { "\n" };
    let lines: Vec<_> = text.split_terminator(end).collect();
    assert_eq!(lines.len(), 320);
    assert!(
        lines
            .iter()
            .all(|l| *l == "2026-12-27 14:30:00 Beam HM-R01 connect")
    );
    assert!(!d.join("diag.log").exists());
    write(&d.join("diag.on"), b"ignored");
    assert!(log::diag_wanted(&d, false));
    let l = logger(&d, true);
    l.diag("Notch", "state", -2);
    l.error("Disk", None, "save");
    let diag = std::fs::read_to_string(d.join("diag.log")).unwrap();
    assert_eq!(diag, format!("2026-12-27 14:30:00 Notch - state -2{end}"));
    assert!(
        std::fs::read_to_string(d.join("error.log"))
            .unwrap()
            .ends_with(&format!("Disk - save{end}"))
    );
}

#[test]
fn log_never_over_512_kib_plus_one_copy() {
    let d = temp("rotate");
    let l = logger(&d, false);
    for _ in 0..30_000 {
        l.error("Disk", None, "a cause of some length");
    }
    let a = std::fs::metadata(d.join("error.log")).unwrap().len();
    let b = std::fs::metadata(d.join("error.log.1")).unwrap().len();
    assert!(a <= log::MAX_LOG && b <= log::MAX_LOG && b > log::MAX_LOG - 100);
}

// ------------------------------------------------------------------ settings.json (formats-files.md 5)

#[test]
fn f1_new_file_is_f1_plus_holm3() {
    assert_eq!(settings::f1_names().len(), 128);
    let s = settings::render(&doc::Doc::empty(), &[], Some("3.0.0"));
    let expect = format!(
        "{},\"Holm3\":\"3.0.0\"}}",
        &settings::F1[..settings::F1.len() - 1]
    );
    assert_eq!(s, expect);
    // A file that holds F1 is written byte for byte.
    let d = settings::read(settings::F1.as_bytes()).unwrap();
    assert!(d.defaulted.is_empty());
    assert_eq!(settings::render(&d.doc, &[], Some("3.0.0")), expect);
}

#[test]
fn unknown_members_stay_missing_ones_go_in_place_and_holm3_last() {
    let file = br#"{"Holm3":"2.9.9","Verity":{"x":1},"Language":"de","Animations":true}"#;
    let d = settings::read(file).unwrap();
    let s = settings::render(&d.doc, &[("Animations", "false".into())], Some("3.0.0"));
    assert!(
        s.starts_with(
            r#"{"Verity":{"x":1},"Language":"de","Animations":false,"WinterSidebarHat":true,"#
        ),
        "{s}"
    );
    assert!(s.ends_with(r#""SettingsLockHash":null,"Holm3":"3.0.0"}"#));
}

#[test]
fn f4_scale_fills_only_missing_sizes_and_is_never_written() {
    let d = settings::read(br#"{"Scale":0.85,"CollapsedScale":1.1}"#).unwrap();
    assert_eq!(settings::scale_fill(&d.doc), (None, Some(0.85)));
    let s = settings::render(&d.doc, &[("ExpandedScale", "0.85".into())], Some("3.0.0"));
    assert!(!s.contains("Scale\":0.85,\"C") && !s.contains("\"Scale\""));
    assert!(s.contains(r#""CollapsedScale":1.1"#) && s.contains(r#""ExpandedScale":0.85"#));
    let d = settings::read(br#"{"Scale":null}"#).unwrap();
    assert_eq!(settings::scale_fill(&d.doc), (Some(1.0), Some(1.0)));
    let d = settings::read(br#"{"Scale":"x"}"#).unwrap();
    assert_eq!(d.defaulted, ["Scale"]);
    assert_eq!(settings::scale_fill(&d.doc), (None, None));
}

#[test]
fn f5_wrong_types_default_one_member_damage_only_critical() {
    for (file, name) in [
        (&br#"{"Animations":"yes"}"#[..], "Animations"),
        (br#"{"Animations":null}"#, "Animations"),
        (br#"{"ExpandedWidth":"520"}"#, "ExpandedWidth"),
        (br#"{"FriendsSince":1.0}"#, "FriendsSince"),
        (
            br#"{"WinterSleighSeen":"2026-12-24T00:00:00"}"#,
            "WinterSleighSeen",
        ),
        (br#"{"Language":null}"#, "Language"),
        (br#"{"FriendInvites":[{"Expires":"x"}]}"#, "FriendInvites"),
    ] {
        assert_eq!(
            settings::read(file).unwrap().defaulted,
            [name],
            "{}",
            String::from_utf8_lossy(file)
        );
    }
    for file in [
        &b""[..],
        b"null",
        br#"{"Animations":true,}"#,
        b"{/*c*/}",
        b"[]",
    ] {
        assert!(settings::read(file).is_err());
    }
    for file in [
        &br#"{"Friends":[{"Name":1}]}"#[..],
        br#"{"FriendsKey":5}"#,
        br#"{"BlockedKeys":[1]}"#,
        br#"{"NoteText":null}"#,
        br#"{"ReminderList":[{"Due":"never"}]}"#,
        br#"{"SendQueue":[{"Text":null}]}"#,
    ] {
        assert!(
            settings::read(file).is_err(),
            "{}",
            String::from_utf8_lossy(file)
        );
    }
    // Not wrong types: null lists, null items, missing members inside items, a date, a valid time, a byte order mark.
    let ok = "\u{FEFF}{\"Friends\":null,\"Shelf\":[null,\"a\"],\"ReminderList\":[{}],\"WinterSleighSeen\":\"2026-12-24\",\"VerityFedAt\":\"2026-12-27T08:00:00.1234567+01:00\",\"Animations\":true,\"Animations\":false}";
    let d = settings::read(ok.as_bytes()).unwrap();
    assert!(d.defaulted.is_empty());
    // A name that stood twice is written once: the last value at the place of the first.
    assert!(settings::render(&d.doc, &[], None).contains(r#""Animations":false"#));
}

#[test]
fn set_019_values_made_safe() {
    use settings::*;
    assert_eq!(safe_width(0.0), 520.0);
    assert_eq!(safe_width(-3.0), 520.0);
    assert_eq!(safe_width(f64::NAN), 520.0);
    assert_eq!(safe_width(f64::INFINITY), 820.0);
    assert_eq!(safe_width(100.0), 420.0);
    assert_eq!(safe_scale(f64::NEG_INFINITY), 0.7);
    assert_eq!(safe_bounce(9.0), 1.5);
    assert_eq!(safe_position(Some(1.5)), 0.5);
    assert_eq!(safe_position(Some(0.25)), 0.25);
}

// ------------------------------------------------------------------ sealing (formats-files.md 4, 8, 12)

const L1: [u8; 32] = [0x42; 32];

fn l1() -> seal::KeyFileSeal {
    seal::KeyFileSeal(holm_crypto::LocalKey::from_bytes(L1))
}

#[test]
fn s2_a2_a3_account_values_open() {
    use holm_crypto::Purpose;
    let s = l1();
    let t = seal::open_text(
        &s,
        Purpose::Account,
        "ATAxMjM0NTY3ODk6O0ht+q7XupN557v1izO6RUdzeqaC4Q==",
    )
    .unwrap();
    assert_eq!(t.expose(), b"hello");
    let k = seal::open_text(
        &s,
        Purpose::Account,
        "AWBhYmNkZWZnaGlqaydIUM+U9rdPI6UNyXqY+Sn7plhkkOQ72AqSjKy80Ny7GEeovAg3LK6MbbFZmVYOFw==",
    )
    .unwrap();
    assert_eq!(k.expose(), (0u8..32).collect::<Vec<_>>());
    assert!(
        seal::open_text(
            &s,
            Purpose::TotpStore,
            "ATAxMjM0NTY3ODk6O0ht+q7XupN557v1izO6RUdzeqaC4Q=="
        )
        .is_err()
    );
    let again = seal::seal_text(&s, Purpose::Account, b"hello").unwrap();
    assert_eq!(
        seal::open_text(&s, Purpose::Account, &again)
            .unwrap()
            .expose(),
        b"hello"
    );
}

#[test]
fn s1_friends_key_opens_and_refusals() {
    use holm_crypto::Purpose;
    let text = "ASAhIiMkJSYnKCkqKwhjQIR2sjJvhoVAJGmhetECF8QB5emfLLfgVUG3BA30QG5F/8VjxwWbHc9XPfqX58fcVEMTGMOO06bxstvy54YbulxooyXYdGIerGdTdMTuzoYzqTTQq2+uSk+QJju3Z/fwJMTdypbI7x+c7aTVYK1c2Azl4XD+An92y9V+kmVZtJ1NgK1WijLso/vODXnmMMTiZdkPOTnCdDc=";
    let s = l1();
    assert_eq!(
        seal::open_text(&s, Purpose::FriendsKey, text)
            .unwrap()
            .expose()
            .len(),
        138
    );
    assert!(seal::open_text(&s, Purpose::Account, text).is_err());
    let mut b = holm_base::base64::decode(text).unwrap();
    b[0] = 2;
    assert!(s.open(Purpose::FriendsKey, &b).is_err());
    b[0] = 1;
    assert!(s.open(Purpose::FriendsKey, &b[..28]).is_err());
}

#[test]
fn t1_totp_file_opens_and_refusals() {
    let file = "HOLMTOTP1.AUBBQkNERUZHSElKS20hmbL6Jf3WV9TOJOSQVqh2PUn+faPCylrfT81GYi9hchR28Jrds3T549TEoyJ6H8V3MWC+JWolSt8CWPyjRwc7shBaKoOy4aHb1QR00mCt13zSawTtpBZwOU91ht5kS3Fbz6FSxaHpuFo/IRKUMcEyIzS4o86HV0wD0Br48lgk6NcelgBpGiDfFjOjz94jj8fbXwJa1vVpuw9DsJFk/+4LT0/fwfTFWNsDq/iIZ+Zy";
    let list = r#"[{"Id":"00000000000000000000000000000001","Title":"Example","Account":"test@example.com","Secret":"JBSWY3DPEHPK3PXP","Digits":6,"Period":30,"Algorithm":"SHA1"}]"#;
    let s = l1();
    assert_eq!(
        seal::open_totp_file(&s, format!(" {file}\n").as_bytes())
            .unwrap()
            .expose(),
        list.as_bytes()
    );
    assert!(seal::open_totp_file(&s, file.replace("TOTP1.", "TOTP2.").as_bytes()).is_err());
    assert!(seal::open_totp_file(&s, list.as_bytes()).is_err());
    let made = seal::totp_file(&s, list.as_bytes()).unwrap();
    assert!(made.starts_with(b"HOLMTOTP1."));
    assert_eq!(
        seal::open_totp_file(&s, &made).unwrap().expose(),
        list.as_bytes()
    );
}

#[test]
fn g1_gif_name_and_prune() {
    assert_eq!(
        gifs::file_name("https://media.giphy.com/media/abc/giphy.gif"),
        "93D7889A7E8C82543E6BFA380389FBF2.gif"
    );
    let d = temp("gifs");
    for i in 0..152 {
        write(&d.join(format!("{i:032}.gif")), b"GIF89a");
    }
    write(&d.join("other.txt"), b"");
    assert_eq!(gifs::prune(&d), 2);
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 151);
}

#[cfg(unix)]
mod linux_key {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn private(d: &Path) {
        std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn refused_keys_stay_unchanged() {
        let d = temp("key");
        private(&d);
        assert!(matches!(seal::load_key(&d), seal::KeyFile::Missing));
        let k = d.join("secret.key");
        write(&k, &[0x42; 31]);
        std::fs::set_permissions(&k, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(matches!(seal::load_key(&d), seal::KeyFile::Refused));
        write(&k, &[0x42; 32]);
        std::fs::set_permissions(&k, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(seal::load_key(&d), seal::KeyFile::Refused));
        assert_eq!(std::fs::read(&k).unwrap(), [0x42; 32]);
        assert_eq!(
            std::fs::metadata(&k).unwrap().permissions().mode() & 0o777,
            0o644
        );
        std::fs::set_permissions(&k, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(matches!(seal::load_key(&d), seal::KeyFile::Accepted(_)));
        std::fs::remove_file(&k).unwrap();
        write(&d.join("real"), &[0x42; 32]);
        std::fs::set_permissions(d.join("real"), std::fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(d.join("real"), &k).unwrap();
        assert!(matches!(seal::load_key(&d), seal::KeyFile::Refused));
    }

    /// LNX-032 on Linux: a `secret.key` file holding L1 (0600, 0700 folder) opens the old S1 and T1 vectors, a new seal
    /// opens again, and a wider folder is set back.
    #[test]
    fn lnx_032_key_file_opens_old_and_new() {
        use holm_crypto::Purpose;
        let d = temp("keyl1");
        private(&d);
        let k = d.join("secret.key");
        write(&k, &L1);
        std::fs::set_permissions(&k, std::fs::Permissions::from_mode(0o600)).unwrap();
        let seal::KeyFile::Accepted(key) = seal::load_key(&d) else {
            panic!("L1 refused")
        };
        let s = seal::KeyFileSeal(key);
        let s1 = "ASAhIiMkJSYnKCkqKwhjQIR2sjJvhoVAJGmhetECF8QB5emfLLfgVUG3BA30QG5F/8VjxwWbHc9XPfqX58fcVEMTGMOO06bxstvy54YbulxooyXYdGIerGdTdMTuzoYzqTTQq2+uSk+QJju3Z/fwJMTdypbI7x+c7aTVYK1c2Azl4XD+An92y9V+kmVZtJ1NgK1WijLso/vODXnmMMTiZdkPOTnCdDc=";
        assert_eq!(
            seal::open_text(&s, Purpose::FriendsKey, s1)
                .unwrap()
                .expose()
                .len(),
            138
        );
        let t1 = "HOLMTOTP1.AUBBQkNERUZHSElKS20hmbL6Jf3WV9TOJOSQVqh2PUn+faPCylrfT81GYi9hchR28Jrds3T549TEoyJ6H8V3MWC+JWolSt8CWPyjRwc7shBaKoOy4aHb1QR00mCt13zSawTtpBZwOU91ht5kS3Fbz6FSxaHpuFo/IRKUMcEyIzS4o86HV0wD0Br48lgk6NcelgBpGiDfFjOjz94jj8fbXwJa1vVpuw9DsJFk/+4LT0/fwfTFWNsDq/iIZ+Zy";
        assert!(seal::open_totp_file(&s, t1.as_bytes()).is_ok());
        let new = s.seal(Purpose::Account, b"hello").unwrap();
        assert_eq!(s.open(Purpose::Account, &new).unwrap().expose(), b"hello");
        // a folder wider than 0700 is set back to 0700 at the next start (storage.md S1 step 5)
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(seal::folder_ok(&d));
        assert_eq!(
            std::fs::metadata(&d).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }

    #[test]
    fn sixteen_at_once_make_one_key() {
        let d = temp("key16");
        private(&d);
        let threads: Vec<_> = (0..16)
            .map(|_| {
                let d = d.clone();
                std::thread::spawn(move || {
                    let k = seal::create_key(&d).unwrap();
                    seal::KeyFileSeal(k)
                        .seal(holm_crypto::Purpose::Account, b"x")
                        .unwrap()
                })
            })
            .collect();
        let sealed: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        let seal::KeyFile::Accepted(k) = seal::load_key(&d) else {
            panic!("no key")
        };
        let s = seal::KeyFileSeal(k);
        assert!(
            sealed
                .iter()
                .all(|b| s.open(holm_crypto::Purpose::Account, b).is_ok())
        );
        let names: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(names, ["secret.key"], "no helper file");
    }

    #[test]
    fn set_001_rights_tightened_and_link_left_alone() {
        let d = temp("rights");
        let target = temp("target");
        write(&target.join("t"), b"x");
        std::fs::set_permissions(target.join("t"), std::fs::Permissions::from_mode(0o644)).unwrap();
        write(&d.join("settings.json"), b"{}");
        std::fs::set_permissions(
            d.join("settings.json"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        std::os::unix::fs::symlink(target.join("t"), d.join("chats.json")).unwrap();
        folder::prepare(&d, true).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&d.join("settings.json")), 0o600);
        assert_eq!(mode(&d), 0o700);
        assert_eq!(mode(&target.join("t")), 0o644);
        let linked = temp("linked");
        let l = d.join("linkdata");
        std::os::unix::fs::symlink(&linked, &l).unwrap();
        assert_eq!(
            folder::prepare(&l, true),
            Err(folder::FolderFault::Link(l.clone()))
        );
    }
}

// ------------------------------------------------------------------ S1 folder (SET-001, SET-028)

#[test]
fn set_028_folder_choice_by_build_kind() {
    let sys = Some(PathBuf::from("/home/test/.config/Holm"));
    let abs = if cfg!(windows) {
        "C:\\dev\\data"
    } else {
        "/dev-data"
    };
    assert_eq!(folder::choose(false, Some(abs), sys.clone()), sys);
    assert_eq!(
        folder::choose(true, Some(abs), sys.clone()),
        Some(PathBuf::from(abs))
    );
    assert_eq!(folder::choose(true, Some("relative"), sys.clone()), sys);
    assert_eq!(folder::choose(true, Some(""), sys.clone()), sys);
    assert_eq!(folder::dev_top(false, Some("300")), None);
    assert_eq!(folder::dev_top(true, Some("300")), Some(300));
    assert_eq!(folder::dev_top(true, Some("-20")), Some(-20));
    assert_eq!(folder::dev_top(true, Some("x")), None);
    assert_eq!(
        folder::linux_place(Some("relative"), Some(Path::new("/home/a"))),
        Some(PathBuf::from("/home/a/.config/Holm"))
    );
    if cfg!(unix) {
        assert_eq!(
            folder::linux_place(Some("/x"), None),
            Some(PathBuf::from("/x/Holm"))
        );
    }
}

#[test]
fn set_001_missing_folders_are_made() {
    let d = temp("make").join("a").join("Holm");
    folder::prepare(&d, true).unwrap();
    assert!(d.is_dir());
    let file = temp("nofolder").join("f");
    write(&file, b"");
    let inside = file.join("Holm");
    assert_eq!(
        folder::prepare(&inside, false),
        Err(folder::FolderFault::NoFolder(inside.clone()))
    );
}

#[test]
fn purposes_and_later_ids() {
    for bad in ["", " ", "a/b", "..", "a\\b"] {
        assert!(!folder::purpose_ok(bad));
    }
    assert!(folder::purpose_ok("Beam"));
    assert!(folder::later_id_ok("0123456789abcdefABCDEF0123456789"));
    assert!(!folder::later_id_ok("0123456789abcdef0123456789abcde"));
    assert!(!folder::later_id_ok("../3456789abcdef0123456789abcdef"));
}

#[test]
fn save_error_words_and_retry_times() {
    assert_eq!(SaveError::Other(5).words(), "error 5");
    assert_eq!(SaveError::DiskFull.words(), "disk full");
    assert_eq!(
        [0, 1, 2, 3, 9].map(retry_after),
        [1_000, 5_000, 30_000, 300_000, 300_000]
    );
}
