//! P1 to P3 (microphone and camera) and S1 to S6 (Caps Lock, internet, VPN, USB, disk).

use super::view::{Card, CardKind, Colour, DriveRow, MuteButton, Popout, PrivacyRow, button};
use super::*;
use holm_tools::downloads::number;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Line {
    #[default]
    Start,
    Online,
    GoneUnsaid,
    GoneTold,
    Silent,
    Quiet,
}

#[derive(Debug)]
pub(crate) struct Eject {
    pub card: u64,
    pub name: String,
    pub done: bool,
    pub gone: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Status {
    pub mic: Vec<Recorder>,
    pub cam: Vec<Recorder>,
    pub first_seen: Map<String, Wall>,
    pub first_report: BTreeSet<Sensor>,
    pub noted: Vec<(Sensor, String)>,
    pub line_armed: bool,
    pub age_armed: bool,
    pub call_app: Option<String>,
    pub handy: bool,
    pub mic_muted: Option<bool>,
    pub mute_cap: bool,
    pub line: Line,
    pub verdict: Option<Verdict>,
    pub offline_at: Option<Mono>,
    pub adapters: Vec<Adapter>,
    pub vpn_name: Option<String>,
    pub vpn_first: bool,
    pub drives: Vec<Drive>,
    pub drive_cards: Map<String, u64>,
    pub ejects: Map<String, Eject>,
    pub ejects_by_op: Map<OpId, String>,
    pub eject_cap: bool,
    pub disk_op: Option<OpId>,
}

const GIB: u64 = 1 << 30;

/// "1 s" at least, "40 s", "3 min", "1 h", "1 h 5 min" (cut).
pub(crate) fn duration(ms: u64) -> String {
    let s = (ms / 1000).max(1);
    match s {
        0..60 => format!("{s} s"),
        60..3600 => format!("{} min", s / 60),
        _ if (s % 3600) / 60 == 0 => format!("{} h", s / 3600),
        _ => format!("{} h {} min", s / 3600, (s % 3600) / 60),
    }
}

/// S4 sizes: under 1 GB "MB" without decimals, from 100 GB "GB" without, else at most one; decimal point always.
pub(crate) fn drive_size(b: u64) -> String {
    let g = b as f64 / GIB as f64;
    if b < GIB {
        format!("{} MB", (b as f64 / (1 << 20) as f64).round())
    } else if g >= 100.0 {
        format!("{} GB", g.round())
    } else {
        format!("{} GB", number(g, 1, '.'))
    }
}

/// S6: below 10 GB one decimal, rounded; from 10 GB cut to whole GB; percentage cut.
pub(crate) fn disk_text(free: u64, total: u64) -> String {
    let g = free as f64 / GIB as f64;
    let size = if g < 10.0 {
        format!("{g:.1}")
    } else {
        format!("{}", g.floor())
    };
    format!("{size} GB free · {} %", free * 100 / total)
}

fn minutes_text(ms: u64) -> String {
    let m = ms / 60_000;
    match m {
        0 => "just now".into(),
        1..60 => format!("for {m} min"),
        _ => format!("for {} h {} min", m / 60, m % 60),
    }
}

impl State {
    pub(crate) fn status_settings(&mut self, c: &mut C, old: &Settings, first: bool) {
        let s = self.s.clone();
        // S2: switching Connectivity on applies the last verdict to Start.
        if s.connectivity && !old.connectivity {
            self.st.line = match self.st.verdict {
                Some(Verdict::Offline) => Line::Silent,
                Some(Verdict::Online) => Line::Online,
                _ => Line::Start,
            };
        } else if !s.connectivity && old.connectivity {
            self.st.line = Line::Start;
            c.disarm(TimerKey::OutageGrace);
            c.disarm(TimerKey::WakeQuiet);
        }
        if s.vpn && !old.vpn {
            self.st.vpn_first = true;
            if self.wanted.contains(&Topic::Connectivity) {
                self.st.vpn_name = holm_tools::vpn::name(&self.st.adapters, self.linux);
                self.st.vpn_first = false;
            }
        } else if !s.vpn && old.vpn {
            self.st.vpn_name = None;
            c.disarm(TimerKey::VpnSettle);
        }
        if !s.usb_drives && old.usb_drives {
            self.st.drives.clear();
            self.st.ejects.clear();
            for id in std::mem::take(&mut self.st.drive_cards).into_values() {
                c.emit(Effect::CardDone(CardKind::Usb, id));
            }
        }
        if s.disk_warning && !old.disk_warning {
            c.arm(TimerKey::DiskCheck, after(c, 10_000));
        } else if !s.disk_warning && old.disk_warning && !first {
            c.disarm(TimerKey::DiskCheck);
            c.emit(Effect::CardDone(CardKind::DiskWarning, 0));
        }
    }

