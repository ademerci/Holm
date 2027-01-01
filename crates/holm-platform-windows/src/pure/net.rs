//! Internet lost and back (WIN-030, C.15).

use holm_platform::{Adapter, OnlineState, PlatformEvent};

/// `NLM_CONNECTIVITY`: 0x40 (IPv4 internet) or 0x400 (IPv6 internet) is online; `None` is an error.
pub fn online(connectivity: Option<u32>) -> OnlineState {
    match connectivity {
        Some(c) if c & 0x40 != 0 || c & 0x400 != 0 => OnlineState::Online,
        Some(_) => OnlineState::Offline,
        None => OnlineState::Unknown,
    }
}

/// The same state twice is sent once; `Unknown` is sent (the core ignores it) but not remembered.
#[derive(Debug, Default)]
pub struct LastOnline(Option<OnlineState>);

impl LastOnline {
    pub fn changed(&mut self, s: OnlineState) -> Option<PlatformEvent> {
        if s == OnlineState::Unknown {
            return Some(PlatformEvent::Online(s));
        }
        (self.0 != Some(s)).then(|| {
            self.0 = Some(s);
            PlatformEvent::Online(s)
        })
    }
    /// A new start of the topic sends the state again.
    pub fn reset(&mut self) {
        self.0 = None;
    }
}

/// One adapter as `GetAdaptersAddresses` gives it (C.15).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RawAdapter {
    pub luid: u64,
    pub if_type: u32,
    pub up: bool,
    pub name: String,
    pub description: String,
    pub addresses: Vec<String>,
}

const IF_TYPE_PPP: u32 = 23;
const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const IF_TYPE_TUNNEL: u32 = 131;

/// Every adapter that is up but loopback; `default_routes` are (adapter, metric) of each IPv4 and IPv6 route of prefix
/// length 0. The holder of the lowest metric gets `default_route`, also if it holds only one of the two families.
pub fn adapters(raw: &[RawAdapter], default_routes: &[(u64, u32)]) -> Vec<Adapter> {
    let up: Vec<&RawAdapter> = raw
        .iter()
        .filter(|a| a.up && a.if_type != IF_TYPE_SOFTWARE_LOOPBACK)
        .collect();
    let best = default_routes
        .iter()
        .filter(|(l, _)| up.iter().any(|a| a.luid == *l))
        .min_by_key(|(_, m)| *m)
        .map(|(l, _)| *l);
    up.into_iter()
        .map(|a| Adapter {
            name: a.name.clone(),
            description: a.description.clone(),
            windows_vpn: a.if_type == IF_TYPE_PPP,
            tunnel: a.if_type == IF_TYPE_TUNNEL,
            addresses: a.addresses.clone(),
            default_route: Some(a.luid) == best,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_flags() {
        assert_eq!(online(Some(0x40)), OnlineState::Online);
        assert_eq!(online(Some(0x400)), OnlineState::Online);
        assert_eq!(online(Some(0x441)), OnlineState::Online);
        for f in [0, 1, 0x10, 0x20, 0x100, 0x200] {
            assert_eq!(online(Some(f)), OnlineState::Offline, "{f:#x}");
        }
        assert_eq!(online(None), OnlineState::Unknown);
    }

    #[test]
    fn the_same_state_twice_is_sent_once() {
        let mut l = LastOnline::default();
        assert!(l.changed(OnlineState::Online).is_some());
        assert!(l.changed(OnlineState::Online).is_none());
        assert!(l.changed(OnlineState::Offline).is_some());
        l.reset();
        assert!(l.changed(OnlineState::Offline).is_some());
    }

    #[test]
    fn adapters_up_no_loopback_lowest_metric() {
        let a = |luid, if_type, up| RawAdapter {
            luid,
            if_type,
            up,
            name: format!("n{luid}"),
            description: format!("d{luid}"),
            addresses: vec![format!("10.0.0.{luid}/24")],
        };
        let raw = [
            a(1, 6, true),
            a(2, 71, true),
            a(3, 24, true),
            a(4, 23, true),
            a(5, 131, true),
            a(6, 6, false),
        ];
        let list = adapters(&raw, &[(1, 50), (2, 25), (2, 40), (6, 1), (3, 0)]);
        let names: Vec<_> = list.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["n1", "n2", "n4", "n5"]);
        assert_eq!(list.iter().filter(|x| x.default_route).count(), 1);
        assert!(list[1].default_route);
        assert!(list[2].windows_vpn && !list[2].tunnel);
        assert!(list[3].tunnel && !list[3].windows_vpn);
        assert_eq!(list[0].addresses, ["10.0.0.1/24"]);
        assert!(adapters(&raw, &[]).iter().all(|x| !x.default_route));
    }
}
