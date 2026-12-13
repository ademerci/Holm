//! Media Foundation camera sensor activity monitor (`CameraActivity.cs`).
//! Loads `mfplat.dll` and `mfsensorgroup.dll` dynamically from System32 (`dll_security`).

#![allow(non_snake_case, non_camel_case_types, clippy::upper_case_acronyms)]

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::ptr;
use std::sync::{Arc, Mutex};

use jiff::Timestamp;
use libloading::os::windows::Library;
use windows_core::imp::{
    IAgileObject, IMarshal, RefCount, define_interface, interface_hierarchy, marshaler,
};
use windows_core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};

use crate::logic::sensors::{Sensor, SensorUse, file_stem, name_of_process};
use crate::win32::async_bridge::ComGuard;
use crate::win32::dll_security::load_system32_dll;
use crate::win32::native::{from_wide_nul, process_path};

const MF_VERSION: u32 = 0x0002_0070;

type FnMFStartup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type FnMFShutdown = unsafe extern "system" fn() -> HRESULT;
type FnMFCreateSensorActivityMonitor =
    unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;

// ============================================================================
// COM Interface Definitions (`mfsensorgroup.h`)
// ============================================================================

define_interface!(
    IMFSensorActivityMonitor,
    IMFSensorActivityMonitor_Vtbl,
    0xd0cef145_b3f4_4340_a2e5_7a5080ca05cb
);
interface_hierarchy!(IMFSensorActivityMonitor, IUnknown);
#[repr(C)]
pub struct IMFSensorActivityMonitor_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub Start: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub Stop: unsafe extern "system" fn(*mut c_void) -> HRESULT,
}

impl IMFSensorActivityMonitor {
    fn start(&self) -> HRESULT {
        unsafe { (Interface::vtable(self).Start)(Interface::as_raw(self)) }
    }

    fn stop(&self) -> HRESULT {
        unsafe { (Interface::vtable(self).Stop)(Interface::as_raw(self)) }
    }
}

define_interface!(
    IMFSensorActivitiesReportCallback,
    IMFSensorActivitiesReportCallback_Vtbl,
    0xde5072ee_dbe3_46dc_8a87_b6f631194751
);
interface_hierarchy!(IMFSensorActivitiesReportCallback, IUnknown);
#[repr(C)]
pub struct IMFSensorActivitiesReportCallback_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub OnActivitiesReport: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

define_interface!(
    IMFSensorActivitiesReport,
    IMFSensorActivitiesReport_Vtbl,
    0x683f7a5e_4a19_43cd_b1a9_dbf4ab3f7777
);
interface_hierarchy!(IMFSensorActivitiesReport, IUnknown);
#[repr(C)]
pub struct IMFSensorActivitiesReport_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetCount: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub GetActivityReport: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
    pub GetActivityReportByDeviceName:
        unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> HRESULT,
}

impl IMFSensorActivitiesReport {
    fn get_count(&self) -> Result<u32, HRESULT> {
        let mut count = 0u32;
        let hr = unsafe { (Interface::vtable(self).GetCount)(Interface::as_raw(self), &mut count) };
        if hr.is_ok() { Ok(count) } else { Err(hr) }
    }

    fn get_activity_report(&self, index: u32) -> Result<IMFSensorActivityReport, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr = unsafe {
            (Interface::vtable(self).GetActivityReport)(Interface::as_raw(self), index, &mut raw)
        };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { IMFSensorActivityReport::from_raw(raw) })
        } else {
            Err(hr)
        }
    }
}

define_interface!(
    IMFSensorActivityReport,
    IMFSensorActivityReport_Vtbl,
    0x3e8c4be1_a8c2_4528_90de_2851bde5fead
);
interface_hierarchy!(IMFSensorActivityReport, IUnknown);
#[repr(C)]
pub struct IMFSensorActivityReport_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetFriendlyName: unsafe extern "system" fn(*mut c_void, *mut u16, u32, *mut u32) -> HRESULT,
    pub GetSymbolicLink: unsafe extern "system" fn(*mut c_void, *mut u16, u32, *mut u32) -> HRESULT,
    pub GetProcessCount: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub GetProcessActivity:
        unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
}

impl IMFSensorActivityReport {
    fn get_symbolic_link(&self) -> Option<String> {
        let mut buf = [0u16; 2048];
        let mut written = 0u32;
        let hr = unsafe {
            (Interface::vtable(self).GetSymbolicLink)(
                Interface::as_raw(self),
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut written,
            )
        };
        if hr.is_ok() {
            Some(from_wide_nul(&buf))
        } else {
            None
        }
    }

    fn get_process_count(&self) -> Result<u32, HRESULT> {
        let mut count = 0u32;
        let hr = unsafe {
            (Interface::vtable(self).GetProcessCount)(Interface::as_raw(self), &mut count)
        };
        if hr.is_ok() { Ok(count) } else { Err(hr) }
    }

