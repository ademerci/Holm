//! End-to-end and golden C#-interop tests for Holm 2.9.1 (Chausey) & Must-Fix #1-#3.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::hkdf::{HKDF_SHA256, KeyType, Salt};
use aws_lc_rs::pbkdf2::{PBKDF2_HMAC_SHA256, derive as pbkdf2_derive};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use holm_app::l10n::{L10n, L10nArg, L10nCatalog, TEST_L10N_LOCK};
use holm_core::design::Designs;
use holm_core::lyrics::LyricsService;
use holm_core::settings::AppSettings;
use holm_core::settings_lock::{SettingsLock, SettingsLockError};
use holm_core::sharing::{
    AudioChunker, CallAnswer, CallEnd, CallPlayout, CallProtocol, CallSession, CancelToken,
    ChatCrypto, ChatGroup, ChatMessageMeta, ChatState, ChatStore, FriendIdentity, FriendMessage,
    FriendNote, FriendNoteKind, FriendNotes, FriendsCallbacks, FriendsService, GroupInvite,
    GroupInviteAssembler, GroupMember, GroupRules, InboxEndpoints, SecureChannel, ShareCode,
    StreamProtocol, export_p256_private_scalar_d, import_p256_private_pkcs8, new_guid_n,
};
use holm_core::totp::{TotpCode, TotpEntry, TotpParser, TotpStore};
use holm_core::updates::pe_check::VersionTuple;
use holm_core::updates::update_installer::UpdateInstaller;
use holm_tests::{
    LoopbackGuard, LoopbackInboxServer, PeFixtureBuilder, ReadOnlyGuard, TempDir, UnixIdentitySeal,
    load_golden_crypto,
};
use holm_ui::{HubTheme, Look};
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

struct KeyLen32;
impl KeyType for KeyLen32 {
    fn len(&self) -> usize {
        32
    }
}

fn verify_sixty_digit_safety_number(s: &str) {
    let lines: Vec<&str> = s.split('\n').collect();
    assert_eq!(lines.len(), 2, "expected 2 lines in safety number: {s:?}");
    for line in lines {
        let groups: Vec<&str> = line.split(' ').collect();
        assert_eq!(groups.len(), 6, "expected 6 groups per line: {line:?}");
        for g in groups {
            assert_eq!(g.len(), 5, "expected 5 digits in group: {g:?}");
            assert!(g.bytes().all(|b| b.is_ascii_digit()), "non-digit group: {g:?}");
        }
    }
}

// ============================================================================
// Must-Fix #1: HMC1\n chats.json E2EE, Legacy Migration, Corrupt Preservation
// ============================================================================

