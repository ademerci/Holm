//! Network (C.15, WIN-030): connectivity flags, the adapters that are up and the IP interface watch.

use std::net::{Ipv4Addr, Ipv6Addr};

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Networking::NetworkListManager::{INetworkListManager, NetworkListManager};
use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::pure::net::RawAdapter;

/// `NLM_CONNECTIVITY` of the network list manager; `None` if Windows cannot say. COM must be up on this thread.
pub fn connectivity() -> Option<u32> {
    let m: INetworkListManager =
        unsafe { CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL) }.ok()?;
    unsafe { m.GetConnectivity() }.ok().map(|c| c.0 as u32)
}

/// Every adapter as `GetAdaptersAddresses` gives it, addresses with their prefix length.
pub fn raw_adapters() -> Vec<RawAdapter> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024u32;
    let mut buf: Vec<u64>;
    loop {
        buf = vec![0u64; size as usize / 8 + 1];
        let p = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        match unsafe { GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(p), &mut size) } {
            0 => break,
            111 if size < 1 << 22 => continue, // ERROR_BUFFER_OVERFLOW: `size` now holds what is needed
            _ => return Vec::new(),
        }
    }
    let mut out = Vec::new();
    let mut a = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while let Some(ad) = unsafe { a.as_ref() } {
        let mut addresses = Vec::new();
        let mut u = ad.FirstUnicastAddress;
        while let Some(ua) = unsafe { u.as_ref() } {
            if let Some(ip) = unsafe { address(ua.Address.lpSockaddr) } {
                addresses.push(format!("{ip}/{}", ua.OnLinkPrefixLength));
            }
            u = ua.Next;
        }
        out.push(RawAdapter {
            luid: unsafe { ad.Luid.Value },
            if_type: ad.IfType,
            up: ad.OperStatus.0 == 1,
            name: unsafe { ad.FriendlyName.to_string() }.unwrap_or_default(),
            description: unsafe { ad.Description.to_string() }.unwrap_or_default(),
            addresses,
        });
        a = ad.Next;
    }
    out
}

unsafe fn address(sa: *const windows::Win32::Networking::WinSock::SOCKADDR) -> Option<String> {
    let s = unsafe { sa.as_ref() }?;
    if s.sa_family == AF_INET {
        let v = unsafe { &*(sa as *const SOCKADDR_IN) };
        Some(Ipv4Addr::from(u32::from_be(unsafe { v.sin_addr.S_un.S_addr })).to_string())
    } else if s.sa_family == AF_INET6 {
        let v = unsafe { &*(sa as *const SOCKADDR_IN6) };
        Some(Ipv6Addr::from(unsafe { v.sin6_addr.u.Byte }).to_string())
    } else {
        None
    }
}

/// (adapter, metric) of every IPv4 and IPv6 route of prefix length 0.
pub fn default_routes() -> Vec<(u64, u32)> {
    let mut t: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIpForwardTable2(AF_UNSPEC, &mut t) }.is_err() || t.is_null() {
        return Vec::new();
    }
    // SAFETY: the table holds `NumEntries` rows until `FreeMibTable`.
    let rows = unsafe { std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize) };
    // shortcut: the route metric alone, without the interface metric Windows adds; upgrade if two adapters tie wrongly.
    let out = rows
        .iter()
        .filter(|r| r.DestinationPrefix.PrefixLength == 0)
        .map(|r| (unsafe { r.InterfaceLuid.Value }, r.Metric))
        .collect();
    unsafe { FreeMibTable(t as *const _) };
    out
}

pub fn adapters() -> Vec<holm_platform::Adapter> {
    crate::pure::net::adapters(&raw_adapters(), &default_routes())
}

/// Window and message the watch posts to; a restarted system events thread sets them again.
static TARGET: std::sync::Mutex<(isize, u32)> = std::sync::Mutex::new((0, 0));

/// Registers the IP interface watch (once per run; a restarted thread only moves `TARGET`); each notice posts `msg` to `h`.
pub fn watch(h: HWND, msg: u32) -> bool {
    unsafe extern "system" fn notice(
        _: *const core::ffi::c_void,
        _: *const MIB_IPINTERFACE_ROW,
        _: MIB_NOTIFICATION_TYPE,
    ) {
        let (h, msg) = *TARGET.lock().unwrap();
        let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), msg, WPARAM(0), LPARAM(0)) };
    }
    let first = std::mem::replace(&mut *TARGET.lock().unwrap(), (h.0 as isize, msg)).0 == 0;
    if !first {
        return true;
    }
    let mut handle = HANDLE::default();
    unsafe { NotifyIpInterfaceChange(AF_UNSPEC, Some(notice), None, 0, &mut handle) }.is_ok()
}
