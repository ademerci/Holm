//! The capability table of *Windows and Linux*, filled from the cheap checks of S.2 and S.3.

use holm_platform::{Cap, Capabilities, Capability};

/// What the start checks found; every field false is a computer without any optional part.
#[derive(Clone, Debug, Default)]
pub struct Probe {
    pub wayland: bool,
    pub compositor: bool,
    pub shape: bool,
    pub xinput2: bool,
    pub xfixes: bool,
    pub xkb: bool,
    pub active_window: bool,
    pub libpulse: bool,
    pub session_bus: bool,
    pub system_bus: bool,
    pub monitoring_refused: bool,
    pub battery: bool,
    pub bluetooth_adapter: bool,
    pub handy: bool,
    pub user_mount_folder: bool,
    pub gio_or_udisksctl: bool,
    pub camera: Option<bool>, // none: no `/dev/video*`; false: there but not readable
    pub wayland_shot_tool: bool,
    pub tesseract: bool,
    pub file_chooser_portal: bool,
    pub libsqlite: bool,
}

/// Whether a Wayland session: `WAYLAND_DISPLAY` set or `XDG_SESSION_TYPE` = `wayland` (C.2).
pub fn is_wayland(wayland_display: Option<&str>, session_type: Option<&str>) -> bool {
    wayland_display.is_some_and(|v| !v.is_empty()) || session_type == Some("wayland")
}

pub fn capabilities(p: &Probe) -> Capabilities {
    use Cap::*;
    use Capability::{Available as A, Limited as L, Missing as M};
    let pick = |ok: bool, no: Capability| if ok { A } else { no };
    let x11_only = L("X11 windows only");
    let pulse = pick(p.libpulse, M("libpulse was not found"));
    let session = pick(p.session_bus, M("no session bus"));
    let mut c = Capabilities::all(A);
    let set =
        |c: &mut Capabilities, caps: &[Cap], v: Capability| caps.iter().for_each(|&k| c.set(k, v));
    set(
        &mut c,
        &[Transparency],
        pick(p.compositor, L("no compositor")),
    );
    set(&mut c, &[ClickThrough], pick(p.shape, L("no SHAPE")));
    set(&mut c, &[ClickWatch], pick(p.xinput2, L("no XInput 2")));
    set(&mut c, &[Clipboard], pick(p.xfixes, M("no XFIXES")));
    set(&mut c, &[CapsLock], pick(p.xkb, M("no XKEYBOARD")));
    let keys = if p.wayland {
        L("only while an X11 window has the keyboard")
    } else {
        A
    };
    set(&mut c, &[HotKey, MediaKeys], keys);
    let front = if !p.active_window {
        M("no active window")
    } else if p.wayland {
        x11_only
    } else {
        A
    };
    set(&mut c, &[FrontWindow], front);
    set(
        &mut c,
        &[
            Volume,
            AppVolume,
            Loudness,
            Outputs,
            ChooseOutput,
            MicMute,
            Calls,
            CallSound,
        ],
        pulse,
    );
    set(
        &mut c,
        &[
            Music,
            Notifications,
            BadgeCounts,
            ShowInFolder,
            NotificationTexts,
        ],
        session,
    );
    if p.session_bus && p.monitoring_refused {
        c.set(
            NotificationTexts,
            L("Session D-Bus monitoring is unavailable – app badge counts only"),
        );
    }
    set(&mut c, &[Battery], pick(p.battery, M("no battery")));
    set(&mut c, &[Sleep], pick(p.system_bus, M("no logind")));
    set(
        &mut c,
        &[BluetoothBatteries, BluetoothRadio],
        pick(p.system_bus && p.bluetooth_adapter, M("no radio")),
    );
    set(
        &mut c,
        &[Cap::Location],
        pick(p.system_bus, M("no location service")),
    );
    set(&mut c, &[Dictation], pick(p.handy, M("not installed")));
    set(
        &mut c,
        &[Sticks],
        pick(p.user_mount_folder, M("no user mount folder")),
    );
    set(
        &mut c,
        &[DiskEject],
        pick(p.gio_or_udisksctl, M("no eject tool")),
    );
    let cam = match p.camera {
        Some(true) => A,
        Some(false) => M("camera access is blocked"),
        None => M("no camera"),
    };
    set(&mut c, &[CameraMonitor, Camera], cam);
    let shot = !p.wayland || p.wayland_shot_tool || p.session_bus;
    set(&mut c, &[ScreenPicture], pick(shot, x11_only));
    set(
        &mut c,
        &[TextRecognition],
        pick(p.tesseract, M("no tesseract")),
    );
    set(&mut c, &[ScreenShare], pick(!p.wayland, x11_only));
    set(
        &mut c,
        &[CaptureExclusion],
        M("the capturer paints the windows black"),
    );
    set(
        &mut c,
        &[FileChooser],
        pick(p.file_chooser_portal, M("no file chooser portal")),
    );
    set(&mut c, &[Raise], M("not on Linux"));
    set(&mut c, &[ForeignDb], pick(p.libsqlite, M("no SQLite")));
    set(&mut c, &[Secrets], M("secret.key is used"));
    set(&mut c, &[ProgramThatCopied], M("Windows only"));
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use Cap::*;
    use Capability::*;

    #[test]
    fn none_of_the_optional_parts() {
        let c = capabilities(&Probe::default());
        assert_eq!(c.get(Volume), Missing("libpulse was not found"));
        assert_eq!(c.get(AppVolume), Missing("libpulse was not found"));
        assert_eq!(c.get(Music), Missing("no session bus"));
        assert_eq!(c.get(Raise), Missing("not on Linux"));
        for always in [
            Overlay, Screens, Shell, Instance, Open, Sounds, Autostart, Online,
        ] {
            assert_eq!(c.get(always), Available, "{always:?}");
        }
        assert_eq!(c.get(ClickWatch), Limited("no XInput 2"));
    }

    #[test]
    fn switches_offered() {
        let c = capabilities(&Probe {
            system_bus: true,
            ..Default::default()
        });
        assert!(c.iter().any(|(k, v)| k == MediaKeys && v == Available));
        assert_eq!(c.get(Cap::Location), Available);
        let w = capabilities(&Probe {
            wayland: true,
            ..Default::default()
        });
        assert_eq!(
            w.get(MediaKeys),
            Limited("only while an X11 window has the keyboard")
        );
        assert_eq!(w.get(ScreenShare), Limited("X11 windows only"));
        assert_eq!(w.get(ScreenPicture), Limited("X11 windows only"));
    }

    #[test]
    fn monitoring_refused_is_limited() {
        let c = capabilities(&Probe {
            session_bus: true,
            monitoring_refused: true,
            ..Default::default()
        });
        assert!(matches!(c.get(NotificationTexts), Limited(_)));
        assert_eq!(c.get(BadgeCounts), Available);
        assert!(
            is_wayland(Some("wayland-0"), None)
                && is_wayland(None, Some("wayland"))
                && !is_wayland(Some(""), Some("x11"))
        );
    }
}