#[test]
fn must_fix_1_hmc1_chat_store_hkdf_aes_gcm_migration_and_corrupt_backup() {
    let _ro = ReadOnlyGuard::new(false);
    let vectors = load_golden_crypto();
    let alice_v = &vectors["friends"]["alice"];
    let pkcs8 = hex::decode(alice_v["pkcs8_der_hex"].as_str().unwrap()).unwrap();
    let pub_b64 = alice_v["public_key_b64url"].as_str().unwrap();
    let priv_key = import_p256_private_pkcs8(&pkcs8).unwrap();

    // 1. Verify ChatCrypto constants & independent HKDF-SHA256 + AES-256-GCM wire compatibility
    assert_eq!(ChatCrypto::STORAGE_HEADER, "HMC1\n");
    assert_eq!(ChatCrypto::STORAGE_LABEL, b"Holm-ChatStore-v1");

    let scalar_d = export_p256_private_scalar_d(&priv_key).unwrap();
    let salt = Salt::new(HKDF_SHA256, b"Holm-ChatStore-v1");
    let prk = salt.extract(scalar_d.as_ref());
    let mut expected_key = [0u8; 32];
    prk.expand(&[pub_b64.as_bytes()], KeyLen32)
        .unwrap()
        .fill(&mut expected_key)
        .unwrap();

    let derived_key = ChatCrypto::derive_storage_key_raw(&priv_key, pub_b64).unwrap();
    assert_eq!(*derived_key, expected_key);

    let sample_json = r#"{"Chats":{"k":[{"Id":"m1","Mine":true,"Text":"hello","Sent":100,"State":1}]}}"#;
    let sealed = ChatCrypto::encrypt_storage(&expected_key, sample_json).unwrap();
    assert!(sealed.starts_with("HMC1\n"));
    assert!(!sealed.contains("hello"));

    // Independently decrypt HMC1\n envelope: nonce[12] | tag[16] | ct, AAD = "Holm-ChatStore-v1"
    let b64_part = sealed.strip_prefix("HMC1\n").unwrap();
    let mut raw_box = STANDARD.decode(b64_part.trim()).unwrap();
    assert!(raw_box.len() >= 28);
    let nonce = Nonce::assume_unique_for_key(raw_box[..12].try_into().unwrap());
    let (head, ct) = raw_box.split_at_mut(28);
    let tag = &head[12..28];
    let aes = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &expected_key).unwrap());
    let plain = aes
        .open_in_place_separate_tag(nonce, Aad::from(b"Holm-ChatStore-v1"), tag, ct)
        .unwrap();
    assert_eq!(std::str::from_utf8(plain).unwrap(), sample_json);

    // Wrong key & AAD / tampered ciphertext fail cleanly
    assert!(ChatCrypto::decrypt_storage(&[0xAA; 32], &sealed).is_none());
    let mut tampered = STANDARD.decode(b64_part.trim()).unwrap();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    let tampered_wire = format!("HMC1\n{}", STANDARD.encode(&tampered));
    assert!(ChatCrypto::decrypt_storage(&expected_key, &tampered_wire).is_none());

    // 2. Legacy plain JSON migration -> HMC1\n on disk
    let dir = TempDir::new_private("mf1-chats");
    let chats_path = dir.join("chats.json");
    {
        let mut legacy = ChatStore::open(Some(&chats_path));
        legacy.add(
            "friend-key",
            FriendMessage {
                id: "m1".into(),
                mine: true,
                text: "legacy plaintext message".into(),
                sent: 42,
                state: ChatState::Sent,
                ..Default::default()
            },
            false,
        );
        let disk = fs::read_to_string(&chats_path).unwrap();
        assert!(!disk.starts_with("HMC1\n"));
        assert!(disk.contains("legacy plaintext message"));
    }
    let key_arc = Arc::new(*derived_key);
    let key_fn_key = Arc::clone(&key_arc);
    let migrated = ChatStore::open_with_key(
        Some(&chats_path),
        Some(Arc::new(move || Some(key_fn_key.to_vec()))),
    );
    assert!(migrated.is_encrypted_at_rest());
    assert!(!migrated.is_unreadable());
    assert_eq!(migrated.with("friend-key").len(), 1);
    assert_eq!(migrated.with("friend-key")[0].text, "legacy plaintext message");
    let encrypted_disk = fs::read_to_string(&chats_path).unwrap();
    assert!(encrypted_disk.starts_with("HMC1\n"));
    assert!(!encrypted_disk.contains("legacy plaintext message"));

    // 3. Unreadable / wrong-key / damaged chats.json is backed up to .corrupt before it is overwritten
    let wrong_dir = TempDir::new_private("mf1-corrupt");
    let bad_path = wrong_dir.join("chats.json");
    fs::write(&bad_path, &encrypted_disk).unwrap();
    let wrong_key_fn: holm_core::sharing::ChatStorageKeyFn = Arc::new(|| Some(vec![0x55; 32]));
    let mut store = ChatStore::open_with_key(Some(&bad_path), Some(wrong_key_fn));
    assert!(!store.is_unreadable());
    assert!(store.with("friend-key").is_empty());
    let corrupt_backup = wrong_dir.join("chats.json.corrupt");
    assert!(corrupt_backup.is_file());
    assert_eq!(fs::read_to_string(&corrupt_backup).unwrap(), encrypted_disk);

    // New messages are saved again (C# Chat.cs), the original stays in the backup
    store.add(
        "other",
        FriendMessage {
            id: "m2".into(),
            mine: true,
            text: "should not overwrite".into(),
            sent: 99,
            state: ChatState::Sent,
            ..Default::default()
        },
        false,
    );
    assert_ne!(fs::read_to_string(&bad_path).unwrap(), encrypted_disk);
    assert_eq!(fs::read_to_string(&corrupt_backup).unwrap(), encrypted_disk);

    // Also test non-HMC1 corrupt JSON backup + non-overwrite
    let broken_dir = TempDir::new_private("mf1-broken-json");
    let broken_path = broken_dir.join("chats.json");
    let broken_payload = "{corrupt-chats-json";
    fs::write(&broken_path, broken_payload).unwrap();
    let mut broken_store = ChatStore::open(Some(&broken_path));
    assert!(!broken_store.is_unreadable());
    assert_eq!(
        fs::read_to_string(broken_dir.join("chats.json.corrupt")).unwrap(),
        broken_payload
    );
    broken_store.add(
        "k",
        FriendMessage {
            id: "m3".into(),
            mine: true,
            text: "do not overwrite".into(),
            sent: 100,
            state: ChatState::Sent,
            ..Default::default()
        },
        false,
    );
    assert!(fs::read_to_string(&broken_path).unwrap().contains("do not overwrite"));
    assert_eq!(
        fs::read_to_string(broken_dir.join("chats.json.corrupt")).unwrap(),
        broken_payload
    );
}

// ============================================================================
// Must-Fix #2: Unknown Settings Survive, Corrupt Backup, SettingsLock PBKDF2
// ============================================================================

