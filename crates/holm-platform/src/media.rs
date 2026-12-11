use std::future::ready;
use std::sync::Arc;

use crate::{BoxFuture, Subscription};

/// Where a player is in its track, and when it said so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaTimeline {
    pub position: jiff::SignedDuration,
    pub duration: jiff::SignedDuration,
    pub stamp: jiff::Timestamp,
}

/// What a player says about itself, as the system reports it. No pictures: the cover is read separately.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaState {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// The player's name as people know it ("Spotify", "Chrome").
    pub app: String,
    /// The system's own id for the player (Windows: AppUserModelID; Linux: MPRIS bus name).
    pub app_id: String,
    pub is_playing: bool,
    /// `None` when the player doesn't report it.
    pub shuffle: Option<bool>,
    /// `0` off, `1` repeat one, `2` repeat all; `None` when the player doesn't report it.
    pub repeat: Option<i32>,
    pub can_shuffle: bool,
    pub can_repeat: bool,
    pub can_seek: bool,
    pub can_previous: bool,
    pub can_next: bool,
    pub can_play_pause: bool,
    pub rate: f64,
    pub timeline: Option<MediaTimeline>,
}

impl Default for MediaState {
    fn default() -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            app: String::new(),
            app_id: String::new(),
            is_playing: false,
            shuffle: None,
            repeat: None,
            can_shuffle: false,
            can_repeat: false,
            can_seek: false,
            can_previous: false,
            can_next: false,
            can_play_pause: false,
            rate: 1.0,
            timeline: None,
        }
    }
}

/// The system's media sessions (Windows: GSMTC; Linux: MPRIS). Event driven: backends must not poll.
pub trait MediaPlatform: Send + Sync {
    /// Something changed; raised on any thread. The argument is `false` when only a timeline moved.
    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription;
    fn start_async(&self) -> BoxFuture<'_, ()>;
    fn read_async(&self) -> BoxFuture<'_, Option<MediaState>>;
    fn read_timeline(&self) -> Option<MediaTimeline>;
    fn read_cover_async(&self) -> BoxFuture<'_, Option<Vec<u8>>>;
    fn play_pause(&self);
    fn play(&self);
    fn pause(&self);
    fn next(&self);
    fn previous(&self);
    fn seek(&self, position: jiff::SignedDuration);
    fn set_shuffle(&self, on: bool);
    /// `0` off, `1` repeat one, `2` repeat all.
    fn set_repeat(&self, mode: i32);
}

/// Fallback when no media session backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoMediaPlatform;

impl MediaPlatform for NoMediaPlatform {
    fn subscribe_changed(&self, _cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn start_async(&self) -> BoxFuture<'_, ()> {
        Box::pin(ready(()))
    }
    fn read_async(&self) -> BoxFuture<'_, Option<MediaState>> {
        Box::pin(ready(None))
    }
    fn read_timeline(&self) -> Option<MediaTimeline> {
        None
    }
    fn read_cover_async(&self) -> BoxFuture<'_, Option<Vec<u8>>> {
        Box::pin(ready(None))
    }
    fn play_pause(&self) {}
    fn play(&self) {}
    fn pause(&self) {}
    fn next(&self) {}
    fn previous(&self) {}
    fn seek(&self, _position: jiff::SignedDuration) {}
    fn set_shuffle(&self, _on: bool) {}
    fn set_repeat(&self, _mode: i32) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_state_default_sets_rate_one() {
        let state = MediaState::default();
        assert_eq!(state.rate, 1.0);
        assert!(!state.is_playing);
        assert!(state.timeline.is_none());
        assert!(state.shuffle.is_none());
        assert!(state.repeat.is_none());
    }
}
