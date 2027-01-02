//! The live sources of C.17: the microphone sessions (`IAudioSessionManager2` of every active capture endpoint) and the
//! camera monitor (`MFCreateSensorActivityMonitor`). Both only set an event of the privacy thread; that thread reads.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Arc, Mutex};

use super::com;
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE};
use windows::Win32::Media::Audio::{
    AudioSessionDisconnectReason, AudioSessionState, AudioSessionStateActive, DEVICE_STATE_ACTIVE,
    IAudioSessionControl, IAudioSessionControl2, IAudioSessionEvents, IAudioSessionEvents_Vtbl,
    IAudioSessionManager2, IAudioSessionNotification, IAudioSessionNotification_Vtbl,
    IMMDeviceEnumerator, MMDeviceEnumerator, eCapture,
};
use windows::Win32::Media::MediaFoundation::{
    IMFSensorActivitiesReport, IMFSensorActivitiesReportCallback,
    IMFSensorActivitiesReportCallback_Vtbl, IMFSensorActivityMonitor, MF_VERSION,
    MFCreateSensorActivityMonitor, MFSTARTUP_LITE, MFShutdown, MFStartup,
};
use windows::Win32::Storage::Packaging::Appx::GetPackageFamilyName;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, SetEvent};
use windows::core::{BOOL, GUID, HRESULT, Interface, PCWSTR, PWSTR, Result};

fn signal(ev: isize) {
    let _ = unsafe { SetEvent(HANDLE(ev as *mut _)) };
}

/// Both session callbacks only set the privacy thread's event.
struct Notice(isize);

type CreatedVtbl = IAudioSessionNotification_Vtbl;
type EventsVtbl = IAudioSessionEvents_Vtbl;

unsafe extern "system" fn created(this: *mut c_void, _: *mut c_void) -> HRESULT {
    signal(unsafe { com::data::<CreatedVtbl, Notice>(this) }.0);
    HRESULT(0)
}
unsafe extern "system" fn state(this: *mut c_void, _: AudioSessionState) -> HRESULT {
    signal(unsafe { com::data::<EventsVtbl, Notice>(this) }.0);
    HRESULT(0)
}
unsafe extern "system" fn gone(this: *mut c_void, _: AudioSessionDisconnectReason) -> HRESULT {
    signal(unsafe { com::data::<EventsVtbl, Notice>(this) }.0);
    HRESULT(0)
}
unsafe extern "system" fn text(_: *mut c_void, _: PCWSTR, _: *const GUID) -> HRESULT {
    HRESULT(0)
}
unsafe extern "system" fn volume(_: *mut c_void, _: f32, _: BOOL, _: *const GUID) -> HRESULT {
    HRESULT(0)
}
unsafe extern "system" fn channels(
    _: *mut c_void,
    _: u32,
    _: *const f32,
    _: u32,
    _: *const GUID,
) -> HRESULT {
    HRESULT(0)
}
unsafe extern "system" fn grouping(_: *mut c_void, _: *const GUID, _: *const GUID) -> HRESULT {
    HRESULT(0)
}

static CREATED: CreatedVtbl = IAudioSessionNotification_Vtbl {
    base__: com::unknown::<CreatedVtbl, Notice>(),
    OnSessionCreated: created,
};

static EVENTS: EventsVtbl = IAudioSessionEvents_Vtbl {
    base__: com::unknown::<EventsVtbl, Notice>(),
    OnDisplayNameChanged: text,
    OnIconPathChanged: text,
    OnSimpleVolumeChanged: volume,
    OnChannelVolumeChanged: channels,
    OnGroupingParamChanged: grouping,
    OnStateChanged: state,
    OnSessionDisconnected: gone,
};

/// The microphone session source; `None` from `start` means it failed and the records are the list.
pub struct MicSessions {
    managers: Vec<IAudioSessionManager2>,
    controls: Vec<IAudioSessionControl>,
    notice: IAudioSessionNotification,
    events: IAudioSessionEvents,
}

