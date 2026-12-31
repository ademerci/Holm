//! Tests of `media.md` *Tests* that the core and its pure rules own (T1, T7, T8, T10 to T12, T14 to T22,
//! T24, T25, T28, T32, and the core part of T5).

use super::logic::{self, Candidate};
use super::*;
use crate::common::{Ops, Out};
use crate::facts::AreaId;
use holm_base::msg::{Now, Seed};
use holm_platform::Repeat;

struct H {
    s: State,
    ops: Ops,
    now: Now,
}

#[derive(Default, Debug)]
struct R {
    effects: Vec<Effect>,
    facts: Vec<MediaFact>,
    timers: Vec<(TimerKey, bool)>,
    other: Vec<Fact>,
}

impl H {
    fn new(system: System) -> Self {
        Self {
            s: State::new(system),
            ops: Ops::default(),
            now: Now {
                mono: Mono(100_000),
                wall: Wall(1_000_000),
            },
        }
    }
    fn at(&mut self, ms: u64) -> &mut Self {
        self.now.mono = Mono(self.now.mono.0 + ms);
        self.now.wall = Wall(self.now.wall.0 + ms as i64);
        self
    }
    fn run(&mut self, input: Input<'_, Event, TimerKey>) -> R {
        let mut ctx = Ctx::new(AreaId::Media, self.now, Seed([0; 32]), &mut self.ops);
        self.s.handle(&mut ctx, input);
        let (e, t, f) = ctx.into_parts();
        let mut r = R::default();
        for x in e {
            if let Out::Own(x) = x {
                r.effects.push(x);
            }
        }
        r.timers = t.into_iter().map(|(k, d)| (k, d.is_some())).collect();
        for x in f {
            match x {
                Fact::Media(m) => r.facts.push(m),
                o => r.other.push(o),
            }
        }
        r
    }
    fn ev(&mut self, e: Event) -> R {
        self.run(Input::Own(e))
    }
    fn ui(&mut self, i: Intent) -> R {
        self.ev(Event::Ui(i))
    }
    fn timer(&mut self, k: TimerKey) -> R {
        self.run(Input::Timer(k))
    }
}

fn player(id: &str, title: &str, status: PlayStatus) -> PlayerSnapshot {
    PlayerSnapshot {
        id: id.into(),
        app_name: "Spotify".into(),
        title: title.into(),
        artist: "Artist".into(),
        status,
        play_pause: true,
        next: true,
        previous: true,
        can_seek: true,
        can_raise: true,
        speed: 1.0,
        ..Default::default()
    }
}

fn cmds(r: &R) -> Vec<MediaCommand> {
    r.effects
        .iter()
        .filter_map(|e| match e {
            Effect::MediaCommand(_, _, c) => Some(*c),
            _ => None,
        })
        .collect()
}

fn ops_of(r: &R) -> Vec<OpId> {
    r.effects.iter().filter_map(Effect::starts).collect()
}

// --- T1, T32: player choice (MED-002) ---

#[test]
fn t1_playing_wins_over_paused_both_systems() {
    for sys in [System::Windows, System::Linux] {
        let ps = [
            player("a", "A", PlayStatus::Paused),
            player("b", "B", PlayStatus::Playing),
        ];
        assert_eq!(logic::choose(sys, &ps, None), Some(1));
    }
}

#[test]
fn t1_linux_keeps_the_shown_one_among_equals() {
    let ps = [
        player("b", "B", PlayStatus::Playing),
        player("a", "A", PlayStatus::Playing),
    ];
    assert_eq!(logic::choose(System::Linux, &ps, Some("b")), Some(0));
    assert_eq!(
        logic::choose(System::Linux, &ps, None),
        Some(1),
        "first by bus name"
    );
}

#[test]
fn t1_windows_current_without_title_does_not_hide_another() {
    let mut cur = player("cur", "", PlayStatus::Playing);
    cur.is_current = true;
    let ps = [cur, player("b", "Song", PlayStatus::Playing)];
    assert_eq!(logic::choose(System::Windows, &ps, None), Some(1));
    let ps = [player("x", "", PlayStatus::Playing)];
    assert_eq!(logic::choose(System::Windows, &ps, None), None);
}

