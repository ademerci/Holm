//! State table *Phone link* of `transfer.md` (H.1 to H.13, BEA-020, BEA-021, BEA-029): what the Desk decides about the
//! link. The server itself is `holm-net::phone`. Also the pure rules of a receive link: batches (H.8), a yes (H.9),
//! and the question's 60 s counted only while visible.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Closed,
    Open,
    Draining,
    Delivered,
}

/// The columns of the table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// `private`: an adapter with a private IPv4 address exists (H.1).
    Open {
        private: bool,
    },
    /// A request was served (the first gives "Your phone is connected").
    Request,
    /// `name`, percent; sending or receiving by the link's direction.
    Progress(String, u8),
    AllDelivered,
    Done,
    /// `PhoneSoft` (10 min); `running`: a download or an accepted batch still runs.
    Soft {
        running: bool,
    },
    /// `PhoneHard` (30 min).
    Hard,
    /// `PhoneDelivered` (15 s after all delivered).
    DeliveredTimer,
    NewLinkOrBeamOff,
    /// The phone left the page.
    Left,
    /// A receive link saved its first file.
    Arrived,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    Listen,
    /// `Phone(Close)`; a ZIP made for the link is deleted by the caller.
    Close,
    /// Arm `PhoneDelivered`, 15 s.
    ArmDelivered,
    WithdrawQuestion,
    /// Status line of the phone view.
    Status(String),
    /// A short message on the notch.
    Say(String),
}

pub const SOFT_S: i64 = 10 * 60;
pub const HARD_S: i64 = 30 * 60;
pub const DELIVERED_S: i64 = 15;

#[derive(Clone, Debug)]
pub struct Link {
    pub state: State,
    pub receive: bool,
    /// Files of a send link.
    pub files: usize,
    visited: bool,
    arrived: bool,
}

impl Link {
    pub fn new(receive: bool, files: usize) -> Link {
        Link {
            state: State::Closed,
            receive,
            files,
            visited: false,
            arrived: false,
        }
    }

    fn close(&mut self) {
        *self = Link::new(self.receive, self.files);
    }

    fn success(&self) -> String {
        if self.files == 1 {
            "Sent to your phone"
        } else {
            "All files are on your phone"
        }
        .to_string()
    }

    fn expired(&self) -> Vec<Out> {
        // H.11: a receive link on which nothing arrived closes without a message.
        if self.receive && !self.arrived {
            vec![Out::Close]
        } else {
            vec![
                Out::Close,
                Out::Say("The link for your phone expired".into()),
            ]
        }
    }

    pub fn on(&mut self, ev: Event) -> Vec<Out> {
        use Event as E;
        use State as S;
        match (self.state, ev) {
            (S::Closed, E::Open { private: true }) => {
                self.state = S::Open;
                vec![Out::Listen]
            }
            (S::Closed, E::Open { private: false }) => vec![Out::Say(
                "Connect to Wi-Fi first / Your phone needs the same network".into(),
            )],
            (S::Closed, _) => vec![],
            (_, E::Open { .. }) => vec![],
            (_, E::Done | E::NewLinkOrBeamOff) => {
                self.close();
                vec![Out::Close]
            }
            (S::Open, E::Request) if !self.visited => {
                self.visited = true;
                let t = if self.receive {
                    "Your phone is connected. Choose photos or files there."
                } else {
                    "Your phone is connected"
                };
                vec![Out::Status(t.into())]
            }
            (_, E::Request) => vec![],
            (_, E::Arrived) => {
                self.arrived = true;
                vec![]
            }
            (S::Open | S::Draining | S::Delivered, E::Progress(name, n)) => {
                let verb = if self.receive { "Receiving" } else { "Sending" };
                vec![Out::Status(format!("{verb} {name} · {n}%"))]
            }
            (S::Open | S::Draining, E::AllDelivered) => {
                self.state = S::Delivered;
                vec![Out::Status(self.success()), Out::ArmDelivered]
            }
            (S::Open, E::Soft { running: true }) => {
                self.state = S::Draining;
                vec![]
            }
            (S::Open, E::Soft { running: false }) | (S::Draining, E::Hard) => {
                let o = self.expired();
                self.close();
                o
            }
            (S::Delivered, E::Soft { .. } | E::DeliveredTimer) => {
                let s = self.success();
                self.close();
                vec![Out::Close, Out::Say(s)]
            }
            (S::Delivered, E::Hard) => {
                self.close();
                vec![Out::Close]
            }
            (S::Open | S::Draining, E::Left) => vec![Out::WithdrawQuestion],
            _ => vec![],
        }
    }

