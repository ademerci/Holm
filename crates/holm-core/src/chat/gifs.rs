//! Gifs (`chat.md` F1, F2, F4, F5, F6, *GIF picture*, *GIF search*): what the core decides. The walk and the
//! decode (F3) run in the job that answers `Decode`; the fetch with its redirect and address rules in the dialler.

use super::{C, Effect, Event, TimerKey, after_ms};
use crate::common::OpId;
use std::collections::HashMap;

/// The job side of F3 and F4: `Decode` and `CheckGif` go through the walk of `formats-neighbours.md` 8.2
/// (`holm_wire::chat::gif_walk`) before anything else; a refused walk answers `ok` false.
/// shortcut: `Decode` answers the walk's verdict only; the pixel decoder with the 16 MB and 440 px rules of F3 is the
/// UI side's and not built yet.
pub fn job(e: &Effect) -> Option<Event> {
    match e {
        Effect::Decode { op, bytes, .. } => Some(Event::GifDecoded {
            op: *op,
            ok: holm_wire::chat::gif_walk(bytes).is_some(),
        }),
        Effect::CheckGif { op, bytes } => Some(Event::GifChecked {
            op: *op,
            ok: holm_wire::chat::gif_walk(bytes).is_some(),
        }),
        _ => None,
    }
}

/// `RecentGifs` (F1).
const RECENT: usize = 24;
/// Pictures in memory (*GIF picture*).
const IN_MEMORY: usize = 24;
/// F6: 400 ms after the last key.
const TYPING_MS: u64 = 400;

/// The built-in GIPHY key of the build (F6); empty or unset: none.
const BUILT_IN: Option<&str> = option_env!("GIPHY_API_KEY");

/// *GIF picture*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GifState {
    Unknown,
    ClickToLoad,
    Loading,
    Ready,
    Unavailable,
}

/// `Chat::GifSearched` result (`formats-neighbours.md` 8.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Search {
    Found(Vec<String>),
    /// 401 or 403.
    KeyRefused,
    /// Offline, no answer in 12 s, another error.
    Failed,
}

/// *GIF search*.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Searching {
    #[default]
    Idle,
    NoKey,
    Typing(String),
    Asking(OpId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Store,
    Fetch,
    DecodeStored,
    DecodeFetched,
}

#[derive(Debug, Default)]
pub struct Gifs {
    pub recent: Vec<String>,
    pub user_key: Option<String>,
    pub animations: bool,
    /// Tests set the built-in key here; `None` takes the build's.
    pub builtin: Option<String>,
    states: HashMap<String, GifState>,
    ops: HashMap<OpId, (String, Stage)>,
    /// F2: whether a link with nothing in the store is fetched (own message, or the switch on).
    wants: HashMap<String, bool>,
    /// Fetched bytes waiting for the decoder's verdict, to be stored (F4).
    fetched: HashMap<String, Vec<u8>>,
    /// `Ready` links, the one shown longest ago first.
    ready: Vec<String>,
    pub search: Searching,
    /// The user's key was refused: the built-in key is not tried until a key is saved (F6).
    refused: bool,
    pub found: Vec<String>,
    pub line: Option<String>,
    /// F4, old plain files: not started, the `NextPlainGif` asked, the file in the `CheckGif` job, or done.
    sealing: Sealing,
}

#[derive(Debug, Default, PartialEq, Eq)]
enum Sealing {
    #[default]
    Idle,
    Asking(OpId),
    Checking(OpId, String, Vec<u8>),
    Done,
}

impl Gifs {
    pub fn state(&self, link: &str) -> GifState {
        self.states.get(link).copied().unwrap_or(GifState::Unknown)
    }

    /// F1: the newest first, a link already there moves to the front.
    pub fn remember(&mut self, c: &mut C, link: &str) {
        self.recent.retain(|l| l != link);
        self.recent.insert(0, link.to_owned());
        self.recent.truncate(RECENT);
        c.emit(Effect::SaveRecentGifs(self.recent.clone()));
    }