#[test]
fn must_fix_2_settings_unknown_keys_survive_corrupt_backup_and_settings_lock() {
    let _ro = ReadOnlyGuard::new(false);

    // 1. Unknown settings keys survive load -> mutate -> save -> reload
    let dir = TempDir::new_private("mf2-unknown");
    let settings_path = dir.join("settings.json");
    let initial_json = serde_json::json!({
        "Bounce": false,
        "FutureToggle": true,
        "FutureCount": 42,
        "FutureObject": { "nested": ["a", "b"], "flag": false },
    });
    fs::write(&settings_path, serde_json::to_string_pretty(&initial_json).unwrap()).unwrap();

    let mut loaded = AppSettings::load_in(dir.path());
    assert!(!loaded.bounce);
    assert_eq!(loaded.extra_fields.get("FutureToggle"), Some(&serde_json::json!(true)));
    assert_eq!(loaded.extra_fields.get("FutureCount"), Some(&serde_json::json!(42)));
    assert_eq!(
        loaded.extra_fields.get("FutureObject"),
        Some(&serde_json::json!({ "nested": ["a", "b"], "flag": false }))
    );

    loaded.animations = false;
    loaded.save_in(dir.path());

    let disk_val: Value = serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(disk_val["Bounce"], false);
    assert_eq!(disk_val["Animations"], false);
    assert_eq!(disk_val["FutureToggle"], true);
    assert_eq!(disk_val["FutureCount"], 42);
    assert_eq!(
        disk_val["FutureObject"],
        serde_json::json!({ "nested": ["a", "b"], "flag": false })
    );

    let reloaded = AppSettings::load_in(dir.path());
    assert!(!reloaded.animations);
    assert_eq!(reloaded.extra_fields.get("FutureCount"), Some(&serde_json::json!(42)));

    // 2. Unreadable settings.json is backed up to settings.json.corrupt
    for bad in ["{broken json", "[]", "null", "42"] {
        let bad_dir = TempDir::new_private("mf2-corrupt");
        let p = bad_dir.join("settings.json");
        fs::write(&p, bad).unwrap();
        let res = AppSettings::load_in(bad_dir.path());
        assert_eq!(res, AppSettings::default());
        let corrupt = bad_dir.join("settings.json.corrupt");
        assert!(corrupt.is_file(), "missing .corrupt backup for {bad}");
        assert_eq!(fs::read_to_string(&corrupt).unwrap(), bad);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&corrupt).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    // 3. SettingsLock PBKDF2-SHA256 600,000 iterations v1:salt:hash verify/reject
    assert_eq!(SettingsLock::PREFIX, "v1:");
    assert_eq!(SettingsLock::ITERATIONS.get(), 600_000);
    assert_eq!(SettingsLock::SALT_BYTES, 16);
    assert_eq!(SettingsLock::HASH_BYTES, 32);
    assert_eq!(SettingsLock::hash(""), Err(SettingsLockError::EmptyPassword));

    let pw = "Chausey-2.9.1-🔐";
    let hashed = SettingsLock::hash(pw).unwrap();
    let hashed2 = SettingsLock::hash(pw).unwrap();
    assert_ne!(hashed, hashed2, "each hash must generate a fresh random 16B salt");

    let rest = hashed.strip_prefix("v1:").expect("v1: prefix");
    let parts: Vec<&str> = rest.split(':').collect();
    assert_eq!(parts.len(), 2);
    let salt = STANDARD.decode(parts[0]).unwrap();
    let digest = STANDARD.decode(parts[1]).unwrap();
    assert_eq!(salt.len(), 16);
    assert_eq!(digest.len(), 32);

    // Independently recompute PBKDF2-HMAC-SHA256 with 600,000 rounds
    let mut recomputed = [0u8; 32];
    pbkdf2_derive(
        PBKDF2_HMAC_SHA256,
        NonZeroU32::new(600_000).unwrap(),
        &salt,
        pw.as_bytes(),
        &mut recomputed,
    );
    assert_eq!(digest.as_slice(), &recomputed);

    assert!(SettingsLock::verify(Some(&hashed), Some(pw)));
    assert!(!SettingsLock::verify(Some(&hashed), Some("wrong-pass")));
    assert!(!SettingsLock::verify(Some(&hashed), Some("")));
    assert!(!SettingsLock::verify(Some(&hashed), None));
    assert!(!SettingsLock::verify(None, Some(pw)));
    assert!(!SettingsLock::verify(Some(""), Some(pw)));
    assert!(!SettingsLock::verify(
        Some(&hashed.replacen("v1:", "v2:", 1)),
        Some(pw)
    ));
    assert!(!SettingsLock::verify(Some("v1:not-b64:also-bad"), Some(pw)));
    // Tamper 1 bit of stored digest
    let mut bad_digest = digest.clone();
    bad_digest[0] ^= 0x01;
    let tampered_hash = format!("v1:{}:{}", parts[0], STANDARD.encode(&bad_digest));
    assert!(!SettingsLock::verify(Some(&tampered_hash), Some(pw)));
}

// ============================================================================
// Must-Fix #3: InstallPlan JSON + HELPER_SCRIPT PowerShell Execution
// ============================================================================

#[test]
fn must_fix_3_install_plan_matches_all_helper_script_properties() {
    let dir = TempDir::new_private("mf3-plan");
    let app_dir = dir.join("app");
    let work_dir = dir.join("work");
    fs::create_dir_all(&app_dir).unwrap();
    fs::create_dir_all(&work_dir).unwrap();

    let staged_root =
        std::env::temp_dir().join(format!("Holm-update-{:032x}", rand::random::<u128>()));
    let staged_op = staged_root.join(format!("{:032x}", rand::random::<u128>()));
    fs::create_dir_all(&staged_op).unwrap();

    let v1 = VersionTuple::new(2, 9, 0, 0);
    let v2 = VersionTuple::new(2, 9, 1, 0);
    let target = app_dir.join("Holm.exe");
    let staged = staged_op.join("Holm.exe");
    fs::write(&target, PeFixtureBuilder::for_holm(v1).build()).unwrap();
    fs::write(&staged, PeFixtureBuilder::for_holm(v2).build()).unwrap();

    let mut plan =
        UpdateInstaller::create_plan(&target, &staged, &v2, 12345, 999, &work_dir, true).unwrap();
    let json_val = serde_json::to_value(&plan).unwrap();
    let obj = json_val.as_object().unwrap();

    // Scan every `$plan.<Prop>` in UpdateInstaller::HELPER_SCRIPT
    let mut props = BTreeSet::new();
    let script = UpdateInstaller::HELPER_SCRIPT;
    let bytes = script.as_bytes();
    let needle = b"$plan.";
    let mut i = 0;
    while i + needle.len() < bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let start = i + needle.len();
            let mut end = start;
            while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                end += 1;
            }
            if end > start {
                props.insert(&script[start..end]);
            }
            i = end;
        } else {
            i += 1;
        }
    }

    for required in ["ReadyPath", "CancelPath", "ErrorPath"] {
        assert!(props.contains(required), "HELPER_SCRIPT missing $plan.{required}");
        assert!(obj.contains_key(required), "InstallPlan missing {required}");
    }
    for prop in &props {
        assert!(
            obj.contains_key(*prop),
            "InstallPlan JSON missing `$plan.{prop}` referenced by HELPER_SCRIPT"
        );
        assert!(
            !obj[*prop].is_null(),
            "InstallPlan property `{prop}` must not be null"
        );
    }

    assert_eq!(obj["ReadyPath"].as_str().unwrap(), work_dir.join("ready").to_string_lossy());
    assert_eq!(obj["CancelPath"].as_str().unwrap(), work_dir.join("cancel").to_string_lossy());
    assert_eq!(obj["ErrorPath"].as_str().unwrap(), work_dir.join("error.txt").to_string_lossy());

    let work2 = dir.join("work2");
    plan.set_work_directory(&work2);
    assert_eq!(plan.ready_path, work2.join("ready").to_string_lossy());
    assert_eq!(plan.cancel_path, work2.join("cancel").to_string_lossy());
    assert_eq!(plan.error_path, work2.join("error.txt").to_string_lossy());
    let _ = fs::remove_dir_all(&staged_root);
}

