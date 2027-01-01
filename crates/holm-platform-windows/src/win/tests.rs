//! "Real" tests of `platform-windows.md` *Tests* that run on a Windows runner with no network and no user data.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_base::msg::{OpId, WorkerId};
use holm_platform::*;

use super::WindowsPlatform;

struct Real;
impl Threads for Real {
    fn spawn(&self, _: WorkerId, stack: usize, body: Box<dyn FnOnce() + Send>) {
        std::thread::Builder::new()
            .stack_size(stack)
            .spawn(body)
            .unwrap();
    }
    fn took(&self, _: OpId) {}
}

type Seen = Arc<Mutex<Vec<PlatformEvent>>>;

/// Waits up to 10 s for an event that `f` accepts.
fn wait(seen: &Seen, f: impl Fn(&PlatformEvent) -> bool) -> PlatformEvent {
    let t = Instant::now();
    loop {
        if let Some(e) = seen.lock().unwrap().iter().find(|e| f(e)) {
            return e.clone();
        }
        assert!(t.elapsed() < Duration::from_secs(10), "no such event");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn platform(run_value: &str) -> (Arc<WindowsPlatform>, Arc<Mutex<Vec<PlatformEvent>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s = seen.clone();
    let p = WindowsPlatform::start_with_run_value(
        Arc::new(move |e| s.lock().unwrap().push(e)),
        Arc::new(Real),
        run_value,
    );
    (p, seen)
}

/// T1: every name is reported once at start; a missing capability's calls answer `Unsupported` and never panic.
#[test]
fn t1_capabilities_and_missing_calls() {
    let (p, seen) = platform("HolmTestT1");
    let caps: Vec<_> = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, PlatformEvent::Capability(..)))
        .cloned()
        .collect();
    assert_eq!(caps.len(), Cap::ALL.len());
    let c = p.capabilities();
    for (cap, v) in c.iter() {
        if !super::BUILT.contains(&cap) {
            assert!(matches!(v, Capability::Missing(_)), "{cap:?}");
        }
    }
    assert_eq!(p.read_bluetooth(OpId(1)), Err(Unsupported));
    assert_eq!(
        p.grab_screen(OpId(1), ScreenId::default()),
        Err(Unsupported)
    );
    assert_eq!(p.high_res_timer(true), Ok(None));
    assert_eq!(p.trim_memory(), Ok(None));
}

/// T24: on writes the quoted path, off removes it; another Holm's entry and Windows' own switch are honoured.
#[test]
fn t24_autostart() {
    let name = format!("HolmTest{}", std::process::id());
    let (p, seen) = platform(&name);
    let exe = std::env::current_exe().unwrap().display().to_string();
    p.autostart(OpId(2), true).unwrap();
    wait(&seen, |e| {
        matches!(e, PlatformEvent::AutostartDone(OpId(2), _))
    });
    assert_eq!(
        super::calls::reg_get_string(crate::pure::autostart::RUN_KEY, &name),
        Some(format!("\"{exe}\""))
    );
    p.autostart(OpId(3), false).unwrap();
    wait(&seen, |e| {
        matches!(e, PlatformEvent::AutostartDone(OpId(3), _))
    });
    assert_eq!(
        super::calls::reg_get_string(crate::pure::autostart::RUN_KEY, &name),
        None
    );
    // An unquoted entry as an earlier Holm wrote it reads "on".
    assert!(super::calls::reg_set_string(
        crate::pure::autostart::RUN_KEY,
        &name,
        &exe
    ));
    p.autostart_read().unwrap();
    wait(&seen, |e| matches!(e, PlatformEvent::AutostartState(_)));
    assert!(super::calls::reg_delete(
        crate::pure::autostart::RUN_KEY,
        &name
    ));
    let ev = seen.lock().unwrap();
    assert!(ev.contains(&PlatformEvent::AutostartDone(OpId(2), Ok(true))));
    assert!(ev.contains(&PlatformEvent::AutostartDone(OpId(3), Ok(false))));
    assert!(ev.contains(&PlatformEvent::AutostartState(true)));
}

