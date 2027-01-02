//! The phone receive link's `Inbox` (`transfer.md` H.7 to H.10): joins `holm-net::phone` to the rules of
//! `holm-social::beam::phone` (`Batches`, `Yes`) and saves each upload by R.6 and R.7 on its own. The question itself
//! (card, chime, 60 s) is the Desk's; this side only blocks on its answer.
// shortcut: the app has no Beam worker yet (findings-pkg-2-5.md); until it does, only the tests use this module.
#![cfg_attr(not(test), allow(dead_code))]

use holm_base::json::{self, Record, Source, Value, kind};
use holm_net::beam::{phone_helper, phone_keep};
use holm_net::phone::Inbox;
use holm_social::beam::phone::{
    AskRefusal, Batch, BatchState, Batches, UploadRefusal, Yes, device_name,
};
use holm_wire::transfer::safe_name;
use std::collections::HashMap;
use std::io::Write;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// The user's answer to the H.8 question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    /// The phone left the page before the answer (`Left`): withdrawn.
    Left,
}

/// Free bytes of a folder; `None` if unknown.
pub type Free = dyn Fn(&Path) -> Option<u64> + Send + Sync;

/// Asks the question: device name, the batch, and `left()` (true once the phone closed `/ask`). Blocks.
pub type Ask = dyn Fn(&str, &Batch, &dyn Fn() -> bool) -> Answer + Send + Sync;

#[derive(Default)]
struct State {
    batches: Batches,
    yeses: HashMap<(IpAddr, u64), Yes>,
    helpers: HashMap<(IpAddr, u64, usize), PathBuf>,
}

pub struct PhoneInbox {
    state: Mutex<State>,
    /// H.8: one question at a time in the whole link.
    turn: Mutex<()>,
    ask: Box<Ask>,
    /// Downloads, asked before the link opened (H.1).
    folder: PathBuf,
    /// The link's `Partial` token (12 hex digits).
    token: String,
    linux: bool,
    /// Free bytes of a folder; `None` if unknown (then no 507 before writing).
    free: Box<Free>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// H.7 body `{ count, total, names }`; names cleaned as uploads are (H.9).
fn read_batch(body: &[u8]) -> Option<Batch> {
    let node = json::parse(body, Source::Network).ok()?;
    let mut r = Record::root(&node).ok()??;
    let count = u64::try_from(r.get("count", kind::int64)?).ok()?;
    let total = u64::try_from(r.get("total", kind::int64)?).ok()?;
    let names = r.get("names", |n| match &n.value {
        Value::List(v) => v
            .iter()
            .map(|x| kind::text(x).map(|t| safe_name(t.as_deref())))
            .collect(),
        _ => Err(json::Refused),
    })?;
    Some(Batch {
        count,
        total,
        names,
    })
}

impl PhoneInbox {
    pub fn new(
        folder: PathBuf,
        token: String,
        linux: bool,
        ask: Box<Ask>,
        free: Box<Free>,
    ) -> PhoneInbox {
        PhoneInbox {
            state: Mutex::default(),
            turn: Mutex::new(()),
            ask,
            folder,
            token,
            linux,
            free,
        }
    }

    fn room_for(&self, bytes: u64) -> bool {
        (self.free)(&self.folder).is_none_or(|f| f >= bytes)
    }
}

impl Inbox for PhoneInbox {
    fn ask(
        &self,
        ip: IpAddr,
        agent: &str,
        body: &[u8],
        left: &dyn Fn() -> bool,
    ) -> Result<u64, u16> {
        let batch = read_batch(body).ok_or(403u16)?;
        let n = lock(&self.state)
            .batches
            .ask(&ip.to_string(), batch.clone())
            .map_err(|e| match e {
                AskRefusal::TooBig | AskRefusal::Repeated => 403u16,
                AskRefusal::Busy => 429,
            })?;
        let end = |s: BatchState| lock(&self.state).batches.set(n, s);
        // R.5 as H.10 asks: free space before the yes.
        if !self.room_for(batch.total) {
            end(BatchState::Failed);
            return Err(507);
        }
        let answer = {
            let _turn = lock(&self.turn);
            if left() {
                Answer::Left
            } else {
                (self.ask)(&device_name(agent), &batch, left)
            }
        };
        match answer {
            Answer::Yes => {
                let mut st = lock(&self.state);
                st.batches.set(n, BatchState::Accepted);
                st.yeses
                    .insert((ip, n as u64), Yes::new(&batch, self.linux));
                Ok(n as u64)
            }
            Answer::No => {
                end(BatchState::Declined);
                Err(403)
            }
            Answer::Left => {
                end(BatchState::Failed);
                Err(403)
            }
        }
    }

    fn start(
        &self,
        ip: IpAddr,
        batch: u64,
        index: usize,
        name: &str,
        len: u64,
    ) -> Result<Box<dyn Write + Send>, u16> {
        let clean = safe_name(Some(name));
        let mut st = lock(&self.state);
        if st.helpers.contains_key(&(ip, batch, index)) {
            return Err(403); // the same upload running twice
        }
        let yes = st.yeses.get_mut(&(ip, batch)).ok_or(403u16)?;
        if !self.room_for(len) {
            return Err(507);
        }
        // the helper first: a refused upload takes nothing from the yes (H.9)
        let (path, file) =
            phone_helper(&self.folder, &self.token, index, name).map_err(|_| 403u16)?;
        if let Err(e) = yes.take(&clean, len) {
            let _ = std::fs::remove_file(&path);
            return Err(match e {
                UploadRefusal::NotAccepted | UploadRefusal::Ended => 403,
            });
        }
        st.helpers.insert((ip, batch, index), path);
        Ok(Box::new(file))
    }

