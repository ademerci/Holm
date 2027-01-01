//! K.9 and K.10 of `platform-linux.md`: XDND version 5 for the notch, spoken by the backend on its own connection.
//! Drops arrive through `XdndProxy` on Holm's hidden window; a drag out polls the pointer every 16 ms while it runs.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use holm_platform::*;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::clip::Got;
use super::{X, atom};
use crate::pure::files;

const VERSION: u32 = 5;
/// K.10: the pointer is read every 16 ms while a drag out runs.
const TICK: Duration = Duration::from_millis(16);
/// K.10: `XdndFinished` is awaited 5 s (*proposal*).
const FINISH: Duration = Duration::from_secs(5);
/// A `text/uri-list` read on a drop: at most 1 MiB.
const LIST_LIMIT: usize = 1024 * 1024;

pub(super) struct Atoms {
    aware: Atom,
    proxy: Atom,
    enter: Atom,
    position: Atom,
    status: Atom,
    leave: Atom,
    drop: Atom,
    finished: Atom,
    pub selection: Atom,
    copy: Atom,
    uri_list: Atom,
}

impl Atoms {
    pub fn new(c: &RustConnection) -> Option<Atoms> {
        Some(Atoms {
            aware: atom(c, "XdndAware")?,
            proxy: atom(c, "XdndProxy")?,
            enter: atom(c, "XdndEnter")?,
            position: atom(c, "XdndPosition")?,
            status: atom(c, "XdndStatus")?,
            leave: atom(c, "XdndLeave")?,
            drop: atom(c, "XdndDrop")?,
            finished: atom(c, "XdndFinished")?,
            selection: atom(c, "XdndSelection")?,
            copy: atom(c, "XdndActionCopy")?,
            uri_list: atom(c, "text/uri-list")?,
        })
    }

    pub fn is_drop_in(&self, t: Atom) -> bool {
        [self.enter, self.position, self.leave, self.drop].contains(&t)
    }
}

/// A drag over the notch (K.9): its source and the last point.
pub(super) struct In {
    source: Window,
    from_holm: bool,
    point: (i32, i32),
}

/// How a drag out ended (K.10).
enum End {
    Up,
    Cancel,
}

fn msg(window: Window, ty: Atom, data: [u32; 5]) -> ClientMessageEvent {
    ClientMessageEvent::new(32, window, ty, data)
}

impl X {
    /// K.9: `XdndAware` and `XdndProxy` to itself on the hidden window; the notch gets `XdndProxy` to it.
    pub(super) fn dnd_mark(&self, w: Window) {
        let (c, a) = (&self.conn, &self.dnd);
        let _ = c.change_property32(
            PropMode::REPLACE,
            w,
            a.proxy,
            AtomEnum::WINDOW,
            &[self.hidden],
        );
        let _ = c.change_property32(PropMode::REPLACE, w, a.aware, AtomEnum::ATOM, &[VERSION]);
    }

    fn send_msg(&self, to: Window, m: ClientMessageEvent) {
        let _ = self.conn.send_event(false, to, EventMask::NO_EVENT, m);
        let _ = self.conn.flush();
    }

    /// K.9: `XdndSelection` as `text/uri-list`, and whether Holm owns it.
    fn dropped_paths(&self) -> (Vec<PathBuf>, bool) {
        let a = &self.dnd;
        let owner = self
            .conn
            .get_selection_owner(a.selection)
            .ok()
            .and_then(|r| r.reply().ok())
            .map(|r| r.owner);
        let paths = match self.convert_sel(a.selection, a.uri_list, LIST_LIMIT) {
            Got::Data(_, v) => files::uri_paths(&v),
            _ => Vec::new(),
        };
        (paths, owner == Some(self.hidden))
    }

