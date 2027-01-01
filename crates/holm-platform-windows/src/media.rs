#![cfg(target_os = "windows")]

//! Windows Global System Media Transport Controls (GSMTC) backend (`WindowsMediaPlatform.cs`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_platform::{BoxFuture, EventHub, MediaPlatform, MediaState, MediaTimeline, Subscription};
use windows_core::{IUnknown, Interface};

use crate::logic::media_aumid::{
    can_play_pause_from_flags, compute_seek_ticks, friendly_app_name, normalize_playback_rate,
    repeat_mode_from_winrt, select_session_index, winrt_datetime_to_timestamp,
    winrt_repeat_from_mode, winrt_timespan_to_duration,
};
use crate::win32::async_bridge::{ComGuard, spawn_mta_future};
use crate::win32::winrt_abi::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus, MediaPlaybackAutoRepeatMode,
    TypedEventHandler, read_stream_reference_bounded_with_seek_timeout,
};

const MAX_COVER_BYTES: usize = 8 * 1024 * 1024;
const COVER_READ_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct MediaInner {
    manager: Option<GlobalSystemMediaTransportControlsSessionManager>,
    mgr_tokens: Option<(i64, i64)>,
    hooked: Vec<(GlobalSystemMediaTransportControlsSession, i64, i64, i64)>,
    session: Option<GlobalSystemMediaTransportControlsSession>,
    properties: Option<GlobalSystemMediaTransportControlsSessionMediaProperties>,
    session_start_ticks: i64,
}

pub struct WindowsMediaPlatform {
    hub: EventHub<bool>,
    sessions_dirty: Arc<AtomicBool>,
    inner: Arc<Mutex<MediaInner>>,
}

impl Default for WindowsMediaPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsMediaPlatform {
    pub fn new() -> Self {
        Self {
            hub: EventHub::new(),
            sessions_dirty: Arc::new(AtomicBool::new(true)),
            inner: Arc::new(Mutex::new(MediaInner::default())),
        }
    }

    fn unhook_sessions(
        hooked: &mut Vec<(GlobalSystemMediaTransportControlsSession, i64, i64, i64)>,
    ) {
        for (session, t_props, t_play, t_tl) in hooked.drain(..) {
            if t_props != 0 {
                let _ = session.RemoveMediaPropertiesChanged(t_props);
            }
            if t_play != 0 {
                let _ = session.RemovePlaybackInfoChanged(t_play);
            }
            if t_tl != 0 {
                let _ = session.RemoveTimelinePropertiesChanged(t_tl);
            }
        }
    }

    fn is_session_playing(session: &GlobalSystemMediaTransportControlsSession) -> bool {
        session
            .GetPlaybackInfo()
            .and_then(|p| p.PlaybackStatus())
            .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
            .unwrap_or(false)
    }

    fn read_timeline_for(
        session: &GlobalSystemMediaTransportControlsSession,
        inner: &Arc<Mutex<MediaInner>>,
    ) -> Option<MediaTimeline> {
        let tl = session.GetTimelineProperties().ok()?;
        let start = tl.StartTime().ok()?.Duration;
        let end = tl.EndTime().ok()?.Duration;
        let pos = tl.Position().ok()?.Duration;
        let updated = tl.LastUpdatedTime().ok()?.UniversalTime;

        inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .session_start_ticks = start;

        Some(MediaTimeline {
            position: winrt_timespan_to_duration(pos.saturating_sub(start)),
            duration: winrt_timespan_to_duration(end.saturating_sub(start)),
            stamp: winrt_datetime_to_timestamp(updated).unwrap_or_else(jiff::Timestamp::now),
        })
    }

    fn spawn_session_action<F>(&self, action: F)
    where
        F: FnOnce(GlobalSystemMediaTransportControlsSession, i64) + Send + 'static,
    {
        let (session, start_ticks) = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            (guard.session.clone(), guard.session_start_ticks)
        };
        let Some(session) = session else {
            return;
        };
        std::thread::Builder::new()
            .name("holm-gsmtc-cmd".to_string())
            .spawn(move || {
                let _com = ComGuard::enter_mta();
                action(session, start_ticks);
            })
            .ok();
    }
}

impl Drop for WindowsMediaPlatform {
    fn drop(&mut self) {
        let _com = ComGuard::enter_mta();
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::unhook_sessions(&mut guard.hooked);
        if let (Some(mgr), Some((t_cur, t_sess))) = (guard.manager.take(), guard.mgr_tokens.take())
        {
            if t_cur != 0 {
                let _ = mgr.RemoveCurrentSessionChanged(t_cur);
            }
            if t_sess != 0 {
                let _ = mgr.RemoveSessionsChanged(t_sess);
            }
        }
        guard.session = None;
        guard.properties = None;
    }
}