    // P1 to P3.

    pub(crate) fn recorders(&mut self, c: &mut C, sensor: Sensor, list: Vec<Recorder>) {
        let first = self.st.first_report.remove(&sensor);
        for r in &list {
            self.st
                .first_seen
                .entry(r.key.clone())
                .or_insert(c.now.wall);
        }
        let old = match sensor {
            Sensor::Microphone => std::mem::replace(&mut self.st.mic, list.clone()),
            Sensor::Camera => std::mem::replace(&mut self.st.cam, list.clone()),
        };
        if sensor == Sensor::Microphone {
            c.emit(Effect::MicUse(list.clone()));
        }
        if !first {
            for r in &list {
                if !old.iter().any(|o| o.key == r.key)
                    && !self.st.noted.contains(&(sensor, r.key.clone()))
                {
                    self.st.noted.push((sensor, r.key.clone()));
                    if !self.st.line_armed {
                        self.st.line_armed = true;
                        c.arm(TimerKey::SensorLine, after(c, 300));
                    }
                }
            }
        }
        self.arm_age(c);
    }

    fn since(&self, r: &Recorder) -> Wall {
        r.since
            .or_else(|| self.st.first_seen.get(&r.key).copied())
            .unwrap_or_default()
    }

    pub(crate) fn sensor_line(&mut self, c: &mut C) {
        self.st.line_armed = false;
        let noted = std::mem::take(&mut self.st.noted);
        if !self.s.privacy {
            return;
        }
        let live = |s: Sensor, key: &str| -> Option<Recorder> {
            let l = if s == Sensor::Camera {
                &self.st.cam
            } else {
                &self.st.mic
            };
            l.iter().find(|r| r.key == key).cloned()
        };
        let mut left: Vec<(Sensor, Recorder)> = noted
            .iter()
            .filter_map(|(s, k)| live(*s, k).map(|r| (*s, r)))
            .filter(|(s, r)| {
                *s == Sensor::Camera
                    || !(self.st.call_app.as_deref() == Some(r.key.as_str())
                        || (self.st.handy && r.key.eq_ignore_ascii_case("handy")))
            })
            .collect();
        left.sort_by_key(|(s, _)| *s);
        let Some((s, r)) = left.into_iter().next() else {
            return;
        };
        let app = if r.name.is_empty() { "An app" } else { &r.name };
        let (icon, what) = match s {
            Sensor::Camera => ('\u{E714}', "camera"),
            Sensor::Microphone => ('\u{E720}', "microphone"),
        };
        c.emit(Effect::Popout(Popout::peek(
            Some((icon, Colour::Ink)),
            &format!("{app} is using the {what}"),
            3_000,
        )));
    }

    fn row_list(&self, s: Sensor) -> Vec<&Recorder> {
        let l = if s == Sensor::Camera {
            &self.st.cam
        } else {
            &self.st.mic
        };
        l.iter()
            .filter(|r| s == Sensor::Camera || self.st.call_app.as_deref() != Some(r.key.as_str()))
            .collect()
    }

    fn arm_age(&mut self, c: &mut C) {
        let longest = [Sensor::Camera, Sensor::Microphone]
            .into_iter()
            .flat_map(|s| {
                self.row_list(s)
                    .into_iter()
                    .map(|r| self.since(r))
                    .collect::<Vec<_>>()
            })
            .min();
        match longest {
            Some(since) if self.s.privacy => {
                let age = (c.now.wall.0 - since.0).max(0) as u64;
                let next = 60_000 - age % 60_000;
                self.st.age_armed = true;
                c.arm(TimerKey::SensorAge, after(c, next));
            }
            _ if self.st.age_armed => {
                self.st.age_armed = false;
                c.disarm(TimerKey::SensorAge);
            }
            _ => {}
        }
    }

    pub(crate) fn sensor_age(&mut self, c: &mut C) {
        self.st.age_armed = false;
        self.arm_age(c);
    }

