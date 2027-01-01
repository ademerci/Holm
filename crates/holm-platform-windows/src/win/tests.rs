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

/// T32 (real part): an internal disk is never ejected.
#[test]
fn t32_eject_refuses_internal_disk() {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    assert_eq!(
        super::eject::eject(&format!("{drive}\\")),
        Err(crate::pure::eject::NOT_REMOVABLE)
    );
    let (p, seen) = platform("HolmTestT32");
    p.eject(OpId(1), "Q:\\nothing".into()).unwrap();
    wait(&seen, |e| {
        *e == PlatformEvent::Ejected(OpId(1), Err(crate::pure::eject::NOT_REMOVABLE))
    });
}

fn set_qword(key: &str, name: &str, v: u64) {
    use windows::Win32::System::Registry::*;
    let (k, n) = (super::calls::wide(key), super::calls::wide(name));
    let mut h = HKEY::default();
    unsafe {
        assert!(
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                windows::core::PCWSTR(k.as_ptr()),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut h,
                None,
            )
            .is_ok()
        );
        let _ = RegSetValueExW(
            h,
            windows::core::PCWSTR(n.as_ptr()),
            None,
            REG_QWORD,
            Some(&v.to_le_bytes()),
        );
        let _ = RegCloseKey(h);
    }
}

fn delete_tree(key: &str) {
    use windows::Win32::System::Registry::*;
    let k = super::calls::wide(key);
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, windows::core::PCWSTR(k.as_ptr()));
    }
}

/// T33 (real part): records in a test `ConsentStore`: a running program is listed, a crashed one and Holm's own are
/// not, a package is named by its package, and a stopped record empties the list without a timer of the test.
#[test]
fn t33_privacy_records() {
    let top = format!(r"Software\HolmTest\T33-{}", std::process::id());
    let root = format!(r"{top}\ConsentStore");
    let mut child = std::process::Command::new(r"C:\Windows\System32\cmd.exe")
        .args(["/c", "pause"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let now = super::calls::now_filetime();
    let np = format!(r"{root}\microphone\NonPackaged");
    let cmd = format!(r"{np}\C:#Windows#System32#cmd.exe");
    set_qword(&cmd, "LastUsedTimeStart", now);
    set_qword(&cmd, "LastUsedTimeStop", 0);
    let crashed = format!(r"{np}\C:#nowhere#crashed.exe");
    set_qword(&crashed, "LastUsedTimeStart", now);
    let own = std::env::current_exe()
        .unwrap()
        .display()
        .to_string()
        .replace('\\', "#");
    set_qword(&format!(r"{np}\{own}"), "LastUsedTimeStart", now);
    set_qword(
        &format!(r"{root}\webcam\Contoso.VideoRecorderPro_x1y2"),
        "LastUsedTimeStart",
        now,
    );

    let seen = Arc::new(Mutex::new(Vec::new()));
    let s = seen.clone();
    let p = WindowsPlatform::start_with(
        Arc::new(move |e| s.lock().unwrap().push(e)),
        Arc::new(Real),
        "HolmTestT33",
        &root,
    );
    p.want(Topic::Privacy, true).unwrap();
    let rec = wait(&seen, |e| matches!(e, PlatformEvent::Recording(_)));
    let PlatformEvent::Recording(list) = rec else {
        unreachable!()
    };
    let keys: Vec<_> = list.iter().map(|u| u.key.to_lowercase()).collect();
    assert_eq!(keys, ["cmd"]);
    let cam = wait(&seen, |e| matches!(e, PlatformEvent::Camera(_)));
    let PlatformEvent::Camera(list) = cam else {
        unreachable!()
    };
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].key, "Contoso.VideoRecorderPro");
    assert_eq!(list[0].name, "Video Recorder Pro");

    seen.lock().unwrap().clear();
    set_qword(&cmd, "LastUsedTimeStop", super::calls::now_filetime());
    wait(&seen, |e| *e == PlatformEvent::Recording(Vec::new()));

    p.want(Topic::Privacy, false).unwrap();
    let _ = child.kill();
    let _ = child.wait();
    delete_tree(&top);
}

/// T42 (real part): `FindHandy` is answered; a path it names is a plain file. Nothing is downloaded or started.
#[test]
fn t42_find_handy() {
    let (p, seen) = platform("HolmTestT42");
    p.find_handy(OpId(1)).unwrap();
    if let PlatformEvent::HandyFound(Some(path)) =
        wait(&seen, |e| matches!(e, PlatformEvent::HandyFound(_)))
    {
        let m = std::fs::symlink_metadata(&path).unwrap();
        assert!(m.file_type().is_file());
    }
    // `Dictation` on and off: no bar, no listening.
    p.want(Topic::Dictation, true).unwrap();
    p.move_handy_bar().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    p.want(Topic::Dictation, false).unwrap();
    assert!(
        !seen
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, PlatformEvent::HandyListening(true)))
            || super::calls::runs("handy")
    );
}

/// T43 (real part): `AskPosition` is answered within 12 s; only rounded values leave the backend.
#[test]
fn t43_position() {
    let (p, seen) = platform("HolmTestT43");
    let t = Instant::now();
    p.ask_position(OpId(1)).unwrap();
    let e = loop {
        let found = seen
            .lock()
            .unwrap()
            .iter()
            .find(|e| {
                matches!(
                    e,
                    PlatformEvent::PositionFound(..) | PlatformEvent::PositionFailed(..)
                )
            })
            .cloned();
        if let Some(e) = found {
            break e;
        }
        assert!(t.elapsed() < Duration::from_secs(13), "no answer");
        std::thread::sleep(Duration::from_millis(20));
    };
    if let PlatformEvent::PositionFound(_, lat, lon) = e {
        assert_eq!((lat * 10.0).round() / 10.0, lat);
        assert_eq!((lon * 10.0).round() / 10.0, lon);
    }
}

/// `RefreshNotifications` is always answered (with the list or why not); access is never asked here.
#[test]
fn notifications_answered() {
    let (p, seen) = platform("HolmTestNotify");
    p.refresh_notifications(OpId(1)).unwrap();
    p.refresh_notifications(OpId(2)).unwrap();
    for op in [OpId(1), OpId(2)] {
        wait(
            &seen,
            |e| matches!(e, PlatformEvent::Notifications(o, _) if *o == op),
        );
    }
}

/// C.22 (T45's automatic part): each named device is answered on its own, whatever the machine has; closing ends it.
/// Only the default devices are opened; nothing is recorded or played.
#[test]
fn t45_call_devices_answer_each() {
    let (p, seen) = platform("HolmTestT45");
    let all = vec![
        CallDevice::Microphone,
        CallDevice::Speakers,
        CallDevice::Camera,
    ];
    assert_eq!(
        p.open_call_devices(OpId(45), all.clone()),
        Ok(Some(WorkerId::Session))
    );
    for d in &all {
        wait(
            &seen,
            |e| matches!(e, PlatformEvent::CallDevice(OpId(45), x, _) if x == d),
        );
    }
    assert_eq!(p.close_call_devices(all), Ok(None));
    let n = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, PlatformEvent::CallDevice(..)))
        .count();
    assert_eq!(n, 3, "one answer each");
}