    fn end(&self, ip: IpAddr, batch: u64, index: usize, name: &str, len: u64, saved: bool) -> bool {
        let clean = safe_name(Some(name));
        let mut st = lock(&self.state);
        let Some(helper) = st.helpers.remove(&(ip, batch, index)) else {
            return false;
        };
        let kept = if saved {
            phone_keep(&helper, name, &self.folder, &self.token, self.linux).is_some()
        } else {
            let _ = std::fs::remove_file(&helper);
            false
        };
        if let Some(y) = st.yeses.get_mut(&(ip, batch)) {
            y.ended(&clean, len, kept);
            if y.used_up() {
                st.batches.set(batch as usize, BatchState::Done);
            }
        }
        kept
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::net::Ipv4Addr;
    use std::sync::Arc;

    fn temp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("holm-inbox-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn inbox(folder: &Path, answer: Answer, free: Option<u64>) -> PhoneInbox {
        PhoneInbox::new(
            folder.into(),
            "0123456789ab".into(),
            cfg!(target_os = "linux"),
            Box::new(move |_, _, _| answer),
            Box::new(move |_| free),
        )
    }

    const IP: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20));
    const BODY: &[u8] = br#"{"count":2,"total":10,"names":["a.jpg","b.jpg"]}"#;

    fn upload(
        i: &PhoneInbox,
        batch: u64,
        index: usize,
        name: &str,
        bytes: &[u8],
    ) -> Result<bool, u16> {
        let mut w = i.start(IP, batch, index, name, bytes.len() as u64)?;
        w.write_all(bytes).unwrap();
        drop(w);
        Ok(i.end(IP, batch, index, name, bytes.len() as u64, true))
    }

    #[test]
    fn yes_saves_each_file_under_a_free_name() {
        let d = temp("yes");
        fs::write(d.join("a.jpg"), b"mine").unwrap();
        let i = inbox(&d, Answer::Yes, None);
        let b = i.ask(IP, "iPhone", BODY, &|| false).unwrap();
        assert_eq!(upload(&i, b, 0, "a.jpg", b"aaaaa"), Ok(true));
        assert_eq!(
            fs::read(d.join("a.jpg")).unwrap(),
            b"mine",
            "never replaced"
        );
        assert_eq!(fs::read(d.join("a (1).jpg")).unwrap(), b"aaaaa");
        assert_eq!(upload(&i, b, 1, "c.jpg", b"c"), Err(403), "another name");
        assert_eq!(
            upload(&i, b, 1, "b.jpg", b"bbbbbb"),
            Err(403),
            "longer than left"
        );
        assert_eq!(upload(&i, b, 1, "b.jpg", b"bbbbb"), Ok(true));
        assert_eq!(upload(&i, b, 2, "b.jpg", b""), Err(403), "used up");
        let left: Vec<_> = fs::read_dir(&d)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(left.is_empty(), "no helper stays");
    }

    #[test]
    fn a_failed_first_upload_ends_the_yes_and_leaves_nothing() {
        let d = temp("fail");
        let i = inbox(&d, Answer::Yes, None);
        let b = i.ask(IP, "", BODY, &|| false).unwrap();
        let mut w = i.start(IP, b, 0, "a.jpg", 5).unwrap();
        w.write_all(b"aa").unwrap();
        drop(w);
        assert!(!i.end(IP, b, 0, "a.jpg", 5, false));
        assert_eq!(fs::read_dir(&d).unwrap().count(), 0);
        assert_eq!(upload(&i, b, 1, "b.jpg", b"b"), Err(403), "the yes ended");
    }

    #[test]
    fn no_left_busy_space_and_bad_bodies() {
        let d = temp("no");
        let i = inbox(&d, Answer::No, None);
        assert_eq!(i.ask(IP, "", BODY, &|| false), Err(403));
        assert_eq!(
            i.ask(IP, "", BODY, &|| false),
            Err(403),
            "repeat of a declined batch"
        );
        assert_eq!(i.start(IP, 0, 0, "a.jpg", 1).err(), Some(403), "no yes");
        assert_eq!(i.ask(IP, "", b"{", &|| false), Err(403));
        let big = br#"{"count":1001,"total":1,"names":["a"]}"#;
        assert_eq!(i.ask(IP, "", big, &|| false), Err(403));
        let i = inbox(&d, Answer::Yes, Some(9));
        assert_eq!(
            i.ask(IP, "", BODY, &|| false),
            Err(507),
            "R.5 before the yes"
        );
        let i = inbox(&d, Answer::Yes, None);
        assert_eq!(i.ask(IP, "", BODY, &|| true), Err(403), "left before asked");

        // a second /ask of a device while its first is open: 429
        let gate = Arc::new(Mutex::new(()));
        let held = lock(&gate);
        let g = gate.clone();
        let i = Arc::new(PhoneInbox::new(
            d.clone(),
            "0123456789ab".into(),
            false,
            Box::new(move |_, _, _| {
                drop(lock(&g));
                Answer::Yes
            }),
            Box::new(|_| None),
        ));
        let j = i.clone();
        let first = std::thread::spawn(move || j.ask(IP, "", BODY, &|| false));
        while lock(&i.state).batches.list.is_empty() {
            std::thread::yield_now();
        }
        let other = br#"{"count":1,"total":1,"names":["z"]}"#;
        assert_eq!(i.ask(IP, "", other, &|| false), Err(429));
        drop(held);
        assert!(first.join().unwrap().is_ok());
    }
}
