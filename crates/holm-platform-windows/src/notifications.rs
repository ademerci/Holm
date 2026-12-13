#![cfg(target_os = "windows")]

//! Windows notification listener (`UserNotificationListener`) and `wpndatabase.db` badge/fingerprint
//! watcher (`WindowsNotificationsPlatform.cs`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use holm_platform::{
    BoxFuture, EventHub, NotificationAccess, NotificationSnapshot, NotificationsPlatform,
    Subscription, SystemNotification,
};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadDirectoryChangesW,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{
    CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::logic::notifications::{
    NotificationBadges, access_hint as logic_access_hint, notification_time_or_now,
    should_query_toasts, stamp_changed,
};
use crate::win32::async_bridge::{ComGuard, spawn_mta_future};
use crate::win32::native::to_wide;
use crate::win32::win_sqlite;
use crate::win32::winrt_abi::{
    KnownNotificationBindings, NotificationKinds, Size, TypedEventHandler, UserNotification,
    UserNotificationListener, UserNotificationListenerAccessStatus,
    read_stream_reference_bounded_with_seek_timeout,
};

const MAX_LOGO_BYTES: usize = 1024 * 1024;
const LOGO_READ_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_LOGOS: usize = 128;
const MAX_LOGO_TRIED: usize = 256;
const SETTLE_MS: u64 = 700;
const POLL_MS: u64 = 2000;
const WAIT_OBJECT_0: u32 = 0;

struct SendHandle(HANDLE);
unsafe impl Send for SendHandle {}
unsafe impl Sync for SendHandle {}

impl Drop for SendHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

struct NotificationsInner {
    access: NotificationAccess,
    listener: Option<UserNotificationListener>,
    listener_token: i64,
    stamp: Option<String>,
    toast_print: Option<String>,
    logos: HashMap<String, Vec<u8>>,
    logo_bytes: usize,
    logo_order: VecDeque<String>,
    logo_tried: HashSet<String>,
    logo_tried_order: VecDeque<String>,
    watcher_thread: Option<JoinHandle<()>>,
    stop_event: Option<SendHandle>,
}

impl NotificationsInner {
    /// True the first time an app's logo is asked for; only the last [`MAX_LOGO_TRIED`] apps
    /// are remembered.
    fn try_reserve_logo_load(&mut self, app_id: &str) -> bool {
        if !self.logo_tried.insert(app_id.to_string()) {
            return false;
        }
        self.logo_tried_order.push_back(app_id.to_string());
        while self.logo_tried_order.len() > MAX_LOGO_TRIED {
            if let Some(oldest) = self.logo_tried_order.pop_front() {
                self.logo_tried.remove(&oldest);
            }
        }
        true
    }

    /// Keeps at most [`MAX_LOGOS`] logos, the oldest making room, and none once stopped.
    fn store_logo(&mut self, running: bool, app_id: String, bytes: Vec<u8>) {
        if !running {
            return;
        }
        let known = match self.logos.remove(&app_id) {
            Some(old) => {
                self.logo_bytes -= old.len();
                true
            }
            None => false,
        };
        while !known && self.logos.len() >= MAX_LOGOS {
            let Some(oldest) = self.logo_order.pop_front() else {
                break;
            };
            if let Some(old) = self.logos.remove(&oldest) {
                self.logo_bytes -= old.len();
            }
        }
        // All logos together stay within the size of one.
        if self.logo_bytes + bytes.len() > MAX_LOGO_BYTES {
            self.logo_order.retain(|id| *id != app_id);
            return;
        }
        if !known {
            self.logo_order.push_back(app_id.clone());
        }
        self.logo_bytes += bytes.len();
        self.logos.insert(app_id, bytes);
    }

    fn clear_logos(&mut self) {
        self.logos.clear();
        self.logo_bytes = 0;
        self.logo_order.clear();
        self.logo_tried.clear();
        self.logo_tried_order.clear();
    }
}

impl Default for NotificationsInner {
    fn default() -> Self {
        Self {
            access: NotificationAccess::Off,
            listener: None,
            listener_token: 0,
            stamp: None,
            toast_print: None,
            logos: HashMap::new(),
            logo_bytes: 0,
            logo_order: VecDeque::new(),
            logo_tried: HashSet::new(),
            logo_tried_order: VecDeque::new(),
            watcher_thread: None,
            stop_event: None,
        }
    }
}

pub struct WindowsNotificationsPlatform {
    hub: EventHub<()>,
    running: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    inner: Arc<Mutex<NotificationsInner>>,
}

impl Default for WindowsNotificationsPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsNotificationsPlatform {
    pub fn new() -> Self {
        Self {
            hub: EventHub::new(),
            running: Arc::new(AtomicBool::new(false)),
            generation: Arc::new(AtomicU64::new(0)),
            inner: Arc::new(Mutex::new(NotificationsInner::default())),
        }
    }

    fn check_stamp(running: &AtomicBool, inner: &Mutex<NotificationsInner>, hub: &EventHub<()>) {
        if !running.load(Ordering::Acquire) {
            return;
        }
        let curr = NotificationBadges::stamp(None);
        let should_emit = {
            let guard = inner.lock().unwrap_or_else(|e| e.into_inner());
            match (guard.stamp.as_deref(), curr.as_deref()) {
                (Some(prev), Some(c)) => prev != c,
                (None, None) => false,
                _ => stamp_changed(guard.stamp.as_deref(), curr.as_deref()),
            }
        };
        if should_emit {
            hub.emit(&());
        }
    }

    fn start_watcher(&self) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.watcher_thread.is_some() {
            return;
        }
        let stop_raw = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        if stop_raw.is_null() {
            return;
        }
        let stop_handle = SendHandle(stop_raw);
        let stop_raw_val = stop_raw as usize;
        let running = Arc::clone(&self.running);
        let inner = Arc::clone(&self.inner);
        let hub = self.hub.clone();

        if let Ok(handle) = std::thread::Builder::new()
            .name("holm-notif-watch".to_string())
            .spawn(move || {
                Self::watcher_loop(stop_raw_val as HANDLE, running, inner, hub);
            })
        {
            guard.stop_event = Some(stop_handle);
            guard.watcher_thread = Some(handle);
        }
    }

    fn watcher_loop(
        stop_event: HANDLE,
        running: Arc<AtomicBool>,
        inner: Arc<Mutex<NotificationsInner>>,
        hub: EventHub<()>,
    ) {
        let folder = NotificationBadges::default_folder();
        let dir_handle = if folder.is_dir() {
            let wdir = to_wide(&folder.to_string_lossy());
            let h = unsafe {
                CreateFileW(
                    wdir.as_ptr(),
                    FILE_LIST_DIRECTORY,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    ptr::null(),
                    OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                    ptr::null_mut(),
                )
            };
            if h == INVALID_HANDLE_VALUE || h.is_null() {
                None
            } else {
                Some(HandleGuard(h))
            }
        } else {
            None
        };

        let Some(dir) = dir_handle else {
            while running.load(Ordering::Acquire) {
                let w = unsafe { WaitForSingleObject(stop_event, POLL_MS as u32) };
                if w == WAIT_OBJECT_0 || !running.load(Ordering::Acquire) {
                    break;
                }
                Self::check_stamp(&running, &inner, &hub);
            }
            return;
        };

        let dir_event_raw = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        if dir_event_raw.is_null() {
            return;
        }
        let dir_event = HandleGuard(dir_event_raw);
        let mut notify_buf = vec![0u8; 4096];
        let mut overlapped = OVERLAPPED::default();
        let mut pending = Self::arm_dir_watch(dir.0, dir_event.0, &mut notify_buf, &mut overlapped);

        let mut settle_deadline: Option<Instant> = None;
        let mut next_poll = Instant::now() + Duration::from_millis(POLL_MS);

        while running.load(Ordering::Acquire) {
            let now = Instant::now();
            let next_wake = match settle_deadline {
                Some(sd) if sd < next_poll => sd,
                _ => next_poll,
            };
            let wait_ms = next_wake
                .saturating_duration_since(now)
                .as_millis()
                .clamp(1, POLL_MS as u128) as u32;

            if pending {
                let handles = [stop_event, dir_event.0];
                let res = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, wait_ms) };
                if res == WAIT_OBJECT_0 {
                    unsafe {
                        CancelIoEx(dir.0, ptr::null());
                    }
                    break;
                } else if res == WAIT_OBJECT_0 + 1 {
                    let mut bytes = 0u32;
                    let _ = unsafe { GetOverlappedResult(dir.0, &overlapped, &mut bytes, 0) };
                    pending =
                        Self::arm_dir_watch(dir.0, dir_event.0, &mut notify_buf, &mut overlapped);
                    settle_deadline = Some(Instant::now() + Duration::from_millis(SETTLE_MS));
                    continue;
                }
            } else {
                let res = unsafe { WaitForSingleObject(stop_event, wait_ms) };
                if res == WAIT_OBJECT_0 {
                    break;
                }
            }

            let now = Instant::now();
            let mut should_check = false;
            if let Some(sd) = settle_deadline
                && now >= sd
            {
                settle_deadline = None;
                should_check = true;
            }
            if now >= next_poll {
                next_poll = now + Duration::from_millis(POLL_MS);
                should_check = true;
            }
            if should_check {
                Self::check_stamp(&running, &inner, &hub);
            }
        }
    }

    fn arm_dir_watch(
        dir_handle: HANDLE,
        event: HANDLE,
        buf: &mut [u8],
        overlapped: &mut OVERLAPPED,
    ) -> bool {
        unsafe {
            ResetEvent(event);
            *overlapped = std::mem::zeroed();
            overlapped.hEvent = event;
            let filter = FILE_NOTIFY_CHANGE_FILE_NAME
                | FILE_NOTIFY_CHANGE_LAST_WRITE
                | FILE_NOTIFY_CHANGE_SIZE;
            let mut bytes = 0u32;
            ReadDirectoryChangesW(
                dir_handle,
                buf.as_mut_ptr().cast::<c_void>(),
                buf.len() as u32,
                0,
                filter,
                &mut bytes,
                overlapped,
                None,
            ) != 0
        }
    }

    fn convert_notification(
        notif: &UserNotification,
        toast_generic: Option<&windows_core::HSTRING>,
    ) -> Option<(SystemNotification, Option<crate::win32::winrt_abi::AppInfo>)> {
        let id = notif.Id().ok()?;
        let app_info = notif.AppInfo().ok();
        let app_id = app_info
            .as_ref()
            .and_then(|a| a.AppUserModelId().ok())
            .map(|s| s.to_string_lossy())
            .filter(|s| !s.is_empty());
        let app_name = app_info
            .as_ref()
            .and_then(|a| a.DisplayInfo().ok())
            .and_then(|d| d.DisplayName().ok())
            .map(|s| s.to_string_lossy());

        let mut lines = Vec::new();
        if let Some(tmpl) = toast_generic
            && let Ok(n) = notif.Notification()
            && let Ok(vis) = n.Visual()
            && let Ok(binding) = vis.GetBinding(tmpl)
            && let Ok(elems) = binding.GetTextElements()
            && let Ok(count) = elems.Size()
        {
            for idx in 0..count {
                if let Ok(elem) = elems.GetAt(idx)
                    && let Ok(txt) = elem.Text()
                {
                    lines.push(txt.to_string_lossy());
                }
            }
        }

        let universal_time = notif
            .CreationTime()
            .ok()
            .map(|dt| dt.UniversalTime)
            .unwrap_or(0);
        let time = notification_time_or_now(universal_time, jiff::Timestamp::now());

        Some((
            SystemNotification {
                id,
                app_id,
                app_name,
                lines,
                time,
            },
            app_info,
        ))
    }
}

