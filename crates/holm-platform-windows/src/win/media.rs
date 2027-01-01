//! The media thread (C.8): the system media sessions (`GlobalSystemMediaTransportControlsSessionManager`), read
//! 120 ms after the last notice and at the latest 1 s after the first (`pure::players::Settle`), sent as `Players`;
//! commands, covers and raising on the job pool against the sessions of the last reading.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use holm_base::msg::WorkerId;
use holm_platform::{MediaCommand, PlatformEvent, PlayStatus, PlayerSnapshot, Repeat};
use windows::Foundation::{IAsyncInfo, IAsyncOperation, TypedEventHandler};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{Interface, RuntimeType};

use super::WindowsPlatform;
use crate::pure::players::{self, Settle};

static WANTED: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Notices of the handlers and a change of the want wake the thread.
static WAKE: (Mutex<Settle>, Condvar) = (Mutex::new(Settle::new()), Condvar::new());
/// The sessions of the last reading with their ids; commands go to these.
static LAST: Mutex<Vec<(String, Session)>> = Mutex::new(Vec::new());

const COVER_MAX: u64 = 8 * 1024 * 1024;
const WAIT: Duration = Duration::from_secs(10);

fn notice() {
    WAKE.0.lock().unwrap().notice(Instant::now());
    WAKE.1.notify_all();
}

/// `Want(Media, on)`.
pub fn want(p: &WindowsPlatform, on: bool) {
    WANTED.store(on, Ordering::Release);
    WAKE.1.notify_all();
    if on && !RUNNING.swap(true, Ordering::AcqRel) {
        let me = p.me.upgrade();
        p.threads.spawn(
            WorkerId::Media,
            256 * 1024,
            Box::new(move || {
                let Some(p) = me else {
                    RUNNING.store(false, Ordering::Release);
                    return;
                };
                run(&p);
                RUNNING.store(false, Ordering::Release);
                if WANTED.load(Ordering::Acquire) {
                    want(&p, true);
                }
            }),
        );
    }
}

#[cfg(test)]
pub fn running() -> bool {
    RUNNING.load(Ordering::Acquire)
}

fn wanted() -> bool {
    WANTED.load(Ordering::Acquire)
}

/// Waits for an async operation at most `d`; cancelled and `None` after that or on an error.
fn wait<T: RuntimeType + 'static>(op: IAsyncOperation<T>, d: Duration) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    op.when(move |_| {
        let _ = tx.send(());
    })
    .ok()?;
    match rx.recv_timeout(d) {
        Ok(()) => op.GetResults().ok(),
        Err(_) => {
            if let Ok(i) = op.cast::<IAsyncInfo>() {
                let _ = i.Cancel();
            }
            None
        }
    }
}

fn handler<S: RuntimeType + 'static, A: RuntimeType + 'static>() -> TypedEventHandler<S, A> {
    TypedEventHandler::new(|_, _| {
        notice();
        Ok(())
    })
}

/// Sleeps until `until`, a notice-free change of the want, or the due time of a burst; false when the topic went.
fn nap(until: Instant) -> bool {
    let mut g = WAKE.0.lock().unwrap();
    while wanted() && Instant::now() < until {
        let left = until.saturating_duration_since(Instant::now());
        g = WAKE.1.wait_timeout(g, left).unwrap().0;
    }
    wanted()
}

fn run(p: &WindowsPlatform) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut fails = 0;
    while wanted() {
        let m = Manager::RequestAsync().ok().and_then(|op| wait(op, WAIT));
        let Some(m) = m else {
            p.log("media manager", super::calls::last_error());
            p.send(PlatformEvent::PlayersFailed);
            if !nap(Instant::now() + players::retry_delay(fails)) {
                break;
            }
            fails += 1;
            continue;
        };
        watch(p, &m);
        break;
    }
    LAST.lock().unwrap().clear();
}

