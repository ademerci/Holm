//! Kind-X tests of the sound client (platform-linux.md *Tests*, LNX-012 to LNX-015, LNX-026, LNX-030): a private
//! `pulseaudio` per test with null sinks and a null source, and `pacat` copies as fake players and recorders.
//! Without `pulseaudio` they are skipped, except in CI (`CI` set), where that is a failure.

use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_base::msg::OpId;
use holm_platform::*;

use crate::pure::sys;
use crate::system::LinuxPlatform;

struct Pulse {
    child: Child,
    dir: PathBuf,
    addr: String,
}

impl Drop for Pulse {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn_pulse(dir: &Path) -> Option<Pulse> {
    let run = dir.join("run");
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&run);
    let sock = dir.join("native");
    let _ = std::fs::remove_file(&sock);
    let child = Command::new("pulseaudio")
        .args([
            "-n",
            "--daemonize=no",
            "--exit-idle-time=-1",
            "--use-pid-file=no",
            "--realtime=no",
            "--high-priority=no",
            "--disable-shm=yes",
            "--log-target=stderr",
            "--log-level=error",
            "-L",
            &format!(
                "module-native-protocol-unix socket={} auth-anonymous=1",
                sock.display()
            ),
            "-L",
            "module-null-sink sink_name=speakers",
            "-L",
            "module-null-sink sink_name=phones sink_properties=device.form_factor=headphone",
            "-L",
            "module-null-source source_name=mic",
        ])
        .env("HOME", dir)
        .env("XDG_RUNTIME_DIR", &run)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env_remove("PULSE_SERVER")
        // One server per session bus (org.PulseAudio1): each test's server stays off the bus.
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/bus")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(dir.join("log")).map_or(Stdio::null(), Stdio::from))
        .spawn();
    let Ok(child) = child else {
        assert!(
            std::env::var_os("CI").is_none(),
            "pulseaudio is needed in CI"
        );
        return None;
    };
    let p = Pulse {
        child,
        dir: dir.to_path_buf(),
        addr: format!("unix:{}", sock.display()),
    };
    let until = Instant::now() + Duration::from_secs(15);
    while !sock.exists() {
        assert!(
            Instant::now() < until,
            "pulseaudio did not start: {}",
            std::fs::read_to_string(dir.join("log")).unwrap_or_default()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // A server answers once pactl does.
    while !pactl_ok(&p, &["info"]) {
        assert!(Instant::now() < until, "pulseaudio does not answer");
        std::thread::sleep(Duration::from_millis(50));
    }
    pactl(&p, &["set-default-sink", "speakers"]);
    pactl(&p, &["set-default-source", "mic"]);
    Some(p)
}

fn pulse(name: &str) -> Option<Pulse> {
    spawn_pulse(&sys::temp(name))
}

fn pactl_ok(p: &Pulse, args: &[&str]) -> bool {
    Command::new("pactl")
        .arg(format!("--server={}", p.addr))
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn pactl(p: &Pulse, args: &[&str]) -> String {
    let o = Command::new("pactl")
        .arg(format!("--server={}", p.addr))
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .expect("pactl is needed with pulseaudio");
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// `pacat` copied under another name, so the server sees that binary (`application.process.binary`).
fn program(p: &Pulse, name: &str, args: &[&str], stdin: Stdio) -> Child {
    let bin = p.dir.join(name);
    if !bin.exists() {
        std::fs::copy("/usr/bin/pacat", &bin).expect("pacat is needed with pulseaudio");
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    Command::new(&bin)
        .arg(format!("--server={}", p.addr))
        .args(["--raw", "--format=s16le", "--rate=8000", "--channels=1"])
        .args(args)
        .stdin(stdin)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

struct Killed(Child);
impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

type Got = Arc<Mutex<Vec<PlatformEvent>>>;

fn platform(addr: &str) -> (LinuxPlatform, Got) {
    let got: Got = Arc::new(Mutex::new(Vec::new()));
    let g = got.clone();
    let send: EventSender = Arc::new(move |e| g.lock().unwrap().push(e));
    (
        LinuxPlatform::with_autostart(send, PathBuf::from("/nonexistent/holm.desktop"), None)
            .with_sound_server(addr),
        got,
    )
}

fn wait_for(got: &Got, what: &str, secs: u64, f: impl Fn(&PlatformEvent) -> bool) -> PlatformEvent {
    let until = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(e) = got.lock().unwrap().iter().rev().find(|e| f(e)) {
            return e.clone();
        }
        assert!(
            Instant::now() < until,
            "no {what}; got {:?}",
            got.lock().unwrap()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn wait(got: &Got, what: &str, f: impl Fn(&PlatformEvent) -> bool) -> PlatformEvent {
    wait_for(got, what, 10, f)
}

fn until(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn holm_connected(p: &Pulse) -> bool {
    pactl(p, &["list", "clients"]).contains("application.name = \"Holm\"")
}

fn op(n: u64) -> OpId {
    OpId(n)
}

fn is_volume(e: &PlatformEvent, cause: VolumeCause, f: impl Fn(Option<f32>) -> bool) -> bool {
    matches!(e, PlatformEvent::Volume { level, cause: c, .. } if *c == cause && f(*level))
}

#[test]
fn lnx_012_volume_own_change_output_switch_and_server_restart() {
    let Some(srv) = pulse("snd-volume") else {
        return;
    };
    let (p, got) = platform(&srv.addr);
    pactl(&srv, &["set-sink-volume", "speakers", "80%"]);
    p.want(Topic::Volume, true).unwrap();
    wait(&got, "first volume", |e| {
        is_volume(e, VolumeCause::Read, |l| {
            l.is_some_and(|l| (l - 0.8).abs() < 0.01)
        })
    });

    // Own changes are silent; level above 0 unmutes.
    got.lock().unwrap().clear();
    p.set_volume(0.5).unwrap();
    until("50 %", || {
        pactl(&srv, &["get-sink-volume", "speakers"]).contains(" 50%")
    });
    // Each own change is read back before the next one (P.4 keeps only the last expected value).
    std::thread::sleep(Duration::from_millis(500));
    p.set_mute(true).unwrap();
    until("muted", || {
        pactl(&srv, &["get-sink-mute", "speakers"]).contains("yes")
    });
    std::thread::sleep(Duration::from_millis(500));
    p.set_volume(0.4).unwrap();
    until("unmuted", || {
        pactl(&srv, &["get-sink-mute", "speakers"]).contains("no")
    });
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        !got.lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, PlatformEvent::Volume { .. })),
        "own changes reported: {:?}",
        got.lock().unwrap()
    );

    // A change from outside is reported.
    pactl(&srv, &["set-sink-volume", "speakers", "30%"]);
    wait(&got, "outside volume", |e| {
        is_volume(e, VolumeCause::Outside, |l| {
            l.is_some_and(|l| (l - 0.3).abs() < 0.01)
        })
    });

    // Output switch: answer, new list and a fresh volume.
    got.lock().unwrap().clear();
    p.choose_output(op(1), "phones".into()).unwrap();
    wait(&got, "chosen", |e| {
        *e == PlatformEvent::OutputChosen(op(1), true)
    });
    wait(&got, "outputs", |e| {
        matches!(e, PlatformEvent::OutputsChanged(l)
            if l.len() == 2 && l.iter().any(|o| o.id == "phones" && o.current && o.kind == OutputKind::Headphones))
    });
    wait(&got, "volume of the new output", |e| {
        is_volume(e, VolumeCause::Read, |l| l.is_some())
    });

    // Server gone: no level, rows missing; back within 35 s after it returns.
    got.lock().unwrap().clear();
    let dir = srv.dir.clone();
    drop(srv);
    wait(&got, "no level", |e| {
        is_volume(e, VolumeCause::Read, |l| l.is_none())
    });
    wait(&got, "no server", |e| {
        *e == PlatformEvent::Capability(Cap::AppVolume, Capability::Missing("no sound server"))
    });
    assert_eq!(
        p.capabilities().get(Cap::ChooseOutput),
        Capability::Missing("no sound server")
    );
    assert_eq!(p.capabilities().get(Cap::Volume), Capability::Available);
    std::thread::sleep(Duration::from_secs(3));
    let _srv = spawn_pulse(&dir).unwrap();
    got.lock().unwrap().clear();
    wait_for(&got, "volume after the restart", 35, |e| {
        is_volume(e, VolumeCause::Read, |l| l.is_some())
    });
    wait(&got, "server back", |e| {
        *e == PlatformEvent::Capability(Cap::AppVolume, Capability::Available)
    });
}

#[test]
fn lnx_013_loudness_stream_only_while_wanted() {
    let Some(srv) = pulse("snd-loud") else {
        return;
    };
    let (p, got) = platform(&srv.addr);
    assert_eq!(pactl(&srv, &["list", "short", "source-outputs"]).trim(), "");
    p.want(Topic::Loudness, true).unwrap();
    wait(
        &got,
        "loudness",
        |e| matches!(e, PlatformEvent::Loudness(l) if *l == 0.0),
    );
    let outs = pactl(&srv, &["list", "source-outputs"]);
    assert!(outs.contains("Loudness for the equalizer"), "{outs}");
    assert_eq!(
        pactl(&srv, &["list", "short", "source-outputs"])
            .lines()
            .count(),
        1
    );
    // Not a recording program (LNX-013: no microphone dot).
    p.want(Topic::Privacy, true).unwrap();
    wait(&got, "empty recording list", |e| {
        *e == PlatformEvent::Recording(Vec::new())
    });
    p.want(Topic::Privacy, false).unwrap();
    p.want(Topic::Loudness, false).unwrap();
    until("stream closed", || {
        pactl(&srv, &["list", "short", "source-outputs"])
            .trim()
            .is_empty()
    });
    until("disconnected", || !holm_connected(&srv));
}

#[test]
fn lnx_015_mixer_two_streams_one_row_and_closed_page() {
    let Some(srv) = pulse("snd-mixer") else {
        return;
    };
    let zero = || Stdio::from(std::fs::File::open("/dev/zero").unwrap());
    let _a = Killed(program(&srv, "player", &["--playback"], zero()));
    let _b = Killed(program(&srv, "player", &["--playback"], zero()));
    until("two streams", || {
        pactl(&srv, &["list", "short", "sink-inputs"])
            .lines()
            .count()
            == 2
    });
    let (p, got) = platform(&srv.addr);
    p.want(Topic::AppVolume, true).unwrap();
    wait(
        &got,
        "one row",
        |e| matches!(e, PlatformEvent::AppVolumes(Some(r)) if r.len() == 1 && r[0].app == "player" && r[0].playing),
    );
    p.set_app_volume("player".into(), 0.5).unwrap();
    until("both at 50 %", || {
        pactl(&srv, &["list", "sink-inputs"])
            .matches(" 50%")
            .count()
            >= 2
    });
    p.set_app_mute("player".into(), true).unwrap();
    wait(
        &got,
        "muted row",
        |e| matches!(e, PlatformEvent::AppVolumes(Some(r)) if r.len() == 1 && r[0].muted),
    );
    p.want(Topic::AppVolume, false).unwrap();
    until("page closed, no connection", || !holm_connected(&srv));
}

#[test]
fn lnx_026_recording_programs_mic_mute_and_handy() {
    let Some(srv) = pulse("snd-rec") else {
        return;
    };
    let (p, got) = platform(&srv.addr);
    p.want(Topic::Privacy, true).unwrap();
    p.want(Topic::Dictation, true).unwrap();
    wait(&got, "empty list", |e| {
        *e == PlatformEvent::Recording(Vec::new())
    });
    wait(&got, "mic not muted", |e| {
        *e == PlatformEvent::MicMuted(Some(false))
    });

    let handy = Killed(program(
        &srv,
        "handy",
        &["--record", "--device=mic"],
        Stdio::null(),
    ));
    let e = wait(
        &got,
        "handy recording",
        |e| matches!(e, PlatformEvent::Recording(l) if l.len() == 1),
    );
    let PlatformEvent::Recording(l) = e else {
        unreachable!()
    };
    assert_eq!((l[0].name.as_str(), l[0].key.as_str()), ("Handy", "handy"));
    wait(&got, "listening", |e| {
        *e == PlatformEvent::HandyListening(true)
    });

    p.mute_mic(op(2), true).unwrap();
    wait(&got, "mute done", |e| {
        *e == PlatformEvent::MicMuteDone {
            op: op(2),
            result: Ok(()),
        }
    });
    wait(&got, "muted", |e| *e == PlatformEvent::MicMuted(Some(true)));
    assert!(pactl(&srv, &["get-source-mute", "mic"]).contains("yes"));

    got.lock().unwrap().clear();
    drop(handy);
    wait(&got, "list empty again", |e| {
        *e == PlatformEvent::Recording(Vec::new())
    });
    wait(&got, "not listening", |e| {
        *e == PlatformEvent::HandyListening(false)
    });
}

#[test]
fn one_shots_connect_do_disconnect() {
    let Some(srv) = pulse("snd-shot") else {
        return;
    };
    let (p, got) = platform(&srv.addr);
    p.set_mute(true).unwrap();
    until("muted", || {
        pactl(&srv, &["get-sink-mute", "speakers"]).contains("yes")
    });
    p.read_outputs().unwrap();
    wait(&got, "outputs", |e| {
        matches!(e, PlatformEvent::OutputsChanged(l)
            if l.len() == 2 && l.iter().any(|o| o.id == "speakers" && o.current && o.kind == OutputKind::Speakers))
    });
    until("disconnected after the last answer", || {
        !holm_connected(&srv)
    });
}

#[test]
fn one_shots_without_server_end_at_once() {
    let dir = sys::temp("snd-none");
    let (p, got) = platform(&format!("unix:{}", dir.join("nothing").display()));
    if !crate::devices::library_loads("libpulse.so.0") {
        assert!(std::env::var_os("CI").is_none(), "libpulse is needed in CI");
        return;
    }
    p.read_outputs().unwrap();
    wait_for(&got, "empty outputs", 7, |e| {
        *e == PlatformEvent::OutputsChanged(Vec::new())
    });
    assert_eq!(
        p.capabilities().get(Cap::AppVolume),
        Capability::Missing("no sound server")
    );
    // A Missing row answers Unsupported at once (T); the volume row stays (the library loads).
    assert_eq!(p.choose_output(op(4), "x".into()), Err(Unsupported));
    assert_eq!(p.mute_mic(op(5), true), Err(Unsupported));
    p.set_volume(0.5).unwrap();
    p.want(Topic::AppVolume, true).unwrap();
    wait_for(&got, "no mixer", 7, |e| {
        *e == PlatformEvent::AppVolumes(None)
    });
}

#[test]
fn lnx_030_call_streams_with_phone_role() {
    let Some(srv) = pulse("snd-call") else {
        return;
    };
    let (p, got) = platform(&srv.addr);
    p.open_call_devices(
        op(3),
        vec![
            CallDevice::Microphone,
            CallDevice::Speakers,
            CallDevice::Camera,
        ],
        holm_base::msg::CallQueues::default(),
    )
    .unwrap();
    for d in [CallDevice::Microphone, CallDevice::Speakers] {
        wait(&got, "opened", |e| {
            *e == PlatformEvent::CallDevice(op(3), d, CallDeviceResult::Opened)
        });
    }
    wait(&got, "camera", |e| {
        *e == PlatformEvent::CallDevice(op(3), CallDevice::Camera, CallDeviceResult::Missing)
    });
    for kind in ["source-outputs", "sink-inputs"] {
        let l = pactl(&srv, &["list", kind]);
        assert!(l.contains("media.role = \"phone\""), "{l}");
        assert!(l.contains("filter.want = \"echo-cancel\""), "{l}");
    }
    p.close_call_devices(vec![CallDevice::Microphone, CallDevice::Speakers])
        .unwrap();
    until("closed", || !holm_connected(&srv));
}