#[cfg(target_os = "windows")]
#[test]
fn must_fix_3_windows_powershell_parses_and_dry_runs_helper_script() {
    let dir = TempDir::new_private("mf3-win-ps");
    let app_dir = dir.join("app");
    let staged_dir = dir.join("staged");
    let work_dir = dir.join("work");
    fs::create_dir_all(&app_dir).unwrap();
    fs::create_dir_all(&staged_dir).unwrap();
    fs::create_dir_all(&work_dir).unwrap();

    let v1 = VersionTuple::new(2, 9, 0, 0);
    let v2 = VersionTuple::new(2, 9, 1, 0);
    let target = app_dir.join("Holm.exe");
    let staged = staged_dir.join("Holm.exe");
    fs::write(&target, PeFixtureBuilder::for_holm(v1).build()).unwrap();
    fs::write(&staged, PeFixtureBuilder::for_holm(v2).build()).unwrap();

    let plan = UpdateInstaller::create_plan(
        &target,
        &staged,
        &v2,
        std::process::id(),
        0,
        &work_dir,
        false,
    )
    .unwrap();
    let script_path = work_dir.join("install.ps1");
    fs::write(&script_path, UpdateInstaller::HELPER_SCRIPT).unwrap();

    let parse_cmd = format!(
        "$t=$null;$e=$null;[void][System.Management.Automation.Language.Parser]::ParseFile('{}',[ref]$t,[ref]$e);if($e.Count -gt 0){{$e|ForEach-Object{{Write-Error $_.Message}};exit 1}}",
        script_path.to_string_lossy().replace('\'', "''")
    );
    let ps_exe = UpdateInstaller::powershell_path();
    let parse_res = std::process::Command::new(&ps_exe)
        .args(["-NoProfile", "-NonInteractive", "-Command", &parse_cmd])
        .output()
        .expect("run powershell.exe AST parse");
    assert!(
        parse_res.status.success(),
        "powershell.exe parse failed: {}",
        String::from_utf8_lossy(&parse_res.stderr)
    );

    if let Ok(pwsh_res) = std::process::Command::new("pwsh")
        .args(["-NoProfile", "-NonInteractive", "-Command", &parse_cmd])
        .output()
    {
        assert!(
            pwsh_res.status.success(),
            "pwsh parse failed: {}",
            String::from_utf8_lossy(&pwsh_res.stderr)
        );
    }

    // Dry failing run: parent_start_ticks=0 cannot match running process (or cancel file triggers),
    // verifying HELPER_SCRIPT executes cleanly and writes ErrorPath without replacing TargetPath.
    let mut bad_plan = plan.clone();
    bad_plan.parent_id = 0x7FFF_FFFE;
    let payload = STANDARD.encode(serde_json::to_vec(&bad_plan).unwrap());
    let run_res = std::process::Command::new(&ps_exe)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script_path)
        .args(["-PlanBase64", &payload])
        .current_dir(&work_dir)
        .output()
        .expect("run powershell.exe dry failure");
    assert!(
        run_res.status.success(),
        "helper script exited abnormally: {}",
        String::from_utf8_lossy(&run_res.stderr)
    );
    let err_msg = fs::read_to_string(&bad_plan.error_path).expect("ErrorPath must be written");
    assert!(!err_msg.trim().is_empty(), "ErrorPath must explain the dry failure");
    assert_eq!(fs::read(&target).unwrap(), PeFixtureBuilder::for_holm(v1).build());
}

// ============================================================================
// 2.9.1 Feature: TOTP RFC 6238 Vectors, Parsers & Sealed TotpStore
// ============================================================================

#[test]
fn feature_291_totp_rfc_6238_vectors_parsers_and_sealed_store() {
    let key20 = TotpCode::encode_base32(b"12345678901234567890");
    let key32 = TotpCode::encode_base32(b"12345678901234567890123456789012");
    let key64 = TotpCode::encode_base32(
        b"1234567890123456789012345678901234567890123456789012345678901234",
    );

    // Complete RFC 6238 Appendix B table
    let vectors = [
        (59i64, "94287082", "46119246", "90693936"),
        (1111111109, "07081804", "68084774", "25091201"),
        (1111111111, "14050471", "67062674", "99943326"),
        (1234567890, "89005924", "91819424", "93441116"),
        (2000000000, "69279037", "90698825", "38618901"),
        (20000000000, "65353130", "77737706", "47863826"),
    ];
    for (time, exp_sha1, exp_sha256, exp_sha512) in vectors {
        for (secret, algo, expected) in [
            (&key20, "SHA1", exp_sha1),
            (&key32, "SHA256", exp_sha256),
            (&key64, "SHA512", exp_sha512),
        ] {
            let entry = TotpEntry {
                title: "RFC6238".into(),
                secret: secret.clone(),
                digits: 8,
                period: 30,
                algorithm: algo.into(),
                ..Default::default()
            };
            let generated = TotpCode::generate(&entry, Some(time));
            assert_eq!(generated.code, expected, "time={time} algo={algo}");
            assert_eq!(generated.period, 30);
        }
    }

    assert_eq!(TotpCode::format("123456"), "123 456");
    assert_eq!(TotpCode::format("12345678"), "1234 5678");
    assert_eq!(TotpCode::normalize_secret(Some("not base32: 0189")), "");

    let parsed = TotpParser::parse_otpauth_uri(
        "otpauth://totp/GitHub:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub&digits=6&period=30",
    )
    .expect("otpauth URI");
    assert_eq!(parsed.title, "GitHub");
    assert_eq!(parsed.account.as_deref(), Some("alice"));
    assert_eq!(parsed.secret, "JBSWY3DPEHPK3PXP");
    assert!(TotpParser::parse_otpauth_uri("otpauth://hotp/Test?secret=JBSWY3DPEHPK3PXP&counter=1").is_none());
    assert!(TotpParser::parse_otpauth_uri("otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP&algorithm=MD5").is_none());

    // Sealed TotpStore persistence
    let dir = TempDir::new_private("e2e-totp");
    let store_path = dir.join("totp.dat");
    let seal = Arc::new(UnixIdentitySeal::new(dir.path()));
    let store = TotpStore::open(&store_path, seal.clone());
    assert!(store.add(&parsed).is_some());
    let disk = fs::read_to_string(&store_path).unwrap();
    assert!(disk.starts_with("HOLMTOTP1."));
    assert!(!disk.contains("JBSWY3DPEHPK3PXP"));

    let reopened = TotpStore::open(&store_path, seal);
    assert!(!reopened.unreadable());
    assert_eq!(reopened.active().len(), 1);
    assert_eq!(reopened.active()[0].secret, "JBSWY3DPEHPK3PXP");
}

