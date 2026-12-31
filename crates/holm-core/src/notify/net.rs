//! W1 and W2: the "Wi-Fi" page (NTF-025, NTF-026, HUB-022). The speed worker itself is a job of `holm-net`.

use super::view::{NetLine, NetRow, NetworkView, SpeedButton, SpeedView};
use super::*;

#[derive(Debug, Default)]
pub(crate) struct Net {
    pub page_open: bool,
    pub link_op: Option<OpId>,
    /// `None` until the first answer; `Some(None)` is no network.
    pub link: Option<Option<LinkInfo>>,
    pub copy_op: Option<(OpId, NetRow)>,
    pub copied: Option<NetRow>,
    pub speed_op: Option<OpId>,
    pub phase: Option<SpeedPhase>,
    pub live: SpeedValues,
    pub result: Option<SpeedValues>,
    pub note: Option<&'static str>,
}

fn mbps(bits: f64) -> String {
    let m = bits / 1_000_000.0;
    if m >= 100.0 {
        format!("{m:.0}")
    } else if m >= 10.0 {
        format!("{m:.1}")
    } else {
        format!("{m:.2}")
    }
}

fn ms(v: f64) -> String {
    if v < 10.0 {
        format!("{v:.1} ms")
    } else {
        format!("{v:.0} ms")
    }
}

fn pick(addrs: &[(IpAddr, bool)], v4: bool) -> Option<String> {
    let ok: Vec<&(IpAddr, bool)> = addrs
        .iter()
        .filter(|(a, _)| a.is_ipv4() == v4 && !a.is_loopback())
        .filter(|(a, _)| match a {
            IpAddr::V4(x) => !x.is_link_local(),
            IpAddr::V6(x) => (x.segments()[0] & 0xffc0) != 0xfe80,
        })
        .collect();
    ok.iter()
        .find(|(_, temp)| !temp)
        .or(ok.first())
        .map(|(a, _)| a.to_string())
}

pub(crate) fn rows(l: &LinkInfo) -> Vec<(NetRow, String, bool)> {
    let mut r = Vec::new();
    let mut add = |row, v: Option<String>, copy| {
        if let Some(v) = v.filter(|v| !v.is_empty()) {
            r.push((row, v, copy));
        }
    };
    add(
        NetRow::Connection,
        Some(if l.wifi { "Wi-Fi" } else { "Ethernet" }.into()),
        true,
    );
    match &l.name {
        Some(NetName::Known(n)) => add(NetRow::Network, Some(n.clone()), true),
        Some(NetName::Hidden) => add(
            NetRow::Network,
            Some("Name hidden by Windows (location is off)".into()),
            false,
        ),
        None => {}
    }
    add(
        NetRow::Signal,
        l.bars.map(|b| format!("{b} of 5 bars")),
        true,
    );
    add(
        NetRow::LinkSpeed,
        l.link_bps.map(|b| {
            let m = b / 1_000_000;
            if m >= 1000 && m % 1000 == 0 {
                format!("{} Gbps", m / 1000)
            } else {
                format!("{m} Mbps")
            }
        }),
        true,
    );
    add(NetRow::Ipv4, pick(&l.addresses, true), true);
    add(NetRow::Ipv6, pick(&l.addresses, false), true);
    add(NetRow::Gateway, Some(l.gateways.join(", ")), true);
    add(NetRow::Dns, Some(l.dns.join(", ")), true);
    add(
        NetRow::Dhcp,
        l.dhcp
            .map(|d| if d { "On" } else { "Off (fixed address)" }.into()),
        true,
    );
    add(NetRow::DnsSuffix, l.dns_suffix.clone(), true);
    add(
        NetRow::Mac,
        l.mac.filter(|m| m.iter().any(|b| *b != 0)).map(|m| {
            m.iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join("-")
        }),
        true,
    );
    add(NetRow::Adapter, l.adapter.clone(), true);
    r
}

fn label(row: NetRow) -> &'static str {
    match row {
        NetRow::Connection => "Connection",
        NetRow::Network => "Network",
        NetRow::Signal => "Signal",
        NetRow::LinkSpeed => "Link speed",
        NetRow::Ipv4 => "IPv4 address",
        NetRow::Ipv6 => "IPv6 address",
        NetRow::Gateway => "Gateway",
        NetRow::Dns => "DNS servers",
        NetRow::Dhcp => "DHCP",
        NetRow::DnsSuffix => "DNS suffix",
        NetRow::Mac => "MAC address",
        NetRow::Adapter => "Adapter",
    }
}

impl State {
    pub(crate) fn page_shown(&mut self, c: &mut C) {
        self.net.page_open = true;
        self.wants(c);
        self.read_link(c);
    }

    pub(crate) fn page_left(&mut self, c: &mut C) {
        self.speed_stop(c, false);
        self.net.page_open = false;
        self.wants(c);
    }

    pub(crate) fn read_link(&mut self, c: &mut C) {
        let op = c.next_op();
        self.net.link_op = Some(op);
        c.emit(Effect::ReadLink(op));
    }

    pub(crate) fn link(&mut self, op: OpId, l: Option<LinkInfo>) {
        if self.net.link_op == Some(op) {
            self.net.link_op = None;
            self.net.link = Some(l);
        }
    }