#[test]
fn t1_windows_order() {
    let mut cur = player("cur", "C", PlayStatus::Paused);
    cur.is_current = true;
    let ps = [
        player("p", "P", PlayStatus::Paused),
        cur.clone(),
        player("q", "Q", PlayStatus::Playing),
    ];
    assert_eq!(logic::choose(System::Windows, &ps, None), Some(2));
    let ps = [player("p", "P", PlayStatus::Paused), cur];
    assert_eq!(logic::choose(System::Windows, &ps, None), Some(1));
}

#[test]
fn t1_linux_only_untitled() {
    let ps = [
        player("a", "", PlayStatus::Stopped),
        player("b", "", PlayStatus::Paused),
    ];
    assert_eq!(logic::choose(System::Linux, &ps, None), Some(1));
    let ps = [player("a", "", PlayStatus::Stopped)];
    assert_eq!(logic::choose(System::Linux, &ps, None), None);
}

#[test]
fn t32_stopped_player_does_not_hide_paused_one() {
    for sys in [System::Windows, System::Linux] {
        let mut st = player("a", "A", PlayStatus::Stopped);
        st.is_current = true;
        let ps = [st, player("b", "B", PlayStatus::Paused)];
        assert_eq!(logic::choose(sys, &ps, None), Some(1), "{sys:?}");
        let mut h = H::new(sys);
        let r = h.ev(Event::Players(ps.to_vec()));
        assert!(r.facts.contains(&MediaFact::PlayerShown(true)));
        assert!(
            !r.facts.contains(&MediaFact::MediaPlaying(true)),
            "paused gives no pill"
        );
    }
}

#[test]
fn quitting_player_shows_the_next() {
    let mut h = H::new(System::Linux);
    h.ev(Event::Players(vec![
        player("a", "A", PlayStatus::Playing),
        player("b", "B", PlayStatus::Paused),
    ]));
    assert_eq!(h.s.chosen.as_deref(), Some("a"));
    h.ev(Event::Players(vec![player("b", "B", PlayStatus::Paused)]));
    assert_eq!(h.s.chosen.as_deref(), Some("b"));
}

// --- T6 / MED-030: "Media controls" off ---

#[test]
fn t6_media_controls_off_hides_but_activity_goes_on() {
    let mut h = H::new(System::Windows);
    h.ev(Event::Players(vec![player("a", "A", PlayStatus::Playing)]));
    let r = h.ev(Event::Settings(Settings {
        media_controls: false,
        ..Settings::default()
    }));
    assert!(r.facts.contains(&MediaFact::MediaPlaying(false)));
    assert!(r.facts.contains(&MediaFact::PlayerShown(false)));
    assert!(
        !r.facts.contains(&MediaFact::MusicPlaying(false)),
        "M6 goes on"
    );
    let r = h.ev(Event::Settings(Settings::default()));
    assert!(
        r.facts.contains(&MediaFact::MediaPlaying(true)),
        "pill back in the same batch"
    );
}

// --- T7: progress and seeking (MED-010) ---

#[test]
fn t7_progress_texts_and_one_seek_on_release() {
    assert_eq!(
        logic::progress_texts(90_000, Some(240_000)),
        Some(("1:30".into(), "-2:30".into()))
    );
    assert_eq!(logic::progress_texts(0, Some(1000)), None);
    assert_eq!(logic::format_time(3_725_999), "1:02:05");
    let mut h = H::new(System::Linux);
    let mut p = player("a", "A", PlayStatus::Playing);
    p.length = Some(240_000);
    p.position = 90_000;
    p.at = h.now.mono;
    h.ev(Event::Players(vec![p.clone()]));
    assert_eq!(h.s.progress(Mono(h.now.mono.0 + 10_000)).unwrap().0, "1:40");
    assert!(cmds(&h.ui(Intent::SeekDrag(0.5))).is_empty());
    assert!(cmds(&h.ui(Intent::SeekDrag(0.6))).is_empty());
    assert_eq!(
        cmds(&h.ui(Intent::SeekRelease(0.5))),
        vec![MediaCommand::Seek(120_000)]
    );
    // Linux without a usable track id: no seek.
    p.can_seek = false;
    h.ev(Event::Players(vec![p]));
    assert!(cmds(&h.ui(Intent::SeekClick(0.5))).is_empty());
}

