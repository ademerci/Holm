//! Area `notify` (`docs/design/notifications.md`): messages, counts, downloads, privacy dots, status notices and the
//! "Wi-Fi" page. Logic only; see `docs/findings-pkg-2-11.md` for the messages the neighbours do not carry yet.

mod dl;
mod msgs;
mod net;
mod status;
mod view;

use crate::common::{Answer, Ctx, Input, OpId, SystemEvent};
use crate::scheduler::Due;
use holm_base::msg::{Mono, Wall};
pub use holm_tools::messengers::MessengerKey;
pub use holm_tools::vpn::Adapter;
use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
pub use view::*;

/// The settings members of this area (`storage.md` owns them; they come as an event until it is built).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Settings {
    /// `TeamsMessages`, shown as *Messages*.
    pub messages: bool,
    pub muted: Vec<MessengerKey>,
    pub all_notifications: bool,
    pub teams_popups: bool,
    pub spotify_popups: bool,
    pub closed_notch_messages: bool,
    pub downloads: bool,
    pub privacy: bool,
    pub calls: bool,
    pub pause_for_calls: bool,
    pub caps_lock: bool,
    pub connectivity: bool,
    pub vpn: bool,
    pub usb_drives: bool,
    pub disk_warning: bool,
    /// `ReadToasts`; taken from the first `Settings` only (never synced).
    pub read_marks: Vec<ReadMark>,
    /// `DiskWarned`; taken from the first `Settings` only.
    pub disk_warned: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    User,
    Synced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadMark {
    pub id: u32,
    pub app: MessengerKey,
    pub utc_ticks: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SystemToast {
    pub id: u32,
    pub app_id: String,
    pub app_name: String,
    pub lines: Vec<String>,
    /// .NET UTC ticks (100 ns).
    pub ticks: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    AccessRefused,
    NoListener,
    Failed,
}

/// The capability `NotificationTexts` (Windows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAccess {
    Available,
    /// `Limited("no access")`.
    NoAccess,
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Topic {
    Notifications,
    Privacy,
    CapsLock,
    Connectivity,
    Drives,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sensor {
    Camera,
    Microphone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorder {
    pub name: String,
    pub key: String,
    pub since: Option<Wall>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// `E:\` on Windows, the mount folder on Linux.
    pub id: String,
    pub label: String,
    pub free: Option<u64>,
    pub total: Option<u64>,
    pub at_start: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFacts {
    pub size: u64,
    pub modified: Wall,
    pub head: Option<Vec<u8>>,
    pub link: bool,
    pub folder: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Online,
    Offline,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetName {
    Known(String),
    Hidden,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LinkInfo {
    pub wifi: bool,
    pub name: Option<NetName>,
    pub bars: Option<u8>,
    pub link_bps: Option<u64>,
    /// Address and whether it is a temporary one.
    pub addresses: Vec<(IpAddr, bool)>,
    pub gateways: Vec<String>,
    pub dns: Vec<String>,
    pub dhcp: Option<bool>,
    pub dns_suffix: Option<String>,
    pub mac: Option<[u8; 6]>,
    pub adapter: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedPhase {
    Ping,
    Download,
    Upload,
}

/// Ping in ms, speeds in bits per second.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SpeedValues {
    pub ping: Option<f64>,
    pub down: Option<f64>,
    pub up: Option<f64>,
    pub ip: Option<String>,
    pub colo: Option<String>,
}
impl Eq for SpeedValues {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The core's `System` value and the decimal sign of the system's language (findings 3).
    Os {
        linux: bool,
        decimal: char,
    },
    Settings(Settings, Origin),
    /// `Loaded(Holm3)`: the stored `Answers["all-notifications"].Yes`, if any.
    Holm3Loaded(Option<bool>),
    Holm3Failed,
    Notifications(OpId, Result<Vec<SystemToast>, ReadError>),
    NotificationsChanged,
    Notification(SystemToast),
    NotifyAccess(bool),
    TextAccess(TextAccess),
    NotificationAccess(OpId, bool),
    Badges(Vec<(String, Option<u32>, Wall)>),
    Badge(String, u32),
    BadgeCounts(bool),
    Logo(OpId, Option<Vec<u8>>),
    FrontWindow {
        program: String,
        on_notch_display: bool,
    },
    NotchOpened,
    Update {
        available: bool,
        installing: bool,
    },
    OpenRow(MessengerKey),
    DismissRow(MessengerKey),
    ClearAll,
    ToggleMessages,
    ToggleMuted(MessengerKey),
    OpenAccessSettings,
    Opened(OpId),
    OpenFailed(OpId),
    FolderListing(Vec<String>),
    FileAppeared(String),
    FileRenamed(String, String),
    FileDeleted(String),
    FileFacts(OpId, Vec<Option<FileFacts>>),
    CardShown(CardKind, u64),
    CardAnswered(CardKind, u64, u8),
    Recording(Vec<Recorder>),
    Camera(Vec<Recorder>),
    MicMuted(Option<bool>),
    MicMuteCap(bool),
    MicMuteDone(OpId, bool),
    CallApp(Option<String>),
    MicIsHandy(bool),
    ToggleMic,
    CapsLock(bool),
    Online(Verdict),
    Adapters(Vec<Adapter>),
    DriveArrived(Drive),
    DriveGone(String),
    Ejected(OpId, Result<(), String>),
    EjectCap(bool),
    OpenDrive(String),
    EjectDrive(String),
    SystemDisk(OpId, Option<(u64, u64)>),
    PageShown,
    PageLeft,
    Link(OpId, Option<LinkInfo>),
    CopyNetValue(NetRow),
    ClipboardWritten(OpId, bool),
    SpeedStart,
    SpeedStop,
    SpeedProgress(OpId, SpeedPhase, SpeedValues),
    SpeedDone(OpId, Option<SpeedValues>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Want(Topic, bool),
    RefreshNotifications(OpId),
    AskNotificationAccess(OpId),
    AppLogo(OpId, String),
    WatchFolder(bool),
    ReadFileFacts(OpId, Vec<String>),
    Open(OpId, String),
    Activate(OpId, String),
    ShowInFolder(OpId, String),
    OpenStorage(OpId),
    MuteMic(OpId, bool),
    Eject(OpId, String),
    ReadSystemDisk(OpId),
    ReadLink(OpId),
    WriteClipboard(OpId, String),
    SpeedTest(OpId),
    Popout(Popout),
    Card(Card),
    CardDone(CardKind, u64),
    CloseNotch,
    /// `Setting::Set(ReadToasts, ..)`.
    SaveReadMarks(Vec<ReadMark>),
    SaveDiskWarned(bool),
    /// Menu switches: `Setting::Set(TeamsMessages | MutedApps, ..)`.
    SetMessages(bool),
    SetMuted(Vec<MessengerKey>),
    /// `Disk::Save(Holm3, Answers["all-notifications"].Yes)`.
    SaveAnswer(bool),
    NeedsClick(bool),
    MicUse(Vec<Recorder>),
    MessagesMenu(MessagesMenu),
    Sources(Box<Sources>),
    View(Box<NotifyView>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    BadgeWait(MessengerKey),
    DownloadTick,
    DownloadFinish(u64),
    SensorLine,
    SensorAge,
    OutageGrace,
    WakeQuiet,
    VpnSettle,
    DiskCheck,
    Copied,
}

impl Event {
    pub fn answer(&self) -> Option<Answer> {
        use Event::*;
        let (op, last) = match self {
            Notifications(op, _)
            | NotificationAccess(op, _)
            | Logo(op, _)
            | Opened(op)
            | OpenFailed(op)
            | FileFacts(op, _)
            | MicMuteDone(op, _)
            | Ejected(op, _)
            | SystemDisk(op, _)
            | Link(op, _)
            | ClipboardWritten(op, _)
            | SpeedDone(op, _) => (*op, true),
            SpeedProgress(op, ..) => (*op, false),
            _ => return None,
        };
        Some(Answer { op, last })
    }
    pub fn discard(&self) -> Option<Effect> {
        None
    }
}

impl Effect {
    pub fn starts(&self) -> Option<OpId> {
        use Effect::*;
        match self {
            RefreshNotifications(op)
            | AskNotificationAccess(op)
            | AppLogo(op, _)
            | ReadFileFacts(op, _)
            | Open(op, _)
            | Activate(op, _)
            | ShowInFolder(op, _)
            | OpenStorage(op)
            | MuteMic(op, _)
            | Eject(op, _)
            | ReadSystemDisk(op)
            | ReadLink(op)
            | WriteClipboard(op, _)
            | SpeedTest(op) => Some(*op),
            _ => None,
        }
    }
}

pub(crate) type C<'a, 'b> = Ctx<'a, Effect, TimerKey>;

pub(crate) fn after(c: &C, ms: u64) -> Due {
    Due::mono(Mono(c.now.mono.0 + ms), 0)
}

/// .NET UTC ticks of a wall time (the unit of `ReadToasts`).
pub fn ticks(w: Wall) -> i64 {
    (w.0 + 62_135_596_800_000) * 10_000
}

#[derive(Debug, Default)]
pub struct State {
    pub(crate) loaded: bool,
    pub(crate) linux: bool,
    pub(crate) decimal: Option<char>,
    pub(crate) s: Settings,
    pub(crate) wanted: BTreeSet<Topic>,
    pub(crate) next_card: u64,
    pub(crate) m: msgs::Msgs,
    pub(crate) d: dl::Downloads,
    pub(crate) st: status::Status,
    pub(crate) net: net::Net,
    pub(crate) last_view: Option<NotifyView>,
    pub(crate) last_sources: Option<Sources>,
    pub(crate) last_menu: Option<MessagesMenu>,
}

impl State {
    pub(crate) fn dec(&self) -> char {
        self.decimal.unwrap_or('.')
    }

    pub(crate) fn card_id(&mut self) -> u64 {
        self.next_card += 1;
        self.next_card
    }

    pub fn handle(&mut self, c: &mut C, input: Input<'_, Event, TimerKey>) {
        match input {
            Input::Own(e) => self.event(c, e),
            Input::Timer(k) => self.timer(c, k),
            Input::System(s) => self.system(c, s),
            Input::Fact(_) => {}
        }
        self.publish(c);
    }

    fn system(&mut self, c: &mut C, s: &SystemEvent) {
        match s {
            SystemEvent::Suspending => self.suspending(c),
            SystemEvent::Resumed { slept: true } => {
                self.slept(c);
                if self.s.disk_warning {
                    c.arm(TimerKey::DiskCheck, after(c, 10_000));
                }
            }
            SystemEvent::WorkerDied { ops, .. } => {
                for op in ops {
                    self.op_died(c, *op);
                }
            }
            SystemEvent::Ending { .. } => self.speed_end(c),
            _ => {}
        }
    }

    fn timer(&mut self, c: &mut C, k: TimerKey) {
        match k {
            TimerKey::BadgeWait(key) => self.badge_wait(c, key),
            TimerKey::DownloadTick => self.download_tick(c),
            TimerKey::DownloadFinish(seq) => self.download_finish(c, seq),
            TimerKey::SensorLine => self.sensor_line(c),
            TimerKey::SensorAge => self.sensor_age(c),
            TimerKey::OutageGrace => self.outage_grace(c),
            TimerKey::WakeQuiet => self.wake_quiet(c),
            TimerKey::VpnSettle => self.vpn_settle(c),
            TimerKey::DiskCheck => self.disk_check(c),
            TimerKey::Copied => self.net.copied = None,
        }
    }

    fn event(&mut self, c: &mut C, e: Event) {
        use Event::*;
        match e {
            Os { linux, decimal } => {
                self.linux = linux;
                self.decimal = Some(decimal);
            }
            Settings(s, origin) => self.settings(c, s, origin),
            Holm3Loaded(yes) => self.holm3(c, Some(yes)),
            Holm3Failed => self.holm3(c, None),
            Notifications(op, r) => self.read_answer(c, op, r),
            NotificationsChanged => self.refresh(c),
            Notification(t) => self.linux_toast(c, t),
            NotifyAccess(ok) => self.notify_access(c, ok),
            TextAccess(a) => self.text_access(c, a),
            NotificationAccess(op, granted) => self.access_answer(c, op, granted),
            Badges(set) => self.badges(c, set),
            Badge(app, n) => self.linux_badge(c, app, n),
            BadgeCounts(ok) => self.badge_counts(c, ok),
            Logo(op, pic) => self.logo(c, op, pic),
            FrontWindow {
                program,
                on_notch_display,
            } => self.front(c, program, on_notch_display),
            NotchOpened => self.notch_opened(c),
            Update {
                available,
                installing,
            } => self.m.update = available.then_some(installing),
            OpenRow(k) => self.open_row(c, k),
            DismissRow(k) => self.mark_read(c, k),
            ClearAll => {
                for k in MessengerKey::ALL {
                    self.mark_read(c, k);
                }
            }
            ToggleMessages => {
                let mut s = self.s.clone();
                s.messages = !s.messages;
                c.emit(Effect::SetMessages(s.messages));
                self.settings(c, s, Origin::User);
            }
            ToggleMuted(k) => {
                let mut s = self.s.clone();
                match s.muted.iter().position(|m| *m == k) {
                    Some(i) => {
                        s.muted.remove(i);
                    }
                    None => s.muted.push(k),
                }
                c.emit(Effect::SetMuted(s.muted.clone()));
                self.settings(c, s, Origin::User);
            }
            OpenAccessSettings => {
                let op = c.next_op();
                c.emit(Effect::Open(op, msgs::ACCESS_PAGE.into()));
            }
            Opened(op) => {
                self.m.open_tries.remove(&op);
            }
            OpenFailed(op) => self.open_failed(c, op),
            FolderListing(l) => self.listing(c, l),
            FileAppeared(p) => self.appeared(c, p),
            FileRenamed(a, b) => self.renamed(c, a, b),
            FileDeleted(p) => self.deleted(c, p),
            FileFacts(op, f) => self.file_facts(c, op, f),
            CardShown(kind, _) => {
                if kind == CardKind::DiskWarning && !self.s.disk_warned {
                    self.s.disk_warned = true;
                    c.emit(Effect::SaveDiskWarned(true));
                }
            }
            CardAnswered(kind, id, button) => self.card_answered(c, kind, id, button),
            Recording(l) => self.recorders(c, Sensor::Microphone, l),
            Camera(l) => self.recorders(c, Sensor::Camera, l),
            MicMuted(m) => self.st.mic_muted = m,
            MicMuteCap(ok) => self.st.mute_cap = ok,
            MicMuteDone(..) => {}
            CallApp(p) => self.st.call_app = p,
            MicIsHandy(b) => self.st.handy = b,
            ToggleMic => {
                if let (Some(m), true) = (self.st.mic_muted, self.st.mute_cap) {
                    let op = c.next_op();
                    c.emit(Effect::MuteMic(op, !m));
                }
            }
            CapsLock(on) => self.caps(c, on),
            Online(v) => self.online(c, v),
            Adapters(l) => self.adapters(c, l),
            DriveArrived(d) => self.drive_arrived(c, d),
            DriveGone(id) => self.drive_gone(c, id),
            Ejected(op, r) => self.ejected(c, op, r),
            EjectCap(ok) => self.st.eject_cap = ok,
            OpenDrive(id) => {
                self.open_drive(c, &id);
                c.emit(Effect::CloseNotch);
            }
            EjectDrive(id) => self.eject(c, id),
            SystemDisk(op, v) => self.system_disk(c, op, v),
            PageShown => self.page_shown(c),
            PageLeft => self.page_left(c),
            Link(op, l) => self.link(op, l),
            CopyNetValue(row) => self.copy(c, row),
            ClipboardWritten(op, ok) => self.clipboard(c, op, ok),
            SpeedStart => self.speed_start(c),
            SpeedStop => self.speed_stop(c, true),
            SpeedProgress(op, phase, v) => self.speed_progress(op, phase, v),
            SpeedDone(op, r) => self.speed_done(op, r),
        }
    }

    fn op_died(&mut self, c: &mut C, op: OpId) {
        if self.m.reading == Some(op) {
            self.m.reading = None;
        }
        if self.m.logo_wait.as_ref().is_some_and(|(o, _)| *o == op) {
            self.logo(c, op, None);
        }
        if self.m.open_tries.contains_key(&op) {
            self.open_failed(c, op);
        }
        if self.st.ejects_by_op.contains_key(&op) {
            self.ejected(c, op, Err("It didn't let go".into()));
        }
        if self.d.tick_op.as_ref().is_some_and(|(o, _)| *o == op)
            || self.d.finish_ops.contains_key(&op)
        {
            let n = self.d.tick_op.as_ref().map_or(1, |(_, p)| p.len());
            self.file_facts(c, op, vec![None; n]);
        }
        if self.net.speed_op == Some(op) {
            self.speed_done(op, None);
        }
    }

    /// The settings arrive (the first one counts as the start, findings 2).
    fn settings(&mut self, c: &mut C, mut new: Settings, origin: Origin) {
        let first = !self.loaded;
        let old = std::mem::take(&mut self.s);
        if !first {
            new.read_marks = old.read_marks.clone();
            new.disk_warned = old.disk_warned;
        }
        self.s = new;
        self.loaded = true;
        let old = if first { Settings::default() } else { old };
        self.messages_settings(c, &old, origin, first);
        self.download_settings(c, &old);
        self.status_settings(c, &old, first);
        self.wants(c);
    }

    pub(crate) fn wants(&mut self, c: &mut C) {
        let s = &self.s;
        let want = [
            (Topic::Notifications, s.messages || s.all_notifications),
            (Topic::Privacy, s.privacy || s.calls || s.pause_for_calls),
            (Topic::CapsLock, s.caps_lock),
            (
                Topic::Connectivity,
                s.connectivity || s.vpn || self.net.page_open,
            ),
            (Topic::Drives, s.usb_drives),
        ];
        for (t, on) in want {
            if on != self.wanted.contains(&t) {
                if on {
                    self.wanted.insert(t);
                } else {
                    self.wanted.remove(&t);
                }
                c.emit(Effect::Want(t, on));
                self.topic_changed(c, t, on);
            }
        }
    }

    fn topic_changed(&mut self, c: &mut C, t: Topic, on: bool) {
        match t {
            Topic::Notifications if on => {
                self.m.watch_since = ticks(c.now.wall);
                self.refresh(c);
            }
            Topic::Privacy if on => {
                self.st.first_report = BTreeSet::from([Sensor::Camera, Sensor::Microphone]);
            }
            _ => {}
        }
    }

    /// Effects whose content is a function of the state: sent when it changed.
    fn publish(&mut self, c: &mut C) {
        if !self.loaded {
            return;
        }
        let v = self.view(c);
        if self.last_view.as_ref() != Some(&v) {
            self.last_view = Some(v.clone());
            c.emit(Effect::View(Box::new(v)));
        }
        let s = self.sources();
        if self.last_sources.as_ref() != Some(&s) {
            self.last_sources = Some(s.clone());
            c.emit(Effect::Sources(Box::new(s)));
        }
        let m = self.menu();
        if self.last_menu.as_ref() != Some(&m) {
            self.last_menu = Some(m.clone());
            c.emit(Effect::MessagesMenu(m));
        }
    }
}

pub(crate) type Map<K, V> = BTreeMap<K, V>;