impl MediaPlatform for WindowsMediaPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        self.hub.subscribe(Arc::new(move |&full| cb(full)))
    }

    fn start_async(&self) -> BoxFuture<'_, ()> {
        let hub = self.hub.clone();
        let dirty = Arc::clone(&self.sessions_dirty);
        let inner = Arc::clone(&self.inner);

        spawn_mta_future(move || {
            let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else {
                return;
            };
            let Ok(mgr) = op.get() else {
                return;
            };

            let hub_s = hub.clone();
            let dirty_s = Arc::clone(&dirty);
            let t_sess = mgr
                .SessionsChanged(&TypedEventHandler::new(move |_, _| {
                    dirty_s.store(true, Ordering::Release);
                    hub_s.emit(&true);
                    Ok(())
                }))
                .unwrap_or(0);

            let hub_c = hub.clone();
            let t_cur = mgr
                .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                    hub_c.emit(&true);
                    Ok(())
                }))
                .unwrap_or(0);

            {
                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                Self::unhook_sessions(&mut guard.hooked);
                if let (Some(old_mgr), Some((oc, os))) =
                    (guard.manager.take(), guard.mgr_tokens.take())
                {
                    if oc != 0 {
                        let _ = old_mgr.RemoveCurrentSessionChanged(oc);
                    }
                    if os != 0 {
                        let _ = old_mgr.RemoveSessionsChanged(os);
                    }
                }
                guard.manager = Some(mgr);
                guard.mgr_tokens = Some((t_cur, t_sess));
            }
            dirty.store(true, Ordering::Release);
            hub.emit(&true);
        })
    }

    fn read_async(&self) -> BoxFuture<'_, Option<MediaState>> {
        let hub = self.hub.clone();
        let dirty = Arc::clone(&self.sessions_dirty);
        let inner = Arc::clone(&self.inner);

        spawn_mta_future(move || {
            let manager = {
                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.properties = None;
                guard.manager.clone()
            }?;

            let mut sessions = Vec::new();
            if let Ok(view) = manager.GetSessions()
                && let Ok(count) = view.Size()
            {
                for idx in 0..count {
                    if let Ok(s) = view.GetAt(idx) {
                        sessions.push(s);
                    }
                }
            }

            if dirty.swap(false, Ordering::AcqRel) {
                let mut newly_hooked = Vec::with_capacity(sessions.len());
                for s in &sessions {
                    let h1 = hub.clone();
                    let t_props = s
                        .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                            h1.emit(&true);
                            Ok(())
                        }))
                        .unwrap_or(0);

                    let h2 = hub.clone();
                    let t_play = s
                        .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                            h2.emit(&true);
                            Ok(())
                        }))
                        .unwrap_or(0);

                    let h3 = hub.clone();
                    let t_tl = s
                        .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                            h3.emit(&false);
                            Ok(())
                        }))
                        .unwrap_or(0);

                    newly_hooked.push((s.clone(), t_props, t_play, t_tl));
                }
                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                Self::unhook_sessions(&mut guard.hooked);
                guard.hooked = newly_hooked;
            }

            let current = manager.GetCurrentSession().ok();
            let current_raw = current
                .as_ref()
                .and_then(|c| Interface::cast::<IUnknown>(c).ok())
                .map(|u| Interface::as_raw(&u));

            let mut current_idx = None;
            let mut playing = Vec::with_capacity(sessions.len());
            for (idx, s) in sessions.iter().enumerate() {
                if current_idx.is_none()
                    && let Some(cur_ptr) = current_raw
                    && let Ok(u) = Interface::cast::<IUnknown>(s)
                    && Interface::as_raw(&u) == cur_ptr
                {
                    current_idx = Some(idx);
                }
                playing.push(Self::is_session_playing(s));
            }

            let chosen = if let Some(ref cur) = current
                && current_idx.is_none()
                && Self::is_session_playing(cur)
            {
                Some(cur.clone())
            } else {
                select_session_index(current_idx, &playing)
                    .and_then(|idx| sessions.get(idx).cloned())
                    .or(current)
            };

            {
                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.session = chosen.clone();
            }
            let chosen = chosen?;

            let props = chosen.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
            let title = props
                .Title()
                .ok()
                .map(|h| h.to_string_lossy().trim().to_string())
                .unwrap_or_default();
            if title.is_empty() {
                return None;
            }

            {
                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.properties = Some(props.clone());
            }

            let artist = props
                .Artist()
                .ok()
                .map(|h| h.to_string_lossy().trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    props
                        .AlbumArtist()
                        .ok()
                        .map(|h| h.to_string_lossy().trim().to_string())
                })
                .unwrap_or_default();
            let album = props
                .AlbumTitle()
                .ok()
                .map(|h| h.to_string_lossy().trim().to_string())
                .unwrap_or_default();
            let app_id = chosen
                .SourceAppUserModelId()
                .ok()
                .map(|h| h.to_string_lossy())
                .unwrap_or_default();
            let app = friendly_app_name(Some(&app_id));

            let mut state = MediaState {
                title,
                artist,
                album,
                app,
                app_id,
                ..MediaState::default()
            };

            if let Ok(playback) = chosen.GetPlaybackInfo() {
                state.is_playing = playback
                    .PlaybackStatus()
                    .map(|st| {
                        st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
                    })
                    .unwrap_or(false);

                if let Ok(c) = playback.Controls() {
                    let toggle = c.IsPlayPauseToggleEnabled().unwrap_or(false);
                    let play = c.IsPlayEnabled().unwrap_or(false);
                    let pause = c.IsPauseEnabled().unwrap_or(false);
                    state.can_play_pause = can_play_pause_from_flags(toggle, play, pause);
                    state.can_next = c.IsNextEnabled().unwrap_or(false);
                    state.can_previous = c.IsPreviousEnabled().unwrap_or(false);
                    state.can_seek = c.IsPlaybackPositionEnabled().unwrap_or(false);
                    state.can_shuffle = c.IsShuffleEnabled().unwrap_or(false);
                    state.can_repeat = c.IsRepeatEnabled().unwrap_or(false);
                } else {
                    state.can_play_pause = true;
                }

                state.shuffle = playback.IsShuffleActive().ok().and_then(|r| r.Value().ok());
                state.repeat = playback
                    .AutoRepeatMode()
                    .ok()
                    .and_then(|r| r.Value().ok())
                    .map(|m| repeat_mode_from_winrt(m.0));
                state.rate = normalize_playback_rate(
                    playback.PlaybackRate().ok().and_then(|r| r.Value().ok()),
                );
            }

            state.timeline = Self::read_timeline_for(&chosen, &inner);
            Some(state)
        })
    }

    fn read_timeline(&self) -> Option<MediaTimeline> {
        let _com = ComGuard::enter_mta();
        let session = self
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .session
            .clone()?;
        Self::read_timeline_for(&session, &self.inner)
    }

    fn read_cover_async(&self) -> BoxFuture<'_, Option<Vec<u8>>> {
        let inner = Arc::clone(&self.inner);
        spawn_mta_future(move || {
            let deadline = Instant::now() + COVER_READ_TIMEOUT;
            let (mut thumb, session) = {
                let guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                let thumb = guard.properties.as_ref().and_then(|p| p.Thumbnail().ok());
                (thumb, guard.session.clone())
            };
            if thumb.is_none()
                && let Some(session) = session
                && let Ok(op) = session.TryGetMediaPropertiesAsync()
                && let Ok(props) = op.get_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                thumb = props.Thumbnail().ok();
                inner.lock().unwrap_or_else(|e| e.into_inner()).properties = Some(props);
            }
            let thumb = thumb?;
            read_stream_reference_bounded_with_seek_timeout(
                &thumb,
                MAX_COVER_BYTES,
                true,
                deadline.saturating_duration_since(Instant::now()),
            )
        })
    }

    fn play_pause(&self) {
        self.spawn_session_action(|s, _| {
            if let Ok(op) = s.TryTogglePlayPauseAsync() {
                let _ = op.get();
            }
        });
    }

    fn play(&self) {
        self.spawn_session_action(|s, _| {
            if let Ok(op) = s.TryPlayAsync() {
                let _ = op.get();
            }
        });
    }

    fn pause(&self) {
        self.spawn_session_action(|s, _| {
            if let Ok(op) = s.TryPauseAsync() {
                let _ = op.get();
            }
        });
    }

    fn next(&self) {
        self.spawn_session_action(|s, _| {
            if let Ok(op) = s.TrySkipNextAsync() {
                let _ = op.get();
            }
        });
    }

    fn previous(&self) {
        self.spawn_session_action(|s, _| {
            if let Ok(op) = s.TrySkipPreviousAsync() {
                let _ = op.get();
            }
        });
    }

    fn seek(&self, position: jiff::SignedDuration) {
        self.spawn_session_action(move |s, start_ticks| {
            let target = compute_seek_ticks(start_ticks, position);
            if let Ok(op) = s.TryChangePlaybackPositionAsync(target) {
                let _ = op.get();
            }
        });
    }

    fn set_shuffle(&self, on: bool) {
        self.spawn_session_action(move |s, _| {
            if let Ok(op) = s.TryChangeShuffleActiveAsync(on) {
                let _ = op.get();
            }
        });
    }

    fn set_repeat(&self, mode: i32) {
        let winrt_mode = MediaPlaybackAutoRepeatMode(winrt_repeat_from_mode(mode));
        self.spawn_session_action(move |s, _| {
            if let Ok(op) = s.TryChangeAutoRepeatModeAsync(winrt_mode) {
                let _ = op.get();
            }
        });
    }
}