// --- T8: buttons (MED-011) ---

#[test]
fn t8_repeat_cycle_and_refused_play_flips_back() {
    assert_eq!(logic::next_repeat(Repeat::Off), Repeat::All);
    assert_eq!(logic::next_repeat(Repeat::All), Repeat::One);
    assert_eq!(logic::next_repeat(Repeat::One), Repeat::Off);
    let mut h = H::new(System::Windows);
    let mut p = player("a", "A", PlayStatus::Paused);
    p.repeat = Some(Repeat::All);
    h.ev(Event::Players(vec![p]));
    assert_eq!(
        cmds(&h.ui(Intent::Repeat)),
        vec![MediaCommand::Repeat(Repeat::One)]
    );
    assert!(
        cmds(&h.ui(Intent::Shuffle)).is_empty(),
        "shuffle not offered"
    );
    let r = h.ui(Intent::Play);
    assert!(h.s.shows_playing());
    h.ev(Event::MediaCommandDone(ops_of(&r)[0], false));
    assert!(!h.s.shows_playing());
}

// --- T10 to T12: volume, slider, keys (MED-013 to MED-015) ---

#[test]
fn t10_volume_fact_only_for_outside_and_keys() {
    let mut h = H::new(System::Linux);
    let r = h.ev(Event::Volume {
        level: Some(0.4),
        muted: false,
        cause: VolumeCause::Read,
    });
    assert!(r.facts.is_empty());
    let r = h.ev(Event::Volume {
        level: Some(0.4),
        muted: false,
        cause: VolumeCause::Outside,
    });
    assert_eq!(
        r.facts,
        vec![MediaFact::VolumeChanged {
            level: 0.4,
            muted: false
        }]
    );
    let r = h.ui(Intent::VolumeRelease(0.5));
    assert!(
        !r.facts
            .iter()
            .any(|f| matches!(f, MediaFact::VolumeChanged { .. }))
    );
}

#[test]
fn t11_slider_unmutes_and_is_throttled() {
    let mut h = H::new(System::Windows);
    h.ev(Event::Volume {
        level: Some(0.2),
        muted: true,
        cause: VolumeCause::Read,
    });
    let r = h.ui(Intent::VolumeDrag(0.3));
    assert_eq!(
        r.effects,
        vec![Effect::SetMute(false), Effect::SetVolume(0.3)]
    );
    h.at(10);
    let r = h.ui(Intent::VolumeDrag(0.35));
    assert!(r.effects.is_empty());
    assert_eq!(r.timers, vec![(TimerKey::Drag, true)]);
    h.at(25);
    assert_eq!(
        h.timer(TimerKey::Drag).effects,
        vec![Effect::SetVolume(0.35)]
    );
    assert_eq!(
        h.ui(Intent::VolumeRelease(0.4)).effects,
        vec![Effect::SetVolume(0.4)]
    );
}

#[test]
fn t12_volume_steps() {
    assert_eq!(logic::volume_step(0.41, true), 0.42);
    assert_eq!(logic::volume_step(0.41, false), 0.40);
    assert_eq!(logic::volume_step(0.42, true), 0.44);
    assert_eq!(logic::volume_step(0.99, true), 1.0);
    assert_eq!(logic::volume_step(0.01, false), 0.0);
    let mut h = H::new(System::Windows);
    assert!(
        h.ev(Event::MediaKey(MediaKey::VolumeUp, false))
            .effects
            .is_empty(),
        "no level: nothing"
    );
}

