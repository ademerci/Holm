//! K.6 to K.8 of `platform-linux.md`: reading and writing `CLIPBOARD` through Holm's own hidden window. Everything runs
//! on the system events thread; a read or a write waits for its answers there, and the events that arrive meanwhile
//! (Holm's own content asked for by itself, for example) go through `X::event` as usual.

use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use holm_base::msg::OpId;
use holm_platform::*;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::{X, atom};
use crate::pure::capture;

/// `decode_png(bytes)` given by the program (`crates.md` rule 5): width, height and top-down BGRA pixels.
pub type DecodePng = Arc<dyn Fn(&[u8]) -> Result<Picture, ()> + Send + Sync>;

/// *Limits*: text 1 MiB; a picture 32 MiB (its sides are checked on the PNG header).
const TEXT_LIMIT: usize = 1024 * 1024;
const PICTURE_LIMIT: usize = 32 * 1024 * 1024;
/// *Limits*: 2 s a step, 10 s all.
const STEP: Duration = Duration::from_secs(2);
const ALL: Duration = Duration::from_secs(10);
/// K.8: content larger than this goes by `INCR`; a piece fits one request without BIG-REQUESTS.
const PIECE: usize = 64 * 1024;

pub(super) struct Atoms {
    pub targets: Atom,
    timestamp: Atom,
    multiple: Atom,
    atom_pair: Atom,
    incr: Atom,
    utf8: Atom,
    text_plain: Atom,
    png: Atom,
    pub hint: Atom,
    /// The property on the hidden window that receives what is read.
    prop: Atom,
    /// A property written only to learn the server time (ICCCM).
    time: Atom,
}

impl Atoms {
    pub fn new(c: &RustConnection) -> Option<Atoms> {
        Some(Atoms {
            targets: atom(c, "TARGETS")?,
            timestamp: atom(c, "TIMESTAMP")?,
            multiple: atom(c, "MULTIPLE")?,
            atom_pair: atom(c, "ATOM_PAIR")?,
            incr: atom(c, "INCR")?,
            utf8: atom(c, "UTF8_STRING")?,
            text_plain: atom(c, "text/plain;charset=utf-8")?,
            png: atom(c, "image/png")?,
            hint: atom(c, "x-kde-passwordManagerHint")?,
            prop: atom(c, "HOLM_CLIPBOARD")?,
            time: atom(c, "HOLM_TIME")?,
        })
    }
}

/// The content Holm owns (K.8).
pub(super) struct Own {
    text: bool,
    bytes: Arc<Vec<u8>>,
    private: bool,
    time: u32,
}

/// An `INCR` answer on its way to another program (K.8).
pub(super) struct Out {
    window: Window,
    prop: Atom,
    ty: Atom,
    bytes: Arc<Vec<u8>>,
    at: usize,
}

/// Whether an `INCR` answer waits for this property's delete.
pub(super) fn sending(out: &[Out], w: Window, prop: Atom) -> bool {
    out.iter().any(|o| o.window == w && o.prop == prop)
}

/// What one conversion gave.
#[derive(Debug, PartialEq)]
pub(super) enum Got {
    Data(Atom, Vec<u8>),
    Refused,
    TooLarge,
    Silent,
}

impl X {
    /// Waits until `f` takes an event or `until` has passed; every other event is handled as usual.
    pub(super) fn wait_for<T>(
        &self,
        until: Instant,
        mut f: impl FnMut(&Event) -> Option<T>,
    ) -> Option<T> {
        let fd = self.conn.stream().as_raw_fd();
        loop {
            let _ = self.conn.flush();
            loop {
                match self.conn.poll_for_event() {
                    Ok(Some(e)) => match f(&e) {
                        Some(t) => return Some(t),
                        None => self.event(e),
                    },
                    Ok(None) => break,
                    Err(_) => return None,
                }
            }
            // Handling an event may have queued requests (an `INCR` piece): they go out before the wait.
            let _ = self.conn.flush();
            let left = until.checked_duration_since(Instant::now())?;
            if left.is_zero() {
                return None;
            }
            let mut p = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one valid pollfd for the connection's socket.
            unsafe { libc::poll(&mut p, 1, left.as_millis() as i32 + 1) };
        }
    }

    fn owner(&self) -> Option<Window> {
        let c = self.conn.get_selection_owner(self.atoms.clipboard).ok()?;
        Some(c.reply().ok()?.owner)
    }

