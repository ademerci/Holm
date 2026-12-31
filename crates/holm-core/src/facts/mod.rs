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
    /// Test only: heard by `System`, which raises it again, to prove the depth limit.
    #[cfg(test)]
    Echo,
}

impl Fact {
    /// Every fact, for the test that each is heard by at least one area.
    pub fn all() -> Vec<Fact> {
        vec![
            Fact::SettingsChanged,
            #[cfg(test)]
            Fact::Echo,
        ]
    }
    /// The areas that hear this fact, in the order they hear it.
    pub fn hearers(&self) -> &'static [AreaId] {
        match self {
            Fact::SettingsChanged => &[AreaId::Data],
            #[cfg(test)]
            Fact::Echo => &[AreaId::System],
        }
    }
}
