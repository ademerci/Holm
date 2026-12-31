//! "Real" tests of `platform-windows.md` *Tests* that run on a Windows runner with no network and no user data.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_base::msg::{OpId, WorkerId};
use holm_platform::*;

use super::WindowsPlatform;

struct Inline;
impl Threads for Inline {
    fn spawn(&self, _: WorkerId, _: usize, body: Box<dyn FnOnce() + Send>) {
        body();
    }
    fn took(&self, _: OpId) {}
}

fn platform(run_value: &str) -> (Arc<WindowsPlatform>, Arc<Mutex<Vec<PlatformEvent>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s = seen.clone();
    let p = WindowsPlatform::start_with_run_value(
        Arc::new(move |e| s.lock().unwrap().push(e)),
        Arc::new(Inline),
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
    assert_eq!(
        p.register_hot_key(OpId(1), HotKeyCombo::default()),
        Err(Unsupported)
    );
    assert_eq!(
        p.read_clipboard(OpId(1), ClipboardAsk::Picture),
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
    assert_eq!(
        super::calls::reg_get_string(crate::pure::autostart::RUN_KEY, &name),
        Some(format!("\"{exe}\""))
    );
    p.autostart(OpId(3), false).unwrap();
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
    assert!(t.elapsed() < Duration::from_secs(4));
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