    /// One conversion of `CLIPBOARD` to `target` into the hidden window, `INCR` included, at most `limit` bytes.
    fn convert(&self, target: Atom, limit: usize) -> Got {
        self.convert_sel(self.atoms.clipboard, target, limit)
    }

    /// The same for any selection (`XdndSelection` of K.9).
    pub(super) fn convert_sel(&self, sel: Atom, target: Atom, limit: usize) -> Got {
        let (c, a, w) = (&self.conn, &self.clip, self.hidden);
        let all = Instant::now() + ALL;
        // A piece of Holm's own answer left from a read that stopped must not land in this one.
        self.state.lock().unwrap().out.retain(|o| o.window != w);
        let _ = c.delete_property(w, a.prop);
        if c.convert_selection(w, sel, target, a.prop, x11rb::CURRENT_TIME)
            .is_err()
        {
            return Got::Refused;
        }
        let step = (Instant::now() + STEP).min(all);
        let Some(prop) = self.wait_for(step, |e| match e {
            Event::SelectionNotify(n) if n.requestor == w && n.selection == sel => Some(n.property),
            _ => None,
        }) else {
            self.log("clipboard-silent", -1);
            return Got::Silent;
        };
        if prop == x11rb::NONE {
            return Got::Refused;
        }
        let words = (limit as u32 / 4).saturating_add(1);
        let Some(r) = c
            .get_property(true, w, prop, AtomEnum::ANY, 0, words)
            .ok()
            .and_then(|r| r.reply().ok())
        else {
            return Got::Refused;
        };
        if r.type_ != a.incr {
            if r.bytes_after > 0 || r.value.len() > limit {
                return Got::TooLarge;
            }
            return Got::Data(r.type_, r.value);
        }
        // INCR: each piece is a new value of the property, an empty one ends it.
        let mut out = Vec::new();
        let mut ty = x11rb::NONE;
        loop {
            let step = (Instant::now() + STEP).min(all);
            let got = self.wait_for(step, |e| match e {
                Event::PropertyNotify(p)
                    if p.window == w && p.atom == a.prop && p.state == Property::NEW_VALUE =>
                {
                    Some(())
                }
                _ => None,
            });
            if got.is_none() {
                self.log("clipboard-silent", out.len() as i64);
                let _ = c.delete_property(w, a.prop);
                return Got::Silent;
            }
            let Some(r) = c
                .get_property(true, w, a.prop, AtomEnum::ANY, 0, words)
                .ok()
                .and_then(|r| r.reply().ok())
            else {
                return Got::Refused;
            };
            if r.value.is_empty() {
                return Got::Data(ty, out);
            }
            ty = r.type_;
            out.extend_from_slice(&r.value);
            if out.len() > limit || r.bytes_after > 0 {
                // The rest is not wanted; deleting the property is what the owner waits for, so it goes on and ends.
                return Got::TooLarge;
            }
        }
    }