impl MicSessions {
    /// Needs COM on the calling thread. `ev` is set at every session change.
    // shortcut: the endpoints are those active at the start of the topic; a microphone plugged in later is seen only
    // through the records. Add an `IMMNotificationClient` here if that matters.
    pub fn start(ev: isize) -> Option<Self> {
        unsafe {
            let en: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let list = en.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE).ok()?;
            let notice: IAudioSessionNotification = com::make(&CREATED, Notice(ev));
            let events: IAudioSessionEvents = com::make(&EVENTS, Notice(ev));
            let mut managers = Vec::new();
            for i in 0..list.GetCount().ok()? {
                let Ok(m) = list
                    .Item(i)
                    .and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None))
                else {
                    continue;
                };
                // The enumerator must be asked once before notices come.
                let _ = m.GetSessionEnumerator();
                if m.RegisterSessionNotification(&notice).is_ok() {
                    managers.push(m);
                }
            }
            (!managers.is_empty()).then_some(Self {
                managers,
                controls: Vec::new(),
                notice,
                events,
            })
        }
    }

    fn unwatch(&mut self) {
        for c in self.controls.drain(..) {
            let _ = unsafe { c.UnregisterAudioSessionNotification(&self.events) };
        }
    }

    /// The process ids of the active sessions, muted or not; every session is watched for state changes.
    pub fn active(&mut self) -> Vec<u32> {
        self.unwatch();
        let mut out = Vec::new();
        for m in &self.managers {
            let Ok(en) = (unsafe { m.GetSessionEnumerator() }) else {
                continue;
            };
            for i in 0..unsafe { en.GetCount() }.unwrap_or(0) {
                let Ok(c) = (unsafe { en.GetSession(i) }) else {
                    continue;
                };
                if unsafe { c.RegisterAudioSessionNotification(&self.events) }.is_ok() {
                    self.controls.push(c.clone());
                }
                let active = unsafe { c.GetState() }.is_ok_and(|s| s == AudioSessionStateActive);
                if let Ok(pid) = c
                    .cast::<IAudioSessionControl2>()
                    .and_then(|c2| unsafe { c2.GetProcessId() })
                    && active
                    && pid != 0
                {
                    out.push(pid);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

impl Drop for MicSessions {
    fn drop(&mut self) {
        self.unwatch();
        for m in &self.managers {
            let _ = unsafe { m.UnregisterSessionNotification(&self.notice) };
        }
    }
}

type Streaming = Arc<Mutex<HashMap<String, Vec<u32>>>>;

struct CameraNotice {
    ev: isize,
    by_camera: Streaming,
}

type ReportVtbl = IMFSensorActivitiesReportCallback_Vtbl;

/// Keeps, per camera, the processes that stream from it now.
fn take_report(n: &CameraNotice, report: &IMFSensorActivitiesReport) -> Result<()> {
    let mut map = n.by_camera.lock().unwrap();
    unsafe {
        for i in 0..report.GetCount()? {
            let r = report.GetActivityReport(i)?;
            let mut link = [0u16; 512];
            let mut len = 0u32;
            r.GetSymbolicLink(&mut link, &mut len)?;
            let key = String::from_utf16_lossy(&link[..(len as usize).min(link.len())]);
            let mut pids = Vec::new();
            for j in 0..r.GetProcessCount()? {
                let a = r.GetProcessActivity(j)?;
                if a.GetStreamingState()?.as_bool() {
                    pids.push(a.GetProcessId()?);
                }
            }
            map.insert(key, pids);
        }
    }
    Ok(())
}

unsafe extern "system" fn report(this: *mut c_void, r: *mut c_void) -> HRESULT {
    let n = unsafe { com::data::<ReportVtbl, CameraNotice>(this) };
    if let Some(r) = unsafe { IMFSensorActivitiesReport::from_raw_borrowed(&r) } {
        let _ = take_report(n, r);
    }
    signal(n.ev);
    HRESULT(0)
}

static REPORT: ReportVtbl = IMFSensorActivitiesReportCallback_Vtbl {
    base__: com::unknown::<ReportVtbl, CameraNotice>(),
    OnActivitiesReport: report,
};

/// The camera monitor; `None` from `start` means `Limited("registry only")`.
pub struct CameraMonitor {
    monitor: IMFSensorActivityMonitor,
    by_camera: Streaming,
}

impl CameraMonitor {
    pub fn start(ev: isize) -> Option<Self> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_LITE).ok()?;
            let by_camera = Streaming::default();
            let cb: IMFSensorActivitiesReportCallback = com::make(
                &REPORT,
                CameraNotice {
                    ev,
                    by_camera: by_camera.clone(),
                },
            );
            let started = MFCreateSensorActivityMonitor(&cb).and_then(|m| m.Start().map(|()| m));
            match started {
                Ok(monitor) => Some(Self { monitor, by_camera }),
                Err(_) => {
                    let _ = MFShutdown();
                    None
                }
            }
        }
    }

    /// The processes streaming from any camera now.
    pub fn pids(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self
            .by_camera
            .lock()
            .unwrap()
            .values()
            .flatten()
            .copied()
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

impl Drop for CameraMonitor {
    fn drop(&mut self) {
        unsafe {
            let _ = self.monitor.Stop();
            let _ = MFShutdown();
        }
    }
}

/// The package family name of a running process, if it is packaged.
pub fn family_of(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 256];
        let mut n = buf.len() as u32;
        let r = GetPackageFamilyName(h, &mut n, Some(PWSTR(buf.as_mut_ptr())));
        let _ = CloseHandle(h);
        (r == ERROR_SUCCESS && n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
    }
}