#[test]
fn t12_keys_taken() {
    let on = Settings {
        notch_only_popups: true,
        ..Settings::default()
    };
    let mut h = H::new(System::Windows);
    let r = h.ev(Event::Settings(on));
    assert!(
        r.effects.is_empty(),
        "no output, no player: nothing to take"
    );
    let r = h.ev(Event::Volume {
        level: Some(0.5),
        muted: false,
        cause: VolumeCause::Read,
    });
    let Some(Effect::TakeKeys(k)) = r.effects.first() else {
        panic!()
    };
    assert!(k.has(MediaKey::VolumeUp) && !k.has(MediaKey::Next));
    let r = h.ev(Event::Visibility(Visibility::HiddenForFullscreen));
    assert_eq!(r.effects, vec![Effect::TakeKeys(KeySet::default())]);
    let mut l = H::new(System::Linux);
    let r = l.ev(Event::Settings(on));
    let Some(Effect::TakeKeys(k)) = r.effects.first() else {
        panic!()
    };
    assert_eq!(k.0.count_ones(), 7);
    assert_eq!(
        l.ev(Event::MediaKeysHeld(5)).facts,
        vec![MediaFact::KeysHeld(Some(5))]
    );
    assert_eq!(
        l.ev(Event::MediaKeysHeld(7)).facts,
        vec![MediaFact::KeysHeld(None)]
    );
    let r = l.ev(Event::Settings(Settings::default()));
    assert_eq!(
        r.effects,
        vec![Effect::TakeKeys(KeySet::default())],
        "switch off releases all"
    );
}

// --- T14: output device (MED-017) ---

#[test]
fn t14_output_pick_and_refusal() {
    let mut h = H::new(System::Windows);
    let o = |id: &str, cur| Output {
        id: id.into(),
        name: id.to_uppercase(),
        current: cur,
        ..Default::default()
    };
    h.ev(Event::OutputsChanged(vec![o("a", true), o("b", false)]));
    assert!(h.ui(Intent::OutputPicked("a".into())).effects.is_empty());
    h.ev(Event::NotchOpened);
    let r = h.ui(Intent::OutputPicked("b".into()));
    let op = ops_of(&r)[0];
    h.ev(Event::OutputChosen(op, false));
    assert_eq!(h.s.message.as_deref(), Some("Can't switch to B"));
    assert!(h.s.outputs[0].current, "mark stays");
}

// --- T15, T28: Bluetooth (MED-018) ---

fn dev(id: &str, connected: Option<bool>, battery: Option<u8>) -> BtDevice {
    BtDevice {
        id: id.into(),
        name: id.into(),
        connected,
        battery,
        paired: true,
        can_connect: true,
        ..Default::default()
    }
}

fn bt_read(h: &mut H, list: Option<Vec<BtDevice>>) -> R {
    let op = h.s.reading.expect("a reading runs");
    h.ev(Event::BluetoothList(op, list))
}

#[test]
fn t28_one_reading_at_a_time_and_failure_does_not_block() {
    let mut h = H::new(System::Linux);
    let r = h.run(Input::System(&SystemEvent::Started));
    assert_eq!(
        r.effects
            .iter()
            .filter(|e| matches!(e, Effect::ReadBluetooth(_)))
            .count(),
        1
    );
    assert!(h.ev(Event::BluetoothChanged).effects.is_empty());
    assert!(h.ev(Event::BluetoothChanged).effects.is_empty());
    let r = bt_read(&mut h, None);
    assert_eq!(r.effects.len(), 1, "exactly one more reading");
    bt_read(&mut h, Some(vec![dev("x", None, Some(50))]));
    assert!(h.s.reading.is_none());
}

#[test]
fn t15_connect_still_off_after_ten_seconds_fails() {
    let mut h = H::new(System::Linux);
    h.run(Input::System(&SystemEvent::Started));
    bt_read(
        &mut h,
        Some(vec![
            dev("hp", Some(false), None),
            dev("kb", Some(false), None),
        ]),
    );
    let a = ops_of(&h.ui(Intent::BluetoothDevice("hp".into())))[0];
    let b = ops_of(&h.ui(Intent::BluetoothDevice("kb".into())))[0];
    h.ev(Event::ConnectDone(a, true));
    h.at(3000);
    h.ev(Event::ConnectDone(b, true));
    h.at(7000);
    let r = h.timer(TimerKey::Connect);
    assert_eq!(
        r.facts,
        vec![MediaFact::Peek(Peek::Failure("Can't connect hp".into()))]
    );
    assert!(
        r.timers.contains(&(TimerKey::Connect, true)),
        "armed again for kb"
    );
    h.at(3000);
    let r = h.timer(TimerKey::Connect);
    assert_eq!(
        r.facts,
        vec![MediaFact::Peek(Peek::Failure("Can't connect kb".into()))]
    );
    let r = h.ev(Event::RadioDone(OpId(999), false));
    assert!(r.facts.is_empty(), "unknown op");
    h.ev(Event::Radio(Some(true)));
    let op = ops_of(&h.ui(Intent::BluetoothSwitch))[0];
    let r = h.ev(Event::RadioDone(op, false));
    assert_eq!(
        r.facts,
        vec![MediaFact::Peek(Peek::Failure(
            "Can't turn Bluetooth off".into()
        ))]
    );
}