    /// F2: a GIF is shown; the store is read first.
    pub fn shown(&mut self, c: &mut C, link: &str, mine: bool, auto: bool) {
        if self.state(link) != GifState::Unknown {
            if self.state(link) == GifState::Ready {
                self.ready.retain(|l| l != link);
                self.ready.push(link.to_owned());
            }
            return;
        }
        let _ = (mine, auto);
        self.states.insert(link.to_owned(), GifState::Loading);
        let op = c.next_op();
        self.ops.insert(op, (link.to_owned(), Stage::Store));
        // The decision between fetching and `ClickToLoad` waits for the store's answer.
        self.wants.insert(link.to_owned(), mine || auto);
        c.emit(Effect::ReadGif {
            op,
            link: link.to_owned(),
        });
    }

    fn fetch(&mut self, c: &mut C, link: &str) {
        self.states.insert(link.to_owned(), GifState::Loading);
        let op = c.next_op();
        self.ops.insert(op, (link.to_owned(), Stage::Fetch));
        c.emit(Effect::FetchGif {
            op,
            link: link.to_owned(),
        });
    }

    /// `LoadGif`: a click on "Click to load".
    pub fn click(&mut self, c: &mut C, link: &str) {
        if self.state(link) == GifState::ClickToLoad {
            self.fetch(c, link);
        }
    }

    pub fn read(&mut self, c: &mut C, op: OpId, bytes: Option<Vec<u8>>) {
        let Some((link, Stage::Store)) = self.ops.remove(&op) else {
            return;
        };
        match bytes {
            Some(b) => {
                let op = c.next_op();
                self.ops.insert(op, (link, Stage::DecodeStored));
                c.emit(Effect::Decode {
                    op,
                    bytes: b,
                    first_only: false,
                });
            }
            None if self.wants.remove(&link).unwrap_or(false) => self.fetch(c, &link),
            None => {
                self.states.insert(link, GifState::ClickToLoad);
            }
        }
    }

    pub fn fetched(&mut self, c: &mut C, op: OpId, bytes: Option<Vec<u8>>) {
        let Some((link, Stage::Fetch)) = self.ops.remove(&op) else {
            return;
        };
        match bytes {
            Some(b) => {
                self.fetched.insert(link.clone(), b.clone());
                let op = c.next_op();
                self.ops.insert(op, (link, Stage::DecodeFetched));
                c.emit(Effect::Decode {
                    op,
                    bytes: b,
                    first_only: false,
                });
            }
            None => {
                self.states.insert(link, GifState::Unavailable);
            }
        }
    }

    /// The job's verdict; `key` is true while there is an identity (F4: without the key nothing is stored).
    pub fn decoded(&mut self, c: &mut C, op: OpId, ok: bool, key: bool) {
        let Some((link, stage)) = self.ops.remove(&op) else {
            return;
        };
        let bytes = self.fetched.remove(&link);
        match (ok, stage) {
            (true, _) => {
                self.states.insert(link.clone(), GifState::Ready);
                self.ready.retain(|l| *l != link);
                self.ready.push(link.clone());
                if stage == Stage::DecodeFetched
                    && key
                    && let Some(b) = bytes
                {
                    c.emit(Effect::WriteGif { link, bytes: b });
                }
                // shortcut: the longest-ago `Ready` goes back to `Unknown`, visible or not; track visibility when
                // the view reports it.
                while self.ready.len() > IN_MEMORY {
                    let old = self.ready.remove(0);
                    self.states.remove(&old);
                }
            }
            // A stored file that does not open is loaded again (F4; the disk deletes it on the next write).
            (false, Stage::DecodeStored) => self.fetch(c, &link),
            (false, _) => {
                self.states.insert(link, GifState::Unavailable);
            }
        }
    }

    /// The Holm window closes: fetches cancelled, memory freed, `Unknown`.
    pub fn window_closed(&mut self, c: &mut C) {
        for op in self.ops.keys().copied().collect::<Vec<_>>() {
            c.cancel(op);
        }
        self.ops.clear();
        self.fetched.clear();
        self.ready.clear();
        self.states.clear();
        self.wants.clear();
    }

