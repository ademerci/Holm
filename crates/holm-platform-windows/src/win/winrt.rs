//! The WinRT calls of this group, each on a job: the position (C.21) and the notification listener (C.18).

use std::time::{Duration, Instant};

use holm_platform::{NotificationsFailure, PositionFailure, SystemToast};
use windows::Devices::Geolocation::Geolocator;
use windows::Foundation::{AsyncStatus, IAsyncOperation, IReference, PropertyValue, TimeSpan};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};
use windows::core::Interface;
use windows::core::RuntimeType;

use crate::pure::text::round_tenth;

const E_ACCESSDENIED: i32 = 0x8007_0005_u32 as i32;
/// .NET ticks at 1601-01-01 (Windows file times count from there).
const TICKS_1601: i64 = 504_911_232_000_000_000;

/// Job threads join the multithreaded apartment before a WinRT call (a second call does nothing).
fn mta() {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

enum Waited<T> {
    Done(T),
    Failed(windows::core::Error),
    Late,
}

/// Waits for an operation by its status, at most `limit`; a late one is cancelled.
fn wait<T: RuntimeType>(op: &IAsyncOperation<T>, limit: Duration) -> Waited<T> {
    mta();
    let t = Instant::now();
    loop {
        match op.Status() {
            Ok(AsyncStatus::Completed) => {
                return match op.GetResults() {
                    Ok(v) => Waited::Done(v),
                    Err(e) => Waited::Failed(e),
                };
            }
            Ok(AsyncStatus::Started) if t.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Ok(AsyncStatus::Started) => {
                let _ = op.Cancel();
                return Waited::Late;
            }
            // Error or cancelled: the results carry the error.
            Ok(_) => {
                return match op.GetResults() {
                    Ok(v) => Waited::Done(v),
                    Err(e) => Waited::Failed(e),
                };
            }
            Err(e) => return Waited::Failed(e),
        }
    }
}

/// `AskPosition`: accuracy 10 km, age 24 h, timeout 10 s, the whole call cut at 12 s; rounded to 0.1° before it
/// leaves. No permission is asked.
pub fn position() -> Result<(f64, f64), PositionFailure> {
    let fail = |e: windows::core::Error| {
        if e.code().0 == E_ACCESSDENIED {
            PositionFailure::Refused
        } else {
            PositionFailure::Unavailable
        }
    };
    mta();
    let t = Instant::now();
    let g = Geolocator::new().map_err(fail)?;
    g.SetDesiredAccuracyInMeters(
        &PropertyValue::CreateUInt32(10_000)
            .and_then(|v| v.cast::<IReference<u32>>())
            .map_err(fail)?,
    )
    .map_err(fail)?;
    let op = g
        .GetGeopositionAsyncWithAgeAndTimeout(
            TimeSpan {
                duration: 24 * 3600 * 10_000_000,
            },
            TimeSpan {
                duration: 10 * 10_000_000,
            },
        )
        .map_err(fail)?;
    let rest = Duration::from_secs(12).saturating_sub(t.elapsed());
    let pos = match wait(&op, rest) {
        Waited::Done(p) => p,
        Waited::Failed(e) => return Err(fail(e)),
        Waited::Late => return Err(PositionFailure::TimedOut),
    };
    let point = pos
        .Coordinate()
        .and_then(|c| c.Point())
        .and_then(|p| p.Position())
        .map_err(fail)?;
    Ok((round_tenth(point.Latitude), round_tenth(point.Longitude)))
}

fn listener() -> Result<UserNotificationListener, NotificationsFailure> {
    mta();
    UserNotificationListener::Current().map_err(|_| NotificationsFailure::NoListener)
}

/// `AskNotificationAccess`: true when access is allowed afterwards.
pub fn ask_access() -> bool {
    let Ok(l) = listener() else { return false };
    let Ok(op) = l.RequestAccessAsync() else {
        return false;
    };
    matches!(
        wait(&op, Duration::from_secs(120)),
        Waited::Done(UserNotificationListenerAccessStatus::Allowed)
    )
}

fn toast(n: &UserNotification) -> windows::core::Result<SystemToast> {
    let info = n.AppInfo().ok();
    let app_id = info
        .as_ref()
        .and_then(|i| i.AppUserModelId().ok())
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let app_name = info
        .as_ref()
        .and_then(|i| i.DisplayInfo().ok())
        .and_then(|d| d.DisplayName().ok())
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let binding = n
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
    let texts = binding.GetTextElements()?;
    let mut lines = Vec::new();
    for i in 0..texts.Size()? {
        lines.push(texts.GetAt(i)?.Text()?.to_string_lossy());
    }
    Ok(SystemToast {
        id: n.Id()?,
        app_id,
        app_name,
        lines,
        ticks: n.CreationTime()?.universal_time + TICKS_1601,
    })
}

/// `RefreshNotifications`: the access status is checked every time (WIN-037); a notification that cannot be read is
/// skipped.
pub fn notifications() -> Result<Vec<SystemToast>, NotificationsFailure> {
    let l = listener()?;
    match l.GetAccessStatus() {
        Ok(UserNotificationListenerAccessStatus::Allowed) => {}
        Ok(_) => return Err(NotificationsFailure::AccessRefused),
        Err(_) => return Err(NotificationsFailure::Failed),
    }
    let op = l
        .GetNotificationsAsync(NotificationKinds::Toast)
        .map_err(|_| NotificationsFailure::Failed)?;
    let list = match wait(&op, Duration::from_secs(30)) {
        Waited::Done(v) => v,
        _ => return Err(NotificationsFailure::Failed),
    };
    let n = list.Size().map_err(|_| NotificationsFailure::Failed)?;
    Ok((0..n)
        .filter_map(|i| list.GetAt(i).ok())
        .filter_map(|t| toast(&t).ok())
        .collect())
}