// ============================================================================
// 2.9.1 Feature: Group Chat (<=16 Members, Safety Number & FriendsService E2E)
// ============================================================================

#[test]
fn feature_291_group_chat_max_16_safety_number_and_live_e2ee_sync() {
    let _ro = ReadOnlyGuard::new(false);
    let _lg = LoopbackGuard::enabled();

    assert_eq!(ChatGroup::MAX_MEMBERS, 16);
    let ids: Vec<FriendIdentity> = (0..18)
        .map(|i| FriendIdentity::create(&format!("Member {i:02}"), Some(FriendIdentity::RELAY_SERVER)).unwrap())
        .collect();
    let members_16: Vec<GroupMember> = ids[..16]
        .iter()
        .map(|id| GroupMember::from_friend(&id.as_friend()))
        .collect();
    let group_id = ChatGroup::new_id();
    let group = ChatGroup {
        id: group_id.clone(),
        name: "Chausey Crew".into(),
        color: Some("#0A84FF".into()),
        version: 1,
        members: members_16,
        gone: Vec::new(),
        created: 1_764_280_000,
    };

    // Split & out-of-order reassembly for 16 members under 4 KB inbox message cap
    let parts = GroupInvite::parts(&group);
    assert!(!parts.is_empty());
    assert!(parts.iter().all(|p| p.len() < 4096));
    let mut asm = GroupInviteAssembler::new();
    let mut assembled = None;
    let now_ts = Timestamp::now();
    for raw in parts.iter().rev() {
        let parsed = GroupInvite::parse_part(Some(raw)).expect("parse group invite part");
        if let Some(g) = asm.add(&ids[0].public_key, parsed, now_ts) {
            assembled = Some(g);
        }
    }
    let assembled = assembled.expect("reassembled 16-member group");
    assert_eq!(assembled.members.len(), 16);

    // 17th/18th member capped at MAX_MEMBERS=16
    let mut expanded_group = assembled.clone();
    expanded_group
        .members
        .push(GroupMember::from_friend(&ids[16].as_friend()));
    expanded_group.version = 2;
    let merged_cap = GroupRules::merge(
        Some(&assembled),
        &expanded_group,
        &ids[0].public_key,
        &ids[1].public_key,
        true,
        false,
        1_764_280_010,
    )
    .expect("version bump merges without exceeding 16 members");
    assert_eq!(merged_cap.members.len(), 16);

    // Safety number: 60 digits, order-independent, deduplicated, sensitive to membership & group ID
    let sn1 = ChatCrypto::group_safety_number(
        &group_id,
        [&ids[0].public_key, &ids[1].public_key, &ids[2].public_key],
    );
    let sn2 = ChatCrypto::group_safety_number(
        &group_id,
        [
            &ids[2].public_key,
            &ids[0].public_key,
            &ids[1].public_key,
            &ids[0].public_key,
        ],
    );
    let sn3 = ChatCrypto::group_safety_number(&group_id, [&ids[0].public_key, &ids[1].public_key]);
    let sn_other_id = ChatCrypto::group_safety_number(
        &ChatGroup::new_id(),
        [&ids[0].public_key, &ids[1].public_key, &ids[2].public_key],
    );
    verify_sixty_digit_safety_number(&sn1);
    assert_eq!(sn1, sn2);
    assert_ne!(sn1, sn3);
    assert_ne!(sn1, sn_other_id);

    // Live E2EE group chat + reaction + leave over LoopbackInboxServer
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let srv = LoopbackInboxServer::start().await;
        let td = TempDir::new_private("e2e-group-live");
        let dir_a = td.join("a");
        let dir_b = td.join("b");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();

        let sa = Arc::new(Mutex::new(AppSettings {
            friends_server: Some(srv.base_url()),
            friends_relay: false,
            ..Default::default()
        }));
        let sb = Arc::new(Mutex::new(AppSettings {
            friends_server: Some(srv.base_url()),
            friends_relay: false,
            ..Default::default()
        }));
        let ep = InboxEndpoints {
            default_server: srv.base_url(),
            relay_server: srv.base_url(),
        };

        let chats_b = Arc::new(Mutex::new(ChatStore::open(Some(&dir_b.join("chats.json")))));
        let chats_b_inv = Arc::clone(&chats_b);
        let chats_b_msg = Arc::clone(&chats_b);
        let chats_b_rx = Arc::clone(&chats_b);
        let left_b = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let left_cl = Arc::clone(&left_b);

        let svc_a = FriendsService::new_with_endpoints(
            sa,
            Arc::new(UnixIdentitySeal::new(&dir_a)),
            Some(dir_a),
            ep.clone(),
            true,
            FriendsCallbacks::default(),
        );
        let svc_b = FriendsService::new_with_endpoints(
            sb,
            Arc::new(UnixIdentitySeal::new(&dir_b)),
            Some(dir_b),
            ep,
            true,
            FriendsCallbacks {
                on_group_invite_received: Some(Arc::new(move |g, _sender, _is_new| {
                    let mut st = chats_b_inv.lock().unwrap();
                    let stored = holm_core::sharing::StoredChatGroup {
                        id: g.id.clone(),
                        name: g.name.clone(),
                        color: g.color.clone(),
                        version: g.version,
                        members: g
                            .members
                            .iter()
                            .map(|m| holm_core::sharing::StoredGroupMember {
                                key: m.key.clone(),
                                name: m.name.clone(),
                                topic: m.topic.clone(),
                                server: m.server.clone(),
                            })
                            .collect(),
                        gone: g.gone.clone(),
                        created: g.created,
                    };
                    st.save_group(stored);
                })),
                on_group_chat_received: Some(Arc::new(
                    move |gid, sender, sender_name, id, text, sent, gif| {
                        chats_b_msg.lock().unwrap().add_with_meta(
                            &ChatStore::group_key(&gid),
                            FriendMessage {
                                id,
                                mine: false,
                                text,
                                sent,
                                gif,
                                state: ChatState::Sent,
                                ..Default::default()
                            },
                            ChatMessageMeta {
                                sender_key: Some(sender),
                                sender_name: Some(sender_name),
                                ..Default::default()
                            },
                            true,
                        );
                    },
                )),
                on_group_reaction_received: Some(Arc::new(move |gid, sender, id, emoji| {
                    chats_b_rx.lock().unwrap().set_group_reaction(
                        &gid,
                        &id,
                        &sender,
                        false,
                        emoji.as_deref(),
                    );
                })),
                on_group_leave_received: Some(Arc::new(move |gid, sender, _sender_name| {
                    left_cl.lock().unwrap().push((gid, sender));
                })),
                ..Default::default()
            },
        );
        let id_a = svc_a.ensure_me().unwrap();
        let id_b = svc_b.ensure_me().unwrap();
        svc_a.replace_friends(vec![id_b.as_friend()]);
        svc_b.replace_friends(vec![id_a.as_friend()]);
        svc_a.restart();
        svc_b.restart();

        let live_group = ChatGroup {
            id: ChatGroup::new_id(),
            name: "Two Peers".into(),
            color: Some("#30D158".into()),
            version: 1,
            members: vec![
                GroupMember::from_friend(&id_a.as_friend()),
                GroupMember::from_friend(&id_b.as_friend()),
            ],
            gone: Vec::new(),
            created: Timestamp::now().as_second(),
        };
        let cancel = CancelToken::new();
        svc_a.send_group_invite_async(&live_group, &cancel).await.unwrap();
        let msg_id = new_guid_n();
        svc_a
            .send_group_chat_async(
                &live_group,
                &msg_id,
                "Hello group!",
                Timestamp::now().as_second(),
                None,
                &cancel,
            )
            .await
            .unwrap();
        svc_a
            .send_group_reaction_async(&live_group, &msg_id, Some("🎉"), &cancel)
            .await
            .unwrap();
        svc_a.send_group_leave_async(&live_group, &cancel).await.unwrap();

        let gkey = ChatStore::group_key(&live_group.id);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            let (has_group, has_msg) = {
                let st = chats_b.lock().unwrap();
                let has_group = st.get_group(&live_group.id).is_some();
                let has_msg = st
                    .message_meta(&gkey, &msg_id)
                    .and_then(|m| m.group_reactions.as_ref())
                    .is_some_and(|r| r.get(&id_a.public_key).map(String::as_str) == Some("🎉"));
                (has_group, has_msg)
            };
            let has_left = !left_b.lock().unwrap().is_empty();
            if has_group && has_msg && has_left {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let st = chats_b.lock().unwrap();
        assert!(st.get_group(&live_group.id).is_some());
        let received = st.find(&gkey, &msg_id).unwrap().clone();
        assert_eq!(received.text, "Hello group!");
        let meta = st.message_meta(&gkey, &msg_id).unwrap();
        assert_eq!(
            meta.group_reactions
                .as_ref()
                .and_then(|r| r.get(&id_a.public_key))
                .map(String::as_str),
            Some("🎉")
        );
        drop(st);
        assert_eq!(left_b.lock().unwrap()[0], (live_group.id, id_a.public_key));

        svc_a.stop();
        svc_b.stop();
    });
}

