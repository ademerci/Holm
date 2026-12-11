use std::collections::HashMap;
use std::future::ready;
use std::sync::Arc;

use crate::{BoxFuture, Subscription};

/// An app using the microphone or the camera right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SensorActivity {
    pub camera: bool,
    pub name: String,
    pub key: String,
    pub since: jiff::Timestamp,
}

/// Camera/microphone usage monitoring and global microphone mute.
pub trait SensorPlatform: Send + Sync {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn start(&self);
    fn stop(&self);
    /// Camera activities first, then ordered by start time.
    fn in_use(&self) -> Vec<SensorActivity>;
    fn try_get_microphone_mute(&self) -> Option<bool>;
    fn set_microphone_mute(&self, mute: bool);
}

/// Fallback when no sensor monitor backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoSensorPlatform;

impl SensorPlatform for NoSensorPlatform {
    fn subscribe_changed(&self, _cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn start(&self) {}
    fn stop(&self) {}
    fn in_use(&self) -> Vec<SensorActivity> {
        Vec::new()
    }
    fn try_get_microphone_mute(&self) -> Option<bool> {
        None
    }
    fn set_microphone_mute(&self, _mute: bool) {}
}

/// Permission status for reading other apps' notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotificationAccess {
    Off,
    Allowed,
    Denied,
    Unavailable,
}

/// A notification another app showed: its text lines in order (title first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemNotification {
    pub id: u32,
    pub app_id: Option<String>,
    pub app_name: Option<String>,
    pub lines: Vec<String>,
    pub time: jiff::Timestamp,
}

/// One snapshot of system notifications and per-app icon badges.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotificationSnapshot {
    pub toasts: Option<Vec<SystemNotification>>,
    pub badges: Option<HashMap<String, String>>,
    pub revisions: Option<HashMap<String, String>>,
}

/// Other apps' notifications and launcher/taskbar icon badges.
pub trait NotificationsPlatform: Send + Sync {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn access(&self) -> NotificationAccess;
    fn retains_toasts_across_restarts(&self) -> bool {
        false
    }
    fn start_async(&self, ask: bool) -> BoxFuture<'_, ()>;
    fn stop(&self);
    fn read_async(&self) -> BoxFuture<'_, NotificationSnapshot>;
    fn logo_of(&self, app_id: &str) -> Option<Vec<u8>>;
    fn access_hint(&self) -> Option<String>;
    fn open_access_settings(&self);
}

/// Fallback when no notifications backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoNotificationsPlatform;

impl NotificationsPlatform for NoNotificationsPlatform {
    fn subscribe_changed(&self, _cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn access(&self) -> NotificationAccess {
        NotificationAccess::Unavailable
    }
    fn start_async(&self, _ask: bool) -> BoxFuture<'_, ()> {
        Box::pin(ready(()))
    }
    fn stop(&self) {}
    fn read_async(&self) -> BoxFuture<'_, NotificationSnapshot> {
        Box::pin(ready(NotificationSnapshot::default()))
    }
    fn logo_of(&self, _app_id: &str) -> Option<Vec<u8>> {
        None
    }
    fn access_hint(&self) -> Option<String> {
        None
    }
    fn open_access_settings(&self) {}
}
