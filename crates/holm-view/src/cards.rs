//! `notch-cards.md` part 1 `Pick` (steps 1 and 2) and the view types of the notch that the core and the UI share.
//! Pure: the core fills `PickInput`, `pick` reads nothing else.

use crate::PageKey;

/// `NotchState` of the notch state table as the view sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotchState {
    Closed,
    Open,
    HiddenFullscreen,
    HiddenByChoice,
}

/// The states of the ranking R1 to R14.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Expanded,
    Share,
    Peek,
    Task,
    Phone,
    Volume,
    Message,
    Dictation,
    Call,
    Download,
    Media,
    Timer,
    Focumon,
    Badge,
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PopoutKind {
    Message,
    OtherApp,
    ChatLine,
    ChatReaction,
    ChatReacted,
    ChatAdded,
    FriendLine,
    TransferLine,
    UsbLine,
    DownloadLine,
    CallEnded,
    SleepTimer,
    UpdateOffer,
    UpdateNote,
    Shortcut,
    Wave,
    Achievement,
    Status,
    ToolLine,
}

impl PopoutKind {
    pub const ALL: [PopoutKind; 19] = [
        Self::Message,
        Self::OtherApp,
        Self::ChatLine,
        Self::ChatReaction,
        Self::ChatReacted,
        Self::ChatAdded,
        Self::FriendLine,
        Self::TransferLine,
        Self::UsbLine,
        Self::DownloadLine,
        Self::CallEnded,
        Self::SleepTimer,
        Self::UpdateOffer,
        Self::UpdateNote,
        Self::Shortcut,
        Self::Wave,
        Self::Achievement,
        Self::Status,
        Self::ToolLine,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CardKind {
    Message,
    FriendRequest,
    FileOffer,
    PhoneQuestion,
    Transfer,
    StreamOffer,
    Call,
    CallWait,
    TimerDone,
    Reminder,
    DiskWarning,
    SaveFailed,
    WipeFailed,
    DownloadDone,
    Usb,
    CodeOffer,
    CopyOffer,
    CallInfo,
    FirstStart,
    StoreOffer,
    AiConsent,
    Achievement,
    Screenshot,
    Dictation,
}

impl CardKind {
    pub const ALL: [CardKind; 24] = [
        Self::Message,
        Self::FriendRequest,
        Self::FileOffer,
        Self::PhoneQuestion,
        Self::Transfer,
        Self::StreamOffer,
        Self::Call,
        Self::CallWait,
        Self::TimerDone,
        Self::Reminder,
        Self::DiskWarning,
        Self::SaveFailed,
        Self::WipeFailed,
        Self::DownloadDone,
        Self::Usb,
        Self::CodeOffer,
        Self::CopyOffer,
        Self::CallInfo,
        Self::FirstStart,
        Self::StoreOffer,
        Self::AiConsent,
        Self::Achievement,
        Self::Screenshot,
        Self::Dictation,
    ];
    /// A queue kind (step 4): its row in the table of 4.2 says queued.
    pub fn queues(self) -> bool {
        use CardKind::*;
        matches!(
            self,
            TimerDone
                | Reminder
                | FriendRequest
                | PhoneQuestion
                | DiskWarning
                | SaveFailed
                | WipeFailed
                | FirstStart
                | StoreOffer
                | AiConsent
        )
    }
}

/// `LookColour` of *Types*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookColour {
    Ink,
    Dim,
    Accent,
    Orange,
    Green,
    Red,
    Rgb(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeekLook {
    pub icon: Option<char>,
    pub icon_colour: LookColour,
    pub dot: Option<u32>,
    pub text: String,
    pub value: Option<String>,
    pub value_colour: LookColour,
    pub battery: Option<Battery>,
}

impl PeekLook {
    pub fn text(t: &str) -> Self {
        Self {
            icon: None,
            icon_colour: LookColour::Ink,
            dot: None,
            text: t.into(),
            value: None,
            value_colour: LookColour::Ink,
            battery: None,
        }
    }
}

/// The logo of a message. `Mark` carries the messenger key's name (`MessengerKey` lives in `holm-tools` today,
/// findings-pkg-3-5.md).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Logo {
    Mark(String),
    Picture(crate::PixelsId<Vec<u8>>),
    ChatSign,
    Update,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageLook {
    pub logo: Logo,
    pub title: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardIcon {
    Symbol(char),
    Initials(String),
    Picture(crate::PixelsId<Vec<u8>>),
    Gif(crate::PixelsId<Vec<u8>>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardLook {
    pub icon: CardIcon,
    pub icon_colour: LookColour,
    pub title: String,
    pub line: String,
    pub progress: Option<u8>,
    pub picture_clickable: bool,
    pub picture_tip: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardButton {
    pub id: u8,
    pub text: String,
    pub stays: bool,
    pub off: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SectionId {
    Tools,
    Main,
    Today,
    Live,
    Shelf,
    Status,
}

impl SectionId {
    pub const DEFAULT: [SectionId; 6] = [
        Self::Tools,
        Self::Main,
        Self::Today,
        Self::Live,
        Self::Shelf,
        Self::Status,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ToolId {
    Notes,
    Reminders,
    Calculator,
    Search,
    Chats,
    Totp,
    Clipboard,
    Mixer,
    Ai,
    Color,
    Beam,
    Settings,
}

impl ToolId {
    pub const DEFAULT: [ToolId; 12] = [
        Self::Notes,
        Self::Reminders,
        Self::Calculator,
        Self::Search,
        Self::Chats,
        Self::Totp,
        Self::Clipboard,
        Self::Mixer,
        Self::Ai,
        Self::Color,
        Self::Beam,
        Self::Settings,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Tool(ToolId),
    BigClock { pinned: bool, customising: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickTarget {
    Ring,
    Control,
}

/// What the pop-out slot holds, for `Pick`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SlotShows {
    #[default]
    Empty,
    Peek {
        of_card: bool,
    },
    Message,
}

/// Everything `Pick` reads (*State*, last paragraph). Times in ms of `Mono`.
#[derive(Clone, Debug, PartialEq)]
pub struct PickInput {
    pub open: bool,
    pub hidden_fullscreen: bool,
    pub sharing: bool,
    pub picking: bool,
    pub slot: SlotShows,
    /// The card slot shows a card; `Some(true)` when it has a third button.
    pub card: Option<bool>,
    pub phone_view: bool,
    pub volume_live: bool,
    pub dictation: bool,
    pub call: bool,
    pub download_started: Option<u64>,
    pub media_playing: bool,
    pub timer: bool,
    pub focumon_live: bool,
    pub unread: u32,
    pub badge_logos: u32,
    pub update_available: bool,
    pub closed_notch_messages: bool,
    pub mini_idle: bool,
    pub hide_over_browsers: bool,
    pub maximized_browser_here: bool,
    pub privacy: bool,
    pub mic_in_use: bool,
    pub camera_in_use: bool,
    /// Rings present (0 to 2) and both switches `AiUsage` and `AiRings` on.
    pub rings: u8,
    pub verity: bool,
    pub instrument: bool,
    pub collapsed_scale: f32,
    pub expanded_scale: f32,
    pub expanded_width: f32,
    pub share_height: Option<f32>,
    pub open_height: Option<f32>,
    pub hover_growth: bool,
    pub now: u64,
}

impl Default for PickInput {
    fn default() -> Self {
        Self {
            open: false,
            hidden_fullscreen: false,
            sharing: false,
            picking: false,
            slot: SlotShows::Empty,
            card: None,
            phone_view: false,
            volume_live: false,
            dictation: false,
            call: false,
            download_started: None,
            media_playing: false,
            timer: false,
            focumon_live: false,
            unread: 0,
            badge_logos: 0,
            update_available: false,
            closed_notch_messages: true,
            mini_idle: false,
            hide_over_browsers: false,
            maximized_browser_here: false,
            privacy: true,
            mic_in_use: false,
            camera_in_use: false,
            rings: 0,
            verity: false,
            instrument: false,
            collapsed_scale: 1.0,
            expanded_scale: 1.0,
            expanded_width: 520.0,
            share_height: None,
            open_height: None,
            hover_growth: false,
            now: 0,
        }
    }
}

/// The five values of `ShapeTarget`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub w: f32,
    pub h: f32,
    pub r: f32,
    pub ear: f32,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picked {
    pub state: State,
    pub slim: bool,
    pub size: Size,
}

/// Download over media (OVL-007), ms.
pub const DOWNLOAD_OVER_MEDIA: u64 = 4_000;
/// Content height used before the first `Measured` (step 2.2).
pub const FIRST_HEIGHT: f32 = 200.0;

/// Step 1: the first matching rank.
pub fn rank(i: &PickInput) -> State {
    use State::*;
    if i.open {
        Expanded
    } else if i.sharing || i.picking {
        Share
    } else if i.slot == (SlotShows::Peek { of_card: true }) {
        Peek
    } else if i.card.is_some() {
        Task
    } else if i.phone_view {
        Phone
    } else if i.volume_live {
        Volume
    } else if i.slot == SlotShows::Message {
        Message
    } else if i.slot != SlotShows::Empty {
        Peek
    } else if i.dictation {
        Dictation
    } else if i.call {
        Call
    } else if i
        .download_started
        .is_some_and(|s| !i.media_playing || i.now.saturating_sub(s) < DOWNLOAD_OVER_MEDIA)
    {
        Download
    } else if i.media_playing {
        Media
    } else if i.timer {
        Timer
    } else if i.focumon_live {
        Focumon
    } else if (i.unread > 0 && i.closed_notch_messages) || i.update_available {
        Badge
    } else {
        Idle
    }
}

/// Steps 1 and 2: the winning state and its size.
pub fn pick(i: &PickInput) -> Picked {
    use State::*;
    let state = rank(i);
    let dot = i.privacy && (i.mic_in_use || i.camera_in_use);
    let logos = if i.closed_notch_messages {
        i.badge_logos
    } else {
        0
    };
    let (w, h, r) = match state {
        Idle => (150.0, 30.0, 15.0),
        Badge if i.instrument => (110.0, 30.0, 15.0),
        Badge | Timer => (170.0, 30.0, 15.0),
        Focumon => (190.0, 30.0, 15.0),
        Media => (220.0 + 21.0 * logos.saturating_sub(2) as f32, 32.0, 16.0),
        Call | Dictation => (190.0, 32.0, 16.0),
        Download => (330.0, 34.0, 17.0),
        Volume => (250.0, 34.0, 17.0),
        Peek => (320.0, 38.0, 19.0),
        Message => (350.0, 54.0, 24.0),
        Task if i.card == Some(true) => (490.0, 60.0, 26.0),
        Task => (420.0, 60.0, 26.0),
        Phone => (420.0, 160.0, 28.0),
        Share => (
            400.0,
            i.share_height.unwrap_or(FIRST_HEIGHT).ceil() + 6.0,
            28.0,
        ),
        Expanded => (
            i.expanded_width,
            i.open_height.unwrap_or(FIRST_HEIGHT).ceil() + 18.0,
            32.0,
        ),
    };
    let slim = !dot
        && ((i.mini_idle && state == Idle)
            || (i.hide_over_browsers
                && i.maximized_browser_here
                && matches!(state, Idle | Badge | Media | Timer | Focumon)));
    let scale = if state == Expanded {
        i.expanded_scale
    } else {
        i.collapsed_scale
    };
    let mut s = if slim {
        Size {
            w: 96.0,
            h: 6.0,
            r: 3.0,
            ear: 0.0,
            scale,
        }
    } else {
        let mut w = w;
        if matches!(
            state,
            Idle | Media | Badge | Timer | Focumon | Call | Dictation
        ) && !i.hidden_fullscreen
        {
            w += 48.0 * i.rings.min(2) as f32;
        }
        if i.verity && (state == Idle || (state == Media && !i.timer)) {
            w += 24.0;
        }
        Size {
            w,
            h,
            r,
            ear: 10.0,
            scale,
        }
    };
    if i.hover_growth && state != Expanded {
        s.w += 8.0;
        s.h += 2.0;
        s.r += 1.0;
        s.scale *= 1.03;
    }
    Picked {
        state,
        slim,
        size: s,
    }
}

/// `quiet_note` (step 15.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuietNote {
    Muted,
    Until { time: String, vips: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotView {
    Peek(PeekLook),
    Message { look: MessageLook, kind: PopoutKind },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardView {
    pub kind: CardKind,
    pub id: u64,
    pub look: CardLook,
    pub buttons: Vec<CardButton>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallView {
    pub logo: String,
    pub title: String,
    pub seconds: u64,
    pub muted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct QuietMenu {
    pub on: bool,
    pub from: String,
    pub until: String,
    pub vips: Vec<String>,
    pub recent: Vec<String>,
}

/// The part of `MenuView` (step 13) this area fills. The sleep, messages, weather and AI-button entries come from their
/// areas' views.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct MenuView {
    pub timer: Option<bool>,
    pub beam: bool,
    pub beam_text: bool,
    pub mute_pop_outs: bool,
    pub quiet: QuietMenu,
    pub collapsed_scale: f32,
    pub expanded_scale: f32,
    pub expanded_width: f32,
    pub bounce: bool,
    pub bounce_level: u8,
    pub screens: Vec<(String, String, bool)>,
}

/// `NotchView` fields of `notch-cards.md`.
#[derive(Clone, Debug, PartialEq)]
pub struct NotchView {
    pub state: State,
    pub notch: NotchState,
    pub size: Size,
    pub slot: Option<SlotView>,
    pub number: u32,
    pub call: Option<CallView>,
    pub card: Option<CardView>,
    pub page: Page,
    pub quiet_note: Option<QuietNote>,
    pub sections: Vec<(SectionId, bool)>,
    pub tools: Vec<(ToolId, bool)>,
    pub dots: (bool, bool),
    pub rings: u8,
    pub volume_inline: Option<(f32, bool)>,
    pub menu: MenuView,
}

/// The pages `Menu::Open` may name (step 13).
pub type MenuPage = PageKey;