// ============================================================================
// 2.9.1 Feature: Video Call Protocol & CallSession
// ============================================================================

#[test]
fn feature_291_video_call_protocol_and_session_round_trip() {
    let alice = FriendIdentity::create("Alice", None).unwrap();
    let bob = FriendIdentity::create("Bob", None).unwrap();
    let secret = ShareCode::new_secret();

    // FriendNoteKind::VideoCall requires full 16-byte secret
    let mut call_note = FriendNote::new(FriendNoteKind::VideoCall, "Alice", 10);
    call_note.secret = Some(secret.to_vec());
    let sealed = FriendNotes::seal(&alice, &bob.as_friend(), &call_note).unwrap();
    let (opened, sender) = FriendNotes::open(&bob, &sealed).unwrap();
    assert_eq!(opened.kind, FriendNoteKind::VideoCall);
    assert_eq!(opened.secret.as_deref(), Some(secret.as_slice()));
    assert_eq!(sender, alice.public_key);

    let mut short_secret = FriendNote::new(FriendNoteKind::VideoCall, "Alice", 10);
    short_secret.secret = Some(vec![1, 2, 3, 4]);
    let sealed_bad = FriendNotes::seal(&alice, &bob.as_friend(), &short_secret).unwrap();
    assert!(FriendNotes::open(&bob, &sealed_bad).is_none());

    // Reconnect secret differs from StreamProtocol and between attempts
    assert_ne!(
        CallProtocol::reconnect_secret(&secret, 1),
        CallProtocol::reconnect_secret(&secret, 2)
    );
    assert_ne!(
        CallProtocol::reconnect_secret(&secret, 1),
        StreamProtocol::reconnect_secret(&secret, 1)
    );

    // Frame helpers
    let samples = [0i16, 1, -1, i16::MAX, i16::MIN, 1234];
    let audio_msg = CallProtocol::audio_message(&samples).unwrap();
    assert_eq!(CallProtocol::read_audio(&audio_msg).as_deref(), Some(samples.as_slice()));
    assert!(CallProtocol::read_audio(&[CallProtocol::AUDIO, 1, 2, 3]).is_none());
    assert!(CallProtocol::read_audio(&[CallProtocol::VIDEO, 1, 2]).is_none());

    assert_eq!(
        CallProtocol::read_state(&CallProtocol::state_message(true, false)),
        Some((true, false))
    );
    assert_eq!(
        CallProtocol::read_answer(&CallProtocol::accept_message()),
        CallAnswer::Accepted
    );
    assert_eq!(
        CallProtocol::read_answer(&CallProtocol::decline_message(CallProtocol::DECLINED_BUSY)),
        CallAnswer::Busy
    );
    assert_eq!(
        CallProtocol::read_answer(&CallProtocol::decline_message(CallProtocol::DECLINED_NO_ANSWER)),
        CallAnswer::NoAnswer
    );
    assert_eq!(
        CallProtocol::read_answer(&[CallProtocol::END]),
        CallAnswer::HungUp
    );
    assert_eq!(CallProtocol::fit_video(1280, 720), (640, 360));
    assert_eq!(CallProtocol::fit_video(480, 640), (360, 480));
    assert_eq!(CallPlayout::plan(0, 40), (CallPlayout::CUSHION_MS, false));
    assert_eq!(CallPlayout::plan(CallPlayout::MAX_BUFFERED_MS, 40), (0, true));

    let mut chunker = AudioChunker::new();
    let input: Vec<i16> = (0..(CallProtocol::CHUNK_SAMPLES * 2 + 7)).map(|i| i as i16).collect();
    let mut chunks = Vec::new();
    chunker.add(&input[..100], |c| chunks.push(c.to_vec()));
    chunker.add(&input[100..], |c| chunks.push(c.to_vec()));
    assert_eq!(chunks.len(), 2);

    // Live CallSession over SecureChannel pair
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let (sa, sb) = tokio::io::duplex(64 * 1024);
        let key = [0x33u8; 32];
        let ch_a = Arc::new(SecureChannel::new(sa, &key, true, None, true).unwrap());
        let ch_b = Arc::new(SecureChannel::new(sb, &key, false, None, true).unwrap());

        let sess_a = Arc::new(CallSession::new(ch_a));
        let sess_b = Arc::new(CallSession::new(ch_b));

        let got_audio = Arc::new(Mutex::new(Vec::<i16>::new()));
        let ga_cl = Arc::clone(&got_audio);
        let got_video = Arc::new(Mutex::new(Vec::<u8>::new()));
        let gv_cl = Arc::clone(&got_video);
        let got_state = Arc::new(Mutex::new(None::<(bool, bool)>));
        let gs_cl = Arc::clone(&got_state);

        sess_b.set_on_audio_received(Some(Arc::new(move |s| {
            *ga_cl.lock().unwrap() = s.to_vec();
        })));
        sess_a.set_on_video_received(Some(Arc::new(move |v| {
            *gv_cl.lock().unwrap() = v.to_vec();
        })));
        sess_a.set_on_state_received(Some(Arc::new(move |cam, mic| {
            *gs_cl.lock().unwrap() = Some((cam, mic));
        })));

        let cancel_a = CancelToken::new();
        let cancel_b = CancelToken::new();
        let sa_run = Arc::clone(&sess_a);
        let sb_run = Arc::clone(&sess_b);
        let ca_cl = cancel_a.clone();
        let cb_cl = cancel_b.clone();
        let task_a = tokio::spawn(async move { sa_run.run_async(&ca_cl).await });
        let task_b = tokio::spawn(async move { sb_run.run_async(&cb_cl).await });

        let pcm: Vec<i16> = (0..CallProtocol::CHUNK_SAMPLES).map(|i| (i * 3) as i16).collect();
        sess_a.send_audio(&pcm);
        assert!(sess_b.send_video(&[0xFF, 0xD8, 0x01, 0x02, 0x03]));
        assert!(!sess_b.send_video(&[0x09]), "in-flight video receipt gate must reject 2nd frame");
        sess_b.send_state(false, true);

        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            if !got_audio.lock().unwrap().is_empty()
                && !got_video.lock().unwrap().is_empty()
                && got_state.lock().unwrap().is_some()
                && sess_b.video_ready()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        assert_eq!(*got_audio.lock().unwrap(), pcm);
        assert_eq!(*got_video.lock().unwrap(), vec![0xFF, 0xD8, 0x01, 0x02, 0x03]);
        assert_eq!(*got_state.lock().unwrap(), Some((false, true)));
        assert!(sess_b.video_ready());

        cancel_a.cancel();
        assert_eq!(task_a.await.unwrap(), CallEnd::Local);
        assert_eq!(task_b.await.unwrap(), CallEnd::HungUp);
    });
}