    /// K.9: one XDND message that arrived through the proxy; `m.window` is the notch.
    pub(super) fn drop_in(&self, m: &ClientMessageEvent) {
        let a = &self.dnd;
        let d = m.data.as_data32();
        let (notch, source) = (m.window, d[0]);
        if m.type_ == a.enter {
            self.state.lock().unwrap().drag_in = None;
        } else if m.type_ == a.position {
            let first = {
                let mut s = self.state.lock().unwrap();
                let first = s.drag_in.as_ref().is_none_or(|i| i.source != source);
                if first {
                    // Set before the read, so a position that arrives while reading is not a second enter.
                    s.drag_in = Some(In {
                        source,
                        from_holm: false,
                        point: (0, 0),
                    });
                }
                first
            };
            if first {
                let (paths, from_holm) = self.dropped_paths();
                if let Some(i) = self.state.lock().unwrap().drag_in.as_mut() {
                    i.from_holm = from_holm;
                }
                (self.send)(PlatformEvent::DragEntered { paths, from_holm });
            }
            let (x, y) = ((d[2] >> 16) as i16, d[2] as i16);
            let point = self
                .conn
                .translate_coordinates(self.root, notch, x, y)
                .ok()
                .and_then(|r| r.reply().ok())
                .map_or((x as i32, y as i32), |r| (r.dst_x as i32, r.dst_y as i32));
            if let Some(i) = self.state.lock().unwrap().drag_in.as_mut() {
                i.point = point;
            }
            (self.send)(PlatformEvent::DragOver { point });
            // Accept with copy, every position wanted (bit 1), for every drag.
            self.send_msg(source, msg(source, a.status, [notch, 3, 0, 0, a.copy]));
        } else if m.type_ == a.leave {
            if self.state.lock().unwrap().drag_in.take().is_some() {
                (self.send)(PlatformEvent::DragLeft);
            }
        } else if m.type_ == a.drop {
            let was = self.state.lock().unwrap().drag_in.take();
            let (paths, from_holm) = self.dropped_paths();
            (self.send)(PlatformEvent::DropOffered {
                paths,
                point: was.as_ref().map_or((0, 0), |i| i.point),
                from_holm: was.map_or(from_holm, |i| i.from_holm || from_holm),
            });
            self.send_msg(source, msg(source, a.finished, [notch, 1, a.copy, 0, 0]));
        }
    }