/// Registered with the manager until the topic goes: a reading at once (D), then one per burst.
fn watch(p: &WindowsPlatform, m: &Manager) {
    let t1 = m.CurrentSessionChanged(&handler()).ok();
    let t2 = m.SessionsChanged(&handler()).ok();
    let mut per_session: Vec<(Session, [Option<i64>; 3])> = Vec::new();
    notice(); // the first reading, 120 ms from now (D: send the current value)
    loop {
        let due = {
            let mut g = WAKE.0.lock().unwrap();
            loop {
                if !wanted() {
                    break None;
                }
                match g.due() {
                    Some(d) if d <= Instant::now() => {
                        g.take();
                        break Some(());
                    }
                    Some(d) => {
                        let left = d.saturating_duration_since(Instant::now());
                        g = WAKE.1.wait_timeout(g, left).unwrap().0;
                    }
                    None => g = WAKE.1.wait(g).unwrap(),
                }
            }
        };
        if due.is_none() {
            break;
        }
        // Notices during the reading make exactly one more reading after it.
        let e = match read(m) {
            Some((snaps, sessions)) => {
                for (s, tokens) in per_session.drain(..) {
                    unregister(&s, tokens);
                }
                per_session = sessions
                    .iter()
                    .map(|(_, s)| (s.clone(), register(s)))
                    .collect();
                *LAST.lock().unwrap() = sessions;
                PlatformEvent::Players(snaps)
            }
            None => PlatformEvent::PlayersFailed,
        };
        p.send(e);
    }
    for (s, tokens) in per_session {
        unregister(&s, tokens);
    }
    if let Some(t) = t1 {
        let _ = m.RemoveCurrentSessionChanged(t);
    }
    if let Some(t) = t2 {
        let _ = m.RemoveSessionsChanged(t);
    }
}

fn register(s: &Session) -> [Option<i64>; 3] {
    [
        s.MediaPropertiesChanged(&handler()).ok(),
        s.TimelinePropertiesChanged(&handler()).ok(),
        s.PlaybackInfoChanged(&handler()).ok(),
    ]
}

fn unregister(s: &Session, t: [Option<i64>; 3]) {
    if let Some(t) = t[0] {
        let _ = s.RemoveMediaPropertiesChanged(t);
    }
    if let Some(t) = t[1] {
        let _ = s.RemoveTimelinePropertiesChanged(t);
    }
    if let Some(t) = t[2] {
        let _ = s.RemovePlaybackInfoChanged(t);
    }
}