    pub(crate) fn privacy_rows(&self, c: &C) -> Vec<PrivacyRow> {
        if !self.s.privacy {
            return Vec::new();
        }
        [Sensor::Microphone, Sensor::Camera]
            .into_iter()
            .filter_map(|s| {
                let l = self.row_list(s);
                if l.is_empty() {
                    return None;
                }
                let mut names: Vec<&str> = Vec::new();
                for r in &l {
                    let n = if r.name.is_empty() {
                        "An app"
                    } else {
                        r.name.as_str()
                    };
                    if !names.contains(&n) {
                        names.push(n);
                    }
                }
                let oldest = l.iter().map(|r| self.since(r)).min()?;
                let age = (c.now.wall.0 - oldest.0).max(0) as u64;
                let what = if s == Sensor::Camera {
                    "camera"
                } else {
                    "microphone"
                };
                let mute = (s == Sensor::Microphone && self.st.mute_cap)
                    .then_some(self.st.mic_muted)
                    .flatten()
                    .map(|m| MuteButton {
                        label: if m { "Unmute" } else { "Mute" }.into(),
                        muted: m,
                        tooltip: if m {
                            "The microphone is muted for every app"
                        } else {
                            "Mute the microphone for every app"
                        }
                        .into(),
                    });
                Some(PrivacyRow {
                    sensor: s,
                    names: names.join(", "),
                    detail: format!("· {what} · {}", minutes_text(age)),
                    mute,
                })
            })
            .collect()
    }

    // S1.

    pub(crate) fn caps(&mut self, c: &mut C, on: bool) {
        if !self.s.caps_lock {
            return;
        }
        let (t, v, col, ms) = if on {
            ("Caps Lock on", "ABC", Colour::Orange, 2_000)
        } else {
            ("Caps Lock off", "abc", Colour::Dim, 1_500)
        };
        let mut p = Popout::peek(None, t, ms);
        p.value = Some((v.into(), col));
        c.emit(Effect::Popout(p));
    }

    // S2.

    fn quiet(&mut self, c: &mut C) {
        self.st.line = Line::Quiet;
        c.disarm(TimerKey::OutageGrace);
        c.arm(TimerKey::WakeQuiet, after(c, 45_000));
    }

    pub(crate) fn suspending(&mut self, c: &mut C) {
        if self.s.connectivity {
            self.quiet(c);
        }
    }

    pub(crate) fn slept(&mut self, c: &mut C) {
        if self.s.connectivity {
            self.quiet(c);
        }
    }

    pub(crate) fn online(&mut self, c: &mut C, v: Verdict) {
        if v == Verdict::Unknown {
            return;
        }
        self.st.verdict = Some(v);
        if v == Verdict::Offline {
            self.st.offline_at = Some(c.now.mono);
        }
        if !self.s.connectivity {
            return;
        }
        use Line::*;
        self.st.line = match (self.st.line, v) {
            (Start, Verdict::Offline) => Silent,
            (Start, _) => Online,
            (Online, Verdict::Offline) => {
                c.arm(TimerKey::OutageGrace, after(c, 2_000));
                GoneUnsaid
            }
            (GoneUnsaid, Verdict::Online) => {
                c.disarm(TimerKey::OutageGrace);
                Online
            }
            (GoneTold, Verdict::Online) => {
                let ms = self
                    .st
                    .offline_at
                    .map_or(0, |t| c.now.mono.0.saturating_sub(t.0));
                let mut p = Popout::peek(Some(('\u{E774}', Colour::Green)), "Back online", 4_000);
                p.text = Some(format!("after {}", duration(ms)));
                c.emit(Effect::Popout(p));
                Online
            }
            (Silent, Verdict::Online) => Online,
            (l, _) => l,
        };
    }

    pub(crate) fn outage_grace(&mut self, c: &mut C) {
        if self.st.line != Line::GoneUnsaid {
            return;
        }
        let late = self
            .st
            .offline_at
            .is_some_and(|t| c.now.mono.0 >= t.0 + 10_000);
        if late {
            self.quiet(c);
            return;
        }
        c.emit(Effect::Popout(Popout::peek(
            Some(('\u{EB63}', Colour::Red)),
            "No internet",
            5_000,
        )));
        self.st.line = Line::GoneTold;
    }

    pub(crate) fn wake_quiet(&mut self, _c: &mut C) {
        if self.st.line == Line::Quiet {
            self.st.line = if self.st.verdict == Some(Verdict::Offline) {
                Line::Silent
            } else {
                Line::Online
            };
        }
    }

    // S3.

    pub(crate) fn adapters(&mut self, c: &mut C, l: Vec<Adapter>) {
        self.st.adapters = l;
        if self.s.vpn {
            c.arm(TimerKey::VpnSettle, after(c, 500));
        }
        if self.net.page_open {
            self.read_link(c);
        }
    }