// --- T17, T18: battery and device peeks (MED-020, MED-021) ---

#[test]
fn t17_low_battery_and_charging() {
    let mut h = H::new(System::Windows);
    let p = |h: &mut H, pc, mains| {
        h.ev(Event::Power {
            percent: Some(pc),
            charging: mains,
            on_mains: mains,
        })
        .facts
    };
    assert!(p(&mut h, 8, false).is_empty(), "first reading");
    let mut h = H::new(System::Windows);
    p(&mut h, 21, false);
    assert_eq!(
        p(&mut h, 19, false),
        vec![MediaFact::Peek(Peek::LowBattery(19))]
    );
    assert!(p(&mut h, 18, false).is_empty());
    let mut h = H::new(System::Windows);
    p(&mut h, 21, false);
    assert_eq!(
        p(&mut h, 9, false),
        vec![MediaFact::Peek(Peek::LowBattery(9))],
        "one peek"
    );
    assert_eq!(p(&mut h, 9, true), vec![MediaFact::Peek(Peek::Charging(9))]);
    assert!(p(&mut h, 9, false).is_empty(), "unplugging");
}

#[test]
fn t18_device_peeks() {
    let mut h = H::new(System::Linux);
    h.run(Input::System(&SystemEvent::Started));
    let r = bt_read(&mut h, Some(vec![dev("a", Some(true), Some(80))]));
    assert!(r.facts.is_empty(), "connected at the first reading");
    h.ev(Event::BluetoothChanged);
    let r = bt_read(
        &mut h,
        Some(vec![
            dev("a", Some(true), Some(16)),
            dev("b", Some(true), Some(60)),
        ]),
    );
    assert_eq!(
        r.facts,
        vec![MediaFact::Peek(Peek::Device {
            name: "b".into(),
            percent: 60,
            low: false
        })]
    );
    h.ev(Event::BluetoothChanged);
    let r = bt_read(
        &mut h,
        Some(vec![
            dev("a", Some(true), Some(15)),
            dev("b", Some(true), Some(60)),
        ]),
    );
    assert_eq!(
        r.facts,
        vec![MediaFact::Peek(Peek::Device {
            name: "a".into(),
            percent: 15,
            low: true
        })]
    );
    // Late level: c connects without one, the reading at 2 s brings it.
    h.ev(Event::BluetoothChanged);
    let r = bt_read(&mut h, Some(vec![dev("c", None, None)]));
    assert!(r.facts.is_empty());
    assert!(r.timers.contains(&(TimerKey::DevicePeek, true)));
    h.at(2000);
    h.timer(TimerKey::DevicePeek);
    let r = bt_read(&mut h, Some(vec![dev("c", None, Some(40))]));
    assert_eq!(
        r.facts,
        vec![MediaFact::Peek(Peek::Device {
            name: "c".into(),
            percent: 40,
            low: false
        })]
    );
    // d never gets a level: dropped with the 10 s answer.
    h.ev(Event::BluetoothChanged);
    bt_read(
        &mut h,
        Some(vec![dev("c", None, Some(40)), dev("d", None, None)]),
    );
    h.at(10_000);
    h.timer(TimerKey::DevicePeek);
    let r = bt_read(
        &mut h,
        Some(vec![dev("c", None, Some(40)), dev("d", None, None)]),
    );
    assert!(r.timers.contains(&(TimerKey::DevicePeek, false)));
    h.ev(Event::BluetoothChanged);
    let r = bt_read(
        &mut h,
        Some(vec![dev("c", None, Some(40)), dev("d", None, Some(10))]),
    );
    assert!(r.facts.is_empty(), "no peek after the wait ended");
}

