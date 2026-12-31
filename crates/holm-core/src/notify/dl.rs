//! D1 to D4: downloads (NTF-012, NTF-013).

use super::view::{Card, CardKind, Colour, DownloadView, button};
use super::*;
use holm_tools::downloads::{file_name, info, shown_name, size_text, temp_stem};

#[derive(Debug, Clone)]
pub(crate) struct Dl {
    pub shown: String,
    pub began: Wall,
    pub size: Option<u64>,
    pub last: Option<(Mono, u64)>,
    pub speed: f64,
    pub grown: bool,
}

#[derive(Debug)]
pub(crate) struct Finish {
    pub path: String,
    pub began: Wall,
    /// After a delete: the facts decide whether it finished at all.
    pub check_copy: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Downloads {
    pub running: Map<String, Dl>,
    pub leftovers: BTreeSet<String>,
    pub tick_op: Option<(OpId, Vec<String>)>,
    pub tick_armed: bool,
    pub finishing: Map<u64, Finish>,
    pub next_finish: u64,
    pub finish_ops: Map<OpId, Finish>,
    /// Card id → (final path, dangerous).
    pub cards: Map<u64, (String, bool)>,
}

/// SET-024, until `storage.md` S11 is built (findings 5): programs, scripts, installers, disk images, Office files
/// with macros, links, files without an extension, and content that is a program.
pub(crate) fn dangerous(name: &str, head: Option<&[u8]>, link: bool) -> bool {
    const RISKY: [&str; 37] = [
        "exe",
        "com",
        "scr",
        "pif",
        "bat",
        "cmd",
        "ps1",
        "psm1",
        "vbs",
        "vbe",
        "js",
        "jse",
        "wsf",
        "wsh",
        "hta",
        "msi",
        "msix",
        "msp",
        "appx",
        "appxbundle",
        "lnk",
        "url",
        "iso",
        "img",
        "vhd",
        "vhdx",
        "dmg",
        "docm",
        "xlsm",
        "pptm",
        "dotm",
        "jar",
        "sh",
        "run",
        "appimage",
        "deb",
        "rpm",
    ];
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase());
    let program = head
        .is_some_and(|h| h.starts_with(b"MZ") || h.starts_with(b"\x7fELF") || h.starts_with(b"#!"));
    link || program
        || ext
            .as_deref()
            .is_none_or(|e| e.is_empty() || RISKY.contains(&e))
}

impl State {
    pub(crate) fn download_settings(&mut self, c: &mut C, old: &Settings) {
        if self.s.downloads != old.downloads {
            c.emit(Effect::WatchFolder(self.s.downloads));
            if !self.s.downloads {
                self.d.running.clear();
                self.d.leftovers.clear();
                if self.d.tick_armed {
                    c.disarm(TimerKey::DownloadTick);
                    self.d.tick_armed = false;
                }
                for seq in std::mem::take(&mut self.d.finishing).into_keys() {
                    c.disarm(TimerKey::DownloadFinish(seq));
                }
            }
        }
    }

    pub(crate) fn listing(&mut self, c: &mut C, list: Vec<String>) {
        if !self.s.downloads {
            return;
        }
        let gone: Vec<_> = self
            .d
            .running
            .keys()
            .filter(|p| !list.contains(p))
            .cloned()
            .collect();
        for p in gone {
            self.deleted(c, p);
        }
        for p in list {
            if temp_stem(&p).is_some() && !self.d.running.contains_key(&p) {
                self.d.leftovers.insert(p);
            }
        }
    }

    fn start(&mut self, c: &mut C, path: String) {
        self.d.running.insert(
            path,
            Dl {
                shown: String::new(),
                began: c.now.wall,
                size: None,
                last: None,
                speed: 0.0,
                grown: false,
            },
        );
        self.rename_shown();
        if self.d.tick_op.is_none() {
            self.read_sizes(c);
        }
    }

    fn rename_shown(&mut self) {
        for (p, d) in self.d.running.iter_mut() {
            d.shown = shown_name(p);
        }
    }

    pub(crate) fn appeared(&mut self, c: &mut C, path: String) {
        if self.s.downloads
            && temp_stem(&path).is_some()
            && !self.d.leftovers.contains(&path)
            && !self.d.running.contains_key(&path)
        {
            self.start(c, path);
        }
    }

    pub(crate) fn renamed(&mut self, c: &mut C, from: String, to: String) {
        if !self.s.downloads {
            return;
        }
        self.d.leftovers.remove(&from);
        self.d.leftovers.remove(&to);
        match self.d.running.remove(&from) {
            Some(d) if temp_stem(&to).is_some() => {
                self.d.running.insert(to, d);
                self.rename_shown();
            }
            Some(d) => {
                self.ended(c);
                self.finish_read(
                    c,
                    Finish {
                        path: to,
                        began: d.began,
                        check_copy: false,
                    },
                );
            }
            None => {
                if temp_stem(&to).is_some() {
                    self.start(c, to);
                }
            }
        }
    }

    pub(crate) fn deleted(&mut self, c: &mut C, path: String) {
        self.d.leftovers.remove(&path);
        if let Some(d) = self.d.running.remove(&path) {
            self.ended(c);
            let stem = temp_stem(&path).unwrap_or(&path).to_string();
            self.d.next_finish += 1;
            let seq = self.d.next_finish;
            self.d.finishing.insert(
                seq,
                Finish {
                    path: stem,
                    began: d.began,
                    check_copy: true,
                },
            );
            c.arm(TimerKey::DownloadFinish(seq), after(c, 1_000));
        }
    }

