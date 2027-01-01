//! NetworkManager D-Bus connectivity + `/proc/net/route`, `/sys/class/net`, and `nmcli`
//! link status.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_platform::{ConnectivityPlatform, EventHub, NetworkLinkInfo, Subscription};
use zbus::MatchRule;
use zbus::message::Type as MessageType;

use crate::bus::Bus;
use crate::media::number;

const NM_SERVICE: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const CONNECTIVITY_FULL: u32 = 4;

pub struct LinuxConnectivityPlatform {
    bus: Bus,
    changed: EventHub<bool>,
    state: AtomicI32, // -1 unknown, 0 offline, 1 online
    started: AtomicBool,
    watch_sub: Mutex<Option<Subscription>>,
}

impl Default for LinuxConnectivityPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxConnectivityPlatform {
    pub fn new() -> Self {
        Self::with_bus(Bus::system().clone())
    }

    pub fn with_bus(bus: Bus) -> Self {
        Self {
            bus,
            changed: EventHub::new(),
            state: AtomicI32::new(-1),
            started: AtomicBool::new(false),
            watch_sub: Mutex::new(None),
        }
    }

    fn report(&self, online: bool) {
        let next = if online { 1 } else { 0 };
        let prev = self.state.swap(next, Ordering::SeqCst);
        if prev >= 0 && prev != next {
            self.changed.emit(&online);
        }
    }

    fn any_kernel_interface_up() -> bool {
        let Ok(entries) = fs::read_dir("/sys/class/net") else {
            return false;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name == "lo" {
                continue;
            }
            if let Ok(state) = fs::read_to_string(entry.path().join("operstate"))
                && state.trim() == "up"
            {
                return true;
            }
        }
        false
    }

    /// Parses `/proc/net/route` text to find the default-route interface (`destination == 00000000`).
    pub fn parse_default_route_device(route_text: &str) -> Option<String> {
        for line in route_text.lines() {
            let mut fields = line.split('\t');
            let Some(iface) = fields.next() else { continue };
            let Some(dest) = fields.next() else { continue };
            if dest == "00000000" && !iface.is_empty() {
                return Some(iface.to_string());
            }
        }
        None
    }

    /// Parses `nmcli -t -f ACTIVE,SSID,SIGNAL,RATE device wifi list` output, honoring escaped `\:`
    /// colons in SSIDs.
    pub fn parse_nmcli_wifi(output: &str) -> Option<(Option<String>, Option<i32>, u64)> {
        for line in output.lines() {
            let fields = split_unescaped_colons(line);
            if fields.len() < 4 || fields[0] != "yes" {
                continue;
            }
            let ssid = Some(fields[1].replace("\\:", ":"));
            let bars = fields[2]
                .trim()
                .parse::<i32>()
                .ok()
                .map(|sig| ((sig + 19) / 20).clamp(0, 5));
            let bits = fields[3]
                .split_whitespace()
                .next()
                .and_then(|r| r.parse::<u64>().ok())
                .map(|rate| rate.saturating_mul(1_000_000))
                .unwrap_or(0);
            return Some((ssid, bars, bits));
        }
        None
    }

    fn run_nmcli(device: &str) -> String {
        let Ok(mut child) = Command::new("nmcli")
            .args([
                "-t",
                "-f",
                "ACTIVE,SSID,SIGNAL,RATE",
                "device",
                "wifi",
                "list",
                "ifname",
                device,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return String::new();
        };
        let mut stdout = child.stdout.take();
        let reader = std::thread::spawn(move || {
            let mut buf = String::new();
            if let Some(ref mut out) = stdout {
                let _ = std::io::Read::read_to_string(out, &mut buf);
            }
            buf
        });
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
            }
        }
        reader.join().unwrap_or_default()
    }
}

fn split_unescaped_colons(line: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&':') {
            cur.push('\\');
            cur.push(chars.next().unwrap());
        } else if c == ':' {
            parts.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    parts.push(cur);
    parts
}

