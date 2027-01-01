//! Area `media` (`docs/design/media.md`): player choice, transport, volume and keys, output device,
//! Bluetooth and batteries, lyrics, sleep timer and the pause for calls. Pure rules are in `logic`.
//! Not built here yet (docs/findings-pkg-2-12.md): covers and colours, equalizer timer, mixer, views.

pub mod logic;
#[cfg(test)]
mod tests;

use crate::common::{Answer, Ctx, Input, OpId, SystemEvent};
use crate::facts::Fact;
pub use crate::facts::{MediaFact, Peek};
use crate::scheduler::Due;
use holm_base::msg::{Mono, Wall};
use holm_base::text::clean_line;
use holm_platform::{
    BtDevice, KeySet, MediaCommand, MediaKey, Output, PlayStatus, PlayerSnapshot, Topic,
    VolumeCause,
};
pub use logic::System;
use std::collections::BTreeMap;

/// Inputs. The facts of other areas (calls, notch, settings) come as own variants until their senders exist.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Players(Vec<PlayerSnapshot>),
    PlayersFailed,
    MediaCommandDone(OpId, bool),
    PlayerRaised(OpId, bool),
    Volume {
        level: Option<f32>,
        muted: bool,
        cause: VolumeCause,
    },
    OutputsChanged(Vec<Output>),
    OutputChosen(OpId, bool),
    BluetoothChanged,
    Radio(Option<bool>),
    BluetoothList(OpId, Option<Vec<BtDevice>>),
    ConnectDone(OpId, bool),
    RadioDone(OpId, bool),
    Power {
        percent: Option<u8>,
        charging: bool,
        on_mains: bool,
    },
    MediaKey(MediaKey, bool),
    MediaKeysHeld(u8),
    Loudness(f32),
    LoudnessLost,
    LyricsReady(OpId, LyricsAnswer),
    Ui(Intent),
    // Facts from other areas, until their senders exist.
    Settings(Settings),
    CallStarted,
    CallEnded,
    NotchOpened,
    NotchClosed,
    Visibility(Visibility),
}
impl Eq for Event {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LyricsAnswer {
    Found(Vec<(u64, String)>),
    Nothing,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Shown,
    HiddenByChoice,
    HiddenForFullscreen,
}

/// The settings this area reads (`settings.json`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub media_controls: bool,
    pub lyrics: bool,
    pub pause_for_calls: bool,
    pub notch_only_popups: bool,
    pub sleep_timer: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            media_controls: true,
            lyrics: false,
            pause_for_calls: true,
            notch_only_popups: false,
            sleep_timer: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    Play,
    Pause,
    Next,
    Previous,
    Shuffle,
    Repeat,
    SeekDrag(f64),
    SeekRelease(f64),
    SeekClick(f64),
    LyricsLineClicked(usize),
    OpenPlayer,
    VolumeDrag(f32),
    VolumeRelease(f32),
    MuteClicked,
    OutputPicked(String),
    BluetoothSwitch,
    BluetoothDevice(String),
    /// Minutes (15, 30, 60) or none for "Off".
    SleepPicked(Option<u32>),
    MoonSwitch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LyricsRequest {
    Get {
        title: String,
        artist: String,
        album: String,
        length_s: Option<u64>,
    },
    Search {
        title: String,
        artist: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Want(Topic, bool),
    MediaCommand(OpId, String, MediaCommand),
    RaisePlayer(OpId, String),
    SetVolume(f32),
    SetMute(bool),
    ReadOutputs,
    ChooseOutput(OpId, String),
    ReadBluetooth(OpId),
    SetRadio(OpId, bool),
    ConnectDevice(OpId, String, bool),
    ReadPower,
    TakeKeys(KeySet),
    FetchLyrics(OpId, LyricsRequest),
    /// `Setting::Set(SleepTimer, ..)` until the `Data` area's setting effect exists.
    SetSleepTimerSetting(bool),
}
impl Eq for Effect {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    Drag,
    Message,
    Connect,
    DevicePeek,
    Sleep,
    LyricsRetry,
}

impl Event {
    pub fn answer(&self) -> Option<Answer> {
        let op = match self {
            Event::MediaCommandDone(op, _)
            | Event::PlayerRaised(op, _)
            | Event::OutputChosen(op, _)
            | Event::BluetoothList(op, _)
            | Event::ConnectDone(op, _)
            | Event::RadioDone(op, _)
            | Event::LyricsReady(op, _) => *op,
            _ => return None,
        };
        Some(Answer { op, last: true })
    }
    pub fn discard(&self) -> Option<Effect> {
        None
    }
}

impl Effect {
    pub fn starts(&self) -> Option<OpId> {
        match self {
            Effect::MediaCommand(op, ..)
            | Effect::RaisePlayer(op, _)
            | Effect::ChooseOutput(op, _)
            | Effect::ReadBluetooth(op)
            | Effect::SetRadio(op, _)
            | Effect::ConnectDevice(op, ..)
            | Effect::FetchLyrics(op, _) => Some(*op),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Pending {
    Command,
    Raise(String),
    Output(String),
    Connect(String, String, bool),
    Radio(bool),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Lyrics {
    #[default]
    Off,
    Looking {
        op: OpId,
        search: bool,
        get_failed: bool,
    },
    RetryWait,
    Shown(Vec<(u64, String)>),
    Nothing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sleep {
    Off,
    Running { end: Wall, minutes: u32 },
}

type LyricsKey = (String, String, String, Option<u64>);
type LyricLines = Vec<(u64, String)>;
type C<'a> = Ctx<'a, Effect, TimerKey>;

const DRAG_MS: u64 = 35;
const MESSAGE_MS: u64 = 5000;
const CONNECT_MS: u64 = 10_000;
const PEEK_TIMES: [u64; 3] = [2000, 5000, 10_000];
const CALL_LATE_MS: u64 = 1000;
const LYRICS_RETRY_MS: u64 = 10_000;
const LYRICS_CACHE: usize = 64;

pub struct State {
    pub system: System,
    pub settings: Settings,
    players: Vec<PlayerSnapshot>,
    pub chosen: Option<String>,
    pub pressed: Option<bool>,
    track: Option<(String, String, String)>,
    counted: BTreeMap<String, (String, String, String)>,
    playing_sent: bool,
    shown_sent: bool,
    music_sent: bool,
    now_playing: Option<(String, String, String)>,
    pub volume: Option<f32>,
    pub muted: bool,
    drag: Option<(f32, bool, Mono)>,
    pub seek_drag: Option<f64>,
    pub outputs: Vec<Output>,
    pub message: Option<String>,
    open: bool,
    visibility: Visibility,
    pending: BTreeMap<OpId, Pending>,
    reading: Option<OpId>,
    read_again: bool,
    pub radio: Option<bool>,
    pub devices: Option<Vec<BtDevice>>,
    connect_wait: BTreeMap<String, (String, Mono)>,
    device_peeks: BTreeMap<String, Mono>,
    pub power: Option<(Option<u8>, bool)>,
    pub keys: KeySet,
    pub sleep: Sleep,
    pub call_pause: Option<(String, Mono)>,
    pub lyrics: Lyrics,
    lyrics_retry_used: bool,
    lyrics_length_known: bool,
    lyrics_cache: Vec<(LyricsKey, Option<LyricLines>)>,
    pub curve: f32,
    pub peak: f32,
    pub bounce: bool,
}

impl Default for State {
    fn default() -> Self {
        Self::new(System::default())
    }
}

fn fact(ctx: &mut C, f: MediaFact) {
    ctx.raise(Fact::Media(f));
}

/// B1: `connected: None` counts as connected for chips and peeks.
fn linked(d: &BtDevice) -> bool {
    d.connected != Some(false)
}

fn device_peek(d: &BtDevice, percent: u8, low: bool) -> MediaFact {
    MediaFact::Peek(Peek::Device {
        name: d.name.clone(),
        percent,
        low,
    })
}

impl State {
    pub fn new(system: System) -> Self {
        Self {
            system,
            settings: Settings::default(),
            players: Vec::new(),
            chosen: None,
            pressed: None,
            track: None,
            counted: BTreeMap::new(),
            playing_sent: false,
            shown_sent: false,
            music_sent: false,
            now_playing: None,
            volume: None,
            muted: false,
            drag: None,
            seek_drag: None,
            outputs: Vec::new(),
            message: None,
            open: false,
            visibility: Visibility::Shown,
            pending: BTreeMap::new(),
            reading: None,
            read_again: false,
            radio: None,
            devices: None,
            connect_wait: BTreeMap::new(),
            device_peeks: BTreeMap::new(),
            power: None,
            keys: KeySet::default(),
            sleep: Sleep::Off,
            call_pause: None,
            lyrics: Lyrics::Off,
            lyrics_retry_used: false,
            lyrics_length_known: false,
            lyrics_cache: Vec::new(),
            curve: 0.0,
            peak: 0.02,
            bounce: false,
        }
    }

    /// The chosen player (M2), in any status.
    pub fn chosen_player(&self) -> Option<&PlayerSnapshot> {
        let id = self.chosen.as_deref()?;
        self.players.iter().find(|p| p.id == id)
    }

    /// The shown player: chosen, playing or paused, and "Media controls" on (M2, M7).
    pub fn shown(&self) -> Option<&PlayerSnapshot> {
        self.chosen_player()
            .filter(|p| p.status != PlayStatus::Stopped && self.settings.media_controls)
    }

    fn plays(&self) -> bool {
        self.shown()
            .is_some_and(|p| p.status == PlayStatus::Playing)
    }

    /// P3: the play symbol, `pressed` first.
    pub fn shows_playing(&self) -> bool {
        self.pressed.unwrap_or_else(|| self.plays())
    }

    /// P2: the progress texts of the shown player.
    pub fn progress(&self, now: Mono) -> Option<(String, String)> {
        let p = self.shown()?;
        logic::progress_texts(logic::position_now(p, now.0), p.length)
    }

    /// S2: minutes left (0 = "< 1 min"), none without a timer.
    pub fn sleep_left(&self, now: Wall) -> Option<u32> {
        match self.sleep {
            Sleep::Running { end, .. } => Some(logic::sleep_minutes_left(end.0 - now.0)),
            Sleep::Off => None,
        }
    }

    pub fn handle(&mut self, ctx: &mut C, input: Input<'_, Event, TimerKey>) {
        match input {
            Input::Own(e) => self.event(ctx, e),
            Input::Timer(k) => self.timer(ctx, k),
            Input::System(SystemEvent::Started) => {
                for t in [Topic::Media, Topic::Volume, Topic::Power, Topic::Bluetooth] {
                    ctx.emit(Effect::Want(t, true));
                }
                self.read_bluetooth(ctx);
            }
            Input::System(SystemEvent::Resumed { .. } | SystemEvent::ClockChanged) => {
                if let Sleep::Running { end, .. } = self.sleep
                    && ctx.now.wall >= end
                {
                    ctx.disarm(TimerKey::Sleep);
                    self.sleep_end(ctx);
                }
            }
            Input::System(SystemEvent::WorkerDied { ops, .. }) => {
                for &op in ops {
                    self.failed(ctx, op);
                }
            }
            Input::System(_) | Input::Fact(_) => {}
        }
    }

    /// `WorkerDied`: each lost operation ends as its failure answer.
    fn failed(&mut self, ctx: &mut C, op: OpId) {
        let e = match self.pending.get(&op) {
            Some(Pending::Command) => Event::MediaCommandDone(op, false),
            Some(Pending::Raise(_)) => Event::PlayerRaised(op, false),
            Some(Pending::Output(_)) => Event::OutputChosen(op, false),
            Some(Pending::Connect(..)) => Event::ConnectDone(op, false),
            Some(Pending::Radio(_)) => Event::RadioDone(op, false),
            None if matches!(self.lyrics, Lyrics::Looking { op: o, .. } if o == op) => {
                Event::LyricsReady(op, LyricsAnswer::Failed)
            }
            None if self.reading == Some(op) => Event::BluetoothList(op, None),
            None => return,
        };
        self.event(ctx, e);
    }

    fn event(&mut self, ctx: &mut C, e: Event) {
        match e {
            Event::Players(p) => self.players(ctx, p),
            Event::PlayersFailed => {}
            Event::MediaCommandDone(op, ok) => {
                if self.pending.remove(&op) == Some(Pending::Command) && !ok {
                    self.pressed = None;
                }
            }
            Event::PlayerRaised(op, ok) => {
                if let Some(Pending::Raise(name)) = self.pending.remove(&op)
                    && !ok
                {
                    fact(
                        ctx,
                        MediaFact::Peek(Peek::Failure(format!("Can't open {name}"))),
                    );
                }
            }
            Event::Volume {
                level,
                muted,
                cause,
            } => {
                self.volume = level.map(|l| l.clamp(0.0, 1.0));
                self.muted = muted;
                if cause == VolumeCause::Outside
                    && let Some(level) = self.volume
                {
                    fact(ctx, MediaFact::VolumeChanged { level, muted });
                }
                self.keys(ctx);
            }
            Event::OutputsChanged(o) => self.outputs = o,
            Event::OutputChosen(op, ok) => {
                if let Some(Pending::Output(name)) = self.pending.remove(&op)
                    && !ok
                {
                    self.failure(ctx, format!("Can't switch to {name}"));
                }
            }
            Event::BluetoothChanged => self.read_bluetooth(ctx),
            Event::Radio(r) => self.radio = r,
            Event::BluetoothList(op, list) => self.bluetooth_list(ctx, op, list),
            Event::ConnectDone(op, ok) => {
                if let Some(Pending::Connect(id, name, on)) = self.pending.remove(&op) {
                    if !ok {
                        let w = if on { "connect" } else { "disconnect" };
                        self.failure(ctx, format!("Can't {w} {name}"));
                    } else if on {
                        self.connect_wait
                            .insert(id, (name, Mono(ctx.now.mono.0 + CONNECT_MS)));
                        self.arm_earliest(ctx, TimerKey::Connect);
                    }
                }
            }
            Event::RadioDone(op, ok) => {
                if let Some(Pending::Radio(on)) = self.pending.remove(&op)
                    && !ok
                {
                    let w = if on { "on" } else { "off" };
                    self.failure(ctx, format!("Can't turn Bluetooth {w}"));
                }
            }
            Event::Power {
                percent, on_mains, ..
            } => self.power(ctx, percent, on_mains),
            Event::MediaKey(k, _) => self.key(ctx, k),
            Event::MediaKeysHeld(n) => fact(ctx, MediaFact::KeysHeld((n < 7).then_some(n))),
            Event::Loudness(rms) => {
                self.bounce = false;
                (self.curve, self.peak) = logic::loudness_step(rms, self.curve, self.peak);
            }
            Event::LoudnessLost => self.bounce = true,
            Event::LyricsReady(op, a) => self.lyrics_ready(ctx, op, a),
            Event::Ui(i) => self.intent(ctx, i),
            Event::Settings(s) => {
                let old = self.settings;
                self.settings = s;
                if old.media_controls && !s.media_controls {
                    self.forget_sleep(ctx);
                    self.call_pause = None;
                }
                if !s.pause_for_calls {
                    self.call_pause = None;
                }
                self.after_players(ctx);
                self.keys(ctx);
            }
            Event::CallStarted => {
                if self.call_pause.is_none()
                    && self.settings.pause_for_calls
                    && self.plays()
                    && let Some(p) = self.shown().filter(|p| !p.app_name.is_empty())
                {
                    let id = p.id.clone();
                    self.command(ctx, id.clone(), MediaCommand::Pause);
                    self.call_pause = Some((id, ctx.now.mono));
                    fact(ctx, MediaFact::Peek(Peek::CallPause));
                }
            }
            Event::CallEnded => {
                if let Some((id, _)) = self.call_pause.take()
                    && self
                        .players
                        .iter()
                        .any(|p| p.id == id && p.status == PlayStatus::Paused)
                {
                    self.command(ctx, id, MediaCommand::Play);
                }
            }
            Event::NotchOpened => {
                self.open = true;
                ctx.emit(Effect::ReadOutputs);
                ctx.emit(Effect::ReadPower);
                self.read_bluetooth(ctx);
            }
            Event::NotchClosed => {
                self.open = false;
                self.message = None;
                ctx.disarm(TimerKey::Message);
            }
            Event::Visibility(v) => {
                self.visibility = v;
                self.keys(ctx);
            }
        }
    }

    fn players(&mut self, ctx: &mut C, mut list: Vec<PlayerSnapshot>) {
        for p in &mut list {
            p.title = clean_line(&p.title, 200).unwrap_or_default();
            p.artist = clean_line(&p.artist, 200).unwrap_or_default();
            p.album = clean_line(&p.album, 200).unwrap_or_default();
            p.app_name = clean_line(&p.app_name, 100).unwrap_or_default();
        }
        // A2: a late `Playing` of the paused player is ignored; another change to `Playing` ends the pause.
        if let Some((id, at)) = self.call_pause.clone() {
            let late = ctx.now.mono.0 < at.0 + CALL_LATE_MS;
            let was = |pid: &str| {
                self.players
                    .iter()
                    .any(|o| o.id == pid && o.status == PlayStatus::Playing)
            };
            let ends = list
                .iter()
                .any(|p| p.status == PlayStatus::Playing && !was(&p.id) && (p.id != id || !late));
            if ends || !list.iter().any(|p| p.id == id) {
                self.call_pause = None;
            }
        }
        // P3: a reading of the chosen player ends `pressed`.
        if self
            .chosen
            .as_ref()
            .is_some_and(|c| list.iter().any(|p| &p.id == c))
        {
            self.pressed = None;
        }
        let i = logic::choose(self.system, &list, self.chosen.as_deref());
        self.chosen = i.map(|i| list[i].id.clone());
        self.players = list;
        self.after_players(ctx);
        self.keys(ctx);
    }

    /// Facts (M5, M6, P1), track key and lyrics after the players or a setting changed.
    fn after_players(&mut self, ctx: &mut C) {
        let shown = self.shown().cloned();
        let plays = shown
            .as_ref()
            .is_some_and(|p| p.status == PlayStatus::Playing);
        if plays != self.playing_sent {
            self.playing_sent = plays;
            fact(ctx, MediaFact::MediaPlaying(plays));
        }
        if shown.is_some() != self.shown_sent {
            self.shown_sent = shown.is_some();
            fact(ctx, MediaFact::PlayerShown(self.shown_sent));
        }
        // M6 goes on with "Media controls" off, so it reads the chosen player, not the shown one.
        let raw = self
            .chosen_player()
            .filter(|p| p.status == PlayStatus::Playing)
            .cloned();
        if raw.is_some() != self.music_sent {
            self.music_sent = raw.is_some();
            fact(ctx, MediaFact::MusicPlaying(self.music_sent));
        }
        let np = raw
            .as_ref()
            .map(|p| (p.title.clone(), p.artist.clone(), p.app_name.clone()));
        if np != self.now_playing {
            self.now_playing = np.clone();
            fact(ctx, MediaFact::NowPlaying(np));
        }
        if let Some(p) = &raw {
            let key = (p.app_name.clone(), p.title.clone(), p.artist.clone());
            if !p.title.is_empty() && self.counted.get(&p.id) != Some(&key) {
                self.counted.insert(p.id.clone(), key);
                fact(ctx, MediaFact::SongCounted);
            }
        }
        let key = shown
            .as_ref()
            .map(|p| (p.app_name.clone(), p.title.clone(), p.artist.clone()));
        if key != self.track {
            self.track = key;
            if self.seek_drag.take().is_some() {
                fact(ctx, MediaFact::SliderDragged(false));
            }
            self.lyrics_retry_used = false;
            self.lyrics_lookup(ctx);
        } else if !self.settings.lyrics || shown.is_none() {
            if self.lyrics != Lyrics::Off {
                self.lyrics_off(ctx);
            }
        } else if self.lyrics == Lyrics::Off
            || (!self.lyrics_length_known && shown.as_ref().is_some_and(|p| p.length.is_some()))
        {
            self.lyrics_lookup(ctx);
        }
    }

    fn command(&mut self, ctx: &mut C, player: String, c: MediaCommand) {
        let op = ctx.next_op();
        self.pending.insert(op, Pending::Command);
        ctx.emit(Effect::MediaCommand(op, player, c));
    }

    /// O3, B3: the failure line in the open notch, else a peek.
    fn failure(&mut self, ctx: &mut C, text: String) {
        if self.open {
            self.message = Some(text);
            ctx.arm(
                TimerKey::Message,
                Due::mono(Mono(ctx.now.mono.0 + MESSAGE_MS), 0),
            );
        } else {
            fact(ctx, MediaFact::Peek(Peek::Failure(text)));
        }
    }

    fn intent(&mut self, ctx: &mut C, i: Intent) {
        let shown = self.shown().cloned();
        match i {
            Intent::Play | Intent::Pause | Intent::Next | Intent::Previous => {
                let Some(p) = shown else { return };
                let (c, offered) = match i {
                    Intent::Play => (MediaCommand::Play, p.play_pause),
                    Intent::Pause => (MediaCommand::Pause, p.play_pause),
                    Intent::Next => (MediaCommand::Next, p.next),
                    _ => (MediaCommand::Previous, p.previous),
                };
                if !offered {
                    return;
                }
                match c {
                    MediaCommand::Play => {
                        self.pressed = Some(true);
                        self.call_pause = None;
                    }
                    MediaCommand::Pause => self.pressed = Some(false),
                    _ => {}
                }
                self.command(ctx, p.id, c);
            }
            Intent::Shuffle => {
                if let Some(p) = shown
                    && let Some(s) = p.shuffle
                {
                    self.command(ctx, p.id, MediaCommand::Shuffle(!s));
                }
            }
            Intent::Repeat => {
                if let Some(p) = shown
                    && let Some(r) = p.repeat
                {
                    self.command(ctx, p.id, MediaCommand::Repeat(logic::next_repeat(r)));
                }
            }
            Intent::SeekDrag(f) => {
                if shown.is_some_and(|p| p.can_seek && p.length.is_some()) {
                    if self.seek_drag.is_none() {
                        fact(ctx, MediaFact::SliderDragged(true));
                    }
                    self.seek_drag = Some(f.clamp(0.0, 1.0));
                }
            }
            Intent::SeekRelease(f) | Intent::SeekClick(f) => {
                if self.seek_drag.take().is_some() {
                    fact(ctx, MediaFact::SliderDragged(false));
                }
                if let Some(p) = shown.filter(|p| p.can_seek)
                    && let Some(l) = p.length
                {
                    let at = (f.clamp(0.0, 1.0) * l as f64) as u64;
                    self.command(ctx, p.id, MediaCommand::Seek(at));
                }
            }
            Intent::LyricsLineClicked(i) => {
                if let (Some(p), Lyrics::Shown(lines)) =
                    (shown.filter(|p| p.can_seek), &self.lyrics)
                {
                    let pos = logic::position_now(&p, ctx.now.mono.0);
                    let (cur, _) = logic::current_line(lines, pos, p.length);
                    if Some(i) != cur
                        && let Some(&(t, _)) = lines.get(i)
                    {
                        self.command(ctx, p.id, MediaCommand::Seek(t));
                    }
                }
            }
            Intent::OpenPlayer => {
                if let Some(p) = shown.filter(|p| p.can_raise) {
                    let op = ctx.next_op();
                    self.pending.insert(op, Pending::Raise(p.app_name.clone()));
                    ctx.emit(Effect::RaisePlayer(op, p.id));
                    fact(ctx, MediaFact::CloseNotch);
                }
            }
            Intent::VolumeDrag(l) => {
                let l = l.clamp(0.0, 1.0);
                if self.drag.is_none() {
                    fact(ctx, MediaFact::SliderDragged(true));
                }
                self.unmute_for(ctx, l);
                self.volume = Some(l);
                let now = ctx.now.mono;
                match self.drag {
                    Some((_, _, last)) if now.0 < last.0 + DRAG_MS => {
                        self.drag = Some((l, true, last));
                        ctx.arm(TimerKey::Drag, Due::mono(Mono(last.0 + DRAG_MS), 0));
                    }
                    _ => {
                        self.drag = Some((l, false, now));
                        ctx.emit(Effect::SetVolume(l));
                    }
                }
            }
            Intent::VolumeRelease(l) => {
                let l = l.clamp(0.0, 1.0);
                if self.drag.take().is_some() {
                    fact(ctx, MediaFact::SliderDragged(false));
                }
                ctx.disarm(TimerKey::Drag);
                self.unmute_for(ctx, l);
                self.volume = Some(l);
                ctx.emit(Effect::SetVolume(l));
            }
            Intent::MuteClicked => {
                self.muted = !self.muted;
                ctx.emit(Effect::SetMute(self.muted));
            }
            Intent::OutputPicked(id) => {
                let Some(o) = self.outputs.iter().find(|o| o.id == id) else {
                    return;
                };
                if o.current {
                    return;
                }
                let op = ctx.next_op();
                self.pending.insert(op, Pending::Output(o.name.clone()));
                ctx.emit(Effect::ChooseOutput(op, id));
            }
            Intent::BluetoothSwitch => {
                let Some(on) = self.radio else { return };
                let op = ctx.next_op();
                self.pending.insert(op, Pending::Radio(!on));
                ctx.emit(Effect::SetRadio(op, !on));
            }
            Intent::BluetoothDevice(id) => {
                let Some(d) = self.devices.iter().flatten().find(|d| d.id == id).cloned() else {
                    return;
                };
                if !d.can_connect {
                    return;
                }
                // The menu counts `None` as not connected (B1).
                let on = d.connected != Some(true);
                self.connect_wait.remove(&id);
                let op = ctx.next_op();
                self.pending
                    .insert(op, Pending::Connect(id.clone(), d.name, on));
                ctx.emit(Effect::ConnectDevice(op, id, on));
            }
            Intent::SleepPicked(m) => self.sleep_pick(ctx, m),
            Intent::MoonSwitch => {
                self.settings.sleep_timer = !self.settings.sleep_timer;
                ctx.emit(Effect::SetSleepTimerSetting(self.settings.sleep_timer));
                ctx.raise(Fact::SettingsChanged);
            }
        }
    }

    /// V3: moving above 0 while muted unmutes.
    fn unmute_for(&mut self, ctx: &mut C, l: f32) {
        if self.muted && l > 0.0 {
            self.muted = false;
            ctx.emit(Effect::SetMute(false));
        }
    }

    /// K2.
    fn key(&mut self, ctx: &mut C, k: MediaKey) {
        match k {
            MediaKey::VolumeUp | MediaKey::VolumeDown => {
                let Some(l) = self.volume else { return };
                if self.muted {
                    self.muted = false;
                    ctx.emit(Effect::SetMute(false));
                }
                let l = logic::volume_step(l, k == MediaKey::VolumeUp);
                self.volume = Some(l);
                ctx.emit(Effect::SetVolume(l));
                fact(
                    ctx,
                    MediaFact::VolumeChanged {
                        level: l,
                        muted: false,
                    },
                );
            }
            MediaKey::Mute => {
                self.muted = !self.muted;
                ctx.emit(Effect::SetMute(self.muted));
                if let Some(level) = self.volume {
                    fact(
                        ctx,
                        MediaFact::VolumeChanged {
                            level,
                            muted: self.muted,
                        },
                    );
                }
            }
            _ => {
                let Some(p) = self.chosen_player().cloned() else {
                    return;
                };
                let (c, offered) = match k {
                    MediaKey::Next => (MediaCommand::Next, p.next),
                    MediaKey::Previous => (MediaCommand::Previous, p.previous),
                    MediaKey::Stop => (MediaCommand::Pause, p.play_pause),
                    _ if p.status == PlayStatus::Playing => (MediaCommand::Pause, p.play_pause),
                    _ => (MediaCommand::Play, p.play_pause),
                };
                if offered {
                    if c == MediaCommand::Play {
                        self.call_pause = None;
                    }
                    self.command(ctx, p.id, c);
                }
            }
        }
    }

    /// K1: the keys Holm takes, sent on each change.
    fn keys(&mut self, ctx: &mut C) {
        const ALL: [MediaKey; 7] = [
            MediaKey::VolumeUp,
            MediaKey::VolumeDown,
            MediaKey::Mute,
            MediaKey::Next,
            MediaKey::Previous,
            MediaKey::Stop,
            MediaKey::PlayPause,
        ];
        let mut set = KeySet::default();
        if self.settings.notch_only_popups && self.visibility != Visibility::HiddenByChoice {
            let (vol, media) = ALL.split_at(3);
            let take: &[MediaKey] = match self.system {
                System::Linux => &ALL,
                System::Windows if self.visibility == Visibility::HiddenForFullscreen => &[],
                System::Windows => {
                    if self.volume.is_some() {
                        vol.iter().for_each(|&k| set = set.with(k));
                    }
                    if self.chosen.is_some() { media } else { &[] }
                }
            };
            take.iter().for_each(|&k| set = set.with(k));
        }
        if set != self.keys {
            self.keys = set;
            ctx.emit(Effect::TakeKeys(set));
        }
    }

    /// B1: only one reading runs; a notice during it causes exactly one more.
    fn read_bluetooth(&mut self, ctx: &mut C) {
        if self.reading.is_some() {
            self.read_again = true;
            return;
        }
        let op = ctx.next_op();
        self.reading = Some(op);
        ctx.emit(Effect::ReadBluetooth(op));
    }

    fn bluetooth_list(&mut self, ctx: &mut C, op: OpId, list: Option<Vec<BtDevice>>) {
        if self.reading != Some(op) {
            return;
        }
        self.reading = None;
        if let Some(new) = list {
            let first = self.devices.is_none();
            let old = self.devices.take().unwrap_or_default();
            let now = ctx.now.mono;
            for d in &new {
                let before = old.iter().find(|o| o.id == d.id);
                let was = before.is_some_and(linked);
                if d.connected == Some(true) {
                    self.connect_wait.remove(&d.id);
                }
                if !linked(d) {
                    self.device_peeks.remove(&d.id);
                    continue;
                }
                if !was && !first {
                    // B6: a device connects.
                    match d.battery {
                        Some(b) if !self.open => fact(ctx, device_peek(d, b, false)),
                        Some(_) => {}
                        None => {
                            self.device_peeks.insert(d.id.clone(), now);
                        }
                    }
                    continue;
                }
                let Some(b) = d.battery else { continue };
                if self.device_peeks.remove(&d.id).is_some() {
                    if !self.open {
                        fact(ctx, device_peek(d, b, false));
                    }
                } else if !self.open
                    && b <= 15
                    && before.and_then(|o| o.battery).is_some_and(|o| o > 15)
                {
                    fact(ctx, device_peek(d, b, true));
                }
            }
            // The answer to the reading asked at 10 s is the last one for a device still without a level.
            self.device_peeks
                .retain(|id, t| now.0 < t.0 + PEEK_TIMES[2] && new.iter().any(|d| &d.id == id));
            self.connect_wait
                .retain(|id, _| new.iter().any(|d| &d.id == id));
            self.devices = Some(new);
            self.arm_earliest(ctx, TimerKey::DevicePeek);
        }
        if std::mem::take(&mut self.read_again) {
            self.read_bluetooth(ctx);
        }
    }

    /// B3, B6: one timer key holds the earliest open time.
    fn arm_earliest(&mut self, ctx: &mut C, key: TimerKey) {
        let now = ctx.now.mono.0;
        let next = match key {
            TimerKey::Connect => self.connect_wait.values().map(|(_, t)| t.0).min(),
            _ => self
                .device_peeks
                .values()
                .flat_map(|t| PEEK_TIMES.iter().map(move |d| t.0 + d))
                .filter(|&t| t > now)
                .min(),
        };
        match next {
            Some(t) => ctx.arm(key, Due::mono(Mono(t), 0)),
            None => ctx.disarm(key),
        }
    }

    /// B5.
    fn power(&mut self, ctx: &mut C, percent: Option<u8>, on_mains: bool) {
        let old = self.power.replace((percent, on_mains));
        let (Some(p), Some((old_p, old_mains))) = (percent, old) else {
            return;
        };
        if on_mains && !old_mains {
            fact(ctx, MediaFact::Peek(Peek::Charging(p)));
        } else if !on_mains
            && let Some(o) = old_p
            && [20, 10, 5].iter().any(|&t| o > t && p <= t)
        {
            fact(ctx, MediaFact::Peek(Peek::LowBattery(p)));
        }
    }

    /// S1.
    fn sleep_pick(&mut self, ctx: &mut C, m: Option<u32>) {
        match m {
            Some(m) if self.shown().is_some() => {
                let end = Wall(ctx.now.wall.0 + m as i64 * 60_000);
                self.sleep = Sleep::Running { end, minutes: m };
                ctx.arm(TimerKey::Sleep, Due::wall(end, 0));
                if !self.open {
                    fact(ctx, MediaFact::Peek(Peek::SleepStarted(m)));
                }
            }
            Some(_) => {}
            None => self.forget_sleep(ctx),
        }
    }

    fn forget_sleep(&mut self, ctx: &mut C) {
        if self.sleep != Sleep::Off {
            self.sleep = Sleep::Off;
            ctx.disarm(TimerKey::Sleep);
        }
    }

    /// S3.
    fn sleep_end(&mut self, ctx: &mut C) {
        if self.sleep == Sleep::Off {
            return;
        }
        self.sleep = Sleep::Off;
        if self.plays()
            && let Some(id) = self.chosen.clone()
        {
            self.command(ctx, id, MediaCommand::Pause);
            fact(ctx, MediaFact::Peek(Peek::SleepEnded));
        }
    }

    fn lyrics_key(&self) -> Option<LyricsKey> {
        let p = self.shown()?;
        (!p.title.is_empty() && !p.artist.is_empty()).then(|| {
            (
                p.title.clone(),
                p.artist.clone(),
                p.album.clone(),
                p.length.map(|l| l / 1000),
            )
        })
    }

    fn lyrics_off(&mut self, ctx: &mut C) {
        if let Lyrics::Looking { op, .. } = self.lyrics {
            ctx.cancel(op);
        }
        ctx.disarm(TimerKey::LyricsRetry);
        self.lyrics = Lyrics::Off;
    }

    /// L1: look up (cache, else `Get`).
    fn lyrics_lookup(&mut self, ctx: &mut C) {
        if self.lyrics != Lyrics::Off {
            self.lyrics_off(ctx);
        }
        if !self.settings.lyrics {
            return;
        }
        let Some(key) = self.lyrics_key() else { return };
        self.lyrics_length_known = key.3.is_some();
        if let Some((_, hit)) = self.lyrics_cache.iter().find(|(k, _)| *k == key) {
            self.lyrics = hit.clone().map_or(Lyrics::Nothing, Lyrics::Shown);
            return;
        }
        let op = ctx.next_op();
        self.lyrics = Lyrics::Looking {
            op,
            search: false,
            get_failed: false,
        };
        let (title, artist, album, len) = key;
        let length_s = len.filter(|&l| l >= 5);
        ctx.emit(Effect::FetchLyrics(
            op,
            LyricsRequest::Get {
                title,
                artist,
                album,
                length_s,
            },
        ));
    }

    fn lyrics_cache_put(&mut self, v: Option<Vec<(u64, String)>>) {
        if let Some(k) = self.lyrics_key() {
            self.lyrics_cache.retain(|(o, _)| *o != k);
            if self.lyrics_cache.len() == LYRICS_CACHE {
                self.lyrics_cache.remove(0);
            }
            self.lyrics_cache.push((k, v));
        }
    }

    /// L3 and the lyrics table.
    fn lyrics_ready(&mut self, ctx: &mut C, op: OpId, a: LyricsAnswer) {
        let Lyrics::Looking {
            op: o,
            search,
            get_failed,
        } = self.lyrics
        else {
            return;
        };
        if o != op {
            return;
        }
        match a {
            LyricsAnswer::Found(lines) => {
                self.lyrics_cache_put(Some(lines.clone()));
                self.lyrics = Lyrics::Shown(lines);
            }
            a if !search => {
                let Some((title, artist, ..)) = self.lyrics_key() else {
                    return;
                };
                let op = ctx.next_op();
                self.lyrics = Lyrics::Looking {
                    op,
                    search: true,
                    get_failed: a == LyricsAnswer::Failed,
                };
                let artist = logic::first_artist(&artist).to_owned();
                ctx.emit(Effect::FetchLyrics(
                    op,
                    LyricsRequest::Search { title, artist },
                ));
            }
            LyricsAnswer::Nothing if !get_failed => {
                self.lyrics_cache_put(None);
                self.lyrics = Lyrics::Nothing;
            }
            _ if !self.lyrics_retry_used => {
                self.lyrics_retry_used = true;
                self.lyrics = Lyrics::RetryWait;
                ctx.arm(
                    TimerKey::LyricsRetry,
                    Due::mono(Mono(ctx.now.mono.0 + LYRICS_RETRY_MS), 0),
                );
            }
            _ => self.lyrics = Lyrics::Nothing,
        }
    }

    fn timer(&mut self, ctx: &mut C, k: TimerKey) {
        let now = ctx.now.mono;
        match k {
            TimerKey::Drag => {
                if let Some((l, true, _)) = self.drag {
                    self.drag = Some((l, false, now));
                    ctx.emit(Effect::SetVolume(l));
                }
            }
            TimerKey::Message => self.message = None,
            TimerKey::Connect => {
                let due: Vec<(String, String)> = self
                    .connect_wait
                    .iter()
                    .filter(|(_, (_, t))| t.0 <= now.0)
                    .map(|(id, (n, _))| (id.clone(), n.clone()))
                    .collect();
                for (id, name) in due {
                    self.connect_wait.remove(&id);
                    let off = self
                        .devices
                        .iter()
                        .flatten()
                        .any(|d| d.id == id && d.connected == Some(false));
                    if off {
                        self.failure(ctx, format!("Can't connect {name}"));
                    }
                }
                self.arm_earliest(ctx, TimerKey::Connect);
            }
            TimerKey::DevicePeek => {
                self.read_bluetooth(ctx);
                self.arm_earliest(ctx, TimerKey::DevicePeek);
            }
            TimerKey::Sleep => self.sleep_end(ctx),
            TimerKey::LyricsRetry => {
                if self.lyrics == Lyrics::RetryWait {
                    self.lyrics = Lyrics::Off;
                    self.lyrics_lookup(ctx);
                }
            }
        }
    }
}