// --- T19, T20: lyrics (MED-022, MED-023) ---

#[test]
fn t19_current_line_and_lit_words() {
    let lines = vec![
        (10_000, "a b c d e f g h i j".to_string()),
        (14_000, "next".to_string()),
    ];
    assert_eq!(logic::current_line(&lines, 12_000, None), (Some(0), 7));
    assert_eq!(
        logic::current_line(&lines, 9_800, None).0,
        None,
        "\"•••\" before 120 ms early"
    );
    assert_eq!(logic::current_line(&lines, 9_880, None).0, Some(0));
}

#[test]
fn t20_matching_and_cleaning() {
    let c = |l: u64| Candidate {
        length: Some(l),
        synced: true,
    };
    assert_eq!(
        logic::pick_lyrics(&[c(184_000), c(220_000)], Some(180_000)),
        Some(0)
    );
    assert_eq!(logic::pick_lyrics(&[c(230_000)], Some(180_000)), None);
    assert_eq!(
        logic::pick_lyrics(&[c(200_000), c(181_000)], Some(180_000)),
        Some(1)
    );
    assert_eq!(
        logic::pick_lyrics(
            &[Candidate {
                length: Some(1),
                synced: false
            }],
            None
        ),
        None
    );
    assert_eq!(logic::first_artist("A & B, C"), "A");
}

#[test]
fn t20_lyrics_get_search_cache_and_retry() {
    let mut h = H::new(System::Windows);
    h.ev(Event::Settings(Settings {
        lyrics: true,
        ..Settings::default()
    }));
    let mut p = player("a", "Song", PlayStatus::Playing);
    p.artist = "X & Y".into();
    let r = h.ev(Event::Players(vec![p.clone()]));
    let Some(Effect::FetchLyrics(op, LyricsRequest::Get { length_s: None, .. })) =
        r.effects.first().cloned()
    else {
        panic!("{r:?}")
    };
    // 503 on Get, then nothing on Search: retry once after 10 s, nothing cached.
    let r = h.ev(Event::LyricsReady(op, LyricsAnswer::Failed));
    let Some(Effect::FetchLyrics(op, LyricsRequest::Search { artist, .. })) =
        r.effects.first().cloned()
    else {
        panic!()
    };
    assert_eq!(artist, "X");
    let r = h.ev(Event::LyricsReady(op, LyricsAnswer::Nothing));
    assert_eq!(h.s.lyrics, Lyrics::RetryWait);
    assert!(r.timers.contains(&(TimerKey::LyricsRetry, true)));
    let r = h.timer(TimerKey::LyricsRetry);
    let op = ops_of(&r)[0];
    h.ev(Event::LyricsReady(
        op,
        LyricsAnswer::Found(vec![(0, "la".into()), (1000, "la".into())]),
    ));
    assert!(matches!(h.s.lyrics, Lyrics::Shown(_)));
    // Cached: the same track after the player went and came back needs no request (T31).
    h.ev(Event::Players(vec![]));
    assert_eq!(h.s.lyrics, Lyrics::Off);
    let r = h.ev(Event::Players(vec![p]));
    assert!(ops_of(&r).is_empty());
    assert!(matches!(h.s.lyrics, Lyrics::Shown(_)));
}

// --- T21: sleep timer (MED-024) ---

