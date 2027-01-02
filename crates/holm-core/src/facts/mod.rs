//! The fact type and the table of which area hears which fact (architecture 2.6), by an area id of its own.

/// The areas of `events-and-effects.md`, in the order of the area table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AreaId {
    System,
    Overlay,
    Look,
    Media,
    Notify,
    Tools,
    Outside,
    Ai,
    Hub,
    Data,
    Relay,
    Friends,
    Chat,
    Beam,
    Calls,
    Account,
    Update,
}

impl AreaId {
    pub const ALL: [AreaId; 17] = [
        AreaId::System,
        AreaId::Overlay,
        AreaId::Look,
        AreaId::Media,
        AreaId::Notify,
        AreaId::Tools,
        AreaId::Outside,
        AreaId::Ai,
        AreaId::Hub,
        AreaId::Data,
        AreaId::Relay,
        AreaId::Friends,
        AreaId::Chat,
        AreaId::Beam,
        AreaId::Calls,
        AreaId::Account,
        AreaId::Update,
    ];
    /// The area table order with `Data` moved first (A.3).
    pub fn data_first() -> impl Iterator<Item = AreaId> {
        std::iter::once(AreaId::Data).chain(Self::ALL.into_iter().filter(|a| *a != AreaId::Data))
    }
}

/// A fact raised by an area while it handles a call; the owning documents add their facts here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fact {
    /// A setting changed; `Data` hears it first (A.3).
    SettingsChanged,
    /// A fact of `media.md` *Facts sent*; `notch-cards.md` (in `Overlay`) hears them.
    Media(MediaFact),
    /// The wake answer of `first-start.md` P1, step 7: `OpenWindow(Hub(general))`.
    OpenSettings,
    /// `PermitChanged(Open)` reaches every area (`first-start.md` P2, step 9).
    PermitOpen,
    /// The file tidying ran; (send-queue item id, new path) of moved files (`first-start.md` P2, step 9).
    TidyDone(Vec<(String, String)>),
    /// A fact of `overlay-window.md` *Effects out*.
    Overlay(crate::overlay::OverlayFact),
    /// Test only: heard by `System`, which raises it again, to prove the depth limit.
    #[cfg(test)]
    Echo,
}

impl Fact {
    /// Every fact, for the test that each is heard by at least one area.
    pub fn all() -> Vec<Fact> {
        vec![
            Fact::SettingsChanged,
            Fact::Media(MediaFact::SongCounted),
            Fact::OpenSettings,
            Fact::PermitOpen,
            Fact::TidyDone(Vec::new()),
            Fact::Overlay(crate::overlay::OverlayFact::ClickOutside),
            #[cfg(test)]
            Fact::Echo,
        ]
    }
    /// The areas that hear this fact, in the order they hear it.
    pub fn hearers(&self) -> &'static [AreaId] {
        match self {
            Fact::SettingsChanged => &[AreaId::Data],
            Fact::Media(_) => &[AreaId::Overlay],
            Fact::OpenSettings => &[AreaId::Hub],
            Fact::PermitOpen => &[
                AreaId::Relay,
                AreaId::Friends,
                AreaId::Chat,
                AreaId::Beam,
                AreaId::Calls,
                AreaId::Account,
                AreaId::Update,
            ],
            Fact::TidyDone(_) => &[AreaId::Beam],
            Fact::Overlay(f) => f.hearers(),
            #[cfg(test)]
            Fact::Echo => &[AreaId::System],
        }
    }
}

/// Facts `media.md` sends (*Facts sent*); peeks go to `notch-cards.md`.
#[derive(Clone, Debug, PartialEq)]
pub enum MediaFact {
    MediaPlaying(bool),
    PlayerShown(bool),
    SliderDragged(bool),
    MusicPlaying(bool),
    VolumeChanged { level: f32, muted: bool },
    NowPlaying(Option<(String, String, String)>),
    SongCounted,
    KeysHeld(Option<u8>),
    CloseNotch,
    Peek(Peek),
}
impl Eq for MediaFact {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Peek {
    CallPause,
    SleepStarted(u32),
    SleepEnded,
    Failure(String),
    Charging(u8),
    LowBattery(u8),
    Device {
        name: String,
        percent: u8,
        low: bool,
    },
}
