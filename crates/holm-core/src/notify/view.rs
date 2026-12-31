//! What this area shows: pop-out and card requests and the view model (`notifications.md` *Views*).

use super::{C, MessengerKey, Sensor, State};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour {
    Ink,
    Dim,
    Accent,
    Orange,
    Green,
    Red,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Logo {
    Mark(MessengerKey),
    Picture(Vec<u8>),
    /// U+E8BD on `#5B5FC7`.
    ChatSign,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopKind {
    Message,
    OtherApp,
    Status,
    ToolLine,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    pub app: Option<MessengerKey>,
    pub title: String,
}

/// `Popout(Request { kind, look, length, sender })`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Popout {
    pub kind: PopKind,
    pub logo: Option<Logo>,
    pub icon: Option<(char, Colour)>,
    pub title: String,
    pub text: Option<String>,
    pub value: Option<(String, Colour)>,
    pub ms: u64,
    pub sender: Option<Sender>,
}

impl Popout {
    pub(crate) fn peek(icon: Option<(char, Colour)>, title: &str, ms: u64) -> Self {
        Popout {
            kind: PopKind::Status,
            logo: None,
            icon,
            title: title.into(),
            text: None,
            value: None,
            ms,
            sender: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    DownloadDone,
    Usb,
    DiskWarning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub id: u8,
    pub label: String,
    /// The card stays after the click (a later request replaces it).
    pub stays: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub kind: CardKind,
    pub id: u64,
    pub icon: (char, Colour),
    pub title: String,
    pub text: Option<String>,
    pub buttons: Vec<Button>,
    /// `None`: running, it stays until replaced.
    pub ms: Option<u64>,
    /// The peek shown instead when the card slot is busy.
    pub line: String,
}

pub(crate) fn button(id: u8, label: &str) -> Button {
    Button {
        id,
        label: label.into(),
        stays: false,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CountLogo {
    App(MessengerKey),
    Update { installing: bool },
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct NotifyCounts {
    pub total: Option<String>,
    pub logos: Vec<CountLogo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageRow {
    pub app: MessengerKey,
    pub title: String,
    pub text: String,
    pub count: String,
    pub tooltip: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadView {
    pub name: String,
    pub info: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MuteButton {
    pub label: String,
    pub muted: bool,
    pub tooltip: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivacyRow {
    pub sensor: Sensor,
    pub names: String,
    pub detail: String,
    pub mute: Option<MuteButton>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriveRow {
    pub id: String,
    pub name: String,
    pub info: String,
    pub can_eject: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NetRow {
    Connection,
    Network,
    Signal,
    LinkSpeed,
    Ipv4,
    Ipv6,
    Gateway,
    Dns,
    Dhcp,
    DnsSuffix,
    Mac,
    Adapter,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetLine {
    pub row: NetRow,
    pub label: String,
    pub value: String,
    pub copyable: bool,
    pub copied: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedButton {
    Start,
    Stop,
    Again,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeedView {
    pub big: String,
    pub big_label: String,
    pub ping: String,
    pub down: String,
    pub up: String,
    pub lines: Vec<String>,
    pub button: SpeedButton,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkView {
    pub rows: Vec<NetLine>,
    pub empty_text: Option<String>,
    pub speed: SpeedView,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct NotifyView {
    pub counts: NotifyCounts,
    pub rows: Vec<MessageRow>,
    pub download: Option<DownloadView>,
    pub privacy: Vec<PrivacyRow>,
    pub drives: Vec<DriveRow>,
    pub vpn: Option<String>,
    pub network: Option<NetworkView>,
}

/// The values of `SourceChanged` for `notch-cards.md`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Sources {
    pub download: bool,
    /// Unread messages without the update.
    pub unread: u32,
    pub unread_apps: u32,
    /// Newest first.
    pub senders: Vec<Sender>,
    pub mic_in_use: bool,
    pub camera_in_use: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub text: String,
    pub clickable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessagesMenu {
    pub shown: bool,
    pub muted: Vec<MessengerKey>,
    pub hint: Option<Hint>,
}

/// "99+" above 99.
pub(crate) fn count_text(n: u32) -> String {
    if n > 99 { "99+".into() } else { n.to_string() }
}

impl State {
    pub(crate) fn view(&self, c: &C) -> NotifyView {
        NotifyView {
            counts: self.counts(),
            rows: self.rows(),
            download: self.download_view(),
            privacy: self.privacy_rows(c),
            drives: self.drive_rows(),
            vpn: self.vpn_view(),
            network: self.network_view(),
        }
    }

    pub(crate) fn sources(&self) -> Sources {
        let (unread, unread_apps, senders) = self.unread_sources();
        Sources {
            download: !self.d.running.is_empty(),
            unread,
            unread_apps,
            senders,
            mic_in_use: self.s.privacy && !self.st.mic.is_empty(),
            camera_in_use: self.s.privacy && !self.st.cam.is_empty(),
        }
    }
}
