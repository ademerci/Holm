#![cfg(target_os = "windows")]
#![allow(non_snake_case, non_camel_case_types, clippy::upper_case_acronyms)]

//! Windows Network List Manager (`INetworkListManager` / `INetworkListManagerEvents`) and WinRT
//! `NetworkInformation` active link metadata (`WindowsConnectivityPlatform.cs`).

use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use std::ptr;
use std::sync::{Arc, Mutex};

use holm_platform::{ConnectivityPlatform, EventHub, NetworkLinkInfo, Subscription};
use windows_core::imp::{
    IAgileObject, IMarshal, RefCount, define_interface, interface_hierarchy, marshaler,
};
use windows_core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};
use windows_sys::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};

use crate::logic::connectivity::ConnectivityTracker;
use crate::win32::async_bridge::ComGuard;
use crate::win32::native::guid_from_core;
use crate::win32::winrt_abi::NetworkInformation;

const CLSID_NETWORK_LIST_MANAGER: GUID = GUID::from_u128(0xdcb00c01_570f_4a9b_8d69_199fdba5723b);

#[repr(C)]
pub struct IDispatch_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetTypeInfoCount: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub GetTypeInfo: unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> HRESULT,
    pub GetIDsOfNames: unsafe extern "system" fn(
        *mut c_void,
        *const GUID,
        *const *const u16,
        u32,
        u32,
        *mut i32,
    ) -> HRESULT,
    pub Invoke: usize,
}

define_interface!(
    INetworkListManager,
    INetworkListManager_Vtbl,
    0xdcb00000_570f_4a9b_8d69_199fdba5723b
);
interface_hierarchy!(INetworkListManager, IUnknown);
unsafe impl Send for INetworkListManager {}
unsafe impl Sync for INetworkListManager {}

#[repr(C)]
pub struct INetworkListManager_Vtbl {
    pub base__: IDispatch_Vtbl,
    pub GetNetworks: unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> HRESULT,
    pub GetNetwork: unsafe extern "system" fn(*mut c_void, GUID, *mut *mut c_void) -> HRESULT,
    pub GetNetworkConnections: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetNetworkConnection:
        unsafe extern "system" fn(*mut c_void, GUID, *mut *mut c_void) -> HRESULT,
    pub IsConnectedToInternet: unsafe extern "system" fn(*mut c_void, *mut i16) -> HRESULT,
    pub IsConnected: unsafe extern "system" fn(*mut c_void, *mut i16) -> HRESULT,
    pub GetConnectivity: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub SetSimulatedProfileInfo: unsafe extern "system" fn(*mut c_void, *const c_void) -> HRESULT,
    pub ClearSimulatedProfileInfo: unsafe extern "system" fn(*mut c_void) -> HRESULT,
}

const _: () = {
    assert!(offset_of!(INetworkListManager_Vtbl, GetConnectivity) == 13 * size_of::<usize>());
};

impl INetworkListManager {
    fn get_connectivity(&self) -> Result<i32, HRESULT> {
        let mut connectivity: i32 = 0;
        let hr = unsafe {
            (Interface::vtable(self).GetConnectivity)(Interface::as_raw(self), &mut connectivity)
        };
        if hr.is_ok() {
            Ok(connectivity)
        } else {
            Err(hr)
        }
    }
}

define_interface!(
    IConnectionPointContainer,
    IConnectionPointContainer_Vtbl,
    0xb196b284_bab4_101a_b69c_00aa00341d07
);
interface_hierarchy!(IConnectionPointContainer, IUnknown);
#[repr(C)]
pub struct IConnectionPointContainer_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub EnumConnectionPoints: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub FindConnectionPoint:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
}

impl IConnectionPointContainer {
    fn find_connection_point(&self, iid: &GUID) -> Result<IConnectionPoint, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr = unsafe {
            (Interface::vtable(self).FindConnectionPoint)(Interface::as_raw(self), iid, &mut raw)
        };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { IConnectionPoint::from_raw(raw) })
        } else {
            Err(hr)
        }
    }
}