    fn ended(&mut self, c: &mut C) {
        if self.d.running.is_empty() && self.d.tick_armed {
            c.disarm(TimerKey::DownloadTick);
            self.d.tick_armed = false;
        }
    }

    pub(crate) fn download_finish(&mut self, c: &mut C, seq: u64) {
        if let Some(f) = self.d.finishing.remove(&seq) {
            self.finish_read(c, f);
        }
    }

    fn finish_read(&mut self, c: &mut C, f: Finish) {
        let op = c.next_op();
        c.emit(Effect::ReadFileFacts(op, vec![f.path.clone()]));
        self.d.finish_ops.insert(op, f);
    }

    fn read_sizes(&mut self, c: &mut C) {
        let paths: Vec<String> = self.d.running.keys().cloned().collect();
        if paths.is_empty() {
            return;
        }
        let op = c.next_op();
        c.emit(Effect::ReadFileFacts(op, paths.clone()));
        self.d.tick_op = Some((op, paths));
    }

    pub(crate) fn download_tick(&mut self, c: &mut C) {
        self.d.tick_armed = false;
        if self.d.tick_op.is_none() {
            self.read_sizes(c);
        }
    }

    pub(crate) fn file_facts(&mut self, c: &mut C, op: OpId, facts: Vec<Option<FileFacts>>) {
        if let Some(f) = self.d.finish_ops.remove(&op) {
            let fact = facts.into_iter().next().flatten();
            self.finished(c, f, fact);
            return;
        }
        let Some((o, paths)) = self.d.tick_op.take() else {
            return;
        };
        if o != op {
            self.d.tick_op = Some((o, paths));
            return;
        }
        let now = c.now.mono;
        for (p, f) in paths.iter().zip(facts) {
            let (Some(d), Some(f)) = (self.d.running.get_mut(p), f) else {
                continue;
            };
            if let Some((t, size)) = d.last {
                let dt = (now.0.saturating_sub(t.0)) as f64 / 1000.0;
                let growth = f.size.saturating_sub(size) as f64;
                let new = if dt > 0.0 { growth / dt } else { 0.0 };
                if growth > 0.0 && !d.grown {
                    d.grown = true;
                    d.speed = new;
                } else {
                    d.speed = 0.6 * d.speed + 0.4 * new;
                }
                if growth == 0.0 && d.speed < 1024.0 {
                    d.speed = 0.0;
                }
            }
            d.last = Some((now, f.size));
            d.size = Some(f.size);
        }
        if !self.d.running.is_empty() && !self.d.tick_armed {
            self.d.tick_armed = true;
            c.arm(TimerKey::DownloadTick, after(c, 500));
        }
    }

    fn finished(&mut self, c: &mut C, f: Finish, fact: Option<FileFacts>) {
        if f.check_copy {
            let ok = fact
                .as_ref()
                .is_some_and(|x| x.size > 0 && x.modified.0 >= f.began.0 - 2_000);
            if !ok {
                return;
            }
        }
        let name = file_name(&f.path).to_string();
        let risky = dangerous(
            &name,
            fact.as_ref().and_then(|x| x.head.as_deref()),
            fact.as_ref().is_some_and(|x| x.link),
        ) || fact.is_none();
        let text = match &fact {
            Some(x) => format!("{name} · {}", size_text(x.size, self.dec())),
            None => name.clone(),
        };
        let id = self.card_id();
        self.d.cards.insert(id, (f.path, risky));
        let buttons = if risky {
            vec![button(2, "Show"), button(3, "OK")]
        } else {
            vec![button(1, "Open"), button(2, "Show")]
        };
        c.emit(Effect::Card(Card {
            kind: CardKind::DownloadDone,
            id,
            icon: ('\u{E73E}', Colour::Green),
            title: "Downloaded".into(),
            text: Some(text),
            buttons,
            ms: Some(6_000),
            line: format!("Downloaded {name}"),
        }));
        if self.s.disk_warning {
            c.arm(TimerKey::DiskCheck, after(c, 10_000));
        }
    }

    pub(crate) fn download_card(&mut self, c: &mut C, id: u64, button: u8) {
        let Some((path, risky)) = self.d.cards.get(&id).cloned() else {
            return;
        };
        let op = c.next_op();
        match button {
            1 if !risky => c.emit(Effect::Open(op, path)),
            2 => c.emit(Effect::ShowInFolder(op, path)),
            _ => c.forget(op),
        }
    }

    pub(crate) fn download_view(&self) -> Option<DownloadView> {
        let r = &self.d.running;
        let dec = self.dec();
        match r.len() {
            0 => None,
            1 => {
                let d = r.values().next()?;
                Some(DownloadView {
                    name: d.shown.clone(),
                    info: info(d.size, d.speed, dec),
                })
            }
            n => {
                let sizes: Vec<u64> = r.values().filter_map(|d| d.size).collect();
                let size = (!sizes.is_empty()).then(|| sizes.iter().sum());
                let speed = r.values().map(|d| d.speed).sum();
                Some(DownloadView {
                    name: format!("{n} downloads"),
                    info: info(size, speed, dec),
                })
            }
        }
    }
}
