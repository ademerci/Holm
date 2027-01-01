//! Capabilities, topics and the plain values the traits and events carry.

use std::path::PathBuf;

use holm_base::msg::{Mono, OpId, Wall, WorkerId};

/// What a call on a missing capability answers (`platform-windows.md` A.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unsupported;

/// The answer of every effect method: the thread that took it, none for work done at once (`events-and-effects.md` E).
pub type Done = Result<Option<WorkerId>, Unsupported>;

/// One capability value (architecture 6.2); never a plain yes or no.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    Available,
    Missing(&'static str),
    Limited(&'static str),
}

macro_rules! caps {
    ($($n:ident),* $(,)?) => {
        /// Every capability name of both systems (`platform-windows.md` *State*, `platform-linux.md` *Windows and Linux*).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Cap { $($n),* }
        impl Cap {
            pub const ALL: &'static [Cap] = &[$(Cap::$n),*];
            pub fn name(self) -> &'static str {
                match self { $(Cap::$n => stringify!($n)),* }
            }
        }
    };
}

caps!(
    Overlay,
    Screens,
    HotKey,
    Clipboard,
    Shell,
    Autostart,
    Instance,
    Secrets,
    Sounds,
    Raise,
    FileChooser,
    Volume,
    Transparency,
    ClickThrough,
    CapsLock,
    FrontWindow,
    Loudness,
    Music,
    Online,
    Sleep,
    Sticks,
    ScreenPicture,
    Open,
    ShowInFolder,
    ProgramThatCopied,
    MediaKeys,
    AppVolume,
    Location,
    Calls,
    Outputs,
    ChooseOutput,
    Battery,
    BluetoothBatteries,
    BluetoothRadio,
    CaptureExclusion,
    TextRecognition,
    NotificationTexts,
    BadgeCounts,
    CameraMonitor,
    Dictation,
    ForeignDb,
    Notifications,
    DiskEject,
    MicMute,
    ScreenShare,
    CallSound,
    Camera,
    ClickWatch,
);

/// The answer of `capabilities()`: every name at once. A name not checked yet counts as `Available`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capabilities(Vec<Capability>);

impl Capabilities {
    pub fn all(value: Capability) -> Self {
        Capabilities(vec![value; Cap::ALL.len()])
    }
    pub fn get(&self, cap: Cap) -> Capability {
        self.0[cap as usize]
    }
    pub fn set(&mut self, cap: Cap, value: Capability) {
        self.0[cap as usize] = value;
    }
    pub fn iter(&self) -> impl Iterator<Item = (Cap, Capability)> + '_ {
        Cap::ALL.iter().map(|&c| (c, self.get(c)))
    }
}

impl Default for Capabilities {
    fn default() -> Self {
        Capabilities::all(Capability::Available)
    }
}

/// The wanted topics (architecture 6.1 `WantedEvents`), sent as `Want(topic, bool)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Topic {
    #[default]
    Front,
    CapsLock,
    MediaKeys,
    Volume,
    AppVolume,
    Loudness,
    Media,
    Power,
    Bluetooth,
    Clipboard,
    Connectivity,
    Drives,
    Privacy,
    Notifications,
    Dictation,
    Screenshots,
}

impl Topic {
    pub const ALL: [Topic; 16] = [
        Topic::Front,
        Topic::CapsLock,
        Topic::MediaKeys,
        Topic::Volume,
        Topic::AppVolume,
        Topic::Loudness,
        Topic::Media,
        Topic::Power,
        Topic::Bluetooth,
        Topic::Clipboard,
        Topic::Connectivity,
        Topic::Drives,
        Topic::Privacy,
        Topic::Notifications,
        Topic::Dictation,
        Topic::Screenshots,
    ];

    /// The capability a `Want(topic, true)` needs; none where the thing can appear during the run (A.4).
    /// shortcut: this mapping is a proposal (docs/findings-pkg-1-1.md 3), replace when the docs fix it.
    pub fn cap(self) -> Option<Cap> {
        Some(match self {
            Topic::Front => Cap::Screens,
            Topic::CapsLock => Cap::CapsLock,
            Topic::MediaKeys => Cap::MediaKeys,
            Topic::Volume => Cap::Volume,
            Topic::AppVolume => Cap::AppVolume,
            Topic::Loudness => Cap::Loudness,
            Topic::Media => Cap::Music,
            Topic::Clipboard => Cap::Clipboard,
            Topic::Connectivity => Cap::Online,
            Topic::Drives => Cap::Sticks,
            Topic::Privacy => Cap::CameraMonitor,
            Topic::Notifications => Cap::Notifications,
            Topic::Screenshots => Cap::ScreenPicture,
            Topic::Power | Topic::Bluetooth | Topic::Dictation => return None,
        })
    }
}

/// The set of wanted topics handed to `start`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct WantedEvents(u32);

impl WantedEvents {
    pub fn with(mut self, t: Topic, on: bool) -> Self {
        if on {
            self.0 |= 1 << t as u32;
        } else {
            self.0 &= !(1 << t as u32);
        }
        self
    }
    pub fn has(self, t: Topic) -> bool {
        self.0 & (1 << t as u32) != 0
    }
}

/// The threads a backend may start (`events-and-effects.md` E.1), handed in by the program.
pub trait Threads: Send + Sync {
    fn spawn(&self, worker: WorkerId, stack: usize, body: Box<dyn FnOnce() + Send>);
    fn took(&self, op: OpId);
}

/// Where a backend sends its events. shortcut: a plain function value (findings 4), until a doc names the channel.
pub type EventSender = std::sync::Arc<dyn Fn(crate::PlatformEvent) + Send + Sync>;

// --- Windows, screens and keys (overlay-window.md; crates.md says these move to holm-base, findings 2) ---