    fn get_process_activity(&self, index: u32) -> Result<IMFSensorProcessActivity, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr = unsafe {
            (Interface::vtable(self).GetProcessActivity)(Interface::as_raw(self), index, &mut raw)
        };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { IMFSensorProcessActivity::from_raw(raw) })
        } else {
            Err(hr)
        }
    }
}

define_interface!(
    IMFSensorProcessActivity,
    IMFSensorProcessActivity_Vtbl,
    0x39dc7f4a_b141_4719_813c_a7f46162a2b8
);
interface_hierarchy!(IMFSensorProcessActivity, IUnknown);
#[repr(C)]
pub struct IMFSensorProcessActivity_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetProcessId: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub GetStreamingState: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub GetStreamingMode: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub GetReportTime: unsafe extern "system" fn(*mut c_void, *mut i64) -> HRESULT,
}

impl IMFSensorProcessActivity {
    fn get_process_id(&self) -> Result<u32, HRESULT> {
        let mut pid = 0u32;
        let hr =
            unsafe { (Interface::vtable(self).GetProcessId)(Interface::as_raw(self), &mut pid) };
        if hr.is_ok() { Ok(pid) } else { Err(hr) }
    }

    fn get_streaming_state(&self) -> Result<bool, HRESULT> {
        let mut streaming = 0i32;
        let hr = unsafe {
            (Interface::vtable(self).GetStreamingState)(Interface::as_raw(self), &mut streaming)
        };
        if hr.is_ok() {
            Ok(streaming != 0)
        } else {
            Err(hr)
        }
    }
}

// ============================================================================
// Callback & State
// ============================================================================

struct CallbackState {
    disposed: bool,
    devices: HashMap<String, Vec<SensorUse>>,
}

struct SharedCallback {
    gate: Mutex<CallbackState>,
    on_changed: Arc<dyn Fn(Vec<SensorUse>) + Send + Sync>,
}

#[repr(C)]
struct ReportCallbackBox {
    vtable: *const IMFSensorActivitiesReportCallback_Vtbl,
    count: RefCount,
    shared: Arc<SharedCallback>,
}

impl ReportCallbackBox {
    const VTABLE: IMFSensorActivitiesReportCallback_Vtbl = IMFSensorActivitiesReportCallback_Vtbl {
        base__: IUnknown_Vtbl {
            QueryInterface: Self::query_interface,
            AddRef: Self::add_ref,
            Release: Self::release,
        },
        OnActivitiesReport: Self::on_activities_report,
    };

    fn create(shared: Arc<SharedCallback>) -> IMFSensorActivitiesReportCallback {
        let boxed = Box::new(Self {
            vtable: &Self::VTABLE,
            count: RefCount::new(1),
            shared,
        });
        unsafe { IMFSensorActivitiesReportCallback::from_raw(Box::into_raw(boxed).cast()) }
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        iid: *const GUID,
        interface: *mut *mut c_void,
    ) -> HRESULT {
        if iid.is_null() || interface.is_null() {
            return HRESULT(-2147467261);
        }
        unsafe {
            let me = &*(this as *const Self);
            if *iid == IMFSensorActivitiesReportCallback::IID
                || *iid == IUnknown::IID
                || *iid == IAgileObject::IID
            {
                me.count.add_ref();
                *interface = this;
                HRESULT(0)
            } else if *iid == IMarshal::IID {
                me.count.add_ref();
                marshaler(IUnknown::from_raw(this), interface)
            } else {
                *interface = ptr::null_mut();
                HRESULT(-2147467262)
            }
        }
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        unsafe { (*(this as *mut Self)).count.add_ref() }
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        unsafe {
            let me = this as *mut Self;
            let remaining = (*me).count.release();
            if remaining == 0 {
                drop(Box::from_raw(me));
            }
            remaining
        }
    }

    unsafe extern "system" fn on_activities_report(
        this: *mut c_void,
        reports_ptr: *mut c_void,
    ) -> HRESULT {
        let Some(reports) = (unsafe { IMFSensorActivitiesReport::from_raw_borrowed(&reports_ptr) })
        else {
            return HRESULT(0);
        };
        let shared = unsafe { Arc::clone(&(*(this as *const Self)).shared) };

        let current = {
            let mut guard = shared.gate.lock().unwrap_or_else(|e| e.into_inner());
            if guard.disposed {
                return HRESULT(0);
            }
            let Ok(count) = reports.get_count() else {
                return HRESULT(0);
            };
            let now = Timestamp::now();
            for i in 0..count {
                let Ok(report) = reports.get_activity_report(i) else {
                    continue;
                };
                let Some(link) = report.get_symbolic_link() else {
                    continue;
                };
                let Ok(proc_count) = report.get_process_count() else {
                    continue;
                };
                let mut active = Vec::new();
                for j in 0..proc_count {
                    let Ok(proc_act) = report.get_process_activity(j) else {
                        continue;
                    };
                    if proc_act.get_streaming_state().ok() != Some(true) {
                        continue;
                    }
                    let Ok(pid) = proc_act.get_process_id() else {
                        continue;
                    };
                    let path = process_path(pid);
                    let stem = file_stem(&path);
                    if !stem.is_empty() {
                        active.push(SensorUse::new(
                            Sensor::Camera,
                            name_of_process(stem),
                            stem,
                            now,
                        ));
                    } else {
                        active.push(SensorUse::new(
                            Sensor::Camera,
                            "Camera",
                            format!("camera-pid:{pid}"),
                            now,
                        ));
                    }
                }
                guard.devices.insert(link.to_ascii_lowercase(), active);
            }

            let mut seen = HashSet::new();
            let mut deduped = Vec::new();
            for uses in guard.devices.values() {
                for u in uses {
                    if seen.insert(u.key.to_ascii_lowercase()) {
                        deduped.push(u.clone());
                    }
                }
            }
            Some(deduped)
        };

        if let Some(list) = current {
            (shared.on_changed)(list);
        }
        HRESULT(0)
    }
}

