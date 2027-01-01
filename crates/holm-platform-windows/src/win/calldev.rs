//! Call devices (WIN-045, WIN-046, C.22): one thread for each open device, answered on its own by `CallDevice`.
//! The queues of `streams-and-calls.md` are not in the platform API yet (`traits.rs`, findings 6), so what the
//! microphone and camera give is dropped and the speakers get nothing to play (findings-pkg-1-2-g3 3).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use holm_base::msg::OpId;
use holm_platform::{CallDevice, CallDeviceResult, EventSender, PlatformEvent};
use windows::Devices::Enumeration::{DeviceClass, DeviceInformation, Panel};
use windows::Foundation::{AsyncStatus, IAsyncAction};
use windows::Media::Capture::{
    MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference,
    MediaCaptureSharingMode, StreamingCaptureMode,
};
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDCLNT_STREAMOPTIONS_NONE,
    AudioCategory_Communications, AudioClientProperties, IAudioCaptureClient, IAudioClient2,
    IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eCapture, eCommunications, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::core::{Error, HRESULT};

use crate::pure::calldev::{result_of, retry_after};

pub type Stop = Arc<AtomicBool>;

const NOT_FOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);
/// 10 ms in 100 ns units.
const TICK: i64 = 100_000;

/// 16 kHz mono 16-bit, converted by the audio engine.
fn format() -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: 1,
        nChannels: 1,
        nSamplesPerSec: 16_000,
        nAvgBytesPerSec: 32_000,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    }
}

enum Open {
    Sound(IAudioClient2, Option<IAudioCaptureClient>),
    Camera(MediaCapture),
}

impl Open {
    fn close(self) {
        match self {
            Open::Sound(c, _) => {
                let _ = unsafe { c.Stop() };
            }
            Open::Camera(m) => {
                let _ = m.Close();
            }
        }
    }

    /// Reads and drops what the microphone gave; an error means the device vanished.
    fn pump(&self) -> windows::core::Result<()> {
        match self {
            Open::Sound(_, Some(cap)) => unsafe {
                while cap.GetNextPacketSize()? > 0 {
                    let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                    cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                    cap.ReleaseBuffer(frames)?;
                }
                Ok(())
            },
            Open::Sound(c, None) => unsafe { c.GetCurrentPadding().map(|_| ()) },
            Open::Camera(_) => Ok(()),
        }
    }
}

/// Default device for role *communications*, category Communications, shared, 16 kHz mono 16-bit; render buffer 500 ms.
fn open_sound(render: bool) -> windows::core::Result<Open> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let dev =
            en.GetDefaultAudioEndpoint(if render { eRender } else { eCapture }, eCommunications)?;
        let client: IAudioClient2 = dev.Activate(CLSCTX_ALL, None)?;
        let props = AudioClientProperties {
            cbSize: size_of::<AudioClientProperties>() as u32,
            bIsOffload: false.into(),
            eCategory: AudioCategory_Communications,
            Options: AUDCLNT_STREAMOPTIONS_NONE,
        };
        client.SetClientProperties(&props)?;
        let buffer = if render { 50 * TICK } else { 10 * TICK };
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            buffer,
            0,
            &format(),
            None,
        )?;
        let cap = if render {
            None
        } else {
            Some(client.GetService::<IAudioCaptureClient>()?)
        };
        client.Start()?;
        Ok(Open::Sound(client, cap))
    }
}

fn wait_action(a: &IAsyncAction, limit: Duration) -> windows::core::Result<()> {
    let t = Instant::now();
    loop {
        match a.Status()? {
            AsyncStatus::Started if t.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(20))
            }
            AsyncStatus::Started => {
                let _ = a.Cancel();
                return Err(Error::from(HRESULT(0x8000_4005_u32 as i32)));
            }
            _ => return a.GetResults(),
        }
    }
}

/// `MediaCapture`, front panel first; exclusive, else `SharedReadOnly`.
fn open_camera() -> windows::core::Result<Open> {
    let list = DeviceInformation::FindAllAsyncDeviceClass(DeviceClass::VideoCapture)?.join()?;
    let n = list.Size()?;
    if n == 0 {
        return Err(Error::from(NOT_FOUND));
    }
    let front = (0..n).find(|&i| {
        list.GetAt(i)
            .and_then(|d| d.EnclosureLocation())
            .and_then(|l| l.Panel())
            .is_ok_and(|p| p == Panel::Front)
    });
    let id = list.GetAt(front.unwrap_or(0))?.Id()?;
    let mut last = Error::from(NOT_FOUND);
    for mode in [
        MediaCaptureSharingMode::ExclusiveControl,
        MediaCaptureSharingMode::SharedReadOnly,
    ] {
        let s = MediaCaptureInitializationSettings::new()?;
        s.SetVideoDeviceId(&id)?;
        s.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
        s.SetSharingMode(mode)?;
        s.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
        let m = MediaCapture::new()?;
        match wait_action(&m.InitializeWithSettingsAsync(&s)?, Duration::from_secs(10)) {
            Ok(()) => return Ok(Open::Camera(m)),
            Err(e) => {
                let _ = m.Close();
                last = e;
            }
        }
    }
    Err(last)
}

fn open(device: CallDevice) -> windows::core::Result<Open> {
    match device {
        CallDevice::Microphone => open_sound(false),
        CallDevice::Speakers => open_sound(true),
        CallDevice::Camera => open_camera(),
    }
}

/// Sleeps up to `d`, waking early on stop; `true` if stopped.
fn nap(stop: &Stop, d: Duration) -> bool {
    let t = Instant::now();
    while t.elapsed() < d {
        if stop.load(Ordering::Acquire) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10).min(d));
    }
    stop.load(Ordering::Acquire)
}

/// The thread of one device: open, answer, run every 10 ms until stopped; a vanished device is opened again.
pub fn run(device: CallDevice, op: OpId, stop: Stop, events: EventSender) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut cur = match open(device) {
        Ok(o) => {
            events(PlatformEvent::CallDevice(
                op,
                device,
                CallDeviceResult::Opened,
            ));
            Some(o)
        }
        Err(e) => {
            events(PlatformEvent::CallDevice(
                op,
                device,
                result_of(device, e.code().0 as u32),
            ));
            None
        }
    };
    if cur.is_none() {
        unsafe { CoUninitialize() };
        return;
    }
    let mut tries = 0;
    while !stop.load(Ordering::Acquire) {
        if let Some(o) = cur.as_ref()
            && o.pump().is_err()
        {
            if let Some(o) = cur.take() {
                o.close();
            }
            events(PlatformEvent::Log {
                area: "win",
                what: "call device vanished",
                number: device as i64,
            });
        }
        match cur {
            Some(_) => {
                nap(&stop, Duration::from_millis(10));
            }
            None => {
                if nap(&stop, retry_after(device, tries)) {
                    break;
                }
                tries += 1;
                cur = open(device).ok();
                if cur.is_some() {
                    tries = 0;
                }
            }
        }
    }
    if let Some(o) = cur {
        o.close();
    }
    unsafe { CoUninitialize() };
}
