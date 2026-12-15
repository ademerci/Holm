//! OS bridges (`PlatformIdentitySeal` and `PlatformSharingSystem`) for `holm-core::sharing`
//! and `holm-core::account` without adding extra dependencies to `Cargo.toml`.

use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::Path;
use std::sync::Arc;

use holm_core::sharing::{IdentitySeal, LanCandidate, LanInterfaceType, SharingError, SharingSystem};
use holm_platform::IdentityPlatform;

/// Linux interface flag bit values used by cross-OS helper `classify_linux_iface`.
pub const LINUX_IFF_LOOPBACK: u32 = 0x8;
pub const LINUX_IFF_POINTOPOINT: u32 = 0x10;

/// Adapts `holm_platform::IdentityPlatform` to `holm_core::sharing::IdentitySeal`
/// with a cached local device name.
pub struct PlatformIdentitySeal {
    inner: Arc<dyn IdentityPlatform>,
    cached_device_name: String,
}

impl PlatformIdentitySeal {
    pub fn new(inner: Arc<dyn IdentityPlatform>) -> Self {
        Self {
            inner,
            cached_device_name: Self::probe_device_name(),
        }
    }

    pub fn probe_device_name() -> String {
        #[cfg(unix)]
        {
            let mut buf = [0u8; 256];
            // SAFETY: `buf` is a valid writable byte buffer of length 256.
            let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast::<libc::c_char>(), buf.len()) };
            if rc == 0 {
                let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                let name = String::from_utf8_lossy(&buf[..end]).trim().to_string();
                if !name.is_empty() {
                    return name;
                }
            }
            if let Ok(host) = std::env::var("HOSTNAME") {
                let trimmed = host.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
            "Holm".to_string()
        }

        #[cfg(windows)]
        {
            if let Some(name) = win_impl::computer_name() {
                return name;
            }
            if let Ok(host) = std::env::var("COMPUTERNAME") {
                let trimmed = host.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
            "Holm".to_string()
        }

        #[cfg(not(any(unix, windows)))]
        {
            "Holm".to_string()
        }
    }
}

impl IdentitySeal for PlatformIdentitySeal {
    fn protect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError> {
        self.inner
            .protect(data, entropy)
            .map_err(|e| SharingError::Identity(e.to_string()))
    }

    fn unprotect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError> {
        self.inner
            .unprotect(data, entropy)
            .map_err(|e| SharingError::Identity(e.to_string()))
    }

    fn account_name(&self) -> String {
        let name = self.inner.account_name();
        if name.trim().is_empty() {
            self.cached_device_name.clone()
        } else {
            name
        }
    }

    fn device_name(&self) -> String {
        self.cached_device_name.clone()
    }
}

/// OS implementation of `holm_core::sharing::SharingSystem` (disk space, LAN interfaces,
/// and IPv4 subnet broadcast targets) for Linux and Windows.
#[derive(Debug, Default, Clone, Copy)]
pub struct PlatformSharingSystem;

impl PlatformSharingSystem {
    pub fn new() -> Self {
        Self
    }
}

impl SharingSystem for PlatformSharingSystem {
    fn available_free_bytes(&self, folder: &Path) -> Option<u64> {
        #[cfg(target_os = "linux")]
        {
            linux_impl::available_free_bytes(folder)
        }
        #[cfg(target_os = "windows")]
        {
            win_impl::available_free_bytes(folder)
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            let _ = folder;
            None
        }
    }

    fn lan_candidates(&self) -> Vec<LanCandidate> {
        #[cfg(target_os = "linux")]
        {
            linux_impl::lan_candidates()
        }
        #[cfg(target_os = "windows")]
        {
            win_impl::lan_candidates()
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            Vec::new()
        }
    }

    fn ipv4_broadcast_targets(&self, port: u16) -> Vec<SocketAddrV4> {
        #[cfg(target_os = "linux")]
        {
            linux_impl::ipv4_broadcast_targets(port)
        }
        #[cfg(target_os = "windows")]
        {
            win_impl::ipv4_broadcast_targets(port)
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            let _ = port;
            Vec::new()
        }
    }
}