#[test]
fn t21_sleep_timer() {
    assert_eq!(logic::sleep_label(29 * 60_000 - 1), "29 min");
    assert_eq!(logic::sleep_label(60_000), "< 1 min");
    let mut h = H::new(System::Linux);
    h.ev(Event::Players(vec![player("a", "A", PlayStatus::Playing)]));
    let r = h.ui(Intent::SleepPicked(Some(15)));
    assert_eq!(r.facts, vec![MediaFact::Peek(Peek::SleepStarted(15))]);
    h.ui(Intent::SleepPicked(Some(30)));
    assert_eq!(h.s.sleep_left(h.now.wall), Some(30), "30 replaces 15");
    let r = h.ui(Intent::MoonSwitch);
    assert_eq!(r.effects, vec![Effect::SetSleepTimerSetting(false)]);
    assert!(
        matches!(h.s.sleep, Sleep::Running { .. }),
        "the timer stays"
    );
    // Wake after the end: fires once.
    h.at(31 * 60_000);
    let r = h.run(Input::System(&SystemEvent::Resumed { slept: true }));
    assert_eq!(cmds(&r), vec![MediaCommand::Pause]);
    assert!(r.facts.contains(&MediaFact::Peek(Peek::SleepEnded)));
    assert!(cmds(&h.timer(TimerKey::Sleep)).is_empty());
}

// --- T22: pause for calls (MED-025) ---

#[test]
fn t22_pause_and_resume() {
    let mut h = H::new(System::Windows);
    h.ev(Event::Players(vec![player("a", "A", PlayStatus::Playing)]));
    let r = h.ev(Event::CallStarted);
    assert_eq!(cmds(&r), vec![MediaCommand::Pause]);
    h.at(500);
    h.ev(Event::Players(vec![player("a", "A", PlayStatus::Playing)]));
    assert!(
        h.s.call_pause.is_some(),
        "late Playing within 1 s is ignored"
    );
    h.ev(Event::Players(vec![player("a", "A", PlayStatus::Paused)]));
    assert_eq!(cmds(&h.ev(Event::CallEnded)), vec![MediaCommand::Play]);
}

#[test]
fn t22_paused_before_and_play_during_call() {
    let mut h = H::new(System::Windows);
    h.ev(Event::Players(vec![player("a", "A", PlayStatus::Paused)]));
    assert!(cmds(&h.ev(Event::CallStarted)).is_empty());
    assert!(cmds(&h.ev(Event::CallEnded)).is_empty());
    h.ev(Event::Players(vec![player("a", "A", PlayStatus::Playing)]));
    h.ev(Event::CallStarted);
    h.ev(Event::Players(vec![player("a", "A", PlayStatus::Paused)]));
    h.ui(Intent::Play);
    assert!(h.s.call_pause.is_none());
    assert!(cmds(&h.ev(Event::CallEnded)).is_empty());
}

// --- T24, T25: facts and raising (MED-027, MED-028) ---

#[test]
fn t24_song_counted_once_not_on_resume() {
    let mut h = H::new(System::Linux);
    let r = h.ev(Event::Players(vec![player("a", "A", PlayStatus::Playing)]));
    assert!(r.facts.contains(&MediaFact::SongCounted));
    assert!(r.facts.contains(&MediaFact::NowPlaying(Some((
        "A".into(),
        "Artist".into(),
        "Spotify".into()
    )))));
    h.ev(Event::Players(vec![player("a", "A", PlayStatus::Paused)]));
    let r = h.ev(Event::Players(vec![player("a", "A", PlayStatus::Playing)]));
    assert!(!r.facts.contains(&MediaFact::SongCounted));
}

#[test]
fn t25_raise_closes_and_failure_peeks() {
    let mut h = H::new(System::Windows);
    h.ev(Event::Players(vec![player("a", "A", PlayStatus::Playing)]));
    let r = h.ui(Intent::OpenPlayer);
    assert!(r.facts.contains(&MediaFact::CloseNotch));
    let r = h.ev(Event::PlayerRaised(ops_of(&r)[0], false));
    assert_eq!(
        r.facts,
        vec![MediaFact::Peek(Peek::Failure("Can't open Spotify".into()))]
    );
}

// --- T5 (core part): equalizer level ---

#[test]
fn t5_silence_falls_to_the_floor() {
    let (mut c, mut p) = (0.0, 0.02);
    for _ in 0..50 {
        (c, p) = logic::loudness_step(0.2, c, p);
    }
    assert!(c > 0.9);
    for _ in 0..200 {
        (c, p) = logic::loudness_step(0.0, c, p);
    }
    assert!((logic::bar_target(c) - 0.22).abs() < 1e-3);
    assert_eq!(logic::loudness_step(f32::NAN, 0.0, 0.02).0, 0.0);
}