// ============================================================================
// 2.9.1 Feature: 5 Language Catalogs, Lyrics Parsing & 25 Designs Contrast
// ============================================================================

#[test]
fn feature_291_five_language_catalogs_load_and_format() {
    let _l10n_guard = TEST_L10N_LOCK.lock().unwrap();

    // 7 entries in L10n::LANGUAGES: system, en, and 5 translated catalogs
    assert_eq!(L10n::LANGUAGES.len(), 7);
    let mut non_en_codes = Vec::new();
    for entry in L10n::LANGUAGES {
        if entry.catalog.is_some() {
            non_en_codes.push(entry.code);
            let cat = L10nCatalog::from_language(Some(entry.code));
            assert_eq!(cat.code(), entry.code);
            assert!(
                cat.entry_count() > 50,
                "catalog {} loaded too few entries: {}",
                entry.code,
                cat.entry_count()
            );
            // Verify key UI strings actually translate cleanly and do not stay empty
            for key in ["General", "Language", "Apply", "Calculator", "Authenticator"] {
                let translated = cat.t(key);
                assert!(!translated.trim().is_empty(), "{}: empty for {key}", entry.code);
            }
            let pct = cat.format("{0:0}% used", &[L10nArg::Int(100)]);
            assert!(pct.contains("100"), "{}: {pct}", entry.code);
            let formatted = cat.format("{0:N0} tokens · 24 h", &[L10nArg::Int(4800)]);
            assert!(!formatted.is_empty());
        }
    }
    assert_eq!(non_en_codes, ["de", "es", "it", "fr", "gsw"]);

    // System locale resolution & fallback
    assert_eq!(L10nCatalog::from_language_with_system(Some("system"), Some("fr_FR.UTF-8")).code(), "fr");
    assert_eq!(L10nCatalog::from_language_with_system(Some("system"), Some("gsw-CH")).code(), "gsw");
    assert_eq!(L10nCatalog::from_language_with_system(Some("system"), Some("ja_JP")).code(), "en");

    L10n::initialize_with_system(Some("en"), None);
    assert_eq!(L10n::current_code(), "en");
    assert_eq!(L10n::t("General"), "General");
}

