//! `PlatformEvent`: what a backend sends; the program turns each into the event of the owning area
//! (`platform-windows.md` *Events out*, `platform-linux.md` *Inputs and outputs*). Variants whose payload no document
//! fixes yet are left out (docs/findings-pkg-1-1.md 5).

use std::path::PathBuf;

use holm_base::msg::{OpId, Wall};

use crate::types::*;

#[derive(Clone, Debug, PartialEq)]
pub enum PlatformEvent {
    // System
    Capability(Cap, Capability),
    Suspending,
    Resumed {
        slept: bool,
    },
    ClockChanged,
    SessionEnding,
    Woken,
    // Overlay
    ReducedMotion(bool),
    ScreensChanged(Vec<Screen>),
    WindowCreated(OpId, WindowId, Result<(), &'static str>),
    WindowLost(WindowId),
    WindowState {
        window: WindowId,
        minimized: bool,
        maximized: bool,
    },
    WindowBounds(WindowId, Option<Rect>),
    /// The input shape or region was applied (`true`) or refused, the old one kept (`false`).
    HitAreaSet(WindowId, bool),
    /// The keyboard came (`true`), or did not within 500 ms (`false`).
    KeyboardGranted(WindowId, bool),
    KeyboardGone(WindowId),
    PointerPressed {
        button: Button,
        x: i32,
        y: i32,
        in_holm: bool,
    },
    EscapePressed,
    HotKeyPressed,
    HotKeyResult(OpId, bool),
    HotKeyLost,
    CaptureResult(WindowId, bool),
    FrontWindow {
        fullscreen: bool,
        covers_notch: bool,
        program: String,
        maximized: bool,
        on_notch_display: bool,
    },
    // Keys
    CapsLock(bool),
    MediaKey(MediaKey, bool),
    MediaKeysHeld(u8),
    // Sound
    Volume {
        level: Option<f32>,
        muted: bool,
        cause: VolumeCause,
    },
    OutputsChanged(Vec<Output>),
    OutputChosen(OpId, bool),
    AppVolumes(Option<Vec<AppRow>>),
    Loudness(f32),
    LoudnessLost,
    Recording(Vec<InUse>),
    Camera(Vec<InUse>),
    MicMuted(Option<bool>),
    MicMuteDone {
        op: OpId,
        result: Result<(), i32>,
    },
    CallDevice(OpId, CallDevice, CallDeviceResult),
    CallDeviceSwitched(CallDevice),
    // Music
    Players(Vec<PlayerSnapshot>),
    PlayersFailed,
    Cover(OpId, Option<CoverBytes>),
    MediaCommandDone(OpId, bool),
    PlayerRaised(OpId, bool),
    // Power, Bluetooth, network, place
    Power {
        percent: Option<u8>,
        charging: bool,
        on_mains: bool,
    },
    BluetoothChanged,
    Radio(Option<bool>),
    BluetoothList(OpId, Option<Vec<BtDevice>>),
    RadioDone(OpId, bool),
    ConnectDone(OpId, bool),
    Online(OnlineState),
    Adapters(Vec<Adapter>),
    NetworkChanged,
    PositionFound(OpId, f64, f64),
    PositionFailed(OpId, PositionFailure),
    // Clipboard and drag
    ClipboardChanged {
        seq: u64,
        owner: Option<String>,
    },
    ClipboardFormats(OpId, Option<(Vec<String>, bool)>),
    ClipboardRead(OpId, ClipboardRead),
    ClipboardWritten(OpId, Option<u64>),
    ClipboardCleared(OpId, ClipboardCleared),
    DragEntered {
        paths: Vec<PathBuf>,
        from_holm: bool,
    },
    DragOver {
        point: (i32, i32),
    },
    DragLeft,
    DropOffered {
        paths: Vec<PathBuf>,
        point: (i32, i32),
        from_holm: bool,
    },
    DropDone {
        taken: bool,
        accepted: bool,
    },
    // Capture
    ScreenGrabbed(OpId, Option<(Picture, Rect, f32, bool)>),
    TextRead(OpId, Vec<String>),
    TextFailed(OpId, TextFailure),
    // Notifications
    Notifications(OpId, Result<Vec<SystemToast>, NotificationsFailure>),
    Notification(SystemToast),
    NotificationsChanged,
    NotificationAccess(OpId, bool),
    Badges(Vec<(String, Option<u32>, Wall)>),
    Badge(String, Option<u32>),
    Logo(OpId, Option<Picture>),
    // Drives, files, shell
    DriveArrived(Drive),
    DriveGone(String),
    Ejected(OpId, Result<(), &'static str>),
    FreeSpace(OpId, Option<u64>),
    FileFacts(OpId, Vec<Option<FileFacts>>),
    SystemDisk(OpId, Option<(u64, u64)>),
    FolderListing(Vec<PathBuf>),
    FileAppeared(PathBuf),
    FileRenamed(PathBuf, PathBuf),
    FileDeleted(PathBuf),
    ShotFolderChanged {
        path: PathBuf,
        named_only: bool,
    },
    ShotFile(PathBuf),
    PathExists(OpId, Vec<(PathBuf, PathState)>),
    Opened(OpId),
    OpenFailed(OpId),
    Picked(OpId, Vec<PathBuf>),
    FilePicked {
        op: OpId,
        path: Option<PathBuf>,
    },
    ProgramPicked(OpId, Option<PathBuf>),
    HandyListening(bool),
    HandyFound(Option<PathBuf>),
    HandyOverlayOff,
    AutostartDone(OpId, Result<bool, ()>),
    AutostartState(bool),
    // Diag: area, what, the system's error number.
    Log {
        area: &'static str,
        what: &'static str,
        number: i64,
    },
}