    pub(crate) fn vpn_settle(&mut self, c: &mut C) {
        if !self.s.vpn {
            return;
        }
        let name = holm_tools::vpn::name(&self.st.adapters, self.linux);
        if std::mem::take(&mut self.st.vpn_first) {
            self.st.vpn_name = name;
            return;
        }
        if name == self.st.vpn_name {
            return;
        }
        let p = match &name {
            Some(n) => {
                let mut p = Popout::peek(Some(('\u{E72E}', Colour::Green)), "VPN connected", 3_000);
                if n != holm_tools::vpn::PLAIN {
                    p.value = Some((n.clone(), Colour::Ink));
                }
                p
            }
            None => Popout::peek(Some(('\u{E72E}', Colour::Ink)), "VPN disconnected", 3_000),
        };
        c.emit(Effect::Popout(p));
        self.st.vpn_name = name;
    }

    pub(crate) fn vpn_view(&self) -> Option<String> {
        let n = self.st.vpn_name.as_ref()?;
        Some(if n == holm_tools::vpn::PLAIN {
            "VPN connected".into()
        } else {
            format!("VPN connected: {n}")
        })
    }

    // S4 and S5.

    fn drive_name(&self, d: &Drive) -> String {
        let label = if d.label.is_empty() {
            "USB drive"
        } else {
            d.label.as_str()
        };
        match (self.linux, d.id.chars().next()) {
            (false, Some(l)) => format!("{label} ({l}:)"),
            _ => label.into(),
        }
    }

    fn drive_info(d: &Drive) -> String {
        match (d.total, d.free) {
            (Some(t), Some(0)) if t > 0 => drive_size(t),
            (Some(t), Some(f)) if t > 0 => format!("{} · {} free", drive_size(t), drive_size(f)),
            (Some(t), None) if t > 0 => drive_size(t),
            _ => "Removable drive".into(),
        }
    }

    fn drive_buttons(&self) -> Vec<super::view::Button> {
        let mut b = vec![button(1, "Open")];
        if self.st.eject_cap {
            b.push(super::view::Button {
                id: 2,
                label: "Eject".into(),
                stays: true,
            });
        }
        b
    }

    pub(crate) fn drive_arrived(&mut self, c: &mut C, d: Drive) {
        if !self.s.usb_drives {
            return;
        }
        self.st.ejects.remove(&d.id);
        self.st.drives.retain(|x| x.id != d.id);
        if !d.at_start {
            let id = match self.st.drive_cards.get(&d.id) {
                Some(id) => *id,
                None => self.card_id(),
            };
            self.st.drive_cards.insert(d.id.clone(), id);
            let name = self.drive_name(&d);
            c.emit(Effect::Card(Card {
                kind: CardKind::Usb,
                id,
                icon: ('\u{E88E}', Colour::Accent),
                title: name.clone(),
                text: Some(Self::drive_info(&d)),
                buttons: self.drive_buttons(),
                ms: Some(8_000),
                line: name,
            }));
        }
        self.st.drives.push(d);
    }

    pub(crate) fn drive_gone(&mut self, c: &mut C, id: String) {
        self.st.drives.retain(|x| x.id != id);
        match self.st.ejects.get_mut(&id) {
            Some(e) => {
                e.gone = true;
                if e.done {
                    self.st.ejects.remove(&id);
                    self.st.drive_cards.remove(&id);
                }
            }
            None => {
                if let Some(card) = self.st.drive_cards.remove(&id) {
                    c.emit(Effect::CardDone(CardKind::Usb, card));
                }
            }
        }
    }

    pub(crate) fn open_drive(&mut self, c: &mut C, id: &str) {
        if self.st.drives.iter().any(|d| d.id == id) {
            let op = c.next_op();
            c.emit(Effect::Open(op, id.into()));
        }
    }

    pub(crate) fn eject(&mut self, c: &mut C, id: String) {
        if !self.st.eject_cap || self.st.ejects.get(&id).is_some_and(|e| !e.done) {
            return;
        }
        let Some(d) = self.st.drives.iter().find(|d| d.id == id).cloned() else {
            return;
        };
        let name = self.drive_name(&d);
        let card = match self.st.drive_cards.get(&id) {
            Some(x) => *x,
            None => self.card_id(),
        };
        self.st.drive_cards.insert(id.clone(), card);
        self.st.ejects.insert(
            id.clone(),
            Eject {
                card,
                name: name.clone(),
                done: false,
                gone: false,
            },
        );
        let op = c.next_op();
        self.st.ejects_by_op.insert(op, id.clone());
        c.emit(Effect::Eject(op, id));
        let t = format!("Ejecting {name}…");
        c.emit(Effect::Card(Card {
            kind: CardKind::Usb,
            id: card,
            icon: ('\u{E88E}', Colour::Accent),
            title: t.clone(),
            text: None,
            buttons: Vec::new(),
            ms: None,
            line: t,
        }));
    }