    /// Draining: new requests get 404, except uploads of an accepted batch.
    pub fn takes_new(&self, upload_of_accepted: bool) -> bool {
        match self.state {
            State::Open | State::Delivered => true,
            State::Draining => upload_of_accepted,
            State::Closed => false,
        }
    }
}

/// What the phone announced for a batch (H.7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch {
    pub count: u64,
    pub total: u64,
    /// Every name up to 32 files, else only the first.
    pub names: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchState {
    Asked,
    Accepted,
    Declined,
    Done,
    Failed,
}

/// Why `/ask` is refused without a question: 403 or 429 (H.7, H.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskRefusal {
    /// Over 1000 files or 100 GiB, or a repeat of a declined batch: 403.
    TooBig,
    Repeated,
    /// A device with one open or waiting, over 10 per device or 32 per link: 429.
    Busy,
}

pub const MAX_FILES: u64 = 1000;
pub const MAX_TOTAL: u64 = 100 << 30;

/// H.8: the batches of one receive link.
#[derive(Clone, Debug, Default)]
pub struct Batches {
    pub list: Vec<(String, Batch, BatchState)>,
}

impl Batches {
    /// A new `/ask` of `device` (its address). Ok: the batch's number.
    pub fn ask(&mut self, device: &str, b: Batch) -> Result<usize, AskRefusal> {
        if b.count > MAX_FILES || b.total > MAX_TOTAL {
            return Err(AskRefusal::TooBig);
        }
        let mine = || self.list.iter().filter(|(d, _, _)| d == device);
        if mine().any(|(_, _, s)| *s == BatchState::Asked) {
            return Err(AskRefusal::Busy);
        }
        if mine().any(|(_, x, s)| *s == BatchState::Declined && *x == b) {
            return Err(AskRefusal::Repeated);
        }
        let counted = |s: &BatchState| matches!(s, BatchState::Asked | BatchState::Declined);
        if mine().filter(|(_, _, s)| counted(s)).count() >= 10
            || self.list.iter().filter(|(_, _, s)| counted(s)).count() >= 32
        {
            return Err(AskRefusal::Busy);
        }
        self.list.push((device.to_string(), b, BatchState::Asked));
        Ok(self.list.len() - 1)
    }

    pub fn set(&mut self, n: usize, s: BatchState) {
        if let Some(e) = self.list.get_mut(n) {
            e.2 = s;
        }
    }
}

/// Why an upload is refused (H.9): 403 "Not accepted on the computer".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadRefusal {
    NotAccepted,
    /// The yes has ended or is used up.
    Ended,
}

/// H.9: a yes for one device's address and one batch.
#[derive(Clone, Debug)]
pub struct Yes {
    pub files_left: u64,
    pub bytes_left: u64,
    names: Vec<String>,
    linux: bool,
    first_ending: Option<Option<String>>,
    first_saved: bool,
    ended: bool,
}

/// Endings that are refused after the first unless the first had the same one (a "dangerous" file; `storage.md` S11
/// decides the real list when saving, this is the upload gate only).
const RISKY: [&str; 12] = [
    "exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "js", "lnk", "sh", "desktop",
];

fn ending(name: &str) -> Option<String> {
    let (stem, e) = name.rsplit_once('.')?;
    (!stem.is_empty() && !e.is_empty()).then(|| e.to_lowercase())
}

impl Yes {
    pub fn new(b: &Batch, linux: bool) -> Yes {
        Yes {
            files_left: b.count,
            bytes_left: b.total,
            names: if b.count <= 32 {
                b.names.clone()
            } else {
                vec![]
            },
            linux,
            first_ending: None,
            first_saved: false,
            ended: false,
        }
    }