    /// K.10: answers a request for `XdndSelection` while Holm drags out.
    pub(super) fn serve_drag(&self, r: &SelectionRequestEvent) {
        let (a, c) = (&self.dnd, &self.conn);
        let prop = if r.property == x11rb::NONE {
            r.target
        } else {
            r.property
        };
        let list = self.state.lock().unwrap().drag_out.clone();
        let done = match list {
            Some(_) if r.target == self.clip.targets => c
                .change_property32(
                    PropMode::REPLACE,
                    r.requestor,
                    prop,
                    AtomEnum::ATOM,
                    &[self.clip.targets, a.uri_list],
                )
                .is_ok(),
            // shortcut: no INCR for the list (64 KiB is about 500 paths); a longer one is refused.
            Some(v) if r.target == a.uri_list && v.len() <= 64 * 1024 => c
                .change_property8(PropMode::REPLACE, r.requestor, prop, a.uri_list, &v)
                .is_ok(),
            _ => false,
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
        let _ = c.send_event(false, r.requestor, EventMask::NO_EVENT, ev);
    }

    /// The deepest window under the root point with `XdndAware`, and where its messages go (its proxy or itself).
    /// Holm's own windows are no target: the notch ignores its own drag (`tools.md` I4).
    fn drop_target(&self) -> Option<(Window, Window)> {
        let (c, a) = (&self.conn, &self.dnd);
        let mut w = self.root;
        let mut found = None;
        loop {
            let child = c.query_pointer(w).ok()?.reply().ok()?.child;
            if child == x11rb::NONE {
                break;
            }
            if self.state.lock().unwrap().windows.contains_key(&child) {
                return None;
            }
            w = child;
            let aware = c
                .get_property(false, w, a.aware, AtomEnum::ATOM, 0, 1)
                .ok()
                .and_then(|r| r.reply().ok())
                .is_some_and(|r| r.value_len > 0);
            if aware {
                found = Some(w);
            }
        }
        let t = found?;
        let proxy = c
            .get_property(false, t, a.proxy, AtomEnum::WINDOW, 0, 1)
            .ok()
            .and_then(|r| r.reply().ok())
            .and_then(|r| r.value32().and_then(|mut v| v.next()))
            .filter(|&p| p != x11rb::NONE);
        Some((t, proxy.unwrap_or(t)))
    }

    /// K.10 `StartDrag(paths)`: runs on the system events thread until the button is up or Escape cancels it.
    pub fn start_drag(&self, paths: Vec<PathBuf>) {
        let a = &self.dnd;
        let hidden = self.hidden;
        let list: String = paths
            .iter()
            .filter_map(|p| p.to_str())
            .map(|p| files::path_uri(p) + "\r\n")
            .collect();
        let done = |ok: bool| {
            (self.send)(PlatformEvent::DropDone {
                taken: ok,
                accepted: ok,
            })
        };
        let Some(time) = self.server_time() else {
            return done(false);
        };
        let _ = self.conn.set_selection_owner(hidden, a.selection, time);
        let had_escape = {
            let mut s = self.state.lock().unwrap();
            s.drag_out = Some(std::sync::Arc::new(list.into_bytes()));
            s.drag_cancel = false;
            s.escape.is_some()
        };
        if !had_escape {
            self.grab_escape(true);
        }
        let mut target: Option<(Window, Window)> = None;
        let mut accepted = false;
        let mut last = None;
        let end = loop {
            let status = self.wait_for(Instant::now() + TICK, |e| match e {
                Event::ClientMessage(m) if m.type_ == a.status => Some(m.data.as_data32()),
                _ => None,
            });
            if let (Some(d), Some((t, _))) = (status, target)
                && d[0] == t
            {
                accepted = d[1] & 1 == 1;
            }
            if self.state.lock().unwrap().drag_cancel {
                break End::Cancel;
            }
            let Some(p) = self
                .conn
                .query_pointer(self.root)
                .ok()
                .and_then(|r| r.reply().ok())
            else {
                break End::Cancel;
            };
            if u16::from(p.mask) & u16::from(KeyButMask::BUTTON1) == 0 {
                break End::Up;
            }
            let now = self.drop_target();
            if now.map(|t| t.0) != target.map(|t| t.0) {
                if let Some((t, to)) = target {
                    self.send_msg(to, msg(t, a.leave, [hidden, 0, 0, 0, 0]));
                }
                if let Some((t, to)) = now {
                    self.send_msg(
                        to,
                        msg(t, a.enter, [hidden, VERSION << 24, a.uri_list, 0, 0]),
                    );
                }
                (target, accepted, last) = (now, false, None);
            }
            if let Some((t, to)) = target {
                let at = (p.root_x, p.root_y);
                if last != Some(at) {
                    let xy = ((at.0 as u16 as u32) << 16) | at.1 as u16 as u32;
                    self.send_msg(to, msg(t, a.position, [hidden, 0, xy, 0, a.copy]));
                    last = Some(at);
                }
            }
        };
        let ok = match (end, target) {
            (End::Up, Some((t, to))) if accepted => {
                self.send_msg(to, msg(t, a.drop, [hidden, 0, 0, 0, 0]));
                self.wait_for(Instant::now() + FINISH, |e| match e {
                    Event::ClientMessage(m) if m.type_ == a.finished => {
                        let d = m.data.as_data32();
                        (d[0] == t).then_some(d[1] & 1 == 1)
                    }
                    _ => None,
                })
                .unwrap_or(false)
            }
            (_, Some((t, to))) => {
                self.send_msg(to, msg(t, a.leave, [hidden, 0, 0, 0, 0]));
                false
            }
            _ => false,
        };
        {
            let mut s = self.state.lock().unwrap();
            s.drag_out = None;
            s.drag_cancel = false;
        }
        if !had_escape {
            self.grab_escape(false);
        }
        done(ok);
    }
}