fn now_utc() -> i64 {
    let ft = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    ((ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64) as i64
}

/// All sessions as snapshots, or `None` when the list cannot be read.
type Reading = (Vec<PlayerSnapshot>, Vec<(String, Session)>);

fn read(m: &Manager) -> Option<Reading> {
    let list = m.GetSessions().ok()?;
    let current = m.GetCurrentSession().ok();
    let sessions: Vec<Session> = (0..list.Size().ok()?)
        .filter_map(|i| list.GetAt(i).ok())
        .collect();
    let app_ids: Vec<String> = sessions
        .iter()
        .map(|s| {
            s.SourceAppUserModelId()
                .map(|h| h.to_string_lossy())
                .unwrap_or_default()
        })
        .collect();
    let ids = players::ids(&app_ids);
    let windows = super::front::top_windows();
    let mut snaps = Vec::new();
    for ((s, app), id) in sessions.iter().zip(&app_ids).zip(&ids) {
        snaps.push(snapshot(s, app, id, current.as_ref(), &windows));
    }
    Some((snaps, ids.into_iter().zip(sessions).collect()))
}

fn snapshot(
    s: &Session,
    app: &str,
    id: &str,
    current: Option<&Session>,
    windows: &[(windows::Win32::Foundation::HWND, String)],
) -> PlayerSnapshot {
    let props = s
        .TryGetMediaPropertiesAsync()
        .ok()
        .and_then(|op| wait(op, WAIT));
    let text = |f: &dyn Fn() -> windows::core::Result<windows::core::HSTRING>| {
        f().map(|h| h.to_string_lossy()).unwrap_or_default()
    };
    let (title, mut artist, album) = match &props {
        Some(m) => (
            text(&|| m.Title()),
            text(&|| m.Artist()),
            text(&|| m.AlbumTitle()),
        ),
        None => Default::default(),
    };
    // Windows: without an artist, the album artist (M1).
    if artist.is_empty()
        && let Some(m) = &props
    {
        artist = text(&|| m.AlbumArtist());
    }
    let info = s.GetPlaybackInfo().ok();
    let status = match info.as_ref().and_then(|i| i.PlaybackStatus().ok()) {
        Some(Status::Playing) => PlayStatus::Playing,
        Some(Status::Paused) => PlayStatus::Paused,
        _ => PlayStatus::Stopped,
    };
    let speed = info
        .as_ref()
        .and_then(|i| i.PlaybackRate().ok())
        .and_then(|r| r.Value().ok())
        .unwrap_or(1.0);
    let controls = info.as_ref().and_then(|i| i.Controls().ok());
    let c = |f: &dyn Fn(
        &windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackControls,
    ) -> windows::core::Result<bool>| {
        controls.as_ref().and_then(|c| f(c).ok()).unwrap_or(false)
    };
    let shuffle = c(&|c| c.IsShuffleEnabled())
        .then(|| info.as_ref()?.IsShuffleActive().ok()?.Value().ok())
        .flatten();
    let repeat = c(&|c| c.IsRepeatEnabled())
        .then(|| {
            Some(match info.as_ref()?.AutoRepeatMode().ok()?.Value().ok()? {
                MediaPlaybackAutoRepeatMode::Track => Repeat::One,
                MediaPlaybackAutoRepeatMode::List => Repeat::All,
                _ => Repeat::Off,
            })
        })
        .flatten();
    let (length, position) = match s.GetTimelineProperties() {
        Ok(t) => players::timeline(
            t.StartTime().map_or(0, |x| x.duration),
            t.EndTime().map_or(0, |x| x.duration),
            t.Position().map_or(0, |x| x.duration),
            t.LastUpdatedTime().map_or(0, |x| x.universal_time),
            now_utc(),
            status == PlayStatus::Playing,
            speed,
        ),
        Err(_) => (None, 0),
    };
    PlayerSnapshot {
        id: id.to_string(),
        app_name: players::app_name(app),
        title,
        artist,
        album,
        length,
        position,
        at: super::env::mono_now(),
        speed,
        status,
        play_pause: c(&|c| c.IsPlayPauseToggleEnabled())
            || c(&|c| c.IsPlayEnabled())
            || c(&|c| c.IsPauseEnabled()),
        previous: c(&|c| c.IsPreviousEnabled()),
        next: c(&|c| c.IsNextEnabled()),
        shuffle,
        repeat,
        can_seek: c(&|c| c.IsPlaybackPositionEnabled()),
        // shortcut: a Store app counts only by its window until `ActivateApplication` is built (findings 12).
        can_raise: windows
            .iter()
            .any(|(_, prog)| players::window_matches(app, prog)),
        is_current: current.is_some_and(|c| c.as_raw() == s.as_raw() || c == s),
    }
}

fn session(id: &str) -> Option<Session> {
    LAST.lock()
        .unwrap()
        .iter()
        .find(|(i, _)| i == id)
        .map(|(_, s)| s.clone())
}

/// `MediaCommand`: the player's answer; a refusal is `false` and nothing else.
pub fn command(player: &str, cmd: MediaCommand) -> bool {
    let Some(s) = session(player) else {
        return false;
    };
    let op = match cmd {
        MediaCommand::Play => s.TryPlayAsync(),
        MediaCommand::Pause => s.TryPauseAsync(),
        MediaCommand::Next => s.TrySkipNextAsync(),
        MediaCommand::Previous => s.TrySkipPreviousAsync(),
        MediaCommand::Shuffle(on) => s.TryChangeShuffleActiveAsync(on),
        MediaCommand::Repeat(r) => s.TryChangeAutoRepeatModeAsync(match r {
            Repeat::Off => MediaPlaybackAutoRepeatMode::None,
            Repeat::One => MediaPlaybackAutoRepeatMode::Track,
            Repeat::All => MediaPlaybackAutoRepeatMode::List,
        }),
        // Relative to the reported start (C.8).
        MediaCommand::Seek(ms) => {
            let start = s
                .GetTimelineProperties()
                .and_then(|t| t.StartTime())
                .map_or(0, |x| x.duration);
            s.TryChangePlaybackPositionAsync(
                start.saturating_add(ms.min(i64::MAX as u64 / 10_000) as i64 * 10_000),
            )
        }
    };
    op.ok().and_then(|op| wait(op, WAIT)).unwrap_or(false)
}

/// `ReadCover`: the thumbnail stream, at most 8 MiB and 10 s in all, else `None`.
pub fn cover(player: &str) -> Option<Vec<u8>> {
    let end = Instant::now() + WAIT;
    let left = || end.saturating_duration_since(Instant::now());
    let s = session(player)?;
    let props = wait(s.TryGetMediaPropertiesAsync().ok()?, left())?;
    let stream = wait(props.Thumbnail().ok()?.OpenReadAsync().ok()?, left())?;
    let size = stream.Size().ok()?;
    if size == 0 || size > COVER_MAX {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let load: IAsyncOperation<u32> = reader.LoadAsync(size as u32).ok()?.cast().ok()?;
    let n = wait(load, left())?;
    let mut buf = vec![0u8; n as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(buf)
}

/// `RaisePlayer`: a window of the player's program is restored and brought to the front.
/// shortcut: a Store app (`!` in the id) is matched by its window only, not started with `ActivateApplication`
/// (findings 12).
pub fn raise(player: &str) -> bool {
    let app = player.split('#').next().unwrap_or(player);
    super::front::top_windows()
        .into_iter()
        .find(|(_, prog)| players::window_matches(app, prog))
        .is_some_and(|(h, _)| super::front::bring_to_front(h))
}