impl ConnectivityPlatform for LinuxConnectivityPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        self.changed.subscribe(Arc::new(move |&v| cb(v)))
    }

    fn online(&self) -> Option<bool> {
        match self.state.load(Ordering::SeqCst) {
            1 => Some(true),
            0 => Some(false),
            _ => None,
        }
    }

    fn start(&self) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let bus = self.bus.clone();
        let (conn_val, sub) = crate::block_on(async move {
            let v = bus
                .get_prop(NM_SERVICE, NM_PATH, NM_SERVICE, "Connectivity")
                .await
                .and_then(|val| number(&val).map(|n| n as u32));
            let s = if v.is_some() {
                let rule = MatchRule::builder()
                    .msg_type(MessageType::Signal)
                    .path(NM_PATH)
                    .and_then(|b| b.interface("org.freedesktop.DBus.Properties"))
                    .and_then(|b| b.member("PropertiesChanged"))
                    .and_then(|b| b.add_arg(NM_SERVICE))
                    .ok()
                    .map(|b| b.build());
                match rule {
                    Some(r) => {
                        let b2 = bus.clone();
                        bus.watch_signal(r, move |_| {
                            let _ = &b2;
                        })
                        .await
                    }
                    None => None,
                }
            } else {
                None
            };
            (v, s)
        });

        match conn_val {
            Some(c) => {
                self.report(c == CONNECTIVITY_FULL);
                if let Some(_sub) = sub {
                    // Re-attach a watch that actually triggers state re-read via Arc?
                    // Done cleanly below with Arc-backed notifier.
                    let bus_w = self.bus.clone();
                    let changed_w = self.changed.clone();
                    let state_w_init = self.state.load(Ordering::SeqCst);
                    let state_arc = Arc::new(AtomicI32::new(state_w_init));
                    let sub_real = crate::block_on(async move {
                        let rule = MatchRule::builder()
                            .msg_type(MessageType::Signal)
                            .path(NM_PATH)
                            .and_then(|b| b.interface("org.freedesktop.DBus.Properties"))
                            .and_then(|b| b.member("PropertiesChanged"))
                            .and_then(|b| b.add_arg(NM_SERVICE))
                            .ok()?
                            .build();
                        let bus_cb = bus_w.clone();
                        bus_w
                            .watch_signal(rule, move |_| {
                                let b = bus_cb.clone();
                                let ch = changed_w.clone();
                                let st = Arc::clone(&state_arc);
                                crate::spawn_task(async move {
                                    if let Some(val) = b
                                        .get_prop(NM_SERVICE, NM_PATH, NM_SERVICE, "Connectivity")
                                        .await
                                        .and_then(|v| number(&v).map(|n| n as u32))
                                    {
                                        let online = val == CONNECTIVITY_FULL;
                                        let next = if online { 1 } else { 0 };
                                        let prev = st.swap(next, Ordering::SeqCst);
                                        if prev >= 0 && prev != next {
                                            ch.emit(&online);
                                        }
                                    }
                                });
                            })
                            .await
                    });
                    if self.started.load(Ordering::SeqCst) {
                        *self.watch_sub.lock().unwrap_or_else(|e| e.into_inner()) = sub_real;
                    }
                }
            }
            None => {
                self.report(Self::any_kernel_interface_up());
            }
        }
    }

    fn stop(&self) {
        self.started.store(false, Ordering::SeqCst);
        *self.watch_sub.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.state.store(-1, Ordering::SeqCst);
    }

    fn current_link(&self) -> Option<NetworkLinkInfo> {
        let route_text = fs::read_to_string("/proc/net/route").ok()?;
        let device = Self::parse_default_route_device(&route_text)?;
        let wireless_dir = Path::new("/sys/class/net").join(&device).join("wireless");
        if !wireless_dir.is_dir() {
            let speed_path = Path::new("/sys/class/net").join(&device).join("speed");
            let bps = fs::read_to_string(speed_path)
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .map(|mbps| mbps.saturating_mul(1_000_000))
                .unwrap_or(0);
            return Some(NetworkLinkInfo {
                is_wifi: false,
                ssid: None,
                signal_bars: None,
                link_bits_per_second: bps,
                adapter_id: Some(device),
            });
        }
        let nmcli_out = Self::run_nmcli(&device);
        let (ssid, signal_bars, link_bits_per_second) =
            Self::parse_nmcli_wifi(&nmcli_out).unwrap_or((None, None, 0));
        Some(NetworkLinkInfo {
            is_wifi: true,
            ssid,
            signal_bars,
            link_bits_per_second,
            adapter_id: Some(device),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nmcli_escaped_colon_and_proc_route_parsers() {
        let route = "\
Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT
wlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0
wlan0\t0001A8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\t0\t0
";
        assert_eq!(
            LinuxConnectivityPlatform::parse_default_route_device(route),
            Some("wlan0".to_string())
        );
        assert_eq!(
            LinuxConnectivityPlatform::parse_default_route_device("Iface\tDestination\n"),
            None
        );

        let nmcli = "no:Other:40:100 Mbit/s\nyes:My\\:Home\\:5G:72:540 Mbit/s\n";
        let (ssid, bars, bps) = LinuxConnectivityPlatform::parse_nmcli_wifi(nmcli).unwrap();
        assert_eq!(ssid.as_deref(), Some("My:Home:5G"));
        assert_eq!(bars, Some(4));
        assert_eq!(bps, 540_000_000);
    }

    #[test]
    fn headless_connectivity_without_bus_degrades_cleanly() {
        let conn = LinuxConnectivityPlatform::with_bus(Bus::custom(None));
        assert_eq!(conn.online(), None);
        conn.start();
        assert!(conn.online().is_some());
        conn.stop();
        assert_eq!(conn.online(), None);
    }
}
