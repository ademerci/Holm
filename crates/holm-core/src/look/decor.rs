//! `Decor` of `docs/design/winter-and-verity.md`: Verity (V1 to V11), the greeting (G1) and winter (W1 to W12).
//! The facts of other areas and the settings come as this area's events until their owners send them (as area
//! `outside` does, `docs/findings-pkg-3-6.md`). Local time is the program clock plus the zone offset in minutes.

use super::{Effect, Raised, TimerKey};
use crate::common::Ctx;
use crate::scheduler::Due;
use holm_base::msg::{Mono, Now, Wall};
use holm_base::time::{Time, UNIX_TICKS, Zone};
use holm_tools::weather::Kind;
use holm_view::decor::{
    DecorView, Eyes, Flake, Flakes, Mouth, SceneView, Sleigh, Sparkle, Text, VerityView,
};
use std::f32::consts::PI;

type C<'a> = Ctx<'a, Effect, TimerKey>;

/// Tick and frame period (V11, W12).
pub const PERIOD: u64 = 33;
const HINT: &str = "Verity: click to pet her, drag to throw her, right-click to feed her";
const H: i64 = 3_600_000;
const DAY: i64 = 24 * H;

/// 64-bit SplitMix (conflict 1). Never for anything secret.
#[derive(Clone, Debug, Default)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + self.unit() * (b - a)
    }
    fn ms(&mut self, a: f64, b: f64) -> u64 {
        (self.range(a, b) * 1000.0) as u64
    }
}

/// A local date.
pub type Date = (i32, u8, u8);

/// Local clock parts of a wall time: date, seconds of the day, milliseconds of the second.
fn local(wall: Wall, offset: i32) -> (Date, i64, i64) {
    let ms = wall.0 + i64::from(offset) * 60_000;
    let days = ms.div_euclid(DAY);
    let of_day = ms.rem_euclid(DAY);
    // Days since 1970 to a civil date (Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    ((y as i32, m as u8, d as u8), of_day / 1000, of_day % 1000)
}

/// The wall time of local `sec` seconds after the local midnight that starts the day of `wall`.
fn at_local(wall: Wall, offset: i32, sec: i64) -> Wall {
    let off = i64::from(offset) * 60_000;
    let ms = wall.0 + off;
    Wall(ms - ms.rem_euclid(DAY) + sec * 1000 - off)
}

/// `VerityFedAt` as written (`formats-files.md`: local time with its offset).
pub fn write_local(wall: Wall, offset: i32) -> String {
    let ticks = (wall.0 + i64::from(offset) * 60_000) * 10_000 + UNIX_TICKS;
    Time {
        ticks,
        zone: Zone::Local(offset),
    }
    .write()
}

/// S3 `WinterDay`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinterDay {
    Off,
    December,
    NewYearMinute,
}

pub fn winter_day(date: Date, sec: i64) -> WinterDay {
    match date {
        (_, 12, _) => WinterDay::December,
        (_, 1, 1) if sec < 60 => WinterDay::NewYearMinute,
        _ => WinterDay::Off,
    }
}

/// S2 `Mood`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Happy,
    Dancing,
    Asleep,
    Hungry,
    Awake,
}

/// S2, first that fits. `pet`: wall time of the last pet still within 2.5 s.
pub fn mood(happy: bool, music: bool, hour: i64, fed: Option<Wall>, now: Wall) -> Mood {
    if happy {
        Mood::Happy
    } else if music {
        Mood::Dancing
    } else if !(7..23).contains(&hour) {
        Mood::Asleep
    } else if fed.is_some_and(|f| now.0 - f.0 >= 8 * H) {
        Mood::Hungry
    } else {
        Mood::Awake
    }
}

/// G1: the first name of a profile name, or none.
pub fn first_name(profile: &str) -> Option<String> {
    let word = profile.trim().split(' ').next()?;
    let n = word.chars().count();
    let ok = (1..=20).contains(&n)
        && word.chars().all(|c| {
            c == '-' || c == '\'' || (u32::from(c) <= 0xFFFF && holm_base::text::is_letter(c))
        });
    ok.then(|| word.to_owned())
}

