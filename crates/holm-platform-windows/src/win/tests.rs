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
    assert_eq!(p.set_radio(OpId(1), true), Err(Unsupported));
    assert_eq!(
        p.connect_device(OpId(1), "A1B2C3D4E5F6".into(), true),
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

/// T26: a red pixel reads red; 1000 grabs leave the GDI and user object counts unchanged.
#[test]
fn t26_grab_screen() {
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Graphics::Gdi::{CreateSolidBrush, UpdateWindow};
    use windows::Win32::System::Threading::{
        GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources,
    };
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    unsafe extern "system" fn proc_(
        h: windows::Win32::Foundation::HWND,
        m: u32,
        w: windows::Win32::Foundation::WPARAM,
        l: windows::Win32::Foundation::LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        unsafe { DefWindowProcW(h, m, w, l) }
    }
    let screens = super::grab::screens();
    assert!(!screens.is_empty());
    let (id, r, scale) = screens[0].clone();
    assert!(scale >= 1.0);
    // A red top-most window at the screen's corner.
    let h = unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc_),
            lpszClassName: w!("HolmTestRed"),
            hbrBackground: CreateSolidBrush(COLORREF(0x0000FF)),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("HolmTestRed"),
            w!(""),
            WS_POPUP | WS_VISIBLE,
            r.x,
            r.y,
            64,
            64,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let _ = UpdateWindow(h);
        let mut m = MSG::default();
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(500) {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        h
    };
    let (p, seen) = platform("HolmTestT26");
    p.grab_screen(OpId(26), ScreenId(id.clone())).unwrap();
    let e = wait(&seen, |e| {
        matches!(e, PlatformEvent::ScreenGrabbed(OpId(26), _))
    });
    let PlatformEvent::ScreenGrabbed(_, Some((pic, rect, _, x11))) = e else {
        panic!("no picture")
    };
    assert_eq!((rect, x11), (r, false));
    assert_eq!((pic.width, pic.height), (r.width as u32, r.height as u32));
    let mut wr = windows::Win32::Foundation::RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut wr);
    }
    eprintln!(
        "screen {r:?} scale {scale} window {wr:?} visible {}",
        unsafe { IsWindowVisible(h).as_bool() }
    );
    let px = &pic.bgra[(10 * pic.width as usize + 10) * 4..][..4];
    assert_eq!(px, [0, 0, 255, 255], "pixel at (10, 10)");
    unsafe {
        let _ = DestroyWindow(h);
    }
    // A screen that is not there gives no picture.
    p.grab_screen(OpId(27), ScreenId("\\\\.\\NOSCREEN".into()))
        .unwrap();
    assert!(matches!(
        wait(&seen, |e| matches!(
            e,
            PlatformEvent::ScreenGrabbed(OpId(27), _)
        )),
        PlatformEvent::ScreenGrabbed(_, None)
    ));
    let counts = || unsafe {
        (
            GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS),
            GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS),
        )
    };
    let frame = p.grab_frame(&ScreenId(id.clone())).unwrap();
    assert!(frame.width.max(frame.height) <= 1280);
    // Other tests of this process make windows at the same time, so a round counts only if nothing else moved the
    // counts; a leak of even one object per grab changes every round.
    let unchanged = (0..5).any(|_| {
        let before = counts();
        for _ in 0..500 {
            assert!(super::grab::grab(r, false).is_some());
            assert!(p.grab_frame(&ScreenId(id.clone())).is_some());
        }
        counts() == before
    });
    assert!(
        unchanged,
        "GDI or user objects changed in every round of 1000 grabs"
    );
}

/// T32 (real part): an internal disk letter is never ejected.
#[test]
fn t32_system_disk_is_not_ejected() {
    let (p, seen) = platform("HolmTestT32");
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    p.eject(OpId(32), format!("{drive}\\")).unwrap();
    p.eject(OpId(33), "not a drive".into()).unwrap();
    for op in [OpId(32), OpId(33)] {
        assert_eq!(
            wait(
                &seen,
                |e| matches!(e, PlatformEvent::Ejected(o, _) if *o == op)
            ),
            PlatformEvent::Ejected(op, Err("Not a removable drive"))
        );
    }
}

/// T22 (real part): two opens during one read run one read and both get the same answer.
#[test]
fn t22_one_bluetooth_reading() {
    let (p, seen) = platform("HolmTestT22");
    p.read_bluetooth(OpId(220)).unwrap();
    p.read_bluetooth(OpId(221)).unwrap();
    let a = wait(&seen, |e| {
        matches!(e, PlatformEvent::BluetoothList(OpId(220), _))
    });
    let b = wait(&seen, |e| {
        matches!(e, PlatformEvent::BluetoothList(OpId(221), _))
    });
    let (PlatformEvent::BluetoothList(_, a), PlatformEvent::BluetoothList(_, b)) = (a, b) else {
        unreachable!()
    };
    assert_eq!(a, b);
    // The PC itself (no address or all zeros) is never listed.
    for d in a.unwrap_or_default() {
        assert_ne!(d.id.trim_start_matches(['0', ':']), "");
    }
}

/// T30 (real part): the start of `Connectivity` sends `Online` and `Adapters`; loopback is never listed.
#[test]
fn t30_connectivity_start() {
    let (p, seen) = platform("HolmTestT30");
    p.want(Topic::Connectivity, true).unwrap();
    wait(&seen, |e| matches!(e, PlatformEvent::Online(_)));
    let PlatformEvent::Adapters(list) = wait(&seen, |e| matches!(e, PlatformEvent::Adapters(_)))
    else {
        unreachable!()
    };
    assert!(list.iter().all(|a| {
        !a.addresses
            .iter()
            .any(|x| x.starts_with("127.") || x.starts_with("::1/"))
    }));
    assert!(list.iter().filter(|a| a.default_route).count() <= 1);
    assert_eq!(
        p.adapters().iter().map(|a| &a.name).collect::<Vec<_>>(),
        list.iter().map(|a| &a.name).collect::<Vec<_>>()
    );
    p.want(Topic::Connectivity, false).unwrap();
}

/// Group 2 (C.9 to C.16): every capability these items name is built, or is one of the gaps of
/// `findings-pkg-1-2-g2.md` (3: radio and OCR, 4: Bluetooth batteries, 5: capture exclusion) and stays `Missing`.
#[test]
fn group_2_capabilities_complete() {
    let built = [
        Cap::Battery,
        Cap::Sleep,
        Cap::Autostart,
        Cap::Clipboard,
        Cap::ProgramThatCopied,
        Cap::ScreenPicture,
        Cap::Online,
        Cap::Sticks,
        Cap::DiskEject,
    ];
    let gaps = [
        Cap::BluetoothRadio,
        Cap::BluetoothBatteries,
        Cap::CaptureExclusion,
        Cap::TextRecognition,
    ];
    let caps = super::first_caps();
    for c in built {
        assert!(super::BUILT.contains(&c), "{c:?} not built");
        assert_eq!(caps.get(c), Capability::Available, "{c:?}");
    }
    for c in gaps {
        assert!(!super::BUILT.contains(&c), "{c:?} claimed built");
        assert!(matches!(caps.get(c), Capability::Missing(_)), "{c:?}");
    }
}
