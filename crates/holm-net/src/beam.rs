//! The Beam Session of `transfer.md` (part *Session*): the transit meeter's one try (M.3, `formats-channel.md` 5),
//! and the conversation of `formats-transfer.md` 4 for both roles over an encrypted channel. Time limits are the
//! caller's socket timeouts (30 s per message after a yes, 10 s for the Offer).

use crate::dialler::{self, Connection, DialError, Dialler, Service};
use holm_wire::transfer::{
    ANSWER, AnswerReader, CANCELLED, Channel, DATA, DONE, MAX_PIECE, OFFER, Offer, RECEIVED,
    free_name, greeting, read_answer, read_offer, safe_name, safe_text_name, write_offer,
};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// One try on the transit relay: greeting, then the answer up to LF. `true` is `ok` (met).
pub fn meet<S: Read + Write>(s: &mut S, token: &[u8; 32], side: &[u8; 8]) -> bool {
    meet_until(s, token, side, &|| true)
}

/// `meet`, but a read that times out asks `stop` and goes on unless it says so.
fn meet_until<S: Read + Write>(
    s: &mut S,
    token: &[u8; 32],
    side: &[u8; 8],
    stop: &dyn Fn() -> bool,
) -> bool {
    if s.write_all(&greeting(token, side))
        .and_then(|_| s.flush())
        .is_err()
    {
        return false;
    }
    let mut answer = AnswerReader::default();
    let mut b = [0u8; 1];
    loop {
        match s.read(&mut b) {
            Ok(1) => {
                if let Some(met) = answer.push(b[0]) {
                    return met;
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) && !stop() => {}
            _ => return false,
        }
    }
}

/// How a transfer ended, for either side.
#[derive(Debug, PartialEq, Eq)]
pub enum End {
    /// Sender: `05` came. Receiver: every file has its name (`saved`, in offer order), or the text in memory.
    Sent,
    Received {
        saved: Vec<PathBuf>,
        text: Option<Vec<u8>>,
    },
    Declined,
    /// `06` from the sender.
    SenderCancelled,
    /// Receiver: the Offer failed 4.4; closed without an Answer.
    BadOffer,
    /// Sender: file `index` ended early; closed without a message.
    FileShort(usize),
    /// Any wrong message, a closed connection or a file system failure (`HM-R03`, `HM-F01`).
    Failed,
}

/// Sender side of 4.2 from the Offer on. `files` are read from their start, exactly the offered sizes.
pub fn send<R: Read, W: Write>(
    ch: &Channel<R, W>,
    offer: &Offer,
    files: &mut [&mut dyn Read],
) -> End {
    let Ok(m) = write_offer(offer) else {
        return End::Failed;
    };
    if ch.send(&m).is_err() {
        return End::Failed;
    }
    match ch.receive().ok().as_deref().map(read_answer) {
        Some(Some(true)) => {}
        Some(Some(false)) => return End::Declined,
        _ => return End::Failed,
    }
    let mut buf = vec![0u8; MAX_PIECE + 1];
    for (i, (f, file)) in offer.files.iter().zip(files.iter_mut()).enumerate() {
        let mut left = f.size as u64;
        while left > 0 {
            let want = left.min(MAX_PIECE as u64) as usize;
            buf[0] = DATA;
            if file.read_exact(&mut buf[1..=want]).is_err() {
                return End::FileShort(i);
            }
            if ch.send(&buf[..=want]).is_err() {
                return End::Failed;
            }
            left -= want as u64;
        }
    }
    if ch.send(&[DONE]).is_err() {
        return End::Failed;
    }
    match ch.receive() {
        Ok(m) if m == [RECEIVED] => End::Sent,
        _ => End::Failed,
    }
}

/// Where and how the receiver saves (`transfer.md` R.5 to R.7).
pub struct Target<'a> {
    pub folder: &'a Path,
    /// The `Partial` token, 12 hex digits.
    pub token: &'a str,
    /// A text offer stays in memory (`BeamText` on).
    pub text_to_memory: bool,
    pub linux: bool,
}

fn helper_name(index: usize, safe: &str, token: &str) -> String {
    let tail = format!(".{token}.tmp");
    let mut name = format!("{index}-{safe}");
    while name.len() + tail.len() > 255 {
        name.pop();
    }
    name + &tail
}