// ============================================================================
// CameraActivity
// ============================================================================

struct MonitorInner {
    monitor: Option<IMFSensorActivityMonitor>,
    _callback: IMFSensorActivitiesReportCallback,
    mf_shutdown: FnMFShutdown,
    // Keep DLLs loaded until after monitor + MFShutdown complete.
    _mfsensorgroup: Library,
    _mfplat: Library,
}

unsafe impl Send for MonitorInner {}

pub struct CameraActivity {
    shared: Arc<SharedCallback>,
    inner: Mutex<Option<MonitorInner>>,
}

impl CameraActivity {
    pub fn new(on_changed: Arc<dyn Fn(Vec<SensorUse>) + Send + Sync>) -> Result<Self, HRESULT> {
        let _com = ComGuard::enter_mta();
        let mfplat =
            unsafe { load_system32_dll("mfplat.dll") }.map_err(|_| HRESULT(-2147467259))?;
        let mfsensorgroup =
            unsafe { load_system32_dll("mfsensorgroup.dll") }.map_err(|_| HRESULT(-2147467259))?;

        let mf_startup: FnMFStartup = unsafe {
            *mfplat
                .get::<FnMFStartup>(b"MFStartup\0")
                .map_err(|_| HRESULT(-2147467259))?
        };
        let mf_shutdown: FnMFShutdown = unsafe {
            *mfplat
                .get::<FnMFShutdown>(b"MFShutdown\0")
                .map_err(|_| HRESULT(-2147467259))?
        };
        let create_monitor: FnMFCreateSensorActivityMonitor = unsafe {
            *mfsensorgroup
                .get::<FnMFCreateSensorActivityMonitor>(b"MFCreateSensorActivityMonitor\0")
                .map_err(|_| HRESULT(-2147467259))?
        };

        let hr = unsafe { mf_startup(MF_VERSION, 0) };
        if !hr.is_ok() {
            return Err(hr);
        }

        let shared = Arc::new(SharedCallback {
            gate: Mutex::new(CallbackState {
                disposed: false,
                devices: HashMap::new(),
            }),
            on_changed,
        });
        let callback = ReportCallbackBox::create(Arc::clone(&shared));
        let mut raw_monitor = ptr::null_mut();
        let hr = unsafe { create_monitor(Interface::as_raw(&callback), &mut raw_monitor) };
        if !hr.is_ok() || raw_monitor.is_null() {
            unsafe {
                let _ = mf_shutdown();
            }
            return Err(if hr.is_ok() { HRESULT(-2147467259) } else { hr });
        }
        let monitor = unsafe { IMFSensorActivityMonitor::from_raw(raw_monitor) };

        Ok(Self {
            shared,
            inner: Mutex::new(Some(MonitorInner {
                monitor: Some(monitor),
                _callback: callback,
                mf_shutdown,
                _mfsensorgroup: mfsensorgroup,
                _mfplat: mfplat,
            })),
        })
    }

    pub fn start(&self) -> Result<(), HRESULT> {
        let _com = ComGuard::enter_mta();
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(inner) = guard.as_ref() else {
            return Err(HRESULT(-2147467259));
        };
        let Some(mon) = inner.monitor.as_ref() else {
            return Err(HRESULT(-2147467259));
        };
        let hr = mon.start();
        if hr.is_ok() { Ok(()) } else { Err(hr) }
    }

    pub fn stop(&self) {
        let _com = ComGuard::enter_mta();
        {
            let mut gate = self.shared.gate.lock().unwrap_or_else(|e| e.into_inner());
            if gate.disposed {
                return;
            }
            gate.disposed = true;
        }
        let taken = self.inner.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut inner) = taken {
            if let Some(mon) = inner.monitor.take() {
                let _ = mon.stop();
                drop(mon);
            }
            unsafe {
                let _ = (inner.mf_shutdown)();
            }
        }
    }
}

impl Drop for CameraActivity {
    fn drop(&mut self) {
        self.stop();
    }
}