/// Parses Linux `/proc/net/route` content and returns interface names with an active gateway/default route.
pub fn parse_default_route_ifaces(proc_net_route: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for (idx, line) in proc_net_route.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || (idx == 0 && trimmed.starts_with("Iface")) {
            continue;
        }
        let mut cols = trimmed.split_whitespace();
        let Some(iface) = cols.next() else {
            continue;
        };
        let Some(dest) = cols.next() else {
            continue;
        };
        let Some(gw) = cols.next() else {
            continue;
        };
        let Some(flags_hex) = cols.next() else {
            continue;
        };
        let flags = u32::from_str_radix(flags_hex, 16).unwrap_or(0);
        // RTF_UP = 0x1, RTF_GATEWAY = 0x2
        if (flags & 0x1) != 0 && (dest == "00000000" || gw != "00000000" || (flags & 0x2) != 0) {
            out.insert(iface.to_string());
        }
    }
    out
}

/// Classifies a Linux network interface from its name, interface flags, and `/sys/class/net/<name>/wireless`.
pub fn classify_linux_iface(
    name: &str,
    flags: u32,
    has_wireless_sysfs: bool,
) -> LanInterfaceType {
    if (flags & LINUX_IFF_LOOPBACK) != 0 {
        LanInterfaceType::Loopback
    } else if (flags & LINUX_IFF_POINTOPOINT) != 0 {
        LanInterfaceType::Ppp
    } else if has_wireless_sysfs {
        LanInterfaceType::Wireless80211
    } else if name.starts_with("tun")
        || name.starts_with("tap")
        || name.starts_with("wg")
        || name.starts_with("tailscale")
        || name.starts_with("zt")
    {
        LanInterfaceType::Tunnel
    } else {
        LanInterfaceType::Ethernet
    }
}

/// Computes directed IPv4 subnet broadcast address (`ip | !netmask`).
#[inline]
pub fn compute_ipv4_broadcast(ip: Ipv4Addr, netmask: Ipv4Addr) -> Ipv4Addr {
    Ipv4Addr::from(u32::from(ip) | !u32::from(netmask))
}

/// Computes directed IPv4 subnet broadcast address from a CIDR prefix length (`0..=32`).
#[inline]
pub fn compute_ipv4_broadcast_prefix(ip: Ipv4Addr, prefix_len: u8) -> Option<Ipv4Addr> {
    if prefix_len > 32 {
        return None;
    }
    let mask = if prefix_len == 0 {
        0
    } else {
        u32::MAX << (32 - u32::from(prefix_len))
    };
    Some(Ipv4Addr::from(u32::from(ip) | !mask))
}

fn existing_ancestor_or_dot(folder: &Path) -> Option<&Path> {
    folder
        .ancestors()
        .map(|p| {
            if p.as_os_str().is_empty() {
                Path::new(".")
            } else {
                p
            }
        })
        .find(|p| p.exists())
}

