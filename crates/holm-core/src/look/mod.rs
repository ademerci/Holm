//! Area `look` (`docs/design/look.md`): the running look (S2, S3), the Design page (S6), restart (S7), import
//! (S8 and the state table) and the sky kind (S11). The design record and its rules are `holm_view::design`.
//! Settings and the facts of other areas come as events until `storage.md` and `hub.md` own them; outgoing facts go
//! out as this area's effects (`Raise`), as in area `outside`. Gaps: `docs/findings-pkg-3-4.md`.

use crate::common::{
    Answer, Ctx, EndReason, Input, Log, OpId, SystemEffect, SystemEvent, WorkerId,
};
use holm_tools::weather::Kind;
use holm_view::design::{self, Argb, Design};
use std::path::PathBuf;

pub mod decor;

/// `formats-neighbours.md` 4.4 step 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadFail {
    Link,
    Missing,
    TooBig,
    Io(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteFail {
    Exists,
    NoPermit,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccentChoice {
    Own,
    Dot(usize),
    Hex(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// `Started` with the texts of `Design`, `AccentColor` and `InstrumentLook` (`None`: the settings could not
    /// be loaded) and, when `Design` starts with `custom-`, the texts of `designs/` (S2 step 3).
    Started {
        settings: Option<(String, String, bool)>,
        designs: Option<Vec<(String, String)>>,
    },
    /// `Capability(FileChooser, ..)`.
    FileChooser(bool),
    PageShown,
    DesignsLoaded(Vec<(String, String)>),
    DesignsLoadFailed,
    ChooseDesign(String),
    ChooseAccent(AccentChoice),
    PickAccentFromScreen,
    AccentPicked(Argb),
    ImportDesign,
    CopyAiPrompt,
    FilePicked {
        op: OpId,
        path: Option<PathBuf>,
    },
    ImportRead {
        op: OpId,
        text: Result<String, ReadFail>,
    },
    ReplaceAnswered(bool),
    DesignWritten {
        op: OpId,
        result: Result<(), WriteFail>,
    },
    ClipboardWritten {
        op: OpId,
        ok: bool,
    },
    RestartRequested,
    SuccessorStarted {
        op: OpId,
        ok: bool,
    },
    /// Verity, greeting and winter (`winter-and-verity.md`).
    Decor(decor::In),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    Blur,
    Acrylic,
    None,
}

/// Facts this area raises (`look.md` *Inputs and outputs*).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Raised {
    RunningLook {
        wash: bool,
        accent: Argb,
        dark: bool,
        instrument: bool,
        backdrop: Backdrop,
        window_corners: Option<u8>,
    },
    PickAccent,
    AskReplace {
        name: String,
    },
    RestartFailed,
    SettingsChanged(&'static str),
    /// `Counted(name, n)` for `hub.md` (V1).
    Counted(&'static str, u32),
    /// `WinterColours` for `media.md` (W9).
    WinterColours(bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    LoadDesigns,
    /// `Setting::Set(name, text)`.
    Save(&'static str, String),
    PickDesignFile(OpId),
    ReadDesignFile(OpId, PathBuf),
    WriteDesign {
        op: OpId,
        file: String,
        text: String,
        replace: bool,
    },
    WriteClipboard(OpId, String),
    StartSuccessor(OpId),
    Raise(Raised),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    VerityTick,
    DecorStep,
    DecorFrame,
}

impl Event {
    pub fn answer(&self) -> Option<Answer> {
        use Event::*;
        match *self {
            FilePicked { op, .. }
            | ImportRead { op, .. }
            | DesignWritten { op, .. }
            | ClipboardWritten { op, .. }
            | SuccessorStarted { op, .. } => Some(Answer { op, last: true }),
            _ => None,
        }
    }
    pub fn discard(&self) -> Option<Effect> {
        None
    }
}

impl Effect {
    pub fn starts(&self) -> Option<OpId> {
        match *self {
            Effect::PickDesignFile(op)
            | Effect::ReadDesignFile(op, _)
            | Effect::WriteDesign { op, .. }
            | Effect::WriteClipboard(op, _)
            | Effect::StartSuccessor(op) => Some(op),
            _ => None,
        }
    }
}

/// The page's message line (English texts of the catalogue).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Refused(String),
    Imported(String),
    CouldNotRead,
    CouldNotSave,
    Copied,
    ClipboardBusy,
}

/// A design that passed S8 step 3, with its text and target file.
#[derive(Debug, PartialEq)]
struct Pending {
    text: String,
    design: Design,
    file: String,
}

/// The import states of the state table.
#[derive(Debug, Default, PartialEq)]
enum Import {
    #[default]
    Idle,
    Picking(OpId),
    Reading(OpId),
    Asking(Pending),
    Writing(OpId, Pending),
}

/// The running look (S2 step 6), fixed for the run.
#[derive(Clone, Debug, PartialEq)]
pub struct Running {
    pub design: Design,
    pub start_id: String,
    pub load_failed: bool,
}

/// What the Design page shows (`DesignPageView` of `look.md`).
#[derive(Clone, Debug, PartialEq)]
pub struct DesignPage {
    pub tiles: Vec<Design>,
    pub marked: Option<String>,
    pub accent_text: String,
    pub dot: Option<usize>,
    pub restart_due: bool,
    pub load_failed: bool,
    pub can_import: bool,
    pub message: Option<Message>,
}

#[derive(Debug, Default)]
pub struct State {
    running: Option<Running>,
    design: String,
    accent: String,
    /// `None` until the first list has arrived (S2 step 3).
    loaded: Option<Vec<(String, Design)>>,
    load_open: bool,
    can_import: bool,
    import: Import,
    import_hit_running: bool,
    message: Option<Message>,
    clipboard: Option<OpId>,
    restart: Option<OpId>,
    restarted: bool,
    pub decor: decor::Decor,
}

type C<'a> = Ctx<'a, Effect, TimerKey>;

fn log(c: &mut C, cause: &'static str) {
    c.system(SystemEffect::Log(Log::Error {
        area: "design",
        cause,
    }));
}

impl State {
    pub fn running(&self) -> Option<&Running> {
        self.running.as_ref()
    }

    pub fn handle(&mut self, c: &mut C, input: Input<'_, Event, TimerKey>) {
        match input {
            Input::Own(Event::Decor(e)) => self.decor.handle(c, e),
            Input::Own(e) => self.event(c, e),
            Input::Timer(k) => self.decor.timer(c, k),
            Input::System(SystemEvent::Resumed { .. } | SystemEvent::ClockChanged) => {
                self.decor.handle(c, decor::In::Resumed)
            }
            Input::System(SystemEvent::WorkerDied { ops, .. }) => self.worker_died(ops),
            Input::System(SystemEvent::WorkerBack(WorkerId::Disk)) if self.load_open => {
                c.emit(Effect::LoadDesigns)
            }
            Input::System(SystemEvent::Ending { .. }) => match std::mem::take(&mut self.import) {
                Import::Picking(op) | Import::Reading(op) => c.cancel(op),
                Import::Writing(op, p) => self.import = Import::Writing(op, p),
                _ => {}
            },
            _ => {}
        }
    }

    fn event(&mut self, c: &mut C, e: Event) {
        match e {
            Event::Started { settings, designs } => self.start(c, settings, designs),
            Event::FileChooser(yes) => self.can_import = yes,
            Event::PageShown => {
                self.message = None;
                if !self.load_open {
                    self.load_open = true;
                    c.emit(Effect::LoadDesigns);
                }
            }
            Event::DesignsLoaded(files) => {
                self.load_open = false;
                self.loaded = Some(design::load_folder(&files));
            }
            Event::DesignsLoadFailed => {
                self.load_open = false;
                log(c, "load");
                self.loaded = Some(Vec::new());
            }
            Event::ChooseDesign(id) => self.save_design(c, id),
            Event::ChooseAccent(a) => {
                let text = match a {
                    AccentChoice::Own => Some(String::new()),
                    AccentChoice::Dot(n) if n < design::ACCENT_DOTS.len() => {
                        Some(design::dot_text(n))
                    }
                    AccentChoice::Dot(_) => None,
                    AccentChoice::Hex(h) => design::commit_hex(&h),
                };
                if let Some(t) = text {
                    self.save_accent(c, t);
                }
            }
            Event::PickAccentFromScreen => c.emit(Effect::Raise(Raised::PickAccent)),
            Event::AccentPicked(a) => self.save_accent(c, format!("#{:06X}", a & 0xFF_FFFF)),
            Event::CopyAiPrompt => {
                self.message = None;
                let op = c.next_op();
                self.clipboard = Some(op);
                c.emit(Effect::WriteClipboard(op, design::ai_prompt()));
            }
            Event::ClipboardWritten { op, ok } if self.clipboard == Some(op) => {
                self.clipboard = None;
                self.message = Some(if ok {
                    Message::Copied
                } else {
                    Message::ClipboardBusy
                });
            }
            Event::RestartRequested if self.restart.is_none() && !self.restarted => {
                let op = c.next_op();
                self.restart = Some(op);
                c.emit(Effect::StartSuccessor(op));
            }
            Event::SuccessorStarted { op, ok } if self.restart == Some(op) => {
                self.restart = None;
                if ok {
                    self.restarted = true;
                    c.system(SystemEffect::RequestEnd(EndReason::Restart));
                } else {
                    log(c, "restart");
                    c.emit(Effect::Raise(Raised::RestartFailed));
                }
            }
            e @ (Event::ImportDesign
            | Event::FilePicked { .. }
            | Event::ImportRead { .. }
            | Event::ReplaceAnswered(_)
            | Event::DesignWritten { .. }) => self.import_event(c, e),
            // Late answers and a second restart request are dropped.
            _ => {}
        }
    }

    fn start(
        &mut self,
        c: &mut C,
        settings: Option<(String, String, bool)>,
        designs: Option<Vec<(String, String)>>,
    ) {
        if self.running.is_some() {
            return;
        }
        let (saved, accent, instrument) = settings.clone().unwrap_or_default();
        self.design = saved.clone();
        self.accent = accent.clone();
        if let Some(files) = designs {
            self.loaded = Some(design::load_folder(&files));
        }
        let loaded = self.loaded.clone().unwrap_or_default();
        let (d, failed) = design::choose(&saved, instrument, &loaded);
        if failed {
            log(c, "load");
        }
        let start_id = if saved.is_empty() {
            d.id.clone()
        } else {
            saved
        };
        let d = d.with_accent(&accent);
        let backdrop = match (d.glass, d.artwork) {
            (true, Some(design::Artwork::Liquid)) => Backdrop::Blur,
            (true, _) => Backdrop::Acrylic,
            _ => Backdrop::None,
        };
        c.emit(Effect::Raise(Raised::RunningLook {
            wash: d.wash,
            accent: d.accent,
            dark: d.dark(),
            instrument: d.layout == design::Layout::Instrument,
            backdrop,
            window_corners: (backdrop == Backdrop::Blur).then_some(36),
        }));
        self.running = Some(Running {
            design: d,
            start_id,
            load_failed: failed,
        });
    }

    fn save_design(&mut self, c: &mut C, id: String) {
        self.design = id.clone();
        c.emit(Effect::Save("Design", id));
        c.emit(Effect::Raise(Raised::SettingsChanged("Design")));
    }

    fn save_accent(&mut self, c: &mut C, text: String) {
        self.accent = text.clone();
        c.emit(Effect::Save("AccentColor", text));
        c.emit(Effect::Raise(Raised::SettingsChanged("AccentColor")));
    }

    fn import_event(&mut self, c: &mut C, e: Event) {
        match (std::mem::take(&mut self.import), e) {
            (Import::Idle, Event::ImportDesign) => {
                self.message = None;
                if self.loaded.is_some() && self.can_import {
                    let op = c.next_op();
                    self.import = Import::Picking(op);
                    c.emit(Effect::PickDesignFile(op));
                }
            }
            (Import::Picking(op), Event::FilePicked { op: o, path }) if op == o => {
                if let Some(p) = path {
                    let op = c.next_op();
                    self.import = Import::Reading(op);
                    c.emit(Effect::ReadDesignFile(op, p));
                }
            }
            (Import::Reading(op), Event::ImportRead { op: o, text }) if op == o => {
                self.read(c, text)
            }
            (Import::Asking(p), Event::ReplaceAnswered(yes)) => {
                if yes {
                    self.write(c, p, true);
                }
            }
            (Import::Writing(op, p), Event::DesignWritten { op: o, result }) if op == o => {
                match result {
                    Ok(()) => self.written(c, p.design, p.file),
                    Err(WriteFail::Exists) => {
                        c.emit(Effect::Raise(Raised::AskReplace {
                            name: p.design.name.clone(),
                        }));
                        self.import = Import::Asking(p);
                    }
                    Err(_) => {
                        log(c, "import-write");
                        self.message = Some(Message::CouldNotSave);
                    }
                }
            }
            // Out of turn or late: ignored or dropped, the state stays.
            (state, _) => self.import = state,
        }
    }

    fn read(&mut self, c: &mut C, text: Result<String, ReadFail>) {
        let text = match text {
            Ok(t) => t,
            Err(f) => {
                log(c, "import-read");
                self.message = Some(match f {
                    ReadFail::TooBig => Message::Refused(design::Refusal::TooBig.message()),
                    _ => Message::CouldNotRead,
                });
                return;
            }
        };
        let design = match design::parse_import(&text) {
            Ok(d) => d,
            Err(r) => {
                log(c, "import-parse");
                self.message = Some(Message::Refused(r.message()));
                return;
            }
        };
        let taken = self.loaded.iter().flatten().find(|l| l.1.id == design.id);
        match taken.map(|l| l.0.clone()) {
            Some(file) => {
                c.emit(Effect::Raise(Raised::AskReplace {
                    name: design.name.clone(),
                }));
                self.import = Import::Asking(Pending { text, design, file });
            }
            None => {
                let file = format!("{}.json", design.id);
                self.write(c, Pending { text, design, file }, false);
            }
        }
    }

    fn write(&mut self, c: &mut C, p: Pending, replace: bool) {
        let op = c.next_op();
        c.emit(Effect::WriteDesign {
            op,
            file: p.file.clone(),
            text: p.text.clone(),
            replace,
        });
        self.import = Import::Writing(op, p);
    }

    fn written(&mut self, c: &mut C, d: Design, file: String) {
        let loaded = self.loaded.get_or_insert_with(Vec::new);
        loaded.retain(|l| l.1.id != d.id);
        let key = |s: &str| s.to_uppercase();
        let at = loaded
            .iter()
            .position(|l| holm_base::text::cmp_utf16(&key(&l.0), &key(&file)).is_gt());
        loaded.insert(at.unwrap_or(loaded.len()), (file, d.clone()));
        if let Some(r) = &self.running {
            let same = |a: &str| a.eq_ignore_ascii_case(&d.id);
            self.import_hit_running |= same(&r.start_id) || same(&r.design.id);
        }
        self.message = Some(Message::Imported(d.name.clone()));
        self.save_design(c, d.id);
    }

    fn worker_died(&mut self, ops: &[OpId]) {
        if self.clipboard.is_some_and(|op| ops.contains(&op)) {
            self.clipboard = None;
            self.message = Some(Message::ClipboardBusy);
        }
        match std::mem::take(&mut self.import) {
            Import::Picking(op) if ops.contains(&op) => {}
            Import::Reading(op) if ops.contains(&op) => self.message = Some(Message::CouldNotRead),
            Import::Writing(op, _) if ops.contains(&op) => {
                self.message = Some(Message::CouldNotSave)
            }
            other => self.import = other,
        }
    }

    /// The banner of S6 step 6.
    pub fn restart_due(&self) -> bool {
        let Some(r) = &self.running else { return false };
        let saved = if self.design.is_empty() {
            r.start_id.as_str()
        } else {
            &self.design
        };
        let other_design =
            !saved.eq_ignore_ascii_case(&r.start_id) && !saved.eq_ignore_ascii_case(&r.design.id);
        let base = design::choose(&r.design.id, false, self.loaded.as_deref().unwrap_or(&[])).0;
        let now = base.with_accent(&self.accent);
        let toggle = |d: &Design| d.toggle.unwrap_or(d.accent);
        let other_accent = (now.accent, toggle(&now)) != (r.design.accent, toggle(&r.design));
        other_design || other_accent || self.import_hit_running
    }

    /// The Design page (S6).
    pub fn page(&self) -> DesignPage {
        let mut tiles = design::builtins();
        tiles.extend(self.loaded.iter().flatten().map(|l| l.1.clone()));
        let start = self
            .running
            .as_ref()
            .map(|r| r.start_id.clone())
            .unwrap_or_default();
        let saved = if self.design.is_empty() {
            start
        } else {
            self.design.clone()
        };
        DesignPage {
            marked: tiles
                .iter()
                .find(|t| t.id.eq_ignore_ascii_case(&saved))
                .map(|t| t.id.clone()),
            tiles,
            accent_text: self.accent.clone(),
            dot: design::chosen_dot(&self.accent),
            restart_due: self.restart_due(),
            load_failed: self.running.as_ref().is_some_and(|r| r.load_failed),
            can_import: self.can_import,
            message: self.message.clone(),
        }
    }
}

/// The sky of S11 (DSN-024): left and right glow and stars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sky {
    pub left: Argb,
    pub right: Argb,
    pub stars: bool,
}

/// The first match of the DSN-024 table, or no sky. `weather` is the TLB-001 kind and the day flag (`None`
/// without a forecast: 7:00 to 18:59 is day); `hour` is the local hour.
pub fn sky(wash: bool, sky_on: bool, weather: Option<(Kind, bool)>, hour: u32) -> Option<Sky> {
    if !wash || !sky_on {
        return None;
    }
    let day = weather.map_or((7..19).contains(&hour), |w| w.1);
    let kind = weather.map(|w| w.0);
    let s = |row: usize, stars| {
        let (left, right) = design::fixed::SKY[row];
        Some(Sky { left, right, stars })
    };
    match kind {
        Some(Kind::Rain | Kind::Drizzle | Kind::Thunder) if day => s(0, false),
        Some(Kind::Rain | Kind::Drizzle | Kind::Thunder) => s(1, false),
        Some(Kind::Snow) => s(2, !day),
        Some(Kind::Fog) => s(3, false),
        _ if !day => s(4, kind != Some(Kind::Cloudy)),
        _ if hour < 9 => s(5, false),
        _ if hour >= 17 => s(6, false),
        Some(Kind::Cloudy) => s(7, false),
        _ => s(8, false),
    }
}

/// Minutes from `minute` of the local day to the next `SkyStep` (7:00, 9:00, 17:00 or 19:00; S11).
pub fn next_sky_step(minute: u32) -> u32 {
    [7 * 60, 9 * 60, 17 * 60, 19 * 60, 31 * 60]
        .into_iter()
        .find(|&m| m > minute)
        .expect("31:00 is after every minute of a day")
        - minute
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod decor_tests;