    pub(crate) fn ejected(&mut self, c: &mut C, op: OpId, r: Result<(), String>) {
        let Some(id) = self.st.ejects_by_op.remove(&op) else {
            return;
        };
        let Some(e) = self.st.ejects.get_mut(&id) else {
            return;
        };
        let (title, text, colour, ms) = match r {
            Ok(()) => (
                "Safe to remove".to_string(),
                e.name.clone(),
                Colour::Green,
                5_000,
            ),
            Err(reason) => (
                format!("Can't eject {}", e.name),
                reason,
                Colour::Red,
                8_000,
            ),
        };
        let card = e.card;
        let ok = colour == Colour::Green;
        if ok {
            e.done = true;
            if e.gone {
                self.st.ejects.remove(&id);
                self.st.drive_cards.remove(&id);
            }
        } else {
            self.st.ejects.remove(&id);
        }
        let line = format!("{title} · {text}");
        c.emit(Effect::Card(Card {
            kind: CardKind::Usb,
            id: card,
            icon: ('\u{E88E}', colour),
            title,
            text: Some(text),
            buttons: Vec::new(),
            ms: Some(ms),
            line,
        }));
    }

    pub(crate) fn drive_rows(&self) -> Vec<DriveRow> {
        if !self.s.usb_drives {
            return Vec::new();
        }
        self.st
            .drives
            .iter()
            .map(|d| DriveRow {
                id: d.id.clone(),
                name: self.drive_name(d),
                info: Self::drive_info(d),
                can_eject: self.st.eject_cap,
            })
            .collect()
    }

    // S6.

    pub(crate) fn disk_check(&mut self, c: &mut C) {
        if !self.s.disk_warning {
            return;
        }
        let op = c.next_op();
        self.st.disk_op = Some(op);
        c.emit(Effect::ReadSystemDisk(op));
        c.arm(TimerKey::DiskCheck, after(c, 3_600_000));
    }

    pub(crate) fn system_disk(&mut self, c: &mut C, op: OpId, v: Option<(u64, u64)>) {
        if self.st.disk_op != Some(op) {
            return;
        }
        self.st.disk_op = None;
        let Some((free, total)) = v else { return };
        if total == 0 {
            return;
        }
        let low = free * 10 < total || free < 10 * GIB;
        if low && !self.s.disk_warned {
            c.emit(Effect::Card(Card {
                kind: CardKind::DiskWarning,
                id: 0,
                icon: ('\u{EDA2}', Colour::Orange),
                title: "Your drive is almost full".into(),
                text: Some(disk_text(free, total)),
                buttons: vec![button(1, "Clean up"), button(2, "OK")],
                ms: Some(20_000),
                line: "Your drive is almost full".into(),
            }));
        } else if free * 100 >= 12 * total && free >= 12 * GIB && self.s.disk_warned {
            self.s.disk_warned = false;
            c.emit(Effect::SaveDiskWarned(false));
            c.emit(Effect::CardDone(CardKind::DiskWarning, 0));
        }
    }

    pub(crate) fn card_answered(&mut self, c: &mut C, kind: CardKind, id: u64, b: u8) {
        match kind {
            CardKind::DownloadDone => self.download_card(c, id, b),
            CardKind::DiskWarning if b == 1 => {
                let op = c.next_op();
                c.emit(Effect::OpenStorage(op));
            }
            CardKind::DiskWarning => {}
            CardKind::Usb => {
                let Some(drive) = self
                    .st
                    .drive_cards
                    .iter()
                    .find(|(_, c)| **c == id)
                    .map(|(d, _)| d.clone())
                else {
                    return;
                };
                match b {
                    1 => self.open_drive(c, &drive),
                    2 => self.eject(c, drive),
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        const G: u64 = GIB;
        assert_eq!(duration(65 * 60_000), "1 h 5 min");
        assert_eq!(duration(100), "1 s");
        assert_eq!(duration(40_000), "40 s");
        assert_eq!(duration(3_600_000), "1 h");
        assert_eq!(disk_text(9 * G, 500 * G), "9.0 GB free · 1 %");
        assert_eq!(disk_text(13 * G, 500 * G), "13 GB free · 2 %");
        assert_eq!(drive_size(32_000_000_000), "29.8 GB");
        assert_eq!(drive_size(500 << 20), "500 MB");
        assert_eq!(drive_size(200 * G), "200 GB");
        assert_eq!(super::super::view::count_text(100), "99+");
    }
}