/// The Holm windows by name (`overlay-window.md` *State*).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum WindowId {
    #[default]
    Notch,
    Hub,
    Badge,
    ShortcutDialog,
    Picker,
    Scan,
    Menu(u8),
    Panel,
    Tooltip,
}

/// `overlay-window.md` *Window kinds by name*.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WindowKind {
    #[default]
    Overlay,
    Badge,
    Normal,
    Viewer,
    Call,
    Picker,
    Menu,
    Tooltip,
}

/// A rectangle in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// A screen by the text the backend gives: device name on Windows, output name on Linux.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct ScreenId(pub String);

/// `overlay-window.md` *State*: one screen; place and size in device pixels.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Screen {
    pub id: ScreenId,
    pub name: Option<String>,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub work: Rect,
    pub scaling: f64,
    pub refresh_mhz: Option<u32>,
    pub primary: bool,
}

/// The button of a `PointerPressed`: left or right, never the middle one or the wheel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
}

/// `crates.md`: the shortcut; `key` is one of A to Z, 0 to 9, F1 to F12, Space.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct HotKeyCombo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Backdrop {
    Acrylic,
    Blur,
    #[default]
    None,
}

// --- Media (media.md) ---

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaKey {
    VolumeUp,
    VolumeDown,
    Mute,
    Next,
    Previous,
    Stop,
    PlayPause,
}

/// A set of media keys (`KeySet`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct KeySet(pub u8);

impl KeySet {
    pub fn with(self, k: MediaKey) -> Self {
        KeySet(self.0 | 1 << k as u8)
    }
    pub fn has(self, k: MediaKey) -> bool {
        self.0 & 1 << k as u8 != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

/// Milliseconds of a track.
pub type Ms = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MediaCommand {
    #[default]
    Play,
    Pause,
    Next,
    Previous,
    Shuffle(bool),
    Repeat(Repeat),
    Seek(Ms),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlayStatus {
    Playing,
    Paused,
    #[default]
    Stopped,
}

/// One player as read (`media.md`). `cover` (a `CoverRef`) is left out: findings 5.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PlayerSnapshot {
    pub id: String,
    pub app_name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub length: Option<Ms>,
    pub position: Ms,
    pub at: Mono,
    pub speed: f64,
    pub status: PlayStatus,
    pub play_pause: bool,
    pub previous: bool,
    pub next: bool,
    pub shuffle: Option<bool>,
    pub repeat: Option<Repeat>,
    pub can_seek: bool,
    pub can_raise: bool,
    pub is_current: bool,
}

/// The encoded cover picture as the system gave it, at most 8 MiB.
pub type CoverBytes = Vec<u8>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OutputKind {
    #[default]
    Speakers,
    Headphones,
    Headset,
    Display,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub kind: OutputKind,
    pub current: bool,
}

/// Top-down BGRA, 8 bits a channel (`platform-windows.md` *Pictures*).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct AppRow {
    pub app: String,
    pub name: String,
    pub level: f32,
    pub muted: bool,
    pub playing: bool,
    pub icon: Option<Picture>,
}

/// `kind` is the symbol word of MED-019 or `other`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct BtDevice {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub paired: bool,
    pub connected: Option<bool>,
    pub can_connect: bool,
    pub battery: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum CallDevice {
    #[default]
    Microphone,
    Speakers,
    Camera,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallDeviceResult {
    Opened,
    Blocked,
    Missing,
    InUse,
    Failed,
}

// --- Tools, shell, files (tools.md, notifications.md) ---

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ClipboardAsk {
    #[default]
    TextOrPicture,
    Picture,
    PasteText,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardContent {
    Text(String),
    PictureFile(PathBuf),
}

impl Default for ClipboardContent {
    fn default() -> Self {
        ClipboardContent::Text(String::new())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ClipboardMark {
    Private,
    #[default]
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardRead {
    Text(String),
    Picture(Picture),
    Nothing,
    Busy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardCleared {
    Cleared,
    Moved,
    Busy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WatchedFolder {
    #[default]
    Downloads,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum KnownFolder {
    #[default]
    Downloads,
    Screenshots,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    Bluetooth,
    Sound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Sound {
    #[default]
    Alarm,
    Chime,
}

/// `ai-usage.md`: a site or a program to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiTarget {
    Site(String),
    Program(PathBuf),
}

impl Default for AiTarget {
    fn default() -> Self {
        AiTarget::Site(String::new())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathState {
    Present { folder: bool },
    Missing,
    Unreachable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFacts {
    pub size: u64,
    pub modified: Wall,
    pub head: Option<Vec<u8>>,
    pub link: bool,
    pub folder: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    pub id: String,
    pub label: String,
    pub free: u64,
    pub total: u64,
    pub at_start: bool,
}

/// `notifications.md`: an adapter that is up. `addresses` as text: findings 5.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Adapter {
    pub name: String,
    pub description: String,
    pub windows_vpn: bool,
    pub tunnel: bool,
    pub addresses: Vec<String>,
    pub default_route: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnlineState {
    Online,
    Offline,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemToast {
    pub id: u32,
    pub app_id: String,
    pub app_name: String,
    pub lines: Vec<String>,
    /// Creation time in .NET UTC ticks.
    pub ticks: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InUse {
    pub name: String,
    pub key: String,
    pub since: Wall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionFailure {
    Refused,
    TimedOut,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFailure {
    NoLanguage,
    Unreadable,
    /// The text reader can no longer be started (LNX-028).
    NotInstalled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationsFailure {
    AccessRefused,
    NoListener,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeCause {
    Read,
    Outside,
}

/// Answer of `seal` and `open` (`Secrets`). Linux always answers `NoSystemSeal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealError {
    NoSystemSeal,
    NotMine,
}