define_interface!(
    IConnectionPoint,
    IConnectionPoint_Vtbl,
    0xb196b286_bab4_101a_b69c_00aa00341d07
);
interface_hierarchy!(IConnectionPoint, IUnknown);
unsafe impl Send for IConnectionPoint {}
unsafe impl Sync for IConnectionPoint {}

#[repr(C)]
pub struct IConnectionPoint_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetConnectionInterface: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    pub GetConnectionPointContainer:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Advise: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut u32) -> HRESULT,
    pub Unadvise: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    pub EnumConnections: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

impl IConnectionPoint {
    fn advise(&self, sink: &INetworkListManagerEvents) -> Result<u32, HRESULT> {
        let mut cookie: u32 = 0;
        let hr = unsafe {
            (Interface::vtable(self).Advise)(
                Interface::as_raw(self),
                Interface::as_raw(sink),
                &mut cookie,
            )
        };
        if hr.is_ok() { Ok(cookie) } else { Err(hr) }
    }

    fn unadvise(&self, cookie: u32) -> HRESULT {
        unsafe { (Interface::vtable(self).Unadvise)(Interface::as_raw(self), cookie) }
    }
}

define_interface!(
    INetworkListManagerEvents,
    INetworkListManagerEvents_Vtbl,
    0xdcb00001_570f_4a9b_8d69_199fdba5723b
);
interface_hierarchy!(INetworkListManagerEvents, IUnknown);

#[repr(C)]
pub struct INetworkListManagerEvents_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub ConnectivityChanged: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
}

#[repr(C)]
struct NetworkListEventsSink {
    vtable: *const INetworkListManagerEvents_Vtbl,
    count: RefCount,
    on_changed: Arc<dyn Fn(i32) + Send + Sync>,
}

impl NetworkListEventsSink {
    const VTABLE: INetworkListManagerEvents_Vtbl = INetworkListManagerEvents_Vtbl {
        base__: IUnknown_Vtbl {
            QueryInterface: Self::query_interface,
            AddRef: Self::add_ref,
            Release: Self::release,
        },
        ConnectivityChanged: Self::connectivity_changed,
    };

    fn create(on_changed: Arc<dyn Fn(i32) + Send + Sync>) -> INetworkListManagerEvents {
        let boxed = Box::new(Self {
            vtable: &Self::VTABLE,
            count: RefCount::new(1),
            on_changed,
        });
        unsafe { INetworkListManagerEvents::from_raw(Box::into_raw(boxed).cast()) }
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
            let iid_ref = &*iid;
            if *iid_ref == INetworkListManagerEvents::IID
                || *iid_ref == IUnknown::IID
                || *iid_ref == IAgileObject::IID
            {
                me.count.add_ref();
                *interface = this;
                HRESULT(0)
            } else if *iid_ref == IMarshal::IID {
                me.count.add_ref();
                marshaler(IUnknown::from_raw(this.cast()), interface)
            } else {
                *interface = ptr::null_mut();
                HRESULT(-2147467262)
            }
        }
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        unsafe { (*(this as *const Self)).count.add_ref() }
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

    unsafe extern "system" fn connectivity_changed(
        this: *mut c_void,
        new_connectivity: i32,
    ) -> HRESULT {
        let me = unsafe { &*(this as *const Self) };
        (me.on_changed)(new_connectivity);
        HRESULT(0)
    }
}

#[derive(Default)]
struct ConnectivityInner {
    manager: Option<INetworkListManager>,
    point: Option<IConnectionPoint>,
    cookie: u32,
}

pub struct WindowsConnectivityPlatform {
    hub: EventHub<bool>,
    tracker: Arc<Mutex<ConnectivityTracker>>,
    inner: Mutex<ConnectivityInner>,
}

