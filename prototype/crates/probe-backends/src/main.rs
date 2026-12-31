//! Job M3 of docs/design/prototype.md part C (Windows only).
//! `probe-backends` alone: runs every probe in its own process, then all in one, and prints a table.
//! `probe-backends --only <name>|all`: registers or reads once, pumps messages, after 25 s prints one row and exits.
//! No probe logs a value it read (name, title, place); outcomes are "ok" or the error code only.

#[cfg(not(windows))]
fn main() {
    println!("M3 backend probes: Windows only (prototype.md part C), nothing to run on this system");
}

#[cfg(windows)]
fn main() {
    win::main()
}

#[cfg(windows)]
mod win {
    use std::time::Duration;
    use windows::core::{Result, HSTRING, PCSTR, PCWSTR};
    use windows::Foundation::TypedEventHandler;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Com::*;
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::Threading::GetCurrentProcess;
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, TranslateMessage, MSG};

    const PROBES: [&str; 11] = [
        "empty", "media", "audio", "network", "bluetooth", "devices", "notifications", "location", "roots", "sqlite", "camera-mic",
    ];
    const IDLE_SECS: u64 = 25; // read after 25 s like an idle run (baseline.md)

    pub fn main() {
        let args: Vec<String> = std::env::args().collect();
        match args.iter().position(|a| a == "--only").and_then(|i| args.get(i + 1)) {
            Some(name) => run(name),
            None => table(),
        }
    }

    // shortcut: one idle reading per probe, not 3 runs with medians; upgrade by calling tools/measure.py per probe if the numbers are close to the line.
    fn table() {
        let exe = std::env::current_exe().expect("own path");
        println!("| probe | result | private MiB | working set MiB |");
        println!("| --- | --- | --- | --- |");
        let mut failed = false;
        for name in PROBES.iter().copied().chain(["all"]) {
            let out = std::process::Command::new(&exe).args(["--only", name]).output().expect("start probe");
            let row = String::from_utf8_lossy(&out.stdout);
            match row.lines().find(|l| l.starts_with("| ")) {
                Some(l) if out.status.success() => println!("{l}"),
                _ => {
                    failed = true;
                    println!("| {name} | FAILED (exit {:?}) | - | - |", out.status.code());
                }
            }
        }
        println!("limit (architecture 11.1 first row): 5 MiB growth from `empty` to `all`");
        if failed {
            std::process::exit(1);
        }
    }

    fn run(name: &str) {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().expect("COM") };
        let names: Vec<&str> = if name == "all" { PROBES[1..].to_vec() } else { vec![name] };
        let mut results = Vec::new();
        for n in &names {
            let r = match *n {
                "empty" => Ok(()),
                "media" => media(),
                "audio" => audio(),
                "network" => network(),
                "bluetooth" => bluetooth(),
                "devices" => devices(),
                "notifications" => notifications(),
                "location" => location(),
                "roots" => roots(),
                "sqlite" => sqlite(),
                "camera-mic" => camera_mic(),
                other => {
                    eprintln!("unknown probe {other}");
                    std::process::exit(2)
                }
            };
            // An error is a result, not a crash: a runner lacks some hardware or rights (no Bluetooth radio, no package identity).
            results.push(match r {
                Ok(()) => format!("{n} ok"),
                Err(e) => format!("{n} {:#010x}", e.code().0),
            });
        }
        let label = name.to_string();
        let summary = results.join(", ");
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(IDLE_SECS));
            let (private, ws) = memory();
            println!("| {label} | {summary} | {:.2} | {:.2} |", mib(private), mib(ws));
            std::process::exit(0);
        });
        pump();
    }

    fn pump() {
        let mut msg = MSG::default();
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn memory() -> (usize, usize) {
        let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
        let ok = unsafe {
            GetProcessMemoryInfo(
                GetCurrentProcess(),
                &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
                size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            )
        };
        assert!(ok.is_ok(), "GetProcessMemoryInfo");
        (c.PrivateUsage, c.WorkingSetSize)
    }

    fn mib(b: usize) -> f64 {
        b as f64 / 1048576.0
    }

    /// Keeps a registration alive for the life of the process (the probe never unregisters).
    fn keep<T>(t: T) {
        std::mem::forget(t);
    }

    fn media() -> Result<()> {
        use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as M;
        let m = M::RequestAsync()?.join()?;
        keep(m.SessionsChanged(&TypedEventHandler::new(|_, _| Ok(())))?);
        keep(m.CurrentSessionChanged(&TypedEventHandler::new(|_, _| Ok(())))?);
        keep(m);
        Ok(())
    }

    fn audio() -> Result<()> {
        use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
        use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
        unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let d = e.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let v: IAudioEndpointVolume = d.Activate(CLSCTX_ALL, None)?;
            let m: IAudioMeterInformation = d.Activate(CLSCTX_ALL, None)?;
            let _ = (v.GetMasterVolumeLevelScalar()?, m.GetPeakValue()?); // read once, never logged
            keep((e, d, v, m));
        }
        Ok(())
    }

    fn network() -> Result<()> {
        use windows::Networking::Connectivity::{NetworkInformation, NetworkStatusChangedEventHandler};
        let _ = NetworkInformation::GetInternetConnectionProfile(); // read once; no profile is not an error
        keep(NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(|_| Ok(())))?);
        Ok(())
    }

    fn bluetooth() -> Result<()> {
        use windows::Devices::Bluetooth::BluetoothDevice;
        use windows::Devices::Enumeration::DeviceInformation;
        let sel = BluetoothDevice::GetDeviceSelectorFromPairingState(true)?;
        let _ = DeviceInformation::FindAllAsyncAqsFilter(&sel)?.join()?.Size()?;
        Ok(())
    }

    fn devices() -> Result<()> {
        use windows::Devices::Enumeration::{DeviceClass, DeviceInformation};
        let w = DeviceInformation::CreateWatcherDeviceClass(DeviceClass::PortableStorageDevice)?;
        keep(w.Added(&TypedEventHandler::new(|_, _| Ok(())))?);
        keep(w.Removed(&TypedEventHandler::new(|_, _| Ok(())))?);
        keep(w.Updated(&TypedEventHandler::new(|_, _| Ok(())))?);
        w.Start()?;
        keep(w);
        Ok(())
    }

    fn notifications() -> Result<()> {
        use windows::UI::Notifications::Management::UserNotificationListener;
        let l = UserNotificationListener::Current()?;
        let _ = l.GetAccessStatus()?; // never reads a notification
        keep(l.NotificationChanged(&TypedEventHandler::new(|_, _| Ok(())))?);
        keep(l);
        Ok(())
    }

    fn location() -> Result<()> {
        use windows::Devices::Geolocation::Geolocator;
        let g = Geolocator::new()?;
        let _ = g.LocationStatus()?; // status only, never a position
        keep(g.StatusChanged(&TypedEventHandler::new(|_, _| Ok(())))?);
        keep(g);
        Ok(())
    }

    fn roots() -> Result<()> {
        use windows::Win32::Security::Cryptography::{CertEnumCertificatesInStore, CertOpenSystemStoreW};
        unsafe {
            let s = CertOpenSystemStoreW(None, &HSTRING::from("ROOT"))?;
            let mut c = CertEnumCertificatesInStore(s, None);
            while !c.is_null() {
                c = CertEnumCertificatesInStore(s, Some(c));
            }
            keep(s); // the store stays open, as the real backend keeps it
        }
        Ok(())
    }

    fn sqlite() -> Result<()> {
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        type Open = unsafe extern "C" fn(*const u8, *mut *mut std::ffi::c_void) -> i32;
        type Exec = unsafe extern "C" fn(*mut std::ffi::c_void, *const u8, usize, usize, usize) -> i32;
        // A made-up database in the probe's own temporary folder, never one of the system or of Holm.
        let dir = std::env::temp_dir().join(format!("holm-m3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp folder");
        let path = format!("{}\0", dir.join("probe.db").display());
        unsafe {
            let lib = LoadLibraryW(PCWSTR(HSTRING::from("winsqlite3.dll").as_ptr()))?;
            let (Some(open), Some(exec)) = (
                GetProcAddress(lib, PCSTR(c"sqlite3_open".as_ptr().cast())),
                GetProcAddress(lib, PCSTR(c"sqlite3_exec".as_ptr().cast())),
            ) else {
                return Err(windows::core::Error::from_thread());
            };
            let (open, exec): (Open, Exec) = (std::mem::transmute(open), std::mem::transmute(exec));
            let mut db = std::ptr::null_mut();
            assert_eq!(open(path.as_ptr(), &mut db), 0, "sqlite3_open");
            let sql = c"CREATE TABLE t(a INTEGER, b TEXT); INSERT INTO t VALUES (1, 'probe'); SELECT count(*) FROM t;";
            assert_eq!(exec(db, sql.as_ptr().cast(), 0, 0, 0), 0, "sqlite3_exec");
            keep(db); // stays open while the probe pumps
        }
        Ok(())
    }

    fn camera_mic() -> Result<()> {
        use windows::Win32::System::Registry::*;
        use windows::Win32::System::Threading::CreateEventW;
        for cap in ["webcam", "microphone"] {
            let key = HSTRING::from(format!(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{cap}"));
            let mut h = HKEY::default();
            unsafe {
                RegOpenKeyExW(HKEY_CURRENT_USER, &key, None, KEY_READ | KEY_NOTIFY, &mut h).ok()?;
                let mut n = 0u32; // read once: number of apps, never their names
                RegQueryInfoKeyW(h, None, None, None, Some(&mut n), None, None, None, None, None, None, None).ok()?;
                let ev: HANDLE = CreateEventW(None, false, false, None)?;
                RegNotifyChangeKeyValue(h, true, REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME, Some(ev), true).ok()?;
                keep((h, ev));
            }
        }
        Ok(())
    }
}
