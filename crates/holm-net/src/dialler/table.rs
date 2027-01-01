//! The table of services of `dialler.md` (*State*).

/// Every outgoing TCP connection of Holm belongs to one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Service {
    Relay,
    OwnInbox,
    Ntfy,
    Transit,
    OwnTransit,
    Account,
    UpdateCheck,
    UpdateDownload,
    Copilot,
    Cursor,
    Anthropic,
    Weather,
    GifSearch,
    GifPicture,
    Lyrics,
    SpeedTest,
    Cover,
    FocumonPicture,
    Nearby,
    Antigravity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The name is fixed; any address, through a proxy too.
    Fixed,
    /// Named by others: name form and every address must be public; never through a proxy.
    Named,
    /// `OwnTransit`: only the addresses are checked; never through a proxy.
    AddressesOnly,
    /// This computer or its network, an IP address.
    Local,
}

/// Which hosts a row takes.
#[derive(Clone, Copy, Debug)]
pub enum Hosts {
    List(&'static [&'static str]),
    /// Read from the settings (`OwnInbox`, `OwnTransit`).
    FromSettings,
    /// Any host (`Cover`).
    Any,
    /// An IP address (`Nearby`); `Some` fixes it (`Antigravity`).
    Ip(Option<&'static str>),
}

/// Which switches of `NetSettings` must be on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Never,
    AirDrop,
    AirDropAndNtfy,
    AiUsage,
    Weather,
    Lyrics,
    MediaControls,
    Focumon,
}

#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub service: Service,
    pub hosts: Hosts,
    /// `None`: any port.
    pub port: Option<u16>,
    pub tls: bool,
    pub kind: Kind,
    pub public_only: bool,
    pub switch: Switch,
}

const fn row(
    service: Service,
    hosts: Hosts,
    port: Option<u16>,
    tls: bool,
    kind: Kind,
    public_only: bool,
    switch: Switch,
) -> Row {
    Row {
        service,
        hosts,
        port,
        tls,
        kind,
        public_only,
        switch,
    }
}

use {Hosts::*, Kind::*, Service as S};

pub const RELAY_HOST: &str = "relay.holmnotch.ch";
pub const NTFY_HOST: &str = "ntfy.sh";
pub const TRANSIT_HOST: &str = "transit.magic-wormhole.io";
pub const ACCOUNT_HOSTS: &[&str] = &[
    "identitytoolkit.googleapis.com",
    "securetoken.googleapis.com",
    "firestore.googleapis.com",
];
/// `dialler.md` step 1: Holm's live services, refused in a `dev` build.
pub const LIVE_HOSTS: &[&str] = &[
    RELAY_HOST,
    NTFY_HOST,
    "identitytoolkit.googleapis.com",
    "securetoken.googleapis.com",
    "firestore.googleapis.com",
    TRANSIT_HOST,
];

pub const TABLE: &[Row] = &[
    row(
        S::Relay,
        List(&[RELAY_HOST]),
        Some(443),
        true,
        Fixed,
        false,
        Switch::AirDrop,
    ),
    row(
        S::OwnInbox,
        FromSettings,
        Some(443),
        true,
        Named,
        false,
        Switch::AirDrop,
    ),
    row(
        S::Ntfy,
        List(&[NTFY_HOST]),
        Some(443),
        true,
        Named,
        false,
        Switch::AirDropAndNtfy,
    ),
    row(
        S::Transit,
        List(&[TRANSIT_HOST]),
        Some(4001),
        false,
        Fixed,
        true,
        Switch::AirDrop,
    ),
    row(
        S::OwnTransit,
        FromSettings,
        None,
        false,
        AddressesOnly,
        true,
        Switch::AirDrop,
    ),
    row(
        S::Account,
        List(ACCOUNT_HOSTS),
        Some(443),
        true,
        Fixed,
        false,
        Switch::Never,
    ),
    row(
        S::UpdateCheck,
        List(&["api.github.com"]),
        Some(443),
        true,
        Fixed,
        false,
        Switch::Never,
    ),
    row(
        S::UpdateDownload,
        List(&[
            "github.com",
            "githubusercontent.com",
            "*.githubusercontent.com",
        ]),
        Some(443),
        true,
        Fixed,
        false,
        Switch::Never,
    ),
    row(
        S::Copilot,
        List(&["api.github.com"]),
        Some(443),
        true,
        Fixed,
        false,
        Switch::AiUsage,
    ),
    row(
        S::Cursor,
        List(&["api2.cursor.sh", "cursor.com"]),
        Some(443),
        true,
        Fixed,
        false,
        Switch::AiUsage,
    ),
    row(
        S::Anthropic,
        List(&["api.anthropic.com"]),
        Some(443),
        true,
        Fixed,
        true,
        Switch::AiUsage,
    ),
    row(
        S::Weather,
        List(&["geocoding-api.open-meteo.com", "api.open-meteo.com"]),
        Some(443),
        true,
        Fixed,
        false,
        Switch::Weather,
    ),
    row(
        S::GifSearch,
        List(&["api.giphy.com"]),
        Some(443),
        true,
        Fixed,
        false,
        Switch::AirDrop,
    ),
    row(
        S::GifPicture,
        List(&[
            "media.giphy.com",
            "media0.giphy.com",
            "media1.giphy.com",
            "media2.giphy.com",
            "media3.giphy.com",
            "media4.giphy.com",
            "i.giphy.com",
            "media.tenor.com",
            "media1.tenor.com",
            "media2.tenor.com",
            "c.tenor.com",
        ]),
        Some(443),
        true,
        Fixed,
        true,
        Switch::AirDrop,
    ),
    row(
        S::Lyrics,
        List(&["lrclib.net"]),
        Some(443),
        true,
        Fixed,
        false,
        Switch::Lyrics,
    ),
    row(
        S::SpeedTest,
        List(&["speed.cloudflare.com"]),
        Some(443),
        true,
        Fixed,
        false,
        Switch::Never,
    ),
    row(
        S::Cover,
        Any,
        None,
        true,
        Named,
        false,
        Switch::MediaControls,
    ),
    row(
        S::FocumonPicture,
        List(&["focumon.com", "*.focumon.com"]),
        Some(443),
        true,
        Named,
        false,
        Switch::Focumon,
    ),
    row(
        S::Nearby,
        Ip(None),
        None,
        false,
        Local,
        false,
        Switch::AirDrop,
    ),
    row(
        S::Antigravity,
        Ip(Some("127.0.0.1")),
        None,
        false,
        Local,
        false,
        Switch::AiUsage,
    ),
];

pub fn row_of(service: Service) -> &'static Row {
    TABLE
        .iter()
        .find(|r| r.service == service)
        .expect("every service has a row")
}

/// `host` lower case without trailing dot.
pub fn list_matches(list: &[&str], host: &str) -> bool {
    list.iter().any(|p| match p.strip_prefix("*.") {
        Some(base) => {
            host.len() > base.len() + 1
                && host.ends_with(base)
                && host[..host.len() - base.len()].ends_with('.')
        }
        None => *p == host,
    })
}