impl Default for WindowsConnectivityPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsConnectivityPlatform {
    pub fn new() -> Self {
        Self {
            hub: EventHub::new(),
            tracker: Arc::new(Mutex::new(ConnectivityTracker::new())),
            inner: Mutex::new(ConnectivityInner::default()),
        }
    }

    fn format_guid_braced_upper(g: GUID) -> String {
        format!(
            "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
            g.data1,
            g.data2,
            g.data3,
            g.data4[0],
            g.data4[1],
            g.data4[2],
            g.data4[3],
            g.data4[4],
            g.data4[5],
            g.data4[6],
            g.data4[7],
        )
    }
}

impl Drop for WindowsConnectivityPlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

impl ConnectivityPlatform for WindowsConnectivityPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        self.hub.subscribe(Arc::new(move |&online| cb(online)))
    }

    fn online(&self) -> Option<bool> {
        self.tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .online()
    }

    fn start(&self) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.manager.is_some() {
            return;
        }
        let _com = ComGuard::enter_mta();

        let clsid = guid_from_core(CLSID_NETWORK_LIST_MANAGER);
        let iid = guid_from_core(INetworkListManager::IID);
        let mut mgr_raw = ptr::null_mut();
        let hr =
            unsafe { CoCreateInstance(&clsid, ptr::null_mut(), CLSCTX_ALL, &iid, &mut mgr_raw) };
        if hr != 0 || mgr_raw.is_null() {
            return;
        }
        let manager = unsafe { INetworkListManager::from_raw(mgr_raw) };

        if let Ok(conn) = manager.get_connectivity() {
            self.tracker
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .init(conn);
        }

        if let Ok(container) = Interface::cast::<IConnectionPointContainer>(&manager)
            && let Ok(point) = container.find_connection_point(&INetworkListManagerEvents::IID)
        {
            let tracker = Arc::clone(&self.tracker);
            let hub = self.hub.clone();
            let sink = NetworkListEventsSink::create(Arc::new(move |conn| {
                let flipped = tracker
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .update(conn);
                if let Some(online) = flipped {
                    hub.emit(&online);
                }
            }));
            if let Ok(cookie) = point.advise(&sink) {
                guard.point = Some(point);
                guard.cookie = cookie;
            }
        }

        guard.manager = Some(manager);
    }

    fn stop(&self) {
        let _com = ComGuard::enter_mta();
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(point) = guard.point.take() {
            let _ = point.unadvise(guard.cookie);
            guard.cookie = 0;
        }
        guard.manager = None;
        self.tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reset();
    }

    fn current_link(&self) -> Option<NetworkLinkInfo> {
        let _com = ComGuard::enter_mta();
        let profile = NetworkInformation::GetInternetConnectionProfile().ok()?;
        let adapter = profile.NetworkAdapter().ok();
        let link_bits_per_second = adapter
            .as_ref()
            .and_then(|a| a.InboundMaxBitsPerSecond().ok())
            .unwrap_or(0);
        let adapter_id = adapter
            .as_ref()
            .and_then(|a| a.NetworkAdapterId().ok())
            .map(Self::format_guid_braced_upper);

        let is_wifi = profile.IsWlanConnectionProfile().unwrap_or(false);
        if !is_wifi {
            return Some(NetworkLinkInfo {
                is_wifi: false,
                ssid: None,
                signal_bars: None,
                link_bits_per_second,
                adapter_id,
            });
        }

        let ssid = profile
            .WlanConnectionProfileDetails()
            .ok()
            .and_then(|d| d.GetConnectedSsid().ok())
            .map(|s| s.to_string_lossy());
        let signal_bars = profile
            .GetSignalBars()
            .ok()
            .and_then(|r| r.Value().ok())
            .map(i32::from);

        Some(NetworkLinkInfo {
            is_wifi: true,
            ssid,
            signal_bars,
            link_bits_per_second,
            adapter_id,
        })
    }
}