    fn key(&self) -> Option<String> {
        if let Some(k) = &self.user_key {
            return Some(k.clone());
        }
        if self.refused {
            return None;
        }
        self.builtin
            .clone()
            .or_else(|| BUILT_IN.map(str::to_owned))
            .filter(|k| !k.is_empty())
    }

    /// `SearchGifs { words }`: empty words is *Picker opens*.
    pub fn typed(&mut self, c: &mut C, words: String) {
        self.line = None;
        if self.key().is_none() {
            self.search = Searching::NoKey;
            return;
        }
        if words.trim().is_empty() {
            self.search = Searching::Typing(String::new());
            self.search_now(c);
            return;
        }
        self.search = Searching::Typing(words);
        c.arm(TimerKey::GifSearch, after_ms(c, TYPING_MS));
    }

    pub fn search_now(&mut self, c: &mut C) {
        let Searching::Typing(words) = std::mem::take(&mut self.search) else {
            return;
        };
        let Some(key) = self.key() else {
            self.search = Searching::NoKey;
            return;
        };
        let op = c.next_op();
        self.search = Searching::Asking(op);
        c.emit(Effect::SearchGifs {
            op,
            words: words.trim().to_owned(),
            key,
        });
    }

    pub fn searched(&mut self, c: &mut C, op: OpId, result: Search) {
        if self.search != Searching::Asking(op) {
            // An old answer, ignored by its `OpId`.
            return;
        }
        self.search = Searching::Idle;
        match result {
            Search::Found(mut links) => {
                links.truncate(24);
                self.found = links;
            }
            Search::KeyRefused => {
                if self.user_key.take().is_some() {
                    c.emit(Effect::SaveGifKey(None));
                }
                self.refused = true;
                self.search = Searching::NoKey;
            }
            Search::Failed => self.line = Some("Holm can't reach GIPHY.".into()),
        }
    }

    /// A key typed and saved in the form leads from `NoKey` to `Searching`.
    pub fn key_saved(&mut self, c: &mut C) {
        self.refused = false;
        if self.search == Searching::NoKey && self.user_key.is_some() {
            self.search = Searching::Typing(String::new());
            self.search_now(c);
        }
    }
}

impl Gifs {
    /// F4: once the write permit is open and the key is there, old plain files are checked and sealed one after
    /// the other. Started once per run.
    pub fn seal_old(&mut self, c: &mut C) {
        if self.sealing == Sealing::Idle {
            self.ask_plain(c, None);
        }
    }

    fn ask_plain(&mut self, c: &mut C, after: Option<String>) {
        let op = c.next_op();
        self.sealing = Sealing::Asking(op);
        c.emit(Effect::NextPlainGif { op, after });
    }

    /// `DiskEvent::PlainGif`: the next plain file, or none left.
    pub fn plain(&mut self, c: &mut C, op: OpId, found: Option<(String, Vec<u8>)>) {
        if self.sealing != Sealing::Asking(op) {
            return;
        }
        match found {
            Some((name, bytes)) => {
                let op = c.next_op();
                c.emit(Effect::CheckGif {
                    op,
                    bytes: bytes.clone(),
                });
                self.sealing = Sealing::Checking(op, name, bytes);
            }
            None => self.sealing = Sealing::Done,
        }
    }

    /// The `CheckGif` job's verdict: a good GIF is sealed in place, another file deleted; then the next one.
    pub fn checked(&mut self, c: &mut C, op: OpId, ok: bool) {
        let Sealing::Checking(o, name, bytes) = std::mem::take(&mut self.sealing) else {
            return;
        };
        if o != op {
            self.sealing = Sealing::Checking(o, name, bytes);
            return;
        }
        c.emit(if ok {
            Effect::SealGif {
                name: name.clone(),
                bytes,
            }
        } else {
            Effect::DeleteGif { name: name.clone() }
        });
        self.ask_plain(c, Some(name));
    }
}