/// Maps Windows `IP_ADAPTER_ADDRESSES_LH.IfType` MIB constants to `LanInterfaceType`.
#[inline]
pub fn map_if_type(if_type: u32) -> LanInterfaceType {
    match if_type {
        6 => LanInterfaceType::Ethernet,
        71 => LanInterfaceType::Wireless80211,
        117 => LanInterfaceType::GigabitEthernet,
        62 => LanInterfaceType::FastEthernetT,
        69 => LanInterfaceType::FastEthernetFx,
        26 => LanInterfaceType::Ethernet3Megabit,
        23 => LanInterfaceType::Ppp,
        131 => LanInterfaceType::Tunnel,
        24 => LanInterfaceType::Loopback,
        other => LanInterfaceType::Other(other as i32),
    }
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use std::ffi::CStr;
    use std::fs;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddrV4};
    use std::path::Path;
    use std::ptr;

    use holm_core::sharing::{LanAddress, LanCandidate};
    use rustix::fs::statvfs;

    use super::{
        classify_linux_iface, compute_ipv4_broadcast, existing_ancestor_or_dot,
        parse_default_route_ifaces,
    };

    struct IfAddrsGuard(*mut libc::ifaddrs);

    impl Drop for IfAddrsGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was returned by a successful `libc::getifaddrs` call.
                unsafe { libc::freeifaddrs(self.0) };
            }
        }
    }

    pub fn available_free_bytes(folder: &Path) -> Option<u64> {
        let target = existing_ancestor_or_dot(folder)?;
        let vfs = statvfs(target).ok()?;
        let frsize = if vfs.f_frsize > 0 {
            vfs.f_frsize
        } else {
            vfs.f_bsize
        };
        Some(vfs.f_bavail.saturating_mul(frsize))
    }

    pub fn lan_candidates() -> Vec<LanCandidate> {
        let gw_ifaces = fs::read_to_string("/proc/net/route")
            .map(|txt| parse_default_route_ifaces(&txt))
            .unwrap_or_default();

        let mut head: *mut libc::ifaddrs = ptr::null_mut();
        // SAFETY: `head` is a valid out-pointer for `getifaddrs`.
        if unsafe { libc::getifaddrs(&mut head) } != 0 || head.is_null() {
            return Vec::new();
        }
        let _guard = IfAddrsGuard(head);

        let mut out = Vec::new();
        let mut cur = head;
        while !cur.is_null() {
            // SAFETY: `cur` points to a valid node in the `getifaddrs` linked list.
            let ifa = unsafe { &*cur };
            cur = ifa.ifa_next;

            if ifa.ifa_addr.is_null() || ifa.ifa_name.is_null() {
                continue;
            }
            // SAFETY: `ifa_addr` is non-null and initialized by `getifaddrs`.
            let family = i32::from(unsafe { (*ifa.ifa_addr).sa_family });
            let address = match family {
                libc::AF_INET => {
                    // SAFETY: `sa_family == AF_INET` guarantees `sockaddr_in` layout.
                    let sin = unsafe { &*(ifa.ifa_addr.cast::<libc::sockaddr_in>()) };
                    IpAddr::V4(Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)))
                }
                libc::AF_INET6 => {
                    // SAFETY: `sa_family == AF_INET6` guarantees `sockaddr_in6` layout.
                    let sin6 = unsafe { &*(ifa.ifa_addr.cast::<libc::sockaddr_in6>()) };
                    IpAddr::V6(Ipv6Addr::from(sin6.sin6_addr.s6_addr))
                }
                _ => continue,
            };

            // SAFETY: `ifa_name` is a non-null NUL-terminated C string from `getifaddrs`.
            let name = unsafe { CStr::from_ptr(ifa.ifa_name) }
                .to_string_lossy()
                .into_owned();
            let flags = ifa.ifa_flags;
            let up = (flags & libc::IFF_UP as u32) != 0 && (flags & libc::IFF_RUNNING as u32) != 0;
            let wireless = Path::new("/sys/class/net")
                .join(&name)
                .join("wireless")
                .exists();
            let kind = classify_linux_iface(&name, flags, wireless);
            let has_gateway = gw_ifaces.contains(&name);

            out.push(LanCandidate {
                name: name.clone(),
                description: name,
                kind,
                up,
                address,
                has_gateway,
            });
        }
        out
    }

    pub fn ipv4_broadcast_targets(port: u16) -> Vec<SocketAddrV4> {
        let mut head: *mut libc::ifaddrs = ptr::null_mut();
        // SAFETY: `head` is a valid out-pointer for `getifaddrs`.
        if unsafe { libc::getifaddrs(&mut head) } != 0 || head.is_null() {
            return vec![SocketAddrV4::new(Ipv4Addr::BROADCAST, port)];
        }
        let _guard = IfAddrsGuard(head);

        let mut targets = Vec::new();
        let mut cur = head;
        while !cur.is_null() {
            // SAFETY: `cur` points to a valid node in the `getifaddrs` linked list.
            let ifa = unsafe { &*cur };
            cur = ifa.ifa_next;

            let flags = ifa.ifa_flags;
            if (flags & libc::IFF_UP as u32) == 0 || (flags & libc::IFF_LOOPBACK as u32) != 0 {
                continue;
            }
            if !ifa.ifa_name.is_null() {
                // SAFETY: `ifa_name` is a non-null NUL-terminated C string from `getifaddrs`.
                let name = unsafe { CStr::from_ptr(ifa.ifa_name) }.to_string_lossy();
                if LanAddress::is_virtual_adapter(&name, &name) {
                    continue;
                }
            }
            if ifa.ifa_addr.is_null() {
                continue;
            }
            // SAFETY: `ifa_addr` is non-null.
            if i32::from(unsafe { (*ifa.ifa_addr).sa_family }) != libc::AF_INET {
                continue;
            }
            // SAFETY: `sa_family == AF_INET`.
            let sin = unsafe { &*(ifa.ifa_addr.cast::<libc::sockaddr_in>()) };
            let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
            if ip.is_unspecified() || ip.is_loopback() {
                continue;
            }

            let mut bcast: Option<Ipv4Addr> = None;
            if !ifa.ifa_netmask.is_null()
                && i32::from(unsafe { (*ifa.ifa_netmask).sa_family }) == libc::AF_INET
            {
                // SAFETY: `ifa_netmask` has `AF_INET` family.
                let mask_sin = unsafe { &*(ifa.ifa_netmask.cast::<libc::sockaddr_in>()) };
                let mask = Ipv4Addr::from(u32::from_be(mask_sin.sin_addr.s_addr));
                if u32::from(mask) != 0 {
                    bcast = Some(compute_ipv4_broadcast(ip, mask));
                }
            } else if (flags & libc::IFF_BROADCAST as u32) != 0
                && !ifa.ifa_ifu.is_null()
                && i32::from(unsafe { (*ifa.ifa_ifu).sa_family }) == libc::AF_INET
            {
                // SAFETY: `IFF_BROADCAST` is set and `ifa_ifu` has `AF_INET` family.
                let broad_sin = unsafe { &*(ifa.ifa_ifu.cast::<libc::sockaddr_in>()) };
                bcast = Some(Ipv4Addr::from(u32::from_be(broad_sin.sin_addr.s_addr)));
            }

            if let Some(addr) = bcast.filter(|a| !a.is_unspecified() && !a.is_loopback()) {
                let sa = SocketAddrV4::new(addr, port);
                if !targets.contains(&sa) {
                    targets.push(sa);
                }
            }
        }

        let limited = SocketAddrV4::new(Ipv4Addr::BROADCAST, port);
        if !targets.contains(&limited) {
            targets.push(limited);
        }
        targets
    }
}