    /// `TARGETS` of the owner, as atoms. `Ok(empty)` without an owner; `Err` when the owner refuses or is silent.
    fn targets(&self) -> Result<Vec<Atom>, Got> {
        if self.owner().is_none_or(|o| o == x11rb::NONE) {
            return Ok(Vec::new());
        }
        match self.convert(self.clip.targets, 64 * 1024) {
            Got::Data(_, v) => Ok(v
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| u32::from_ne_bytes(*b))
                .collect()),
            other => Err(other),
        }
    }

    /// K.7 `ReadClipboardFormats`.
    pub fn read_formats(&self, op: OpId) {
        let names = self.targets().ok().map(|t| {
            t.into_iter()
                .filter_map(|a| self.conn.get_atom_name(a).ok()?.reply().ok())
                .map(|r| String::from_utf8_lossy(&r.name).into_owned())
                .collect::<Vec<_>>()
        });
        // `can_include` is none on Linux.
        (self.send)(PlatformEvent::ClipboardFormats(
            op,
            names.map(|n| (n, false)),
        ));
    }

    /// K.7 `ReadClipboard`.
    pub fn read(&self, op: OpId, ask: ClipboardAsk) {
        let r = self.read_now(ask);
        (self.send)(PlatformEvent::ClipboardRead(op, r));
    }

    fn read_now(&self, ask: ClipboardAsk) -> ClipboardRead {
        let a = &self.clip;
        // `Picture` is the Windows snip read and is never sent on Linux.
        if ask == ClipboardAsk::Picture {
            return ClipboardRead::Nothing;
        }
        let t = match self.targets() {
            Ok(t) => t,
            Err(Got::Silent) => return ClipboardRead::Busy,
            Err(_) => return ClipboardRead::Nothing,
        };
        // TLA-017: private content is never read, except for a paste the user asked for.
        if ask == ClipboardAsk::TextOrPicture && t.contains(&a.hint) {
            return ClipboardRead::Nothing;
        }
        let string = u32::from(AtomEnum::STRING);
        if let Some(&text) = [a.utf8, a.text_plain, string]
            .iter()
            .find(|x| t.contains(x))
        {
            return match self.convert(text, TEXT_LIMIT) {
                Got::Data(_, v) if text == string => {
                    ClipboardRead::Text(v.iter().map(|&b| char::from(b)).collect())
                }
                Got::Data(_, v) => match String::from_utf8(v) {
                    Ok(s) => ClipboardRead::Text(s),
                    Err(_) => ClipboardRead::Nothing,
                },
                Got::Silent => ClipboardRead::Busy,
                _ => ClipboardRead::Nothing,
            };
        }
        if ask == ClipboardAsk::PasteText || !t.contains(&a.png) {
            return ClipboardRead::Nothing;
        }
        match self.convert(a.png, PICTURE_LIMIT) {
            Got::Data(_, v) => {
                let fits = capture::png_size(&v)
                    .is_some_and(|(w, h)| capture::picture_size_ok(v.len(), w, h));
                let decode = self.decode_png.lock().unwrap().clone();
                match decode {
                    Some(d) if fits => d(&v).map_or(ClipboardRead::Nothing, ClipboardRead::Picture),
                    _ => ClipboardRead::Nothing,
                }
            }
            Got::Silent => ClipboardRead::Busy,
            _ => ClipboardRead::Nothing,
        }
    }

    /// The server time now, from a `PropertyNotify` on the hidden window (ICCCM).
    pub(super) fn server_time(&self) -> Option<u32> {
        let (w, p) = (self.hidden, self.clip.time);
        self.conn
            .change_property8(PropMode::APPEND, w, p, AtomEnum::STRING, &[])
            .ok()?;
        self.wait_for(Instant::now() + STEP, |e| match e {
            Event::PropertyNotify(n) if n.window == w && n.atom == p => Some(n.time),
            _ => None,
        })
    }

    /// K.8 `WriteClipboard`: `Ok(seq)` or `Busy` (`None`).
    pub fn write(&self, op: OpId, content: ClipboardContent, mark: ClipboardMark) {
        let r = self.write_now(content, mark);
        (self.send)(PlatformEvent::ClipboardWritten(op, r));
    }

    fn write_now(&self, content: ClipboardContent, mark: ClipboardMark) -> Option<u64> {
        let (text, bytes) = match content {
            ClipboardContent::Text(s) => (true, s.into_bytes()),
            // The content is PNG: the backend encodes nothing.
            ClipboardContent::PictureFile(p) => (false, std::fs::read(p).ok()?),
        };
        let time = self.server_time()?;
        self.state.lock().unwrap().own = Some(Own {
            text,
            bytes: Arc::new(bytes),
            private: mark == ClipboardMark::Private,
            time,
        });
        // A refused request is tried 3 times, 30 ms apart.
        for i in 0..3 {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(30));
            }
            let _ = self
                .conn
                .set_selection_owner(self.hidden, self.atoms.clipboard, time);
            if self.owner() == Some(self.hidden) {
                let seq = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
                self.state.lock().unwrap().own_notice = Some(seq);
                return Some(seq);
            }
        }
        self.state.lock().unwrap().own = None;
        None
    }

    /// K.8 `ClearClipboard(op, if_seq)`.
    pub fn clear(&self, op: OpId, if_seq: u64) {
        let r = if self.seq.load(Ordering::SeqCst) != if_seq {
            ClipboardCleared::Moved
        } else {
            self.state.lock().unwrap().own = None;
            let ok = self
                .conn
                .set_selection_owner(x11rb::NONE, self.atoms.clipboard, x11rb::CURRENT_TIME)
                .is_ok()
                && self.owner() == Some(x11rb::NONE);
            if ok {
                ClipboardCleared::Cleared
            } else {
                ClipboardCleared::Busy
            }
        };
        (self.send)(PlatformEvent::ClipboardCleared(op, r));
    }

    /// K.8: another program took `CLIPBOARD`; the content is dropped and `seq` moves on.
    pub(super) fn lost(&self) {
        self.state.lock().unwrap().own = None;
        self.seq.fetch_add(1, Ordering::SeqCst);
    }

    /// K.8: answers a `SelectionRequest` for the content Holm owns.
    pub(super) fn serve(&self, r: &SelectionRequestEvent) {
        let prop = if r.property == x11rb::NONE {
            r.target
        } else {
            r.property
        };
        let done = if r.target == self.clip.multiple {
            self.serve_multiple(r.requestor, prop, r.time)
        } else {
            self.serve_one(r.requestor, r.target, prop, r.time)
        };
        let ev = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: r.time,
            requestor: r.requestor,
            selection: r.selection,
            target: r.target,
            property: if done { prop } else { x11rb::NONE },
        };
        let _ = self
            .conn
            .send_event(false, r.requestor, EventMask::NO_EVENT, ev);
    }

    /// `MULTIPLE`: the requestor's property holds pairs (target, property); a refused pair gets property none.
    fn serve_multiple(&self, w: Window, prop: Atom, time: u32) -> bool {
        let a = &self.clip;
        let Some(r) = self
            .conn
            .get_property(false, w, prop, a.atom_pair, 0, 1024)
            .ok()
            .and_then(|r| r.reply().ok())
        else {
            return false;
        };
        let Some(v) = r.value32() else { return false };
        let mut pairs: Vec<u32> = v.collect();
        for p in pairs.as_chunks_mut::<2>().0 {
            if !self.serve_one(w, p[0], p[1], time) {
                p[1] = x11rb::NONE;
            }
        }
        self.conn
            .change_property32(PropMode::REPLACE, w, prop, a.atom_pair, &pairs)
            .is_ok()
    }

    fn serve_one(&self, w: Window, target: Atom, prop: Atom, time: u32) -> bool {
        let a = &self.clip;
        let c = &self.conn;
        let s = self.state.lock().unwrap();
        let Some(own) = &s.own else { return false };
        // ICCCM: a request from before Holm owned the selection is refused.
        if time != x11rb::CURRENT_TIME && time < own.time {
            return false;
        }
        let mut offered = vec![a.targets, a.timestamp, a.multiple];
        if own.text {
            offered.extend([a.utf8, a.text_plain]);
        } else {
            offered.push(a.png);
        }
        if own.private {
            offered.push(a.hint);
        }
        if target == a.targets {
            return c
                .change_property32(PropMode::REPLACE, w, prop, AtomEnum::ATOM, &offered)
                .is_ok();
        }
        if target == a.timestamp {
            return c
                .change_property32(PropMode::REPLACE, w, prop, AtomEnum::INTEGER, &[own.time])
                .is_ok();
        }
        if target == a.hint && own.private {
            return c
                .change_property8(PropMode::REPLACE, w, prop, target, b"secret")
                .is_ok();
        }
        if !offered.contains(&target) || target == a.multiple || target == a.hint {
            return false;
        }
        let bytes = Arc::clone(&own.bytes);
        drop(s);
        if bytes.len() <= PIECE {
            return c
                .change_property8(PropMode::REPLACE, w, prop, target, &bytes)
                .is_ok();
        }
        // INCR: the size first; each delete of the property by the requestor asks for the next piece.
        if w != self.hidden {
            let _ = c.change_window_attributes(
                w,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            );
        }
        let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        if c.change_property32(PropMode::REPLACE, w, prop, a.incr, &[len])
            .is_err()
        {
            return false;
        }
        self.state.lock().unwrap().out.push(Out {
            window: w,
            prop,
            ty: target,
            bytes,
            at: 0,
        });
        true
    }

    /// K.8: the requestor deleted an `INCR` property; the next piece, or the empty end.
    pub(super) fn next_piece(&self, w: Window, prop: Atom) {
        let mut s = self.state.lock().unwrap();
        let Some(i) = s.out.iter().position(|o| o.window == w && o.prop == prop) else {
            return;
        };
        let o = &mut s.out[i];
        let end = (o.at + PIECE).min(o.bytes.len());
        let _ = self
            .conn
            .change_property8(PropMode::REPLACE, w, prop, o.ty, &o.bytes[o.at..end]);
        let finished = o.at == end;
        o.at = end;
        if finished {
            s.out.remove(i);
            if w != self.hidden {
                let _ = self.conn.change_window_attributes(
                    w,
                    &ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
                );
            }
        }
    }
}