/// G1: the greeting key of an hour.
pub fn greeting_key(hour: i64) -> &'static str {
    match hour {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        18..=22 => "Good evening",
        _ => "Hello, night owl",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Floor {
    pub width: f32,
    pub controls: Vec<(f32, f32)>,
}

impl Floor {
    /// V6: the free stretches, then their ranges.
    pub fn ranges(&self) -> Vec<(f32, f32)> {
        let mut c = self.controls.clone();
        c.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = Vec::new();
        let mut from = 0.0f32;
        for (l, r) in c {
            let (l, r) = (l - 4.0, r + 4.0);
            if l - from >= 30.0 {
                out.push((from, l.min(self.width)));
            }
            from = from.max(r);
        }
        if self.width - from >= 30.0 {
            out.push((from, self.width));
        }
        if out.is_empty() {
            out.push((0.0, self.width));
        }
        out.into_iter().map(|(a, b)| (a + 15.0, b - 15.0)).collect()
    }
    fn inside(&self, x: f32) -> bool {
        self.ranges()
            .iter()
            .any(|&(a, b)| x >= a - 0.5 && x <= b + 0.5)
    }
    /// Her stretch's range: the one nearest to `x`.
    fn range_of(&self, x: f32) -> (f32, f32) {
        let d = |r: &(f32, f32)| {
            if x < r.0 {
                r.0 - x
            } else if x > r.1 {
                x - r.1
            } else {
                0.0
            }
        };
        self.ranges()
            .into_iter()
            .min_by(|a, b| d(a).total_cmp(&d(b)))
            .unwrap_or((15.0, self.width - 15.0))
    }
    fn nearest(&self, x: f32) -> f32 {
        clamp(x, self.range_of(x))
    }
    fn keep(&self, x: f32) -> f32 {
        x.clamp(
            15.0f32.min(self.width / 2.0),
            (self.width - 15.0).max(self.width / 2.0),
        )
    }
}

fn clamp(x: f32, (a, b): (f32, f32)) -> f32 {
    if a > b { (a + b) / 2.0 } else { x.clamp(a, b) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Resting { t: f32, rest: f32 },
    Hopping { from: f32, to: f32, t: f32 },
    Somersault { t: f32 },
    Held,
    Flying,
    Eating { t: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub x: f32,
    pub lift: f32,
    pub vx: f32,
    pub vy: f32,
    pub angle: f32,
    pub squash: f32,
    pub facing: f32,
    pub phase: Phase,
    pub landed: f32,
    pub clock: f32,
}

impl Default for Body {
    fn default() -> Self {
        Body {
            x: 0.0,
            lift: 0.0,
            vx: 0.0,
            vy: 0.0,
            angle: 0.0,
            squash: 0.0,
            facing: 1.0,
            phase: Phase::Resting { t: 0.0, rest: 1.0 },
            landed: 1.0,
            clock: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Open,
    ClosedRoom,
    Elsewhere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Surprised,
    Cheer,
    Yawn,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pointer {
    Moved(Option<(f32, f32)>),
    Pressed(f32, f32),
    Released,
    Lost,
}

/// Settings this document reads (*State*).
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub show: bool,
    pub closed: bool,
    pub bits: i32,
    pub logo_hat: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            show: false,
            closed: false,
            bits: holm_view::decor::WINTER_DEFAULT,
            logo_hat: true,
        }
    }
}

impl Settings {
    /// The members of a read `settings.json` (`holm_data::settings::read`), defaults for missing or wrong ones.
    pub fn of(doc: &holm_data::doc::Doc) -> Self {
        let raw = |n: &str| {
            doc.get(n)
                .map(|v| v.raw.clone())
                .or_else(|| holm_data::settings::f1_default(n))
        };
        let flag = |n: &str, d: bool| raw(n).map_or(d, |r| r == "true");
        Settings {
            show: flag("ShowVerity", false),
            closed: flag("VerityInClosedNotch", false),
            bits: raw("WinterFeatures")
                .and_then(|r| r.parse().ok())
                .unwrap_or(holm_view::decor::WINTER_DEFAULT),
            logo_hat: flag("WinterSidebarHat", true),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum In {
    /// `Started`: settings, `VerityFedAt`, `WinterSleighSeen`, zone offset in minutes.
    Started {
        settings: Settings,
        fed: Option<Wall>,
        sleigh: Option<Date>,
        offset: i32,
    },
    /// `SettingsChanged`; `user`: origin `User` at this computer (not sync).
    Settings {
        settings: Settings,
        user: bool,
    },
    /// `ClockChanged` with the new zone offset.
    Clock(i32),
    Resumed,
    Floor(Option<Floor>),
    Pointer(Pointer),
    Feed,
    Pet,
    Spot(Spot),
    Music(bool),
    Volume {
        level: u8,
        muted: bool,
    },
    MessageHeard,
    Achievement,
    Weather(Option<Kind>),
    Hub {
        open: bool,
        minimized: bool,
        locked: bool,
    },
    Animations(bool),
    ProfileName(Option<String>),
}

// The core's `Event` needs `Eq`; `Decor::handle` drops any `In` carrying a non-finite number, so none is kept.
impl Eq for In {}

impl In {
    fn finite(&self) -> bool {
        let ok = |v: &[f32]| v.iter().all(|x| x.is_finite());
        match self {
            In::Floor(Some(f)) => ok(&[f.width]) && f.controls.iter().all(|&(a, b)| ok(&[a, b])),
            In::Pointer(Pointer::Moved(Some((x, y)))) | In::Pointer(Pointer::Pressed(x, y)) => {
                ok(&[*x, *y])
            }
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cookie {
    x: f32,
    height: f32,
    speed: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Armed {
    Every,
    Once(Mono),
    OnceWall(Wall),
}

#[derive(Debug, Default)]
struct Press {
    at: (f32, f32),
    sample: (f32, f32, u64),
    speed: (f32, f32),
    last_move: u64,
}

#[derive(Debug, Default)]
pub struct Decor {
    started: bool,
    set: Settings,
    offset: i32,
    fed: Option<Wall>,
    sleigh_seen: Option<Date>,
    rng: Rng,
    // Facts.
    spot: Option<Spot>,
    music: bool,
    weather: Option<Kind>,
    hub: (bool, bool, bool),
    anim_off: bool,
    profile: Option<String>,
    // Verity.
    pub body: Body,
    floor: Option<Floor>,
    last_floor: Option<Floor>,
    gaze: f32,
    had_floor: bool,
    floor_gone: bool,
    pointer: Option<(f32, f32)>,
    press: Option<Press>,
    cue: Option<(Cue, u64)>,
    hearts: Option<u64>,
    pet: Option<(u64, Wall)>,
    blink: Option<u64>,
    blink_end: Option<u64>,
    yawn: Option<u64>,
    hop_next: Option<u64>,
    hop: Option<u64>,
    dance_since: Option<u64>,
    mark: Option<f32>,
    cookie: Option<Cookie>,
    prints: Vec<(f32, f32, u64)>,
    snowball: Option<(u64, f32, f32, f32)>,
    volume: Option<u8>,
    last_tick: Option<u64>,
    // Winter.
    flakes: Option<([Flake; 44], [Flake; 44])>,
    seen: [(f32, Option<u64>); 2],
    sleigh: Option<u64>,
    colours: Option<bool>,
    armed: [Option<Armed>; 3],
}

fn mono(now: Now) -> u64 {
    now.mono.0
}

impl Decor {
    pub fn handle(&mut self, c: &mut C, e: In) {
        if !e.finite() {
            return; // a NaN or infinite place would poison Verity's body for good
        }
        let now = c.now;
        match e {
            In::Started {
                settings,
                fed,
                sleigh,
                offset,
            } => {
                let mut s = [0u8; 8];
                s.copy_from_slice(&c.seed.0[..8]);
                self.rng = Rng::new(u64::from_le_bytes(s));
                let make = |rng: &mut Rng| {
                    std::array::from_fn(|i| Flake {
                        x: ((i as f64 + rng.unit()) / 44.0) as f32,
                        y: rng.unit() as f32,
                        speed: rng.range(14.0, 33.0) as f32,
                        phase: rng.range(0.0, std::f64::consts::TAU) as f32,
                        size: rng.range(0.7, 1.85) as f32,
                    })
                };
                let a = make(&mut self.rng);
                let b = make(&mut self.rng);
                self.flakes = Some((a, b));
                self.started = true;
                self.set = settings;
                self.fed = fed;
                self.sleigh_seen = sleigh;
                self.offset = offset;
            }
            In::Settings { settings, user } => {
                let was = self.set.show;
                self.set = settings;
                if !was && self.set.show && user {
                    c.emit(Effect::Raise(Raised::Counted("verity", 1)));
                    if self.fed.is_none() {
                        self.fed = Some(now.wall);
                        self.save_fed(c);
                    }
                }
                if was && !self.set.show {
                    self.switch_off();
                }
            }
            In::Clock(offset) => self.offset = offset,
            In::Resumed => {}
            In::Floor(f) => self.set_floor(f, now),
            In::Pointer(p) => self.pointer_event(c, p),
            In::Feed => self.feed(c),
            In::Pet => {
                if self.body.phase != Phase::Held {
                    self.pet(now, false)
                }
            }
            In::Spot(s) => self.spot = Some(s),
            In::Music(m) => self.music = m,
            In::Volume { level, muted } => {
                let v = if muted { 0 } else { level };
                if self.volume.is_some_and(|l| l < 90) && v >= 90 {
                    self.react(now, Cue::Surprised);
                }
                self.volume = Some(v);
            }
            In::MessageHeard => self.react(now, Cue::Surprised),
            In::Achievement => self.react(now, Cue::Cheer),
            In::Weather(k) => self.weather = k,
            In::Hub {
                open,
                minimized,
                locked,
            } => self.hub = (open, minimized, locked),
            In::Animations(on) => self.animations(c, on),
            In::ProfileName(n) => self.profile = n,
        }
        self.settle(c);
    }

    /// `VerityTick`, `DecorStep`, `DecorFrame`.
    pub fn timer(&mut self, c: &mut C, k: TimerKey) {
        let m = mono(c.now);
        match k {
            TimerKey::VerityTick => {
                if matches!(self.armed[0], Some(Armed::Once(_))) {
                    self.armed[0] = None;
                }
                if self.ticking() {
                    let dt = self
                        .last_tick
                        .map_or(PERIOD, |l| m.saturating_sub(l))
                        .min(100) as f32
                        / 1000.0;
                    self.last_tick = Some(m);
                    self.tick(c, dt);
                }
            }
            TimerKey::DecorStep => self.armed[1] = None,
            TimerKey::DecorFrame => {}
        }
        self.settle(c);
    }

    fn save_fed(&self, c: &mut C) {
        if let Some(f) = self.fed {
            c.emit(Effect::Save("VerityFedAt", write_local(f, self.offset)));
        }
    }

    // ---- facts worked out ----

    fn anim(&self) -> bool {
        !self.anim_off
    }
    fn open_seen(&self) -> bool {
        self.set.show && self.spot == Some(Spot::Open) && self.floor.is_some()
    }
    fn closed_seen(&self) -> bool {
        self.set.show && self.set.closed && self.spot == Some(Spot::ClosedRoom)
    }
    fn seen(&self) -> bool {
        self.open_seen() || self.closed_seen()
    }
    fn clock(&self, wall: Wall) -> (Date, i64) {
        let (d, s, _) = local(wall, self.offset);
        (d, s)
    }
    fn happy(&self, now: Now) -> bool {
        self.pet
            .is_some_and(|(m, w)| w <= now.wall && mono(now) < m + 2500)
    }
    pub fn mood(&self, now: Now) -> Mood {
        let (_, s) = self.clock(now.wall);
        mood(self.happy(now), self.music, s / 3600, self.fed, now.wall)
    }
    fn cue(&self, m: u64) -> Option<(Cue, u64)> {
        self.cue.filter(|&(_, until)| m < until)
    }
    fn day(&self, wall: Wall) -> WinterDay {
        let (d, s) = self.clock(wall);
        winter_day(d, s)
    }
    /// W2: an effect runs.
    pub fn on(&self, bit: u8, wall: Wall) -> bool {
        let (d, s) = self.clock(wall);
        let day = winter_day(d, s);
        let set = self.set.bits & (1 << bit) != 0 && bit != 4 && bit < 16;
        set && match bit {
            9 => day != WinterDay::Off,
            10 => day == WinterDay::NewYearMinute && s < 10,
            11 => d.1 == 12 && d.2 == 24,
            _ => day == WinterDay::December,
        }
    }
    fn notch_seen(&self) -> bool {
        self.spot == Some(Spot::Open)
    }
    fn window_seen(&self) -> bool {
        self.hub.0 && !self.hub.1 && !self.hub.2
    }
    fn ticking(&self) -> bool {
        self.anim() && self.open_seen()
    }
    fn closed_busy(&self, now: Now) -> bool {
        let m = mono(now);
        self.closed_seen()
            && self.anim()
            && (self.mood(now) == Mood::Dancing
                || self.hop.is_some_and(|h| m < h + 500)
                || self.hearts.is_some_and(|h| m < h)
                || self.cue(m).is_some())
    }

    // ---- Verity ----

    fn switch_off(&mut self) {
        self.cookie = None;
        self.prints.clear();
        self.mark = None;
        self.snowball = None;
        self.cue = None;
        self.hearts = None;
        self.pet = None;
        self.press = None;
        self.hop = None;
        let (x, facing) = (self.body.x, self.body.facing);
        self.body = Body {
            x,
            facing,
            ..Body::default()
        };
    }

    fn rest(&mut self) -> Phase {
        Phase::Resting {
            t: 0.0,
            rest: self.rng.range(1.2, 4.0) as f32,
        }
    }

    fn set_floor(&mut self, f: Option<Floor>, now: Now) {
        let Some(new) = f else {
            self.floor_gone = true;
            self.floor_gone_clear();
            self.floor_present(None);
            return;
        };
        self.floor_gone = false;
        if !self.had_floor {
            self.had_floor = true;
            self.body.x = new.nearest(new.width - 30.0);
        } else if let Some(old) = self.floor.clone().or_else(|| self.last_floor.clone()) {
            let place = match self.body.phase {
                Phase::Hopping { to, .. } => to,
                _ => self.body.x,
            };
            if old.inside(place) && !new.inside(place) {
                match self.body.phase {
                    Phase::Held => self.body.x = new.keep(self.body.x),
                    Phase::Flying => {}
                    _ => {
                        self.body.x = new.nearest(self.body.x);
                        self.body.lift = 0.0;
                        self.body.angle = 0.0;
                        self.body.phase = self.rest();
                    }
                }
            }
            if let Some(ck) = &mut self.cookie
                && !new.inside(ck.x)
            {
                ck.x = clamp(ck.x, new.range_of(self.body.x));
            }
        }
        let _ = now;
        self.floor_present(Some(new));
    }

    fn floor_present(&mut self, f: Option<Floor>) {
        if let Some(old) = self.floor.take() {
            self.last_floor = Some(old);
        }
        self.floor = f;
    }

    fn floor_gone_clear(&mut self) {
        self.prints.clear();
        self.mark = None;
        self.snowball = None;
        if self.body.phase == Phase::Held {
            self.body.phase = Phase::Flying;
            self.body.vx = 0.0;
            self.body.vy = 0.0;
        }
        self.press = None;
    }

    fn the_floor(&self) -> Option<&Floor> {
        self.floor.as_ref().or(self.last_floor.as_ref())
    }

    fn pointer_event(&mut self, c: &mut C, p: Pointer) {
        let m = mono(c.now);
        match p {
            Pointer::Pressed(x, l) => {
                self.press = Some(Press {
                    at: (x, l),
                    sample: (x, l, m),
                    speed: (0.0, 0.0),
                    last_move: m,
                });
            }
            Pointer::Moved(None) => {
                if self.press.is_none() {
                    self.pointer = None
                }
            }
            Pointer::Moved(Some((x, l))) => {
                self.pointer = Some((x, l));
                let held = self.body.phase == Phase::Held;
                let Some(pr) = &mut self.press else { return };
                if !held && ((x - pr.at.0).abs() >= 4.0 || (l - pr.at.1).abs() >= 4.0) {
                    // V8, state table: held; a meal starts over, the cookie lies again.
                    self.body.phase = Phase::Held;
                    self.body.vx = 0.0;
                    self.body.vy = 0.0;
                }
                if self.body.phase == Phase::Held {
                    let pr = self.press.as_mut().unwrap();
                    pr.last_move = m;
                    let dt = m.saturating_sub(pr.sample.2);
                    if dt > 5 {
                        let s = dt as f32 / 1000.0;
                        pr.speed = (
                            pr.speed.0 / 2.0 + (x - pr.sample.0) / s / 2.0,
                            pr.speed.1 / 2.0 + (l - pr.sample.1) / s / 2.0,
                        );
                        pr.sample = (x, l, m);
                    }
                    if let Some(f) = self.the_floor() {
                        self.body.x = f.keep(x);
                    }
                    self.body.lift = (l - 12.3).clamp(0.0, 16.0);
                    self.mark = None;
                }
            }
            Pointer::Released | Pointer::Lost => {
                let Some(pr) = self.press.take() else { return };
                if self.body.phase == Phase::Held {
                    let keep =
                        matches!(p, Pointer::Released) && m.saturating_sub(pr.last_move) <= 80;
                    let (vx, vy) = if keep { pr.speed } else { (0.0, 0.0) };
                    if self.anim() {
                        self.body.vx = vx.clamp(-900.0, 900.0);
                        self.body.vy = vy.clamp(-600.0, 600.0);
                        self.body.phase = Phase::Flying;
                    } else {
                        self.put_on_floor();
                    }
                } else if matches!(p, Pointer::Released) {
                    self.pet(c.now, true);
                }
            }
        }
    }

    /// Upright on the floor in the nearest stretch, resting (V6 Animations off, V8).
    fn put_on_floor(&mut self) {
        if let Some(f) = self.the_floor() {
            self.body.x = f.nearest(self.body.x);
        }
        self.body.lift = 0.0;
        self.body.angle = 0.0;
        self.body.vx = 0.0;
        self.body.vy = 0.0;
        self.body.phase = self.rest();
    }

    fn leap(&mut self) {
        if matches!(
            self.body.phase,
            Phase::Held | Phase::Flying | Phase::Eating { .. }
        ) {
            return;
        }
        self.body.lift = 0.0;
        self.body.phase = Phase::Somersault { t: 0.0 };
    }

    fn pet(&mut self, now: Now, click: bool) {
        let m = mono(now);
        self.pet = Some((m, now.wall));
        if !self.anim() {
            return;
        }
        self.hearts = Some(m + 1400);
        if click {
            self.leap();
        }
        if self.on(7, now.wall)
            && self.body.phase != Phase::Held
            && let Some(f) = self.the_floor()
        {
            let dir = if self.body.x <= f.width / 2.0 {
                1.0
            } else {
                -1.0
            };
            let d = 64.0f32.min(f.width / 2.0);
            self.snowball = Some((m, self.body.x, dir, d));
        }
    }

    fn feed(&mut self, c: &mut C) {
        if self.cookie.is_some() || self.body.phase == Phase::Held {
            return;
        }
        let Some(f) = self.the_floor().cloned() else {
            return;
        };
        let dir = if self.body.x <= f.width / 2.0 {
            1.0
        } else {
            -1.0
        };
        let x = self.body.x + dir * self.rng.range(20.0, 50.0) as f32;
        self.cookie = Some(Cookie {
            x: clamp(x, f.range_of(self.body.x)),
            height: 46.0,
            speed: 0.0,
        });
        if !self.anim() {
            self.eaten(c);
        }
    }

    fn eaten(&mut self, c: &mut C) {
        self.cookie = None;
        self.fed = Some(c.now.wall);
        self.save_fed(c);
        self.cheer(mono(c.now));
    }

    fn cheer(&mut self, m: u64) {
        self.cue = Some((Cue::Cheer, m + 1600));
        if self.anim() {
            self.hearts = Some(m + 1400);
        }
    }

    fn react(&mut self, now: Now, cue: Cue) {
        if !self.set.show {
            return;
        }
        let m = mono(now);
        if cue == Cue::Cheer {
            self.cheer(m);
        } else {
            self.cue = Some((cue, m + 1600));
        }
        if !self.anim() {
            return;
        }
        if self.open_seen() {
            self.leap();
        } else if self.closed_seen() && self.mood(now) != Mood::Dancing {
            self.hop = Some(m);
        }
    }

    fn animations(&mut self, c: &mut C, on: bool) {
        let was = self.anim();
        self.anim_off = !on;
        if was && !on {
            if self.cookie.is_some() {
                self.eaten(c);
            }
            if self.body.phase != Phase::Held {
                self.put_on_floor();
            }
            self.prints.clear();
            self.mark = None;
            self.snowball = None;
            self.hearts = None;
            self.hop = None;
        }
        if !was && on && matches!(self.body.phase, Phase::Resting { .. }) {
            self.body.phase = self.rest();
        }
    }

    /// One tick of V6 to V9 and W11, `dt` seconds.
    fn tick(&mut self, c: &mut C, dt: f32) {
        let now = c.now;
        let m = mono(now);
        let Some(f) = self.floor.clone() else { return };
        let mood = self.mood(now);
        let prints_on = self.on(6, now.wall);
        let mut ate = false;
        let b = &mut self.body;
        b.clock += dt;
        b.landed += dt;
        if let Some(ck) = &mut self.cookie
            && ck.height > 0.0
        {
            ck.speed += 540.0 * dt;
            ck.height = (ck.height - ck.speed * dt).max(0.0);
        }
        let lying = self.cookie.filter(|k| k.height <= 0.0).map(|k| k.x);
        let mut bounce = false;
        let mut next: Option<Phase> = None;
        let mut hop_to: Option<f32> = None;
        let breathe = 0.025 * (2.0 * PI * b.clock / 2.6).sin();
        match &mut b.phase {
            Phase::Resting { t, rest } => {
                *t += dt;
                let inside = f.inside(b.x);
                b.lift = 0.0;
                let land = if b.landed < 0.16 {
                    0.2 * (1.0 - b.landed / 0.16)
                } else {
                    0.0
                };
                b.squash = breathe + land;
                if let Some(cx) = lying {
                    if (cx - b.x).abs() <= 2.0 {
                        next = Some(Phase::Eating { t: 0.0 });
                    } else {
                        hop_to = Some(cx);
                    }
                } else if !inside {
                    hop_to = Some(f.nearest(b.x));
                } else if mood == Mood::Dancing {
                    let p = (b.clock / 0.5).fract();
                    b.lift = 4.0 * p * (1.0 - p) * 9.0;
                    b.squash = if p < 0.15 { 0.14 } else { -0.06 };
                } else if *t >= *rest && mood != Mood::Asleep {
                    let r = f.range_of(b.x);
                    if self.rng.unit() < 0.15 {
                        next = Some(Phase::Somersault { t: 0.0 });
                    } else {
                        let toward = self
                            .pointer
                            .map(|(px, _)| clamp(px, r))
                            .filter(|&px| (px - b.x).abs() >= 17.0);
                        let half = self.rng.unit() < 0.5;
                        if let (Some(px), true) = (toward, half) {
                            hop_to = Some(px);
                        } else {
                            let mut found = None;
                            for _ in 0..8 {
                                let x = self.rng.range(f64::from(r.0), f64::from(r.1)) as f32;
                                if (x - b.x).abs() >= 34.0 {
                                    found = Some(x);
                                    break;
                                }
                            }
                            match found {
                                Some(x) => hop_to = Some(x),
                                None => {
                                    *t = 0.0;
                                    *rest = self.rng.range(1.2, 4.0) as f32;
                                }
                            }
                        }
                    }
                }
            }
            Phase::Hopping { from, to, t } => {
                *t += dt;
                let p = (*t / 0.42).min(1.0);
                let dir = if *to >= *from { 1.0 } else { -1.0 };
                b.facing = dir;
                b.x = f.keep(*from + dir * 34.0f32.min((*to - *from).abs()) * p);
                b.lift = 4.0 * p * (1.0 - p) * 13.5;
                b.squash = if p < 0.12 { 0.16 } else { -0.07 };
                if p >= 1.0 {
                    b.lift = 0.0;
                    b.landed = 0.0;
                    let target = *to;
                    let stop = mood == Mood::Asleep && f.inside(b.x);
                    if (b.x - target).abs() > 0.5 && !stop {
                        hop_to = Some(target);
                    } else {
                        next = Some(Phase::Resting { t: 0.0, rest: 0.0 });
                    }
                }
            }
            Phase::Somersault { t } => {
                *t += dt;
                let p = (*t / 0.8).min(1.0);
                b.lift = 4.0 * p * (1.0 - p) * 16.0;
                b.angle = b.facing * 360.0 * p * p * (3.0 - 2.0 * p);
                b.squash = if p < 0.1 { 0.2 } else { -0.08 };
                if p >= 1.0 {
                    b.lift = 0.0;
                    b.angle = 0.0;
                    b.landed = 0.0;
                    next = Some(Phase::Resting { t: 0.0, rest: 0.0 });
                }
            }
            Phase::Held => b.squash = -0.1,
            Phase::Flying => {
                b.squash = -0.06;
                b.x += b.vx * dt;
                b.lift += b.vy * dt;
                b.vy -= 900.0 * dt;
                b.angle += (b.vx * dt / 15.0).to_degrees();
                let (lo, hi) = (f.keep(0.0), f.keep(f.width));
                if b.x < lo {
                    b.x = lo;
                    b.vx = -b.vx * 0.6;
                } else if b.x > hi {
                    b.x = hi;
                    b.vx = -b.vx * 0.6;
                }
                if b.lift > 16.0 {
                    b.lift = 16.0;
                    if b.vy > 0.0 {
                        b.vy = -b.vy * 0.3;
                    }
                }
                if b.lift <= 0.0 {
                    b.lift = 0.0;
                    if b.vy < -150.0 {
                        b.vy = -b.vy * 0.45;
                        b.vx *= 0.7;
                        bounce = true;
                    } else {
                        b.vx = 0.0;
                        b.vy = 0.0;
                        b.landed = 0.0;
                        if f.inside(b.x) {
                            next = Some(Phase::Resting { t: 0.0, rest: 0.0 });
                        } else {
                            hop_to = Some(f.nearest(b.x));
                        }
                    }
                }
            }
            Phase::Eating { t } => {
                *t += dt;
                b.lift = 0.0;
                b.squash = 0.05 * (6.0 * PI * *t).sin().abs();
                if *t >= 1.6 {
                    next = Some(Phase::Resting { t: 0.0, rest: 0.0 });
                    ate = true;
                }
            }
        }
        if ate {
            self.eaten(c);
        }
        let b = &mut self.body;
        if bounce {
            b.squash = 0.2;
        }
        if let Some(to) = hop_to {
            b.phase = Phase::Hopping {
                from: b.x,
                to,
                t: 0.0,
            };
            b.facing = if to >= b.x { 1.0 } else { -1.0 };
        } else if let Some(Phase::Resting { .. }) = next {
            b.phase = Phase::Resting {
                t: 0.0,
                rest: self.rng.range(1.2, 4.0) as f32,
            };
        } else if let Some(p) = next {
            b.phase = p;
        }
        let b = &mut self.body;
        // Upright (V6), the short way.
        if !matches!(b.phase, Phase::Somersault { .. } | Phase::Flying) {
            let mut a = (b.angle + 180.0).rem_euclid(360.0) - 180.0;
            a -= a * (12.0 * dt).min(1.0);
            b.angle = if a.abs() < 0.5 { 0.0 } else { a };
        }
        // Gaze.
        let target = match b.phase {
            Phase::Hopping { .. } => b.facing,
            Phase::Resting { .. } if mood != Mood::Asleep => self
                .pointer
                .map_or(0.0, |(px, _)| ((px - b.x) / 80.0).clamp(-1.0, 1.0)),
            _ => 0.0,
        };
        self.gaze += (target - self.gaze) * (10.0 * dt).min(1.0);
        // W11 prints.
        if prints_on && b.lift < 1.0 && b.phase != Phase::Held {
            match self.mark {
                None => self.mark = Some(b.x),
                Some(mk) if (b.x - mk).abs() >= 8.0 => {
                    if self.prints.len() == 6 {
                        self.prints.remove(0);
                    }
                    let y = if (self.prints.len() + 1) % 2 == 1 {
                        5.0
                    } else {
                        2.0
                    };
                    self.prints.push((mk, y, m));
                    self.mark = Some(b.x);
                }
                _ => {}
            }
        }
    }

    // ---- timers and conditions ----

    /// Works out the drawn timers, clears what W11 clears and arms the three keys (V11, W1, W12).
    fn settle(&mut self, c: &mut C) {
        if !self.started {
            return;
        }
        let now = c.now;
        let m = mono(now);
        let seen = self.seen();
        let mood = self.mood(now);
        let (_, sec) = self.clock(now.wall);
        let hour = sec / 3600;
        // Blink: awake or dancing, seen.
        if seen && matches!(mood, Mood::Awake | Mood::Dancing) {
            if self.blink.is_none() {
                self.blink = Some(m + self.rng.ms(1.5, 4.5));
            }
            if let Some(b) = self.blink
                && m >= b
            {
                self.blink_end = Some(m + 140);
                self.blink = Some(m + self.rng.ms(2.5, 6.5));
            }
        } else {
            self.blink = None;
        }
        if self.blink_end.is_some_and(|e| m >= e) {
            self.blink_end = None;
        }
        // Yawn: seen, 21:00 to 22:59, awake or hungry.
        if seen && (21..23).contains(&hour) && matches!(mood, Mood::Awake | Mood::Hungry) {
            if self.yawn.is_none() {
                self.yawn = Some(m + self.rng.ms(8.0, 28.0));
            }
            if let Some(y) = self.yawn
                && m >= y
            {
                self.cue = Some((Cue::Yawn, m + 1600));
                self.yawn = Some(m + self.rng.ms(25.0, 55.0));
            }
        } else {
            self.yawn = None;
        }
        // Closed hops (V5).
        if self.closed_seen() && self.anim() && mood == Mood::Awake {
            if self.hop_next.is_none() {
                self.hop_next = Some(m + self.rng.ms(3.0, 9.0));
            }
            if let Some(h) = self.hop_next
                && m >= h
            {
                self.hop = Some(m);
                self.hop_next = Some(m + self.rng.ms(5.0, 13.0));
            }
        } else {
            self.hop_next = None;
        }
        if self.closed_seen() && self.anim() && mood == Mood::Dancing {
            self.dance_since.get_or_insert(m);
        } else {
            self.dance_since = None;
        }
        if !self.ticking() {
            self.last_tick = None;
        } else if self.last_tick.is_none() {
            self.last_tick = Some(m);
        }
        // W11: cleared when the notch closes, the floor goes, Animations go off, or the bit does.
        if !self.open_seen() || !self.on(6, now.wall) {
            self.prints.clear();
            self.mark = None;
        }
        if !self.open_seen() || !self.on(7, now.wall) {
            self.snowball = None;
        }
        if !self.open_seen() && self.press.is_some() {
            self.floor_gone_clear();
        }
        self.prints.retain(|p| m < p.2 + 1600);
        if self.snowball.is_some_and(|s| m >= s.0 + 750) {
            self.snowball = None;
        }
        // Surfaces seen with Animations on (W6 t).
        for (i, s) in [self.notch_seen(), self.window_seen()]
            .into_iter()
            .enumerate()
        {
            let on = s && self.anim();
            let e = &mut self.seen[i];
            match (on, e.1) {
                (true, None) => e.1 = Some(m),
                (false, Some(since)) => {
                    e.0 += m.saturating_sub(since) as f32 / 1000.0;
                    e.1 = None;
                }
                _ => {}
            }
        }
        // W8 sleigh.
        let (d, _) = self.clock(now.wall);
        if let Some(s) = self.sleigh
            && (m >= s + 6000 || !self.notch_seen() || !self.on(11, now.wall))
        {
            self.sleigh = None;
        }
        if self.sleigh.is_none()
            && self.notch_seen()
            && self.on(11, now.wall)
            && self.sleigh_seen != Some(d)
        {
            self.sleigh = Some(m);
            self.sleigh_seen = Some(d);
            c.emit(Effect::Save(
                "WinterSleighSeen",
                format!("{:04}-{:02}-{:02}", d.0, d.1, d.2),
            ));
        }
        // W9 fact.
        let col = self.on(12, now.wall);
        if self.colours != Some(col) {
            self.colours = Some(col);
            c.emit(Effect::Raise(Raised::WinterColours(col)));
        }
        self.arm(c);
    }

    fn arm(&mut self, c: &mut C) {
        let now = c.now;
        let m = mono(now);
        // VerityTick.
        let tick = if self.ticking() || self.closed_busy(now) {
            Some(Armed::Every)
        } else if self.seen() {
            let mut at: Vec<u64> = [self.blink, self.blink_end, self.yawn, self.hop_next]
                .into_iter()
                .flatten()
                .collect();
            if let Some((_, u)) = self.cue(m) {
                at.push(u);
            }
            at.extend(self.hearts.filter(|&h| h > m));
            at.extend(self.pet.map(|(p, _)| p + 2500).filter(|&h| h > m));
            let mut walls = vec![
                at_local(now.wall, self.offset, 7 * 3600),
                at_local(now.wall, self.offset, 21 * 3600),
                at_local(now.wall, self.offset, 23 * 3600),
                at_local(now.wall, self.offset, 31 * 3600),
            ];
            walls.extend(self.fed.map(|f| Wall(f.0 + 8 * H)));
            at.extend(
                walls
                    .into_iter()
                    .filter(|w| *w > now.wall)
                    .map(|w| m + (w.0 - now.wall.0) as u64),
            );
            at.into_iter()
                .filter(|&a| a > m)
                .min()
                .map(|a| Armed::Once(Mono(a)))
        } else {
            None
        };
        self.put(c, 0, TimerKey::VerityTick, tick);
        // DecorStep (W1).
        let (d, sec) = self.clock(now.wall);
        let day0 = at_local(now.wall, self.offset, 0);
        let mut walls = vec![Wall(day0.0 + DAY)];
        if (d.1, d.2) == (1, 1) {
            walls.push(Wall(day0.0 + 60_000));
        }
        if self.notch_seen() {
            if (d.1, d.2) == (12, 31) {
                walls.push(Wall(now.wall.0 - now.wall.0.rem_euclid(1000) + 1000));
            }
            if (d.1, d.2) == (1, 1) {
                walls.push(Wall(day0.0 + 10_000));
            }
            if let Some(s) = self.sleigh {
                walls.push(Wall(now.wall.0 + (s + 6000).saturating_sub(m) as i64));
            }
            for h in [5, 12, 18, 23] {
                walls.push(Wall(day0.0 + h * H));
            }
        }
        let _ = sec;
        let step = walls
            .into_iter()
            .filter(|w| *w > now.wall)
            .min()
            .map(Armed::OnceWall);
        self.put(c, 1, TimerKey::DecorStep, step);
        // DecorFrame (W12).
        let frames = self.anim()
            && ((self.notch_seen()
                && (self.on(0, now.wall) || self.on(10, now.wall) || self.sleigh.is_some()))
                || (self.window_seen() && self.on(0, now.wall))
                || !self.prints.is_empty()
                || self.snowball.is_some());
        self.put(c, 2, TimerKey::DecorFrame, frames.then_some(Armed::Every));
    }

    fn put(&mut self, c: &mut C, i: usize, k: TimerKey, want: Option<Armed>) {
        if self.armed[i] == want {
            return;
        }
        self.armed[i] = want;
        match want {
            None => c.disarm(k),
            Some(Armed::Every) => c.arm(k, Due::every(Mono(c.now.mono.0 + PERIOD), PERIOD, 0)),
            Some(Armed::Once(at)) => c.arm(k, Due::mono(at, 0)),
            Some(Armed::OnceWall(at)) => c.arm(k, Due::wall(at, 0)),
        }
    }

    // ---- view ----

    fn flake_count(&self, wall: Wall) -> u8 {
        if !self.on(2, wall) {
            return 44;
        }
        match self.weather {
            None | Some(Kind::Snow) => 44,
            Some(Kind::Cloudy | Kind::Fog) => 19,
            Some(_) => 11,
        }
    }

    fn scene(&self, i: usize, now: Now) -> Option<SceneView> {
        let w = now.wall;
        let (snow, edge, lights) = (self.on(0, w), self.on(1, w), self.on(3, w));
        if !(snow || edge || lights) {
            return None;
        }
        let (e, since) = self.seen[i];
        let t = e + since.map_or(0.0, |s| mono(now).saturating_sub(s) as f32 / 1000.0);
        let all = self
            .flakes
            .as_ref()
            .map(|f| if i == 0 { f.0 } else { f.1 })?;
        Some(SceneView {
            flakes: snow.then(|| Flakes {
                all,
                n: self.flake_count(w),
                t,
            }),
            edge,
            lights,
        })
    }

    /// `DecorView` at `now`.
    pub fn view(&self, now: Now) -> DecorView {
        let mut v = DecorView::default();
        if !self.started {
            return v;
        }
        let m = mono(now);
        let w = now.wall;
        let (d, sec) = self.clock(w);
        let hour = sec / 3600;
        let dec = self.day(w) == WinterDay::December;
        v.verity_room = self.set.show;
        v.verity = self.verity_view(now);
        if self.open_seen() {
            v.cookie = self.cookie.map(|k| {
                let left = match self.body.phase {
                    Phase::Eating { t } => (1.0 - t / 1.6).max(0.15),
                    _ => 1.0,
                };
                (k.x, k.height, left)
            });
            v.prints = self
                .prints
                .iter()
                .map(|&(x, y, b)| (x, y, (m.saturating_sub(b) as f32 / 1600.0).min(1.0)))
                .collect();
            v.snowball = self.snowball.map(|(s, x, dir, dd)| {
                let q = (m.saturating_sub(s) as f32 / 750.0).min(1.0);
                (x + dir * q * dd, 16.5 + 17.0 * (PI * q).sin() - 12.0 * q)
            });
        }
        if self.notch_seen() {
            let name = if (5..23).contains(&hour) {
                self.profile.as_deref().and_then(first_name)
            } else {
                None
            };
            v.greeting = Some(Text {
                key: greeting_key(hour),
                arg: None,
                name,
            });
            if self.on(9, w) {
                if (d.1, d.2) == (12, 31) {
                    let left = (DAY / 1000 - sec) * 1000
                        - (w.0 + i64::from(self.offset) * 60_000).rem_euclid(1000);
                    let s = (left + 999) / 1000;
                    let t = format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
                    v.countdown = Some(Text {
                        key: "New Year in {0}",
                        arg: Some(t),
                        name: None,
                    });
                } else if self.day(w) == WinterDay::NewYearMinute {
                    v.countdown = Some(Text::plain("Happy New Year!"));
                }
            }
            v.village = self.on(8, w);
            v.notch = self.scene(0, now);
            if self.on(10, w) {
                let (_, _, ms) = local(w, self.offset);
                v.sparkle = Some(if self.anim() {
                    Sparkle::At(sec as f32 + ms as f32 / 1000.0)
                } else {
                    Sparkle::Still
                });
            }
            v.sleigh = self.sleigh.map(|s| {
                if self.anim() {
                    Sleigh::At((m.saturating_sub(s) as f32 / 6000.0).min(1.0))
                } else {
                    Sleigh::Still
                }
            });
        }
        if self.window_seen() {
            v.window = self.scene(1, now);
        }
        v.logo_hat = dec && self.set.logo_hat;
        v.frost = self.on(13, w);
        v.ribbon = self.on(14, w);
        v.candle = self.on(15, w);
        v
    }

    fn verity_view(&self, now: Now) -> Option<VerityView> {
        let m = mono(now);
        let (closed, size) = if self.open_seen() {
            (false, 30.0)
        } else if self.closed_seen() {
            (true, 16.0)
        } else {
            return None;
        };
        let mood = self.mood(now);
        let cue = self.cue(m);
        let hat = self.on(5, now.wall);
        let ball = if size >= 24.0 || hat {
            size * 0.82
        } else {
            size
        };
        let blinking = self.blink_end.is_some_and(|e| m < e);
        let asleep = mood == Mood::Asleep;
        let eyes = match cue {
            Some((Cue::Cheer, _)) => Eyes::Happy,
            Some((Cue::Yawn, _)) => Eyes::Shut,
            _ if asleep || blinking => Eyes::Shut,
            Some((Cue::Surprised, _)) => Eyes::Round,
            _ => Eyes::Open,
        };
        let eating = match self.body.phase {
            Phase::Eating { t } if !closed => Some(t),
            _ => None,
        };
        let mouth = match (cue, eating) {
            (Some((Cue::Surprised, _)), _) => Mouth::Oh,
            (Some((Cue::Yawn, u)), _) => Mouth::Yawn(1.0 - (u - m) as f32 / 1600.0),
            (_, Some(t)) => Mouth::Chew((3.0 * PI * t).sin().abs()),
            (Some((Cue::Cheer, _)), _) => Mouth::OpenSmile,
            (None, _) if mood == Mood::Hungry => Mouth::Pout,
            _ => Mouth::Smile,
        };
        let hearts = self
            .hearts
            .filter(|&h| m < h && size >= 24.0 && self.anim())
            .map(|h| 1.0 - (h - m) as f32 / 1400.0);
        let (lift, squash) = if closed {
            self.closed_motion(now, ball)
        } else {
            (self.body.lift, self.body.squash)
        };
        Some(VerityView {
            closed,
            x: if closed { 0.0 } else { self.body.x },
            lift,
            angle: if closed { 0.0 } else { self.body.angle },
            squash,
            gaze: if closed { 0.0 } else { self.gaze },
            eyes,
            mouth,
            zzz: asleep && size >= 24.0,
            hearts,
            hat,
            hint: Text::plain(HINT),
        })
    }

    /// V5: lift and squash in the closed notch.
    fn closed_motion(&self, now: Now, ball: f32) -> (f32, f32) {
        if !self.anim() {
            return (0.0, 0.0);
        }
        let m = mono(now);
        if let Some(since) = self.dance_since {
            let t = m.saturating_sub(since) as f32 / 1000.0;
            let s = (2.0 * PI * t).sin().abs();
            return (s * 0.08 * ball, 0.06 * (1.0 - s));
        }
        if let Some(h) = self.hop.filter(|&h| m < h + 500) {
            let p = (m - h) as f32 / 500.0;
            let squash = if p < 0.15 {
                0.14 * (1.0 - p / 0.15)
            } else if p > 0.85 {
                0.14 * (p - 0.85) / 0.15
            } else {
                -0.07
            };
            return (4.0 * p * (1.0 - p) * 0.22 * ball, squash);
        }
        (0.0, 0.0)
    }
}