impl Drop for WindowsNotificationsPlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

impl NotificationsPlatform for WindowsNotificationsPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.hub.subscribe(Arc::new(move |_: &()| cb()))
    }

    fn access(&self) -> NotificationAccess {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).access
    }

    fn retains_toasts_across_restarts(&self) -> bool {
        true
    }

    fn start_async(&self, ask: bool) -> BoxFuture<'_, ()> {
        let generation = self.generation.load(Ordering::Acquire);
        if !self.running.swap(true, Ordering::AcqRel) {
            self.start_watcher();
        }

        let already_listening = self
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .listener
            .is_some();
        if already_listening {
            return Box::pin(std::future::ready(()));
        }

        let hub = self.hub.clone();
        let gen_ref = Arc::clone(&self.generation);
        let inner = Arc::clone(&self.inner);

        spawn_mta_future(move || {
            let result =
                (|| -> Option<(NotificationAccess, Option<(UserNotificationListener, i64)>)> {
                    let listener = UserNotificationListener::Current().ok()?;
                    let status = if ask {
                        listener.RequestAccessAsync().ok()?.get().ok()?
                    } else {
                        listener.GetAccessStatus().ok()?
                    };
                    if gen_ref.load(Ordering::Acquire) != generation {
                        return None;
                    }
                    if status == UserNotificationListenerAccessStatus::Allowed {
                        let hub_cb = hub.clone();
                        let inner_cb = Arc::clone(&inner);
                        let token = listener
                            .NotificationChanged(&TypedEventHandler::new(move |_, _| {
                                inner_cb
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .toast_print = None;
                                hub_cb.emit(&());
                                Ok(())
                            }))
                            .unwrap_or(0);
                        Some((NotificationAccess::Allowed, Some((listener, token))))
                    } else {
                        Some((NotificationAccess::Denied, None))
                    }
                })();

            if gen_ref.load(Ordering::Acquire) != generation {
                if let Some((_, Some((listener, token)))) = result
                    && token != 0
                {
                    let _ = listener.RemoveNotificationChanged(token);
                }
                return;
            }

            {
                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                match result {
                    Some((acc, listener_opt)) => {
                        guard.access = acc;
                        if let Some((listener, token)) = listener_opt {
                            guard.listener = Some(listener);
                            guard.listener_token = token;
                        }
                    }
                    None => {
                        guard.access = NotificationAccess::Unavailable;
                    }
                }
            }
            hub.emit(&());
        })
    }

    fn stop(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.running.store(false, Ordering::Release);

        let (watcher, stop_ev, listener, token) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref ev) = guard.stop_event {
                unsafe {
                    SetEvent(ev.0);
                }
            }
            let watcher = guard.watcher_thread.take();
            let stop_ev = guard.stop_event.take();
            let listener = guard.listener.take();
            let token = guard.listener_token;
            guard.listener_token = 0;
            guard.clear_logos();
            guard.access = NotificationAccess::Off;
            guard.stamp = None;
            guard.toast_print = None;
            (watcher, stop_ev, listener, token)
        };

        if let Some(handle) = watcher {
            let _ = handle.join();
        }
        drop(stop_ev);

        if let Some(l) = listener
            && token != 0
        {
            let _com = ComGuard::enter_mta();
            let _ = l.RemoveNotificationChanged(token);
        }
    }

    fn read_async(&self) -> BoxFuture<'_, NotificationSnapshot> {
        let inner = Arc::clone(&self.inner);
        let running = Arc::clone(&self.running);

        spawn_mta_future(move || {
            let pre_stamp = NotificationBadges::stamp(None);
            {
                inner.lock().unwrap_or_else(|e| e.into_inner()).stamp = pre_stamp;
            }

            let (mut snapshot, new_toast_print) = match win_sqlite::read_snapshot(None) {
                Ok((snap, fp)) => (snap, Some(fp)),
                Err(_) => (NotificationSnapshot::default(), None),
            };

            let (listener, prev_toast_print) = {
                let guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                (guard.listener.clone(), guard.toast_print.clone())
            };

            if let Some(listener) = listener
                && should_query_toasts(new_toast_print.as_deref(), prev_toast_print.as_deref())
                && let Ok(status) = listener.GetAccessStatus()
            {
                if status == UserNotificationListenerAccessStatus::Allowed {
                    let mut toasts = Vec::new();
                    let toast_generic = KnownNotificationBindings::ToastGeneric().ok();
                    if let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast)
                        && let Ok(view) = op.get()
                        && let Ok(count) = view.Size()
                    {
                        for idx in 0..count {
                            let Ok(notif) = view.GetAt(idx) else {
                                continue;
                            };
                            let Some((toast, app_info)) =
                                Self::convert_notification(&notif, toast_generic.as_ref())
                            else {
                                continue;
                            };
                            if let Some(ref app_id) = toast.app_id {
                                let lower = app_id.to_ascii_lowercase();
                                let should_try = inner
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .try_reserve_logo_load(&lower);
                                if should_try
                                    && let Some(info) = app_info
                                    && let Ok(display) = info.DisplayInfo()
                                    && let Ok(logo_ref) = display.GetLogo(Size {
                                        Width: 64.0,
                                        Height: 64.0,
                                    })
                                    && let Some(bytes) =
                                        read_stream_reference_bounded_with_seek_timeout(
                                            &logo_ref,
                                            MAX_LOGO_BYTES,
                                            false,
                                            LOGO_READ_TIMEOUT,
                                        )
                                {
                                    inner.lock().unwrap_or_else(|e| e.into_inner()).store_logo(
                                        running.load(Ordering::Acquire),
                                        lower,
                                        bytes,
                                    );
                                }
                            }
                            toasts.push(toast);
                        }
                    }

                    let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                    guard.access = NotificationAccess::Allowed;
                    guard.toast_print = new_toast_print;
                    snapshot.toasts = Some(toasts);
                } else {
                    let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                    guard.access = NotificationAccess::Denied;
                    guard.toast_print = None;
                    snapshot.toasts = Some(Vec::new());
                }
            }

            snapshot
        })
    }

    fn logo_of(&self, app_id: &str) -> Option<Vec<u8>> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .logos
            .get(&app_id.to_ascii_lowercase())
            .cloned()
    }

    fn access_hint(&self) -> Option<String> {
        logic_access_hint(self.access()).map(str::to_string)
    }

    fn open_access_settings(&self) {
        let op = to_wide("open");
        let uri = to_wide("ms-settings:privacy-notifications");
        unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                op.as_ptr(),
                uri.as_ptr(),
                ptr::null(),
                ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_cache_keeps_128_logos_and_remembers_256_apps() {
        let mut inner = NotificationsInner::default();
        for i in 0..300 {
            let id = format!("app{i}");
            assert!(inner.try_reserve_logo_load(&id));
            inner.store_logo(true, id, vec![0u8; 10]);
        }
        assert_eq!(inner.logos.len(), MAX_LOGOS);
        assert_eq!(inner.logo_order.len(), MAX_LOGOS);
        assert_eq!(inner.logo_bytes, MAX_LOGOS * 10);
        assert_eq!(inner.logo_tried.len(), MAX_LOGO_TRIED);
        assert!(!inner.logos.contains_key("app0") && inner.logos.contains_key("app299"));
        assert!(!inner.try_reserve_logo_load("app299"));
        assert!(inner.try_reserve_logo_load("app0"), "a forgotten app is asked again");

        // A known app's logo is replaced in place; nothing is kept once stopped.
        inner.store_logo(true, "app299".into(), vec![0u8; 4]);
        assert_eq!(inner.logos.len(), MAX_LOGOS);
        assert_eq!(inner.logo_bytes, MAX_LOGOS * 10 - 6);
        inner.store_logo(false, "late".into(), vec![0u8; 4]);
        assert!(!inner.logos.contains_key("late"));

        inner.clear_logos();
        assert!(inner.logos.is_empty() && inner.logo_tried.is_empty() && inner.logo_bytes == 0);
    }
}
