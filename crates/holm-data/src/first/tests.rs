//! Tests of `first-start.md` *Tests* that the disk side owns without a system: T14, T15, T16, T18, T21 and the
//! kind and permit rules of P2, steps 1 and 4. Every test has its own temporary data folder.

use super::*;
use std::cell::Cell;

fn temp(tag: &str) -> PathBuf {
    let r = holm_crypto::random_bytes::<8>().unwrap();
    let p = std::env::temp_dir().join(format!("holm-first-test-{tag}-{}", hex(&r)));
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// A small fixture in the forms of 2.10.1 (made from test data, no real user data).
fn fixture(d: &Path) {
    std::fs::write(d.join("settings.json"), br#"{"Theme":"dark"}"#).unwrap();
    std::fs::write(d.join("chats.json"), b"not json at all").unwrap();
    std::fs::write(d.join("settings.json.corrupt"), b"old copy").unwrap();
    std::fs::create_dir_all(d.join("designs")).unwrap();
    std::fs::write(d.join("designs").join("custom-a.json"), b"{}").unwrap();
    std::fs::create_dir_all(d.join("Later").join("0123")).unwrap();
    std::fs::write(d.join("Later").join("0123").join("f.txt"), b"later").unwrap();
    // Not data files.
    std::fs::write(d.join("error.log"), b"log").unwrap();
    std::fs::create_dir_all(d.join("gifs")).unwrap();
    std::fs::write(d.join("gifs").join("x.gif"), b"gif").unwrap();
}

fn all_bytes(d: &Path) -> Vec<(String, Vec<u8>)> {
    let (files, _) = data_files(d).unwrap();
    files
        .into_iter()
        .map(|f| (f.rel, std::fs::read(f.path).unwrap()))
        .collect()
}

const NO_STOP: &dyn Fn() -> bool = &|| false;
const ROOM: &dyn Fn(&Path) -> Option<u64> = &|_| Some(u64::MAX);

#[test]
fn data_files_are_the_backup_list() {
    let d = temp("list");
    fixture(&d);
    let rels: Vec<String> = data_files(&d)
        .unwrap()
        .0
        .into_iter()
        .map(|f| f.rel)
        .collect();
    assert_eq!(
        rels,
        [
            "Later/0123/f.txt",
            "chats.json",
            "designs/custom-a.json",
            "settings.json",
            "settings.json.corrupt"
        ]
    );
    let e = temp("empty");
    std::fs::create_dir_all(e.join("designs")).unwrap();
    assert!(
        data_files(&e).unwrap().0.is_empty(),
        "an empty designs/ is no data file"
    );
}

#[test]
fn kind_of_start() {
    let v = "3.0.0";
    let k = |s: SettingsSeen, any| decide_kind(&s, any, v);
    assert_eq!(k(SettingsSeen::Absent, false), StartKind::New);
    assert_eq!(k(SettingsSeen::Passing, true), StartKind::Unknown);
    assert_eq!(
        k(SettingsSeen::Loaded(Some(v.into())), true),
        StartKind::Same
    );
    assert_eq!(
        k(SettingsSeen::Loaded(Some("3.1.0".into())), true),
        StartKind::NewVersion
    );
    assert_eq!(
        k(SettingsSeen::Loaded(Some("2.0.0".into())), true),
        StartKind::NewVersion
    );
    assert_eq!(
        k(SettingsSeen::Loaded(Some("3.0".into())), true),
        StartKind::TakeOver
    );
    assert_eq!(k(SettingsSeen::Loaded(None), true), StartKind::TakeOver);
    assert_eq!(k(SettingsSeen::Absent, true), StartKind::TakeOver);
}

#[test]
fn permit_rules() {
    assert_eq!(
        first_permit(StartKind::Same, false, false),
        PermitState::Open
    );
    assert_eq!(
        first_permit(StartKind::Same, false, true),
        PermitState::Quiet
    );
    assert_eq!(
        first_permit(StartKind::TakeOver, false, false),
        PermitState::Quiet
    );
    assert_eq!(
        first_permit(StartKind::Same, true, false),
        PermitState::Never
    );

    let mut p = Permit::new(StartKind::TakeOver, false);
    p.backing_up();
    p.backup_result(false);
    assert!(!p.open(), "OpenPermit after a failed backup is ignored");
    assert!(!p.may_save());
    p.backup_result(true);
    assert!(p.open());
    assert!(p.may_save());

    let mut n = Permit::new(StartKind::New, true);
    assert!(!n.open(), "Never is left only by Rejoin");
    let mut u = Permit::new(StartKind::Unknown, false);
    assert!(!u.open());
    let mut nv = Permit::new(StartKind::NewVersion, false);
    assert!(nv.open(), "New and NewVersion need no backup");
}

#[test]
fn t14_backup_equals_the_files_before_the_start() {
    let d = temp("t14");
    fixture(&d);
    let before = all_bytes(&d);
    let done = backup(&d, ROOM, NO_STOP, [1; 6]).unwrap();
    assert_eq!(done.name, "backup-before-3.0.0");
    let b = d.join(&done.name);
    for (rel, bytes) in &before {
        assert_eq!(&std::fs::read(b.join(rel)).unwrap(), bytes, "{rel}");
    }
    assert!(!b.join("error.log").exists() && !b.join("gifs").exists());
    let lines = parse_contents(&std::fs::read_to_string(b.join("contents.txt")).unwrap()).unwrap();
    assert_eq!(lines.len(), before.len());
    // T21: the damaged chats.json is copied like any other file and stays byte for byte.
    assert_eq!(
        std::fs::read(d.join("chats.json")).unwrap(),
        b"not json at all"
    );
    assert_eq!(newest_backup(&d).as_deref(), Some("backup-before-3.0.0"));
}

#[test]
fn a_matching_backup_is_this_starts_backup() {
    let d = temp("match");
    fixture(&d);
    backup(&d, ROOM, NO_STOP, [1; 6]).unwrap();
    let again = backup(&d, ROOM, NO_STOP, [2; 6]).unwrap();
    assert_eq!(again.name, "backup-before-3.0.0");
    assert_eq!(finished_backups(&d).len(), 1);
}

#[test]
fn t15_no_room_writes_nothing() {
    let d = temp("t15");
    fixture(&d);
    let before = all_bytes(&d);
    let r = backup(&d, &|_| Some(1000), NO_STOP, [1; 6]);
    assert_eq!(r, Err(BackupCause::NoSpace));
    assert_eq!(all_bytes(&d), before);
    assert!(finished_backups(&d).is_empty());
    assert_eq!(BackupCause::NoSpace.words(), "not enough space");
}

#[test]
fn t16_a_cut_backup_is_never_taken_and_is_removed() {
    let d = temp("t16");
    fixture(&d);
    // Stop after the first block: the half copy stays as .partial.
    let n = Cell::new(0);
    let stop = || {
        n.set(n.get() + 1);
        n.get() > 14
    };
    assert_eq!(backup(&d, ROOM, &stop, [0xab; 6]), Err(BackupCause::Other));
    assert!(finished_backups(&d).is_empty());
    assert!(d.join("backup-before-3.0.0.partial-abababababab").is_dir());
    // The next try removes it and makes a complete backup.
    let done = backup(&d, ROOM, NO_STOP, [1; 6]).unwrap();
    assert_eq!(done.name, "backup-before-3.0.0");
    assert!(!d.join("backup-before-3.0.0.partial-abababababab").exists());
    // A .partial left later is removed by the tidying at Open.
    std::fs::create_dir_all(d.join("backup-before-3.0.0.partial-0123456789ab").join("x")).unwrap();
    std::fs::create_dir_all(d.join("backup-before-3.0.0.partial-nothex")).unwrap();
    assert_eq!(remove_partials(&d), 1);
    assert!(d.join("backup-before-3.0.0.partial-nothex").exists());
}

#[test]
fn t18_changed_files_get_the_next_name_and_the_first_stays() {
    let d = temp("t18");
    fixture(&d);
    backup(&d, ROOM, NO_STOP, [1; 6]).unwrap();
    let first = std::fs::read(d.join("backup-before-3.0.0").join("contents.txt")).unwrap();
    std::fs::write(d.join("settings.json"), br#"{"Theme":"light"}"#).unwrap();
    let done = backup(&d, ROOM, NO_STOP, [2; 6]).unwrap();
    assert_eq!(done.name, "backup-before-3.0.0-2");
    assert_eq!(
        std::fs::read(d.join("backup-before-3.0.0-2").join("settings.json")).unwrap(),
        br#"{"Theme":"light"}"#
    );
    assert_eq!(
        std::fs::read(d.join("backup-before-3.0.0").join("contents.txt")).unwrap(),
        first
    );
    assert_eq!(newest_backup(&d).as_deref(), Some("backup-before-3.0.0-2"));
}

#[test]
fn contents_lines() {
    let h = "a".repeat(64);
    let t = contents_text(&[(h.clone(), 3, "z".into()), (h.clone(), 1, "B/x".into())]);
    assert_eq!(t, format!("{h} 1 B/x\n{h} 3 z\n"));
    assert_eq!(parse_contents(&t).unwrap().len(), 2);
    assert!(parse_contents("zz 1 a\n").is_none());
    assert_eq!(backup_name(1), "backup-before-3.0.0");
    assert_eq!(backup_name(7), "backup-before-3.0.0-7");
}

#[cfg(unix)]
#[test]
fn links_are_never_copied() {
    let d = temp("link");
    fixture(&d);
    let outside = temp("outside");
    std::fs::write(outside.join("secret"), b"x").unwrap();
    std::os::unix::fs::symlink(outside.join("secret"), d.join("account.json")).unwrap();
    let done = backup(&d, ROOM, NO_STOP, [1; 6]).unwrap();
    assert!(done.links_skipped);
    assert!(!d.join(&done.name).join("account.json").exists());
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(d.join(&done.name))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
}