    fn same(&self, a: &str, b: &str) -> bool {
        if self.linux {
            a == b
        } else {
            a.to_lowercase() == b.to_lowercase()
        }
    }

    /// An upload of `name` with `len` bytes starts. Ok: it took one file and its length from the yes.
    pub fn take(&mut self, name: &str, len: u64) -> Result<(), UploadRefusal> {
        if self.ended || self.files_left == 0 {
            return Err(UploadRefusal::Ended);
        }
        if len > self.bytes_left {
            return Err(UploadRefusal::NotAccepted);
        }
        if !self.names.is_empty() && !self.names.iter().any(|n| self.same(n, name)) {
            return Err(UploadRefusal::NotAccepted);
        }
        let e = ending(name);
        let risky = e.as_deref().is_none_or(|e| RISKY.contains(&e));
        match &self.first_ending {
            None => self.first_ending = Some(e),
            Some(first) if risky && *first != e => return Err(UploadRefusal::NotAccepted),
            Some(_) => {}
        }
        self.files_left -= 1;
        self.bytes_left -= len;
        if !self.names.is_empty()
            && let Some(i) = self
                .names
                .iter()
                .position(|n| n == name || (!self.linux && n.to_lowercase() == name.to_lowercase()))
        {
            self.names.remove(i);
        }
        Ok(())
    }

    /// The upload ended; `saved` or not. The first not saved ends the yes; a later one gives its count and bytes back.
    pub fn ended(&mut self, name: &str, len: u64, saved: bool) {
        if saved {
            self.first_saved = true;
            return;
        }
        if !self.first_saved {
            self.ended = true;
            return;
        }
        self.files_left += 1;
        self.bytes_left += len;
        if self.names.len() < 32 && !self.names.is_empty() {
            self.names.push(name.to_string());
        }
    }

    pub fn used_up(&self) -> bool {
        self.ended || self.files_left == 0
    }
}

/// H.8: the question's 60 s, counted only while the card is visible.
#[derive(Clone, Debug)]
pub struct QuestionClock {
    left_ms: i64,
    since: Option<i64>,
}

impl Default for QuestionClock {
    fn default() -> Self {
        QuestionClock {
            left_ms: 60_000,
            since: None,
        }
    }
}

impl QuestionClock {
    /// `CardVisible(v)` at `now_ms`. Returns the time to arm `PhoneQuestion` with, when it becomes visible.
    pub fn visible(&mut self, v: bool, now_ms: i64) -> Option<i64> {
        match (v, self.since) {
            (true, None) => {
                self.since = Some(now_ms);
                Some(self.left_ms)
            }
            (false, Some(s)) => {
                self.left_ms = (self.left_ms - (now_ms - s)).max(0);
                self.since = None;
                None
            }
            _ => None,
        }
    }
}

/// H.8: the device name from `User-Agent`, first match of BEA-021's list.
pub fn device_name(agent: &str) -> String {
    let a = agent.to_lowercase();
    if a.contains("iphone") {
        return "iPhone".into();
    }
    if a.contains("ipad") {
        return "iPad".into();
    }
    if a.contains("android") {
        let kind = if a.contains("mobile") {
            "Android phone"
        } else {
            "Android tablet"
        };
        return match android_model(agent) {
            Some(m) => format!("{kind} ({m})"),
            None => kind.into(),
        };
    }
    if a.contains("macintosh") || a.contains("mac os x") {
        "A Mac"
    } else if a.contains("windows") {
        "A Windows PC"
    } else if a.contains("linux") || a.contains("x11") || a.contains("cros") {
        "A computer"
    } else {
        "A phone"
    }
    .into()
}

/// The part after `Android x;` up to `)` or ` Build`, at most 24 safe characters; reduced agents say only `K`.
fn android_model(agent: &str) -> Option<String> {
    let i = agent.find("Android")?;
    let rest = &agent[i..];
    let rest = &rest[rest.find(';')? + 1..];
    let end = rest.find([')', ';']).unwrap_or(rest.len());
    let m = rest[..end].split(" Build").next()?.trim();
    let safe = m
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || " -_.".contains(c));
    (safe && !m.is_empty() && m != "K" && m.chars().count() <= 24).then(|| m.to_string())
}