    pub(crate) fn copy(&mut self, c: &mut C, row: NetRow) {
        let Some(Some(l)) = &self.net.link else {
            return;
        };
        let Some((_, v, true)) = rows(l).into_iter().find(|(r, ..)| *r == row) else {
            return;
        };
        let op = c.next_op();
        self.net.copy_op = Some((op, row));
        c.emit(Effect::WriteClipboard(op, v));
    }

    pub(crate) fn clipboard(&mut self, c: &mut C, op: OpId, ok: bool) {
        if let Some((o, row)) = self.net.copy_op
            && o == op
        {
            self.net.copy_op = None;
            if ok {
                self.net.copied = Some(row);
                c.arm(TimerKey::Copied, after(c, 1_500));
            }
        }
    }

    pub(crate) fn speed_start(&mut self, c: &mut C) {
        if self.net.speed_op.is_some() {
            return;
        }
        let op = c.next_op();
        self.net.speed_op = Some(op);
        self.net.phase = Some(SpeedPhase::Ping);
        self.net.live = SpeedValues::default();
        self.net.note = None;
        c.emit(Effect::SpeedTest(op));
    }

    /// `SpeedStop` (says "Stopped.") or leaving the page.
    pub(crate) fn speed_stop(&mut self, c: &mut C, said: bool) {
        if let Some(op) = self.net.speed_op.take() {
            c.cancel(op);
            self.net.phase = None;
            self.net.note = said.then_some("Stopped.");
        }
    }

    pub(crate) fn speed_end(&mut self, c: &mut C) {
        if let Some(op) = self.net.speed_op.take() {
            c.cancel(op);
        }
    }

    pub(crate) fn speed_progress(&mut self, op: OpId, phase: SpeedPhase, v: SpeedValues) {
        if self.net.speed_op == Some(op) {
            self.net.phase = Some(phase);
            self.net.live = v;
        }
    }

    pub(crate) fn speed_done(&mut self, op: OpId, r: Option<SpeedValues>) {
        if self.net.speed_op != Some(op) {
            return;
        }
        self.net.speed_op = None;
        self.net.phase = None;
        match r {
            Some(v) => {
                self.net.result = Some(v);
                self.net.note = None;
            }
            None => {
                self.net.note = Some(
                    "The test server couldn't be reached. Check the connection and try again.",
                );
            }
        }
    }

    fn speed_view(&self) -> SpeedView {
        let n = &self.net;
        let dash = || "–".to_string();
        let fmt = |v: &SpeedValues| {
            (
                v.ping.map_or_else(dash, ms),
                v.down.map_or_else(dash, mbps),
                v.up.map_or_else(dash, mbps),
            )
        };
        if let Some(phase) = n.phase {
            let (ping, down, up) = fmt(&n.live);
            let big = if phase == SpeedPhase::Upload {
                n.live.up
            } else {
                n.live.down
            };
            let line = match phase {
                SpeedPhase::Ping => "Measuring ping…",
                SpeedPhase::Download => "Measuring download…",
                SpeedPhase::Upload => "Measuring upload…",
            };
            return SpeedView {
                big: big.map_or_else(dash, mbps),
                big_label: "Mbps".into(),
                ping,
                down,
                up,
                lines: vec![line.into()],
                button: SpeedButton::Stop,
            };
        }
        match &n.result {
            None => SpeedView {
                big: dash(),
                big_label: "Mbps".into(),
                ping: dash(),
                down: dash(),
                up: dash(),
                lines: match n.note {
                    Some(x) => vec![x.into()],
                    None => vec![
                        "Tests ping and speed in about 15 seconds.".into(),
                        "Cloudflare speed test. Uses up to 600 MB.".into(),
                    ],
                },
                button: SpeedButton::Start,
            },
            Some(v) => {
                let (ping, down, up) = fmt(v);
                let mut via = "Via Cloudflare".to_string();
                if let Some(c) = &v.colo {
                    via += &format!(" ({c})");
                }
                if let Some(ip) = &v.ip {
                    via += &format!(" · public IP {ip}");
                }
                SpeedView {
                    big: down.clone(),
                    big_label: "Download".into(),
                    ping,
                    down,
                    up,
                    lines: vec![n.note.map_or(via, String::from)],
                    button: SpeedButton::Again,
                }
            }
        }
    }

    pub(crate) fn network_view(&self) -> Option<NetworkView> {
        if !self.net.page_open {
            return None;
        }
        let (rows, empty) = match &self.net.link {
            None => (Vec::new(), None),
            Some(None) => (Vec::new(), Some("Not connected to a network.".to_string())),
            Some(Some(l)) => (
                rows(l)
                    .into_iter()
                    .map(|(row, value, copyable)| {
                        let copied = self.net.copied == Some(row);
                        NetLine {
                            row,
                            label: if copied { "Copied" } else { label(row) }.into(),
                            value,
                            copyable,
                            copied,
                        }
                    })
                    .collect(),
                None,
            ),
        };
        Some(NetworkView {
            rows,
            empty_text: empty,
            speed: self.speed_view(),
        })
    }
}