fn create_helper(path: &Path) -> io::Result<File> {
    let f = OpenOptions::new().write(true).create_new(true).open(path)?;
    #[cfg(windows)]
    {
        // formats-transfer.md 4.5: a drive without the mark keeps the file.
        let mut mark = path.as_os_str().to_owned();
        mark.push(":Zone.Identifier");
        let _ = fs::write(mark, b"[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    Ok(f)
}

/// R.7: each helper gets a free name without ever replacing a file.
fn name_files(helpers: &[PathBuf], names: &[String], t: &Target) -> Option<Vec<PathBuf>> {
    let mut saved = Vec::new();
    let mut hex = || {
        holm_wire::transfer::random_bytes::<4>()
            .map(|b| b.iter().map(|x| format!("{x:02x}")).collect())
            .unwrap_or_default()
    };
    for (h, n) in helpers.iter().zip(names) {
        let taken = |c: &str| fs::symlink_metadata(t.folder.join(c)).is_ok();
        let done = (|| {
            for _ in 0..4 {
                let name = free_name(n, &taken, &mut hex, t.linux)?;
                let to = t.folder.join(&name);
                if fs::hard_link(h, &to).is_ok() {
                    let _ = fs::remove_file(h);
                    return Some(to);
                }
                if OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&to)
                    .is_ok()
                {
                    if fs::rename(h, &to).is_ok() {
                        return Some(to);
                    }
                    let _ = fs::remove_file(&to);
                    return None;
                }
            }
            None
        })();
        match done {
            Some(p) => saved.push(p),
            None => {
                for p in &saved {
                    let _ = fs::remove_file(p);
                }
                return None;
            }
        }
    }
    Some(saved)
}

/// H.10 (R.6 for one phone upload): checks Downloads (no link, a file can be created) and creates the helper file of
/// upload `index` named `name` (cleaned by transfer 3.1). Returns its path and the file to write.
pub fn phone_helper(
    folder: &Path,
    token: &str,
    index: usize,
    name: &str,
) -> io::Result<(PathBuf, File)> {
    if !folder_ok(folder, token) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let path = folder.join(helper_name(index, &safe_name(Some(name)), token));
    create_helper(&path).map(|f| (path, f))
}

/// H.10 (R.7 for one phone upload): the helper gets its free name, never replacing a file. `None`: nothing of it
/// stays (the helper is deleted).
pub fn phone_keep(
    helper: &Path,
    name: &str,
    folder: &Path,
    token: &str,
    linux: bool,
) -> Option<PathBuf> {
    let t = Target {
        folder,
        token,
        text_to_memory: false,
        linux,
    };
    let kept =
        name_files(&[helper.to_path_buf()], &[safe_name(Some(name))], &t).and_then(|mut v| v.pop());
    if kept.is_none() {
        let _ = fs::remove_file(helper);
    }
    kept
}

fn folder_ok(folder: &Path, token: &str) -> bool {
    let is_link = fs::symlink_metadata(folder)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(true);
    let probe = folder.join(format!("probe.{token}.tmp"));
    !is_link && create_helper(&probe).is_ok() && fs::remove_file(&probe).is_ok()
}

/// Receiver side of 4.2 from the first message on. `decide` is the question (or the automatic yes); it gets the
/// checked Offer. Nothing of a batch stays unless it ends `Received`.
pub fn receive<R: Read, W: Write>(
    ch: &Channel<R, W>,
    t: &Target,
    decide: impl FnOnce(&Offer) -> bool,
) -> End {
    let Some(offer) = ch
        .receive()
        .ok()
        .filter(|m| m.first() == Some(&OFFER))
        .and_then(|m| read_offer(&m))
    else {
        return End::BadOffer;
    };
    let yes = decide(&offer);
    let memory = offer.text && t.text_to_memory;
    if !yes || (!memory && !folder_ok(t.folder, t.token)) {
        let _ = ch.send(&[ANSWER, 0]);
        return if yes { End::Failed } else { End::Declined };
    }
    if ch.send(&[ANSWER, 1]).is_err() {
        return End::Failed;
    }
    let names: Vec<String> = offer
        .files
        .iter()
        .map(|f| {
            if offer.text {
                safe_text_name(f.name.as_deref())
            } else {
                safe_name(f.name.as_deref())
            }
        })
        .collect();
    let mut helpers: Vec<PathBuf> = Vec::new();
    let mut memory_text = Vec::new();
    let end = (|| {
        for (i, f) in offer.files.iter().enumerate() {
            let mut out: Option<File> = None;
            if !memory {
                let p = t.folder.join(helper_name(i, &names[i], t.token));
                out = Some(create_helper(&p).map_err(|_| End::Failed)?);
                helpers.push(p);
            }
            let mut left = f.size as u64;
            while left > 0 {
                let m = ch.receive().map_err(|_| End::Failed)?;
                if m == [CANCELLED] {
                    return Err(End::SenderCancelled);
                }
                if m.len() < 2 || m[0] != DATA || (m.len() - 1) as u64 > left {
                    return Err(End::Failed);
                }
                match &mut out {
                    Some(o) => o.write_all(&m[1..]).map_err(|_| End::Failed)?,
                    None => memory_text.extend_from_slice(&m[1..]),
                }
                left -= (m.len() - 1) as u64;
            }
        }
        match ch.receive().map_err(|_| End::Failed)?.as_slice() {
            [DONE] => Ok(()),
            [CANCELLED] => Err(End::SenderCancelled),
            _ => Err(End::Failed),
        }
    })();
    if let Err(e) = end {
        for h in &helpers {
            let _ = fs::remove_file(h);
        }
        return e;
    }
    let (saved, text) = if memory {
        (Vec::new(), Some(memory_text))
    } else {
        match name_files(&helpers, &names, t) {
            Some(s) => (s, None),
            None => {
                for h in &helpers {
                    let _ = fs::remove_file(h);
                }
                return End::Failed;
            }
        }
    };
    let _ = ch.send(&[RECEIVED]);
    End::Received { saved, text }
}

/// R.9: at start, deletes the files in `folder` whose name ends in `.<token>.tmp`; links are not followed.
pub fn clean_partial(folder: &Path, token: &str) {
    let tail = format!(".{token}.tmp");
    let Ok(dir) = fs::read_dir(folder) else {
        return;
    };
    for e in dir.flatten() {
        if e.file_name().to_string_lossy().ends_with(&tail) {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// How the wait loop of M.4 to M.6 ended without a meeting.
#[derive(Debug, PartialEq, Eq)]
pub enum NotMet {
    /// M.6: the wait passed. `reached_relay`: some try got a TCP connection to the relay.
    NobodyCame {
        reached_relay: bool,
    },
    /// M.1: the dialler refused the address (`PermissionDenied`); not retried.
    NotAllowed,
    Cancelled,
}

/// A connection whose read timeout the meeter can set (M.5: it reads the relay's answer in short steps).
pub trait ReadTimeout {
    fn read_timeout(&self, t: Option<std::time::Duration>) -> io::Result<()>;
}

impl ReadTimeout for std::net::TcpStream {
    fn read_timeout(&self, t: Option<std::time::Duration>) -> io::Result<()> {
        self.set_read_timeout(t)
    }
}

impl ReadTimeout for Connection {
    fn read_timeout(&self, t: Option<std::time::Duration>) -> io::Result<()> {
        self.set_read_timeout(t)
    }
}

/// S.7 (*proposal*): a write that moves no byte this long ends the transfer as `HM-R03`. It is the socket's write
/// timeout, which restarts whenever a byte moves.
pub const WRITE_STALL: std::time::Duration = std::time::Duration::from_secs(90);

/// M.1 to M.3: `connect` for `meet_within` through the dialler, service `Transit` (default) or `OwnTransit` (a
/// `Relay` value). Each try dials with the deadline; a nudge or cancel during the dial sets the dial's own cancel
/// flag (M.5). The connection reads no later than the deadline and writes with `WRITE_STALL`. An address the dialler
/// refuses is `PermissionDenied` (M.1, not retried).
pub fn transit_connect<'a>(
    dialler: &'a Dialler,
    service: Service,
    target: dialler::Target,
    nudge: &'a std::sync::atomic::AtomicBool,
    cancel: &'a std::sync::atomic::AtomicBool,
) -> impl FnMut(std::time::Instant) -> io::Result<Connection> + 'a {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    move |end| {
        let stop = Arc::new(AtomicBool::new(false));
        let done = AtomicBool::new(false);
        let r = std::thread::scope(|sc| {
            sc.spawn(|| {
                while !done.load(SeqCst) {
                    if nudge.load(SeqCst) || cancel.load(SeqCst) {
                        stop.store(true, SeqCst);
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            });
            let r = dialler.dial(service, &target, Some(end), &stop);
            done.store(true, SeqCst);
            r
        });
        let c = r.map_err(|e| match e {
            DialError::NotListed
            | DialError::PrivateAddress
            | DialError::NotLocal
            | DialError::SwitchedOff
            | DialError::LiveInDevBuild => io::Error::from(io::ErrorKind::PermissionDenied),
            DialError::Cancelled => io::ErrorKind::Interrupted.into(),
            e => e.kind().unwrap_or(io::ErrorKind::Other).into(),
        })?;
        let left = end.saturating_duration_since(std::time::Instant::now());
        c.set_read_timeout(Some(left.max(std::time::Duration::from_millis(10))))?;
        c.set_write_timeout(Some(WRITE_STALL))?;
        Ok(c)
    }
}

/// M.4: pause after a failed try.
pub const RETRY: std::time::Duration = std::time::Duration::from_secs(3);

/// M.4 to M.6, M.10: tries `meet` over fresh connections, 3 s apart, until `ok` or the wait is over. `connect`
/// makes one connection (the dialler's `Transit` or `OwnTransit`, with read timeouts no later than the deadline it
/// gets). `used` is true when the secret is in the Desk's `used` set: nothing is dialled. A `nudge` (M.5) cuts the
/// pause short; `cancel` ends the loop between tries.
pub fn meet_within<S: Read + Write + ReadTimeout>(
    connect: &mut dyn FnMut(std::time::Instant) -> io::Result<S>,
    token: &[u8; 32],
    side: &[u8; 8],
    wait: std::time::Duration,
    used: bool,
    nudge: &std::sync::atomic::AtomicBool,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<S, NotMet> {
    use std::sync::atomic::Ordering::SeqCst;
    use std::time::{Duration, Instant};
    if used {
        return Err(NotMet::NobodyCame {
            reached_relay: true,
        });
    }
    let end = Instant::now() + wait;
    let mut reached_relay = false;
    loop {
        if cancel.load(SeqCst) {
            return Err(NotMet::Cancelled);
        }
        nudge.store(false, SeqCst);
        match connect(end) {
            Ok(mut s) => {
                reached_relay = true;
                // M.5: a nudge (or cancel) while the try is open ends it; the same side tries again at once. The
                // answer is read in short steps, as a shut socket does not wake a blocked read on every system.
                let _ = s.read_timeout(Some(Duration::from_millis(50)));
                let stop = || nudge.load(SeqCst) || cancel.load(SeqCst) || Instant::now() >= end;
                let met = meet_until(&mut s, token, side, &stop);
                let left = end.saturating_duration_since(Instant::now());
                let _ = s.read_timeout(Some(left.max(Duration::from_millis(10))));
                if met {
                    return Ok(s);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                return Err(NotMet::NotAllowed);
            }
            Err(_) => {}
        }
        let resume = Instant::now() + RETRY;
        while Instant::now() < resume && !nudge.load(SeqCst) && !cancel.load(SeqCst) {
            if Instant::now() >= end {
                return Err(NotMet::NobodyCame { reached_relay });
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if Instant::now() >= end {
            return Err(NotMet::NobodyCame { reached_relay });
        }
    }
}

/// Desk value `used` (`transfer.md` *Desk state*, `formats-channel.md` 7.5.3): secrets with which this run has
/// started to write a frame. Memory only, kept until Holm ends; Sessions look up before their first try (M.10) and
/// add before their first `send`.
#[derive(Debug, Default)]
pub struct Used(std::sync::Mutex<std::collections::HashSet<Vec<u8>>>);

impl Used {
    pub fn contains(&self, secret: &[u8]) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(secret)
    }

    pub fn add(&self, secret: &[u8]) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(secret.to_vec());
    }
}

/// M.7: after `ok` the receiver waits this long for the first message.
pub const FIRST_MESSAGE: std::time::Duration = std::time::Duration::from_secs(10);

/// M.4 to M.7 for a receiver: `meet_within`, then `first(conn, deadline)` must see the first message within
/// `FIRST_MESSAGE` (it may run past the wait). If not, the connection is shut and a new try starts inside the same
/// wait; a wait that has passed by then is `NobodyCame { reached_relay: true }`.
#[allow(clippy::too_many_arguments)]
pub fn meet_as_receiver<S: Read + Write + ReadTimeout>(
    connect: &mut dyn FnMut(std::time::Instant) -> io::Result<S>,
    token: &[u8; 32],
    side: &[u8; 8],
    wait: std::time::Duration,
    used: bool,
    nudge: &std::sync::atomic::AtomicBool,
    cancel: &std::sync::atomic::AtomicBool,
    first: &mut dyn FnMut(&mut S, std::time::Instant) -> bool,
) -> Result<S, NotMet> {
    use std::time::Instant;
    let end = Instant::now() + wait;
    let mut used = used;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let mut s = meet_within(connect, token, side, left, used, nudge, cancel)?;
        if first(&mut s, Instant::now() + FIRST_MESSAGE) {
            return Ok(s);
        }
        drop(s);
        if Instant::now() >= end {
            return Err(NotMet::NobodyCame {
                reached_relay: true,
            });
        }
        used = false;
    }
}