/// How many batches each device asked (for tests and the Hub's view).
pub fn per_device(b: &Batches) -> HashMap<&str, usize> {
    let mut m = HashMap::new();
    for (d, _, _) in &b.list {
        *m.entry(d.as_str()).or_insert(0) += 1;
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(receive: bool, files: usize) -> Link {
        let mut l = Link::new(receive, files);
        assert_eq!(l.on(Event::Open { private: true }), vec![Out::Listen]);
        l
    }

    #[test]
    fn no_private_network() {
        let mut l = Link::new(false, 1);
        let o = l.on(Event::Open { private: false });
        assert!(matches!(&o[0], Out::Say(s) if s.starts_with("Connect to Wi-Fi first")));
        assert_eq!(l.state, State::Closed);
    }

    #[test]
    fn two_files_delivered_then_closed_after_15s() {
        let mut l = open(false, 2);
        assert_eq!(
            l.on(Event::Request),
            vec![Out::Status("Your phone is connected".into())]
        );
        assert_eq!(l.on(Event::Request), vec![]);
        let o = l.on(Event::AllDelivered);
        assert_eq!(
            o,
            vec![
                Out::Status("All files are on your phone".into()),
                Out::ArmDelivered
            ]
        );
        let o = l.on(Event::DeliveredTimer);
        assert_eq!(
            o,
            vec![Out::Close, Out::Say("All files are on your phone".into())]
        );
        assert_eq!(l.state, State::Closed);
    }

    #[test]
    fn soft_end_drains_a_running_download() {
        let mut l = open(false, 1);
        assert_eq!(l.on(Event::Soft { running: true }), vec![]);
        assert_eq!(l.state, State::Draining);
        assert!(!l.takes_new(false));
        assert!(l.takes_new(true));
        assert_eq!(
            l.on(Event::AllDelivered)[0],
            Out::Status("Sent to your phone".into())
        );
        assert_eq!(l.state, State::Delivered);
    }

    #[test]
    fn soft_end_without_download_expires() {
        let mut l = open(false, 1);
        let o = l.on(Event::Soft { running: false });
        assert_eq!(
            o,
            vec![
                Out::Close,
                Out::Say("The link for your phone expired".into())
            ]
        );
    }

    #[test]
    fn hard_end_while_draining() {
        let mut l = open(false, 3);
        l.on(Event::Soft { running: true });
        assert_eq!(
            l.on(Event::Hard)[1],
            Out::Say("The link for your phone expired".into())
        );
        assert_eq!(l.state, State::Closed);
    }

    #[test]
    fn receive_link_with_nothing_closes_quietly() {
        let mut l = open(true, 0);
        assert_eq!(l.on(Event::Soft { running: false }), vec![Out::Close]);
        let mut l = open(true, 0);
        l.on(Event::Arrived);
        assert_eq!(l.on(Event::Soft { running: false }).len(), 2);
    }

    #[test]
    fn done_and_beam_off_say_nothing() {
        let mut l = open(false, 1);
        assert_eq!(l.on(Event::Done), vec![Out::Close]);
        let mut l = open(false, 1);
        assert_eq!(l.on(Event::NewLinkOrBeamOff), vec![Out::Close]);
        assert_eq!(l.on(Event::NewLinkOrBeamOff), vec![]);
    }

    #[test]
    fn progress_and_left() {
        let mut l = open(true, 0);
        assert_eq!(
            l.on(Event::Progress("a.jpg".into(), 40)),
            vec![Out::Status("Receiving a.jpg · 40%".into())]
        );
        assert_eq!(l.on(Event::Left), vec![Out::WithdrawQuestion]);
    }

    fn batch(count: u64, total: u64, names: &[&str]) -> Batch {
        Batch {
            count,
            total,
            names: names.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn batch_limits() {
        let mut b = Batches::default();
        assert_eq!(b.ask("a", batch(1001, 1, &["x"])), Err(AskRefusal::TooBig));
        assert_eq!(
            b.ask("a", batch(1, MAX_TOTAL + 1, &["x"])),
            Err(AskRefusal::TooBig)
        );
        let n = b.ask("a", batch(1, 10, &["x"])).unwrap();
        assert_eq!(b.ask("a", batch(1, 10, &["y"])), Err(AskRefusal::Busy));
        assert!(b.ask("b", batch(1, 10, &["y"])).is_ok());
        b.set(n, BatchState::Declined);
        assert_eq!(b.ask("a", batch(1, 10, &["x"])), Err(AskRefusal::Repeated));
        for i in 0..9 {
            let n = b.ask("a", batch(1, i, &["z"])).unwrap();
            b.set(n, BatchState::Declined);
        }
        assert_eq!(b.ask("a", batch(2, 2, &["w"])), Err(AskRefusal::Busy));
        assert_eq!(per_device(&b)["a"], 10);
    }

    #[test]
    fn yes_counts_bytes_and_names() {
        let b = batch(2, 10, &["a.jpg", "b.jpg"]);
        let mut y = Yes::new(&b, true);
        assert_eq!(y.take("a.jpg", 11), Err(UploadRefusal::NotAccepted));
        assert_eq!(y.take("c.jpg", 1), Err(UploadRefusal::NotAccepted));
        assert_eq!(y.take("A.jpg", 1), Err(UploadRefusal::NotAccepted)); // exact on Linux
        y.take("a.jpg", 10).unwrap();
        y.ended("a.jpg", 10, true);
        assert_eq!(y.take("b.jpg", 1), Err(UploadRefusal::NotAccepted)); // no bytes left
        let mut w = Yes::new(&b, false);
        w.take("A.JPG", 5).unwrap();
        w.ended("A.JPG", 5, true);
        w.take("b.jpg", 5).unwrap();
        assert!(w.used_up());
        assert_eq!(w.take("a.jpg", 0), Err(UploadRefusal::Ended));
    }

    #[test]
    fn first_failure_ends_yes_later_gives_back() {
        let b = batch(3, 30, &["a.txt", "b.txt", "c.txt"]);
        let mut y = Yes::new(&b, true);
        y.take("a.txt", 10).unwrap();
        y.ended("a.txt", 10, false);
        assert_eq!(y.take("b.txt", 10), Err(UploadRefusal::Ended));
        let mut y = Yes::new(&b, true);
        y.take("a.txt", 10).unwrap();
        y.ended("a.txt", 10, true);
        y.take("b.txt", 10).unwrap();
        y.ended("b.txt", 10, false);
        assert_eq!((y.files_left, y.bytes_left), (2, 20));
        y.take("b.txt", 10).unwrap();
    }

    #[test]
    fn risky_second_file_refused() {
        let b = batch(2, 20, &["a.jpg", "evil.exe"]);
        let mut y = Yes::new(&b, true);
        y.take("a.jpg", 1).unwrap();
        assert_eq!(y.take("evil.exe", 1), Err(UploadRefusal::NotAccepted));
        let b = batch(2, 20, &["a.exe", "b.exe"]);
        let mut y = Yes::new(&b, true);
        y.take("a.exe", 1).unwrap();
        y.take("b.exe", 1).unwrap();
    }

    #[test]
    fn question_counts_only_visible_time() {
        let mut q = QuestionClock::default();
        assert_eq!(q.visible(true, 0), Some(60_000));
        assert_eq!(q.visible(false, 20_000), None);
        assert_eq!(q.visible(false, 30_000), None);
        assert_eq!(q.visible(true, 90_000), Some(40_000));
    }

    #[test]
    fn device_names() {
        assert_eq!(
            device_name("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0)"),
            "iPhone"
        );
        assert_eq!(
            device_name("Mozilla/5.0 (Linux; Android 14; SM-S911B) AppleWebKit Mobile Safari"),
            "Android phone (SM-S911B)"
        );
        assert_eq!(
            device_name("Mozilla/5.0 (Linux; Android 10; K) Mobile"),
            "Android phone"
        );
        assert_eq!(
            device_name("Mozilla/5.0 (Linux; Android 13; <b>x</b>)"),
            "Android tablet"
        );
        assert_eq!(device_name("Mozilla/5.0 (Windows NT 10.0)"), "A Windows PC");
        assert_eq!(device_name(""), "A phone");
    }
}