/// T40 (the part that needs no 2.10.1 blob): round trip, a changed byte or another purpose gives `NotMine`, a one-byte
/// secret, a blob without entropy opens by `open_foreign`.
#[test]
fn t40_seal() {
    let (p, _) = platform("HolmTestT40");
    let sealed = p.seal(b"holm test purpose", b"x").unwrap();
    assert_eq!(p.open_sealed(b"holm test purpose", &sealed).unwrap(), b"x");
    assert_eq!(
        p.open_sealed(b"another purpose", &sealed),
        Err(SealError::NotMine)
    );
    let mut bad = sealed.clone();
    let last = bad.len() - 1;
    bad[last] ^= 1;
    assert_eq!(
        p.open_sealed(b"holm test purpose", &bad),
        Err(SealError::NotMine)
    );
    let plain = super::calls::protect(b"foreign", b"").unwrap();
    assert_eq!(p.open_foreign(&plain).unwrap(), b"foreign");
    assert!(
        p.user_name()
            .is_some_and(|n| !n.is_empty() && n.encode_utf16().count() <= 40)
    );
    assert!(p.computer_name().is_some());
}

/// T47 (real part): refused targets never reach the shell; `CheckPaths` answers in order; a missing drive is unreachable.
#[test]
fn t47_open_refusals_and_paths() {
    let (p, seen) = platform("HolmTestT47");
    p.open(OpId(5), "ms-msdt:/id PCWDiagnostic".into()).unwrap();
    p.show_in_folder(OpId(6), "relative\\x".into()).unwrap();
    let dir = std::env::temp_dir().join(format!("holm t47 {}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let t = Instant::now();
    p.check_paths(
        OpId(7),
        vec![dir.clone(), dir.join("gone.txt"), "Q:\\none".into()],
    )
    .unwrap();
    wait(&seen, |e| {
        matches!(e, PlatformEvent::PathExists(OpId(7), _))
    });
    assert!(t.elapsed() < Duration::from_secs(4));
    wait(&seen, |e| matches!(e, PlatformEvent::OpenFailed(OpId(6))));
    wait(&seen, |e| matches!(e, PlatformEvent::OpenFailed(OpId(5))));
    std::fs::remove_dir(&dir).unwrap();
    let ev = seen.lock().unwrap();
    assert!(ev.contains(&PlatformEvent::OpenFailed(OpId(5))));
    assert!(ev.contains(&PlatformEvent::OpenFailed(OpId(6))));
    let answer = ev.iter().find_map(|e| match e {
        PlatformEvent::PathExists(OpId(7), v) => {
            Some(v.iter().map(|(_, s)| *s).collect::<Vec<_>>())
        }
        _ => None,
    });
    assert_eq!(
        answer.unwrap()[..2],
        [PathState::Present { folder: true }, PathState::Missing]
    );
}

/// T21 (real part) and BEA-014: power and free space answer without a panic; `ReadPower` sends `Power`.
#[test]
fn power_and_disk() {
    let (p, seen) = platform("HolmTestPower");
    p.read_power().unwrap();
    p.free_space(OpId(8), std::env::temp_dir()).unwrap();
    p.read_system_disk(OpId(9)).unwrap();
    wait(&seen, |e| matches!(e, PlatformEvent::FreeSpace(OpId(8), _)));
    wait(&seen, |e| {
        matches!(e, PlatformEvent::SystemDisk(OpId(9), _))
    });
    let ev = seen.lock().unwrap();
    assert!(ev.iter().any(|e| matches!(e, PlatformEvent::Power { .. })));
    assert!(
        ev.iter()
            .any(|e| matches!(e, PlatformEvent::FreeSpace(OpId(8), Some(_))))
    );
    assert!(ev.iter().any(
        |e| matches!(e, PlatformEvent::SystemDisk(OpId(9), Some((free, total))) if free <= total)
    ));
}

/// WIN-048: Downloads is always found (fallback under the profile).
#[test]
fn known_folders() {
    let (p, _) = platform("HolmTestFolders");
    assert!(p.known_folder(KnownFolder::Downloads).is_some());
}

/// T44 (real part): two sounds in a row do not block; a missing chime falls back to a system sound.
#[test]
fn t44_sounds() {
    let (p, _) = platform("HolmTestSound");
    let t = Instant::now();
    p.play(Sound::Chime).unwrap();
    p.play(Sound::Alarm).unwrap();
    p.stop_sound().unwrap();
    assert!(t.elapsed() < Duration::from_secs(1));
}

/// T5 (real part): a free shortcut registers, the same shortcut a second time from another window is `Taken`, a key
/// outside the set is refused; unregistering frees it.
#[test]
fn t5_hot_key() {
    let (a, seen_a) = platform("HolmTestT5a");
    let (b, seen_b) = platform("HolmTestT5b");
    let combo = HotKeyCombo {
        ctrl: true,
        alt: true,
        shift: true,
        win: false,
        key: "F11".into(),
    };
    a.register_hot_key(OpId(1), combo.clone()).unwrap();
    let PlatformEvent::HotKeyResult(_, ok_a) = wait(&seen_a, |e| {
        matches!(e, PlatformEvent::HotKeyResult(OpId(1), _))
    }) else {
        unreachable!()
    };
    b.register_hot_key(OpId(2), combo.clone()).unwrap();
    assert_eq!(
        wait(&seen_b, |e| matches!(
            e,
            PlatformEvent::HotKeyResult(OpId(2), _)
        )),
        // Another program may already hold this combo on the runner; then neither gets it.
        PlatformEvent::HotKeyResult(OpId(2), false)
    );
    b.register_hot_key(
        OpId(3),
        HotKeyCombo {
            key: "Tab".into(),
            ..combo.clone()
        },
    )
    .unwrap();
    assert_eq!(
        wait(&seen_b, |e| matches!(
            e,
            PlatformEvent::HotKeyResult(OpId(3), _)
        )),
        PlatformEvent::HotKeyResult(OpId(3), false)
    );
    if ok_a {
        a.unregister_hot_key().unwrap();
        // The unregister runs before the next sync of `a`; give it a moment, then `b` can take it.
        std::thread::sleep(Duration::from_millis(200));
        b.register_hot_key(OpId(4), combo).unwrap();
        assert_eq!(
            wait(&seen_b, |e| matches!(
                e,
                PlatformEvent::HotKeyResult(OpId(4), _)
            )),
            PlatformEvent::HotKeyResult(OpId(4), true)
        );
        b.unregister_hot_key().unwrap();
    }
}

/// T12 (real part): a written text reads back with its number; a private write is marked and reads `Nothing`, but a
/// paste still gets it; `ClearClipboard` with an old number answers `Moved`, with the current one `Cleared`;
/// `ClipboardChanged` arrives while the topic is wanted.
#[test]
fn t12_clipboard() {
    let (p, seen) = platform("HolmTestT12");
    // Window H must be up before a write.
    let t = Instant::now();
    while p.hwnd().is_none() {
        assert!(t.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    p.want(Topic::Clipboard, true).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    p.write_clipboard(
        OpId(1),
        ClipboardContent::Text("holm test".into()),
        ClipboardMark::None,
    )
    .unwrap();
    let PlatformEvent::ClipboardWritten(_, Some(seq1)) = wait(&seen, |e| {
        matches!(e, PlatformEvent::ClipboardWritten(OpId(1), _))
    }) else {
        panic!("write failed")
    };
    p.read_clipboard(OpId(2), ClipboardAsk::TextOrPicture)
        .unwrap();
    assert_eq!(
        wait(&seen, |e| matches!(
            e,
            PlatformEvent::ClipboardRead(OpId(2), _)
        )),
        PlatformEvent::ClipboardRead(OpId(2), ClipboardRead::Text("holm test".into()))
    );
    p.read_clipboard(OpId(3), ClipboardAsk::Picture).unwrap();
    assert_eq!(
        wait(&seen, |e| matches!(
            e,
            PlatformEvent::ClipboardRead(OpId(3), _)
        )),
        PlatformEvent::ClipboardRead(OpId(3), ClipboardRead::Nothing)
    );
    wait(&seen, |e| {
        matches!(e, PlatformEvent::ClipboardChanged { .. })
    });
    p.write_clipboard(
        OpId(4),
        ClipboardContent::Text("secret".into()),
        ClipboardMark::Private,
    )
    .unwrap();
    let PlatformEvent::ClipboardWritten(_, Some(seq2)) = wait(&seen, |e| {
        matches!(e, PlatformEvent::ClipboardWritten(OpId(4), _))
    }) else {
        panic!("write failed")
    };
    assert!(seq2 > seq1);
    p.read_clipboard_formats(OpId(5)).unwrap();
    let PlatformEvent::ClipboardFormats(_, Some((names, _))) = wait(&seen, |e| {
        matches!(e, PlatformEvent::ClipboardFormats(OpId(5), _))
    }) else {
        panic!("formats unreadable")
    };
    assert!(names.iter().any(|n| n == crate::pure::clip::EXCLUDE));
    p.read_clipboard(OpId(6), ClipboardAsk::TextOrPicture)
        .unwrap();
    assert_eq!(
        wait(&seen, |e| matches!(
            e,
            PlatformEvent::ClipboardRead(OpId(6), _)
        )),
        PlatformEvent::ClipboardRead(OpId(6), ClipboardRead::Nothing)
    );
    p.read_clipboard(OpId(7), ClipboardAsk::PasteText).unwrap();
    assert_eq!(
        wait(&seen, |e| matches!(
            e,
            PlatformEvent::ClipboardRead(OpId(7), _)
        )),
        PlatformEvent::ClipboardRead(OpId(7), ClipboardRead::Text("secret".into()))
    );
    p.clear_clipboard(OpId(8), seq1).unwrap();
    assert_eq!(
        wait(&seen, |e| matches!(
            e,
            PlatformEvent::ClipboardCleared(OpId(8), _)
        )),
        PlatformEvent::ClipboardCleared(OpId(8), ClipboardCleared::Moved)
    );
    p.clear_clipboard(OpId(9), seq2).unwrap();
    assert_eq!(
        wait(&seen, |e| matches!(
            e,
            PlatformEvent::ClipboardCleared(OpId(9), _)
        )),
        PlatformEvent::ClipboardCleared(OpId(9), ClipboardCleared::Cleared)
    );
    p.want(Topic::Clipboard, false).unwrap();
}

/// T16 (real part): `Want(Drives)` lists only removable drives, never A or B, and a restarted system events thread
/// comes back with window H.
#[test]
fn drives_and_restart() {
    let (p, seen) = platform("HolmTestDrives");
    p.want(Topic::Drives, true).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    for e in seen.lock().unwrap().iter() {
        if let PlatformEvent::DriveArrived(d) = e {
            assert!(d.at_start && !d.id.starts_with('A') && !d.id.starts_with('B'));
        }
    }
    p.restart(WorkerId::SystemEvents);
    let t = Instant::now();
    while p.hwnd().is_none() {
        assert!(t.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("holm-g4-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// T51: a key with SQL text returns exactly its row; a missing file is not created; no file appears beside an opened
/// database; links are refused; a value over 64 KiB is refused. T52: the library comes from System32.
#[test]
fn t51_t52_foreign_rows() {
    use crate::pure::sqlite::{Cell, ForeignError};
    let d = temp("db");
    let f = d.join("live.db");
    super::sqlite::make(
        &f,
        "CREATE TABLE t(k TEXT, v INTEGER, b BLOB, n);\
         INSERT INTO t VALUES('a', 1, x'0102', NULL);\
         INSERT INTO t VALUES('x'' OR ''1''=''1', 2, x'', NULL);\
         CREATE TABLE big(v BLOB); INSERT INTO big VALUES(zeroblob(70000));",
    );
    let before: Vec<_> = std::fs::read_dir(&d)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    let (p, _) = platform("HolmTestT51");
    let q = "SELECT k, v, b, n FROM t WHERE k = ?1";
    assert_eq!(
        p.foreign_rows(&f, q, Some("a")),
        Ok(vec![vec![
            Cell::Text("a".into()),
            Cell::Integer(1),
            Cell::Bytes(vec![1, 2]),
            Cell::Null
        ]])
    );
    let evil = "x' OR '1'='1";
    let rows = p.foreign_rows(&f, q, Some(evil)).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][1], Cell::Integer(2));
    assert_eq!(
        p.foreign_rows(&f, "SELECT v FROM big", None),
        Err(ForeignError::TooLarge)
    );
    assert_eq!(
        p.foreign_rows(&f, "NOT SQL", None),
        Err(ForeignError::Query)
    );
    let after: Vec<_> = std::fs::read_dir(&d)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(before, after);
    let missing = d.join("missing.db");
    assert_eq!(
        p.foreign_rows(&missing, q, None),
        Err(ForeignError::Unavailable)
    );
    assert!(!missing.exists());
    if std::os::windows::fs::symlink_file(&f, d.join("link.db")).is_ok() {
        assert_eq!(
            p.foreign_rows(&d.join("link.db"), q, Some("a")),
            Err(ForeignError::Unavailable)
        );
    }
    // T52: the loaded module is System32's.
    let m = unsafe {
        windows::Win32::System::LibraryLoader::GetModuleHandleW(windows::core::w!("winsqlite3.dll"))
    }
    .unwrap();
    let mut buf = [0u16; 512];
    let n = unsafe { windows::Win32::System::LibraryLoader::GetModuleFileNameW(Some(m), &mut buf) };
    let path = String::from_utf16_lossy(&buf[..n as usize]).to_ascii_lowercase();
    assert!(path.contains("\\system32\\"), "{path}");
    let _ = std::fs::remove_dir_all(&d);
}

/// T54: a program that starts a child and overruns the time limit leaves neither running; output is capped; `info`
/// names this test program.
#[test]
fn t54_processes() {
    let (p, _) = platform("HolmTestT54");
    let me = p.process_info(std::process::id()).unwrap();
    assert_eq!(
        me.program.canonicalize().unwrap(),
        std::env::current_exe().unwrap().canonicalize().unwrap()
    );
    let cmd = std::path::PathBuf::from(std::env::var("ComSpec").unwrap());
    let d = temp("proc");
    let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let out = p.run_process(
        &cmd,
        &a(&["/c", "echo hello"]),
        &d,
        Duration::from_secs(20),
        3,
    );
    assert_eq!(out.exit, Some(0));
    assert_eq!(out.output, b"hel");
    // A child holding a file open, and the parent overrunning; both end at the limit.
    let held = d.join("held.txt");
    // `start /b` inherits the redirected output, so the child ping holds the file.
    let line = a(&[
        "/c",
        "start",
        "/b",
        "ping",
        "-n",
        "30",
        "127.0.0.1",
        ">",
        &held.display().to_string(),
        "&",
        "ping",
        "-n",
        "30",
        "127.0.0.1",
    ]);
    let t = Instant::now();
    let out = p.run_process(&cmd, &line, &d, Duration::from_secs(2), 1 << 20);
    assert_eq!(out.exit, None);
    assert!(t.elapsed() < Duration::from_secs(15));
    std::thread::sleep(Duration::from_millis(1500));
    assert!(held.exists(), "the child did not start");
    std::fs::remove_file(&held).expect("the child still holds its file");
    let none = p.run_process(&d.join("missing.exe"), &[], &d, Duration::from_secs(1), 10);
    assert_eq!(none.exit, None);
    let _ = std::fs::remove_dir_all(&d);
}

/// C.26 (T48's real part): a missing Downloads folder lists empty, then each file of the folder appears; renames,
/// deletes and Screenshots PNGs follow. Works in temp folders, never the user's.
#[test]
fn folder_watches() {
    let d = temp("watch");
    let dl = d.join("Downloads");
    let shots = d.join("Shots");
    std::fs::create_dir(&shots).unwrap();
    let (p, seen) = platform("HolmTestWatch");
    *p.test_folders.lock().unwrap() = vec![
        (KnownFolder::Downloads, dl.clone()),
        (KnownFolder::Screenshots, shots.clone()),
    ];
    p.watch_folder(WatchedFolder::Downloads, true).unwrap();
    wait(&seen, |e| *e == PlatformEvent::FolderListing(vec![]));
    let _ = std::fs::create_dir(&dl);
    // The folder may be seen before the file is written: either way a `FileAppeared` follows.
    std::fs::write(dl.join("a.zip"), b"x").unwrap();
    wait(&seen, |e| {
        *e == PlatformEvent::FileAppeared(dl.join("a.zip"))
    });
    std::thread::sleep(Duration::from_millis(200));
    std::fs::rename(dl.join("a.zip"), dl.join("b.zip")).unwrap();
    wait(&seen, |e| {
        *e == PlatformEvent::FileRenamed(dl.join("a.zip"), dl.join("b.zip"))
    });
    std::fs::remove_file(dl.join("b.zip")).unwrap();
    wait(&seen, |e| {
        *e == PlatformEvent::FileDeleted(dl.join("b.zip"))
    });
    assert_eq!(p.want(Topic::Screenshots, true), Err(Unsupported));
    // `ScreenPicture` is fixed at start; group 3 builds it, so the test sets it by hand.
    let mut c = p.capabilities();
    c.set(Cap::ScreenPicture, Capability::Available);
    *p.caps.lock().unwrap() = crate::pure::caps::CapTable::new(c);
    p.want(Topic::Screenshots, true).unwrap();
    wait(&seen, |e| {
        *e == PlatformEvent::ShotFolderChanged {
            path: shots.clone(),
            named_only: false,
        }
    });
    std::fs::write(shots.join("s.txt"), b"x").unwrap();
    std::fs::write(shots.join("s.png"), b"x").unwrap();
    wait(&seen, |e| {
        *e == PlatformEvent::ShotFile(shots.join("s.png"))
    });
    assert!(
        !seen
            .lock()
            .unwrap()
            .contains(&PlatformEvent::ShotFile(shots.join("s.txt")))
    );
    p.watch_folder(WatchedFolder::Downloads, false).unwrap();
    p.want(Topic::Screenshots, false).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let _ = std::fs::remove_dir_all(&d);
}

/// `ReadFileFacts`: size, head of at most 256 bytes, folders with an empty head, a missing path none.
#[test]
fn file_facts() {
    let d = temp("facts");
    std::fs::write(d.join("f"), vec![7u8; 300]).unwrap();
    let (p, seen) = platform("HolmTestFacts");
    p.read_file_facts(OpId(9), vec![d.join("f"), d.clone(), d.join("none")])
        .unwrap();
    let PlatformEvent::FileFacts(_, f) =
        wait(&seen, |e| matches!(e, PlatformEvent::FileFacts(OpId(9), _)))
    else {
        unreachable!()
    };
    let file = f[0].as_ref().unwrap();
    assert_eq!(
        (file.size, file.head.as_ref().unwrap().len(), file.folder),
        (300, 256, false)
    );
    let dir = f[1].as_ref().unwrap();
    assert_eq!((dir.folder, dir.head.as_deref()), (true, Some(&[][..])));
    assert!(f[2].is_none());
    let _ = std::fs::remove_dir_all(&d);
}

/// C.28: locale names are read, the offset is whole minutes within a day, the clock goes forward.
#[test]
fn locale_and_clock() {
    let (p, _) = platform("HolmTestClock");
    let l = p.locale();
    assert!(!l.format.is_empty() && !l.decimal.is_empty(), "{l:?}");
    assert!(p.offset_at(holm_base::msg::Wall(1_700_000_000_000)).abs() <= 14 * 60);
    let a = p.mono_now();
    std::thread::sleep(Duration::from_millis(30));
    assert!(p.mono_now() > a);
}