#[test]
fn feature_291_lyrics_parsing_and_active_line_tracking() {
    let lrc = "\
[00:10.50]Let's catch a movie and get caught in the rain
[00:15.20][01:02.00]Wherever you are is my favourite place
[00:20.000]And it's a cruel world without you, baby";
    let lines = LyricsService::parse_lrc(Some(lrc)).expect("valid synced LRC");
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0].time, SignedDuration::from_millis(10_500));
    assert_eq!(lines[1].time, SignedDuration::from_millis(15_200));
    assert_eq!(lines[2].time, SignedDuration::from_millis(20_000));
    assert_eq!(lines[3].time, SignedDuration::from_millis(62_000));
    assert_eq!(lines[3].text, "Wherever you are is my favourite place");

    assert!(LyricsService::parse_lrc(Some("Plain line 1\nPlain line 2")).is_none());
    assert!(LyricsService::parse_lrc(Some("[00:10.00]Only one line")).is_none());

    let simple = LyricsService::parse_lrc(Some(
        "[00:10.00]First line here\n[00:14.00]Second line here\n[00:18.00]Third line",
    ))
    .unwrap();
    let (before_idx, _) = LyricsService::find_active(&simple, SignedDuration::from_secs(5), SignedDuration::from_mins(3));
    assert_eq!(before_idx, None);
    let (mid_idx, mid_prog) = LyricsService::find_active(&simple, SignedDuration::from_secs(12), SignedDuration::from_mins(3));
    assert_eq!(mid_idx, Some(0));
    assert!((0.45..=0.75).contains(&mid_prog), "progress={mid_prog}");
    let (second_idx, _) = LyricsService::find_active(&simple, SignedDuration::from_millis(14_500), SignedDuration::from_mins(3));
    assert_eq!(second_idx, Some(1));

    assert_eq!(LyricsService::clean_title("Blinding Lights - Remastered 2020"), "Blinding Lights");
    assert_eq!(LyricsService::clean_title("Stay (feat. Justin Bieber)"), "Stay");
    assert_eq!(LyricsService::clean_title("Midnight [Deluxe Edition]"), "Midnight");

    let exact = LyricsService::parse_exact_response(
        "Song|Artist",
        r#"{"syncedLyrics":"[00:05.00]Line A\n[00:10.00]Line B"}"#,
    )
    .expect("exact synced lyrics");
    assert_eq!(exact.lines.len(), 2);
    assert!(LyricsService::parse_exact_response("Song|Artist", r#"{"plainLyrics":"A\nB","syncedLyrics":null}"#).is_none());

    let search_json = r#"[
        {"duration": 180.0, "plainLyrics": "Plain only"},
        {"duration": 220.0, "syncedLyrics": "[00:05.00]Wrong version\n[00:10.00]Too long"},
        {"duration": 184.0, "syncedLyrics": "[00:05.00]Close match\n[00:10.00]Second line"}
    ]"#;
    let matched = LyricsService::parse_search_response(
        "Song|Artist",
        search_json,
        SignedDuration::from_secs(180),
    )
    .expect("closest synced match within tolerance");
    assert_eq!(matched.lines[0].text, "Close match");
    assert!(
        LyricsService::parse_search_response(
            "Song|Artist",
            search_json,
            SignedDuration::from_secs(120)
        )
        .is_none()
    );

    let get_url = LyricsService::build_get_url(
        "Song Name",
        "Artist A",
        Some("Album"),
        SignedDuration::from_millis(200_400),
    );
    assert!(get_url.starts_with("https://lrclib.net/api/get?"));
    assert!(get_url.contains("duration=200"));
    let search_url = LyricsService::build_search_url("Stay", "The Kid LAROI, Justin Bieber");
    assert!(search_url.starts_with("https://lrclib.net/api/search?"));
    assert!(!search_url.contains("Justin"));
}

#[test]
fn feature_291_all_25_designs_pass_contrast_and_hub_theme() {
    let designs = Designs::built_in();
    assert_eq!(designs.len(), 25);
    let ids: HashSet<&str> = designs.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids.len(), 25);
    assert!(ids.contains("festive"));

    for d in designs {
        assert!(
            Designs::contrast(d.ink, d.panel) >= 4.5,
            "design {} ink vs panel contrast too low",
            d.id
        );
        assert!(
            Designs::contrast(d.ink, d.fill[0]) >= 3.0,
            "design {} ink vs fill[0] contrast too low",
            d.id
        );
        let on_accent = Designs::on_color(d.accent);
        assert!(
            Designs::contrast(on_accent, d.accent) >= 2.5,
            "design {} on_color vs accent contrast too low",
            d.id
        );

        let look = Look::from_design(d.clone());
        let hub = HubTheme::from_look(look);
        assert!(
            Designs::contrast(hub.on_accent.argb(), hub.accent.argb()) >= 2.5,
            "hub on_accent contrast failed for {}",
            d.id
        );
        if !d.glass {
            assert!(
                Designs::contrast(d.ink, d.panel | 0xFF00_0000) >= 2.5,
                "hub panel ink contrast failed for {}",
                d.id
            );
        }
    }
}