/// What the Wi-Fi page shows about one adapter beyond its addresses.
#[cfg(target_os = "windows")]
pub struct AdapterDetails {
    pub mac: Vec<u8>,
    pub gateways: Vec<std::net::IpAddr>,
    pub dns: Vec<std::net::IpAddr>,
    pub dns_suffix: Option<String>,
    pub dhcp: Option<bool>,
}

#[cfg(target_os = "windows")]
pub use win_impl::adapter_details;

#[cfg(target_os = "windows")]
mod win_impl {
    use std::ffi::c_void;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddrV4};
    use std::path::Path;
    use std::ptr;

    use holm_core::sharing::{LanAddress, LanCandidate};
    use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };

    use super::{compute_ipv4_broadcast_prefix, existing_ancestor_or_dot, map_if_type};

    struct LibraryGuard(HMODULE);

    impl Drop for LibraryGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was opened via `LoadLibraryExW`.
                unsafe {
                    FreeLibrary(self.0);
                }
            }
        }
    }

    fn to_wide_nul(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn from_wide_ptr(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while unsafe { *ptr.add(len) } != 0 {
            len += 1;
        }
        let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
        String::from_utf16_lossy(slice)
    }

    pub fn computer_name() -> Option<String> {
        type GetComputerNameWFn = unsafe extern "system" fn(*mut u16, *mut u32) -> i32;
        let k32_name = to_wide_nul("kernel32.dll");
        // SAFETY: `k32_name` is NUL-terminated UTF-16.
        let k32 = unsafe { GetModuleHandleW(k32_name.as_ptr()) };
        if k32.is_null() {
            return None;
        }
        // SAFETY: `GetComputerNameW` takes `(*mut u16, *mut u32) -> BOOL`.
        let proc_addr = unsafe { GetProcAddress(k32, c"GetComputerNameW".as_ptr().cast()) }?;
        let get_name: GetComputerNameWFn = unsafe { std::mem::transmute(proc_addr) };
        let mut buf = [0u16; 256];
        let mut size = buf.len() as u32;
        let ok = unsafe { get_name(buf.as_mut_ptr(), &mut size) };
        if ok != 0 && size > 0 {
            let s = String::from_utf16_lossy(&buf[..size as usize])
                .trim()
                .to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    }

    pub fn available_free_bytes(folder: &Path) -> Option<u64> {
        type GetDiskFreeSpaceExWFn =
            unsafe extern "system" fn(*const u16, *mut u64, *mut u64, *mut u64) -> i32;
        let k32_name = to_wide_nul("kernel32.dll");
        // SAFETY: `k32_name` is NUL-terminated UTF-16.
        let k32 = unsafe { GetModuleHandleW(k32_name.as_ptr()) };
        if k32.is_null() {
            return None;
        }
        // SAFETY: `GetDiskFreeSpaceExW` signature matches `GetDiskFreeSpaceExWFn`.
        let proc_addr = unsafe { GetProcAddress(k32, c"GetDiskFreeSpaceExW".as_ptr().cast()) }?;
        let get_free: GetDiskFreeSpaceExWFn = unsafe { std::mem::transmute(proc_addr) };

        let target = existing_ancestor_or_dot(folder)?;
        let wide = to_wide_nul(&target.to_string_lossy());
        let mut avail = 0u64;
        // SAFETY: `wide` is NUL-terminated UTF-16 and `avail` is a valid out-pointer.
        let ok = unsafe { get_free(wide.as_ptr(), &mut avail, ptr::null_mut(), ptr::null_mut()) };
        (ok != 0).then_some(avail)
    }

    #[repr(C)]
    struct SockAddrHeader {
        sa_family: u16,
    }

    #[repr(C)]
    struct SockAddrIn {
        sin_family: u16,
        sin_port: u16,
        sin_addr: [u8; 4],
        sin_zero: [u8; 8],
    }

    #[repr(C)]
    struct SockAddrIn6 {
        sin6_family: u16,
        sin6_port: u16,
        sin6_flowinfo: u32,
        sin6_addr: [u8; 16],
        sin6_scope_id: u32,
    }

    #[repr(C)]
    struct SocketAddress {
        lp_sockaddr: *mut SockAddrHeader,
        i_sockaddr_length: i32,
    }

    #[repr(C)]
    struct IpAdapterUnicastAddressLh {
        length: u32,
        flags: u32,
        next: *mut IpAdapterUnicastAddressLh,
        address: SocketAddress,
        prefix_origin: i32,
        suffix_origin: i32,
        dad_state: i32,
        valid_lifetime: u32,
        preferred_lifetime: u32,
        lease_lifetime: u32,
        on_link_prefix_length: u8,
    }

    #[repr(C)]
    struct IpAdapterAddressesLh {
        length: u32,
        if_index: u32,
        next: *mut IpAdapterAddressesLh,
        adapter_name: *mut u8,
        first_unicast_address: *mut IpAdapterUnicastAddressLh,
        first_anycast_address: *mut c_void,
        first_multicast_address: *mut c_void,
        first_dns_server_address: *mut c_void,
        dns_suffix: *mut u16,
        description: *mut u16,
        friendly_name: *mut u16,
        physical_address: [u8; 8],
        physical_address_length: u32,
        flags: u32,
        mtu: u32,
        if_type: u32,
        oper_status: i32,
        ipv6_if_index: u32,
        zone_indices: [u32; 16],
        first_prefix: *mut c_void,
        transmit_link_speed: u64,
        receive_link_speed: u64,
        first_wins_server_address: *mut c_void,
        first_gateway_address: *mut c_void,
    }

    const AF_UNSPEC: u32 = 0;
    const AF_INET_WIN: u16 = 2;
    const AF_INET6_WIN: u16 = 23;
    const GAA_FLAG_SKIP_ANYCAST: u32 = 0x0002;
    const GAA_FLAG_SKIP_MULTICAST: u32 = 0x0004;
    const GAA_FLAG_SKIP_DNS_SERVER: u32 = 0x0008;
    const GAA_FLAG_INCLUDE_GATEWAYS: u32 = 0x0080;
    const ERROR_BUFFER_OVERFLOW: u32 = 111;
    const ERROR_SUCCESS: u32 = 0;
    const IF_OPER_STATUS_UP: i32 = 1;
    const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;

    fn with_adapters<R>(f: impl FnOnce(*const IpAdapterAddressesLh) -> R) -> Option<R> {
        with_adapters_flags(
            GAA_FLAG_SKIP_ANYCAST
                | GAA_FLAG_SKIP_MULTICAST
                | GAA_FLAG_SKIP_DNS_SERVER
                | GAA_FLAG_INCLUDE_GATEWAYS,
            f,
        )
    }

    fn with_adapters_flags<R>(
        flags: u32,
        f: impl FnOnce(*const IpAdapterAddressesLh) -> R,
    ) -> Option<R> {
        type GetAdaptersAddressesFn = unsafe extern "system" fn(
            u32,
            u32,
            *mut c_void,
            *mut IpAdapterAddressesLh,
            *mut u32,
        ) -> u32;

        let dll = to_wide_nul("iphlpapi.dll");
        // SAFETY: Loads `iphlpapi.dll` strictly from System32 to avoid DLL hijacking.
        let lib = unsafe { LoadLibraryExW(dll.as_ptr(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if lib.is_null() {
            return None;
        }
        let _guard = LibraryGuard(lib);

        // SAFETY: `GetAdaptersAddresses` matches `GetAdaptersAddressesFn`.
        let proc_addr = unsafe { GetProcAddress(lib, c"GetAdaptersAddresses".as_ptr().cast()) }?;
        let get_adapters: GetAdaptersAddressesFn = unsafe { std::mem::transmute(proc_addr) };

        let mut buf_len: u32 = 16 * 1024;
        let mut buf: Vec<u64> = vec![0u64; (buf_len as usize).div_ceil(8)];

        for _ in 0..3 {
            buf_len = (buf.len() * std::mem::size_of::<u64>()).min(u32::MAX as usize) as u32;
            let rc = unsafe {
                get_adapters(
                    AF_UNSPEC,
                    flags,
                    ptr::null_mut(),
                    buf.as_mut_ptr().cast::<IpAdapterAddressesLh>(),
                    &mut buf_len,
                )
            };
            if rc == ERROR_SUCCESS {
                return Some(f(buf.as_ptr().cast::<IpAdapterAddressesLh>()));
            }
            if rc != ERROR_BUFFER_OVERFLOW || buf_len == 0 {
                return None;
            }
            buf.resize((buf_len as usize).div_ceil(8), 0);
        }
        None
    }

    /// Gateway and DNS entries share this head (`IP_ADAPTER_GATEWAY_ADDRESS_LH`,
    /// `IP_ADAPTER_DNS_SERVER_ADDRESS_XP`).
    #[repr(C)]
    struct IpAdapterAddressEntry {
        length: u32,
        reserved: u32,
        next: *mut IpAdapterAddressEntry,
        address: SocketAddress,
    }

    const IP_ADAPTER_DHCP_ENABLED: u32 = 0x4;

    /// # Safety
    /// `sa` is null or a sockaddr inside a `GetAdaptersAddresses` buffer.
    unsafe fn sockaddr_ip(sa: *const SockAddrHeader) -> Option<IpAddr> {
        if sa.is_null() {
            return None;
        }
        // SAFETY: non-null, from the adapter buffer; the family says which layout follows.
        match unsafe { (*sa).sa_family } {
            AF_INET_WIN => Some(IpAddr::V4(Ipv4Addr::from(unsafe { (*(sa.cast::<SockAddrIn>())).sin_addr }))),
            AF_INET6_WIN => Some(IpAddr::V6(Ipv6Addr::from(unsafe { (*(sa.cast::<SockAddrIn6>())).sin6_addr }))),
            _ => None,
        }
    }

    /// # Safety
    /// `head` is null or the first entry of a list inside a `GetAdaptersAddresses` buffer.
    unsafe fn entry_ips(mut cur: *const IpAdapterAddressEntry) -> Vec<IpAddr> {
        let mut out = Vec::new();
        while !cur.is_null() {
            // SAFETY: `cur` is a valid entry inside the adapter buffer.
            let e = unsafe { &*cur };
            cur = e.next;
            if let Some(ip) = unsafe { sockaddr_ip(e.address.lp_sockaddr) } {
                out.push(ip);
            }
        }
        out
    }

    /// MAC, gateways, DNS servers, DNS suffix and DHCP of the adapter with this friendly
    /// name or description (C# `NetworkInterface.GetIPProperties`).
    pub fn adapter_details(name: &str) -> Option<super::AdapterDetails> {
        with_adapters_flags(
            GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_INCLUDE_GATEWAYS,
            |head| {
                let mut cur = head;
                while !cur.is_null() {
                    // SAFETY: `cur` is within the buffer populated by `GetAdaptersAddresses`.
                    let a = unsafe { &*cur };
                    cur = a.next;
                    // SAFETY: NUL-terminated strings inside the adapter buffer (or null).
                    let friendly = unsafe { from_wide_ptr(a.friendly_name) };
                    let description = unsafe { from_wide_ptr(a.description) };
                    if friendly != name && description != name {
                        continue;
                    }
                    let len = (a.physical_address_length as usize).min(a.physical_address.len());
                    let suffix = unsafe { from_wide_ptr(a.dns_suffix) };
                    return Some(super::AdapterDetails {
                        mac: a.physical_address[..len].to_vec(),
                        // SAFETY: both lists live in the adapter buffer.
                        gateways: unsafe { entry_ips(a.first_gateway_address.cast()) },
                        dns: unsafe { entry_ips(a.first_dns_server_address.cast()) },
                        dns_suffix: (!suffix.trim().is_empty()).then(|| suffix.trim().to_string()),
                        dhcp: Some(a.flags & IP_ADAPTER_DHCP_ENABLED != 0),
                    });
                }
                None
            },
        )
        .flatten()
    }

    pub fn lan_candidates() -> Vec<LanCandidate> {
        with_adapters(|head| {
            let mut out = Vec::new();
            let mut cur = head;
            while !cur.is_null() {
                // SAFETY: `cur` is within the buffer populated by `GetAdaptersAddresses`.
                let adapter = unsafe { &*cur };
                cur = adapter.next;

                let name = unsafe { from_wide_ptr(adapter.friendly_name) };
                let description = unsafe { from_wide_ptr(adapter.description) };
                let kind = map_if_type(adapter.if_type);
                let up = adapter.oper_status == IF_OPER_STATUS_UP;
                let has_gateway = !adapter.first_gateway_address.is_null();

                let mut uni = adapter.first_unicast_address;
                while !uni.is_null() {
                    // SAFETY: `uni` is a valid unicast entry inside the adapter buffer.
                    let u = unsafe { &*uni };
                    uni = u.next;

                    let sa = u.address.lp_sockaddr;
                    if sa.is_null() {
                        continue;
                    }
                    let family = unsafe { (*sa).sa_family };
                    let addr = match family {
                        AF_INET_WIN => {
                            let sin = unsafe { &*(sa.cast::<SockAddrIn>()) };
                            IpAddr::V4(Ipv4Addr::from(sin.sin_addr))
                        }
                        AF_INET6_WIN => {
                            let sin6 = unsafe { &*(sa.cast::<SockAddrIn6>()) };
                            IpAddr::V6(Ipv6Addr::from(sin6.sin6_addr))
                        }
                        _ => continue,
                    };
                    out.push(LanCandidate {
                        name: name.clone(),
                        description: description.clone(),
                        kind,
                        up,
                        address: addr,
                        has_gateway,
                    });
                }
            }
            out
        })
        .unwrap_or_default()
    }

    pub fn ipv4_broadcast_targets(port: u16) -> Vec<SocketAddrV4> {
        let mut targets = with_adapters(|head| {
            let mut list = Vec::new();
            let mut cur = head;
            while !cur.is_null() {
                // SAFETY: `cur` is within the buffer populated by `GetAdaptersAddresses`.
                let adapter = unsafe { &*cur };
                cur = adapter.next;

                if adapter.oper_status != IF_OPER_STATUS_UP
                    || adapter.if_type == IF_TYPE_SOFTWARE_LOOPBACK
                {
                    continue;
                }
                // SAFETY: both are NUL-terminated strings inside the adapter buffer (or null).
                let name = unsafe { from_wide_ptr(adapter.friendly_name) };
                let description = unsafe { from_wide_ptr(adapter.description) };
                if LanAddress::is_virtual_adapter(&name, &description) {
                    continue;
                }
                let mut uni = adapter.first_unicast_address;
                while !uni.is_null() {
                    // SAFETY: `uni` is a valid unicast entry inside the adapter buffer.
                    let u = unsafe { &*uni };
                    uni = u.next;

                    let sa = u.address.lp_sockaddr;
                    if sa.is_null() || unsafe { (*sa).sa_family } != AF_INET_WIN {
                        continue;
                    }
                    let sin = unsafe { &*(sa.cast::<SockAddrIn>()) };
                    let ip = Ipv4Addr::from(sin.sin_addr);
                    if ip.is_unspecified() || ip.is_loopback() {
                        continue;
                    }
                    if let Some(bcast) = compute_ipv4_broadcast_prefix(ip, u.on_link_prefix_length)
                    {
                        let target = SocketAddrV4::new(bcast, port);
                        if !list.contains(&target) {
                            list.push(target);
                        }
                    }
                }
            }
            list
        })
        .unwrap_or_default();

        let limited = SocketAddrV4::new(Ipv4Addr::BROADCAST, port);
        if !targets.contains(&limited) {
            targets.push(limited);
        }
        targets
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_platform::UnixIdentityPlatform;
    use tempfile::TempDir;

    #[test]
    fn parse_default_route_ifaces_filters_up_gateway_and_default_routes() {
        let sample = "\
Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT
eth0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0
wlan0\t0001A8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\t0\t0
wg0\t00000A0A\t01000A0A\t0003\t0\t0\t50\t00FFFF00\t0\t0\t0
down0\t00000000\t0102A8C0\t0000\t0\t0\t100\t00000000\t0\t0\t0
";
        let set = parse_default_route_ifaces(sample);
        assert!(set.contains("eth0"));
        assert!(set.contains("wg0"));
        assert!(!set.contains("wlan0"));
        assert!(!set.contains("down0"));
    }

    #[test]
    fn classify_linux_iface_handles_loopback_ppp_wireless_tunnel_and_ethernet() {
        #[cfg(target_os = "linux")]
        {
            assert_eq!(LINUX_IFF_LOOPBACK, libc::IFF_LOOPBACK as u32);
            assert_eq!(LINUX_IFF_POINTOPOINT, libc::IFF_POINTOPOINT as u32);
        }
        assert_eq!(
            classify_linux_iface("lo", LINUX_IFF_LOOPBACK, false),
            LanInterfaceType::Loopback
        );
        assert_eq!(
            classify_linux_iface("ppp0", LINUX_IFF_POINTOPOINT, true),
            LanInterfaceType::Ppp
        );
        assert_eq!(
            classify_linux_iface("wlan0", 0, true),
            LanInterfaceType::Wireless80211
        );
        assert_eq!(
            classify_linux_iface("wg0", 0, false),
            LanInterfaceType::Tunnel
        );
        assert_eq!(
            classify_linux_iface("enp3s0", 0, false),
            LanInterfaceType::Ethernet
        );
    }

    #[test]
    fn compute_ipv4_broadcast_and_map_if_type_match_expected_values() {
        assert_eq!(
            compute_ipv4_broadcast(Ipv4Addr::new(192, 168, 1, 42), Ipv4Addr::new(255, 255, 255, 0)),
            Ipv4Addr::new(192, 168, 1, 255)
        );
        assert_eq!(
            compute_ipv4_broadcast_prefix(Ipv4Addr::new(10, 0, 12, 34), 16),
            Some(Ipv4Addr::new(10, 0, 255, 255))
        );
        assert_eq!(
            compute_ipv4_broadcast_prefix(Ipv4Addr::new(10, 0, 0, 1), 33),
            None
        );

        assert_eq!(map_if_type(6), LanInterfaceType::Ethernet);
        assert_eq!(map_if_type(71), LanInterfaceType::Wireless80211);
        assert_eq!(map_if_type(117), LanInterfaceType::GigabitEthernet);
        assert_eq!(map_if_type(23), LanInterfaceType::Ppp);
        assert_eq!(map_if_type(131), LanInterfaceType::Tunnel);
        assert_eq!(map_if_type(24), LanInterfaceType::Loopback);
        assert_eq!(map_if_type(999), LanInterfaceType::Other(999));
    }

    #[test]
    fn platform_identity_seal_roundtrip_and_device_name() {
        let dir = TempDir::new().unwrap();
        let inner = Arc::new(UnixIdentityPlatform::new(dir.path()));
        let seal = PlatformIdentitySeal::new(inner);

        assert!(!seal.device_name().trim().is_empty());
        assert!(!seal.account_name().trim().is_empty());

        let msg = b"holm-m5b1-secret-payload";
        let entropy = b"WinNotch friends key";
        let sealed = seal.protect(msg, entropy).expect("protect succeeds");
        assert_ne!(sealed.as_slice(), msg);
        let opened = seal.unprotect(&sealed, entropy).expect("unprotect succeeds");
        assert_eq!(opened.as_slice(), msg);
        assert!(seal.unprotect(&sealed, b"wrong entropy").is_err());
    }
}
